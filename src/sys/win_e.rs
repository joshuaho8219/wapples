//! Win+E. Explorer handles the key itself, by running whatever command is registered for "open a new
//! window". Registering another for this user takes the key over without touching anything that
//! exists: the entry goes into the part of the registry that Windows forgets at the next restart,
//! and is taken out again on quit.

use super::reg::{self, Root};
use super::win::wide;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

const KEY: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const COMMAND: &str = r"shell\opennewwindow\command";

fn ours() -> Option<String> {
    Some(format!("\"{}\" --files", std::env::current_exe().ok()?.display()))
}

/// Make Win+E open the Finder. Another program that has done the same is left alone.
pub fn claim() {
    let Some(cmd) = ours() else { return };
    if reg::exists(Root::User, KEY) && !is_ours() {
        crate::log!("another program already handles Win+E");
        return;
    }
    unsafe {
        let mut k = HKEY::default();
        let path = HSTRING::from(format!(r"{KEY}\{COMMAND}"));
        let how = REG_OPTION_VOLATILE;
        if RegCreateKeyExW(HKEY_CURRENT_USER, &path, None, None, how, KEY_WRITE, None, &mut k, None) != ERROR_SUCCESS {
            return;
        }
        let w = wide(&cmd);
        let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
        let _ = RegSetValueExW(k, None, None, REG_SZ, Some(bytes));
        // Empty, so that the one set for everyone does not count.
        let _ = RegSetValueExW(k, w!("DelegateExecute"), None, REG_SZ, Some(&[0, 0]));
        let _ = RegCloseKey(k);
    }
}

/// The entry is there, and a Wapples made it.
fn is_ours() -> bool {
    reg::read_string(Root::User, &format!(r"{KEY}\{COMMAND}"), "").is_some_and(|c| c.to_lowercase().trim_end().ends_with("\" --files"))
}

/// Give the key back to File Explorer.
pub fn release() {
    if is_ours() {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(KEY));
        }
    }
}
