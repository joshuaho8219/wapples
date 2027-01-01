//! What is behind the glass, as it is at this moment.
//!
//! One thread for each display sleeps inside the desktop duplication API until the compositor reports a
//! change. If the change touches a place where there is glass, it takes a picture of just that place, at
//! half size where the glass blurs it anyway. Windows leaves the glass itself out of these pictures (see
//! `hide_from_duplication`), or it would see itself. Ordinary screenshots show it all the same.
//!
//! A thread exists only while somebody is watching, and the dock only watches while there is something
//! behind it that could move. It has a graphics device of its own: waiting for a change holds the
//! device's lock, so sharing the one we draw with would stall every animation. The pictures travel
//! through ordinary memory, which also allows for displays wired to a different graphics card.

use super::*;
use crate::geom::{irect, IRect};
use crate::logic::view::{Exposure, Turn};
use crate::sys::work::Reply;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;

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

    pub fn blind(&self) -> bool {
        self.strip.blind.load(Acquire)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        lock(&self.inbox.orders).go.push(self.id);
        self.inbox.bell.notify_one();
    }
}

/// What the main loop asks of a thread.
#[derive(Default)]
struct Inbox {
    orders: Mutex<Orders>,
    bell: Condvar,
}

#[derive(Default)]
struct Orders {
    come: Vec<(u32, Place, Arc<Strip>)>,
    go: Vec<u32>,
    /// The thread has ended.
    closed: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The main loop's end of all the threads.
pub struct Hub {
    out: Sender<Reply>,
    core: isize,
    eyes: RefCell<HashMap<String, Arc<Inbox>>>,
    next: Cell<u32>,
}

impl Hub {
    pub fn new(out: Sender<Reply>, core: isize) -> Hub {
        Hub { out, core, eyes: RefCell::default(), next: Cell::new(1) }
    }

