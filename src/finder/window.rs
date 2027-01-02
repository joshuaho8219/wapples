//! One Finder window: where it is, what is picked, and everything that can be done from it.

use super::views::*;
use super::work::*;
use super::*;
use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::logic::files::*;
use crate::logic::framing::{button_at, near_buttons, Button, STRIP};
use crate::logic::pace::Pace;
use crate::sys::folder::{self, About, Change, Watch};
use crate::sys::shell;
use crate::sys::win::{cursor, has_headroom, key_down, now};
use crate::ui::field::Field;
use crate::ui::menu::{Item, MenuRequest, Place as At};
use crate::ui::shadow::Shadow;
use crate::ui::veil::Veil;
use crate::ui::window::{set_drag_regions, set_headroom, Kind, Window, WM_CHANGED};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Something in the window that can be pointed at, other than a file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Light(Button),
    Back,
    Ahead,
    View(View),
    Sort,
    More,
    Search,
    Clear,
    Favorite(usize),
    Location(usize),
    Eject(usize),
    Header(SortBy),
    Crumb(usize),
    /// The scroll bar of a column.
    Thumb(usize),
    /// Column and position of a file.
    File(usize, usize),
}

/// A folder's contents. Every view has one of these, except columns, which has several.
pub struct Column {
    pub place: String,
    pub title: String,
    pub files: Vec<Entry>,
    pub picks: Picks,
    pub scroll: Spring,
    pub error: Option<String>,
    pub loading: bool,
    gen: u32,
    /// It is being read, for the first time or again.
    reading: bool,
    _watch: Option<Watch>,
    /// Files to pick once the folder has been read, and whether to start renaming the first.
    wanted: (Vec<String>, bool),
}

enum Press {
    On(Hit),
    /// On a file that was picked already, so that it may be the start of a drag.
    Held(usize, usize),
    /// On nothing: a box is being drawn from this point of the contents.
    Box {
        from: (f32, f32),
        kept: Picks,
    },
    Scroll(usize, f32),
}

pub struct FileWindow {
    pub win: Window,
    shadow: Option<Shadow>,
    menu: HMENU,
    pub(super) veil: Option<Veil>,
    back: Vec<String>,
    ahead: Vec<String>,
    pub view: View,
    pub cols: Vec<Column>,
    /// The column the keyboard is in.
    pub at: usize,
    /// Sideways position of the columns and of the gallery's strip.
    pub slide: Spring,
    pub side_scroll: f32,
    pub hits: Vec<(Hit, Rect)>,
    pub hover: Option<Hit>,
    pub near: bool,
    press: Option<(Press, (f32, f32), bool)>,
    /// Corner of the box being drawn, in the contents' own coordinates.
    pub marquee: Option<((f32, f32), (f32, f32))>,
    pub rename: Option<(usize, usize, Field)>,
    pub search: Option<Field>,
    /// What the files on show were found by, and the number of that search.
    found: Option<(String, u32)>,
    typed: (String, f64),
    /// A click on a name that was picked already, which starts renaming if no second one follows.
    slow: Option<(usize, usize)>,
    pub drop_on: Option<String>,
    pub free: Option<u64>,
    pub active: bool,
    pub zoomed: bool,
    /// Its round buttons are on a bar above the window instead of inside.
    pub capped: bool,
    /// Size of the pictures in the icon view.
    pub icon: f32,
    /// Names as split over two lines, for the width of the current view.
    pub labels: RefCell<HashMap<String, (String, String)>>,
    pub dirty: bool,
    pub closing: bool,
    gens: u32,
    pace: Pace,
    /// Where everything was when last written to the log.
    told: String,
}

