//! TextEdit, in place of Notepad.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::encoding::{self, Encoding};
use crate::logic::files::{file_name, parent};
use crate::sys::clock;
use crate::ui::editor::{Act, Editor, Face};
use crate::ui::kit::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Choices that the next window begins with.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Prefs {
    face: Face,
    size: f32,
    wrap: bool,
    status: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { face: Face::Mono, size: 14.0, wrap: true, status: false }
    }
}

/// A document that has changes nobody saved, as kept in case it all ends suddenly.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Draft {
    path: String,
    text: String,
    encoding: usize,
    unix: bool,
}

pub struct TextEdit {
    ed: Editor,
    path: Option<String>,
    enc: Encoding,
    eol: &'static str,
    /// When the file was last changed, as far as we know.
    seen: Option<SystemTime>,
    prefs: Prefs,
    finding: bool,
    replacing: bool,
    exact: bool,
    /// What the places marked were found for, and in which state of the text.
    found: (String, bool, u64),
    draft: PathBuf,
    /// The state of the text that the draft holds, and when to bring it up to date.
    drafted: u64,
    due: Option<f64>,
    close_after: bool,
    active: bool,
    counted: (u64, (usize, usize)),
    done: bool,
}

const FIND: Id = tag("find");
const WITH: Id = tag("replace with");
const TOP: f32 = 48.0;
const MOST: u64 = 64 << 20;

const ASK_SAVE: u32 = 1;
const ASK_REVERT: u32 = 2;
const ASK_CHANGED: u32 = 3;
const TOLD: u32 = 9;

mod cmd {
    pub const NEW: u32 = 1;
    pub const OPEN: u32 = 2;
    pub const CLOSE: u32 = 3;
    pub const SAVE: u32 = 4;
    pub const SAVE_AS: u32 = 5;
    pub const REVERT: u32 = 6;
    pub const PRINT: u32 = 7;
    pub const SHOW: u32 = 8;
    pub const UNDO: u32 = 10;
    pub const REDO: u32 = 11;
    pub const CUT: u32 = 12;
    pub const COPY: u32 = 13;
    pub const PASTE: u32 = 14;
    pub const DELETE: u32 = 15;
    pub const ALL: u32 = 16;
    pub const FIND: u32 = 20;
    pub const NEXT: u32 = 21;
    pub const BACK: u32 = 22;
    pub const REPLACE: u32 = 23;
    pub const DATE: u32 = 24;
    pub const MONO: u32 = 30;
    pub const PLAIN: u32 = 31;
    pub const SERIF: u32 = 32;
    pub const BIGGER: u32 = 33;
    pub const SMALLER: u32 = 34;
    pub const USUAL: u32 = 35;
    pub const WRAP: u32 = 36;
    pub const STATUS: u32 = 37;
    pub const CRLF: u32 = 40;
    pub const LF: u32 = 41;
    /// One for each encoding from here on.
    pub const ENCODING: u32 = 50;
}

fn prefs_path() -> PathBuf {
    config_dir().join("textedit.json")
}

fn drafts() -> PathBuf {
    config_dir().join("TextEdit")
}

fn to_ansi(s: &str) -> Option<Vec<u8>> {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        return Some(vec![]);
    }
    unsafe {
        let mut lost = windows::core::BOOL(0);
        let n = WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, None, None, None);
        let mut b = vec![0u8; n as usize];
        WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &w, Some(&mut b), None, Some(&mut lost));
        (!lost.as_bool() && n > 0).then_some(b)
    }
}

fn from_ansi(b: &[u8]) -> String {
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, Default::default(), b, None);
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(CP_ACP, Default::default(), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}

fn changed_at(p: &str) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

thread_local! {
    /// Drafts left behind by a process that did not get to close its windows.
    static LEFT: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
}

fn left_behind() -> Vec<PathBuf> {
    let list = || -> Vec<PathBuf> {
        let all = std::fs::read_dir(drafts()).into_iter().flatten().flatten();
        all.map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect()
    };
    LEFT.with(|l| std::mem::take(l.borrow_mut().get_or_insert_with(list)))
}

fn read_draft(p: &Path) -> Option<Draft> {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok())
}

