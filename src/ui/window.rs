//! Window creation and message translation shared by every surface.

use crate::event::{push, push_held, Btn, Ev};
use crate::geom::{irect, IRect};
use crate::gfx::surface::Dib;
use crate::gfx::{Gpu, Surface};
use crate::logic::pixels::Pixels;
use crate::sys::win::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// Shows pixels only; every click passes through to whatever is underneath.
    Overlay,
    /// Takes clicks but never focus, so the app being used stays active.
    Panel,
    /// Takes focus for typing.
    Focus,
    /// Invisible; exists to catch the pointer.
    Sensor,
    /// An ordinary window, which Windows can size, snap and maximise. Only the top of its frame is
    /// ours to draw; the other edges are there, but invisible.
    Frame,
    /// The same, but of a size that only its program changes.
    Fixed,
    /// Lies over the desktop, behind everything else, and stays there whatever happens.
    /// There is nothing to see of it.
    Ground,
}

pub struct Window {
    pub hwnd: HWND,
    pub kind: Kind,
    pub rect: IRect,
    pub scale: f32,
    pub surface: Option<Surface>,
    /// From where the compositor counts to the inside of the window.
    pub inset: (i32, i32),
    visible: bool,
}

/// Tells real movements of the pointer from Windows saying once more where it is, which it does
/// whenever something around it changes. Only the former may undo a choice made with the keyboard.
pub struct Pointer((i32, i32));

impl Default for Pointer {
    fn default() -> Self {
        Pointer(cursor())
    }
}

impl Pointer {
    /// Whether this place in a window is another than where it was before.
    pub fn moved(&mut self, w: &Window, x: i32, y: i32) -> bool {
        let p = (w.rect.l + x, w.rect.t + y);
        std::mem::replace(&mut self.0, p) != p
    }
}

const CLASS: PCWSTR = w!("WapplesSurface");
/// Windows of the Finder, which belong to another process and count as an app of their own.
pub const FINDER: PCWSTR = w!("WapplesFinder");
/// The start of the same for each of our other apps, followed by what it is called inside the program.
pub const APP: &str = "WapplesApp.";
/// The sheets that lie over the desktop.
pub const GROUND: PCWSTR = w!("WapplesDesktop");
/// Sent by the shell when a folder being watched has changed.
pub const WM_CHANGED: u32 = WM_APP + 7;
/// A window of ours has been snapped into place, with more room above it than it needs.
const WM_GROW: u32 = WM_APP + 9;

thread_local! {
    /// Client-pixel areas that drag the window, and what within them does not, per window.
    static DRAG: RefCell<HashMap<isize, (Vec<IRect>, Vec<IRect>)>> = RefCell::new(HashMap::new());
    /// The class of windows with a frame, in an app other than the Finder.
    static FRAMED: RefCell<Option<HSTRING>> = const { RefCell::new(None) };
    static TRACKING: Cell<isize> = const { Cell::new(0) };
    /// Pointer shapes other than the arrow, per window.
    static CURSOR: RefCell<HashMap<isize, PCWSTR>> = RefCell::new(HashMap::new());
}

thread_local! {
    /// Called from inside Windows' own loops, such as the one that runs while a window is being
    /// resized, so that there is something to see in the meantime.
    static PUMP: Cell<Option<fn()>> = const { Cell::new(None) };
    static HEADROOM: Cell<f32> = const { Cell::new(0.0) };
    static SMALLEST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static LARGEST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

pub fn set_pump(f: fn()) {
    PUMP.set(Some(f));
}

/// Have the main loop take one turn right now.
pub fn pump_now() {
    if let Some(f) = PUMP.get() {
        f();
    }
}

/// The least a `Frame` window can be made, in DIPs.
pub fn set_smallest(w: i32, h: i32) {
    SMALLEST.set((w, h));
}

/// The most, where nothing is for no limit.
pub fn set_largest(w: i32, h: i32) {
    LARGEST.set((w, h));
}

/// How much room there is for bars above windows that fill the screen or are snapped into place, in DIPs.
pub fn set_headroom(v: f32) {
    HEADROOM.set(v);
}

/// Choose the pointer shown over a window from now on.
pub fn set_cursor(h: HWND, shape: PCWSTR) {
    let old = CURSOR.with(|c| c.borrow_mut().insert(id(h), shape));
    if old != Some(shape) {
        unsafe {
            SetCursor(LoadCursorW(None, shape).ok());
        }
    }
}

pub fn set_drag_regions(h: HWND, r: Vec<IRect>) {
    set_drag_area(h, r, vec![]);
}

/// Let a window be moved by `r`, except for `but`.
pub fn set_drag_area(h: HWND, r: Vec<IRect>, but: Vec<IRect>) {
    DRAG.with(|d| d.borrow_mut().insert(id(h), (r, but)));
}

fn drags(h: isize, x: i32, y: i32) -> bool {
    let within = |v: &[IRect]| v.iter().any(|r| r.contains(x, y));
    DRAG.with(|d| d.borrow().get(&h).is_some_and(|(r, but)| within(r) && !within(but)))
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).map(Into::into).unwrap_or_default() }
}

