//! Signing out, restarting and shutting down.

use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exit {
    LogOut,
    Restart,
    ShutDown,
}

/// Programs are asked to close normally, so unsaved work still gets its prompt.
pub fn exit_windows(how: Exit) {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok).is_ok() {
            let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            if LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut tp.Privileges[0].Luid).is_ok() {
                tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                let _ = AdjustTokenPrivileges(tok, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(tok);
        }
        let flags = match how {
            Exit::LogOut => EWX_LOGOFF,
            Exit::Restart => EWX_REBOOT,
            // Hybrid is what the Start menu does. Where fast startup is off, only the last flag cuts the power.
            Exit::ShutDown => EWX_HYBRID_SHUTDOWN | EWX_SHUTDOWN | EWX_POWEROFF,
        };
        if let Err(e) = ExitWindowsEx(flags, SHTDN_REASON_FLAG_PLANNED) {
            crate::log!("sign out or shut down failed: {e}");
        }
    }
}
