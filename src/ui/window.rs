//! Window creation and message translation shared by every surface.

use crate::event::{push, Btn, Ev};
use crate::geom::IRect;
use crate::gfx::{Gpu, Surface};
use crate::sys::win::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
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

thread_local! {
    /// Client-pixel strips that drag the window, per window.
    static DRAG: RefCell<HashMap<isize, Vec<IRect>>> = RefCell::new(HashMap::new());
    static TRACKING: Cell<isize> = const { Cell::new(0) };
    /// Pointer shapes other than the arrow, per window.
    static CURSOR: RefCell<HashMap<isize, PCWSTR>> = RefCell::new(HashMap::new());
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
            Kind::App => WS_EX_APPWINDOW,
        };
        if kind != Kind::Sensor {
            ex |= if comp { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
        }
        let style = if kind == Kind::App { WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX } else { WS_POPUP };
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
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
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
            let square = DWMWCP_DONOTROUND.0;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const _ as _, 4);
            let mut w = Window { hwnd, kind, rect, scale, surface: None, visible: false };
            if kind != Kind::Sensor {
                w.surface = Some(Surface::new(gpu, hwnd, rect.w() as u32, rect.h() as u32, scale)?);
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

    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            let how = if matches!(self.kind, Kind::Focus | Kind::App) { SW_SHOW } else { SW_SHOWNOACTIVATE };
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

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32)
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let kind = GetWindowLongPtrW(h, GWLP_USERDATA) as u8;
    let is = |k: Kind| kind == k as u8;
    let hid = id(h);
    match msg {
        WM_NCCREATE => {
            let cs = &*(lp.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(h, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        WM_MOUSEACTIVATE if !is(Kind::Focus) && !is(Kind::App) => return LRESULT(MA_NOACTIVATE as isize),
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
            if window_pid(WindowFromPoint(m.pt)).0 != windows::Win32::System::Threading::GetCurrentProcessId() {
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
            if nav {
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
