//! What is behind the glass, as it is at this moment.
//!
//! There are two ways to find out. The better one has Windows' compositor show everything but the glass
//! in a small window off the screen, and takes its pictures of that (see `mirror`). Where it cannot be
//! had, the pictures are of the screen itself (see `screen`), from which the glass has to be hidden then,
//! or it would see itself. Programs that record the screen in the same way do not see the glass either,
//! which is what makes that way the worse one.
//!
//! Both take pictures only when something changes, of just the places where there is glass, and at half
//! the size where the glass blurs them anyway. Each has a thread and a graphics device of its own, which
//! exist only while somebody is watching, and the dock only watches while there is something behind it
//! that could move. The pictures travel through ordinary memory, which also allows for displays wired to
//! a different graphics card.

mod mirror;
mod screen;

pub use mirror::check;

use super::*;
use crate::geom::IRect;
use crate::sys::win;
use crate::sys::work::Reply;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::*;

/// A part of the screen to watch.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// In screen pixels, all of it on one display.
    pub region: IRect,
    /// How many times to halve the picture before handing it over.
    pub halve: u32,
    /// The average colour of the picture that there is already. Then one of how it is to begin with is only
    /// handed over if it has changed since.
    pub have: Option<[u8; 3]>,
    /// The least time from one picture to the next.
    pub every: Duration,
}

/// The newest picture of a place, on its way from the thread to the main loop.
#[derive(Default)]
struct Strip {
    picture: Mutex<Picture>,
    /// Set once the picture is complete, and cleared when it has been used.
    full: AtomicBool,
    /// Nothing can be seen here at the moment.
    blind: AtomicBool,
    /// There will be no more pictures: somebody else has to take them.
    over: AtomicBool,
}

#[derive(Default)]
struct Picture {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

/// Somebody's view of a place. Whoever lets go of it stops watching.
pub struct Feed {
    strip: Arc<Strip>,
    inbox: Arc<Inbox>,
    id: u32,
}

impl Feed {
    /// Hand over the newest picture as tightly packed BGRA, if there is one that has not been used.
    pub fn take(&self, f: impl FnOnce(u32, u32, &[u8])) -> bool {
        if !self.strip.full.swap(false, AcqRel) {
            return false;
        }
        let p = lock(&self.strip.picture);
        f(p.w, p.h, &p.px);
        true
    }

    /// Changes cannot be watched here, at least for now.
    pub fn blind(&self) -> bool {
        self.strip.blind.load(Acquire) || self.over()
    }

    /// Nothing more will come of this one, so it is time to ask for another.
    pub fn over(&self) -> bool {
        self.strip.over.load(Acquire)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        lock(&self.inbox.orders).go.push(self.id);
        self.inbox.bell.ring();
    }
}

/// Wakes a thread up, whatever else it is waiting for.
struct Bell(isize);

impl Default for Bell {
    fn default() -> Bell {
        Bell(unsafe { CreateEventW(None, false, false, None) }.map_or(0, |h| h.0 as isize))
    }
}

impl Bell {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as _)
    }

    fn ring(&self) {
        unsafe {
            let _ = SetEvent(self.handle());
        }
    }

    /// Sleep until it rings. Returns false if the time was up first.
    fn wait(&self, time: Duration) -> bool {
        unsafe { WaitForSingleObject(self.handle(), time.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle());
        }
    }
}

/// What the main loop asks of a thread.
#[derive(Default)]
struct Inbox {
    orders: Mutex<Orders>,
    bell: Bell,
}

#[derive(Default)]
struct Orders {
    come: Vec<(u32, Place, Arc<Strip>)>,
    go: Vec<u32>,
    /// The thread has ended.
    closed: bool,
    /// Somebody else takes over, so it has to.
    end: bool,
}

impl Inbox {
    /// Sleep, but not through new orders. Returns true if there are any.
    fn pause(&self, time: Duration) -> bool {
        let t = Instant::now();
        loop {
            let o = lock(&self.orders);
            if !(o.come.is_empty() && o.go.is_empty()) || o.end {
                return true;
            }
            drop(o);
            let left = time.saturating_sub(t.elapsed());
            if left.is_zero() || !self.bell.wait(left) {
                return false;
            }
        }
    }