impl FileWindow {
    pub fn new(cx: &mut Ctx, sh: &mut Shared, place: &str, near: Option<IRect>) -> Option<FileWindow> {
        let m = cx.focus_monitor();
        let k = m.scale;
        let (w, h) = (((940.0 * k) as i32).min(m.work.w() - 40), ((580.0 * k) as i32).min(m.work.h() - 40));
        // A new window opens a step away from the last one.
        let (x, y) = match near.filter(|r| m.work.intersects(r)) {
            Some(r) => (r.l + (28.0 * k) as i32, r.t + (28.0 * k) as i32),
            None => (m.work.l + (m.work.w() - w) / 2, m.work.t + (m.work.h() - h) / 3),
        };
        let (x, y) =
            if x + w > m.work.r || y + h > m.work.b { (m.work.l + (40.0 * k) as i32, m.work.t + (30.0 * k) as i32) } else { (x, y) };
        set_headroom(cx.cfg.windows.headroom());
        let win = Window::new(&cx.gpu, Kind::Frame, "Finder", irect(x, y, x + w, y + h), k)
            .map_err(|e| crate::log!("finder window: {e}"))
            .ok()?;
        let menu = super::menu::build();
        unsafe {
            let _ = SetMenu(win.hwnd, Some(menu));
        }
        let mut f = FileWindow {
            win,
            shadow: Shadow::new(),
            menu,
            veil: None,
            back: vec![],
            ahead: vec![],
            view: sh.prefs.view,
            cols: vec![],
            at: 0,
            slide: Spring::new(0.0, 0.26, 1.0).eps(0.3),
            side_scroll: 0.0,
            hits: vec![],
            hover: None,
            near: false,
            press: None,
            marquee: None,
            rename: None,
            search: None,
            found: None,
            typed: (String::new(), 0.0),
            slow: None,
            drop_on: None,
            free: None,
            active: true,
            zoomed: false,
            capped: false,
            icon: sh.prefs.icon,
            labels: RefCell::default(),
            dirty: true,
            closing: false,
            gens: 0,
            pace: Pace::default(),
            told: String::new(),
        };
        let _ = f.win.fit(&cx.gpu, k);
        f.open(cx, sh, place, vec![]);
        f.draw(cx, sh);
        f.win.show();
        crate::sys::win::activate(f.win.hwnd);
        f.placed();
        Some(f)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    pub fn place(&self) -> &str {
        &self.cols[self.at].place
    }

    pub fn col(&self) -> &Column {
        &self.cols[self.at]
    }

    fn col_mut(&mut self) -> &mut Column {
        &mut self.cols[self.at]
    }

    fn picked_files(&self) -> impl Iterator<Item = &Entry> {
        let c = self.col();
        c.picks.set.iter().filter_map(|i| c.files.get(*i))
    }

    /// Paths of everything picked.
    pub fn picked(&self) -> Vec<String> {
        self.picked_files().map(|e| e.path.clone()).collect()
    }

    /// Everything picked that can be moved, copied or thrown away: real files, and never a whole drive.
    fn loose(&self) -> Vec<String> {
        let fit = |e: &&Entry| folder::is_path(&e.path) && !matches!(e.class, Class::Drive) && parent(&e.path).is_some();
        self.picked_files().filter(fit).map(|e| e.path.clone()).collect()
    }

    /// The one file that is picked, if it is only one.
    pub fn single(&self) -> Option<&Entry> {
        let c = self.col();
        if c.picks.set.len() == 1 {
            c.picks.set.first().and_then(|i| c.files.get(*i))
        } else {
            None
        }
    }

    pub fn finding(&self) -> bool {
        self.found.is_some()
    }

    /// A mouse button is being held down somewhere in the window.
    pub fn pressing(&self) -> bool {
        self.press.is_some()
    }

    pub fn can(&self) -> (bool, bool) {
        (!self.back.is_empty(), !self.ahead.is_empty())
    }

    // ---- Going places ----

    fn column(&mut self, cx: &Ctx, sh: &Shared, place: &str, wanted: (Vec<String>, bool)) -> Column {
        self.gens += 1;
        let (col, gen) = (self.cols.len(), self.gens);
        self.pace.asked(now());
        sh.work.ask(Ask::List { win: self.win.id(), col, gen, place: place.into(), hidden: sh.prefs.hidden });
        let mut scroll = Spring::new(0.0, 0.20, 1.0).eps(0.3);
        scroll.snap(0.0);
        let _ = cx;
        Column {
            place: place.into(),
            title: title_for(place),
            files: vec![],
            picks: Picks::default(),
            scroll,
            error: None,
            loading: true,
            gen,
            reading: true,
            _watch: if place == folder::RECENTS { None } else { Watch::new(self.win.hwnd, WM_CHANGED, place) },
            wanted,
        }
    }

    /// Show a folder without touching the history.
    fn open(&mut self, cx: &mut Ctx, sh: &mut Shared, place: &str, pick: Vec<String>) {
        sh.work.stop_search();
        (self.found, self.search, self.rename, self.slow) = (None, None, None, None);
        self.cols.clear();
        let c = self.column(cx, sh, place, (pick, false));
        self.cols.push(c);
        self.at = 0;
        self.slide.snap(0.0);
        self.labels.borrow_mut().clear();
        self.free = None;
        if folder::is_path(place) {
            sh.work.ask(Ask::Free(self.win.id(), place.into()));
        }
        self.retitle();
        self.dirty = true;
    }

    fn retitle(&self) {
        unsafe {
            let _ = SetWindowTextW(self.win.hwnd, &windows::core::HSTRING::from(self.col().title.as_str()));
        }
    }

    pub fn go(&mut self, cx: &mut Ctx, sh: &mut Shared, place: &str) {
        self.go_and_pick(cx, sh, place, vec![]);
    }

    pub fn go_and_pick(&mut self, cx: &mut Ctx, sh: &mut Shared, place: &str, pick: Vec<String>) {
        let was = self.place().to_string();
        if was != place || self.finding() {
            if self.back.last() != Some(&was) {
                self.back.push(was);
            }
            self.ahead.clear();
        }
        self.open(cx, sh, place, pick);
    }

    fn travel(&mut self, cx: &mut Ctx, sh: &mut Shared, back: bool) {
        let from = if back { &mut self.back } else { &mut self.ahead };
        let Some(to) = from.pop() else { return };
        let was = self.place().to_string();
        if back { &mut self.ahead } else { &mut self.back }.push(was.clone());
        // Coming back to a folder, pick the one we were in.
        self.open(cx, sh, &to, vec![was]);
    }

    fn up(&mut self, cx: &mut Ctx, sh: &mut Shared) {
        let was = self.place().to_string();
        let to = match parent(&was) {
            Some(p) => p.to_string(),
            None if was == folder::COMPUTER => return,
            None => folder::COMPUTER.to_string(),
        };
        self.go_and_pick(cx, sh, &to, vec![was]);
    }

    /// Read everything on show again, keeping what is picked.
    pub fn reload(&mut self, sh: &Shared) {
        if self.finding() {
            return;
        }
        self.pace.asked(now());
        for (i, c) in self.cols.iter_mut().enumerate() {
            self.gens += 1;
            (c.gen, c.reading) = (self.gens, true);
            sh.work.ask(Ask::List { win: self.win.id(), col: i, gen: c.gen, place: c.place.clone(), hidden: sh.prefs.hidden });
        }
    }

    /// The folder may have changed since it was last read. Read it again when it is time to.
    pub fn freshen(&mut self, cx: &mut Ctx, sh: &Shared) {
        if self.stale_for() == Some(0.0) {
            self.reload(sh);
        } else {
            self.keep_up(cx);
        }
    }

    fn stale_for(&self) -> Option<f64> {
        self.pace.due(now(), self.cols.iter().any(|c| c.reading))
    }

    fn keep_up(&mut self, cx: &mut Ctx) {
        if let Some(s) = self.stale_for().filter(|s| cx.timers.at(Tick::FilesReload).is_none_or(|t| t > cx.now + s)) {
            cx.after(Tick::FilesReload, s);
        }
    }

    pub fn listed(&mut self, cx: &mut Ctx, sh: &mut Shared, col: usize, gen: u32, r: std::result::Result<folder::Listing, String>) {
        let Some(c) = self.cols.get_mut(col).filter(|c| c.gen == gen) else { return };
        let first = c.loading;
        c.reading = false;
        if !self.cols.iter().any(|c| c.reading) {
            // Going somewhere is not keeping up.
            if !first {
                self.pace.answered(now());
            }
            self.keep_up(cx);
        }
        let c = &mut self.cols[col];
        let fresh = std::mem::take(&mut c.loading);
        match r {
            Ok(mut l) => {
                if c.place != folder::RECENTS {
                    sort(&mut l.entries, sh.prefs.sort, sh.prefs.down);
                }
                c.picks = c.picks.carry(&c.files, &l.entries);
                c.files = l.entries;
                c.error = None;
                if !l.title.is_empty() && !l.title.starts_with("::") {
                    c.title = l.title;
                }
            }
            // A folder that was deleted while on show: go to the one it was in.
            Err(_) if !fresh && folder::is_path(&c.place) && !std::path::Path::new(&c.place).exists() => {
                let to = parent(&c.place).unwrap_or(folder::COMPUTER).to_string();
                self.open(cx, sh, &to, vec![]);
                return;
            }
            Err(e) => {
                c.files.clear();
                c.picks.clear();
                c.error = Some(e);
            }
        }
        let wanted = std::mem::take(&mut c.wanted);
        let found: Vec<usize> = wanted.0.iter().filter_map(|p| c.files.iter().position(|e| e.path.eq_ignore_ascii_case(p))).collect();
        if let Some(&first) = found.first() {
            if crate::log::verbose() {
                crate::log!("finder picked {}", c.files[first].name);
            }
            c.picks.clear();
            found.iter().for_each(|i| c.picks.toggle(*i));
            self.at = col;
            self.reveal(cx, first);
            if wanted.1 {
                self.start_rename(cx, first);
            }
        } else if self.view == View::Gallery && self.cols[col].picks.set.is_empty() && !self.cols[col].files.is_empty() {
            // There is always something on show in the gallery.
            self.cols[col].picks.only(0);
        } else if !wanted.0.is_empty() && !fresh {
            // Just made, and not there yet: look for it next time.
            self.cols[col].wanted = wanted;
        }
        self.labels.borrow_mut().clear();
        self.retitle();
        self.dirty = true;
    }

    /// Pick these as soon as they turn up here.
    pub fn expect(&mut self, sh: &Shared, path: String, rename: bool) {
        self.col_mut().wanted = (vec![path], rename);
        self.reload(sh);
    }

    pub fn resort(&mut self, sh: &Shared) {
        for c in &mut self.cols {
            let old = c.files.clone();
            sort(&mut c.files, sh.prefs.sort, sh.prefs.down);
            c.picks = c.picks.carry(&old, &c.files);
        }
        self.dirty = true;
    }

    pub fn set_view(&mut self, cx: &mut Ctx, v: View) {
        if self.view != v {
            // Carry on with the folder being looked at.
            let c = self.cols.remove(self.at);
            self.cols = vec![c];
            self.at = 0;
            self.view = v;
            self.slide.snap(0.0);
            self.cols[0].scroll.snap(0.0);
            (self.rename, self.slow) = (None, None);
            self.labels.borrow_mut().clear();
            if let Some(i) = self.col().picks.at.or(self.col().picks.set.first().copied()) {
                self.reveal(cx, i);
            } else if v == View::Gallery && !self.col().files.is_empty() {
                self.col_mut().picks.only(0);
            }
            self.dirty = true;
        }
    }

    // ---- Searching ----

    pub fn start_search(&mut self, cx: &mut Ctx) {
        if self.search.is_none() {
            self.search = Some(Field::new(cx.now));
        }
        cx.after(Tick::CaretBlink, 0.53);
        self.dirty = true;
    }

    fn end_search(&mut self, cx: &mut Ctx, sh: &mut Shared) {
        self.search = None;
        if self.finding() {
            let p = self.place().to_string();
            self.open(cx, sh, &p, vec![]);
        }
        self.dirty = true;
    }

    pub fn find_now(&mut self, sh: &mut Shared) {
        let Some(text) = self.search.as_ref().map(|f| f.text.trim().to_string()) else { return };
        if text.is_empty() {
            return;
        }
        self.gens += 1;
        let gen = self.gens;
        let place = match self.place() {
            // These are lists of things kept elsewhere, so look in the user's own folder.
            p if !folder::is_path(p) => folder::known(&windows::Win32::UI::Shell::FOLDERID_Profile).unwrap_or_else(|| p.to_string()),
            p => p.to_string(),
        };
        self.cols.truncate(1);
        self.at = 0;
        let c = self.col_mut();
        c.files.clear();
        c.picks.clear();
        c.scroll.snap(0.0);
        (c.error, c.loading) = (None, true);
        self.found = Some((text.clone(), gen));
        self.labels.borrow_mut().clear();
        sh.work.find(self.win.id(), gen, place, text);
        self.dirty = true;
    }

    pub fn found(&mut self, gen: u32, entries: Vec<Entry>, done: bool) {
        if self.found.as_ref().is_some_and(|f| f.1 == gen) {
            let gallery = self.view == View::Gallery;
            let c = self.col_mut();
            c.files.extend(entries);
            c.loading = !done;
            if gallery && c.picks.set.is_empty() && !c.files.is_empty() {
                c.picks.only(0);
            }
            self.dirty = true;
        }
    }

    // ---- Opening and changing things ----

    fn open_files(&mut self, cx: &mut Ctx, sh: &mut Shared) {
        let (elsewhere, paths) = (key_down(VK_CONTROL), self.picked());
        let files: Vec<Entry> = self.picked_files().cloned().collect();
        if self.place() == folder::BIN {
            sh.todo.push(Todo::Verb { win: self.win.id(), about: About::Items(paths), verb: "properties".into() });
            return;
        }
        if let [e] = files.as_slice() {
            if e.is_place() && !elsewhere {
                let p = e.path.clone();
                self.go(cx, sh, &p);
                return;
            }
        }
        for e in files.into_iter().take(20) {
            if e.is_place() {
                cx.cmd(Cmd::File(FileCmd::NewWindowAt(e.path)));
            } else if e.path.starts_with("shell:") || std::path::Path::new(&e.path).exists() {
                // A shortcut to a folder leads there, rather than to a window of File Explorer.
                let to = if e.extension() == ".lnk" {
                    shell::read_shortcut(&e.path).map(|s| s.target).unwrap_or_default()
                } else {
                    String::new()
                };
                if !to.is_empty() && std::path::Path::new(&to).is_dir() {
                    self.go(cx, sh, &to);
                } else {
                    super::open(&e.path);
                }
            } else {
                // Inside an archive or on a phone, only the shell knows how.
                sh.todo.push(Todo::Verb { win: self.win.id(), about: About::Items(vec![e.path]), verb: "open".into() });
            }
        }
    }

    fn change(&mut self, sh: &Shared, c: Change, show: Option<String>, then_rename: bool) {
        let (win, tell) = (self.win.id(), sh.work.teller());
        folder::change(win, c, move |ok| tell(Tell::Changed { win, ok, show, then_rename }));
    }

    fn start_rename(&mut self, cx: &mut Ctx, i: usize) {
        let c = self.col();
        let Some(e) = c.files.get(i).filter(|e| folder::is_path(&e.path) && e.class != Class::Drive) else { return };
        let mut f = Field::new(cx.now);
        f.set(&e.name);
        // Typing replaces the name but leaves the extension.
        f.select(0, if e.is_place() { e.name.len() } else { split_name(&e.name).0.len() });
        self.rename = Some((self.at, i, f));
        self.reveal(cx, i);
        cx.after(Tick::CaretBlink, 0.53);
        self.dirty = true;
    }

    fn end_rename(&mut self, sh: &Shared, keep: bool) {
        let Some((c, i, f)) = self.rename.take() else { return };
        self.dirty = true;
        let Some(e) = self.cols.get(c).and_then(|c| c.files.get(i)) else { return };
        let name = f.text.trim().to_string();
        if !keep || name == e.name || name.is_empty() {
            return;
        }
        // The extension may not be on show, but it is still part of the name.
        let ext = if e.is_place() || file_name(&e.path) == e.name { "" } else { split_name(file_name(&e.path)).1 };
        let full = format!("{name}{ext}");
        if bad_name(&full) {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONWARNING);
            }
            return;
        }
        let to = parent(&e.path).map(|p| format!("{}\\{full}", p.trim_end_matches('\\')));
        let from = e.path.clone();
        self.change(sh, Change::Rename(from, full), to, false);
    }

    pub fn command(&mut self, cx: &mut Ctx, sh: &mut Shared, c: FileCmd) {
        let (win, paths, place) = (self.win.id(), self.picked(), self.place().to_string());
        let some = !paths.is_empty();
        let loose = self.loose();
        let on_disk = folder::is_path(&place);
        let about = if some { About::Items(paths.clone()) } else { About::Folder(place.clone()) };
        let mut verb = |v: &str, a: About| sh.todo.push(Todo::Verb { win, about: a, verb: v.into() });
        match c {
            FileCmd::Open if some => self.open_files(cx, sh),
            FileCmd::OpenWith(p) => {
                if let Some(e) = self.single() {
                    if let Err(e) = folder::open_with(&e.path, &p) {
                        crate::log!("open with: {e}");
                    }
                }
            }
            FileCmd::OpenNew => {
                for p in self.picked_files().filter(|e| e.is_place()).map(|e| e.path.clone()).take(8) {
                    cx.cmd(Cmd::File(FileCmd::NewWindowAt(p)));
                }
            }
            FileCmd::Explorer => {
                let to = self.single().filter(|e| e.is_place()).map_or(place, |e| e.path.clone());
                shell::open("explorer.exe", Some(&format!("\"{to}\"")), None);
            }
            FileCmd::Terminal => {
                let to = self.single().filter(|e| e.class == Class::Folder).map_or(place, |e| e.path.clone());
                if folder::is_path(&to) {
                    shell::terminal(&to);
                }
            }
            FileCmd::NewFolder if on_disk => {
                let name = free_name("untitled folder", |n| std::path::Path::new(&place).join(n).exists());
                let to = format!("{}\\{name}", place.trim_end_matches('\\'));
                self.change(sh, Change::NewFolder(place, name), Some(to), true);
            }
            FileCmd::Copy if some => verb("copy", about),
            FileCmd::Cut if some => verb("cut", about),
            FileCmd::Paste => verb("paste", About::Folder(place)),
            FileCmd::Undo => sh.todo.push(Todo::Undo { win }),
            FileCmd::Duplicate if !loose.is_empty() && on_disk => {
                let names: Vec<(String, String)> = loose
                    .iter()
                    .map(|p| {
                        let (stem, ext) = split_name(file_name(p));
                        let copy = format!("{stem} copy{ext}");
                        (p.clone(), free_name(&copy, |n| std::path::Path::new(&place).join(n).exists()))
                    })
                    .collect();
                let show = names.first().map(|n| format!("{}\\{}", place.trim_end_matches('\\'), n.1));
                self.change(sh, Change::Duplicate(names), show, false);
            }
            FileCmd::Trash if some && place == folder::BIN => verb("delete", about),
            FileCmd::Trash if !loose.is_empty() => {
                // What follows takes the place of what goes.
                let next = self.col().picks.set.first().copied().and_then(|i| {
                    let c = self.col();
                    (i..c.files.len()).chain((0..i).rev()).find(|j| !c.picks.has(*j)).map(|j| c.files[j].path.clone())
                });
                self.change(sh, Change::Trash(loose), next, false);
            }
            FileCmd::PutBack if some => verb("undelete", about),
            FileCmd::EmptyTrash => shell::empty_trash(),
            FileCmd::Rename => {
                if let Some(i) = self.col().picks.at.filter(|_| some) {
                    self.start_rename(cx, i);
                }
            }
            FileCmd::Info => verb("properties", about),
            FileCmd::Compress if !loose.is_empty() && on_disk => {
                let stem = if loose.len() == 1 { split_name(file_name(&loose[0])).0 } else { "Archive" };
                let name = free_name(&format!("{stem}.zip"), |n| std::path::Path::new(&place).join(n).exists());
                let show = format!("{}\\{name}", place.trim_end_matches('\\'));
                let tell = sh.work.teller();
                shell::compress(&place, &loose, &name, move |ok| {
                    tell(Tell::Changed { win, ok, show: Some(show), then_rename: false });
                });
            }
            FileCmd::Shortcut if some => verb("link", about),
            FileCmd::CopyPath => {
                let t = if some { paths.join("\r\n") } else { place };
                crate::ui::field::copy(self.win.hwnd, &t);
            }
            FileCmd::SelectAll => {
                let n = self.col().files.len();
                self.col_mut().picks.all(n);
            }
            FileCmd::Back => self.travel(cx, sh, true),
            FileCmd::Ahead => self.travel(cx, sh, false),
            FileCmd::Up => self.up(cx, sh),
            FileCmd::Go(p) => self.go(cx, sh, &p),
            FileCmd::View(v) => {
                self.set_view(cx, v);
                if v == View::Columns {
                    self.picked_changed(cx, sh);
                }
                sh.prefs.view = v;
                sh.prefs.save();
            }
            FileCmd::Refresh => self.reload(sh),
            FileCmd::Find => self.start_search(cx),
            FileCmd::More => {
                let at = cursor();
                sh.todo.push(Todo::Menu { win, about, at });
            }
            FileCmd::Close => self.closing = true,
            _ => {}
        }
        self.dirty = true;
    }

    // ---- Menus ----

    fn screen(&self, r: Rect) -> IRect {
        let (k, o) = (self.win.scale, self.win.rect);
        irect(o.l + (r.x * k) as i32, o.t + (r.y * k) as i32, o.l + (r.right() * k) as i32, o.t + (r.bottom() * k) as i32)
    }

    /// What can be done with what is picked, or with the folder itself.
    fn actions(&self, sh: &mut Shared) -> Vec<Item> {
        let f = |n: &str, c: FileCmd| Item::new(n, Cmd::File(c));
        let (n, one, place) = (self.col().picks.set.len(), self.single(), self.place());
        let on_disk = folder::is_path(place);
        let more = [Item::separator(), f("More Options…", FileCmd::More)];
        if n == 0 {
            let mut v = vec![];
            if on_disk {
                v.extend([f("New Folder", FileCmd::NewFolder).key("Ctrl+Shift+N"), Item::separator()]);
            }
            if place == folder::BIN {
                v.extend([f("Empty Trash…", FileCmd::EmptyTrash).enabled(!self.col().files.is_empty()), Item::separator()]);
            }
            v.extend([f("Get Info", FileCmd::Info), f("Paste", FileCmd::Paste).key("Ctrl+V").enabled(on_disk), Item::separator()]);
            v.push(Item::sub("View", views(self.view)));
            v.push(Item::sub("Sort By", sorts(sh)));
            v.push(Item::separator());
            if on_disk {
                v.push(f("Open in Terminal", FileCmd::Terminal));
            }
            v.push(f("Open in File Explorer", FileCmd::Explorer));
            v.extend(more);
            return v;
        }
        if place == folder::BIN {
            return vec![
                f("Put Back", FileCmd::PutBack),
                f("Delete Immediately…", FileCmd::Trash),
                Item::separator(),
                f("Get Info", FileCmd::Info),
            ];
        }
        if place == folder::APPS {
            let mut v = vec![f("Open", FileCmd::Open)];
            if let Some(id) = one.and_then(|e| e.path.strip_prefix(folder::APPS)) {
                v.extend([Item::separator(), Item::new("Keep in Dock", Cmd::Pin(id.trim_start_matches('\\').into()))]);
            }
            v.extend(more);
            return v;
        }
        let with = one.map(|e| sh.openers.entry(e.extension()).or_insert_with(|| openers_of(e)).as_slice());
        let loose = self.loose().len() == n;
        file_items(one, n, on_disk && loose, loose, with.unwrap_or(&[]))
    }

    fn pop_up(&self, cx: &mut Ctx, items: Vec<Item>, anchor: IRect, place: At) {
        cx.cmd(Cmd::Menu(MenuRequest { items, anchor, place, owner: 7 }));
    }

    // ---- Picking ----

    /// Everything picked so far may have to lead somewhere: in columns, to one more of them.
    fn picked_changed(&mut self, cx: &mut Ctx, sh: &mut Shared) {
        self.dirty = true;
        self.slow = None;
        if self.view == View::Columns {
            self.cols.truncate(self.at + 1);
            if let Some(e) = self.single().filter(|e| e.is_place()).cloned() {
                let c = self.column(cx, sh, &e.path, (vec![], false));
                self.cols.push(c);
            }
            self.show_columns(cx);
        }
        cx.cmd(Cmd::File(FileCmd::Follow));
    }

    fn pick(&mut self, cx: &mut Ctx, sh: &mut Shared, c: usize, i: usize) {
        self.at = c;
        let (ctrl, shift) = (key_down(VK_CONTROL), key_down(VK_SHIFT));
        let p = &mut self.cols[c].picks;
        match (ctrl, shift) {
            (true, _) => p.toggle(i),
            (_, true) => p.through(i),
            _ => p.only(i),
        }
        self.picked_changed(cx, sh);
    }

    fn step(&mut self, cx: &mut Ctx, sh: &mut Shared, by: i32) {
        let n = self.col().files.len() as i32;
        if n == 0 {
            return;
        }
        let i = self.col().picks.at.map_or(if by > 0 { 0 } else { n - 1 }, |a| (a as i32 + by).clamp(0, n - 1)) as usize;
        if key_down(VK_SHIFT) {
            self.col_mut().picks.through(i);
        } else {
            self.col_mut().picks.only(i);
        }
        self.reveal(cx, i);
        self.picked_changed(cx, sh);
    }

    fn arrow(&mut self, cx: &mut Ctx, sh: &mut Shared, k: VIRTUAL_KEY) {
        let cols = self.grid().cols as i32;
        match (self.view, k) {
            (View::Icons, VK_LEFT) => self.step(cx, sh, -1),
            (View::Icons, VK_RIGHT) => self.step(cx, sh, 1),
            (View::Icons, VK_UP) if self.col().picks.at.is_some_and(|a| a as i32 >= cols) => self.step(cx, sh, -cols),
            (View::Icons, VK_DOWN) if self.col().picks.at.is_none_or(|a| a as i32 / cols < (self.col().files.len() as i32 - 1) / cols) => {
                self.step(cx, sh, if self.col().picks.at.is_some() { cols } else { 1 })
            }
            (View::Gallery, VK_LEFT | VK_UP) | (View::List | View::Columns, VK_UP) => self.step(cx, sh, -1),
            (View::Gallery, VK_RIGHT | VK_DOWN) | (View::List | View::Columns, VK_DOWN) => self.step(cx, sh, 1),
            (View::Columns, VK_LEFT) if self.at > 0 => {
                self.at -= 1;
                self.cols[self.at + 1].picks.clear();
                self.picked_changed(cx, sh);
            }
            (View::Columns, VK_RIGHT) if self.at + 1 < self.cols.len() && !self.cols[self.at + 1].files.is_empty() => {
                self.at += 1;
                if self.col().picks.set.is_empty() {
                    self.step(cx, sh, 1);
                }
            }
            _ => {}
        }
    }

    /// Like any other maximised window, this one may then have a bar above it, which has the buttons.
    fn see_cap(&mut self, cx: &Ctx) {
        let room = self.zoomed && has_headroom(self.win.hwnd, STRIP);
        let capped = room && cx.cfg.windows.headroom() > 0.0 && crate::sys::core::running();
        self.dirty |= capped != self.capped;
        self.capped = capped;
    }

    /// Settings have changed.
    pub fn reset(&mut self, cx: &Ctx) {
        set_headroom(cx.cfg.windows.headroom());
        self.see_cap(cx);
        self.reconsider(cx);
        self.dirty = true;
    }

    // ---- Input ----

    fn at_point(&self, x: f32, y: f32) -> Option<Hit> {
        if let Some(b) = button_at(x, y - LIGHT_ROW).filter(|_| !self.capped) {
            return Some(Hit::Light(b));
        }
        let fixed = self.hits.iter().rev().find(|h| h.1.contains(x, y)).map(|h| h.0);
        fixed.or_else(|| self.file_at(x, y).map(|(c, i)| Hit::File(c, i)))
    }

    /// Where something dropped here would go: into the thing under it, or else the folder on show.
    pub fn target_at(&self, sh: &Shared, x: i32, y: i32) -> Option<String> {
        let (x, y) = self.win.dip(x - self.win.rect.l, y - self.win.rect.t);
        match self.at_point(x, y) {
            Some(Hit::File(c, i)) => {
                let (c, e) = (&self.cols[c], &self.cols[c].files[i]);
                let takes = e.is_place() || matches!(e.extension().as_str(), ".exe" | ".lnk" | ".bat" | ".cmd");
                Some(if takes && !c.picks.has(i) { e.path.clone() } else { c.place.clone() })
            }
            Some(Hit::Favorite(i)) => sh.favorites.get(i).map(|p| p.path.clone()).filter(|p| folder::is_path(p)),
            Some(Hit::Location(i)) => sh.locations.get(i).map(|p| p.path.clone()).filter(|p| folder::is_path(p)),
            _ if self.contents().contains(x, y) => Some(self.place().to_string()).filter(|p| folder::is_path(p) || p == folder::BIN),
            _ => None,
        }
    }

    pub fn event(&mut self, cx: &mut Ctx, sh: &mut Shared, ev: &Ev) {
        match *ev {
            Ev::Paint => self.dirty = true,
            Ev::Resized | Ev::Dpi(_) => {
                let k = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(self.win.hwnd) } as f32 / 96.0;
                self.zoomed = unsafe { IsZoomed(self.win.hwnd).as_bool() };
                self.see_cap(cx);
                if let Err(e) = self.win.fit(&cx.gpu, k) {
                    crate::log!("finder resize: {e}");
                }
                self.labels.borrow_mut().clear();
                self.clamp();
                self.placed();
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                self.dirty = true;
            }
            Ev::Moved(..) => {
                let _ = self.win.fit(&cx.gpu, self.win.scale);
                self.placed();
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                // Where things are now is for the tests to read.
                self.dirty |= !self.veil.as_ref().is_some_and(Veil::through) || crate::log::verbose();
            }
            Ev::Active(on) => {
                self.active = on;
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                self.placed();
                if !on {
                    self.end_rename(sh, true);
                }
                self.dirty = true;
            }
            Ev::Changed => {
                self.pace.changed(now());
                self.keep_up(cx);
            }
            Ev::Command(id) => {
                if let Some(c) = super::menu::command(id) {
                    cx.cmd(Cmd::File(c));
                }
            }
            Ev::Close => self.closing = true,
            Ev::Move(x, y) => self.moved(cx, sh, x, y),
            Ev::Leave => {
                (self.hover, self.near) = (None, false);
                self.dirty = true;
            }
            Ev::Down(Btn::Left, x, y) => self.pressed(cx, sh, x, y),
            Ev::Double(x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.slow = None;
                cx.timers.cancel(Tick::FilesRename);
                if let Some(Hit::File(..)) = self.at_point(x, y) {
                    self.press = None;
                    self.open_files(cx, sh);
                }
            }
            Ev::Up(Btn::Left, x, y) => self.released(cx, sh, x, y),
            Ev::Up(Btn::Right, x, y) => {
                let (dx, dy) = self.win.dip(x, y);
                self.end_rename(sh, true);
                match self.at_point(dx, dy) {
                    Some(Hit::File(c, i)) => {
                        if !self.cols[c].picks.has(i) {
                            self.at = c;
                            self.cols[c].picks.only(i);
                            self.picked_changed(cx, sh);
                        }
                    }
                    Some(_) => return,
                    None if self.contents().contains(dx, dy) => {
                        self.at = self.column_at(dx).unwrap_or(self.at);
                        self.col_mut().picks.clear();
                        self.picked_changed(cx, sh);
                    }
                    None => return,
                }
                let (sx, sy) = cursor();
                let v = self.actions(sh);
                self.pop_up(cx, v, irect(sx, sy, sx + 1, sy + 1), At::At);
            }
            Ev::Up(Btn::Middle, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let p = match self.at_point(x, y) {
                    Some(Hit::File(c, i)) => self.cols[c].files.get(i).filter(|e| e.is_place()).map(|e| e.path.clone()),
                    Some(Hit::Favorite(i)) => sh.favorites.get(i).map(|p| p.path.clone()),
                    Some(Hit::Location(i)) => sh.locations.get(i).map(|p| p.path.clone()),
                    _ => None,
                };
                cx.cmds.extend(p.map(|p| Cmd::File(FileCmd::NewWindowAt(p))));
            }
            Ev::Up(Btn::Back, ..) => self.travel(cx, sh, true),
            Ev::Up(Btn::Ahead, ..) => self.travel(cx, sh, false),
            Ev::Wheel(d, x, y) => {
                let (x, y) = self.win.dip(x, y);
                if key_down(VK_CONTROL) && self.view == View::Icons {
                    sh.prefs.icon = (sh.prefs.icon + d.signum() * 16.0).clamp(32.0, 160.0);
                    sh.prefs.save();
                    self.icon = sh.prefs.icon;
                    self.labels.borrow_mut().clear();
                    self.clamp();
                } else if x < SIDE {
                    self.side_scroll = (self.side_scroll - d * 50.0).max(0.0);
                } else {
                    self.wheel(cx, d, x, key_down(VK_SHIFT));
                }
                let _ = y;
                self.dirty = true;
            }
            Ev::Char(c) => self.char(cx, sh, c),
            Ev::Key { vk, down: true } => self.key(cx, sh, VIRTUAL_KEY(vk as u16)),
            _ => {}
        }
    }

    fn moved(&mut self, cx: &mut Ctx, sh: &mut Shared, x: i32, y: i32) {
        let (x, y) = self.win.dip(x, y);
        let near = near_buttons(x, y - LIGHT_ROW) && !self.capped;
        if near != self.near {
            self.near = near;
            self.dirty = true;
        }
        if let Some((p, from, moving)) = &mut self.press {
            *moving |= (x - from.0).abs().max((y - from.1).abs()) > 5.0;
            if !*moving {
                return;
            }
            match p {
                Press::Held(..) | Press::On(Hit::File(..)) => {
                    self.press = None;
                    self.slow = None;
                    sh.todo.push(Todo::Drag { win: self.win.id(), paths: self.picked() });
                }
                Press::Box { from, kept } => {
                    let (from, kept) = (*from, kept.clone());
                    let to = self.inside(x, y);
                    self.marquee = Some((from, to));
                    let area = rect(from.0.min(to.0), from.1.min(to.1), (from.0 - to.0).abs(), (from.1 - to.1).abs());
                    let hit = self.files_in(area);
                    let p = &mut self.cols[self.at].picks;
                    p.set = kept.set.symmetric_difference(&hit.into_iter().collect()).copied().collect();
                    p.at = p.set.last().copied();
                    // Drawing past the edge scrolls.
                    let v = self.contents();
                    let over = if y < v.y { y - v.y } else { (y - v.bottom()).max(0.0) };
                    if over != 0.0 {
                        let c = &mut self.cols[self.at];
                        c.scroll.snap(c.scroll.value + over * 0.35);
                        self.clamp();
                    }
                    self.dirty = true;
                }
                Press::Scroll(c, off) => {
                    let (c, off) = (*c, *off);
                    self.drag_thumb(c, x, y - off);
                    self.dirty = true;
                }
                Press::On(_) => {}
            }
            return;
        }
        let h = self.at_point(x, y);
        if h != self.hover {
            self.hover = h;
            self.dirty = true;
        }
        let _ = cx;
    }

    fn pressed(&mut self, cx: &mut Ctx, sh: &mut Shared, x: i32, y: i32) {
        let (x, y) = self.win.dip(x, y);
        let hit = self.at_point(x, y);
        if let Some((c, i, _)) = self.rename {
            if hit == Some(Hit::File(c, i)) && self.in_label(c, i, x, y) {
                return;
            }
            self.end_rename(sh, true);
        }
        if self.search.is_some() && !matches!(hit, Some(Hit::Search | Hit::Clear)) && self.search.as_ref().is_some_and(Field::is_empty) {
            self.search = None;
        }
        let p = match hit {
            Some(Hit::File(c, i)) => {
                let plain = !key_down(VK_CONTROL) && !key_down(VK_SHIFT);
                if self.cols[c].picks.has(i) && plain {
                    let alone = self.at == c && self.cols[c].picks.set.len() == 1;
                    self.at = c;
                    // A second click on the name, well after the first, means it is to be changed.
                    if alone && self.in_label(c, i, x, y) && self.active {
                        self.slow = Some((c, i));
                    }
                    Press::Held(c, i)
                } else {
                    self.pick(cx, sh, c, i);
                    Press::On(Hit::File(c, i))
                }
            }
            Some(Hit::Thumb(c)) => {
                let t = self.hits.iter().find(|h| h.0 == Hit::Thumb(c)).map_or(0.0, |h| h.1.y);
                Press::Scroll(c, y - t)
            }
            Some(h) => Press::On(h),
            None if self.contents().contains(x, y) => {
                self.at = self.column_at(x).unwrap_or(self.at);
                let keep = key_down(VK_CONTROL) || key_down(VK_SHIFT);
                if !keep && !self.col().picks.set.is_empty() {
                    self.col_mut().picks.clear();
                    self.picked_changed(cx, sh);
                }
                if matches!(self.view, View::Icons | View::List) {
                    Press::Box { from: self.inside(x, y), kept: self.col().picks.clone() }
                } else {
                    return;
                }
            }
            None => return,
        };
        self.press = Some((p, (x, y), false));
        self.dirty = true;
    }

    fn released(&mut self, cx: &mut Ctx, sh: &mut Shared, x: i32, y: i32) {
        let (x, y) = self.win.dip(x, y);
        self.marquee = None;
        self.dirty = true;
        let Some((p, _, moving)) = self.press.take() else { return };
        let hit = self.at_point(x, y);
        match p {
            Press::Held(c, i) if !moving => {
                if self.cols[c].picks.set.len() > 1 {
                    self.cols[c].picks.only(i);
                    self.picked_changed(cx, sh);
                } else if self.slow == Some((c, i)) {
                    cx.after(Tick::FilesRename, unsafe { GetDoubleClickTime() } as f64 / 1000.0 + 0.05);
                }
            }
            Press::On(h) if hit == Some(h) => self.clicked(cx, sh, h),
            _ => {}
        }
    }

    /// The click on a name was not the first half of a double click.
    pub fn rename_slowly(&mut self, cx: &mut Ctx) {
        if let Some((c, i)) = self.slow.take() {
            if self.at == c && self.col().picks.has(i) && self.active {
                self.start_rename(cx, i);
            }
        }
    }

    fn clicked(&mut self, cx: &mut Ctx, sh: &mut Shared, h: Hit) {
        let at = self.hits.iter().find(|q| q.0 == h).map(|q| self.screen(q.1)).unwrap_or_default();
        match h {
            Hit::Light(Button::Close) => self.closing = true,
            Hit::Light(b) => unsafe {
                let how = match b {
                    Button::Minimize => SW_MINIMIZE,
                    _ if self.zoomed => SW_RESTORE,
                    _ => SW_MAXIMIZE,
                };
                let _ = ShowWindowAsync(self.win.hwnd, how);
            },
            Hit::Back => self.travel(cx, sh, true),
            Hit::Ahead => self.travel(cx, sh, false),
            Hit::View(v) => self.command(cx, sh, FileCmd::View(v)),
            Hit::Sort => self.pop_up(cx, sorts(sh), at, At::Below),
            Hit::More => {
                let v = self.actions(sh);
                self.pop_up(cx, v, at, At::Below);
            }
            Hit::Search => self.start_search(cx),
            Hit::Clear => self.end_search(cx, sh),
            Hit::Favorite(i) | Hit::Location(i) => {
                let list = if matches!(h, Hit::Favorite(_)) { &sh.favorites } else { &sh.locations };
                if let Some(p) = list.get(i).map(|p| p.path.clone()) {
                    if key_down(VK_CONTROL) {
                        cx.cmd(Cmd::File(FileCmd::NewWindowAt(p)));
                    } else {
                        self.go(cx, sh, &p);
                    }
                }
            }
            Hit::Eject(i) => {
                if let Some(p) = sh.locations.get(i).map(|p| p.path.clone()) {
                    sh.todo.push(Todo::Verb { win: self.win.id(), about: About::Items(vec![p]), verb: "eject".into() });
                }
            }
            Hit::Header(s) => {
                // A second click turns the order around.
                sh.prefs.down = sh.prefs.sort == s && !sh.prefs.down;
                sh.prefs.sort = s;
                sh.prefs.save();
                cx.cmd(Cmd::File(FileCmd::Resort));
            }
            Hit::Crumb(i) => {
                if let Some(p) = self.crumbs().get(i).map(|c| c.1.clone()) {
                    if p != self.place() || self.finding() {
                        self.go(cx, sh, &p);
                    }
                }
            }
            Hit::Thumb(_) | Hit::File(..) => {}
        }
    }

    /// The path to here, a step at a time: what to call each, and where it leads.
    pub fn crumbs(&self) -> Vec<(String, String)> {
        let p = self.place();
        if !folder::is_path(p) {
            return vec![(self.cols[0].title.clone(), p.to_string())];
        }
        let mut v = vec![];
        let mut at = Some(p);
        while let Some(s) = at {
            v.push((if s.len() == 3 { s[..2].to_string() } else { file_name(s).to_string() }, s.to_string()));
            at = parent(s);
        }
        v.reverse();
        v
    }

    fn char(&mut self, cx: &mut Ctx, sh: &mut Shared, c: char) {
        if let Some((_, _, f)) = &mut self.rename {
            f.insert(c);
            f.blink_from = cx.now;
            self.dirty = true;
        } else if let Some(f) = &mut self.search {
            f.insert(c);
            f.blink_from = cx.now;
            cx.after(Tick::FilesFind, 0.22);
            self.dirty = true;
        } else if c == ' ' && (self.typed.0.is_empty() || cx.now - self.typed.1 > 0.9) {
            cx.cmd(Cmd::File(FileCmd::Look));
        } else {
            if cx.now - self.typed.1 > 0.9 {
                self.typed.0.clear();
            }
            self.typed.0.push(c);
            self.typed.1 = cx.now;
            // Typing on continues from the same file; the first letter moves past it.
            let from = self.col().picks.at.map_or(0, |a| if self.typed.0.chars().count() == 1 { a + 1 } else { a });
            if let Some(i) = type_ahead(&self.col().files, &self.typed.0, from) {
                self.col_mut().picks.only(i);
                self.reveal(cx, i);
                self.picked_changed(cx, sh);
            }
        }
    }

    fn key(&mut self, cx: &mut Ctx, sh: &mut Shared, k: VIRTUAL_KEY) {
        if let Some((_, i, f)) = &mut self.rename {
            let i = *i;
            match k {
                VK_RETURN => self.end_rename(sh, true),
                VK_ESCAPE => self.end_rename(sh, false),
                // On to the next one, as File Explorer does.
                VK_TAB => {
                    self.end_rename(sh, true);
                    let n = if key_down(VK_SHIFT) { i.checked_sub(1) } else { Some(i + 1).filter(|n| *n < self.col().files.len()) };
                    if let Some(n) = n {
                        self.col_mut().picks.only(n);
                        self.start_rename(cx, n);
                    }
                }
                _ => {
                    f.key(k.0 as u32, self.win.hwnd);
                    f.blink_from = cx.now;
                }
            }
            self.dirty = true;
            return;
        }
        let (ctrl, shift, alt) = (key_down(VK_CONTROL), key_down(VK_SHIFT), key_down(VK_MENU));
        if let Some(f) = &mut self.search {
            let into_list = k == VK_DOWN && self.found.is_some();
            match k {
                VK_ESCAPE => return self.end_search(cx, sh),
                VK_RETURN if self.found.is_none() || cx.timers.pending(Tick::FilesFind) => {
                    cx.timers.cancel(Tick::FilesFind);
                    return self.find_now(sh);
                }
                _ if into_list || alt => {}
                _ => {
                    if f.key(k.0 as u32, self.win.hwnd) == Some(true) {
                        if f.is_empty() && self.found.is_some() {
                            let p = self.place().to_string();
                            self.open(cx, sh, &p, vec![]);
                            self.start_search(cx);
                        } else {
                            cx.after(Tick::FilesFind, 0.22);
                        }
                    }
                    if let Some(f) = &mut self.search {
                        f.blink_from = cx.now;
                    }
                    self.dirty = true;
                    if !matches!(k, VK_UP | VK_RETURN) {
                        return;
                    }
                }
            }
        }
        let c = match k {
            VK_RETURN if alt => FileCmd::Info,
            VK_RETURN => FileCmd::Open,
            VK_LEFT if alt => FileCmd::Back,
            VK_RIGHT if alt => FileCmd::Ahead,
            VK_UP if alt => FileCmd::Up,
            VK_BACK => FileCmd::Back,
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => return self.arrow(cx, sh, k),
            VK_HOME => return self.step(cx, sh, -1_000_000),
            VK_END => return self.step(cx, sh, 1_000_000),
            VK_PRIOR | VK_NEXT => {
                let n = self.page();
                return self.step(cx, sh, if k == VK_PRIOR { -n } else { n });
            }
            VK_DELETE => FileCmd::Trash,
            VK_F2 => FileCmd::Rename,
            VK_F3 => FileCmd::Find,
            VK_F5 => FileCmd::Refresh,
            VK_ESCAPE => {
                self.col_mut().picks.clear();
                return self.picked_changed(cx, sh);
            }
            VK_N if ctrl && shift => FileCmd::NewFolder,
            VK_N if ctrl => FileCmd::NewWindow,
            VK_C if ctrl && shift => FileCmd::CopyPath,
            VK_C if ctrl => FileCmd::Copy,
            VK_X if ctrl => FileCmd::Cut,
            VK_V if ctrl => FileCmd::Paste,
            VK_A if ctrl => FileCmd::SelectAll,
            VK_Z if ctrl => FileCmd::Undo,
            VK_D if ctrl => FileCmd::Duplicate,
            VK_F if ctrl => FileCmd::Find,
            VK_E if ctrl => FileCmd::Find,
            VK_W if ctrl => FileCmd::Close,
            VK_R if ctrl => FileCmd::Refresh,
            VK_1 if ctrl => FileCmd::View(View::Icons),
            VK_2 if ctrl => FileCmd::View(View::List),
            VK_3 if ctrl => FileCmd::View(View::Columns),
            VK_4 if ctrl => FileCmd::View(View::Gallery),
            VK_H if ctrl => FileCmd::Hidden,
            _ => return,
        };
        cx.cmd(Cmd::File(c));
    }

    pub fn blink(&mut self, cx: &mut Ctx) {
        if self.rename.is_some() || self.search.is_some() {
            self.dirty = true;
            cx.after(Tick::CaretBlink, 0.53);
        }
    }

    // ---- Keeping everything together ----

    /// Bring the shadow along, and say which parts of the window it can be dragged by.
    pub fn placed(&mut self) {
        let hidden = self.zoomed || unsafe { IsIconic(self.win.hwnd).as_bool() || !IsWindowVisible(self.win.hwnd).as_bool() };
        if let Some(s) = &mut self.shadow {
            if hidden {
                s.hide();
            } else {
                s.place(self.win.hwnd, self.win.rect, RADIUS, self.win.scale, self.active);
            }
        }
        let k = self.win.scale;
        let px = |r: Rect| irect((r.x * k) as i32, (r.y * k) as i32, (r.right() * k) as i32, (r.bottom() * k) as i32);
        set_drag_regions(self.win.hwnd, self.handles().into_iter().map(px).collect());
    }

    /// Something about Windows changed that its glass may depend on.
    pub fn reconsider(&mut self, cx: &Ctx) {
        if let Some(v) = &mut self.veil {
            v.reconsider(cx, &self.win);
        }
    }

    pub fn frame(&mut self, cx: &mut Ctx, sh: &mut Shared, dt: f32) -> bool {
        let mut busy = self.slide.step(dt);
        for c in &mut self.cols {
            busy |= c.scroll.step(dt);
        }
        if let Some(v) = &mut self.veil {
            self.dirty |= v.fresh(cx, &self.win);
        }
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx, sh);
            super::menu::refresh(self.menu, self, sh);
            self.placed();
            if !busy && crate::log::verbose() {
                self.report();
            }
        }
        busy
    }

    fn report(&mut self) {
        let at = |i: usize| {
            let p = self.screen(self.grip(i));
            format!("{}={},{}", self.col().files[i].name, (p.l + p.r) / 2, (p.t + p.b) / 2)
        };
        let v: Vec<String> = (0..self.col().files.len().min(40)).map(at).collect();
        let now = format!("finder at {}: {}", self.col().title, v.join("; "));
        if now != self.told {
            crate::log!("{now}");
            self.told = now;
        }
    }
}

