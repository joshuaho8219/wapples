//! "Open at login", through the per-user Run key. No service, task or administrator rights.

use super::reg::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Wapples";

pub fn enabled() -> bool {
    read_string(Root::User, RUN, NAME)
        .is_some_and(|v| std::env::current_exe().is_ok_and(|e| v.to_lowercase().contains(&e.to_string_lossy().to_lowercase())))
}

pub fn set(on: bool) {
    if on {
        if let Ok(e) = std::env::current_exe() {
            write_string(RUN, NAME, &format!("\"{}\"", e.display()));
        }
    } else {
        delete_value(RUN, NAME);
    }
}