    /// There will be no more pictures from here. Everybody has to ask anew.
    fn dismiss<'a>(&self, watched: impl Iterator<Item = &'a Spot>, mouth: &Mouth) {
        let mut o = lock(&self.orders);
        o.closed = true;
        o.come.drain(..).for_each(|c| c.2.over.store(true, Release));
        drop(o);
        watched.for_each(|s| s.strip.over.store(true, Release));
        mouth.tell();
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Who wants to know about new pictures.
#[derive(Clone)]
struct Mouth {
    out: Sender<Reply>,
    core: isize,
}

impl Mouth {
    fn tell(&self) {
        if self.out.send(Reply::LiveFrame).is_ok() {
            crate::sys::core::wake(self.core);
        }
    }
}

/// The main loop's end of all the threads.
pub struct Hub {
    mouth: Mouth,
    /// By display, or by nothing for the one that serves them all.
    threads: RefCell<HashMap<String, Arc<Inbox>>>,
    next: Cell<u32>,
    /// Windows that are missing from copies of the desktop at the moment.
    hidden: RefCell<Vec<isize>>,
}

impl Hub {
    pub fn new(out: Sender<Reply>, core: isize) -> Hub {
        Hub { mouth: Mouth { out, core }, threads: RefCell::default(), next: Cell::new(1), hidden: RefCell::default() }
    }

    /// Keep a window out of the pictures. Returns false where that cannot be done.
    pub fn leave_out(&self, h: HWND) -> bool {
        if mirror::usable() {
            self.let_in(h);
            return win::leave_out(h);
        }
        let done = win::hide_from_duplication(h, true);
        let mut hidden = self.hidden.borrow_mut();
        if done && !hidden.contains(&win::id(h)) {
            hidden.retain(|h| unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(win::hw(*h))).as_bool() });
            hidden.push(win::id(h));
        }
        done
    }

    /// Nobody looks past a window any more, so there is no need to keep it from anybody.
    pub fn let_in(&self, h: HWND) {
        let mut hidden = self.hidden.borrow_mut();
        if let Some(i) = hidden.iter().position(|v| *v == win::id(h)) {
            hidden.swap_remove(i);
            win::hide_from_duplication(h, false);
        }
    }

    /// The best way of watching does not work at the moment, but it may again.
    pub fn away(&self) -> bool {
        mirror::away()
    }

    /// See whether it does by now. The answer comes as a `Reply::LiveBack`.
    pub fn try_again(&self) {
        let m = self.mouth.clone();
        std::thread::spawn(move || {
            if m.out.send(Reply::LiveBack(mirror::again())).is_ok() {
                crate::sys::core::wake(m.core);
            }
        });
    }

    /// It does, so everybody is to ask anew, and nothing needs to be missing from copies of the desktop.
    pub fn come_back(&self) {
        for (_, inbox) in self.threads.borrow_mut().drain() {
            lock(&inbox.orders).end = true;
            inbox.bell.ring();
        }
        for h in self.hidden.borrow_mut().drain(..) {
            win::hide_from_duplication(win::hw(h), false);
        }
    }

    /// The displays are not what they were, so find out anew how to watch them.
    pub fn start_over(&self) {
        self.threads.borrow_mut().clear();
        mirror::forget();
    }

    /// Watch a place on a display, which is named the way Windows does, without the window of glass there.
    pub fn watch(&self, glass: HWND, device: &str, place: Place) -> Option<Feed> {
        let mirror = mirror::usable();
        if !self.leave_out(glass) {
            return None;
        }
        let key = if mirror { "" } else { device };
        let id = self.next.replace(self.next.get() + 1);
        let strip = Arc::<Strip>::default();
        let mut threads = self.threads.borrow_mut();
        if let Some(inbox) = threads.get(key).cloned() {
            let mut o = lock(&inbox.orders);
            if !o.closed {
                o.come.push((id, place, strip.clone()));
                drop(o);
                inbox.bell.ring();
                return Some(Feed { strip, inbox, id });
            }
        }
        let inbox = Arc::<Inbox>::default();
        lock(&inbox.orders).come.push((id, place, strip.clone()));
        let (theirs, mouth, device) = (inbox.clone(), self.mouth.clone(), device.to_string());
        let run = move || if mirror { mirror::run(&theirs, mouth) } else { screen::run(&theirs, mouth, device) };
        std::thread::Builder::new().name("wapples-live".into()).spawn(run).ok()?;
        threads.insert(key.into(), inbox.clone());
        Some(Feed { strip, inbox, id })
    }
}