    /// Watch a place on a display, which is named the way Windows does.
    pub fn watch(&self, device: &str, place: Place) -> Option<Feed> {
        let id = self.next.replace(self.next.get() + 1);
        let strip = Arc::<Strip>::default();
        let mut eyes = self.eyes.borrow_mut();
        if let Some(inbox) = eyes.get(device).cloned() {
            let mut o = lock(&inbox.orders);
            if !o.closed {
                o.come.push((id, place, strip.clone()));
                inbox.bell.notify_one();
                drop(o);
                return Some(Feed { strip, inbox, id });
            }
        }
        let inbox = Arc::<Inbox>::default();
        lock(&inbox.orders).come.push((id, place, strip.clone()));
        let eye =
            Eye { device: device.into(), out: self.out.clone(), core: self.core, watched: vec![], blind: false, looks: 0, pictures: 0 };
        let theirs = inbox.clone();
        std::thread::Builder::new().name("wapples-live".into()).stack_size(512 * 1024).spawn(move || eye.run(&theirs)).ok()?;
        eyes.insert(device.into(), inbox.clone());
        Some(Feed { strip, inbox, id })
    }
}

// ---- The thread ---------------------------------------------------------------------------------

/// How long a thread stays ready once nobody is watching.
const LINGER: Duration = Duration::from_secs(10);
/// Longest wait for a change, after which orders are looked at.
const NAP: u32 = 100;
/// Once something has been moving without a pause for a while, half as many pictures do.
const LONG: Duration = Duration::from_millis(1500);
const STEADY: Duration = Duration::from_millis(32);

struct Eye {
    device: String,
    out: Sender<Reply>,
    core: isize,
    watched: Vec<Watched>,
    blind: bool,
    looks: u32,
    pictures: u32,
}

struct Watched {
    id: u32,
    place: Place,
    strip: Arc<Strip>,
    shot: Option<Shot>,
    /// It lies where there is nothing to be seen.
    lost: bool,
    before: Vec<u8>,
    /// There is something in `before`.
    primed: bool,
    /// The graphics card holds something that has not been looked at.
    pending: bool,
    last: Option<Instant>,
    /// When the present run of pictures began, with hardly a pause in between.
    run: Option<Instant>,
}

/// What it takes to get a place from the graphics card into memory.
struct Shot {
    /// Where the place is in the picture that Windows hands over.
    source: IRect,
    tex: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    staging: ID3D11Texture2D,
    w: u32,
    h: u32,
    light: bool,
}

impl Watched {
    fn due(&self, held: bool) -> Option<Instant> {
        let long = self.run.is_some_and(|r| r.elapsed() > LONG) && !held;
        self.last.map(|l| l + if long { self.place.every.max(STEADY) } else { self.place.every })
    }
}

impl Eye {
    fn run(mut self, inbox: &Inbox) {
        let mut lens: Option<Lens> = None;
        // Setbacks since the last frame that worked. A few are normal around mode changes, sign-in
        // screens and elevation prompts.
        let mut fails = 0u32;
        // Changes in a row that were no concern of ours.
        let mut idle = 0u32;
        loop {
            if !self.attend(inbox, &mut lens) {
                break;
            }
            let Some(l) = &mut lens else {
                match Lens::open(&self.device) {
                    Ok(l) => {
                        lens = Some(l);
                        self.watched.iter_mut().for_each(|w| (w.shot, w.lost) = (None, false));
                    }
                    Err(e) => {
                        fails += 1;
                        self.setback(fails, &e);
                        // Some graphics cards never can, and the others cannot for as long as somebody is
                        // asked for a password.
                        let never = e.code() == DXGI_ERROR_UNSUPPORTED;
                        pause(
                            inbox,
                            Duration::from_millis(if never {
                                30_000
                            } else if fails > 20 {
                                5000
                            } else {
                                250
                            }),
                        );
                    }
                }
                continue;
            };
            // Changes add up while nobody is looking, so nothing is lost by sleeping until somebody may
            // have a new picture. Windows does the least work if the last one is kept meanwhile.
            let held = button_down();
            let now = Instant::now();
            let first = self.watched.iter().map(|w| w.due(held).unwrap_or(now)).min().unwrap_or(now);
            let gap = l.at + Duration::from_millis(if idle > 10 { 50 } else { 14 });
            let until = first.max(gap);
            if until > now && !self.watched.iter().any(|w| w.shot.is_none() && !w.lost) {
                if pause(inbox, until - now) {
                    continue;
                }
            }
            let fresh = l.fresh;
            match l.look(NAP) {
                Ok(true) => {
                    fails = 0;
                    self.looks += 1;
                    let mut any = false;
                    for w in &mut self.watched {
                        if w.shot.is_none() && !w.lost {
                            w.shot = l.prepare(&w.place).map_err(|e| crate::log!("{:?} cannot be watched: {e}", w.place.region)).ok();
                            w.lost = w.shot.is_none();
                        }
                        let Some(s) = &w.shot else { continue };
                        if fresh || l.touched(&s.source) {
                            l.expose(s);
                            (w.pending, any) = (true, true);
                        }
                    }
                    idle = if any { 0 } else { idle + 1 };
                }
                // Nothing happened, or only the pointer moved.
                Ok(false) => {}
                Err(e) => {
                    fails += 1;
                    lens = None;
                    self.setback(fails, &e);
                    pause(inbox, Duration::from_millis(if fails > 20 { 5000 } else { 50 }));
                    continue;
                }
            }
            if let Err(e) = self.develop(l, held) {
                fails += 1;
                lens = None;
                self.setback(fails, &e);
            }
        }
        if crate::log::verbose() {
            crate::log!("live glass: {} looks at the screen, {} pictures", self.looks, self.pictures);
        }
    }