impl TextEdit {
    pub fn new(cx: &mut Ctx, what: &str) -> TextEdit {
        thread_local!(static COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
        COUNT.set(COUNT.get() + 1);
        let prefs: Prefs = std::fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let mut t = TextEdit {
            ed: Editor::new("text", ""),
            path: None,
            enc: Encoding::Utf8,
            eol: "\r\n",
            seen: None,
            prefs: Prefs { size: if prefs.size.is_finite() { prefs.size.clamp(8.0, 96.0) } else { 14.0 }, ..prefs },
            finding: false,
            replacing: false,
            exact: false,
            found: Default::default(),
            draft: drafts().join(format!("{stamp}-{}.json", COUNT.get())),
            drafted: 0,
            due: None,
            close_after: false,
            active: true,
            counted: (u64::MAX, (0, 0)),
            done: false,
        };
        t.dress();
        // Whatever was not saved the last time comes back, each in a window of its own.
        let mut left = left_behind();
        let asked = what;
        let mut what = what.to_string();
        // That may well be the file that was asked for.
        let of = |l: &PathBuf| read_draft(l).is_some_and(|d| d.path.eq_ignore_ascii_case(&what));
        if let Some(i) = if what.is_empty() { (!left.is_empty()).then_some(0) } else { left.iter().position(of) } {
            what = format!("draft:{}", left.remove(i).display());
        }
        for l in left {
            cx.cmd(Cmd::Another(format!("draft:{}", l.display())));
            if !asked.is_empty() {
                // What was asked for stays in front of them.
                cx.cmd(Cmd::Another(asked.to_string()));
            }
        }
        if let Some(d) = what.strip_prefix("draft:") {
            t.take_up(Path::new(d));
        } else if !what.is_empty() {
            t.load(&what);
        }
        t
    }

    /// Put a choice of type into effect.
    fn dress(&mut self) {
        (self.ed.face, self.ed.size, self.ed.wrap) = (self.prefs.face, self.prefs.size, self.prefs.wrap);
    }

    fn take_up(&mut self, p: &Path) {
        let Some(d) = read_draft(p) else { return };
        self.ed.set(&d.text);
        self.ed.doc.mark_changed();
        self.enc = Encoding::ALL.get(d.encoding).map_or(Encoding::Utf8, |e| e.0);
        self.eol = if d.unix { "\n" } else { "\r\n" };
        if !d.path.is_empty() {
            self.seen = changed_at(&d.path);
            self.path = Some(d.path);
        }
        self.draft = p.to_path_buf();
    }

    fn load(&mut self, path: &str) -> Option<String> {
        let size = std::fs::metadata(path).map(|m| m.len());
        let name = file_name(path).to_string();
        let text = match size {
            Ok(n) if n > MOST => return self.failed(format!("“{name}” is too large to be opened as text.")),
            // A file that is to be made, as when asked for by name.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.path = Some(path.into());
                return None;
            }
            _ => std::fs::read(path),
        };
        match text {
            Ok(b) => {
                let (s, enc) = encoding::decode(&b, from_ansi);
                (self.eol, self.enc) = (encoding::line_end(&s), enc);
                self.ed.set(&s);
                (self.path, self.seen, self.drafted) = (Some(path.into()), changed_at(path), 0);
                shell::note_recent(path);
                None
            }
            Err(e) => self.failed(format!("“{name}” could not be opened: {e}")),
        }
    }

    fn failed(&self, s: String) -> Option<String> {
        crate::log!("textedit: {s}");
        Some(s)
    }

    fn name(&self) -> String {
        self.path.as_deref().map_or("Untitled".into(), |p| file_name(p).to_string())
    }

    fn tell(st: &mut State, title: &str, text: &str) {
        st.ask(Alert {
            about: TOLD,
            title: title.into(),
            text: text.into(),
            buttons: vec![("OK".into(), Tone::Main)],
            ..Default::default()
        });
    }

