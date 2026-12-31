#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(wapples::cli::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Wapples runs on Windows 10 and 11.");
}