    /// Take in new orders. Returns false once nobody has been watching for a while.
    fn attend(&mut self, inbox: &Inbox, lens: &mut Option<Lens>) -> bool {
        let mut o = lock(&inbox.orders);
        let gone = |o: &Orders, w: &[Watched]| w.iter().all(|w| o.go.contains(&w.id));
        if o.come.is_empty() && gone(&o, &self.watched) {
            self.watched.clear();
            o.go.clear();
            // Windows composes the screen more cheaply while nobody has a copy made of it.
            *lens = None;
            o = inbox.bell.wait_timeout_while(o, LINGER, |o| o.come.is_empty()).unwrap_or_else(|e| e.into_inner()).0;
            if o.come.is_empty() {
                o.closed = true;
                return false;
            }
        }
        let (come, go) = (std::mem::take(&mut o.come), std::mem::take(&mut o.go));
        drop(o);
        self.watched.retain(|w| !go.contains(&w.id));
        for (id, place, strip) in come.into_iter().filter(|c| !go.contains(&c.0)) {
            strip.blind.store(self.blind, Release);
            let w =
                Watched { id, place, strip, shot: None, lost: false, before: vec![], primed: false, pending: false, last: None, run: None };
            self.watched.push(w);
            if let Some(l) = lens {
                // Nothing is reported until something changes, so the first picture takes a fresh start.
                l.restart();
            }
        }
        true
    }

    /// Hand over the pictures whose turn it is, and that show something new.
    fn develop(&mut self, l: &Lens, held: bool) -> Result<()> {
        let now = Instant::now();
        let mut news = false;
        for w in &mut self.watched {
            if !w.pending || w.due(held).is_some_and(|t| t > now) {
                continue;
            }
            let Some(s) = &w.shot else { continue };
            w.pending = false;
            let (pw, ph, px) = l.read(s)?;
            // Redrawing the glass is itself a change to the screen, though the glass is not in the picture.
            // Without this comparison it would keep itself awake for ever.
            if w.primed && px == w.before {
                continue;
            }
            if w.primed || w.place.have.is_none_or(|h| mean(&px).iter().zip(h).any(|(a, b)| a.abs_diff(b) > 5)) {
                let mut p = lock(&w.strip.picture);
                (p.w, p.h) = (pw, ph);
                p.px.clone_from(&px);
                drop(p);
                w.strip.full.store(true, Release);
                let paused = w.last.is_none_or(|t| now - t > Duration::from_millis(250));
                if paused {
                    w.run = Some(now);
                }
                w.last = Some(now);
                news = true;
                self.pictures += 1;
            }
            (w.before, w.primed) = (px, true);
        }
        if std::mem::take(&mut self.blind) {
            self.watched.iter().for_each(|w| w.strip.blind.store(false, Release));
            news = true;
        }
        if news && self.out.send(Reply::LiveFrame).is_ok() {
            crate::sys::core::wake(self.core);
        }
        Ok(())
    }

    fn setback(&mut self, fails: u32, e: &Error) {
        // Not being able to for a moment is nothing to speak of.
        if self.blind || (fails < 6 && e.code() != DXGI_ERROR_UNSUPPORTED) {
            return;
        }
        crate::log!("{} cannot be watched for now, so its glass is renewed after each move instead: {e}", self.device);
        self.blind = true;
        self.watched.iter().for_each(|w| w.strip.blind.store(true, Release));
        if self.out.send(Reply::LiveFrame).is_ok() {
            crate::sys::core::wake(self.core);
        }
    }
}

/// The average colour of a picture.
pub fn mean(bgra: &[u8]) -> [u8; 3] {
    let n = (bgra.len() / 4).max(1) as u64;
    let s = bgra.chunks_exact(4).fold([0u64; 3], |a, p| [a[0] + p[0] as u64, a[1] + p[1] as u64, a[2] + p[2] as u64]);
    s.map(|s| (s / n) as u8)
}

/// Sleep, but not through new orders. Returns true if there are any.
fn pause(inbox: &Inbox, time: Duration) -> bool {
    let quiet = |o: &mut Orders| o.come.is_empty() && o.go.is_empty();
    let o = lock(&inbox.orders);
    let (mut o, _) = inbox.bell.wait_timeout_while(o, time, quiet).unwrap_or_else(|e| e.into_inner());
    !quiet(&mut o)
}

/// Somebody is moving something, and will look closely.
fn button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 }
}

// ---- One display --------------------------------------------------------------------------------