pub fn register() {
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(instance()), PCWSTR(1 as _)).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        RegisterClassExW(&WNDCLASSEXW { lpszClassName: FINDER, ..wc });
        RegisterClassExW(&WNDCLASSEXW { lpszClassName: GROUND, ..wc });
    }
}

/// Give the framed windows of this process a class of their own, by which others tell the app.
pub fn register_app(name: &str) {
    let class = HSTRING::from(format!("{APP}{name}"));
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
    FRAMED.with(|f| *f.borrow_mut() = Some(class));
}

impl Window {
    pub fn new(gpu: &Gpu, kind: Kind, title: &str, rect: IRect, scale: f32) -> Result<Window> {
        let comp = gpu.dcomp.is_some();
        let mut ex = match kind {
            Kind::Overlay => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            Kind::Panel => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            Kind::Sensor => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            Kind::Focus => WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            Kind::Frame | Kind::Fixed => WS_EX_APPWINDOW,
            Kind::Ground => WS_EX_TOOLWINDOW,
        };
        if kind != Kind::Sensor {
            ex |= if comp { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
        }
        let style = match kind {
            Kind::Frame => WS_OVERLAPPEDWINDOW,
            Kind::Fixed => WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            _ => WS_POPUP,
        };
        let framed = matches!(kind, Kind::Frame | Kind::Fixed);
        let own = FRAMED.with(|f| f.borrow().clone());
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                match &own {
                    Some(c) if framed => PCWSTR(c.as_ptr()),
                    None if framed => FINDER,
                    _ => CLASS,
                },
                &HSTRING::from(title),
                style,
                rect.l,
                rect.t,
                rect.w(),
                rect.h(),
                None,
                None,
                Some(instance()),
                Some(kind as u8 as usize as *const _),
            )?;
            if kind == Kind::Sensor {
                // One part in 255 is invisible, yet still hit-tested.
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)?;
            } else if comp && kind == Kind::Overlay {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            }
            // We draw our own shape, shadow and motion.
            let off = 1i32;
            if framed {
                let none = DWMNCRP_DISABLED.0;
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &none as *const _ as _, 4);
            } else {
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            }
            let square = DWMWCP_DONOTROUND.0;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const _ as _, 4);
            let mut w = Window { hwnd, kind, rect, scale, surface: None, visible: false, inset: (0, 0) };
            if framed {
                // The part inside the invisible edges is all that is ever drawn on.
                w.rect = client_rect(hwnd);
            }
            if kind != Kind::Sensor {
                w.surface = Some(Surface::new(gpu, hwnd, w.rect.w() as u32, w.rect.h() as u32, scale)?);
                w.line_up(gpu);
            }
            Ok(w)
        }
    }

    /// A click-through window with no surface of its own, for the compositor to draw thumbnails in.
    /// `None` where there is no compositor to do so.
    pub fn bare(gpu: &Gpu, title: &str, rect: IRect, scale: f32) -> Option<Window> {
        gpu.dcomp.as_ref()?;
        unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
                &HSTRING::from(title),
                WS_POPUP,
                rect.l,
                rect.t,
                rect.w(),
                rect.h(),
                None,
                None,
                Some(instance()),
                Some(Kind::Overlay as u8 as usize as *const _),
            )
            .ok()?;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let off = 1i32;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            Some(Window { hwnd, kind: Kind::Overlay, rect, scale, surface: None, visible: false, inset: (0, 0) })
        }
    }

    /// A tiny click-through window painted from a bitmap; it costs no GPU resources.
    pub fn layered(title: &str) -> Option<Window> {
        unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
                &HSTRING::from(title),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance()),
                Some(Kind::Overlay as u8 as usize as *const _),
            )
            .ok()?;
            let off = 1i32;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            Some(Window { hwnd, kind: Kind::Overlay, rect: IRect::default(), scale: 1.0, surface: None, visible: false, inset: (0, 0) })
        }
    }

    /// An invisible window that only catches the pointer. It may belong to any thread.
    pub fn catcher(title: &str) -> Option<Window> {
        unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
            let how = Some(Kind::Sensor as u8 as usize as *const _);
            let hwnd = CreateWindowExW(ex, CLASS, &HSTRING::from(title), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance()), how).ok()?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA).ok()?;
            let off = 1i32;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            Some(Window { hwnd, kind: Kind::Sensor, rect: IRect::default(), scale: 1.0, surface: None, visible: false, inset: (0, 0) })
        }
    }

    /// A sheet over the desktop. `composed` when there is a compositor, which then needs no memory for
    /// something that is never drawn.
    pub fn ground(rect: IRect, scale: f32, composed: bool) -> Option<Window> {
        unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if composed { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
            let how = Some(Kind::Ground as u8 as usize as *const _);
            let (title, me) = (w!("Desktop"), Some(instance()));
            let hwnd = CreateWindowExW(ex, GROUND, title, WS_POPUP, rect.l, rect.t, rect.w(), rect.h(), None, None, me, how).ok()?;
            if !composed {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA).ok()?;
            }
            // It covers a whole display, but is no game or film to keep quiet for.
            let _ = SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let off = 1i32;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            Some(Window { hwnd, kind: Kind::Ground, rect, scale, surface: None, visible: false, inset: (0, 0) })
        }
    }

    /// The smallest window there is, which nobody sees or can click. It has the keyboard in place of the
    /// desktop's sheets: wallpapers that move are usually stopped while the window in use fills the screen,
    /// and the programs behind them would take a sheet for one that does.
    pub fn seat() -> Option<Window> {
        unsafe {
            let ex = WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let how = Some(Kind::Ground as u8 as usize as *const _);
            let (title, me) = (w!("Desktop Keyboard"), Some(instance()));
            let hwnd = CreateWindowExW(ex, GROUND, title, WS_POPUP, 0, 0, 1, 1, None, None, me, how).ok()?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA).ok()?;
            Some(Window {
                hwnd,
                kind: Kind::Ground,
                rect: IRect { l: 0, t: 0, r: 1, b: 1 },
                scale: 1.0,
                surface: None,
                visible: false,
                inset: (0, 0),
            })
        }
    }

    pub fn id(&self) -> isize {
        id(self.hwnd)
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Surface size in DIPs.
    pub fn size(&self) -> (f32, f32) {
        (self.rect.w() as f32 / self.scale, self.rect.h() as f32 / self.scale)
    }

    pub fn move_to(&mut self, gpu: &Gpu, rect: IRect, scale: f32) -> Result<()> {
        if rect == self.rect && scale == self.scale {
            return Ok(());
        }
        let resized = rect.w() != self.rect.w() || rect.h() != self.rect.h() || scale != self.scale;
        self.rect = rect;
        self.scale = scale;
        unsafe { SetWindowPos(self.hwnd, None, rect.l, rect.t, rect.w(), rect.h(), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)? };
        if resized && self.surface.is_some() {
            self.surface = None;
            self.surface = Some(Surface::new(gpu, self.hwnd, rect.w() as u32, rect.h() as u32, scale)?);
        }
        Ok(())
    }

    /// Put what can be seen of the window here. The edges to take hold of lie around that.
    pub fn place(&self, r: IRect) {
        let (out, seen) = (window_rect(self.hwnd), client_rect(self.hwnd));
        let (x, y) = (r.l - (seen.l - out.l), r.t - (seen.t - out.t));
        let (w, h) = (r.w() + out.w() - seen.w(), r.h() + out.h() - seen.h());
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Catch up with a size that Windows gave the window.
    pub fn fit(&mut self, gpu: &Gpu, scale: f32) -> Result<()> {
        let r = client_rect(self.hwnd);
        let same = (r.w(), r.h()) == (self.rect.w(), self.rect.h()) && scale == self.scale;
        (self.rect, self.scale) = (r, scale);
        self.line_up(gpu);
        if same || r.is_empty() {
            return Ok(());
        }
        match &mut self.surface {
            Some(s) => s.resize(gpu, r.w() as u32, r.h() as u32, scale),
            None => Ok(()),
        }
    }

    /// See to it that what is drawn is where the inside of the window is.
    fn line_up(&mut self, gpu: &Gpu) {
        if matches!(self.kind, Kind::Frame | Kind::Fixed) {
            let (out, seen) = (window_rect(self.hwnd), client_rect(self.hwnd));
            let d = if counts_edges(gpu) { (seen.l - out.l, seen.t - out.t) } else { (0, 0) };
            if d != self.inset && !IRect::is_empty(&seen) {
                self.inset = d;
                if let Some(s) = &self.surface {
                    s.shift(gpu, d);
                }
            }
        }
    }

    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            let how = if matches!(self.kind, Kind::Focus | Kind::Frame | Kind::Fixed) { SW_SHOW } else { SW_SHOWNOACTIVATE };
            unsafe {
                let _ = ShowWindow(self.hwnd, how);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Re-assert position above other topmost windows.
    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }

    pub fn place_under(&self, above: HWND) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }

    pub fn dip(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.surface = None;
        DRAG.with(|d| d.borrow_mut().remove(&self.id()));
        CURSOR.with(|c| c.borrow_mut().remove(&self.id()));
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Give a window made by `layered` something to show, and a place.
pub fn show_pixels(h: HWND, p: &Pixels, at: (i32, i32)) {
    if let Ok(d) = Dib::new(p.w as i32, p.h as i32) {
        d.write(&p.data);
        let _ = d.push_at(h, at);
    }
}

/// Windows 11 has pictures begin where the inside of their window does. Windows 10 may have them begin at its
/// outer edge, at least where nobody wants a frame drawn around it. Which it is is tried once for each update of
/// Windows 10, with a few pixels in a corner of the screen.
fn counts_edges(gpu: &Gpu) -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if os_build() >= 22000 || gpu.dcomp.is_none() {
        return false;
    }
    *KNOWN.get_or_init(|| {
        use crate::sys::reg;
        let part = reg::read_dword(reg::Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "UBR").unwrap_or(0);
        let here = format!("{} on {}.{part}: ", env!("CARGO_PKG_VERSION"), os_build());
        let file = crate::settings::cache_dir().join("edges.txt");
        let said = std::fs::read_to_string(&file).unwrap_or_default();
        match said.strip_prefix(&here) {
            Some(s) => s.trim() == "outside",
            None => {
                let found = try_edges(gpu);
                crate::log!("pictures begin at the edge of their window: {found:?}");
                if let Some(v) = found {
                    let _ = std::fs::create_dir_all(crate::settings::cache_dir());
                    let _ = std::fs::write(&file, format!("{here}{}", if v { "outside" } else { "inside" }));
                }
                found.unwrap_or(false)
            }
        }
    })
}

/// Put a window there whose inside is of one colour, and see where that begins. Nothing if it cannot be seen.
fn try_edges(gpu: &Gpu) -> Option<bool> {
    unsafe {
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        let (how, style) = (Some(Kind::Frame as u8 as usize as *const _), WS_OVERLAPPEDWINDOW);
        let h = CreateWindowExW(ex, CLASS, w!("Edges"), style, 0, 0, 60, 30, None, None, Some(instance()), how).ok()?;
        let none = DWMNCRP_DISABLED.0;
        let _ = DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY, &none as *const _ as _, 4);
        let edge = client_rect(h).l - window_rect(h).l;
        let see = || -> Option<bool> {
            let s = Surface::new(gpu, h, 40, 20, 1.0).ok()?;
            s.fill(gpu, [0.85, 0.15, 0.45, 1.0]);
            s.present(gpu).ok()?;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            for _ in 0..3 {
                let _ = DwmFlush();
            }
            let (at, d) = (window_rect(h), Dib::new(60, 1).ok()?);
            d.grab_screen(IRect { l: at.l, t: at.t + 6, r: at.l + 60, b: at.t + 7 }).ok()?;
            let ours = |x: i32| {
                let p = &d.pixels()[x as usize * 4..][..3];
                p.iter().zip([115u8, 38, 217]).all(|(a, b)| a.abs_diff(b) < 24)
            };
            ours(edge + 4).then(|| ours(edge / 2))
        };
        // Nobody is to be asked to draw anything meanwhile.
        let idle = PUMP.replace(None);
        let found = (edge >= 4).then(see).flatten();
        let _ = DestroyWindow(h);
        PUMP.set(idle);
        found
    }
}

