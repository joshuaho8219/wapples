//! Mac-style frames for other programs' windows: round buttons, a centred title where there is nothing
//! else, and larger corners.
//!
//! Nothing is put into the programs themselves. Each window is given a few small companions that
//! follow it about: a strip drawn like a title bar, an invisible one in the same place to take the
//! clicks, and patches over its corners. A window whose title bar is only a title has all of it
//! covered. One that keeps tabs or menus up there has just its own buttons covered. The round ones are on
//! the left everywhere: in the same row if there is nothing else, and otherwise on a bar on top of the window,
//! in the same colour. Those who do without such bars have them at the right end of the row then.
//!
//! The companions live on a thread of their own, so they keep up with a window being dragged no
//! matter what the rest of Wapples is busy with.

use crate::event::{pop, push, Btn, Ev};
use crate::geom::*;
use crate::gfx::surface::Dib;
use crate::logic::framing::*;
use crate::logic::pixels::Pixels;
use crate::logic::spot;
use crate::sys::caption::Caption;
use crate::sys::win::*;
use crate::sys::work::Reply;
use crate::ui::window::{set_cursor, show_pixels, Window};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What the rest of the program wants framed, and how.
#[derive(Clone, PartialEq, Default)]
pub struct Wanted {
    pub on: bool,
    pub wins: Vec<(isize, String)>,
    pub active: isize,
    pub dark: bool,
    /// Windows do not animate, so there is nothing to wait for.
    pub calm: bool,
    /// Windows rounds corners by itself, if only a little.
    pub round: bool,
    /// Titles are wanted, where there is room for them.
    pub titles: bool,
    /// Windows that have tabs or tools where the round buttons would be get a bar on top for them. Otherwise, the
    /// buttons go to the other end of that row.
    pub bars: bool,
    /// The desktop has a background that moves.
    pub alive: bool,
    /// What the displays leave for windows, which changes once there is room for the strips.
    pub areas: Vec<IRect>,
}

enum Msg {
    Want(Box<Wanted>),
    Font(Caption),
    Quit,
}

/// The main thread's end.
pub struct Frames {
    tid: u32,
    tx: Sender<Msg>,
    last: Wanted,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Frames {
    pub fn start(font: Caption, out: Sender<Reply>, core: isize) -> Frames {
        let (tx, rx) = channel();
        let (up, ready) = channel();
        let thread = std::thread::Builder::new()
            .name("wapples-frames".into())
            .stack_size(1024 * 1024)
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                // Peeking creates the message queue that the main thread is about to post to.
                let mut m = MSG::default();
                let _ = PeekMessageW(&mut m, None, WM_USER, WM_USER, PM_NOREMOVE);
                let _ = up.send(GetCurrentThreadId());
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                Deck::new(font, out, core).run(rx);
                CoUninitialize();
            })
            .ok();
        Frames { tid: ready.recv().unwrap_or(0), tx, last: Wanted::default(), thread }
    }

    fn tell(&self, m: Msg) {
        let _ = self.tx.send(m);
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_APP, WPARAM(0), LPARAM(0));
        }
    }

    pub fn want(&mut self, w: Wanted) {
        if w != self.last {
            self.last = w.clone();
            self.tell(Msg::Want(Box::new(w)));
        }
    }

    pub fn font(&self, f: Caption) {
        self.tell(Msg::Font(f));
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.tell(Msg::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---- Looking at other programs' windows ---------------------------------------------------------

/// How the strip sits on a window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Over a title bar that holds nothing else, this many pixels deep.
    Over(i32),
    /// On top of the window, whose own buttons are painted over: width in from the right, and height.
    Above(Option<(i32, i32)>),
    /// In the window's own title row, whose buttons are painted over in the same way. The round ones take
    /// their place or, if there is nothing to click on at the left end, go there. Then an icon or a name
    /// may be in the way, and has to be painted over up to this point.
    Within { own: (i32, i32), left: Option<i32> },
}

/// There is nothing to click on at the left end of the row, but whether there is anything to see could not
/// be told, because another window was in front of it.
const UNSEEN: i32 = -1;

/// The things that decide a window's title bar. When one changes, it needs looking at again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Form {
    zoomed: bool,
    /// Maximised without room above it for a strip.
    cramped: bool,
    /// Right at the top of what there is for windows, which is where they begin that have been snapped into place.
    snug: bool,
    full: bool,
    style: u32,
    dpi: u32,
}

impl Form {
    fn of(h: HWND) -> Form {
        let zoomed = unsafe { IsZoomed(h).as_bool() };
        let style = style(h) & (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME).0;
        // Some keep a title bar while they fill the screen, where nobody can see it.
        let full = !zoomed && on_monitor(h).is_some_and(|m| window_rect(h).covers(&m.rect));
        let snug = !zoomed && work_area(h).is_some_and(|w| frame_rect(h).t == w.t) && has_headroom(h, STRIP);
        Form { zoomed, cramped: zoomed && !has_headroom(h, STRIP), snug, full, style, dpi: unsafe { GetDpiForWindow(h) } }
    }

    /// There is room for a bar above it, which nothing else would fill.
    fn topped(&self) -> bool {
        self.zoomed && !self.cramped || self.snug
    }
}

/// What is left for windows of the screen that one is on.
fn work_area(h: HWND) -> Option<IRect> {
    let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool().then(|| m.rcWork.into())
}

fn on_monitor(h: HWND) -> Option<Monitor> {
    monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}

/// Where a window that fills the screen should be by now, if it still covers the room that has since been
/// made above it. Windows moves most of them out of the way by itself, but not every one goes along.
fn misfit(h: HWND, form: &Form) -> Option<IRect> {
    let m = on_monitor(h).filter(|_| form.cramped && !is_ours(h))?;
    let room = m.work.t - m.rect.t >= (STRIP * m.scale).round() as i32;
    let (f, o) = (frame_rect(h), window_rect(h));
    // Its edges hang over, unless it does without them.
    let b = (f.l - o.l).clamp(0, 64);
    (room && f.t < m.work.t).then(|| m.work.inflate(b))
}

/// The app did not answer in time.
struct Busy;

fn hit(h: HWND, x: i32, y: i32) -> Result<u32, Busy> {
    let at = ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as isize;
    send_timeout(h, WM_NCHITTEST, 0, at, 40).map(|c| c as u32).ok_or(Busy)
}

/// The innermost child window at a point. Explorer and Terminal keep their title bars in one.
fn child_at(h: HWND, x: i32, y: i32) -> HWND {
    let mut h = h;
    for _ in 0..8 {
        let mut p = POINT { x, y };
        let c = unsafe {
            let _ = ScreenToClient(h, &mut p);
            ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE)
        };
        if c.is_invalid() || c == h {
            break;
        }
        h = c;
    }
    h
}

/// Where the title bar ends, when Windows is the one drawing it.
fn plain_title(h: HWND) -> Option<i32> {
    if style(h) & WS_CAPTION.0 != WS_CAPTION.0 {
        return None;
    }
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(h, &mut p);
        if p.y - window_rect(h).t < GetSystemMetrics(SM_CYCAPTION) {
            return None;
        }
        if GetMenu(h).is_invalid() {
            return Some(p.y);
        }
        // A menu bar belongs to the window, not to its title.
        let mut m = MENUBARINFO { cbSize: std::mem::size_of::<MENUBARINFO>() as u32, ..Default::default() };
        if GetMenuBarInfo(h, OBJID_MENU, 0, &mut m).is_ok() && m.rcBar.bottom > m.rcBar.top {
            return Some(m.rcBar.top);
        }
        let dpi = GetDpiForWindow(h);
        let frame = if style(h) & WS_THICKFRAME.0 != 0 { SM_CYSIZEFRAME } else { SM_CYFIXEDFRAME };
        let deep: i32 = [SM_CYCAPTION, frame, SM_CXPADDEDBORDER].iter().map(|i| GetSystemMetricsForDpi(*i, dpi)).sum();
        Some((window_rect(h).t + deep).min(p.y))
    }
}

