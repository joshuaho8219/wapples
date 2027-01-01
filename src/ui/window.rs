//! Window creation and message translation shared by every surface.

use crate::event::{push, Btn, Ev};
use crate::geom::IRect;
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
    /// An ordinary window with a taskbar presence.
    App,
    /// The same, and one that Windows can size, snap and maximise. Only the top of its frame is ours
    /// to draw; the other edges are there, but invisible.
    Frame,
    /// Lies over the desktop, behind everything else, and stays there even while it has the keyboard.
    /// There is nothing to see of it.
    Ground,
}

pub struct Window {
    pub hwnd: HWND,
    pub kind: Kind,
    pub rect: IRect,
    pub scale: f32,
    pub surface: Option<Surface>,
    visible: bool,
}

const CLASS: PCWSTR = w!("WapplesSurface");
/// Windows of the Finder, which belong to another process and count as an app of their own.
pub const FINDER: PCWSTR = w!("WapplesFinder");
/// The sheets that lie over the desktop.
pub const GROUND: PCWSTR = w!("WapplesDesktop");
/// Sent by the shell when a folder being watched has changed.
pub const WM_CHANGED: u32 = WM_APP + 7;

thread_local! {
    /// Client-pixel strips that drag the window, per window.
    static DRAG: RefCell<HashMap<isize, Vec<IRect>>> = RefCell::new(HashMap::new());
    static TRACKING: Cell<isize> = const { Cell::new(0) };
    /// Pointer shapes other than the arrow, per window.
    static CURSOR: RefCell<HashMap<isize, PCWSTR>> = RefCell::new(HashMap::new());
}

thread_local! {
    /// Called from inside Windows' own loops, such as the one that runs while a window is being
    /// resized, so that there is something to see in the meantime.
    static PUMP: Cell<Option<fn()>> = const { Cell::new(None) };
    static SMALLEST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static HEADROOM: Cell<f32> = const { Cell::new(0.0) };
    static REACHING: Cell<bool> = const { Cell::new(false) };
}

pub fn set_pump(f: fn()) {
    PUMP.set(Some(f));
}

/// The least a `Frame` window can be made, in DIPs.
pub fn set_smallest(w: i32, h: i32) {
    SMALLEST.set((w, h));
}

