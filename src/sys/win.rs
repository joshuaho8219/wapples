//! Thin helpers over Win32.

use crate::geom::{irect, IRect};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hw(h: isize) -> HWND {
    HWND(h as *mut _)
}

pub fn id(h: HWND) -> isize {
    h.0 as isize
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// Seconds since the program started.
pub fn now() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

impl From<RECT> for IRect {
    fn from(r: RECT) -> IRect {
        irect(r.left, r.top, r.right, r.bottom)
    }
}

impl From<IRect> for RECT {
    fn from(r: IRect) -> RECT {
        RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
    }
}

pub fn window_rect(h: HWND) -> IRect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r.into()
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

/// Whether this is a window of the Finder, or of one of our other apps.
pub fn is_finder(h: HWND) -> bool {
    class_name(h) == "WapplesFinder"
}

/// The app of ours that a window belongs to, by the name it has inside the program.
pub fn our_app(h: HWND) -> Option<&'static crate::logic::ours::Ours> {
    crate::logic::ours::by_id(class_name(h).strip_prefix(crate::ui::window::APP)?)
}

/// A window that draws its own round buttons.
pub fn is_ours(h: HWND) -> bool {
    is_finder(h) || our_app(h).is_some()
}

/// The whole of the screen that a window is on.
pub fn monitor_rect(h: HWND) -> IRect {
    monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }).map_or(IRect::default(), |m| m.rect)
}

/// Whether there is room above a maximised window for a strip this many DIPs high. There is none while
/// Explorer, which keeps the edges of the screen free for others, is not running.
pub fn has_headroom(h: HWND, strip: f32) -> bool {
    let m = monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
    m.is_some_and(|m| crate::logic::framing::kept((frame_rect(h).t - m.rect.t) as f32 / m.scale - strip))
}

/// What there is on a display for a window of ours, which needs no strip above it, where this much is kept for those of
/// others. In DIPs.
pub fn room_without(m: &Monitor, strip: f32) -> IRect {
    let ours = strip > 0.0 && crate::logic::framing::kept((m.work.t - m.rect.t) as f32 / m.scale - strip);
    let top = if ours { m.work.t - (strip * m.scale).round() as i32 } else { m.work.t };
    irect(m.work.l, top.max(m.rect.t), m.work.r, m.work.b)
}

/// Whether Windows has a window snapped into place. Nothing older than 2019 can say.
pub fn is_arranged(h: HWND) -> bool {
    type Ask = unsafe extern "system" fn(HWND) -> i32;
    static F: std::sync::OnceLock<Option<Ask>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| {
        system_fn(windows::core::w!("user32.dll"), windows::core::s!("IsWindowArranged"))
            .map(|f| unsafe { std::mem::transmute::<_, Ask>(f) })
    });
    f.is_some_and(|f| unsafe { f(h) != 0 })
}

/// The visible frame, without the invisible resize borders `GetWindowRect` includes.
pub fn frame_rect(h: HWND) -> IRect {
    if is_ours(h) {
        // It draws its frame itself, all of it on the inside, and the compositor knows nothing of that.
        return client_rect(h);
    }
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, std::mem::size_of::<RECT>() as u32).is_ok()
            && r.right > r.left
        {
            return r.into();
        }
    }
    window_rect(h)
}

pub fn is_cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4).is_ok() && v != 0 }
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// Caption text. Uses the copy the window manager keeps, so a hung app cannot stall us.
pub fn window_text(h: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { InternalGetWindowText(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn window_pid(h: HWND) -> (u32, u32) {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    (pid, tid)
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Look up a system function that may not exist on every Windows version.
pub fn system_fn(dll: PCWSTR, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::*;
    unsafe { GetProcAddress(GetModuleHandleW(dll).ok()?, name) }
}

/// The application user model ID of a packaged process.
pub fn process_aumid(pid: u32) -> Option<String> {
    type Get = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> i32;
    static GET: std::sync::OnceLock<Option<Get>> = std::sync::OnceLock::new();
    let get = (*GET.get_or_init(|| {
        system_fn(w!("kernel32.dll"), s!("GetApplicationUserModelId")).map(|f| unsafe { std::mem::transmute::<_, Get>(f) })
    }))?;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 256];
        let mut n = b.len() as u32;
        let r = get(p, &mut n, b.as_mut_ptr());
        let _ = CloseHandle(p);
        (r == 0).then(|| from_wide(&b))
    }
}

pub fn style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 }
}

pub fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

/// Whether the window belongs on a taskbar: visible, on this desktop, and a real top-level app window.
pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = ex_style(h);
        if ex & WS_EX_APPWINDOW.0 == 0 {
            if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
                return false;
            }
            if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                return false;
            }
        }
        if is_cloaked(h) || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let c = class_name(h);
        !matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow")
    }
}

/// Bring a window forward, restoring it first if it is minimised.
pub fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() {
            SwitchToThisWindow(h, true);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    pub rect: IRect,
    pub work: IRect,
    pub scale: f32,
    pub primary: bool,
    pub device: String,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut hs: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut hs as *mut _ as isize));
    }
    let mut out: Vec<Monitor> = hs.into_iter().filter_map(monitor_info).collect();
    out.sort_by_key(|m| (!m.primary, m.rect.l, m.rect.t));
    out
}

