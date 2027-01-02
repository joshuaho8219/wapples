//! How this PC is set up: what Windows' own Settings read and change, for System Settings.
//!
//! Only what Windows documents, or has kept the same for many versions, is changed from here. The
//! rest is shown, with a way to the page in Windows that changes it.

pub mod about;
pub mod bluetooth;
pub mod disks;
pub mod displays;
pub mod ease;
pub mod energy;
pub mod input;
pub mod login;
pub mod net;
pub mod notices;
pub mod people;
pub mod printers;
pub mod programs;
pub mod safety;
pub mod saver;
pub mod sound;
pub mod time;
pub mod update;
pub mod wifi;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ask for one of the parameters that Windows keeps for the user.
pub fn param<T: Copy>(what: SYSTEM_PARAMETERS_INFO_ACTION, n: u32, mut v: T) -> Option<T> {
    unsafe {
        SystemParametersInfoW(what, n, Some(&mut v as *mut T as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    Some(v)
}

/// Change one, for good, and let every program know. Some are given as a pointer, some as a number.
pub fn set_param<T: Copy>(what: SYSTEM_PARAMETERS_INFO_ACTION, n: u32, mut v: T) -> bool {
    unsafe { SystemParametersInfoW(what, n, Some(&mut v as *mut T as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

pub fn set_number(what: SYSTEM_PARAMETERS_INFO_ACTION, n: u32, v: usize) -> bool {
    unsafe { SystemParametersInfoW(what, n, Some(v as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

/// Tell every program that settings of some kind have changed.
pub fn tell(what: &'static str) {
    std::thread::spawn(move || unsafe {
        let s = HSTRING::from(what);
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    });
}

/// Run a program of Windows' with an administrator's rights, which Windows asks for itself.
pub fn elevated(exe: &str, args: &str) -> bool {
    elevated_for(exe, args, 30_000) == Some(0)
}

/// The same with something that may take this many milliseconds. Returns what it ended with, or nothing if it was
/// not allowed to run.
pub fn elevated_for(exe: &str, args: &str, ms: u32) -> Option<u32> {
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let (exe, args) = (HSTRING::from(exe), HSTRING::from(args));
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if ShellExecuteExW(&mut i).is_err() || i.hProcess.is_invalid() {
            return None;
        }
        WaitForSingleObject(i.hProcess, ms);
        let mut code = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        Some(code)
    }
}