/// What there is for a window of ours on a display. Windows keeps others far enough below the menu bar for a bar on top
/// of them, which ours do without.
fn room(m: &Monitor) -> IRect {
    let kept = HEADROOM.get() > 0.0 && crate::sys::core::running();
    let band = if kept { (HEADROOM.get() * m.scale).round() as i32 } else { 0 };
    irect(m.work.l, (m.work.t - band).max(m.rect.t), m.work.r, m.work.b)
}

fn monitor_of(h: HWND) -> Option<Monitor> {
    monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}

/// By how much one that has been snapped into place can grow for that.
fn grows(h: HWND) -> Option<i32> {
    if unsafe { IsZoomed(h).as_bool() } || !is_arranged(h) {
        return None;
    }
    let m = monitor_of(h).filter(|m| window_rect(h).t == m.work.t)?;
    Some(m.work.t - room(&m).t).filter(|by| *by > 0)
}

/// That room has come or gone, which one that fills the screen has to go along with.
pub fn refit(h: HWND) {
    let Some(m) = monitor_of(h).filter(|_| unsafe { IsZoomed(h).as_bool() && !IsIconic(h).as_bool() }) else { return };
    let to = if hangs_over(h) { room(&m).inflate(border(h)) } else { room(&m) };
    if window_rect(h) != to {
        unsafe {
            let _ = SetWindowPos(h, None, to.l, to.t, to.w(), to.h(), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

/// Maximised windows hang over the edges of the screen by the width of their borders. Windows 10 loses track of
/// where the inside of one of ours is then, so there they are just as large as the room there is.
fn hangs_over(h: HWND) -> bool {
    os_build() >= 22000 && ex_style(h) & WS_EX_LAYERED.0 == 0
}

/// Windows 10 makes a window that it maximises larger by its borders, whatever the window has to say about that.
/// Once that is over, it can have any size.
fn pull_in(h: HWND) {
    thread_local!(static BUSY: Cell<bool> = const { Cell::new(false) });
    let Some(to) = monitor_of(h).map(|m| room(&m)) else { return };
    if window_rect(h) == to || BUSY.replace(true) {
        return;
    }
    let was = window_rect(h);
    for less in [0, 1] {
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING;
            let _ = SetWindowPos(h, None, to.l, to.t, to.w(), to.h() - less, flags);
        }
        if window_rect(h).l == to.l {
            break;
        }
    }
    if crate::log::verbose() {
        crate::log!("maximised at {was:?}, and now at {:?}", window_rect(h));
    }
    BUSY.set(false);
}

/// Width of the edges that size a window.
fn border(h: HWND) -> i32 {
    if ex_style(h) & WS_EX_LAYERED.0 != 0 {
        // Without a compositor, a window's picture covers its frame as well, so it has none.
        return 0;
    }
    if style(h) & WS_THICKFRAME.0 == 0 {
        return 0;
    }
    unsafe {
        let d = GetDpiForWindow(h);
        GetSystemMetricsForDpi(SM_CXSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d)
    }
}

pub fn pump() {
    if let Some(f) = PUMP.get() {
        f();
    }
}

/// Messages that only matter to a window with a real frame. `None` leaves the rest to the others.
unsafe fn frame_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let hid = id(h);
    match msg {
        WM_NCCALCSIZE => {
            // Asked the short way while the window is being made.
            let r = if wp.0 != 0 { &mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] } else { &mut *(lp.0 as *mut RECT) };
            let (b, zoomed) = (border(h), IsZoomed(h).as_bool());
            if !zoomed || hangs_over(h) {
                r.left += b;
                r.right -= b;
                r.bottom -= b;
                r.top += if zoomed { b } else { 0 };
            }
            Some(LRESULT(0))
        }
        WM_NCHITTEST => {
            let r = DefWindowProcW(h, msg, wp, lp);
            if r.0 as u32 != HTCLIENT {
                return Some(r);
            }
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            let _ = ScreenToClient(h, &mut p);
            let sizes = style(h) & WS_THICKFRAME.0 != 0 && !IsZoomed(h).as_bool();
            if p.y < border(h) / 2 + 1 && sizes {
                return Some(LRESULT(HTTOP as isize));
            }
            Some(LRESULT(if drags(hid, p.x, p.y) { HTCAPTION } else { HTCLIENT } as isize))
        }
        WM_NCPAINT => Some(LRESULT(0)),
        WM_NCACTIVATE => Some(LRESULT(1)),
        WM_GETMINMAXINFO => {
            let (w, k) = (SMALLEST.get(), GetDpiForWindow(h) as f32 / 96.0);
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            // The edges around it count as well.
            m.ptMinTrackSize = POINT { x: (w.0 as f32 * k) as i32 + 2 * border(h), y: (w.1 as f32 * k) as i32 + border(h) };
            let most = LARGEST.get();
            if most.0 > 0 {
                m.ptMaxTrackSize.x = (most.0 as f32 * k) as i32 + 2 * border(h);
            }
            if most.1 > 0 {
                m.ptMaxTrackSize.y = (most.1 as f32 * k) as i32 + border(h);
            }
            if let Some(d) = monitor_of(h) {
                let to = room(&d);
                if hangs_over(h) {
                    m.ptMaxPosition.y -= d.work.t - to.t;
                    m.ptMaxSize.y += d.work.t - to.t;
                } else {
                    m.ptMaxPosition = POINT { x: to.l - d.rect.l, y: to.t - d.rect.t };
                    m.ptMaxSize = POINT { x: to.w(), y: to.h() };
                }
            }
            Some(LRESULT(0))
        }
        // Whatever Windows has made of the above in the end.
        WM_WINDOWPOSCHANGING if !hangs_over(h) && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() => {
            let p = &mut *(lp.0 as *mut WINDOWPOS);
            if p.flags.0 & (SWP_NOSIZE.0 | SWP_NOMOVE.0) == 0 {
                let to = RECT { left: p.x, top: p.y, right: p.x + p.cx, bottom: p.y + p.cy };
                if let Some(r) = monitor_info(MonitorFromRect(&to, MONITOR_DEFAULTTONEAREST)).map(|m| room(&m)) {
                    (p.x, p.y, p.cx, p.cy) = (r.l, r.t, r.w(), r.h());
                }
            }
            Some(LRESULT(0))
        }
        WM_WINDOWPOSCHANGED => {
            let p = &*(lp.0 as *const WINDOWPOS);
            if !hangs_over(h) && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
                pull_in(h);
            }
            if !IsIconic(h).as_bool() {
                if grows(h).is_some() {
                    // Once Windows is done with it.
                    let _ = PostMessageW(Some(h), WM_GROW, WPARAM(0), LPARAM(0));
                }
                if p.flags.0 & SWP_NOSIZE.0 == 0 {
                    push(hid, Ev::Resized);
                } else if p.flags.0 & SWP_NOMOVE.0 == 0 {
                    push(hid, Ev::Moved(p.x, p.y));
                }
            }
            push(hid, Ev::Paint);
            pump();
            Some(LRESULT(0))
        }
        WM_GROW => {
            if let Some(by) = grows(h) {
                let r = window_rect(h);
                let _ = SetWindowPos(h, None, r.l, r.t - by, r.w(), r.h() + by, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
            Some(LRESULT(0))
        }
        WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
            SetTimer(Some(h), 1, 15, None);
            None
        }
        WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
            let _ = KillTimer(Some(h), 1);
            None
        }
        WM_TIMER => {
            pump();
            Some(LRESULT(0))
        }
        WM_COMMAND if lp.0 == 0 => {
            push(hid, Ev::Command(wp.0 as u32 & 0xffff));
            Some(LRESULT(0))
        }
        // The menu exists only to be shown in the bar at the top of the screen.
        WM_SYSCOMMAND if wp.0 as u32 & 0xfff0 == SC_KEYMENU => Some(LRESULT(0)),
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            push(hid, Ev::Dpi((wp.0 & 0xffff) as u32));
            pump();
            Some(LRESULT(0))
        }
        _ => None,
    }
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32)
}