    /// Returns whether it is on disk now. If not, there is a question on screen.
    fn save(&mut self, cx: &mut Ctx, st: &mut State, anew: bool) -> bool {
        let Some(path) = self.path.clone().filter(|_| !anew) else {
            let dir = self.path.as_deref().and_then(parent).map(str::to_string);
            let docs = || folder::known(&windows::Win32::UI::Shell::FOLDERID_Documents).unwrap_or_default();
            cx.cmd(Cmd::Choose(dialogs::Ask {
                win: st.hwnd,
                about: cmd::SAVE_AS,
                save: true,
                name: self.path.as_deref().map_or("Untitled.txt".into(), |p| file_name(p).to_string()),
                dir: dir.unwrap_or_else(docs),
                kinds: vec![("Text".into(), "*.txt".into()), ("All files".into(), "*.*".into())],
                ..Default::default()
            }));
            return false;
        };
        let text = self.ed.doc.text(self.eol);
        let Some(b) = encoding::encode(&text, self.enc, to_ansi) else {
            Self::tell(
                st,
                "Some characters cannot be saved as ANSI",
                "Choose UTF-8 from the Format menu, which has room for all of them, and save again.",
            );
            return false;
        };
        // Written beside it first, so that a full disk or a power cut cannot leave half a file.
        let write = || -> std::io::Result<()> {
            let tmp = format!("{path}.~wapples");
            let there = Path::new(&path).exists();
            if there || std::fs::write(&tmp, &b).is_err() {
                // An existing file keeps its permissions and everything else about it.
                let _ = std::fs::remove_file(&tmp);
                return std::fs::write(&path, &b);
            }
            std::fs::rename(&tmp, &path)
        };
        match write() {
            Ok(()) => {
                self.ed.doc.mark_saved();
                self.seen = changed_at(&path);
                self.drop_draft();
                shell::note_recent(&path);
                true
            }
            Err(e) => {
                self.failed(format!("{path}: {e}"));
                Self::tell(st, &format!("“{}” could not be saved", self.name()), &format!("{e}"));
                false
            }
        }
    }

    // ---- Drafts ----

    fn drop_draft(&mut self) {
        let _ = std::fs::remove_file(&self.draft);
        (self.due, self.drafted) = (None, self.ed.doc.stamp);
    }

    fn keep_draft(&mut self) {
        self.due = None;
        if !self.ed.doc.changed() || self.drafted == self.ed.doc.stamp || self.ed.doc.is_empty() && self.path.is_none() {
            return;
        }
        let d = Draft {
            path: self.path.clone().unwrap_or_default(),
            text: self.ed.doc.text("\n"),
            encoding: Encoding::ALL.iter().position(|e| e.0 == self.enc).unwrap_or(0),
            unix: self.eol == "\n",
        };
        let _ = std::fs::create_dir_all(drafts());
        if serde_json::to_string(&d).is_ok_and(|s| std::fs::write(&self.draft, s).is_ok()) {
            self.drafted = self.ed.doc.stamp;
        }
    }

    // ---- Finding ----

    fn search(&mut self, st: &State, jump: bool) {
        let what = st.text(FIND).to_string();
        let want = (what, self.exact, self.ed.doc.stamp);
        if want != self.found {
            self.ed.marks = self.ed.doc.find_all(&want.0, self.exact);
            self.ed.mark = None;
            self.found = want;
            if jump && !self.ed.marks.is_empty() {
                // From where the caret was, rather than the one after it.
                let a = self.ed.doc.range().0;
                self.ed.doc.go(a, false);
                self.ed.next_mark(false);
            }
        }
    }

    fn open_find(&mut self, st: &mut State, replacing: bool) {
        let s = self.ed.doc.selection();
        (self.finding, self.replacing) = (true, replacing || self.replacing && self.finding);
        if !s.is_empty() && !s.contains('\n') && s.len() < 200 {
            st.set_text(FIND, &s);
        }
        st.take_focus(FIND);
        self.search(st, false);
    }

    fn close_find(&mut self, st: &mut State) {
        self.finding = false;
        self.ed.marks.clear();
        self.ed.mark = None;
        self.found = Default::default();
        st.focus = self.ed.id();
    }

    fn replace_one(&mut self, st: &State) {
        let (a, b) = self.ed.doc.range();
        if self.ed.marks.contains(&(a, b)) {
            self.ed.doc.insert(st.text(WITH));
            self.ed.touched();
        }
        self.search(st, false);
        self.ed.next_mark(false);
    }

