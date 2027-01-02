//! Start-up: command line, single instance, and process-wide setup.

use crate::app::ipc;
use crate::settings::{settings_path, Settings};
use crate::sys::{core, taskbar, trouble, wall};
use windows::Win32::Foundation::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "\
Wapples - a liquid-glass desktop for Windows

  wapples              start (or bring up Settings if already running)
  wapples --quit       stop, and put Windows back as it was
  wapples --restore    put the taskbar and wallpaper back if something went wrong
  wapples --settings   open Settings
  wapples --search     open Search
  wapples --library    open Launchpad
  wapples --overview   show all windows
  wapples --files DIR  open a folder in the Finder
  wapples --app NAME   open one of the apps: settings, textedit, preview, player,
                       calculator, activity, clock, screenshot, recorder,
                       camera or stickies. A file
                       to open can follow.
  wapples --airpods    say how your AirPods are doing. Followed by connect,
                       disconnect, pair, off, transparency, adaptive or
                       cancellation, do that
";

pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    trouble::note_crashes();
    trouble::no_boxes();
    match first {
        "--guardian" => {
            if let Some(pid) = args.get(1).and_then(|p| p.parse().ok()) {
                taskbar::guard(pid);
            }
            return 0;
        }
        "--restore" => {
            // A running instance undoes everything itself; what follows is for when there is none, or it hangs.
            if core::command(ipc::QUIT) {
                for _ in 0..40 {
                    if !core::running() {
                        return 0;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            crate::sys::put_back();
            // Works even if the saved state is gone.
            if !taskbar::restore_if_needed(None) {
                taskbar::show(None);
            }
            unsafe {
                let _ = OleInitialize(None);
            }
            wall::restore(&Settings::load(&settings_path()).wallpaper);
            return 0;
        }
        "--help" | "-h" | "/?" => {
            say(HELP);
            return 0;
        }
        "--version" => {
            say(concat!("wapples ", env!("CARGO_PKG_VERSION")));
            return 0;
        }
        "--quit" => return !core::command(ipc::QUIT) as i32,
        // Asked by another process of ours, which cannot afford to find out for itself.
        "--check-glass" => return !crate::gfx::live::check() as i32,
        // Waits for "Hey Qwen", for as long as the program with this number runs.
        "--ear" => return crate::ai::wake::main(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        "--files" | "--select" | "--errands" => {
            unsafe {
                let _ = OleInitialize(None);
            }
            return crate::finder::main(&args);
        }
        "--facts" => {
            unsafe {
                let _ = OleInitialize(None);
            }
            crate::apps::settings::facts(args.get(1).map_or("", |s| s), |s| say(&s));
            return 0;
        }
        "--airpods" => {
            unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let (words, ok) = crate::sys::pods::share::command(&args[1..]);
            if !words.is_empty() {
                say(&words);
            }
            return !ok as i32;
        }
        "--app" => {
            unsafe {
                let _ = OleInitialize(None);
            }
            return crate::apps::main(&args);
        }
        _ => {}
    }
    if first == "--after" {
        // Taking over from an instance that is on its way out.
        if let Some(pid) = args.get(1).and_then(|p| p.parse().ok()) {
            unsafe {
                if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    WaitForSingleObject(p, 10_000);
                    let _ = CloseHandle(p);
                }
            }
        }
    }
    unsafe {
        let _ = OleInitialize(None);
    }
    if first == "--shot" {
        return match crate::shots::run(&args[1], &args[2]) {
            Ok(()) => 0,
            Err(e) => {
                say(&format!("shot failed: {e:?}"));
                1
            }
        };
    }

    let wanted = match first {
        "--search" => ipc::SEARCH,
        "--library" => ipc::LIBRARY,
        "--overview" => ipc::OVERVIEW,
        "--control" => ipc::CONTROL,
        _ => ipc::SETTINGS,
    };
    if !core::claim() {
        core::command(wanted);
        return 0;
    }
    // A previous run may have ended without cleaning up.
    taskbar::restore_if_needed(None);
    crate::app::start(Settings::load(&settings_path()))
}

/// Print to the console that launched us, if there was one.
fn say(s: &str) {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    println!("{s}");
}
