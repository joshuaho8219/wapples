//! App identity, names and icons.
//!
//! A key names an app the same way however it is met: `id:<AUMID>` for packaged apps and web
//! apps, `exe:<path>` for ordinary programs, plus a few `wapples:` built-ins.

use super::shell::{IconSource, InstalledApp};
use super::win::*;
use super::work::{Job, Workers};
use crate::gfx::{image, Gpu};
use crate::logic::icons;
use crate::logic::ours::{self, Ours};
use crate::logic::pixels::Pixels;
use crate::settings::{IconStyle, Pin};
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub use crate::logic::icons::{FILES, LIBRARY, SETTINGS, TRASH, TRASH_FULL};

#[derive(Clone, Debug, Default)]
pub struct App {
    pub name: String,
    pub path: String,
    pub args: String,
    pub aumid: String,
    /// A window to borrow an icon from if nothing better exists.
    pub window: isize,
}

pub struct Icon {
    pub bmp: ID2D1Bitmap1,
    /// Tile size in pixels, without the shadow margin.
    pub size: u32,
}

#[derive(Default)]
pub struct Apps {
    map: HashMap<String, App>,
    icons: HashMap<(String, u32), Icon>,
    asked: HashSet<(String, u32)>,
    named: HashSet<String>,
    pub installed: Vec<InstalledApp>,
    /// The key of each installed app, in the same order.
    pub keys: Vec<String>,
    /// Identities that shortcuts carry, for apps whose windows run from a different program.
    alias: HashMap<String, String>,
    by_exe: HashMap<String, usize>,
    by_id: HashMap<String, usize>,
    pub indexed: bool,
    /// Which of our own apps stand in for those of Windows', by name.
    stand_ins: HashSet<&'static str>,
}

pub fn exe_key(path: &str) -> String {
    format!("exe:{}", path.to_lowercase())
}

pub fn id_key(aumid: &str) -> String {
    format!("id:{}", aumid.to_lowercase())
}

/// Packaged apps and installed web apps have an identity of their own; an ordinary program's
/// AUMID is just another name for its executable.
fn is_own_identity(aumid: &str) -> bool {
    aumid.contains('!') || aumid.contains("_crx_") || aumid.contains("._crx")
}

impl Apps {
    /// Choose which of our own apps stand in for those of Windows'. Returns whether that is a change.
    pub fn stand_in(&mut self, on: impl Fn(&str) -> bool) -> bool {
        let v: HashSet<&'static str> = ours::ALL.iter().map(|o| o.id).filter(|id| on(id)).collect();
        v != std::mem::replace(&mut self.stand_ins, v.clone())
    }