impl Drop for FileWindow {
    fn drop(&mut self) {
        crate::sys::dnd::revoke(self.win.hwnd);
        unsafe {
            let _ = SetMenu(self.win.hwnd, None);
            let _ = DestroyMenu(self.menu);
        }
    }
}

/// Programs to offer for a file, if it is of a kind that has any.
pub fn openers_of(e: &Entry) -> Vec<(String, String)> {
    if matches!(e.class, Class::Document | Class::Visual) {
        // Ours first.
        let mut v: Vec<(String, String)> = crate::apps::able(&e.path).iter().map(|o| (o.name.into(), o.key())).collect();
        v.extend(folder::openers(&e.path));
        v
    } else {
        vec![]
    }
}

/// What can be done with picked files. `one` is the only one picked, if it is; `here` says that they
/// are in a folder on a disk, where copies and archives can go beside them.
pub fn file_items(one: Option<&Entry>, n: usize, here: bool, trash: bool, with: &[(String, String)]) -> Vec<Item> {
    let f = |n: &str, c: FileCmd| Item::new(n, Cmd::File(c));
    let mut v = vec![f("Open", FileCmd::Open)];
    match one {
        Some(e) if e.is_place() => v.push(f("Open in New Window", FileCmd::OpenNew)),
        Some(e) if matches!(e.extension().as_str(), ".exe" | ".bat" | ".cmd" | ".lnk") => {
            v.push(Item::new("Run as Administrator", Cmd::OpenWith(format!("runas:{}", e.path), vec![])))
        }
        _ if !with.is_empty() => {
            v.push(Item::sub("Open With", with.iter().map(|(n, p)| f(n, FileCmd::OpenWith(p.clone()))).collect()));
        }
        _ => {}
    }
    let name = one.map_or(format!("{n} Items"), |e| format!("“{}”", short(&e.name)));
    v.push(Item::separator());
    v.push(f("Move to Trash", FileCmd::Trash).key("Del").enabled(trash));
    v.push(Item::separator());
    v.push(f("Get Info", FileCmd::Info).key("Alt+Enter"));
    v.push(f("Rename", FileCmd::Rename).key("F2").enabled(one.is_some() && trash));
    v.push(f(&format!("Compress {name}"), FileCmd::Compress).enabled(here));
    v.push(f("Duplicate", FileCmd::Duplicate).key("Ctrl+D").enabled(here));
    v.push(f("Make Shortcut", FileCmd::Shortcut));
    v.push(f("Quick Look", FileCmd::Look).key("Space"));
    v.push(Item::separator());
    v.push(f(&format!("Copy {name}"), FileCmd::Copy).key("Ctrl+C"));
    v.push(f("Copy as Path", FileCmd::CopyPath));
    if one.is_some_and(|e| e.class == Class::Folder) {
        v.extend([Item::separator(), f("Open in Terminal", FileCmd::Terminal)]);
    }
    v.extend([Item::separator(), f("More Options…", FileCmd::More)]);
    v
}