struct Lens {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dup: IDXGIOutputDuplication,
    screen: IRect,
    turn: Turn,
    hdr: Option<Exposure>,
    /// The latest picture, which is ours until the next one is asked for.
    now: Option<ID3D11Texture2D>,
    held: bool,
    /// Nothing has been seen since the duplication began, so everything counts as changed.
    fresh: bool,
    info: DXGI_OUTDUPL_FRAME_INFO,
    at: Instant,
    dirty: Vec<RECT>,
    moves: Vec<DXGI_OUTDUPL_MOVE_RECT>,
}

impl Lens {
    fn open(device: &str) -> Result<Lens> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            for a in 0.. {
                // Ends with an error once there are no more adapters.
                let adapter = factory.EnumAdapters1(a)?;
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else { break };
                    let d = output.GetDesc()?;
                    if crate::sys::win::from_wide(&d.DeviceName) != device {
                        continue;
                    }
                    let (mut d3d, mut ctx) = (None, None);
                    let none = D3D11_CREATE_DEVICE_FLAG(0);
                    let (unknown, me) = (D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default());
                    D3D11CreateDevice(&adapter, unknown, me, none, None, D3D11_SDK_VERSION, Some(&mut d3d), None, Some(&mut ctx))?;
                    let (d3d, ctx) = (d3d.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
                    let bright = output
                        .cast::<IDXGIOutput6>()
                        .and_then(|o| o.GetDesc1())
                        .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
                    let hdr = bright.then(|| Exposure::new(crate::sys::win::sdr_white(device)));
                    let output: IDXGIOutput1 = output.cast()?;
                    let dup = duplicate(&output, &d3d, hdr.is_some())?;
                    return Ok(Lens {
                        d3d,
                        ctx,
                        output,
                        dup,
                        screen: IRect::from(d.DesktopCoordinates),
                        turn: match d.Rotation {
                            DXGI_MODE_ROTATION_ROTATE90 => Turn::Quarter,
                            DXGI_MODE_ROTATION_ROTATE180 => Turn::Half,
                            DXGI_MODE_ROTATION_ROTATE270 => Turn::ThreeQuarters,
                            _ => Turn::None,
                        },
                        hdr,
                        now: None,
                        held: false,
                        fresh: true,
                        info: Default::default(),
                        at: Instant::now(),
                        dirty: vec![RECT::default(); 64],
                        moves: vec![Default::default(); 16],
                    });
                }
            }
            Err(E_FAIL.into())
        }
    }

    fn let_go(&mut self) {
        self.now = None;
        if std::mem::take(&mut self.held) {
            unsafe {
                let _ = self.dup.ReleaseFrame();
            }
        }
    }

    /// Have the next picture be the whole screen, whether anything changes or not.
    fn restart(&mut self) {
        if !self.fresh {
            self.let_go();
            // An error comes back with the next look.
            if let Ok(d) = duplicate(&self.output, &self.d3d, self.hdr.is_some()) {
                self.dup = d;
            }
            self.fresh = true;
        }
    }

    /// Wait for a change. True if there is a new picture.
    fn look(&mut self, ms: u32) -> Result<bool> {
        self.let_go();
        let mut res = None;
        match unsafe { self.dup.AcquireNextFrame(ms, &mut self.info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) => return Err(e),
        }
        (self.held, self.at) = (true, Instant::now());
        // Without a present time only the pointer moved, and the image may not be filled in at all.
        if self.info.LastPresentTime == 0 {
            return Ok(false);
        }
        self.now = res.and_then(|r| r.cast().ok());
        self.fresh &= self.now.is_none();
        Ok(self.now.is_some())
    }

    /// Whether anything within an area of the picture has changed.
    fn touched(&mut self, area: &IRect) -> bool {
        let need = self.info.TotalMetadataBufferSize as usize;
        if need == 0 {
            return true;
        }
        let (r, m) = (size_of::<RECT>(), size_of::<DXGI_OUTDUPL_MOVE_RECT>());
        if self.dirty.len() * r < need {
            self.dirty.resize(need / r + 1, RECT::default());
        }
        if self.moves.len() * m < need {
            self.moves.resize(need / m + 1, Default::default());
        }
        unsafe {
            let mut used = 0;
            if self.dup.GetFrameMoveRects((self.moves.len() * m) as u32, self.moves.as_mut_ptr(), &mut used).is_err() {
                return true;
            }
            if self.moves[..used as usize / m].iter().any(|m| IRect::from(m.DestinationRect).intersects(area)) {
                return true;
            }
            if self.dup.GetFrameDirtyRects((self.dirty.len() * r) as u32, self.dirty.as_mut_ptr(), &mut used).is_err() {
                return true;
            }
            self.dirty[..used as usize / r].iter().any(|d| irect(d.left, d.top, d.right, d.bottom).intersects(area))
        }
    }

    /// Make ready for pictures of a place.
    fn prepare(&self, p: &Place) -> Result<Shot> {
        let now = self.now.as_ref().ok_or(E_FAIL)?;
        if p.region.is_empty() || p.region.intersect(&self.screen) != p.region {
            return Err(E_INVALIDARG.into());
        }
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { now.GetDesc(&mut d) };
        let light = d.Format == DXGI_FORMAT_R16G16B16A16_FLOAT;
        if !light && d.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(E_NOTIMPL.into());
        }
        let source = self.turn.source(p.region.offset(-self.screen.l, -self.screen.t), self.screen.w(), self.screen.h());
        let (w, h) = (source.w() as u32, source.h() as u32);
        let halve = p.halve.min(w.min(h).ilog2());
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: halve + 1,
            ArraySize: 1,
            Format: d.Format,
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
            self.d3d.CreateTexture2D(&desc, None, Some(&mut tex))?;
            self.d3d.CreateTexture2D(&small, None, Some(&mut staging))?;
            let tex: ID3D11Texture2D = tex.ok_or(E_FAIL)?;
            if halve > 0 {
                self.d3d.CreateShaderResourceView(&tex, None, Some(&mut view))?;
            }
            Ok(Shot { source, tex, view, staging: staging.ok_or(E_FAIL)?, w, h, light })
        }
    }

    /// Keep what is at a place now.
    fn expose(&self, s: &Shot) {
        let Some(now) = &self.now else { return };
        let r = &s.source;
        let b = D3D11_BOX { left: r.l as u32, top: r.t as u32, front: 0, right: r.r as u32, bottom: r.b as u32, back: 1 };
        unsafe { self.ctx.CopySubresourceRegion(&s.tex, 0, 0, 0, 0, now, 0, Some(&b)) };
    }

    /// Get what was kept into memory: its size, and pixels as an ordinary picture has them.
    fn read(&self, s: &Shot) -> Result<(u32, u32, Vec<u8>)> {
        let mut px = Vec::with_capacity((s.w * s.h * 4) as usize);
        unsafe {
            if let Some(v) = &s.view {
                self.ctx.GenerateMips(v);
            }
            let last = if s.view.is_some() { (s.source.w() as u32 / s.w).ilog2() } else { 0 };
            self.ctx.CopySubresourceRegion(&s.staging, 0, 0, 0, 0, &s.tex, last, None);
        }
        match &self.hdr {
            // Four halves make a pixel twice as wide.
            Some(e) if s.light => map_rows(&self.ctx, &s.staging, s.w * 2, s.h, |_, row| e.develop(row, &mut px))?,
            _ => map_rows(&self.ctx, &s.staging, s.w, s.h, |_, row| px.extend_from_slice(row))?,
        }
        let (w, h) = self.turn.seen(s.w, s.h);
        Ok((w, h, if self.turn == Turn::None { px } else { self.turn.upright(&px, s.w, s.h) }))
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        self.let_go();
    }
}

fn duplicate(output: &IDXGIOutput1, d3d: &ID3D11Device, hdr: bool) -> Result<IDXGIOutputDuplication> {
    unsafe {
        if hdr {
            // Otherwise everything brighter than a dim white would come back as white.
            let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
            if let Ok(d) = output.cast::<IDXGIOutput5>().and_then(|o| o.DuplicateOutput1(d3d, 0, &formats)) {
                return Ok(d);
            }
        }
        output.DuplicateOutput(d3d)
    }
}