pub fn monitor_info(m: HMONITOR) -> Option<Monitor> {
    unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(m, &mut mi as *mut _ as _).ok().ok()?;
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some(Monitor {
            handle: m.0 as isize,
            rect: mi.monitorInfo.rcMonitor.into(),
            work: mi.monitorInfo.rcWork.into(),
            scale: dx as f32 / 96.0,
            primary: mi.monitorInfo.dwFlags & 1 != 0,
            device: from_wide(&mi.szDevice),
        })
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Whether a key is held, or was when the event being dealt with happened.
pub fn key_down(vk: VIRTUAL_KEY) -> bool {
    let bit = match vk {
        VK_MENU => 1,
        VK_CONTROL => 2,
        VK_SHIFT => 4,
        _ => 0,
    };
    match crate::event::held() {
        Some(h) if bit != 0 => h & bit != 0,
        _ => unsafe { GetKeyState(vk.0 as i32) < 0 },
    }
}

/// What is held at this moment, to go with an event.
pub fn held_now() -> crate::event::Held {
    let down = |vk: VIRTUAL_KEY| (unsafe { GetKeyState(vk.0 as i32) } < 0) as u32;
    down(VK_MENU) | down(VK_CONTROL) << 1 | down(VK_SHIFT) << 2
}

/// Press a chord such as Win+A as if typed. Modifiers the user is physically holding are released
/// first so they cannot change its meaning.
pub fn send_chord(keys: &[VIRTUAL_KEY]) {
    let ki = |vk: VIRTUAL_KEY, up: bool| {
        let ext = matches!(
            vk,
            VK_LWIN
                | VK_RWIN
                | VK_LEFT
                | VK_RIGHT
                | VK_UP
                | VK_DOWN
                | VK_HOME
                | VK_END
                | VK_PRIOR
                | VK_NEXT
                | VK_INSERT
                | VK_DELETE
                | VK_SNAPSHOT
        );
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    };
    let mut seq = vec![];
    for m in [VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN] {
        if unsafe { GetAsyncKeyState(m.0 as i32) } < 0 {
            seq.push(ki(m, true));
        }
    }
    seq.extend(keys.iter().map(|k| ki(*k, false)));
    seq.extend(keys.iter().rev().map(|k| ki(*k, true)));
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
}

/// Send a message to another program, giving up quickly if it is not responding.
pub fn send_timeout(h: HWND, msg: u32, wp: usize, lp: isize, ms: u32) -> Option<usize> {
    let mut r = 0usize;
    let ok = unsafe { SendMessageTimeoutW(h, msg, WPARAM(wp), LPARAM(lp), SMTO_ABORTIFHUNG | SMTO_NORMAL, ms, Some(&mut r)) };
    (ok.0 != 0).then_some(r)
}

/// The shortcut that opens notifications: a panel of its own on Windows 11, the action centre before.
pub fn notification_keys() -> Vec<VIRTUAL_KEY> {
    vec![VK_LWIN, if os_build() >= 22000 { VK_N } else { VK_A }]
}

pub fn os_build() -> u32 {
    static B: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *B.get_or_init(|| {
        crate::sys::reg::read_string(crate::sys::reg::Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    })
}

// ---- Attributes that Windows' headers leave out, though its documentation does not ----

#[repr(C)]
struct Composition {
    what: u32,
    data: *const core::ffi::c_void,
    size: usize,
}

crate::late! { "user32.dll"
    fn SetWindowCompositionAttribute(h: HWND, d: *const Composition) -> BOOL = BOOL(0);
}

pub fn set_composition<T>(h: HWND, what: u32, v: &T) -> bool {
    let d = Composition { what, data: v as *const T as _, size: size_of::<T>() };
    unsafe { SetWindowCompositionAttribute(h, &d).as_bool() }
}

/// Have a window take no part when somebody peeks at the desktop. That also leaves it out of the views in
/// which the compositor shows all windows, and out of nothing else.
pub fn leave_out(h: HWND) -> bool {
    let on = BOOL::from(true);
    unsafe { DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4).is_ok() }
}

/// Leave a window of ours out of what desktop duplication sees, so that glass can look at the screen
/// without seeing itself. Ordinary screenshots show the window all the same, but programs that record the
/// screen through desktop duplication miss it too.
pub fn hide_from_duplication(h: HWND, hide: bool) -> bool {
    const EXCLUDED_FROM_DDA: u32 = 24;
    os_build() >= 19041 && set_composition(h, EXCLUDED_FROM_DDA, &BOOL::from(hide))
}

/// How bright ordinary white is shown on a display with more range, in units of 80 candela.
pub fn sdr_white(device: &str) -> f32 {
    super::pc::displays::white(device).unwrap_or(2.5)
}

/// Do something while a window of ours, and others that belong to it, are missing from every picture of the
/// screen, though not from the screen itself. Returns nothing where Windows cannot do that.
pub fn without<T>(h: HWND, more: &[HWND], f: impl FnOnce() -> T) -> Option<T> {
    unsafe {
        // Older ones would show a black rectangle instead.
        if os_build() < 19041 || SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE).is_err() {
            return None;
        }
        for m in more {
            let _ = SetWindowDisplayAffinity(*m, WDA_EXCLUDEFROMCAPTURE);
        }
        let _ = DwmFlush();
        let _ = DwmFlush();
        let v = f();
        for w in more.iter().chain([&h]) {
            let _ = SetWindowDisplayAffinity(*w, WDA_NONE);
        }
        Some(v)
    }
}
