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
