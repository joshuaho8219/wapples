//! Screen savers, and when the screen locks.

use super::{param, set_number};
use crate::sys::reg::{self, Root};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const DESKTOP: &str = r"Control Panel\Desktop";

#[derive(Clone, Debug, PartialEq)]
pub struct Saver {
    /// Names and files. The first is none at all.
    pub all: Vec<(String, String)>,
    pub cur: usize,
    /// Minutes.
    pub after: u32,
    /// Ask for the password when it ends.
    pub locks: bool,
}

/// A screen saver has its name as the first of its strings.
fn name_of(path: &Path) -> String {
    let own = unsafe {
        LoadLibraryExW(&HSTRING::from(path), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok().map(|m| {
            let mut b = [0u16; 128];
            let n = LoadStringW(Some(m.into()), 1, PWSTR(b.as_mut_ptr()), b.len() as i32);
            let _ = FreeLibrary(m);
            String::from_utf16_lossy(&b[..n.max(0) as usize])
        })
    };
    own.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
}

pub fn saver() -> Saver {
    let dir = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()) + r"\System32";
    let mut all: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("scr")))
        .map(|p| (name_of(&p), p.to_string_lossy().into_owned()))
        .collect();
    let on = param(SPI_GETSCREENSAVEACTIVE, 0, 0i32).unwrap_or(0) != 0;
    let file = |p: &str| p.rsplit('\\').next().unwrap_or(p).to_lowercase();
    let now = reg::read_string(Root::User, DESKTOP, "SCRNSAVE.EXE").filter(|s| on && !s.is_empty());
    if let Some(n) = now.as_ref().filter(|n| !all.iter().any(|a| file(&a.1) == file(n))) {
        all.push((name_of(Path::new(n)), n.clone()));
    }
    all.sort_by_key(|a| a.0.to_lowercase());
    all.insert(0, ("None".into(), String::new()));
    Saver {
        cur: now.and_then(|n| all.iter().position(|a| !a.1.is_empty() && file(&a.1) == file(&n))).unwrap_or(0),
        all,
        after: param(SPI_GETSCREENSAVETIMEOUT, 0, 600u32).unwrap_or(600).div_ceil(60).max(1),
        locks: param(SPI_GETSCREENSAVESECURE, 0, 0i32).unwrap_or(0) != 0,
    }
}

pub fn choose(path: &str) {
    if path.is_empty() {
        reg::delete_value(DESKTOP, "SCRNSAVE.EXE");
    } else {
        reg::write_string(DESKTOP, "SCRNSAVE.EXE", path);
    }
    set_number(SPI_SETSCREENSAVEACTIVE, !path.is_empty() as u32, 0);
}

pub fn set_after(minutes: u32) {
    set_number(SPI_SETSCREENSAVETIMEOUT, minutes.max(1) * 60, 0);
}

pub fn set_locks(on: bool) {
    set_number(SPI_SETSCREENSAVESECURE, on as u32, 0);
}

/// Show it now, or the window to set it up in.
pub fn run(path: &str, set_up: Option<isize>) {
    use std::os::windows::process::CommandExt;
    let arg = set_up.map_or("/s".to_string(), |h| format!("/c:{h}"));
    if let Err(e) = std::process::Command::new(path).arg(arg).creation_flags(crate::sys::trouble::ITS_OWN_BOXES).spawn() {
        crate::log!("screen saver {path}: {e}");
    }
}

/// Seconds after the screen goes dark until the password is asked for. None is never.
pub fn password_after() -> Option<u32> {
    match reg::read_dword(Root::User, DESKTOP, "DelayLockInterval") {
        Some(u32::MAX) => None,
        v => Some(v.unwrap_or(0)),
    }
}

pub fn set_password_after(secs: Option<u32>) {
    reg::write_dword(DESKTOP, "DelayLockInterval", secs.unwrap_or(u32::MAX));
}

/// Use a picture for the lock screen.
pub fn set_lock_picture(path: &str) -> std::result::Result<(), String> {
    let run = || -> Result<()> {
        let f = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        windows::System::UserProfile::LockScreen::SetImageFileAsync(&f)?.join()
    };
    run().map_err(|e| e.message())
}

/// The picture on it now.
pub fn lock_picture() -> Option<Vec<u8>> {
    use windows::Storage::Streams::*;
    let s = windows::System::UserProfile::LockScreen::GetImageStream().ok()?;
    let n = s.Size().ok().filter(|n| *n > 0 && *n < 64 << 20)? as u32;
    let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    r.LoadAsync(n).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    r.ReadBytes(&mut b).ok()?;
    Some(b)
}

/// Start the one in use, by what the headers call SC_SCREENSAVE, as if nobody had been there for a while.
pub fn start(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(crate::sys::win::hw(h)), WM_SYSCOMMAND, WPARAM(0xF140), LPARAM(0));
    }
}
