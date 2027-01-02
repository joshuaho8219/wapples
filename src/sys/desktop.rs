//! The window Explorer shows the desktop in, and the icons it has there.

use super::reg::{self, Root};
use super::win::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The view that holds the icons. Normally it is in the window called Progman, but Explorer moves it
/// to another when something has asked it to animate the background.
pub fn view() -> Option<HWND> {
    let inside = |top: HWND| unsafe { FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) }.ok().filter(|h| !h.is_invalid());
    if let Some(v) = unsafe { FindWindowW(w!("Progman"), None) }.ok().and_then(inside) {
        return Some(v);
    }
    let mut prev = None;
    loop {
        let h = unsafe { FindWindowExW(None, prev, w!("WorkerW"), None) }.ok().filter(|h| !h.is_invalid())?;
        if let Some(v) = inside(h) {
            return Some(v);
        }
        prev = Some(h);
    }
}

/// The top-level window the icons are in. Ours go directly in front of it.
pub fn host() -> Option<HWND> {
    view().map(|v| unsafe { GetAncestor(v, GA_ROOT) })
}

pub fn list() -> Option<HWND> {
    unsafe { FindWindowExW(Some(view()?), None, w!("SysListView32"), None) }.ok().filter(|h| !h.is_invalid())
}

/// Whether another program draws a background of its own behind the icons, as Wallpaper Engine does. It
/// may well be one that moves.
pub fn alive() -> bool {
    struct Look {
        shell: u32,
        found: bool,
    }
    unsafe extern "system" fn child(h: HWND, lp: LPARAM) -> BOOL {
        let l = &mut *(lp.0 as *mut Look);
        let r = window_rect(h);
        l.found |= IsWindowVisible(h).as_bool() && r.w() >= 600 && r.h() >= 400 && window_pid(h).0 != l.shell;
        (!l.found).into()
    }
    unsafe {
        let Ok(desk) = FindWindowW(w!("Progman"), None) else { return false };
        let mut l = Look { shell: window_pid(desk).0, found: false };
        let mut look = |h: HWND| {
            let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut l as *mut _ as isize));
            l.found
        };
        if look(desk) {
            return true;
        }
        // Before Windows 11 24H2 there is a window of its own for this.
        let mut prev = None;
        while let Some(h) = FindWindowExW(None, prev, w!("WorkerW"), None).ok().filter(|h| !h.is_invalid()) {
            if IsWindowVisible(h).as_bool() && look(h) {
                return true;
            }
            prev = Some(h);
        }
        false
    }
}

/// The window that shows the background, moving or not, for the compositor to make a live picture of.
pub fn background() -> Option<HWND> {
    unsafe { FindWindowW(w!("Progman"), None) }.ok().filter(|h| !h.is_invalid())
}

/// "Show desktop icons" is switched on in Windows.
pub fn icons_wanted() -> bool {
    reg::read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons").unwrap_or(0) == 0
}

/// Take Explorer's own icons off the screen. The setting in Windows stays as it is, so they are back
/// as soon as Explorer starts afresh. Returns false when there is nothing to hide yet.
pub fn hide_icons() -> bool {
    let Some(l) = list() else { return false };
    unsafe {
        if IsWindowVisible(l).as_bool() {
            let _ = ShowWindowAsync(l, SW_HIDE);
        }
    }
    true
}

pub fn show_icons() {
    if let Some(l) = list().filter(|_| icons_wanted()) {
        unsafe {
            if style(l) & WS_VISIBLE.0 == 0 {
                let _ = ShowWindowAsync(l, SW_SHOWNOACTIVATE);
            }
        }
    }
}