/// Whether we may tell a window what to do. A program with more rights than ours takes no orders, so its
/// own buttons have to stay. Windows lets a few harmless messages through even then, but not one that it
/// does not know, which nobody listens to.
fn takes_orders(h: HWND) -> bool {
    static PROBE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let m = *PROBE.get_or_init(|| unsafe { RegisterWindowMessageW(windows::core::w!("WapplesProbe")) });
    unsafe { PostMessageW(Some(h), m, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Whether there is nothing to click on at a point of a title bar, which then moves the window.
fn idle(h: HWND, x: i32, y: i32) -> Result<bool, Busy> {
    let title = |c: u32| matches!(c, HTCAPTION | HTSYSMENU | HTTOP);
    let c = child_at(h, x, y);
    Ok(title(hit(h, x, y)?) && (c == h || title(hit(c, x, y)?)))
}

/// How windows with a title row of their own are to be treated.
#[derive(Clone, Copy)]
struct Way {
    bars: bool,
    /// What has been found out about the left end of the row, which can no longer be seen.
    left: Option<Option<i32>>,
}

/// Work out what to do about a window's title bar. `None` is for windows best left alone, and `Above(None)`
/// for those whose own buttons cannot be found.
fn examine(h: HWND, form: &Form, k: f32, way: Way) -> Result<Option<Kind>, Busy> {
    if is_ours(h) {
        // It has buttons of its own, but maximised below a bar it fills the same space as everyone else.
        return Ok((way.bars && form.zoomed && !form.cramped).then_some(Kind::Above(None)));
    }
    let f = frame_rect(h);
    let kind = inspect(h, f, form, k, way)?;
    // What was found out while it was on the move is about other places than it seems.
    if frame_rect(h) == f {
        Ok(kind)
    } else {
        Err(Busy)
    }
}

fn inspect(h: HWND, f: IRect, form: &Form, k: f32, way: Way) -> Result<Option<Kind>, Busy> {
    let framed = form.style & (WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 != 0;
    let odd = ex_style(h) & WS_EX_TOOLWINDOW.0 != 0 || class_name(h).starts_with("Wapples");
    if form.full || odd || !framed || !takes_orders(h) || (f.w() as f32) < 150.0 * k || (f.h() as f32) < 60.0 * k {
        return Ok(None);
    }
    if let Some(y) = plain_title(h) {
        return Ok(Some(Kind::Over(y - f.t)));
    }
    // The app draws its own title bar. Ask whichever of its windows answers for the close button.
    let (top, step) = (f.t, (5.0 * k) as i32);
    let y = top + (14.0 * k) as i32;
    let x0 = f.r - (14.0 * k) as i32;
    let who = if hit(h, x0, y)? == HTCLOSE { h } else { child_at(h, x0, y) };
    if hit(who, x0, y)? != HTCLOSE {
        // It has made its own, and tells nobody where. They still look like what they are.
        return Ok(Some(match by_look(h, &f, k) {
            Some(own) if !way.bars || form.cramped => Kind::Within { own, left: None },
            own => Kind::Above(own),
        }));
    }
    let mut x = f.r - 2;
    let mut left = x;
    while x > f.r - (200.0 * k) as i32 && x > f.l {
        match hit(who, x, y)? {
            HTCLOSE | HTMAXBUTTON | HTMINBUTTON => left = x,
            _ if left == f.r - 2 => {}
            _ => break,
        }
        x -= step;
    }
    // Step back to the exact edge.
    while left > f.l && matches!(hit(who, left - 1, y)?, HTCLOSE | HTMAXBUTTON | HTMINBUTTON) {
        left -= 1;
    }
    // A title-bar child will happily answer for points below itself, so stay within it.
    let floor = (top + (64.0 * k) as i32).min(if who == h { i32::MAX } else { window_rect(who).b });
    let mut bottom = y;
    while bottom + 1 < floor && hit(who, x0, bottom + 1)? == HTCLOSE {
        bottom += 1;
    }
    let deep = bottom + 1 - top;
    // Nothing but title all the way along? Then it can be covered like any other.
    let mut free = true;
    let mut x = f.l + (10.0 * k) as i32;
    while free && x < left - step {
        for y in [top + deep / 3, top + deep * 3 / 4] {
            free &= idle(h, x, y)?;
        }
        x += (22.0 * k) as i32;
    }
    if free {
        return Ok(Some(Kind::Over(deep)));
    }
    let own = (f.r - left, deep);
    if way.bars && form.topped() {
        return Ok(Some(Kind::Above(Some(own))));
    }
    let left = match way.left {
        // A program may put something there once it has finished loading.
        Some(Some(_)) if !idle_at_left(h, &f, own, k)? => None,
        Some(known) => known,
        None => room_at_left(h, &f, own, k)?,
    };
    Ok(Some(if left.is_none() && way.bars && !form.cramped { Kind::Above(Some(own)) } else { Kind::Within { own, left } }))
}

/// Whether there is nothing to click on where the round buttons would be at the left end of a title row.
fn idle_at_left(h: HWND, f: &IRect, own: (i32, i32), k: f32) -> Result<bool, Busy> {
    let px = |v: f32| (v * k) as i32;
    for x in (px(4.0)..px(ROOM) + px(4.0)).step_by(px(9.0).max(1) as usize) {
        for y in [own.1 / 4, own.1 / 2, own.1 * 3 / 4] {
            if !idle(h, f.l + x, f.t + y)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// How much of a row has to be empty after a name to be sure that it has ended. What hides the name ends
/// a little before that, so that the colours of the row can be seen right beside it.
const GAP: f32 = 12.0;
const SHY: f32 = 4.0;

/// Whether the round buttons can go to the left end of a title row, and up to where to clear it for them.
fn room_at_left(h: HWND, f: &IRect, own: (i32, i32), k: f32) -> Result<Option<i32>, Busy> {
    let px = |v: f32| (v * k) as i32;
    let (need, mid) = (px(ROOM) + px(4.0), f.t + own.1 / 2);
    if f.w() < own.0 + need + px(140.0) || !idle_at_left(h, f, own, k)? {
        return Ok(None);
    }
    // With something in front of it, that is what would be looked at.
    let seen = |x: i32| unsafe { GetAncestor(WindowFromPoint(POINT { x: f.l + x, y: mid }), GA_ROOT) == h };
    if ![px(4.0), need / 2, need].into_iter().all(seen) {
        return Ok(Some(UNSEEN));
    }
    let from = px(4.0);
    let Some(row) = grab(irect(f.l + from, f.t, f.l + px(320.0).min(f.w() / 2), f.t + own.1)) else { return Ok(None) };
    let bare: Vec<[u8; 3]> = (0..row.h).map(|y| row.at(0, y)).map(|p| [p[0], p[1], p[2]]).collect();
    Ok(match cleared(&row, &bare, need - from, px(GAP)) {
        Some(0) => Some(0),
        // A name can reach past where clicks have been tried.
        Some(to) if idle_along(h, f.l + need, f.l + from + to, mid, k)? => Some(from + to - px(SHY)),
        _ => None,
    })
}

/// Whether there is nothing to click on along a part of a title row.
fn idle_along(h: HWND, from: i32, to: i32, y: i32, k: f32) -> Result<bool, Busy> {
    for x in (from..to).step_by(((9.0 * k) as i32).max(1) as usize) {
        if !idle(h, x, y)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Find a window's buttons by what they look like: width in from the right, and height.
fn by_look(h: HWND, f: &IRect, k: f32) -> Option<(i32, i32)> {
    let r = irect((f.r - (220.0 * k) as i32).max(f.l), f.t, f.r, (f.t + (52.0 * k) as i32).min(f.b));
    let seen = |x: f32, y: f32| unsafe {
        let p = POINT { x: f.r - (x * k) as i32, y: f.t + (y * k) as i32 };
        GetAncestor(WindowFromPoint(p), GA_ROOT) == h
    };
    // With something in front of any of it, that is what would be looked at.
    if ![12.0, 60.0, 130.0].iter().all(|x| [2.0, 18.0, 36.0].iter().all(|y| seen(*x, *y))) {
        return None;
    }
    spot::buttons(&grab(r)?, k)
}

// ---- One window's companions --------------------------------------------------------------------

struct Frame {
    target: HWND,
    form: Form,
    kind: Kind,
    k: f32,
    /// How much room there is for a bar above windows, in pixels.
    band: i32,
    title: String,
    label: Option<(i32, Pixels)>,
    /// Shows the strip; clicks pass through it to `pad`.
    art: Window,
    pad: Window,
    /// The patches over the corners: the lower two, and the upper two where no strip is in their place.
    feet: Vec<Foot>,
    /// What lies behind a corner can change by itself, and did since the last look.
    restless: bool,
    changed: bool,
    feet_on: bool,
    /// The window's visible frame, as of the last time it was followed.
    at: IRect,
    color: Option<Color>,
    /// From left to right, where a bar goes on with a window that does not have the same colour all along.
    blend: Option<Vec<[u8; 3]>>,
    cover: Option<Cover>,
    /// The same for the left end of the row. It has no width if there is nothing to hide.
    side: Option<Cover>,
    /// Its title bar was hidden behind something when it was to be looked at, so the colours may be wrong.
    unsure: bool,
    /// How often it has been looked at again because something may have turned up under the buttons.
    looks: usize,
    /// Something has, so they stay on a bar for as long as the window keeps its form.
    filled: bool,
    /// What the strip was last drawn from, to avoid drawing it again for nothing.
    drawn: Option<Drawn>,
    stamp: u32,
    shown: bool,
}

/// Width and height of the window, how far up the strip reaches, and what it looks like.
type Drawn = ((i32, i32, i32), bool, Lights, Color, u32);

/// A patch over one corner of a window.
struct Foot {
    win: Window,
    corner: Corner,
    /// Where it was last shown, and what was on it.
    shown: Option<((i32, i32), Vec<u8>)>,
}

impl Foot {
    fn new(i: usize) -> Option<Foot> {
        Some(Foot { win: Window::layered("Corner")?, corner: Corner { left: i % 2 == 0, top: i >= 2 }, shown: None })
    }

    /// Where it belongs on a window whose frame is this.
    fn at(&self, r: &IRect, rad: i32) -> (i32, i32) {
        (if self.corner.left { r.l } else { r.r - rad }, if self.corner.top { r.t } else { r.b - rad })
    }
}

/// Everything about placing a strip that follows from the window's frame.
struct Spot {
    above: i32,
    over: i32,
    margin: i32,
    radius: f32,
    native: f32,
}

/// The window that catches clicks on a strip, and is exactly as large.
const PAD: &str = "Title Bar Buttons";

impl Frame {
    fn new(h: HWND, form: Form, kind: Kind, k: f32, bars: bool, title: String) -> Option<Frame> {
        Some(Frame {
            target: h,
            form,
            kind,
            k,
            band: if bars { (STRIP * k).round() as i32 } else { 0 },
            title,
            label: None,
            art: Window::layered("Title Bar")?,
            pad: Window::catcher(PAD)?,
            feet: vec![],
            restless: false,
            changed: false,
            feet_on: false,
            at: frame_rect(h),
            color: None,
            blend: None,
            cover: None,
            side: None,
            unsure: false,
            looks: 0,
            filled: false,
            drawn: None,
            stamp: 0,
            shown: false,
        })
    }

    fn owns(&self, h: isize) -> bool {
        self.pad.id() == h
    }

    fn spot(&self, round: bool) -> Spot {
        let k = self.k;
        let (radius, native) = match (self.form.zoomed, round) {
            (true, _) => (0.0, 0.0),
            (false, true) => (CORNER * k, 8.0 * k),
            (false, false) => (CORNER_SQUARE * k, 0.0),
        };
        let (above, over) = match self.kind {
            Kind::Above(_) => (self.band, 0),
            Kind::Within { .. } => (0, 0),
            Kind::Over(h) if self.form.zoomed || self.form.snug => (if self.form.cramped { 0 } else { self.band }, h),
            // Far enough up that the window's own corners stay inside the rounder ones, but never under the
            // menu bar. A window that begins right below that is as round as Windows makes it.
            Kind::Over(h) => (((radius - native).ceil() as i32).min(self.at.t - self.ceiling()).max(0), h),
        };
        let radius = if matches!(self.kind, Kind::Over(_)) { radius.min(native + above as f32) } else { radius };
        let margin = if self.form.zoomed || matches!(self.kind, Kind::Within { .. }) { 0 } else { (24.0 * k) as i32 };
        Spot { above, over, margin, radius, native }
    }

    /// Where the menu bar ends, or the top of the screen if there is none.
    fn ceiling(&self) -> i32 {
        work_area(self.target).map_or(i32::MIN / 2, |w| w.t - self.band)
    }

    /// The strip's buttons are centred on this row, measured from the top of the strip.
    fn middle(&self, s: &Spot) -> f32 {
        match self.kind {
            Kind::Within { own, .. } => own.1 as f32 * 0.5,
            _ => (s.above + s.over) as f32 * 0.5,
        }
    }

    /// Where in the row they are.
    fn seat(&self) -> Seat {
        match self.kind {
            Kind::Within { own, left: None } => Seat::right(own.0 as f32 / self.k),
            _ => Seat::LEFT,
        }
    }

    /// The left end of the picture of the strip. In the window's own row, it only covers what it has to.
    fn art_at(&self, s: &Spot) -> (i32, i32) {
        match self.kind {
            Kind::Within { own, left: None } => (self.at.r - own.0, self.at.t),
            _ => (self.at.l - s.margin, self.at.t - s.above - s.margin),
        }
    }

    /// Whether the round buttons can go there, if there is no need or no way to look again.
    fn known(&self) -> Option<Option<i32>> {
        match self.kind {
            Kind::Within { left, .. } => Some(left),
            _ => self.filled.then_some(None),
        }
    }

    /// What has been found out about the left end of the window's own row.
    fn left(&self) -> Option<i32> {
        match self.kind {
            Kind::Within { left, .. } => left,
            _ => None,
        }
    }

    /// Everything that was drawn for what the window was before.
    fn forget(&mut self) {
        (self.label, self.cover, self.side, self.blend) = (None, None, None, None);
        self.looks = 0;
        self.stamp += 1;
        // The place for clicks has to be cut out anew.
        self.pad.rect = IRect::default();
    }

    fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            self.feet_on = false;
            for w in [&self.pad, &self.art].into_iter().chain(self.feet.iter().map(|f| &f.win)) {
                unsafe {
                    let _ = ShowWindow(w.hwnd, SW_HIDE);
                }
            }
        }
    }

    /// Take away the corner patches, which only suit a window at rest.
    fn drop_feet(&mut self) {
        if std::mem::take(&mut self.feet_on) {
            for f in &self.feet {
                unsafe {
                    let _ = ShowWindow(f.win.hwnd, SW_HIDE);
                }
            }
        }
    }

    /// Put the companions where they belong: around the window, and directly above it in the pile.
    fn place(&mut self, round: bool) {
        let s = self.spot(round);
        let (r, art) = (self.at, self.art_at(&s));
        let rad = (if round { CORNER } else { CORNER_SQUARE } * self.k).round() as i32;
        // (window, x, y, size where it is not set along with the contents)
        let mut all = vec![(self.pad.hwnd, r.l, r.t - s.above, Some((r.w(), s.above + s.over.max(self.cover_h()))))];
        if self.feet_on {
            all.extend(self.feet.iter().map(|f| (f.win.hwnd, f.at(&r, rad))).map(|(h, at)| (h, at.0, at.1, None)));
        }
        all.push((self.art.hwnd, art.0, art.1, None));
        unsafe {
            let prev = |h: HWND| GetWindow(h, GW_HWNDPREV).ok().filter(|p| !p.is_invalid());
            let mut up = prev(self.target);
            let stacked = all.iter().rev().all(|w| {
                let ok = up == Some(w.0);
                up = prev(w.0);
                ok
            });
            let top = ex_style(self.target) & WS_EX_TOPMOST.0 != 0;
            let mut after = None;
            if !stacked {
                let mine = |w: &HWND| [self.pad.hwnd, self.art.hwnd].contains(w) || self.feet.iter().any(|f| f.win.hwnd == *w);
                let mut p = prev(self.target);
                while let Some(w) = p.filter(mine) {
                    p = prev(w);
                }
                // Going in after a topmost window would make these topmost as well.
                let under = p.filter(|p| top || ex_style(*p) & WS_EX_TOPMOST.0 == 0);
                after = Some(under.unwrap_or(if top { HWND_TOPMOST } else { HWND_TOP }));
            }
            let put = |first: Option<HWND>| -> windows::core::Result<()> {
                let mut after = first;
                for (w, x, y, size) in &all {
                    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING | SWP_SHOWWINDOW | SWP_NOREDRAW;
                    if size.is_none() {
                        flags |= SWP_NOSIZE;
                    }
                    if first.is_none() {
                        flags |= SWP_NOZORDER;
                    }
                    let (cx, cy) = size.unwrap_or((0, 0));
                    SetWindowPos(*w, after, *x, *y, cx, cy, flags)?;
                    after = after.map(|_| *w);
                }
                Ok(())
            };
            if let Err(e) = put(after) {
                // Windows will not have ours put right under a window that belongs to an administrator. So
                // they go in under their own, which then takes one step back: the same order in the end.
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS;
                let last = all.last().map(|w| w.0);
                if put(Some(self.target)).and_then(|_| SetWindowPos(self.target, last, 0, 0, 0, 0, flags)).is_err() {
                    crate::log!("placing a title strip: {e}");
                    return;
                }
            }
        }
        self.shown = true;
        self.shape_pad(&s);
    }

    fn cover_h(&self) -> i32 {
        match self.kind {
            Kind::Above(Some(own)) | Kind::Within { own, .. } => own.1,
            _ => 0,
        }
    }

    /// Clicks are taken by the strip, by what covers the old buttons and by the new ones, and by nothing in
    /// between.
    fn shape_pad(&mut self, s: &Spot) {
        let size = irect(0, 0, self.at.w(), s.above + s.over.max(self.cover_h()));
        if self.pad.rect == size {
            return;
        }
        self.pad.rect = size;
        unsafe {
            let all = CreateRectRgn(0, 0, size.r, s.above + s.over);
            let add = |r: IRect| {
                let more = CreateRectRgn(r.l, r.t, r.r, r.b);
                CombineRgn(Some(all), Some(all), Some(more), RGN_OR);
                let _ = DeleteObject(more.into());
            };
            if let Kind::Above(Some((w, h))) | Kind::Within { own: (w, h), .. } = self.kind {
                add(irect(size.r - w, s.above, size.r, s.above + h));
            }
            if let Kind::Within { own: (_, h), left: Some(_) } = self.kind {
                add(irect(0, 0, (ROOM * self.k) as i32, h));
            }
            // Windows owns the region from here on.
            SetWindowRgn(self.pad.hwnd, Some(all), false);
        }
    }

    /// Look at the colours on screen around the window's own title bar, to match them. Returns true if they
    /// are different now.
    fn sample(&mut self) -> bool {
        self.stretch();
        let Some((color, cover, side)) = self.colors() else {
            self.unsure = true;
            return false;
        };
        self.unsure = false;
        let blend = self.top();
        let new = (color, &cover, &side, &blend) != (self.color, &self.cover, &self.side, &self.blend);
        if new {
            (self.color, self.cover, self.side, self.blend) = (color, cover, side, blend);
            self.stamp += 1;
        }
        new
    }

    /// The colours along the top of a window that has a bar above it, if they change from left to right.
    fn top(&self) -> Option<Vec<[u8; 3]>> {
        let Kind::Above(own) = self.kind else { return None };
        // Its first row or two belong to the hairline around it, and its corners may be round.
        let (r, y) = (self.at, self.at.t + (2.0 * self.k) as i32);
        let inset = ((if self.form.zoomed { 3.0 } else { 10.0 }) * self.k) as i32;
        let (from, to) = (r.l + inset, r.r - own.map_or(inset, |o| o.0));
        if to - from < 50 || ![0.02, 0.25, 0.5, 0.75, 0.98].iter().all(|t| self.seen(from + ((to - from) as f32 * t) as i32, y)) {
            return None;
        }
        let row = blended(&grab(irect(from, y, to, y + 1))?.data)?;
        // What has been left out looks like what is next to it.
        let (first, last) = (row[0], row[row.len() - 1]);
        let ends = ((from - r.l) as usize, (r.r - to) as usize);
        Some([vec![first; ends.0], row, vec![last; ends.1]].concat())
    }

    /// Where the window's own row can be seen past what was cleared at its left end.
    fn past(&self, to: i32) -> i32 {
        to.max((ROOM * self.k) as i32) + 2
    }

    /// A name at the left end of the row may be longer now, and stick out from under what hides it. If there
    /// is no end to it, the buttons have to go to the other side.
    fn stretch(&mut self) {
        let (Kind::Within { own, left: Some(to @ 0..) }, Some(side)) = (self.kind, &self.side) else { return };
        let (r, from, px) = (self.at, self.past(to), |v: f32| (v * self.k) as i32);
        let (end, mid) = ((from + px(260.0)).min(r.w() - own.0), r.t + own.1 / 2);
        if end - from < px(GAP) || side.rows.len() != own.1 as usize || !self.seen(r.l + from, mid) {
            return;
        }
        let Some(row) = grab(irect(r.l + from, r.t, r.l + end, r.t + own.1)) else { return };
        // All of the row may have another colour by now, which says nothing about a name.
        let same = |y: usize| (0..3).all(|c| row.at(0, y as u32)[c].abs_diff(side.rows[y][c]) <= 9);
        if !same(3) || !same(side.rows.len() - 3) {
            return;
        }
        let left = match cleared(&row, &side.rows, 0, px(GAP)) {
            Some(0) => return,
            Some(more) => match idle_along(self.target, r.l + from, r.l + from + more, mid, self.k) {
                Ok(idle) => idle.then_some(from + more - px(SHY)),
                Err(Busy) => return,
            },
            None => None,
        };
        self.reseat(left);
    }

    /// The round buttons were put at the left end of the row before it could be seen. Now that it can, apart
    /// from what is under them, clear away what shows beside them, or have them go to the other side.
    fn unveil(&mut self) {
        let Kind::Within { own, left: Some(UNSEEN) } = self.kind else { return };
        let (r, from, px) = (self.at, self.past(0), |v: f32| (v * self.k) as i32);
        let (end, mid, step) = ((from + px(260.0)).min(r.w() - own.0), r.t + own.1 / 2, px(10.0).max(1));
        // Only as far as nothing is in front of it.
        let clear = (from..end).step_by(step as usize).take_while(|x| self.seen(r.l + x, mid)).last().map_or(from, |x| (x + step).min(end));
        if clear - from < px(GAP) * 2 {
            return;
        }
        let Some(row) = grab(irect(r.l + from, r.t, r.l + clear, r.t + own.1)) else { return };
        let left = match begins(&row, px(GAP)) {
            Some(more) => match idle_along(self.target, r.l + from, r.l + from + more, mid, self.k) {
                Ok(idle) => idle.then_some(if more > 0 { from + more + px(SHY) } else { from }),
                Err(Busy) => return,
            },
            // The rest of it may still show.
            None if clear < end => return,
            None => None,
        };
        self.reseat(left);
    }

    /// Have the buttons somewhere else, or clear the window's own row further for them.
    fn reseat(&mut self, to: Option<i32>) {
        if let Kind::Within { own, .. } = self.kind {
            self.filled = to.is_none();
            self.kind = if self.filled && self.band > 0 { Kind::Above(Some(own)) } else { Kind::Within { own, left: to } };
            self.forget();
        }
    }

    /// Something may have turned up under the buttons at the left end that was not there when they were put
    /// there. Then they have to go to the other side.
    fn recheck(&mut self) -> bool {
        let Kind::Within { own, left: Some(_) } = self.kind else { return false };
        let filled = idle_at_left(self.target, &self.at, own, self.k).is_ok_and(|idle| !idle);
        if filled {
            self.reseat(None);
            self.sample();
        }
        filled
    }

    /// Whether there is nothing in front of the window at a point of the screen.
    fn seen(&self, x: i32, y: i32) -> bool {
        unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == self.target }
    }

    /// Whether the left end of the row can be seen at last, apart from what has been put there.
    fn revealed(&self) -> bool {
        let Kind::Within { own, left: Some(UNSEEN) } = self.kind else { return false };
        let at = |x: f32| unsafe { WindowFromPoint(POINT { x: self.at.l + (x * self.k) as i32, y: self.at.t + own.1 / 2 }) };
        [4.0, ROOM * 0.5, ROOM + 4.0].into_iter().map(at).all(|w| w == self.pad.hwnd || unsafe { GetAncestor(w, GA_ROOT) } == self.target)
    }

    /// The strip's colour, and what to cover the window's own buttons and the left end of its row with.
    /// Nothing while there is something in front of the place to look at.
    fn colors(&self) -> Option<(Option<Color>, Option<Cover>, Option<Cover>)> {
        let r = self.at;
        let column = |x: i32, h: i32| -> Option<Vec<[u8; 3]>> {
            let px = self.seen(x, r.t + h / 2).then(|| grab(irect(x, r.t, x + 1, r.t + h))).flatten()?;
            Some(px.data.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect())
        };
        // The top row or two belong to the window's own hairline.
        let tone = |rows: &[[u8; 3]]| {
            let c = rows[((5.0 * self.k) as usize).min(rows.len() - 1)];
            hex((c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32)
        };
        match self.kind {
            Kind::Above(b) => {
                let (w, h) = b.unwrap_or(((24.0 * self.k) as i32, (30.0 * self.k) as i32));
                let mut rows = column(r.r - w - 3, h)?;
                rows[0] = rows[2.min(rows.len() - 1)];
                Some((Some(tone(&rows)), b.map(|(w, _)| Cover { w, rows }), None))
            }
            Kind::Within { own: (w, h), left } => {
                let rows = column(r.r - w - 3, h)?;
                let side = match left {
                    Some(to) => Some(Cover { w: to.max(0), rows: column(r.l + self.past(to), h)? }),
                    None => None,
                };
                let color = tone(side.as_ref().map_or(&rows, |s| &s.rows));
                Some((Some(color), Some(Cover { w, rows }), side))
            }
            Kind::Over(h) => {
                // Blend into whatever comes right under the title, if that is one plain colour.
                let (y, inset) = (r.t + h + (3.0 * self.k) as i32, (10.0 * self.k) as i32);
                if y >= r.b || ![0.2, 0.5, 0.8].iter().all(|t| self.seen(r.l + (r.w() as f32 * t) as i32, y)) {
                    return None;
                }
                let px = grab(irect(r.l + inset, y, r.r - inset, y + 1))?;
                Some((prevailing(&px.data), None, None))
            }
        }
    }

    /// Covers the window's own buttons in any case, if need be in the colour of the strip.
    fn cover(&self, strip: Color) -> Option<Cover> {
        let (Kind::Above(Some((w, h))) | Kind::Within { own: (w, h), .. }) = self.kind else { return None };
        let c = |v: f32| (v * 255.0).round() as u8;
        let fits = self.cover.clone().filter(|c| (c.w, c.rows.len() as i32) == (w, h));
        Some(fits.unwrap_or_else(|| Cover { w, rows: vec![[c(strip.b), c(strip.g), c(strip.r)]; h as usize] }))
    }

    /// Round the corners further that have no strip over them, continuing what is on screen just outside
    /// them. Nothing continues a background that moves, so there the window keeps the corners that Windows
    /// gives it.
    fn round_feet(&mut self, round: bool, alive: bool) -> bool {
        (self.restless, self.changed) = (false, false);
        let r = self.at;
        let rad = (if round { CORNER } else { CORNER_SQUARE } * self.k).round() as i32;
        let (screen, work) = on_monitor(self.target).map(|m| (m.rect, m.work)).unwrap_or_default();
        let around = |top: bool| {
            let y = if top { r.t } else { r.b };
            irect(r.l - rad, y - rad, r.r + rad, y + rad)
        };
        if self.form.zoomed || !screen.covers(&around(false)) {
            return false;
        }
        let upper = matches!(self.kind, Kind::Within { .. }) && screen.covers(&around(true));
        let count = if upper { 4 } else { 2 };
        // The desktop stays as it is, but another window may change at any time.
        let ys = if upper { vec![r.b + 2, r.t - 3] } else { vec![r.b + 2] };
        let bare: Vec<bool> = ys.iter().flat_map(|y| [r.l - 3, r.r + 2].map(|x| bare(self.target, x, *y))).collect();
        if alive && bare.contains(&true) {
            return false;
        }
        self.restless = bare.contains(&false);
        let dark = self.color.is_some_and(|c| c.luma() < 0.5);
        let rim = if dark { Color::WHITE.alpha(0.14) } else { Color::BLACK.alpha(0.16) };
        self.feet.truncate(count);
        while self.feet.len() < count {
            let Some(f) = Foot::new(self.feet.len()) else { return false };
            self.feet.push(f);
        }
        // Every look at the screen waits for the compositor, however small it is. So both corners at a time.
        let (Some(low), high) = (grab(around(false)), upper.then(|| grab(around(true))).flatten()) else { return false };
        for f in &mut self.feet {
            let c = f.corner;
            let Some(row) = (if c.top { high.as_ref() } else { Some(&low) }) else { return false };
            let px = cut(row, if c.left { 0 } else { r.w() }, 2 * rad);
            // Further up there may be the menu bar, which is not what is behind the window.
            let beyond = if c.top && work.t > screen.t { (r.t - work.t).clamp(0, rad) } else { rad };
            let (p, at) = (patch(&px, rad, c, beyond, rim), f.at(&r, rad));
            if f.shown.as_ref() != Some(&(at, p.data.clone())) {
                show_pixels(f.win.hwnd, &p, at);
                f.shown = Some((at, p.data));
                self.changed = true;
            }
        }
        true
    }
}

/// Whether there is nothing but the desktop behind a window at a point of the screen.
fn bare(target: HWND, x: i32, y: i32) -> bool {
    let mut h = target;
    for _ in 0..1000 {
        let Some(next) = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok().filter(|h| !h.is_invalid()) else { break };
        h = next;
        if !unsafe { IsWindowVisible(h).as_bool() } || !window_rect(h).contains(x, y) || is_cloaked(h) {
            continue;
        }
        match class_name(h).as_str() {
            "WapplesDesktop" | "Progman" | "WorkerW" => return true,
            // The shadow around another window's strip is larger than the strip itself.
            "WapplesSurface" if window_text(h) != PAD => {}
            _ => return false,
        }
    }
    true
}

/// A square of a picture that is exactly as high, this far from its left end.
fn cut(p: &Pixels, x: i32, side: i32) -> Pixels {
    let (w, x, n) = (p.w as usize * 4, x as usize * 4, side as usize * 4);
    Pixels { w: side as u32, h: p.h, data: p.data.chunks_exact(w).flat_map(|row| &row[x..x + n]).copied().collect() }
}

/// Copy part of the screen.
fn grab(r: IRect) -> Option<Pixels> {
    let d = Dib::new(r.w(), r.h()).ok()?;
    d.grab_screen(r).ok()?;
    Some(Pixels { w: r.w() as u32, h: r.h() as u32, data: d.pixels().to_vec() })
}

/// Corner radius, and the smaller one used where Windows draws square corners for it to cover.
const CORNER: f32 = 18.0;
const CORNER_SQUARE: f32 = 12.0;

// ---- The thread ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Later {
    /// Work out a window's title bar, perhaps again.
    Examine,
    Sample,
    /// A program that is still loading may put something where the round buttons are.
    Filled,
    /// The corners of every window.
    Feet,
    /// Those of this one, or whether what is behind them has changed.
    Foot,
    Fresh,
    /// The pointer has rested on the green button.
    Tile,
    /// The order of windows may have changed since it was last looked at.
    Order,
    /// So may what is behind the corners.
    Corners,
}

struct Press {
    target: isize,
    button: Option<Button>,
    at: (i32, i32),
}

/// A window being moved or made taller by its strip.
struct Drag {
    target: isize,
    /// Where the pointer was, and the whole window, when it began.
    from: (i32, i32),
    rect: IRect,
    /// The top edge or one of its corners, or nothing when the window is moving.
    edge: Option<u32>,
    /// The part of the screen it would fill if let go now.
    zone: Option<(Zone, IRect)>,
    /// Where it was last told to go. It gets there in its own time.
    sent: (i32, i32),
}

impl Drag {
    /// Give the last step a moment to arrive, so that it does not undo what comes next.
    fn arrive(&self) {
        let h = hw(self.target);
        for _ in 0..12 {
            let r = window_rect(h);
            if (r.l, r.t) == self.sent {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone {
    Fill,
    Half(bool),
    /// On the left, and at the top.
    Quarter(bool, bool),
}

/// What a window dropped at the edge of the screen should fill. Part of what is kept free at the top may be
/// for bars on windows, this high.
fn zone_at(m: &Monitor, band: i32, x: i32, y: i32) -> Option<(Zone, IRect)> {
    let (w, r) = (m.work, m.rect);
    let (mx, my) = (w.l + w.w() / 2, w.t + w.h() / 2);
    let (left, right, near) = (x <= r.l + 1, x >= r.r - 2, r.h() / 5);
    if left || right {
        let (l, e) = if left { (w.l, mx) } else { (mx, w.r) };
        return Some(if y < r.t + near {
            (Zone::Quarter(left, true), irect(l, w.t, e, my))
        } else if y > r.b - near {
            (Zone::Quarter(left, false), irect(l, my, e, w.b))
        } else {
            (Zone::Half(left), irect(l, w.t, e, w.b))
        });
    }
    // Anywhere on the menu bar, or right at the top where there is none.
    (y < r.t + (w.t - r.t - band).max(2)).then_some((Zone::Fill, w))
}

struct Deck {
    want: Wanted,
    /// The window in use according to the main thread, which may be one without a strip.
    told: isize,
    frames: Vec<Frame>,
    /// Windows left alone, with what they looked like when that was decided.
    plain: HashMap<isize, Form>,
    tries: HashMap<isize, u8>,
    /// Windows whose own buttons have not been found, and that keep them for now.
    lost: std::collections::HashSet<isize>,
    /// Windows that have been asked to make room, which is done once.
    asked: std::collections::HashSet<isize>,
    fixed: Vec<HWINEVENTHOOK>,
    /// Position changes, by the thread a window belongs to. Watching everything would wake this
    /// thread for every movement of the mouse.
    watch: HashMap<u32, [HWINEVENTHOOK; 2]>,
    font: Caption,
    out: Sender<Reply>,
    core: isize,
    moving: isize,
    hover: Option<(isize, Option<Button>, bool)>,
    /// Where the pointer was when it last brought up the tiling menu. It has to move to do so again, or
    /// the menu would be back as soon as it is dismissed.
    offered: (i32, i32),
    press: Option<Press>,
    drag: Option<Drag>,
    /// Shows where a dragged window would go.
    ghost: Option<Window>,
    later: Vec<(f64, isize, Later)>,
    /// How many looks at the corners in a row have found nothing new.
    lull: i32,
    /// How many seconds the last round of looking at the corners has taken so far.
    spent: f64,
    sprites: HashMap<(u32, u32), Rc<Pixels>>,
    quit: bool,
}

thread_local! {
    static WATCHED: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(vec![]) };
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    if event < EVENT_OBJECT_DESTROY || WATCHED.with(|w| w.borrow().contains(&id(h))) {
        push(0, Ev::WinEvent { event, hwnd: id(h) });
    }
}

fn hook(lo: u32, hi: u32, tid: u32) -> HWINEVENTHOOK {
    unsafe { SetWinEventHook(lo, hi, None, Some(on_event), 0, tid, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) }
}

fn left_button_down() -> bool {
    unsafe {
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(vk.0 as i32) < 0
    }
}

impl Deck {
    fn new(font: Caption, out: Sender<Reply>, core: isize) -> Deck {
        let fixed = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        Deck {
            want: Wanted::default(),
            told: 0,
            frames: vec![],
            plain: HashMap::new(),
            tries: HashMap::new(),
            lost: Default::default(),
            asked: Default::default(),
            fixed: fixed.iter().map(|&(a, b)| hook(a, b, 0)).collect(),
            watch: HashMap::new(),
            font,
            out,
            core,
            moving: 0,
            hover: None,
            offered: (i32::MIN, 0),
            press: None,
            drag: None,
            ghost: None,
            later: vec![],
            lull: 0,
            spent: 0.0,
            sprites: HashMap::new(),
            quit: false,
        }
    }

    fn after(&mut self, secs: f64, h: isize, what: Later) {
        self.later.retain(|l| (l.1, l.2) != (h, what));
        self.later.push((now() + secs, h, what));
    }

    fn run(mut self, rx: Receiver<Msg>) {
        while !self.quit {
            let next = self.later.iter().map(|l| l.0).min_by(f64::total_cmp);
            let ms = next.map_or(INFINITE, |t| ((t - now()).max(0.0) * 1000.0).ceil() as u32);
            unsafe {
                MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Want(w) => self.sync(*w),
                    Msg::Font(f) => {
                        self.font = f;
                        self.frames.iter_mut().for_each(|f| {
                            f.label = None;
                            f.stamp += 1;
                        });
                        self.draw_all();
                    }
                    Msg::Quit => self.quit = true,
                }
            }
            // A window being dragged reports every step. Only where it is now matters.
            let mut moved: Vec<isize> = vec![];
            while let Some((h, ev)) = pop() {
                match ev {
                    Ev::WinEvent { event: EVENT_OBJECT_LOCATIONCHANGE, hwnd } => {
                        if !moved.contains(&hwnd) {
                            moved.push(hwnd);
                        }
                    }
                    Ev::WinEvent { event, hwnd } => self.win_event(event, hwnd),
                    ev => self.pointer(h, ev),
                }
            }
            for h in moved {
                self.follow(h);
            }
            // One thing at a time, so that a window on the move never has to wait for long, and the corners last:
            // every look at the screen takes a while, and there can be many of them.
            let (now, last) = (now(), |l: &(f64, isize, Later)| matches!(l.2, Later::Foot | Later::Fresh));
            let due = (0..self.later.len()).filter(|i| self.later[*i].0 <= now);
            let next = due.min_by(|a, b| {
                let (a, b) = (&self.later[*a], &self.later[*b]);
                last(a).cmp(&last(b)).then(a.0.total_cmp(&b.0))
            });
            if let Some(i) = next {
                let (_, h, what) = self.later.remove(i);
                self.due(h, what);
            }
        }
        for h in self.fixed.drain(..).chain(self.watch.drain().flat_map(|w| w.1)) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }

    fn find(&self, h: isize) -> Option<usize> {
        self.frames.iter().position(|f| id(f.target) == h)
    }

    /// The main thread has a new idea of which windows there are.
    fn sync(&mut self, w: Wanted) {
        let steady = self.told == w.active;
        self.told = w.active;
        let old = std::mem::replace(&mut self.want, w);
        let want = self.want.clone();
        let listed = |h: isize| want.on && want.wins.iter().any(|w| w.0 == h);
        if old.bars != want.bars {
            // Everything is to be done differently, so every window has to be looked at as it is.
            self.frames.clear();
            self.plain.clear();
            self.tries.clear();
        }
        let before = self.frames.len();
        self.frames.retain(|f| listed(id(f.target)));
        if self.frames.len() < before {
            self.uncover();
        }
        self.plain.retain(|h, _| listed(*h));
        self.tries.retain(|h, _| listed(*h));
        self.lost.retain(|h| listed(*h));
        self.asked.retain(|h| listed(*h));
        self.later.retain(|l| listed(l.1) || matches!(l.2, Later::Order | Later::Corners | Later::Feet));
        if !want.on {
            self.hover = None;
            self.press = None;
        }
        for (h, title) in want.wins.iter().filter(|_| want.on) {
            match self.find(*h) {
                Some(i) => {
                    let f = &mut self.frames[i];
                    if f.title != *title {
                        f.title = title.clone();
                        f.label = None;
                        f.stamp += 1;
                        // New contents often come with new colours.
                        self.after(0.25, *h, Later::Sample);
                    }
                }
                None => {
                    let form = Form::of(hw(*h));
                    let late = !self.asked.contains(h) && misfit(hw(*h), &form).is_some();
                    let same = self.plain.get(h).is_some_and(|f| *f == form) && !late;
                    if !same && !self.later.iter().any(|l| (l.1, l.2) == (*h, Later::Examine)) {
                        // What was on it until now may still show for a moment.
                        self.after(if old.bars != want.bars { 0.3 } else { 0.0 }, *h, Later::Examine);
                    }
                }
            }
        }
        let look = |w: &Wanted| (w.on, w.dark, w.calm, w.round, w.titles);
        if old.alive != want.alive {
            self.after(0.1, 0, Later::Feet);
        }
        if old.titles != want.titles {
            self.frames.iter_mut().for_each(|f| (f.label, f.stamp) = (None, f.stamp + 1));
        }
        if steady && look(&old) == look(&want) && old.wins.iter().map(|w| w.0).eq(want.wins.iter().map(|w| w.0)) {
            // Nothing new but titles.
            self.want.active = old.active;
            self.draw_all();
            return;
        }
        if old.dark != want.dark || old.round != want.round {
            for h in self.frames.iter().map(|f| id(f.target)).collect::<Vec<_>>() {
                self.after(0.6, h, Later::Sample);
            }
        }
        self.want.active = old.active;
        self.refocus();
        self.rewatch();
        self.draw_all();
        for f in self.frames.iter_mut().filter(|f| f.shown) {
            f.place(want.round);
        }
    }

    /// Listen to the threads of the windows being followed, and no others.
    fn rewatch(&mut self) {
        let hs: Vec<isize> = if self.want.on { self.want.wins.iter().map(|w| w.0).collect() } else { vec![] };
        let tids: Vec<u32> = hs.iter().map(|h| window_pid(hw(*h)).1).filter(|t| *t != 0).collect();
        self.watch.retain(|t, hooks| {
            let keep = tids.contains(t);
            if !keep {
                hooks.iter().for_each(|h| unsafe {
                    let _ = UnhookWinEvent(*h);
                });
            }
            keep
        });
        for t in tids {
            self.watch.entry(t).or_insert_with(|| {
                [hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, t), hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, t)]
            });
        }
        WATCHED.with(|w| *w.borrow_mut() = hs);
    }

    fn win_event(&mut self, event: u32, h: isize) {
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                self.refocus();
                self.uncover();
                // Windows says so before it has finished bringing the window to the front.
                self.after(0.03, 0, Later::Order);
                self.after(0.20, 1, Later::Order);
                // There may be another window behind some corners now.
                self.after(0.30, 0, Later::Feet);
                if self.lost.contains(&h) {
                    // All of it can be seen at last.
                    self.after(0.40, h, Later::Examine);
                }
            }
            EVENT_SYSTEM_MOVESIZESTART => {
                self.moving = h;
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                self.moving = 0;
                self.follow(h);
                self.uncover();
                self.keep_clear(h);
                self.after(0.10, h, Later::Feet);
            }
            EVENT_SYSTEM_MINIMIZESTART | EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY => {
                if let Some(i) = self.find(h) {
                    self.frames[i].hide();
                }
                self.uncover();
            }
            EVENT_SYSTEM_MINIMIZEEND | EVENT_OBJECT_SHOW => self.settle(h),
            _ => {}
        }
    }

    /// Which of the windows with a strip has the focus.
    fn in_use(&self) -> isize {
        let fg = unsafe { GetForegroundWindow() };
        // Bringing a dialog forward brings the window it belongs to along with it.
        let root = unsafe { id(GetAncestor(fg, GA_ROOTOWNER)) };
        // While one of our own panels is open, whatever was in use still is. Settings are no panel.
        let panel = || window_pid(fg).0 == std::process::id() && class_name(fg) != "WapplesDesktop" && !is_app_window(fg);
        match self.find(id(fg)).or_else(|| self.find(root)) {
            Some(i) => id(self.frames[i].target),
            None if panel() => self.want.active,
            None => 0,
        }
    }

    /// See which window has the focus, and put every strip back directly above its own window.
    fn refocus(&mut self) {
        let (old, new) = (self.want.active, self.in_use());
        for f in self.frames.iter_mut().filter(|f| f.shown) {
            f.place(self.want.round);
        }
        if new != old {
            self.want.active = new;
            self.activated(old);
            self.activated(new);
        }
    }

    /// Redraw a strip for having gained or lost the focus. Its window changes colour a moment later.
    fn activated(&mut self, h: isize) {
        if let Some(i) = self.find(h) {
            self.draw(i);
            self.after(0.15, h, Later::Sample);
            if matches!(self.frames[i].kind, Kind::Above(None)) {
                self.after(0.4, h, Later::Examine);
            }
        }
    }

    /// A window changed its state. Wait for Windows' animation, then look at it afresh.
    fn settle(&mut self, h: isize) {
        if let Some(i) = self.find(h) {
            self.frames[i].hide();
            self.after(if self.want.calm { 0.02 } else { 0.27 }, h, Later::Examine);
        }
    }

    fn follow(&mut self, h: isize) {
        let Some(i) = self.find(h) else {
            if self.plain.get(&h).is_some_and(|f| *f != Form::of(hw(h))) {
                // Nothing was to be done about it as it was, but that may be different now.
                self.plain.remove(&h);
                self.after(if self.want.calm { 0.02 } else { 0.27 }, h, Later::Examine);
            }
            return;
        };
        let t = self.frames[i].target;
        if self.drag.as_ref().is_some_and(|d| d.target == h) {
            // Every step was ours, and the strip has been moved already.
            return;
        }
        if unsafe { IsIconic(t).as_bool() } {
            self.frames[i].hide();
            return;
        }
        let (form, old) = (Form::of(t), self.frames[i].form);
        if (Form { snug: old.snug, ..form }) != old {
            self.settle(h);
            return;
        }
        // On its way, a window may pass by where snapped ones begin. That matters once it stays there.
        if form != old && self.moving != h {
            self.after(0.02, h, Later::Examine);
        }
        let (r, f) = (frame_rect(t), &mut self.frames[i]);
        if r == f.at || !f.shown {
            return;
        }
        let jumped = (r.w() - f.at.w()).abs() > 8 && (r.h() - f.at.h()).abs() > 8 && self.moving != h;
        if jumped && !self.want.calm {
            // Snapped into place, which Windows animates.
            self.settle(h);
            return;
        }
        let (round, size) = (self.want.round, r.w());
        let (was, resized) = (f.spot(round).above, size != f.at.w());
        f.at = r;
        f.drop_feet();
        // Close to the menu bar, the strip reaches less far up.
        if resized || f.spot(round).above != was {
            self.draw(i);
        }
        self.frames[i].place(round);
        self.uncover();
        self.after(0.16, h, Later::Feet);
    }

    /// Keep the strip out from under the menu bar.
    fn keep_clear(&mut self, h: isize) {
        let Some(f) = self.find(h).map(|i| &self.frames[i]).filter(|f| !f.form.zoomed) else { return };
        let r = frame_rect(f.target);
        let Some(m) = on_monitor(f.target) else { return };
        if window_rect(f.target).covers(&m.rect) {
            // It wants all of the screen, and its title bar is not supposed to be seen.
            return self.after(0.02, h, Later::Examine);
        }
        // The top of the work area already leaves room for a bar, which only some windows have.
        let least = if matches!(f.kind, Kind::Above(_)) { m.work.t } else { m.work.t - f.band };
        if m.work.t > m.rect.t && r.t < least && r.b > least {
            let (o, by) = (window_rect(f.target), least - r.t);
            // One that has just enough room has to become smaller, rather than reach below the dock.
            let over = if f.form.style & WS_THICKFRAME.0 != 0 { (r.b + by - m.work.b).clamp(0, by) } else { 0 };
            unsafe {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(f.target, None, o.l, o.t + by, o.w(), o.h() - over, flags);
            }
        }
    }

    fn due(&mut self, h: isize, what: Later) {
        match what {
            Later::Examine => self.examine(h),
            Later::Sample => {
                if let Some(i) = self.find(h).filter(|i| self.frames[*i].shown) {
                    let was = self.frames[i].kind;
                    if self.frames[i].revealed() {
                        self.frames[i].unveil();
                        self.frames[i].place(self.want.round);
                        self.draw(i);
                    }
                    if self.frames[i].recheck() {
                        self.frames[i].place(self.want.round);
                        self.draw(i);
                    }
                    let kind = self.frames[i].kind;
                    let news = self.frames[i].sample();
                    if self.frames[i].kind != kind {
                        self.frames[i].place(self.want.round);
                    }
                    if news {
                        self.draw(i);
                        self.after(0.05, h, Later::Feet);
                    }
                    if self.frames[i].unsure {
                        // Mostly something happens before that. See `uncover`.
                        self.after(4.0, h, Later::Sample);
                    }
                    self.rise(i, was);
                }
            }
            Later::Filled => {
                self.due(h, Later::Sample);
                self.watch_left(h);
            }
            Later::Feet => self.feet(),
            Later::Foot | Later::Fresh => {
                let t = now();
                self.foot(h, what == Later::Fresh);
                self.spent += now() - t;
            }
            Later::Order => self.refocus(),
            Later::Corners => self.freshen(),
            Later::Tile => {
                if let Some((t, Some(Button::Zoom), _)) = self.hover.filter(|v| v.0 == h) {
                    self.offered = cursor();
                    if let Some(i) = self.find(t) {
                        let (f, s) = (&self.frames[i], self.frames[i].spot(self.want.round));
                        let x = f.at.l + (f.seat().at(Button::Zoom, f.at.w() as f32 / f.k) * f.k) as i32;
                        let y = f.at.t - s.above + f.middle(&s) as i32;
                        let d = (9.0 * f.k) as i32;
                        let _ = self.out.send(Reply::Tile { hwnd: t, at: irect(x - d, y - d, x + d, y + d) });
                        crate::sys::core::wake(self.core);
                    }
                }
            }
        }
    }

    /// The buttons of a window were in its own row, and something has turned up there. So it has got a bar by now, and
    /// has to make room for that.
    fn rise(&mut self, i: usize, was: Kind) {
        if matches!((was, self.frames[i].kind), (Kind::Within { .. }, Kind::Above(_))) {
            let h = id(self.frames[i].target);
            self.keep_clear(h);
            self.after(0.05, h, Later::Examine);
        }
    }

    /// What is being done about a window that has not changed its form since, if that hides its buttons.
    fn covered(&self, h: isize, form: &Form) -> Option<Kind> {
        let f = self.find(h).map(|i| &self.frames[i])?;
        (f.form == *form && f.shown && matches!(f.kind, Kind::Above(Some(_)) | Kind::Within { .. })).then_some(f.kind)
    }

    /// Something has moved or gone, and there may be more to see of the windows behind it.
    fn uncover(&mut self) {
        for h in self.frames.iter().filter(|f| f.unsure || f.left() == Some(UNSEEN)).map(|f| id(f.target)).collect::<Vec<_>>() {
            self.after(0.2, h, Later::Sample);
        }
    }

    fn examine(&mut self, h: isize) {
        let w = hw(h);
        if unsafe { !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() } || is_cloaked(w) {
            return;
        }
        let (form, k) = (Form::of(w), on_monitor(w).map_or(1.0, |m| m.scale));
        if let Some(r) = misfit(w, &form).filter(|_| self.asked.insert(h)) {
            crate::log!("{} still covers the top of the screen, so it is asked to move", class_name(w));
            unsafe {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
                let _ = SetWindowPos(w, None, r.l, r.t, r.w(), r.h(), flags);
            }
            self.after(0.4, h, Later::Examine);
            return;
        }
        let tried = self.tries.get(&h).copied().unwrap_or(0);
        let (known, bars) = (is_ours(w), self.want.bars);
        // What the round buttons are on cannot be looked at any more.
        let left = self.covered(h, &form).and_then(|_| self.find(h)).and_then(|i| self.frames[i].known());
        let kind = match examine(w, &form, k, Way { bars, left }) {
            // A window still being set up looks just like one without buttons. Give it time. One that does
            // not even answer may need a good deal more, on a slow computer.
            r @ (Ok(Some(Kind::Above(None))) | Err(Busy))
                if !known && self.covered(h, &form).is_none() && tried < if r.is_ok() { 4 } else { 24 } =>
            {
                self.tries.insert(h, tried + 1);
                self.after(if tried < 6 { 0.5 } else { 3.0 }, h, Later::Examine);
                return;
            }
            // Once they are covered, they can no longer be seen. And nothing has changed about a window for being
            // busy just now.
            Ok(Some(Kind::Above(None))) | Err(Busy) if self.covered(h, &form).is_some() => self.covered(h, &form).unwrap(),
            Ok(Some(Kind::Above(None))) if !bars || !form.zoomed || form.cramped => {
                // Two sets of buttons are worse than one, so it keeps its own, if it has any. They may be found later.
                self.frames.retain(|f| id(f.target) != h);
                self.plain.insert(h, form);
                self.lost.insert(h);
                self.look_later(h, tried);
                return;
            }
            Ok(Some(kind)) => kind,
            Ok(None) | Err(Busy) => {
                self.frames.retain(|f| id(f.target) != h);
                self.plain.insert(h, form);
                return;
            }
        };
        self.lost.remove(&h);
        if std::env::var_os("WAPPLES_VERBOSE").is_some() {
            crate::log!("frame: {} {kind:?} at {:?}, {form:?}", class_name(w), frame_rect(w));
        }
        self.plain.remove(&h);
        if matches!(kind, Kind::Above(None)) && !known {
            self.look_later(h, tried);
        } else {
            self.tries.remove(&h);
        }
        let i = match self.find(h) {
            Some(i) => {
                let f = &mut self.frames[i];
                if kind != f.kind {
                    f.forget();
                }
                f.filled &= f.form == form;
                (f.form, f.kind, f.k, f.at) = (form, kind, k, frame_rect(w));
                f.label = None;
                f.stamp += 1;
                i
            }
            None => {
                let title = self.want.wins.iter().find(|x| x.0 == h).map(|x| x.1.clone()).unwrap_or_default();
                self.frames.extend(Frame::new(w, form, kind, k, bars, title));
                let Some(i) = self.find(h) else { return };
                // It may have had the focus all along, without a strip to show it.
                let (old, new) = (self.want.active, self.in_use());
                if new != old {
                    self.want.active = new;
                    self.activated(old);
                }
                i
            }
        };
        self.keep_clear(h);
        self.frames[i].at = frame_rect(w);
        self.frames[i].sample();
        self.draw(i);
        self.frames[i].place(self.want.round);
        self.uncover();
        self.after(0.05, h, Later::Feet);
        // Programs often colour their title bar only once they have finished loading.
        self.after(0.8, h, Later::Sample);
        self.watch_left(h);
    }

    /// Where the round buttons are at the left end of a window's own row, look a few more times whether
    /// anything turns up there.
    fn watch_left(&mut self, h: isize) {
        let Some(f) = self.find(h).map(|i| &mut self.frames[i]).filter(|f| f.left().is_some()) else { return };
        if let Some(secs) = [2.0, 6.0, 20.0].get(f.looks) {
            f.looks += 1;
            self.after(*secs, h, Later::Filled);
        }
    }

    /// No buttons were found, but the window may just not have been ready. Look again, less and less often.
    fn look_later(&mut self, h: isize, tried: u8) {
        self.tries.insert(h, tried.saturating_add(1));
        if let Some(secs) = [3.0, 8.0, 25.0].get((tried as usize).saturating_sub(4)) {
            self.after(*secs, h, Later::Examine);
        }
    }

    /// Patch the corners of every window at rest. What is behind one may be another that has
    /// just been moved, so none is left out.
    fn feet(&mut self) {
        for h in self.frames.iter().filter(|f| f.shown).map(|f| id(f.target)).collect::<Vec<_>>() {
            self.after(0.0, h, Later::Foot);
        }
        self.lull = 0;
    }

    /// Patch the corners of one window, or just renew the patches that are there.
    fn foot(&mut self, h: isize, again: bool) {
        let (round, alive, held) = (self.want.round, self.want.alive, self.drag.as_ref().map_or(self.moving, |d| d.target));
        let Some(f) = self.find(h).map(|i| &mut self.frames[i]).filter(|f| f.shown && h != held) else { return };
        if again && !f.feet_on {
            return;
        }
        let was = f.feet_on;
        if !f.round_feet(round, alive) {
            f.drop_feet();
        } else {
            f.feet_on = true;
        }
        if !again || f.feet_on != was {
            f.place(round);
        }
        let (changed, restless) = (f.changed, f.feet_on && f.restless);
        if changed {
            self.lull = 0;
        }
        if restless && !self.later.iter().any(|l| l.2 == Later::Corners) {
            self.look_again();
        }
    }

    /// Nothing says so when what another window shows changes, and with it what belongs on a corner in
    /// front of it. So look again now and then: more often while the computer is in use, less and less
    /// while nothing changes, and not at all while there is only the desktop behind them.
    fn look_again(&mut self) {
        if self.frames.iter().any(|f| f.shown && f.feet_on && f.restless) {
            let mut i = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            let used = unsafe {
                let _ = GetLastInputInfo(&mut i);
                windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) < 3000
            };
            let pace: f64 = if used { 0.7 } else { 4.0 };
            // Where a round of them takes long, there are fewer.
            let pace = if self.lull < 3 { pace } else { pace * 2.0 };
            self.after(pace.max(self.spent * 5.0), 0, Later::Corners);
        }
    }

    fn freshen(&mut self) {
        self.lull += 1;
        self.spent = 0.0;
        for h in self.frames.iter().filter(|f| f.shown && f.feet_on && f.restless).map(|f| id(f.target)).collect::<Vec<_>>() {
            self.after(0.0, h, Later::Fresh);
        }
        self.look_again();
    }

    // ---- Drawing ----

    fn draw_all(&mut self) {
        for i in 0..self.frames.len() {
            if self.frames[i].shown {
                self.draw(i);
            }
        }
    }

    fn lights(&self, f: &Frame, dark: bool) -> Lights {
        let t = id(f.target);
        let has = |s: WINDOW_STYLE| f.form.style & s.0 != 0;
        Lights {
            order: f.seat().order,
            active: self.want.active == t,
            hover: self.hover.is_some_and(|h| h.0 == t && h.2),
            pressed: self.press.as_ref().filter(|p| p.target == t && self.hover.is_some_and(|h| h.1 == p.button)).and_then(|p| p.button),
            able: [has(WS_SYSMENU), has(WS_MINIMIZEBOX), has(WS_MAXIMIZEBOX)],
            dark,
        }
    }

    fn draw(&mut self, i: usize) {
        let round = self.want.round;
        let usual = hex(if self.want.dark { 0x2b2c30 } else { 0xf4f5f7 });
        let f = &self.frames[i];
        let color = f.color.unwrap_or(usual);
        let (dark, look) = (color.luma() < 0.5, self.lights(f, color.luma() < 0.5));
        let (active, k) = (look.active, f.k);
        let key = ((f.at.w(), f.at.h(), f.spot(round).above), round, look, color, f.stamp);
        if f.drawn == Some(key) {
            return;
        }
        let bits = look.able.iter().fold(look.pressed.map_or(3, |b| b as u32), |v, a| v << 1 | *a as u32);
        let bits = [look.active, look.hover, look.dark].iter().fold(bits, |v, a| v << 1 | *a as u32) << 2 | look.order as u32;
        // Where there is less room than usual, they are smaller.
        let small = f.seat().picture(0.0, 0.0, k).0;
        let sprite = self.sprites.entry((bits, (small * 100.0) as u32)).or_insert_with(|| Rc::new(lights(&look, small))).clone();
        // Tabs say it all where there are any, and toolbars have names of their own.
        let named = self.want.titles && matches!(f.kind, Kind::Over(_));
        let room = if named { f.at.w() - ((FIRST + PITCH * 2.0 + 18.0) * k * 2.0) as i32 } else { 0 };
        if self.frames[i].label.as_ref().is_none_or(|l| l.0 != room) {
            let px = (room > 20).then(|| self.font.print(&self.frames[i].title, 13.0 * k, room as f32, 600)).flatten();
            self.frames[i].label = px.map(|p| (room, p));
        }
        let f = &mut self.frames[i];
        let s = f.spot(round);
        let cover = f.cover(color);
        if let (Kind::Within { own, left }, Some(cover)) = (f.kind, &cover) {
            let w = if left.is_some() { f.at.w() } else { own.0 };
            let inlay = Inlay {
                w,
                h: own.1,
                cover,
                side: f.side.as_ref(),
                line: if f.form.zoomed { 0 } else { (k as i32).max(1) },
                native: s.native,
                lights: &sprite,
                at: f.seat().picture(w as f32, f.middle(&s), k).1,
                scale: k,
            };
            show_pixels(f.art.hwnd, &inlay.draw(), f.art_at(&s));
            f.drawn = Some(key);
            return;
        }
        let strip = Strip {
            w: f.at.w(),
            above: s.above,
            over: s.over,
            radius: s.radius,
            native: s.native,
            margin: s.margin,
            color,
            blend: f.blend.as_deref(),
            cover: cover.as_ref(),
            lights: &sprite,
            title: f.label.as_ref().map(|l| &l.1),
            // One of ours has an edge of light all around it, which is not to be in the middle of things.
            seam: matches!(f.kind, Kind::Above(own) if own.is_none() || !f.form.zoomed),
            ink: if dark {
                Color::WHITE.alpha(if active { 0.90 } else { 0.45 })
            } else {
                Color::BLACK.alpha(if active { 0.82 } else { 0.36 })
            },
            scale: k,
            active,
        };
        let p = strip.draw();
        show_pixels(f.art.hwnd, &p, f.art_at(&s));
        f.drawn = Some(key);
    }

    // ---- The pointer ----

    fn pointer(&mut self, h: isize, ev: Ev) {
        let Some(i) = self.frames.iter().position(|f| f.owns(h)) else { return };
        let (f, s) = (&self.frames[i], self.frames[i].spot(self.want.round));
        let (k, target) = (f.k, id(f.target));
        let sizable = f.form.style & WS_THICKFRAME.0 != 0 && !f.form.zoomed;
        let (w, mid, seat) = (f.at.w(), f.middle(&s), f.seat());
        let button_at = |x: i32, y: i32| seat.button_at(x as f32 / k, (y as f32 - mid) / k, w as f32 / k);
        let near_buttons = |x: i32, y: i32| seat.near_buttons(x as f32 / k, (y as f32 - mid) / k, w as f32 / k);
        // Where something happened, on screen. The pointer may have moved on since.
        let corner = (f.at.l, f.at.t - s.above);
        // The window is made taller by its top edge, and turned by the two corners there.
        let edge = |x: i32, y: i32| -> Option<u32> {
            let near = (4.0 * k) as i32;
            let corner = (12.0 * k) as i32;
            match y < near && sizable {
                false => None,
                true if x < corner => Some(WMSZ_TOPLEFT),
                true if x >= w - corner => Some(WMSZ_TOPRIGHT),
                true => Some(WMSZ_TOP),
            }
        };
        match ev {
            Ev::Move(x, y) => {
                let (on, was) = ((target, button_at(x, y), near_buttons(x, y)), self.frames[i].kind);
                if self.hover.is_none_or(|v| v.0 != target) && self.frames[i].recheck() {
                    // Whoever comes to click finds what the program has put there in the meantime.
                    self.frames[i].place(self.want.round);
                    self.draw(i);
                    self.rise(i, was);
                    return;
                }
                if self.hover != Some(on) {
                    let was = self.hover.replace(on);
                    let rested = cursor() == self.offered;
                    if on.1 == Some(Button::Zoom) && was.is_none_or(|v| v.1 != on.1) && self.press.is_none() && !rested {
                        self.after(0.55, target, Later::Tile);
                    }
                    self.draw(i);
                }
                set_cursor(
                    hw(h),
                    match edge(x, y).filter(|_| on.1.is_none()) {
                        None => IDC_ARROW,
                        Some(WMSZ_TOPLEFT) => IDC_SIZENWSE,
                        Some(WMSZ_TOPRIGHT) => IDC_SIZENESW,
                        Some(_) => IDC_SIZENS,
                    },
                );
                if self.drag.is_some() {
                    // When this lags behind, the button may be up already, and the pointer further on.
                    self.drag_on();
                    if !left_button_down() {
                        self.drag_end();
                    }
                } else if let Some(p) = self.press.as_ref().filter(|p| p.target == target && p.button.is_none()) {
                    let ((ax, ay), from) = (cursor(), p.at);
                    if (ax - from.0).abs().max((ay - from.1).abs()) > 3 && left_button_down() {
                        self.press = None;
                        self.drag_start(target, from, None);
                        self.drag_on();
                    }
                }
            }
            Ev::Leave => {
                if cursor() != self.offered {
                    self.offered = (i32::MIN, 0);
                }
                if self.hover.take().is_some_and(|v| v.0 == target) {
                    self.draw(i);
                }
            }
            Ev::Down(Btn::Left, x, y) => {
                let button = button_at(x, y);
                // A press on a button acts on the window without bringing it forward, as on a Mac.
                if button.is_none() {
                    unsafe {
                        let _ = SetForegroundWindow(hw(target));
                    }
                }
                match edge(x, y).filter(|_| button.is_none()) {
                    Some(way) => self.drag_start(target, (corner.0 + x, corner.1 + y), Some(way)),
                    None => self.press = Some(Press { target, button, at: (corner.0 + x, corner.1 + y) }),
                }
                self.draw(i);
            }
            Ev::Up(Btn::Left, x, y) => {
                if self.drag.is_some() {
                    self.drag_on();
                    self.drag_end();
                    return;
                }
                let Some(p) = self.press.take() else { return };
                if let Some(b) = p.button.filter(|b| Some(*b) == button_at(x, y)) {
                    self.act(target, b);
                }
                if let Some(i) = self.find(target) {
                    self.draw(i);
                }
            }
            Ev::Double(x, y) => {
                if button_at(x, y).is_none() {
                    self.press = None;
                    self.act(target, Button::Zoom);
                }
            }
            Ev::Up(Btn::Right, ..) => {
                // Ask the window to open its own system menu here.
                const WM_POPUPSYSTEMMENU: u32 = 0x313;
                let (x, y) = cursor();
                unsafe {
                    let _ = SetForegroundWindow(hw(target));
                    let _ = PostMessageW(Some(hw(target)), WM_POPUPSYSTEMMENU, WPARAM(0), LPARAM(pack(x, y)));
                }
            }
            _ => {}
        }
    }

    /// Do what the window's own button would have done, by sending what it would have sent.
    fn act(&mut self, target: isize, b: Button) {
        let Some(f) = self.find(target).map(|i| &self.frames[i]) else { return };
        let (need, code) = match b {
            Button::Close => (WS_SYSMENU, SC_CLOSE),
            Button::Minimize => (WS_MINIMIZEBOX, SC_MINIMIZE),
            Button::Zoom if f.form.zoomed => (WS_MAXIMIZEBOX, SC_RESTORE),
            Button::Zoom => (WS_MAXIMIZEBOX, SC_MAXIMIZE),
        };
        if f.form.style & need.0 != 0 {
            let (x, y) = cursor();
            unsafe {
                let _ = PostMessageW(Some(f.target), WM_SYSCOMMAND, WPARAM(code as usize), LPARAM(pack(x, y)));
            }
        }
    }

    // ---- Dragging ----

    fn drag_start(&mut self, target: isize, from: (i32, i32), edge: Option<u32>) {
        let (h, Some(i)) = (hw(target), self.find(target)) else { return };
        if unsafe { IsHungAppWindow(h).as_bool() } {
            return;
        }
        let was = frame_rect(h);
        if edge.is_none() && (self.frames[i].form.zoomed || is_arranged(h)) {
            // Pulled away from where it was filling the screen, a window goes back to its own size,
            // with the pointer as far along it as before.
            let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            unsafe {
                let _ = GetWindowPlacement(h, &mut p);
                animate(h, false);
                if self.frames[i].form.zoomed {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let n = p.rcNormalPosition;
                let (w, t) = (n.right - n.left, n.bottom - n.top);
                let along = (from.0 - was.l) as f32 / was.w().max(1) as f32;
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(h, None, from.0 - (w as f32 * along) as i32, window_rect(h).t.max(was.t), w, t, flags);
                animate(h, true);
            }
            self.reform(i);
        }
        let rect = window_rect(h);
        self.drag = Some(Drag { target, from, rect, edge, zone: None, sent: (rect.l, rect.t) });
        self.frames[i].drop_feet();
    }

    /// Take in a window's new state at once, without waiting for it to settle.
    fn reform(&mut self, i: usize) {
        let h = self.frames[i].target;
        let form = Form::of(h);
        let way = Way { bars: self.want.bars, left: Some(self.frames[i].left()) };
        if let Ok(Some(kind)) = examine(h, &form, self.frames[i].k, way) {
            let f = &mut self.frames[i];
            // Where they still are, they cannot be seen.
            let kind = if kind == Kind::Above(None) && !way.bars { f.kind } else { kind };
            (f.form, f.kind, f.at) = (form, kind, frame_rect(h));
            f.forget();
            f.sample();
            self.draw(i);
            self.frames[i].place(self.want.round);
        }
    }

    /// Follow the pointer with the window and everything around it.
    fn drag_on(&mut self) {
        let Some(d) = &self.drag else { return };
        let (h, (x, y), from, start, edge) = (d.target, cursor(), d.from, d.rect, d.edge);
        let Some(i) = self.find(h) else { return };
        let t = self.frames[i].target;
        let (dx, dy) = (x - from.0, y - from.1);
        let mut to = start.offset(dx, dy);
        if let Some(e) = edge {
            to = irect(
                if e == WMSZ_TOPLEFT { start.l + dx } else { start.l },
                (start.t + dy).min(start.b - 60),
                if e == WMSZ_TOPRIGHT { start.r + dx } else { start.r },
                start.b,
            );
        }
        unsafe {
            let size = if edge.is_some() { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | size;
            // Moving is left to the window's own thread; while sizing, the strip has to fit the result.
            let _ = SetWindowPos(t, None, to.l, to.t, to.w(), to.h(), if edge.is_some() { flags } else { flags | SWP_ASYNCWINDOWPOS });
        }
        let (now, round) = (frame_rect(t), self.want.round);
        let f = &mut self.frames[i];
        let above = f.spot(round).above;
        if edge.is_some() {
            f.at = now;
            self.draw(i);
        } else {
            let (o, size) = (window_rect(t), (now.w(), now.h()));
            // Its size can change under way, on a display with another scale.
            let l = to.l + now.l - o.l;
            let t = to.t + now.t - o.t;
            f.at = irect(l, t, l + size.0, t + size.1);
            if let Some(d) = &mut self.drag {
                d.sent = (to.l, to.t);
                let band = |m: &Monitor| if self.want.bars { (STRIP * m.scale).round() as i32 } else { 0 };
                let zone = monitors().iter().find(|m| m.rect.contains(x, y)).and_then(|m| zone_at(m, band(m), x, y));
                if d.zone != zone {
                    d.zone = zone;
                    self.show_ghost(zone.map(|z| z.1), hw(h));
                }
            }
            if self.frames[i].spot(round).above != above {
                self.draw(i);
            }
        }
        self.frames[i].place(round);
    }

    /// Draw a pane of light where the window would go.
    fn show_ghost(&mut self, r: Option<IRect>, under: HWND) {
        let Some(r) = r else {
            self.ghost = None;
            return;
        };
        if self.ghost.is_none() {
            self.ghost = Window::layered("Tile Preview");
        }
        let Some(g) = &self.ghost else { return };
        let k = self.find(id(under)).map_or(1.0, |i| self.frames[i].k);
        let r = r.inflate((-8.0 * k) as i32);
        show_pixels(g.hwnd, &pane(r.w(), r.h(), 16.0 * k, k), (r.l, r.t));
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            let _ = SetWindowPos(g.hwnd, Some(under), 0, 0, 0, 0, flags);
        }
    }

    fn drag_end(&mut self) {
        let Some(d) = self.drag.take() else { return };
        self.ghost = None;
        let h = hw(d.target);
        if d.zone.is_some() {
            d.arrive();
        }
        match d.zone {
            Some((Zone::Fill, _)) => unsafe {
                let _ = ShowWindowAsync(h, SW_MAXIMIZE);
            },
            // Windows' own snapping, which then offers to fill the other half.
            Some((Zone::Half(left), _)) => send_chord(&[VK_LWIN, if left { VK_LEFT } else { VK_RIGHT }]),
            Some((Zone::Quarter(..), r)) => unsafe {
                let (o, f) = (window_rect(h), frame_rect(h));
                let (l, t) = (r.l - (f.l - o.l), r.t - (f.t - o.t));
                let (w, b) = (r.w() + (f.l - o.l) + (o.r - f.r), r.h() + (f.t - o.t) + (o.b - f.b));
                let _ = SetWindowPos(h, None, l, t, w, b, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            },
            None => {
                self.keep_clear(d.target);
                self.after(0.02, d.target, Later::Examine);
            }
        }
        self.after(0.16, d.target, Later::Feet);
    }
}

/// Let Windows animate a window's changes of state, or keep it from doing so for a moment.
fn animate(h: HWND, on: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let off = !on as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
    }
}

fn pack(x: i32, y: i32) -> isize {
    ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as isize
}

/// Whether Windows rounds the corners of ordinary windows here.
pub fn windows_rounds(software: bool) -> bool {
    os_build() >= 22000 && !software
}
