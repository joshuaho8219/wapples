//! What opens by itself when the user logs in.

use crate::sys::reg::{self, Root};
use std::path::Path;

/// Where it is written down that something is to open.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// A list in the registry, and the list of which of those are wanted.
    Run(Root, &'static str, &'static str),
    /// A file in a folder.
    Folder(Root),
    /// An app from the Store, with its own word on the matter.
    Package(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// The program it opens, where that can be told.
    pub path: String,
    pub on: bool,
    /// Only an administrator can change it, because it opens for everyone.
    pub shared: bool,
    /// Under what name it is in its place.
    entry: String,
    place: Place,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const WANTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

/// Even means yes and odd means no, which is all that the first byte of these is for.
fn wanted(root: Root, list: &str, entry: &str) -> bool {
    reg::read_binary(root, &format!(r"{WANTED}\{list}"), entry).is_none_or(|b| b.first().is_none_or(|f| f % 2 == 0))
}

/// The program in a command line, which may or may not be in quotes.
pub fn program(cmd: &str) -> String {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    // Without them, it ends where a file name does.
    let low = cmd.to_lowercase();
    match low.find(".exe").filter(|i| cmd.is_char_boundary(i + 4)) {
        Some(i) => cmd[..i + 4].to_string(),
        None => cmd.split(' ').next().unwrap_or("").to_string(),
    }
}

fn named(path: &str, or: &str) -> String {
    let own = Path::new(path).is_file().then(|| crate::sys::shell::file_description(path)).flatten();
    own.filter(|s| s.len() < 60).unwrap_or(or.into())
}

pub fn items() -> Vec<Item> {
    let mut out: Vec<Item> = vec![];
    let lists = [(Root::User, RUN, "Run"), (Root::Machine, RUN, "Run"), (Root::Machine, RUN_32, "Run32")];
    for (root, key, list) in lists {
        for entry in reg::value_names(root, key).into_iter().filter(|e| !e.is_empty()) {
            let path = program(&reg::read_string(root, key, &entry).unwrap_or_default());
            out.push(Item {
                name: named(&path, &entry),
                path,
                on: wanted(root, list, &entry),
                shared: matches!(root, Root::Machine),
                place: Place::Run(root, key, list),
                entry,
            });
        }
    }
    use windows::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};
    for (root, id) in [(Root::User, FOLDERID_Startup), (Root::Machine, FOLDERID_CommonStartup)] {
        let Some(dir) = crate::sys::folder::known(&id) else { continue };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let entry = f.file_name().to_string_lossy().into_owned();
            if entry.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let name = Path::new(&entry).file_stem().map_or(entry.clone(), |s| s.to_string_lossy().into_owned());
            out.push(Item {
                name,
                path: f.path().to_string_lossy().into_owned(),
                on: wanted(root, "StartupFolder", &entry),
                shared: matches!(root, Root::Machine),
                place: Place::Folder(root),
                entry,
            });
        }
    }
    for p in reg::subkeys(Root::User, PACKAGES) {
        for task in reg::subkeys(Root::User, &format!(r"{PACKAGES}\{p}")) {
            let key = format!(r"{PACKAGES}\{p}\{task}");
            let Some(state) = reg::read_dword(Root::User, &key, "State") else { continue };
            // 3 and 4 are decided by whoever manages the PC.
            out.push(Item {
                name: package_name(&p),
                path: String::new(),
                on: matches!(state, 2 | 4),
                shared: matches!(state, 3 | 4),
                entry: task,
                place: Place::Package(key),
            });
        }
    }
    out.sort_by_key(|i| (i.name.to_lowercase(), i.entry.clone()));
    out
}

/// What people call an app, from its full name such as "SpotifyAB.SpotifyMusic_zpdnekdrzrea0".
fn package_name(family: &str) -> String {
    use windows::core::HSTRING;
    let run = || -> windows::core::Result<String> {
        let m = windows::Management::Deployment::PackageManager::new()?;
        let p = m.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))?.into_iter().next();
        Ok(p.ok_or(windows::core::Error::empty())?.DisplayName()?.to_string())
    };
    run().ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let n = family.split('_').next().unwrap_or(family);
        n.rsplit('.').next().unwrap_or(n).to_string()
    })
}

/// Twelve bytes, of which Windows uses the last eight for when it was switched off.
fn mark(on: bool, when: u64) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    if !on {
        b[4..].copy_from_slice(&when.to_le_bytes());
    }
    b
}

pub fn set(i: &Item, on: bool) -> bool {
    let when = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    let b = mark(on, (when.dwHighDateTime as u64) << 32 | when.dwLowDateTime as u64);
    let (root, list) = match &i.place {
        Place::Package(key) => return reg::write_dword(key, "State", if on { 2 } else { 1 }),
        Place::Run(root, _, list) => (*root, *list),
        Place::Folder(root) => (*root, "StartupFolder"),
    };
    match root {
        Root::User => reg::write_binary(&format!(r"{WANTED}\{list}"), &i.entry, &b),
        _ => {
            let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
            super::elevated(
                "reg.exe",
                &format!(r#"add "HKLM\{WANTED}\{list}" /v "{}" /t REG_BINARY /d {hex} /f"#, i.entry.replace('"', "")),
            )
        }
    }
}

/// Open something at login from now on.
pub fn add(path: &str) -> bool {
    let Some(dir) = crate::sys::folder::known(&windows::Win32::UI::Shell::FOLDERID_Startup) else { return false };
    crate::sys::shell::make_shortcut(path, &dir)
}

/// Take one of the user's own off the list altogether.
pub fn remove(i: &Item) -> bool {
    match &i.place {
        Place::Run(Root::User, key, _) => {
            reg::delete_value(key, &i.entry);
            true
        }
        Place::Folder(Root::User) => std::fs::remove_file(&i.path).is_ok(),
        _ => false,
    }
}

impl Item {
    pub fn removable(&self) -> bool {
        !self.shared && !matches!(self.place, Place::Package(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_in_command_lines() {
        assert_eq!(program(r#""C:\Program Files\A B\x.exe" --quiet"#), r"C:\Program Files\A B\x.exe");
        assert_eq!(program(r"C:\Program Files\A B\x.EXE -q"), r"C:\Program Files\A B\x.EXE");
        assert_eq!(program("rundll32 x.dll,Run"), "rundll32");
        assert_eq!(program(""), "");
    }

    #[test]
    fn marks_are_what_windows_writes() {
        assert_eq!(mark(true, 77), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mark(false, 0x0102), [3, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0]);
    }
}
