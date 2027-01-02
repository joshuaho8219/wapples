//! Gets the program that reaches the controls of AirPods, and takes it away again. It has an installer of its own,
//! and Windows asks for an administrator's permission for both.

use super::pipe::service;
use crate::ai::fetch::{self, Why as Failed};
use crate::logic::parts::{Keep, Piece};
use crate::logic::pods::helper::*;
use crate::sys::pc::elevated_for;
use crate::sys::reg::{self, Root};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Threading::*;

static FILE: Piece = Piece { url: LINK, size: SIZE, sum: SHA256, keep: Keep::File("super-airpods.exe") };

/// How it is doing, as far as that can be seen from outside. Once it runs, it says so itself.
pub fn state() -> Helper {
    let flag = |n: &str| reg::read_dword(Root::Machine, STATE, n) == Some(1);
    let Some(s) = service(SERVICE) else { return Helper::Missing };
    // What it has to wait for is gone after a restart, even if it did not get to say so.
    let waits = flag("WaitsForRestart") && (!flag("RestartScoped") || reg::exists(Root::Machine, &format!(r"{STATE}\RestartThisBoot")));
    match s {
        _ if waits && !s.runs => Helper::Restart,
        _ if s.runs || s.moves => Helper::Starting,
        _ => Helper::Stopped,
    }
}

/// Where it has been installed.
pub fn folder() -> Option<PathBuf> {
    let p = PathBuf::from(reg::read_string(Root::Machine, UNINSTALL, "InstallLocation")?);
    p.is_dir().then_some(p)
}

fn kept() -> PathBuf {
    crate::settings::cache_dir().join("pods")
}

/// Download and install it. `tell` hears how far that is.
pub fn get(stop: &AtomicBool, tell: &mut dyn FnMut(Helper)) -> Result<(), String> {
    let dir = kept();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("super-airpods.exe");
    let mut last = 200;
    fetch::piece(&FILE, &file, stop, &mut |n| {
        let p = (n * 100 / SIZE).min(100) as u8;
        if p != last {
            last = p;
            tell(Helper::Coming(p));
        }
    })
    .map_err(|e| if e == Failed::Stopped { String::new() } else { format!("{}.", e.words()) })?;
    tell(Helper::Installing);
    // Nobody can change it from here on until it has been run with an administrator's rights.
    let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&file).map_err(|e| e.to_string())?;
    if fetch::sum_of(&held).as_deref() != Some(SHA256) {
        drop(held);
        let _ = std::fs::remove_file(&file);
        return Err("What arrived was damaged, and has been thrown away.".into());
    }
    let log = dir.join("setup.log");
    // As its own updates are installed: without questions, and without its program, for which there is this one.
    let args =
        format!("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /FROMSERVICE=1 /MERGETASKS=\"!startup,!desktopicon\" /LOG=\"{}\"", log.display());
    let r = elevated_for(&file.to_string_lossy(), &args, 15 * 60_000);
    drop(held);
    match r {
        Some(0) => {
            let _ = std::fs::remove_file(&file);
            Ok(())
        }
        Some(n) => {
            crate::log!("pods: the installer ended with {n}, see {}", log.display());
            Err(format!("Its installer could not finish (error {n}). What happened is written down in {}.", log.display()))
        }
        None => Err("Windows was not allowed to install it.".into()),
    }
}

/// Have it give the adapter back to Windows, and remove everything of it.
pub fn remove() -> Result<(), String> {
    let run = reg::read_string(Root::Machine, UNINSTALL, "UninstallString").unwrap_or_default();
    let exe = run.trim().trim_matches('"').to_string();
    if exe.is_empty() {
        return Err("Windows does not know how to remove it.".into());
    }
    match elevated_for(&exe, "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART", 10 * 60_000) {
        Some(0) => {
            // It goes on from a copy of itself after this one has ended.
            for _ in 0..240 {
                if service(SERVICE).is_none() && !std::path::Path::new(&exe).exists() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Err("It is still there. Windows may have to restart first.".into())
        }
        Some(n) => Err(format!("It could not be removed (error {n}).")),
        None => Err("Windows was not allowed to remove it.".into()),
    }
}

/// Start its service, which takes an administrator.
pub fn start() -> bool {
    let sc = format!(r"{}\System32\sc.exe", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()));
    elevated_for(&sc, &format!("start {SERVICE}"), 30_000) == Some(0)
}

/// The processes of its own program, which would hold the control channel.
fn rivals() -> Vec<u32> {
    crate::sys::tasks::pids_of(PROGRAM)
}

pub fn rival() -> bool {
    !rivals().is_empty()
}

/// End its own program, and do not have it open at login any more.
pub fn end_rival() {
    for pid in rivals() {
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let _ = TerminateProcess(p, 0);
                WaitForSingleObject(p, 3000);
                let _ = CloseHandle(p);
            }
        }
    }
    reg::delete_value(r"Software\Microsoft\Windows\CurrentVersion\Run", "wair-pods");
}