/// Queue something done with a key or a button, and what was held down with it.
fn press(h: isize, ev: Ev) {
    push_held(h, ev, Some(held_now()));
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let kind = GetWindowLongPtrW(h, GWLP_USERDATA) as u8;
    let is = |k: Kind| kind == k as u8;
    let hid = id(h);
    if is(Kind::Frame) || is(Kind::Fixed) {
        if let Some(r) = frame_message(h, msg, wp, lp) {
            return r;
        }
    }
    match msg {
        WM_NCCREATE => {
            let cs = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(h, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        WM_MOUSEACTIVATE if ![Kind::Focus, Kind::Frame, Kind::Fixed].into_iter().any(is) => return LRESULT(MA_NOACTIVATE as isize),
        WM_WINDOWPOSCHANGING if is(Kind::Ground) => {
            // Windows brings whatever is being used to the front. Not this; we place it ourselves, without asking.
            (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOZORDER;
        }
        _ if msg == WM_CHANGED => {
            push(hid, Ev::Changed);
            return LRESULT(0);
        }
        WM_SETCURSOR if lp.0 as u32 & 0xffff == HTCLIENT => {
            if let Some(c) = CURSOR.with(|c| c.borrow().get(&hid).copied()) {
                SetCursor(LoadCursorW(None, c).ok());
                return LRESULT(1);
            }
        }
        WM_ERASEBKGND if !is(Kind::Sensor) => return LRESULT(1),
        WM_PAINT if !is(Kind::Sensor) => {
            // `ValidateRect` is not enough: it does nothing for a window that was hidden before its first
            // turn came, and Windows would ask for that one to be painted again and again.
            let mut p = PAINTSTRUCT::default();
            BeginPaint(h, &mut p);
            let _ = EndPaint(h, &p);
            push(hid, Ev::Paint);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if TRACKING.get() != hid {
                TRACKING.set(hid);
                let mut t = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
            }
            let (x, y) = xy(lp);
            push(hid, Ev::Move(x, y));
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if TRACKING.get() == hid {
                TRACKING.set(0);
            }
            push(hid, Ev::Leave);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            SetCapture(h);
            let (x, y) = xy(lp);
            press(hid, Ev::Down(button(msg), x, y));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = xy(lp);
            press(hid, Ev::Up(button(msg), x, y));
            return LRESULT(0);
        }
        WM_XBUTTONUP => {
            let (x, y) = xy(lp);
            press(hid, Ev::Up(if wp.0 >> 16 & 0xffff == 1 { Btn::Back } else { Btn::Ahead }, x, y));
            return LRESULT(1);
        }
        WM_LBUTTONDBLCLK => {
            // The second press of a double click still counts as a press.
            SetCapture(h);
            let (x, y) = xy(lp);
            press(hid, Ev::Down(Btn::Left, x, y));
            press(hid, Ev::Double(x, y));
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            let _ = ScreenToClient(h, &mut p);
            let d = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
            press(hid, Ev::Wheel(d, p.x, p.y));
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            press(hid, Ev::Key { vk: wp.0 as u32, down: true });
            if msg == WM_KEYDOWN {
                return LRESULT(0);
            }
        }
        WM_KEYUP => {
            press(hid, Ev::Key { vk: wp.0 as u32, down: false });
            return LRESULT(0);
        }
        WM_CHAR => {
            thread_local!(static HIGH: Cell<u16> = const { Cell::new(0) });
            let u = wp.0 as u16;
            match u {
                0xD800..=0xDBFF => HIGH.set(u),
                0xDC00..=0xDFFF => {
                    if let Some(Ok(c)) = char::decode_utf16([HIGH.replace(0), u]).next() {
                        press(hid, Ev::Char(c));
                    }
                }
                _ => {
                    if let Some(c) = char::from_u32(u as u32).filter(|c| !c.is_control()) {
                        press(hid, Ev::Char(c));
                    }
                }
            }
            return LRESULT(0);
        }
        WM_ACTIVATE => push(hid, Ev::Active(wp.0 & 0xffff != 0)),
        WM_DPICHANGED => {
            push(hid, Ev::Dpi((wp.0 & 0xffff) as u32));
            return LRESULT(0);
        }
        WM_CLOSE => {
            push(hid, Ev::Close);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

fn button(msg: u32) -> Btn {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONUP => Btn::Left,
        WM_RBUTTONDOWN | WM_RBUTTONUP => Btn::Right,
        _ => Btn::Middle,
    }
}

/// Watches for clicks outside our windows, and for navigation keys, while a menu or panel is open.
/// The hooks are removed as soon as it closes; nothing is watched the rest of the time.
///
/// Windows waits for a hook before it goes on, and passes it over if that takes a third of a second.
/// So they are on a thread that does nothing else, and no key is lost to a picture being drawn.
pub mod grab {
    use super::*;
    use crate::sys::core::{grabbed, Grab};
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
    use windows::Win32::System::Threading::*;

    static TARGET: AtomicIsize = AtomicIsize::new(0);
    static KEYS: AtomicBool = AtomicBool::new(false);
    /// The thread that our windows belong to, and the one with the hooks while there are any.
    static OWNER: AtomicU32 = AtomicU32::new(0);
    static HOOKED: AtomicU32 = AtomicU32::new(0);

    /// `all_nav` also claims the arrow keys, Enter and everything that can begin a word (menus); otherwise only Escape
    /// is claimed.
    pub fn start(core: HWND, all_nav: bool) {
        TARGET.store(id(core), Relaxed);
        KEYS.store(all_nav, Relaxed);
        OWNER.store(unsafe { GetCurrentThreadId() }, Relaxed);
        if HOOKED.load(Relaxed) != 0 {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let hooks = [
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(instance()), 0),
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(instance()), 0),
            ];
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let _ = tx.send(GetCurrentThreadId());
            while GetMessageW(&mut MSG::default(), None, 0, 0).as_bool() {}
            for h in hooks.into_iter().flatten() {
                let _ = UnhookWindowsHookEx(h);
            }
        });
        HOOKED.store(rx.recv().unwrap_or(0), Relaxed);
    }

    pub fn stop() {
        let t = HOOKED.swap(0, Relaxed);
        if t != 0 {
            unsafe {
                let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// One that has been stopped may still be called once or twice.
    unsafe fn tell(g: Grab) {
        if HOOKED.load(Relaxed) == GetCurrentThreadId() {
            grabbed(TARGET.load(Relaxed), g);
        }
    }

    unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN) {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            // Title strips and the desktop belong to threads of their own, and count as outside too.
            if window_pid(WindowFromPoint(m.pt)).1 != OWNER.load(Relaxed) {
                tell(Grab::Outside(m.pt.x, m.pt.y));
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }

    unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && HOOKED.load(Relaxed) == GetCurrentThreadId() {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let (vk, keys) = (VIRTUAL_KEY(k.vkCode as u16), KEYS.load(Relaxed));
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            // A letter goes to what begins with it.
            let sign = matches!(vk.0, 0x30..=0x39 | 0x41..=0x5a);
            let nav = vk == VK_ESCAPE || keys && (sign || matches!(vk, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_RETURN));
            // Win+Left is not for a menu, and nor is Ctrl+Esc. They go where they always do, and close it.
            let held = [VK_LWIN, VK_RWIN, VK_CONTROL, VK_MENU].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
            if nav && held {
                if down {
                    tell(Grab::Key(VK_ESCAPE.0 as u32));
                }
            } else if nav {
                if down {
                    tell(Grab::Key(k.vkCode));
                }
                return LRESULT(1);
            }
            if !keys && !down {
                tell(Grab::Passed);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