    /// Returns its height.
    fn draw_find(&mut self, ui: &mut Ui) -> f32 {
        let th = ui.th;
        let h = if self.replacing { 78.0 } else { 42.0 };
        let r = rect(0.0, TOP, ui.w, h);
        ui.c.fill(r, if th.dark { hex(0x26272c) } else { hex(0xf5f6f8) });
        ui.c.fill(rect(0.0, r.bottom() - 1.0, ui.w, 1.0), th.line());
        let right = ui.w - 16.0;
        let done = ui.button_width("Done");
        if ui.button(rect(right - done, r.y + 7.0, done, 28.0), "Done", Tone::Plain) {
            self.close_find(ui.st);
        }
        let x = right - done - 70.0;
        ui.pill(rect(x, r.y + 7.0, 60.0, 28.0));
        if ui.tool(rect(x + 2.0, r.y + 7.0, 28.0, 28.0), Sym::Left, "Previous", false, !self.ed.marks.is_empty()).clicked {
            self.ed.next_mark(true);
        }
        if ui.tool(rect(x + 30.0, r.y + 7.0, 28.0, 28.0), Sym::Right, "Next", false, !self.ed.marks.is_empty()).clicked {
            self.ed.next_mark(false);
        }
        let n = self.ed.marks.len();
        let note = match (ui.st.text(FIND).is_empty(), n, self.ed.mark) {
            (true, ..) => String::new(),
            (_, 0, _) => "Not found".into(),
            (_, n, Some(i)) => format!("{} of {n}", i + 1),
            (_, n, None) => format!("{n} found"),
        };
        let note_w = 92.0;
        ui.text(&note, rect(x - note_w - 8.0, r.y + 7.0, note_w, 28.0), Style::new(12.0).right().tabular(), th.dim());
        let case = rect(x - note_w - 96.0, r.y + 7.0, 84.0, 28.0);
        if ui.tick(case, "Case", self.exact) {
            self.exact = !self.exact;
        }
        let e = ui.search(FIND, rect(16.0, r.y + 7.0, (case.x - 28.0).max(90.0), 28.0), "Find");
        let back = key_down(VK_SHIFT);
        self.search(ui.st, e.changed);
        if e.entered {
            self.ed.next_mark(back);
        }
        if self.replacing {
            let y = r.y + 42.0;
            let all = ui.button_width("Replace All");
            let one = ui.button_width("Replace");
            let some = !self.ed.marks.is_empty();
            if ui.button_if(rect(right - all, y, all, 28.0), "Replace All", Tone::Plain, some) {
                let (what, with) = (ui.st.text(FIND).to_string(), ui.st.text(WITH).to_string());
                self.ed.doc.replace_all(&what, self.exact, &with);
                self.ed.touched();
                ui.again();
            }
            if ui.button_if(rect(right - all - one - 8.0, y, one, 28.0), "Replace", Tone::Plain, some) {
                self.replace_one(ui.st);
                ui.again();
            }
            let w = (right - all - one - 36.0).max(90.0);
            let f = rect(16.0, y, w, 28.0);
            ui.c.fill_round(f, 14.0, th.fill());
            let e = ui.field(WITH, rect(f.x + 14.0, f.y, f.w - 28.0, f.h), "With", "Replace with", Style::new(13.0));
            if e.entered {
                self.replace_one(ui.st);
                ui.again();
            }
        }
        h
    }

    /// Something else may have written to the file while this was not looking.
    fn look_again(&mut self, st: &mut State) {
        let Some(p) = self.path.clone() else { return };
        let at = changed_at(&p);
        if at.is_none() || at == self.seen || st.asking() {
            return;
        }
        self.seen = at;
        if self.ed.doc.changed() {
            st.ask(Alert {
                about: ASK_CHANGED,
                title: format!("“{}” has been changed by another program", self.name()),
                text: "You have changes of your own that are not saved.".into(),
                buttons: vec![("Keep Mine".into(), Tone::Main), ("Load the Other".into(), Tone::Danger)],
                ..Default::default()
            });
        } else {
            let (caret, y) = (self.ed.doc.caret, st.rolled(self.ed.id()));
            self.load(&p);
            self.ed.doc.go(caret, false);
            st.roll_to(self.ed.id(), y);
        }
    }

    fn zoom(&mut self, size: f32) {
        self.prefs.size = size.clamp(8.0, 96.0);
        self.keep_prefs();
    }

    fn keep_prefs(&mut self) {
        self.dress();
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.prefs) {
            let _ = std::fs::write(prefs_path(), s);
        }
    }

    fn print(&mut self, st: &mut State) {
        // Printing is left to whatever Windows uses for plain text, which is given a copy.
        let p = std::env::temp_dir().join(format!("{}.txt", self.name().trim_end_matches(".txt")));
        let b = encoding::encode(&self.ed.doc.text("\r\n"), Encoding::Utf8Mark, to_ansi).unwrap_or_default();
        match std::fs::write(&p, b) {
            Ok(()) => shell::open(&p.to_string_lossy(), None, Some("print")),
            Err(e) => Self::tell(st, "It could not be printed", &e.to_string()),
        }
    }
}