// ---- What both ways have in common ----------------------------------------------------------------

/// How long a thread stays ready once nobody is watching.
const LINGER: Duration = Duration::from_secs(10);
/// Once something has been moving without a pause for a while, half as many pictures do.
const LONG: Duration = Duration::from_millis(1500);
const STEADY: Duration = Duration::from_millis(32);
/// After this many looks in a row that showed nothing new, the next one can wait.
const DULL: u32 = 10;

/// For how long, in milliseconds, where nothing has moved for this many. Whatever has been still for
/// seconds may be a moment late when it moves.
fn yawn(still: u128) -> u64 {
    match still {
        0..=1999 => 50,
        2000..=3999 => 150,
        _ => 1000,
    }
}

/// One place that is being watched.
struct Spot {
    id: u32,
    place: Place,
    strip: Arc<Strip>,
    before: Vec<u8>,
    /// There is something in `before`.
    primed: bool,
    /// The graphics card holds something that has not been looked at.
    pending: bool,
    last: Option<Instant>,
    born: Instant,
    /// How many looks there have been since then, and when the last one was.
    dull: u32,
    looked: Option<Instant>,
    /// When the present run of pictures began, with hardly a pause in between.
    run: Option<Instant>,
}

impl Spot {
    fn new((id, place, strip): (u32, Place, Arc<Strip>)) -> Spot {
        Spot {
            id,
            place,
            strip,
            before: vec![],
            primed: false,
            pending: false,
            last: None,
            born: Instant::now(),
            dull: 0,
            looked: None,
            run: None,
        }
    }

    /// When it may be looked at again, if that is not at once.
    fn due(&self, held: bool) -> Option<Instant> {
        let long = self.run.is_some_and(|r| r.elapsed() > LONG) && !held;
        let next = self.last.map(|l| l + if long { self.place.every.max(STEADY) } else { self.place.every });
        let Some(l) = self.looked.filter(|_| self.dull > DULL && !held) else { return next };
        let still = l.duration_since(self.last.unwrap_or(self.born)).as_millis();
        next.max(Some(l + self.place.every.max(Duration::from_millis(yawn(still)))))
    }

    /// Take a picture as it has come, and hand it over if it shows something new.
    fn offer(&mut self, pw: u32, ph: u32, px: Vec<u8>, now: Instant) -> bool {
        // Redrawing the glass is itself a change to the screen, though the glass is not in the picture.
        // Without this comparison it would keep itself awake for ever.
        self.looked = Some(now);
        if self.primed && px == self.before {
            self.dull += 1;
            return false;
        }
        self.dull = 0;
        let news = self.primed || self.place.have.is_none_or(|h| mean(&px).iter().zip(h).any(|(a, b)| a.abs_diff(b) > 5));
        if !self.primed && crate::log::verbose() {
            let (r, m) = (self.place.region, mean(&px));
            crate::log!("glass at {},{},{},{} begins with {},{},{}", r.l, r.t, r.r, r.b, m[2], m[1], m[0]);
        }
        if news {
            let mut p = lock(&self.strip.picture);
            (p.w, p.h) = (pw, ph);
            p.px.clone_from(&px);
            drop(p);
            self.strip.full.store(true, Release);
            if self.last.is_none_or(|t| now - t > Duration::from_millis(250)) {
                self.run = Some(now);
            }
            self.last = Some(now);
        }
        (self.before, self.primed) = (px, true);
        news
    }
}

/// The average colour of a picture.
pub fn mean(bgra: &[u8]) -> [u8; 3] {
    let n = (bgra.len() / 4).max(1) as u64;
    let s = bgra.chunks_exact(4).fold([0u64; 3], |a, p| [a[0] + p[0] as u64, a[1] + p[1] as u64, a[2] + p[2] as u64]);
    s.map(|s| (s / n) as u8)
}

/// Somebody is moving something, and will look closely.
fn button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 }
}

// ---- Pictures on the graphics card ----------------------------------------------------------------

/// A picture that stays on the graphics card, and what it takes to get it into memory, smaller.
struct Still {
    tex: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    staging: ID3D11Texture2D,
    halve: u32,
    w: u32,
    h: u32,
    /// Made of light instead of colours.
    light: bool,
}

