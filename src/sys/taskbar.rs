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

/// TRIAL: leave something out, to find out what Explorer does not stand.
pub fn skip(c: char) -> bool {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("WAPPLES_SKIP").unwrap_or_default()).contains(c)
}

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

fn state() -> Option<u32> {
    super::tray::direct(|| unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) as u32 })
}

fn set_state(s: u32) {
    let mut d = data(explorer_tray().unwrap_or_default());
    d.lParam = LPARAM(s as isize);
    super::tray::direct(|| unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) });
}

/// Note in `saved` how the taskbar is set up. The caller stores that safely before hiding it.
pub fn remember(saved: &mut Option<u32>) {
    if saved.is_none() {
        *saved = state();
    }
}

pub fn hide() {
    if let Some(s) = state().filter(|s| s & ABS_AUTOHIDE == 0 && !skip('e')) {
        set_state(s | ABS_AUTOHIDE);
    }
    rehide();
}

/// Whether any of Explorer's taskbars can be seen.
pub fn seen() -> bool {
    all_trays().into_iter().any(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Explorer shows its taskbar again after some events; put it away without touching its settings.
pub fn rehide() {
    if skip('f') {
        return;
    }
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
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    await_explorer();
    restore_if_needed(Some(pid));
    if !super::core::running() {
        super::put_back();
    }
}

/// Wait a while for Explorer, which may have gone down together with us.
fn await_explorer() {
    for _ in 0..120 {
        if explorer_tray().is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Put the taskbar back if the saved state says it still needs it. `whose` limits this to state
/// left by one particular process.
pub fn restore_if_needed(whose: Option<u32>) -> bool {
    if explorer_tray().is_none() {
        // Keep the note for when there is a taskbar to restore.
        return false;
    }
    let path = crate::settings::settings_path();
    let mut s = crate::settings::Settings::load(&path);
    let Some(st) = s.restore.claim(whose) else { return false };
    crate::log!("restoring the taskbar");
    show(Some(st));
    let _ = s.save(&path);
    true
}
