//! A small capped log at `%LOCALAPPDATA%\Wapples\wapples.log`. It records failures and lifecycle
//! events only; never window titles, file names, searches or anything typed. (Setting
//! `WAPPLES_VERBOSE`, as the tests do, adds layout details that include app and file names.)

use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const MAX: u64 = 256 * 1024;

pub fn write(msg: &str) {
    let _g = LOCK.lock();
    let dir = crate::settings::cache_dir();
    let path = dir.join("wapples.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX) {
        let _ = std::fs::rename(&path, dir.join("wapples.old.log"));
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {msg}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    }
    if std::env::var_os("WAPPLES_VERBOSE").is_some() {
        eprintln!("{msg}");
    }
}

/// Say more than usual, such as where everything is on screen. The tests click on things by that.
pub fn verbose() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("WAPPLES_VERBOSE").is_some())
}

#[macro_export]
macro_rules! log {
    ($($a:tt)*) => { $crate::log::write(&format!($($a)*)) };
}