impl Still {
    fn new(d3d: &ID3D11Device, w: u32, h: u32, halve: u32, format: DXGI_FORMAT) -> Result<Still> {
        let light = format == DXGI_FORMAT_R16G16B16A16_FLOAT;
        if !light && format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(E_NOTIMPL.into());
        }
        if w == 0 || h == 0 {
            return Err(E_INVALIDARG.into());
        }
        let halve = halve.min(w.min(h).ilog2());
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: halve + 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            ..Default::default()
        };
        if halve > 0 {
            desc.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32;
        }
        let (w, h) = (w >> halve, h >> halve);
        let small = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            MiscFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        };
        unsafe {
            let (mut tex, mut staging, mut view) = (None, None, None);
            d3d.CreateTexture2D(&desc, None, Some(&mut tex))?;
            d3d.CreateTexture2D(&small, None, Some(&mut staging))?;
            let tex: ID3D11Texture2D = tex.ok_or(E_FAIL)?;
            if halve > 0 {
                d3d.CreateShaderResourceView(&tex, None, Some(&mut view))?;
            }
            Ok(Still { tex, view, staging: staging.ok_or(E_FAIL)?, halve, w, h, light })
        }
    }

    /// Keep a part of another picture, which is as large as this one.
    fn keep(&self, ctx: &ID3D11DeviceContext, from: &ID3D11Texture2D, r: &IRect) {
        let b = D3D11_BOX { left: r.l as u32, top: r.t as u32, front: 0, right: r.r as u32, bottom: r.b as u32, back: 1 };
        unsafe { ctx.CopySubresourceRegion(&self.tex, 0, 0, 0, 0, from, 0, Some(&b)) };
    }

    /// Get what was kept into memory, as it is.
    fn read(&self, ctx: &ID3D11DeviceContext, row: impl FnMut(usize, &[u8])) -> Result<()> {
        unsafe {
            if let Some(v) = &self.view {
                ctx.GenerateMips(v);
            }
            ctx.CopySubresourceRegion(&self.staging, 0, 0, 0, 0, &self.tex, self.halve, None);
        }
        // Four halves make a pixel twice as wide.
        map_rows(ctx, &self.staging, self.w * if self.light { 2 } else { 1 }, self.h, row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::irect;

    const EVERY: Duration = Duration::from_millis(15);

    fn spot(have: Option<[u8; 3]>) -> Spot {
        Spot::new((1, Place { region: irect(0, 0, 4, 1), halve: 0, have, every: EVERY }, Arc::default()))
    }

    #[test]
    fn only_pictures_that_show_something_new_are_handed_over() {
        let now = Instant::now();
        let mut s = spot(None);
        assert!(s.offer(4, 1, vec![100; 16], now));
        assert!(!s.offer(4, 1, vec![100; 16], now));
        assert!(s.offer(4, 1, vec![101; 16], now));
        // Where there is a still picture already, the first one only counts if it looks different.
        let mut s = spot(Some([100; 3]));
        assert!(!s.offer(4, 1, vec![103; 16], now));
        assert!(s.offer(4, 1, vec![104; 16], now));
        assert!(spot(Some([100; 3])).offer(4, 1, vec![140; 16], now));
    }

    #[test]
    fn looks_become_rarer_while_they_show_nothing_new() {
        let now = Instant::now();
        let mut s = spot(None);
        assert_eq!(s.due(false), None);
        s.offer(4, 1, vec![1; 16], now);
        assert_eq!(s.due(false), Some(now + EVERY));
        let ms = Duration::from_millis;
        for i in 0..=DULL as u64 {
            s.offer(4, 1, vec![1; 16], now + ms(i));
        }
        assert_eq!(s.due(false), Some(now + ms(10 + 50)));
        // Whoever is moving something looks closely.
        assert_eq!(s.due(true), Some(now + EVERY));
        for (at, wait) in [(2000, 150), (3990, 150), (4000, 1000), (60_000, 1000)] {
            s.offer(4, 1, vec![1; 16], now + ms(at));
            assert_eq!(s.due(false), Some(now + ms(at + wait)), "after {at} ms");
        }
        let now = now + ms(61_000);
        s.offer(4, 1, vec![2; 16], now);
        assert_eq!(s.due(false), Some(now + EVERY));
    }
}