impl App for TextEdit {
    fn spec(&self) -> Spec {
        Spec { bar: TOP, row: 24.0, ..Spec::sheet(760.0, 560.0).least(380, 220) }
    }

    fn title(&self) -> String {
        self.name()
    }

    fn about(&self) -> Option<&str> {
        self.path.as_deref()
    }

    fn told(&self, selected: bool) -> Option<String> {
        let d = &self.ed.doc;
        Some(if selected {
            if d.picked() {
                d.selection()
            } else {
                String::new()
            }
        } else {
            d.text("\n")
        })
    }

    fn view(&mut self, ui: &mut Ui) {
        if ui.st.active && !self.active {
            self.look_again(ui.st);
        }
        self.active = ui.st.active;
        match ui.answer(ASK_SAVE) {
            Some(0) => {
                self.close_after = true;
                if self.save(ui.cx, ui.st, false) {
                    self.done = true;
                }
            }
            Some(1) => {
                self.drop_draft();
                self.done = true;
            }
            _ => {}
        }
        if ui.answer(ASK_REVERT) == Some(0) || ui.answer(ASK_CHANGED) == Some(1) {
            if let Some(p) = self.path.clone() {
                self.load(&p);
                self.drop_draft();
            }
        }
        if self.done {
            ui.cx.cmd(Cmd::Shut);
        }
        if ui.st.focus == 0 && !ui.st.asking() {
            ui.st.focus = self.ed.id();
        }
        let th = ui.th;
        let changed = self.ed.doc.changed();
        let name = self.name();
        let (big, small) = (Style::new(13.0).semi(), Style::new(12.0));
        let note = if changed { "  Edited" } else { "" };
        let room = ui.w - ui.lights * 2.0 - 40.0;
        let (w, n) = (ui.width(&name, big).min(room), ui.width(note, small));
        let x = (ui.w - w - n) * 0.5;
        let fade = if ui.st.active { 1.0 } else { 0.5 };
        ui.text(&name, rect(x, 8.0, w + 1.0, 32.0), big, th.ink.alpha(fade));
        ui.text(note, rect(x + w, 8.5, n + 4.0, 32.0), small, th.ink.alpha(0.45 * fade));
        if ui.tool(rect(ui.w - 44.0, 9.0, 30.0, 30.0), Sym::Search, "Find", self.finding, true).clicked {
            if self.finding {
                self.close_find(ui.st);
            } else {
                self.open_find(ui.st, false);
            }
        }
        let mut top = TOP;
        if self.finding {
            top += self.draw_find(ui);
        }
        let foot = if self.prefs.status { 26.0 } else { 0.0 };
        self.ed.view(ui, rect(0.0, top, ui.w, ui.h - top - foot));
        if top == TOP && ui.st.rolled(self.ed.id()) > 1.0 {
            ui.c.fill(rect(0.0, TOP - 1.0, ui.w, 1.0), th.line());
        }
        if self.prefs.status {
            if self.counted.0 != self.ed.doc.stamp {
                self.counted = (self.ed.doc.stamp, self.ed.doc.count());
            }
            let c = self.ed.doc.caret;
            let col = self.ed.doc.line(c.line)[..c.at].chars().count();
            let (words, chars) = self.counted.1;
            let eol = if self.eol == "\n" { "LF" } else { "CRLF" };
            let y = ui.h - foot;
            ui.c.fill(rect(0.0, y, ui.w, 1.0), th.line());
            let st = Style::new(11.5).tabular();
            ui.text(&format!("Line {}, column {}", c.line + 1, col + 1), rect(22.0, y, 240.0, foot), st, th.dim());
            let right = format!("{words} words   {chars} characters   {}   {eol}", self.enc.name());
            ui.text(&right, rect(200.0, y, ui.w - 222.0, foot), st.right(), th.dim());
        }
        if self.drafted != self.ed.doc.stamp && changed && self.due.is_none() {
            self.due = Some(ui.cx.now + 1.5);
        }
        if self.due.is_some_and(|d| ui.cx.now >= d) {
            self.keep_draft();
        }
    }

    fn again(&self) -> Option<f64> {
        self.due.map(|d| (d - now()).max(0.0) + 0.01)
    }

    fn ending(&mut self) {
        self.keep_draft();
    }

