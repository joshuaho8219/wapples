//! What a file looks like on a Mac-style desktop: blue folders, framed photographs, app tiles, and
//! sheets of paper that carry the icon of the program that opens them.

use super::apps::{exe_key, id_key};
use super::folder;
use super::shell::{self, IconSource};
use crate::logic::files::*;
use crate::logic::icons::{self, Disk};
use crate::logic::pixels::Pixels;
use crate::logic::symbols::Sym;
use crate::logic::tile;
use crate::settings::IconStyle;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;

/// Names the picture a file needs. Files that look the same share one.
pub fn key(e: &Entry) -> String {
    match e.class {
        Class::Folder => match folder::mark(&e.path) {
            Some(s) => format!("folder:{s:?}"),
            None => "folder".into(),
        },
        Class::Drive => format!("drive:{}", e.path),
        Class::Computer => "computer".into(),
        Class::Trash => "trash".into(),
        Class::Archive => "archive".into(),
        Class::Document => format!("doc:{}", if e.extension().is_empty() { extension(&e.name) } else { e.extension() }),
        Class::App | Class::Visual => format!("file:{}:{}", e.changed.unwrap_or(0), e.path),
    }
}

/// Draw it, `n` pixels square. May be slow: for a worker thread with a single-threaded apartment.
pub fn of(e: &Entry, n: u32) -> Pixels {
    match e.class {
        Class::Folder => icons::folder(n, folder::mark(&e.path)),
        Class::Drive => {
            let kind = match unsafe { GetDriveTypeW(&HSTRING::from(e.path.as_str())) } {
                2 => Disk::Removable,
                4 => Disk::Network,
                5 => Disk::Optical,
                _ => Disk::Fixed,
            };
            icons::drive(n, kind)
        }
        Class::Computer => icons::computer(n),
        Class::Trash => icons::bin(n, 0, shell::trash_info().0 > 0),
        Class::Archive => icons::archive(n),
        Class::App => app(e, n),
        Class::Visual => match shell::thumbnail_only(&e.path, n as i32) {
            Some(p) => icons::photo(n, &p),
            None => document(e, n),
        },
        Class::Document => document(e, n),
    }
}

/// A tile whose shadow fits within `n` pixels.
fn tile_within(n: u32) -> u32 {
    (1..=n).rev().find(|t| tile::canvas_size(*t) <= n).unwrap_or(1)
}

fn app(e: &Entry, n: u32) -> Pixels {
    let t = tile_within(n);
    // A shortcut looks like what it leads to, without an arrow.
    let target = if e.extension() == ".lnk" { shell::read_shortcut(&e.path).map(|s| s.target).unwrap_or_default() } else { e.path.clone() };
    if !target.is_empty() && target != e.path {
        // A server that is switched off would hold up every other picture.
        if !target.starts_with(r"\\") && std::path::Path::new(&target).is_dir() {
            return icons::folder(n, folder::mark(&target));
        }
        let class = folder::class_of(&target);
        if !matches!(class, Class::App) {
            return of(&Entry { path: target, class, ..e.clone() }, n);
        }
    }
    let id = e.path.strip_prefix(folder::APPS).map(|i| id_key(i.trim_start_matches('\\')));
    let px = match icons::drawn(&id.unwrap_or_else(|| exe_key(&target)), IconStyle::Tiles) {
        Some(d) => icons::finished(d, t, IconStyle::Tiles, false),
        None => match shell::icon_pixels(&IconSource::Item(e.path.clone()), 256) {
            Some(p) => tile::compose(Some(&p), t, IconStyle::Tiles, false, None),
            None => return icons::document(n, None),
        },
    };
    centred(&px, n)
}

fn document(e: &Entry, n: u32) -> Pixels {
    let ext = if e.extension().is_empty() { extension(&e.name) } else { e.extension() };
    icons::document(n, badge(&ext).as_ref())
}

/// The icon of the program that opens a type of file.
fn badge(ext: &str) -> Option<Pixels> {
    const SIZE: u32 = 128;
    thread_local!(static SEEN: RefCell<HashMap<String, Option<Pixels>>> = RefCell::new(HashMap::new()));
    if ext.is_empty() {
        return None;
    }
    if let Some(p) = SEEN.with(|s| s.borrow().get(ext).cloned()) {
        return p;
    }
    let make = || {
        let exe = folder::opener_of(ext);
        let id = folder::opener_id(ext).filter(|i| i.contains('!'));
        let key = id.as_ref().map(|i| id_key(i)).or(exe.as_ref().map(|e| exe_key(e)))?;
        // "Pick an app" is not an app.
        if key.contains("openwith.exe") || key.contains("rundll32.exe") {
            return None;
        }
        if let Some(d) = icons::drawn(&key, IconStyle::Tiles) {
            return Some(icons::finished(d, SIZE, IconStyle::Tiles, false));
        }
        let from = id.map(|i| format!(r"shell:AppsFolder\{i}")).or(exe)?;
        let p = shell::icon_pixels(&IconSource::Item(from), 256)?;
        Some(tile::compose(Some(&p), SIZE, IconStyle::Tiles, false, None))
    };
    let p = make();
    SEEN.with(|s| s.borrow_mut().insert(ext.to_string(), p.clone()));
    p
}

fn centred(p: &Pixels, n: u32) -> Pixels {
    if p.w == n {
        return p.clone();
    }
    let mut out = Pixels::new(n, n);
    let (dx, dy) = ((n as i32 - p.w as i32) / 2, (n as i32 - p.h as i32) / 2);
    for y in 0..p.h {
        for x in 0..p.w {
            let (ox, oy) = (x as i32 + dx, y as i32 + dy);
            if ox >= 0 && oy >= 0 && ox < n as i32 && oy < n as i32 {
                let i = ((oy as u32 * n + ox as u32) * 4) as usize;
                out.data[i..i + 4].copy_from_slice(&p.at(x, y));
            }
        }
    }
    out
}

/// The symbol that stands for a place in the sidebar and the path bar.
pub fn symbol(path: &str) -> Sym {
    match path {
        folder::RECENTS => Sym::Clock,
        folder::COMPUTER => Sym::Display,
        folder::BIN => Sym::Trash,
        folder::NETWORK => Sym::Globe,
        p if p.len() == 3 && p.ends_with(r":\") => Sym::Drive,
        p => folder::mark(p).unwrap_or(Sym::Folder),
    }
}
