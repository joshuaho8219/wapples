//! Hiding and restoring the Windows taskbar.
//!
//! Nothing is removed or replaced: Explorer keeps running and keeps its taskbar. The window is
//! hidden, and its auto-hide flag is switched on so Windows gives the space back. Both are undone
//! on exit, by a guardian process if this one dies unexpectedly.

use super::win::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Explorer's own tray window, skipping the stand-in this program creates to receive tray icons.
pub fn explorer_tray() -> Option<HWND> {
    let me = unsafe { GetCurrentProcessId() };
    let mut prev = None;
    loop {
        let h = unsafe { FindWindowExW(None, prev, w!("Shell_TrayWnd"), None) }.ok().filter(|h| !h.is_invalid())?;
        if window_pid(h).0 != me {
            return Some(h);
        }
        prev = Some(h);
    }
}

pub fn all_trays() -> Vec<HWND> {
    let mut out: Vec<HWND> = explorer_tray().into_iter().collect();
    let mut prev = None;
    while let Some(h) = unsafe { FindWindowExW(None, prev, w!("Shell_SecondaryTrayWnd"), None) }.ok().filter(|h| !h.is_invalid()) {
        out.push(h);
        prev = Some(h);
    }
    out
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}

fn state() -> u32 {
    super::tray::direct(|| unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 })
}

fn set_state(s: u32) {
    let mut d = data(explorer_tray().unwrap_or_default());
    d.lParam = LPARAM(s as isize);
    super::tray::direct(|| unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) });
}

/// Hide the taskbar, remembering in `saved` how it was set up. The caller persists `saved`
/// before relying on it.
pub fn remember(saved: &mut Option<u32>) {
    if saved.is_none() {
        *saved = Some(state());
    }
}

pub fn hide() {
    if state() & ABS_AUTOHIDE == 0 {
        set_state(state() | ABS_AUTOHIDE);
    }
    rehide();
}

/// Explorer shows its taskbar again after some events; put it away without touching its settings.
pub fn rehide() {
    for h in all_trays() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = SetWindowPos(
                    h,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
    }
}

pub fn show(saved: Option<u32>) {
    if let Some(s) = saved {
        set_state(s);
    }
    for h in all_trays() {
        unsafe {
            let _ = SetWindowPos(
                h,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

/// Start a tiny second process that waits for this one to end and restores the taskbar if we
/// did not get the chance to.
pub fn spawn_guardian() {
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let me = unsafe { GetCurrentProcessId() };
        const DETACHED: u32 = 0x0000_0008;
        if let Err(e) = std::process::Command::new(exe).args(["--guardian", &me.to_string()]).creation_flags(DETACHED).spawn() {
            crate::log!("could not start the guardian: {e}");
        }
    }
}

/// Body of the guardian process.
pub fn guard(pid: u32) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            restore_if_needed(Some(pid));
            return;
        };
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        WaitForSingleObject(p, INFINITE);
        let _ = CloseHandle(p);
    }
    restore_if_needed(Some(pid));
}

/// Put the taskbar back if the saved state says it still needs it. `whose` limits this to state
/// left by one particular process.
pub fn restore_if_needed(whose: Option<u32>) -> bool {
    let path = crate::settings::settings_path();
    let mut s = crate::settings::Settings::load(&path);
    let Some(st) = s.restore.claim(whose) else { return false };
    crate::log!("restoring the taskbar");
    show(Some(st));
    let _ = s.save(&path);
    true
}