    fn leave(&mut self, _: &mut Ctx, st: &mut State) -> bool {
        if self.done || !self.ed.doc.changed() || self.ed.doc.is_empty() && self.path.is_none() {
            self.drop_draft();
            return true;
        }
        let new = self.path.is_none();
        st.ask(Alert {
            about: ASK_SAVE,
            title: if new {
                "Do you want to keep this new document?".into()
            } else {
                format!("Do you want to save the changes to “{}”?", self.name())
            },
            text: "If you don’t, they will be gone for good.".into(),
            buttons: vec![
                (if new { "Save…" } else { "Save" }.into(), Tone::Main),
                (if new { "Delete" } else { "Don’t Save" }.into(), Tone::Danger),
                ("Cancel".into(), Tone::Plain),
            ],
            ..Default::default()
        });
        false
    }

    fn chosen(&mut self, cx: &mut Ctx, st: &mut State, about: u32, paths: Vec<String>) {
        match about {
            cmd::SAVE_AS => {
                self.path = paths.into_iter().next();
                if self.save(cx, st, false) && self.close_after {
                    self.done = true;
                }
                self.close_after = false;
            }
            _ => self.open_these(cx, st, paths),
        }
    }

    fn dropped(&mut self, cx: &mut Ctx, st: &mut State, files: Vec<String>) {
        self.open_these(cx, st, files);
    }

