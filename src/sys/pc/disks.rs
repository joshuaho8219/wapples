//! How full the disks are, and with what.

use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub path: String,
    pub name: String,
    pub total: u64,
    pub free: u64,
    /// Windows is on it.
    pub main: bool,
    pub removable: bool,
}

pub fn disks() -> Vec<Disk> {
    let home = std::env::var("SystemDrive").unwrap_or("C:".into()) + "\\";
    let bits = unsafe { GetLogicalDrives() };
    let mut out = vec![];
    for i in (0..26).filter(|i| bits & 1 << i != 0) {
        let path = format!("{}:\\", (b'A' + i as u8) as char);
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(path.as_str())) };
        // 2 can be taken out, 3 cannot.
        if kind != 2 && kind != 3 {
            continue;
        }
        let (mut free, mut total) = (0, 0);
        if unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path.as_str()), None, Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
            continue;
        }
        out.push(Disk {
            name: crate::sys::folder::display_name(&path),
            main: path.eq_ignore_ascii_case(&home),
            removable: kind == 2,
            path,
            total,
            free,
        });
    }
    out.sort_by_key(|d| (!d.main, d.path.clone()));
    out
}

/// Kinds of things that fill the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Apps,
    Documents,
    Photos,
    Music,
    Movies,
    Downloads,
    Desktop,
    Cloud,
    Trash,
}

impl Kind {
    pub const ALL: [(Kind, &'static str, u32); 9] = [
        (Kind::Apps, "Applications", 0xe5535f),
        (Kind::Documents, "Documents", 0xf0a23a),
        (Kind::Photos, "Photos", 0xe6c02f),
        (Kind::Music, "Music", 0xe5618a),
        (Kind::Movies, "Movies", 0x7a6ff0),
        (Kind::Downloads, "Downloads", 0x35a96b),
        (Kind::Desktop, "Desktop", 0x2fb6a8),
        (Kind::Cloud, "OneDrive", 0x4f8df5),
        (Kind::Trash, "Trash", 0x8a93a3),
    ];

    /// Where it is kept.
    pub fn places(self) -> Vec<String> {
        let known = |id: &GUID| crate::sys::folder::known(id).into_iter().collect::<Vec<_>>();
        match self {
            Kind::Apps => {
                let mut v: Vec<String> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| std::env::var(n).ok()).collect();
                v.extend(std::env::var("LOCALAPPDATA").map(|l| l + r"\Programs"));
                v.dedup();
                v
            }
            Kind::Documents => known(&FOLDERID_Documents),
            Kind::Photos => known(&FOLDERID_Pictures),
            Kind::Music => known(&FOLDERID_Music),
            Kind::Movies => known(&FOLDERID_Videos),
            Kind::Downloads => known(&FOLDERID_Downloads),
            Kind::Desktop => known(&FOLDERID_Desktop),
            Kind::Cloud => std::env::var("OneDrive").into_iter().collect(),
            Kind::Trash => vec![],
        }
    }
}

/// Add up everything in a folder, without following links out of it.
pub fn weigh(dir: &Path, go_on: &dyn Fn() -> bool) -> u64 {
    let mut total = 0;
    let mut todo: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if !go_on() {
            return total;
        }
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(t) = f.file_type() else { continue };
            if t.is_dir() {
                todo.push(f.path());
            } else if let Ok(m) = f.metadata() {
                total += on_disk(&m);
            }
        }
    }
    total
}

/// What a file takes up here. One that is only in the cloud takes up nothing.
#[cfg(windows)]
fn on_disk(m: &std::fs::Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    let away = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    if m.file_attributes() & away != 0 {
        0
    } else {
        m.len()
    }
}

#[cfg(not(windows))]
fn on_disk(m: &std::fs::Metadata) -> u64 {
    m.len()
}

/// Weigh everything on the disk that Windows is on, one kind after the other, without getting in the way.
pub fn fill(mut told: impl FnMut(Kind, u64), go_on: impl Fn() -> bool) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
    let home = std::env::var("SystemDrive").unwrap_or("C:".into()).to_lowercase();
    let cloud = std::env::var("OneDrive").ok().map(|s| s.to_lowercase());
    for (k, ..) in Kind::ALL {
        let n = match k {
            Kind::Trash => crate::sys::shell::trash_info().1.max(0) as u64,
            _ => {
                let here = |p: &String| {
                    let low = p.to_lowercase();
                    // Folders that OneDrive has taken over are counted with it.
                    let in_cloud = k != Kind::Cloud && cloud.as_ref().is_some_and(|c| low.starts_with(c.as_str()));
                    low.starts_with(&home) && !in_cloud
                };
                k.places().iter().filter(|p| here(p)).map(|p| weigh(Path::new(p), &go_on)).sum()
            }
        };
        if !go_on() {
            return;
        }
        told(k, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_weighed_with_all_that_is_in_them() {
        let d = std::env::temp_dir().join(format!("wapples-weigh-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("x"), [0; 100]).unwrap();
        std::fs::write(d.join("a/b/y"), [0; 23]).unwrap();
        assert_eq!(weigh(&d, &|| true), 123);
        assert_eq!(weigh(&d, &|| false), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