    /// Our own app in place of the one of Windows' with this key, if there is one and it is in use.
    fn instead(&self, key: &str) -> Option<&'static Ours> {
        ours::instead_of(key).filter(|o| self.stand_ins.contains(o.id))
    }

    /// Everything to choose from, by its place in `installed`: ours, and all that they do not replace.
    pub fn listed(&self) -> Vec<usize> {
        let keep = |k: &String| ours::by_key(k).map_or(self.instead(k).is_none(), |o| self.stand_ins.contains(o.id));
        (0..self.keys.len()).filter(|i| keep(&self.keys[*i])).collect()
    }

    /// The app of Windows' that one of ours replaces, as long as it is there.
    pub fn original(&mut self, key: &str) -> Option<String> {
        let o = ours::by_key(key)?;
        if let Some(i) = self.keys.iter().position(|k| ours::instead_of(k) == Some(o)) {
            return Some(self.register_installed(i));
        }
        // Or it was in the dock before.
        self.map.keys().find(|k| ours::instead_of(k) == Some(o)).cloned()
    }

    pub fn set_installed(&mut self, mut v: Vec<InstalledApp>) {
        // Ours are in the same list, and found by what Windows calls theirs as well.
        v.extend(ours::ALL.iter().map(|o| InstalledApp { name: o.name.into(), id: o.key(), also: o.of.into(), ..Default::default() }));
        v.sort_by_key(|a| a.name.to_lowercase());
        // Several entries can share one program, such as the many command prompts that are all
        // cmd.exe. The entry named after the program itself stands for it; the rest keep their own ID.
        self.by_exe.clear();
        for (i, a) in v.iter().enumerate().filter(|(_, a)| !a.exe.is_empty()) {
            let e = a.exe.to_lowercase();
            let file = e.rsplit('\\').next().unwrap_or(&e).to_string();
            let plain = a.id.to_lowercase().ends_with(&file) || a.id.eq_ignore_ascii_case(super::shell::EXPLORER_ID);
            if plain || !self.by_exe.contains_key(&e) {
                self.by_exe.insert(e, i);
            }
        }
        self.by_id = v.iter().enumerate().map(|(i, a)| (a.id.to_lowercase(), i)).collect();
        self.keys = v
            .iter()
            .enumerate()
            .map(|(i, a)| {
                if ours::by_key(&a.id).is_some() {
                    a.id.clone()
                } else if a.exe.is_empty() || is_own_identity(&a.id) || self.by_exe.get(&a.exe.to_lowercase()) != Some(&i) {
                    id_key(&a.id)
                } else {
                    exe_key(&a.exe)
                }
            })
            .collect();
        self.installed = v;
        self.indexed = true;
        // Start-menu names are localised and friendlier than what executables call themselves.
        for (key, app) in &mut self.map {
            let i = key
                .strip_prefix("exe:")
                .and_then(|e| self.by_exe.get(e))
                .or_else(|| key.strip_prefix("id:").and_then(|e| self.by_id.get(e)));
            if let Some(&i) = i {
                app.name = self.installed[i].name.clone();
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&App> {
        self.map.get(key)
    }

    pub fn name(&self, key: &str) -> String {
        if let Some(n) = icons::nickname(key) {
            return n.into();
        }
        let name = self.map.get(key).map(|a| a.name.clone()).filter(|n| !n.is_empty());
        name.unwrap_or_else(|| key.rsplit(['\\', ':']).next().unwrap_or(key).trim_end_matches(".exe").to_string())
    }

    pub fn set_name(&mut self, key: &str, name: String) {
        if let Some(a) = self.map.get_mut(key) {
            a.name = name;
        }
    }

    pub fn register(&mut self, key: &str, app: App) {
        let e = self.map.entry(key.to_string()).or_default();
        if e.name.is_empty() {
            e.name = app.name;
        }
        if e.path.is_empty() {
            e.path = app.path;
        }
        if e.args.is_empty() {
            e.args = app.args;
        }
        if e.aumid.is_empty() {
            e.aumid = app.aumid;
        }
        if app.window != 0 {
            e.window = app.window;
        }
    }

    pub fn register_installed(&mut self, i: usize) -> String {
        if let Some(o) = ours::by_key(&self.keys[i]) {
            return self.register_ours(o);
        }
        let (key, a) = (self.keys[i].clone(), self.installed[i].clone());
        self.register(&key, App { name: a.name, path: a.exe, aumid: a.id, ..Default::default() });
        key
    }

    /// One of our own apps, which runs from the same file as everything else.
    pub fn register_ours(&mut self, o: &Ours) -> String {
        let path = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        self.register(&o.key(), App { name: o.name.into(), path, args: format!("--app {}", o.id), ..Default::default() });
        o.key()
    }

    /// The key of an installed app, from the name it has under `shell:AppsFolder`.
    pub fn register_id(&mut self, aumid: &str) -> Option<String> {
        let i = *self.by_id.get(&aumid.to_lowercase())?;
        Some(self.register_installed(i))
    }

    pub fn register_pin(&mut self, p: &Pin) -> String {
        let key = if !p.aumid.is_empty() && (is_own_identity(&p.aumid) || p.path.is_empty()) { id_key(&p.aumid) } else { exe_key(&p.path) };
        if !p.aumid.is_empty() {
            self.alias.insert(p.aumid.to_lowercase(), key.clone());
        }
        if let Some(o) = p.args.strip_prefix("--app ").and_then(ours::by_id).filter(|_| p.path.to_lowercase().ends_with(r"\wapples.exe")) {
            return self.register_ours(o);
        }
        self.register(&key, App { name: p.name.clone(), path: p.path.clone(), args: p.args.clone(), aumid: p.aumid.clone(), window: 0 });
        // What is in the dock since before then goes along.
        if let Some(o) = self.instead(&key) {
            return self.register_ours(o);
        }
        key
    }

    /// Every identity Windows may know this app by, the most telling first.
    pub fn identities(&self, key: &str) -> Vec<String> {
        let Some(a) = self.map.get(key) else { return vec![] };
        let declared = if a.window != 0 { super::shell::window_aumid(hw(a.window)) } else { None };
        let listed = self.by_exe.get(&a.path.to_lowercase()).map(|&i| self.installed[i].id.clone());
        let made_up = (!a.path.is_empty()).then(|| crate::logic::appid::from_path(&a.path, |v| std::env::var(v).ok()));
        let mut v: Vec<String> = vec![];
        for id in [declared, Some(a.aumid.clone()), listed, made_up, Some(a.path.clone())].into_iter().flatten() {
            if !id.is_empty() && !v.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                v.push(id);
            }
        }
        v
    }

    pub fn pin_for(&self, key: &str) -> Option<Pin> {
        self.map.get(key).map(|a| Pin { name: a.name.clone(), path: a.path.clone(), args: a.args.clone(), aumid: a.aumid.clone() })
    }

    /// Work out which app a window belongs to.
    pub fn identify(&mut self, h: HWND, pid: u32, work: &Workers) -> String {
        // Our own file windows and File Explorer's are one app, as far as the dock is concerned.
        if is_finder(h) {
            let path = super::shell::explorer_path();
            let key = exe_key(&path);
            self.register(&key, App { name: "Finder".into(), path, window: id(h), ..Default::default() });
            return key;
        }
        if let Some(o) = our_app(h) {
            self.register_ours(o);
            self.register(&o.key(), App { window: id(h), ..Default::default() });
            return o.key();
        }
        let explicit = super::shell::window_aumid(h);
        // A pinned shortcut may start this app through a launcher; its identity ties the two together.
        if let Some(k) = explicit.as_ref().and_then(|a| self.alias.get(&a.to_lowercase())).cloned() {
            self.register(&k, App { window: id(h), ..Default::default() });
            return k;
        }
        let aumid = explicit.filter(|a| is_own_identity(a)).or_else(|| process_aumid(pid));
        let exe = process_path(pid).unwrap_or_default();
        let key = match &aumid {
            Some(a) => id_key(a),
            None if !exe.is_empty() => exe_key(&exe),
            None => format!("pid:{pid}"),
        };
        let mut name = String::new();
        let hit =
            key.strip_prefix("exe:").and_then(|e| self.by_exe.get(e)).or_else(|| key.strip_prefix("id:").and_then(|e| self.by_id.get(e)));
        if let Some(&i) = hit {
            name = self.installed[i].name.clone();
        } else if exe.to_lowercase().ends_with(r"\explorer.exe") {
            name = "Finder".into();
        } else if aumid.is_none() && !exe.is_empty() && self.named.insert(key.clone()) {
            work.send(Job::Name { key: key.clone(), path: exe.clone() });
        } else if aumid.is_some() {
            // A Store app before the index is ready: its window title is the best name available.
            name = window_text(h);
        }
        self.register(&key, App { name, path: exe, aumid: aumid.unwrap_or_default(), window: id(h), ..Default::default() });
        key
    }

    fn sources(&self, key: &str) -> Vec<IconSource> {
        let mut v = vec![];
        if let Some(a) = self.map.get(key) {
            if !a.aumid.is_empty() {
                v.push(IconSource::Item(format!(r"shell:AppsFolder\{}", a.aumid)));
            }
            // A launcher's own icon is often generic, so prefer the real program's window.
            if a.window != 0 && !a.args.is_empty() {
                v.push(IconSource::Window(a.window));
            }
            if !a.path.is_empty() {
                v.push(IconSource::Item(a.path.clone()));
            }
            if a.window != 0 {
                v.push(IconSource::Window(a.window));
            }
        } else if let Some(p) = key.strip_prefix("file:") {
            v.push(IconSource::Item(p.to_string()));
        }
        v
    }

    /// The icon at (or near) `size` pixels, requesting it in the background if needed.
    pub fn icon(&mut self, key: &str, sizes: &[u32], want: u32, style: IconStyle, dark: bool, work: &Workers) -> Option<&Icon> {
        let missing: Vec<u32> = sizes
            .iter()
            .copied()
            .filter(|s| !self.icons.contains_key(&(key.to_string(), *s)) && !self.asked.contains(&(key.to_string(), *s)))
            .collect();
        if !missing.is_empty() {
            for s in &missing {
                self.asked.insert((key.to_string(), *s));
            }
            let art = icons::drawn(key, style);
            let sources = if art.is_some() { vec![] } else { self.sources(key) };
            work.send(Job::Icon { key: key.to_string(), sources, art, sizes: missing, style, dark });
        }
        // The smallest version that does not need enlarging, else the biggest there is.
        let mut have: Vec<u32> = sizes.iter().copied().filter(|s| self.icons.contains_key(&(key.to_string(), *s))).collect();
        have.sort_unstable();
        let pick = have.iter().copied().find(|s| *s >= want).or(have.last().copied())?;
        self.icons.get(&(key.to_string(), pick))
    }

    pub fn loaded(&mut self, gpu: &Gpu, key: &str, tiles: &[Pixels]) {
        for t in tiles {
            // Undo canvas_size(): the tile is the canvas minus its margins.
            let size = (1..=t.w).rev().find(|n| crate::logic::tile::canvas_size(*n) == t.w).unwrap_or(t.w);
            if let Ok(bmp) = image::to_bitmap(t, gpu) {
                self.icons.insert((key.to_string(), size), Icon { bmp, size });
            }
        }
    }

    /// Forget every rendered icon, after a style or theme change or a GPU reset.
    pub fn drop_icons(&mut self) {
        self.icons.clear();
        self.asked.clear();
    }

    /// Release icons of one size, once the panel that used them has closed.
    pub fn evict(&mut self, size: u32) {
        self.icons.retain(|k, _| k.1 != size);
        self.asked.retain(|k| k.1 != size);
    }

    /// Release icons of single files, which only ever appear in Search.
    pub fn evict_files(&mut self) {
        self.icons.retain(|k, _| !k.0.starts_with("file:"));
        self.asked.retain(|k| !k.0.starts_with("file:"));
    }
}