/// Room that other windows leave above them for a strip of ours, in DIPs. A maximised `Frame` window
/// has its buttons inside, and takes that room itself.
pub fn set_headroom(h: f32) {
    HEADROOM.set(h);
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
    DRAG.with(|d| d.borrow_mut().insert(id(h), r));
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

impl Window {
    pub fn new(gpu: &Gpu, kind: Kind, title: &str, rect: IRect, scale: f32) -> Result<Window> {
        let comp = gpu.dcomp.is_some();
        let mut ex = match kind {
            Kind::Overlay => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            Kind::Panel => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            Kind::Sensor => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            Kind::Focus => WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            Kind::App | Kind::Frame => WS_EX_APPWINDOW,
            Kind::Ground => WS_EX_TOOLWINDOW,
        };
        if kind != Kind::Sensor {
            ex |= if comp { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
        }
        let style = match kind {
            Kind::App => WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            Kind::Frame => WS_OVERLAPPEDWINDOW,
            _ => WS_POPUP,
        };
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                if kind == Kind::Frame { FINDER } else { CLASS },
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
            if kind == Kind::Frame {
                let none = DWMNCRP_DISABLED.0;
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &none as *const _ as _, 4);
            } else {
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            }
            let square = DWMWCP_DONOTROUND.0;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const _ as _, 4);
            let mut w = Window { hwnd, kind, rect, scale, surface: None, visible: false };
            if kind == Kind::Frame {
                // The part inside the invisible edges is all that is ever drawn on.
                w.rect = client_rect(hwnd);
            }
            if kind != Kind::Sensor {
                w.surface = Some(Surface::new(gpu, hwnd, w.rect.w() as u32, w.rect.h() as u32, scale)?);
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
            Some(Window { hwnd, kind: Kind::Overlay, rect, scale, surface: None, visible: false })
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
            Some(Window { hwnd, kind: Kind::Overlay, rect: IRect::default(), scale: 1.0, surface: None, visible: false })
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
            Some(Window { hwnd, kind: Kind::Sensor, rect: IRect::default(), scale: 1.0, surface: None, visible: false })
        }
    }

    /// A sheet over the desktop. `composed` when there is a compositor, which then needs no memory for
    /// something that is never drawn.
    pub fn ground(rect: IRect, scale: f32, composed: bool) -> Option<Window> {
        unsafe {
            let ex = WS_EX_TOOLWINDOW | if composed { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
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
            Some(Window { hwnd, kind: Kind::Ground, rect, scale, surface: None, visible: false })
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

    /// Catch up with a size that Windows gave the window.
    pub fn fit(&mut self, gpu: &Gpu, scale: f32) -> Result<()> {
        let r = client_rect(self.hwnd);
        let same = (r.w(), r.h()) == (self.rect.w(), self.rect.h()) && scale == self.scale;
        (self.rect, self.scale) = (r, scale);
        if same || r.is_empty() {
            return Ok(());
        }
        match &mut self.surface {
            Some(s) => s.resize(gpu, r.w() as u32, r.h() as u32, scale),
            None => Ok(()),
        }
    }

    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            let how = if matches!(self.kind, Kind::Focus | Kind::App | Kind::Frame) { SW_SHOW } else { SW_SHOWNOACTIVATE };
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

    /// Keep this window out of screen captures. Only used while the glass is showing live screen
    /// content, where it would otherwise see itself.
    /// Returns false where Windows cannot do this.
    pub fn exclude_from_capture(&self, on: bool) -> bool {
        unsafe { SetWindowDisplayAffinity(self.hwnd, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }).is_ok() }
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

/// The inside of a window, in screen pixels.
pub fn client_rect(h: HWND) -> IRect {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    unsafe {
        let _ = GetClientRect(h, &mut r);
        let _ = ClientToScreen(h, &mut p);
    }
    IRect::from(r).offset(p.x, p.y)
}

/// Width of the edges that size a window.
fn border(h: HWND) -> i32 {
    if ex_style(h) & WS_EX_LAYERED.0 != 0 {
        // Without a compositor, a window's picture covers its frame as well, so it has none.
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

/// That room in pixels, where the display a window is on really has it.
fn headroom(h: HWND) -> i32 {
    let room = unsafe { (HEADROOM.get() * GetDpiForWindow(h) as f32 / 96.0).round() as i32 };
    let m = monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
    if m.is_some_and(|m| m.work.t - m.rect.t >= room) {
        room
    } else {
        0
    }
}

/// Have a maximised window take the room above it that others need for their strip. On the main display
/// it does so by itself, going by WM_GETMINMAXINFO; on others, Windows may have ideas of its own.
pub unsafe fn reach_up(h: HWND) {
    let room = headroom(h);
    if room == 0 || !IsZoomed(h).as_bool() || IsIconic(h).as_bool() || REACHING.get() {
        return;
    }
    let Some(m) = monitor_info(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) else { return };
    let r = window_rect(h);
    let (top, bottom) = (m.work.t - room - border(h), m.work.b + border(h));
    if (r.t, r.b) != (top, bottom) {
        // Only once: whatever comes of it has to do.
        REACHING.set(true);
        let done = SetWindowPos(h, None, r.l, top, r.w(), bottom - top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        REACHING.set(false);
        if crate::log::verbose() {
            crate::log!("maximised at {r:?}, asked for {top} to {bottom}: {done:?}, {:?}", window_rect(h));
        }
    }
}

/// Messages that only matter to a window with a real frame. `None` leaves the rest to the others.
unsafe fn frame_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let hid = id(h);
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            let r = &mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
            let b = border(h);
            r.left += b;
            r.right -= b;
            r.bottom -= b;
            if IsZoomed(h).as_bool() {
                // Maximised windows hang over the edges by the width of their borders.
                r.top += b;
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
            if p.y < border(h) / 2 + 1 && !IsZoomed(h).as_bool() {
                return Some(LRESULT(HTTOP as isize));
            }
            let drag = DRAG.with(|d| d.borrow().get(&hid).is_some_and(|v| v.iter().any(|r| r.contains(p.x, p.y))));
            Some(LRESULT(if drag { HTCAPTION } else { HTCLIENT } as isize))
        }
        WM_NCPAINT => Some(LRESULT(0)),
        WM_NCACTIVATE => Some(LRESULT(1)),
        WM_GETMINMAXINFO => {
            let (w, k) = (SMALLEST.get(), GetDpiForWindow(h) as f32 / 96.0);
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: (w.0 as f32 * k) as i32, y: (w.1 as f32 * k) as i32 };
            // What is there already is the whole display, and Windows makes the work area of it afterwards.
            // Anything smaller is taken as it is, measured from the corner of the display.
            let (room, b) = (headroom(h), border(h));
            if let Some(i) = monitor_info(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)).filter(|_| room > 0) {
                m.ptMaxPosition = POINT { x: i.work.l - i.rect.l - b, y: i.work.t - i.rect.t - room - b };
                m.ptMaxSize = POINT { x: i.work.w() + 2 * b, y: i.work.h() + room + 2 * b };
            }
            Some(LRESULT(0))
        }
        WM_WINDOWPOSCHANGED => {
            let p = &*(lp.0 as *const WINDOWPOS);
            if !IsIconic(h).as_bool() {
                if p.flags.0 & SWP_NOSIZE.0 == 0 {
                    push(hid, Ev::Resized);
                } else if p.flags.0 & SWP_NOMOVE.0 == 0 {
                    push(hid, Ev::Moved(p.x, p.y));
                }
            }
            push(hid, Ev::Paint);
            pump();
            reach_up(h);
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

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let kind = GetWindowLongPtrW(h, GWLP_USERDATA) as u8;
    let is = |k: Kind| kind == k as u8;
    let hid = id(h);
    if is(Kind::Frame) {
        if let Some(r) = frame_message(h, msg, wp, lp) {
            return r;
        }
    }
    match msg {
        WM_NCCREATE => {
            let cs = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(h, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        WM_MOUSEACTIVATE if !is(Kind::Focus) && !is(Kind::App) && !is(Kind::Frame) && !is(Kind::Ground) => {
            return LRESULT(MA_NOACTIVATE as isize)
        }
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
            let _ = ValidateRect(Some(h), None);
            push(hid, Ev::Paint);
            return LRESULT(0);
        }
        WM_NCHITTEST if is(Kind::App) => {
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            let _ = ScreenToClient(h, &mut p);
            let drag = DRAG.with(|d| d.borrow().get(&hid).is_some_and(|v| v.iter().any(|r| r.contains(p.x, p.y))));
            return LRESULT(if drag { HTCAPTION } else { HTCLIENT } as isize);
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
            push(hid, Ev::Down(button(msg), x, y));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = xy(lp);
            push(hid, Ev::Up(button(msg), x, y));
            return LRESULT(0);
        }
        WM_XBUTTONUP => {
            let (x, y) = xy(lp);
            push(hid, Ev::Up(if wp.0 >> 16 & 0xffff == 1 { Btn::Back } else { Btn::Ahead }, x, y));
            return LRESULT(1);
        }
        WM_LBUTTONDBLCLK => {
            // The second press of a double click still counts as a press.
            SetCapture(h);
            let (x, y) = xy(lp);
            push(hid, Ev::Down(Btn::Left, x, y));
            push(hid, Ev::Double(x, y));
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            let _ = ScreenToClient(h, &mut p);
            let d = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
            push(hid, Ev::Wheel(d, p.x, p.y));
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            push(hid, Ev::Key { vk: wp.0 as u32, down: true });
            if msg == WM_KEYDOWN {
                return LRESULT(0);
            }
        }
        WM_KEYUP => {
            push(hid, Ev::Key { vk: wp.0 as u32, down: false });
            return LRESULT(0);
        }
        WM_CHAR => {
            thread_local!(static HIGH: Cell<u16> = const { Cell::new(0) });
            let u = wp.0 as u16;
            match u {
                0xD800..=0xDBFF => HIGH.set(u),
                0xDC00..=0xDFFF => {
                    if let Some(Ok(c)) = char::decode_utf16([HIGH.replace(0), u]).next() {
                        push(hid, Ev::Char(c));
                    }
                }
                _ => {
                    if let Some(c) = char::from_u32(u as u32).filter(|c| !c.is_control()) {
                        push(hid, Ev::Char(c));
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MOVE if is(Kind::App) => {
            let r = window_rect(h);
            // Minimising reports a position far off screen.
            if !IsIconic(h).as_bool() {
                push(hid, Ev::Moved(r.l, r.t));
            }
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
pub mod grab {
    use super::*;

    thread_local! {
        static HOOKS: RefCell<Vec<HHOOK>> = const { RefCell::new(vec![]) };
        static KEYS: Cell<bool> = const { Cell::new(false) };
    }
    static TARGET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    /// `all_nav` also claims the arrow keys and Enter (menus); otherwise only Escape is claimed.
    pub fn start(core: HWND, all_nav: bool) {
        TARGET.store(id(core), std::sync::atomic::Ordering::Relaxed);
        KEYS.set(all_nav);
        HOOKS.with(|k| {
            let mut k = k.borrow_mut();
            if k.is_empty() {
                unsafe {
                    k.extend(SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(instance()), 0));
                    k.extend(SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(instance()), 0));
                }
            }
        });
    }

    pub fn stop() {
        HOOKS.with(|k| {
            for h in k.borrow_mut().drain(..) {
                unsafe {
                    let _ = UnhookWindowsHookEx(h);
                }
            }
        });
    }

    unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN) {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            // Title strips and the desktop belong to threads of their own, and count as outside too.
            if window_pid(WindowFromPoint(m.pt)).1 != windows::Win32::System::Threading::GetCurrentThreadId() {
                push(TARGET.load(std::sync::atomic::Ordering::Relaxed), Ev::OutsideClick(m.pt.x, m.pt.y));
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }

    unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let vk = VIRTUAL_KEY(k.vkCode as u16);
            let nav = vk == VK_ESCAPE || (KEYS.get() && matches!(vk, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_RETURN));
            // Win+Left is not for a menu, and nor is Ctrl+Esc. They go where they always do, and close it.
            let held = [VK_LWIN, VK_RWIN, VK_CONTROL, VK_MENU].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
            if nav && held {
                if matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    push(TARGET.load(std::sync::atomic::Ordering::Relaxed), Ev::GrabbedKey(VK_ESCAPE.0 as u32));
                }
            } else if nav {
                if matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    push(TARGET.load(std::sync::atomic::Ordering::Relaxed), Ev::GrabbedKey(k.vkCode));
                }
                return LRESULT(1);
            }
            if !KEYS.get() && matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
                push(TARGET.load(std::sync::atomic::Ordering::Relaxed), Ev::PassedKey);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