fn title_for(place: &str) -> String {
    match place {
        folder::RECENTS => "Recents".into(),
        folder::APPS => "Applications".into(),
        folder::BIN => "Trash".into(),
        folder::COMPUTER => "This PC".into(),
        folder::NETWORK => "Network".into(),
        p => file_name(p).to_string(),
    }
}

fn short(s: &str) -> String {
    if s.chars().count() > 28 {
        s.chars().take(26).chain(['…']).collect()
    } else {
        s.to_string()
    }
}

pub fn views(now: View) -> Vec<Item> {
    View::ALL.iter().map(|(v, n, k, _)| Item::new(*n, Cmd::File(FileCmd::View(*v))).key(*k).checked(*v == now)).collect()
}

pub fn sorts(sh: &Shared) -> Vec<Item> {
    let mut v: Vec<Item> = [("Name", SortBy::Name), ("Date Modified", SortBy::Date), ("Size", SortBy::Size), ("Kind", SortBy::Kind)]
        .into_iter()
        .map(|(n, s)| Item::new(n, Cmd::File(FileCmd::Sort(s))).checked(sh.prefs.sort == s))
        .collect();
    v.push(Item::separator());
    v.push(Item::new("Reverse Order", Cmd::File(FileCmd::Reverse)).checked(sh.prefs.down));
    v.push(Item::new("Show Hidden Files", Cmd::File(FileCmd::Hidden)).key("Ctrl+H").checked(sh.prefs.hidden));
    v
}