    fn menus(&self) -> Menus {
        let some = self.ed.doc.picked();
        let on_disk = self.path.is_some();
        let mut format = vec![
            line("&Monospaced", cmd::MONO).ticked(self.prefs.face == Face::Mono),
            line("&Sans Serif", cmd::PLAIN).ticked(self.prefs.face == Face::Plain),
            line("S&erif", cmd::SERIF).ticked(self.prefs.face == Face::Serif),
            gap(),
            line("&Bigger\tCtrl++", cmd::BIGGER),
            line("S&maller\tCtrl+-", cmd::SMALLER),
            line("&Usual Size\tCtrl+0", cmd::USUAL),
            gap(),
            line("&Wrap to Window", cmd::WRAP).ticked(self.prefs.wrap),
            gap(),
            line("Windows Line Endings (CRLF)", cmd::CRLF).ticked(self.eol != "\n"),
            line("Unix Line Endings (LF)", cmd::LF).ticked(self.eol == "\n"),
            gap(),
        ];
        for (i, (e, n)) in Encoding::ALL.iter().enumerate() {
            format.push(line(n, cmd::ENCODING + i as u32).ticked(self.enc == *e));
        }
        vec![
            (
                "&File",
                vec![
                    line("&New\tCtrl+N", cmd::NEW),
                    line("&Open…\tCtrl+O", cmd::OPEN),
                    gap(),
                    line("&Close\tCtrl+W", cmd::CLOSE),
                    line("&Save\tCtrl+S", cmd::SAVE),
                    line("Save &As…\tCtrl+Shift+S", cmd::SAVE_AS),
                    line("&Revert to Saved", cmd::REVERT).when(on_disk && self.ed.doc.changed()),
                    line("Show in &Finder", cmd::SHOW).when(on_disk),
                    gap(),
                    line("&Print…\tCtrl+P", cmd::PRINT),
                ],
            ),
            (
                "&Edit",
                vec![
                    line("&Undo\tCtrl+Z", cmd::UNDO).when(self.ed.doc.can_undo()),
                    line("&Redo\tCtrl+Y", cmd::REDO).when(self.ed.doc.can_redo()),
                    gap(),
                    line("Cu&t\tCtrl+X", cmd::CUT).when(some),
                    line("&Copy\tCtrl+C", cmd::COPY).when(some),
                    line("&Paste\tCtrl+V", cmd::PASTE),
                    line("&Delete", cmd::DELETE).when(some),
                    line("Select &All\tCtrl+A", cmd::ALL),
                    gap(),
                    line("&Find…\tCtrl+F", cmd::FIND),
                    line("Find &Next\tF3", cmd::NEXT),
                    line("Find Pre&vious\tShift+F3", cmd::BACK),
                    line("Find and R&eplace…\tCtrl+H", cmd::REPLACE),
                    gap(),
                    line("Insert Date and Ti&me\tF5", cmd::DATE),
                ],
            ),
            ("F&ormat", format),
            ("&View", vec![line("Show &Status", cmd::STATUS).ticked(self.prefs.status)]),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::NEW => cx.cmd(Cmd::Another(String::new())),
            cmd::OPEN => cx.cmd(Cmd::Choose(dialogs::Ask {
                win: st.hwnd,
                about: cmd::OPEN,
                dir: self.path.as_deref().and_then(parent).unwrap_or_default().to_string(),
                kinds: vec![("All files".into(), "*.*".into()), ("Text".into(), "*.txt;*.md;*.log;*.ini;*.csv;*.json;*.xml".into())],
                ..Default::default()
            })),
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::SAVE => drop(self.save(cx, st, false)),
            cmd::SAVE_AS => drop(self.save(cx, st, true)),
            cmd::REVERT => st.ask(Alert {
                about: ASK_REVERT,
                title: format!("Go back to the saved version of “{}”?", self.name()),
                text: "Your changes since then will be gone.".into(),
                buttons: vec![("Revert".into(), Tone::Danger), ("Cancel".into(), Tone::Plain)],
                ..Default::default()
            }),
            cmd::SHOW => cx.cmd(Cmd::Reveal(self.path.clone().unwrap_or_default())),
            cmd::PRINT => self.print(st),
            cmd::UNDO => self.ed.run(Act::Undo, st.hwnd),
            cmd::REDO => self.ed.run(Act::Redo, st.hwnd),
            cmd::CUT => self.ed.run(Act::Cut, st.hwnd),
            cmd::COPY => self.ed.run(Act::Copy, st.hwnd),
            cmd::PASTE => self.ed.run(Act::Paste, st.hwnd),
            cmd::DELETE => self.ed.run(Act::Delete, st.hwnd),
            cmd::ALL => self.ed.run(Act::All, st.hwnd),
            cmd::FIND => self.open_find(st, false),
            cmd::REPLACE => self.open_find(st, true),
            cmd::NEXT | cmd::BACK if !self.finding => self.open_find(st, false),
            cmd::NEXT | cmd::BACK => self.ed.next_mark(n == cmd::BACK),
            cmd::DATE => {
                let t = clock::local();
                let s = format!("{} {}", clock::time(&t, false), clock::short_date(&t));
                self.ed.doc.insert(&s);
                self.ed.touched();
            }
            cmd::MONO | cmd::PLAIN | cmd::SERIF => {
                self.prefs.face = [Face::Mono, Face::Plain, Face::Serif][(n - cmd::MONO) as usize];
                self.keep_prefs();
            }
            cmd::BIGGER => self.zoom((self.prefs.size * 1.15).round().max(self.prefs.size + 1.0)),
            cmd::SMALLER => self.zoom((self.prefs.size / 1.15).round().min(self.prefs.size - 1.0)),
            cmd::USUAL => self.zoom(14.0),
            cmd::WRAP => {
                self.prefs.wrap = !self.prefs.wrap;
                self.keep_prefs();
            }
            cmd::STATUS => {
                self.prefs.status = !self.prefs.status;
                self.keep_prefs();
            }
            cmd::CRLF | cmd::LF => {
                let to = if n == cmd::LF { "\n" } else { "\r\n" };
                if to != self.eol {
                    self.eol = to;
                    self.ed.doc.mark_changed();
                }
            }
            n if n >= cmd::ENCODING => {
                let to = Encoding::ALL.get((n - cmd::ENCODING) as usize).map_or(self.enc, |e| e.0);
                if to != self.enc {
                    self.enc = to;
                    self.ed.doc.mark_changed();
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        if vk == VK_ESCAPE.0 as u32 && self.finding {
            self.close_find(st);
            return true;
        }
        st.focus == self.ed.id() && self.ed.key(&cx.gpu, vk)
    }

    fn typed(&mut self, _: &mut Ctx, st: &mut State, c: char) -> bool {
        if st.focus != self.ed.id() {
            return false;
        }
        self.ed.typed(c);
        true
    }
}

impl TextEdit {
    fn open_these(&mut self, cx: &mut Ctx, st: &mut State, paths: Vec<String>) {
        let mut it = paths.into_iter();
        // A window with nothing in it makes way.
        if self.path.is_none() && self.ed.doc.is_empty() {
            if let Some(e) = it.next().and_then(|p| self.load(&p)) {
                Self::tell(st, "It could not be opened", &e);
            }
        }
        it.for_each(|p| cx.cmd(Cmd::Another(p)));
    }
}
