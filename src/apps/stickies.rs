//! Stickies, in place of Sticky Notes. They save themselves.

use super::*;
use crate::geom::*;
use crate::gfx::Sym;
use crate::ui::editor::{Act, Editor, Face};
use crate::ui::kit::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
struct Note {
    id: u64,
    text: String,
    color: usize,
    size: f32,
    /// Stays above all other windows.
    floats: bool,
    /// Left, top, right and bottom, in pixels.
    at: Option<(i32, i32, i32, i32)>,
}

impl Default for Note {
    fn default() -> Self {
        Note { id: 0, text: String::new(), color: 0, size: 14.0, floats: false, at: None }
    }
}

const COLORS: [(&str, u32); 6] =
    [("Yellow", 0xfdf3a0), ("Blue", 0xbfe3fb), ("Green", 0xc4f0b8), ("Pink", 0xfbc9d6), ("Purple", 0xd9cdfb), ("Gray", 0xe6e7ea)];

fn path() -> PathBuf {
    config_dir().join("stickies.json")
}

fn load() -> Vec<Note> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Put one note, or the lack of it, into the file with the others.
fn store(n: &Note, gone: bool) {
    let mut all = load();
    match all.iter().position(|o| o.id == n.id) {
        Some(i) if gone => drop(all.remove(i)),
        Some(i) => all[i] = n.clone(),
        None if gone => return,
        None => all.push(n.clone()),
    }
    // Written beside it first, so that a power cut never leaves half a file.
    let tmp = path().with_extension("tmp");
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir())?;
        std::fs::write(&tmp, serde_json::to_string_pretty(&all)?)?;
        std::fs::rename(&tmp, path())
    };
    if let Err(e) = write() {
        crate::log!("stickies: {e}");
    }
}

pub struct Sticky {
    n: Note,
    ed: Editor,
    key: String,
    /// When to save, and the state of the text that was saved last.
    due: Option<f64>,
    saved: u64,
    floats: bool,
    gone: bool,
}

const ASK: u32 = 1;

mod cmd {
    pub const NEW: u32 = 1;
    pub const DELETE: u32 = 2;
    pub const UNDO: u32 = 10;
    pub const REDO: u32 = 11;
    pub const CUT: u32 = 12;
    pub const COPY: u32 = 13;
    pub const PASTE: u32 = 14;
    pub const ALL: u32 = 15;
    pub const BIGGER: u32 = 20;
    pub const SMALLER: u32 = 21;
    pub const USUAL: u32 = 22;
    pub const FLOAT: u32 = 23;
    /// One for each color from here on.
    pub const COLOR: u32 = 30;
}

impl Sticky {
    pub fn new(cx: &mut Ctx, what: &str) -> Sticky {
        thread_local!(static ID: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
        let all = load();
        let fresh = || {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
            // Two made in the same moment are still two.
            ID.set(ID.get().max(t).max(all.iter().map(|n| n.id + 1).max().unwrap_or(0)) + 1);
            ID.get()
        };
        let n = match what.split_once(':') {
            Some(("note", id)) => all.iter().find(|n| id.parse() == Ok(n.id)).cloned(),
            Some(("text", t)) => {
                let n = Note { id: fresh(), text: crate::logic::text::unhex(t).unwrap_or_default(), ..Default::default() };
                store(&n, n.text.is_empty());
                Some(n)
            }
            Some(("color", c)) => Some(Note { id: fresh(), color: c.parse().unwrap_or(0), ..Default::default() }),
            _ => {
                // All of them at once, each in a window of its own.
                all.iter().skip(1).for_each(|n| cx.cmd(Cmd::Another(format!("note:{}", n.id))));
                all.first().cloned()
            }
        };
        let n = n.unwrap_or_else(|| Note { id: fresh(), ..Default::default() });
        let mut ed = Editor::new("note", &n.text);
        (ed.face, ed.size, ed.pad) = (Face::Plain, n.size.clamp(9.0, 48.0), (16.0, 6.0));
        Sticky { key: format!("note:{}", n.id), saved: ed.doc.stamp, ed, n, due: None, floats: false, gone: false }
    }

    fn save(&mut self) {
        self.due = None;
        self.saved = self.ed.doc.stamp;
        self.n.text = self.ed.doc.text("\n");
        store(&self.n, self.gone || self.n.text.is_empty());
    }

    fn soon(&mut self) {
        self.due = Some(now() + 0.8);
    }

    fn size(&mut self, to: f32) {
        (self.n.size, self.ed.size) = (to.clamp(9.0, 48.0), to.clamp(9.0, 48.0));
        self.soon();
    }
}

impl App for Sticky {
    fn spec(&self) -> Spec {
        let c = COLORS[self.n.color.min(COLORS.len() - 1)].1;
        Spec { look: Look::Tinted(c), bar: 34.0, row: 17.0, ..Spec::sheet(260.0, 240.0).least(150, 90) }
    }

    fn title(&self) -> String {
        let first = self.ed.doc.lines().iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("Note");
        first.chars().take(40).collect()
    }

    fn about(&self) -> Option<&str> {
        Some(&self.key)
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

    fn placed(&self) -> Option<IRect> {
        self.n.at.map(|a| irect(a.0, a.1, a.2, a.3)).filter(|r| r.w() > 40 && r.h() > 40)
    }

    fn moved(&mut self, r: IRect) {
        let at = Some((r.l, r.t, r.r, r.b));
        if self.n.at != at {
            self.n.at = at;
            self.soon();
        }
    }

    fn view(&mut self, ui: &mut Ui) {
        if ui.answer(ASK) == Some(0) {
            self.gone = true;
            self.save();
            ui.cx.cmd(Cmd::Shut);
        }
        if ui.st.focus == 0 && !ui.st.asking() {
            ui.st.focus = self.ed.id();
        }
        if self.floats != self.n.floats {
            self.floats = self.n.floats;
            float(ui.st.hwnd, self.floats);
        }
        // Writing on paper of this color is the same by day and by night.
        ui.th.accent = ui.th.paper.mix(Color::BLACK, 0.55);
        if ui.tool(rect(ui.w - 34.0, 5.0, 24.0, 24.0), Sym::Plus, "New Note", false, true).clicked {
            ui.cx.cmd(Cmd::Another(format!("color:{}", self.n.color)));
        }
        self.ed.view(ui, rect(0.0, 34.0, ui.w, ui.h - 40.0));
        if self.ed.doc.stamp != self.saved && self.due.is_none() {
            self.soon();
        }
        if self.due.is_some_and(|d| ui.cx.now >= d) && !self.gone {
            self.save();
        }
    }

    fn again(&self) -> Option<f64> {
        self.due.map(|d| (d - now()).max(0.0) + 0.01)
    }

    fn ending(&mut self) {
        self.save();
    }

    fn parked(&mut self) -> bool {
        self.save();
        true
    }

    /// Closing a note is throwing it away.
    fn leave(&mut self, _: &mut Ctx, st: &mut State) -> bool {
        if self.gone || self.ed.doc.is_empty() {
            self.gone = true;
            self.save();
            return true;
        }
        st.ask(Alert {
            about: ASK,
            title: "Delete this note?".into(),
            text: "All notes stay when you quit Stickies.".into(),
            buttons: vec![("Delete".into(), Tone::Danger), ("Cancel".into(), Tone::Plain)],
            ..Default::default()
        });
        false
    }

    fn menus(&self) -> Menus {
        let some = self.ed.doc.picked();
        let colors = COLORS
            .iter()
            .enumerate()
            .map(|(i, c)| line(&format!("{}\tCtrl+{}", c.0, i + 1), cmd::COLOR + i as u32).ticked(self.n.color == i));
        vec![
            ("&File", vec![line("&New Note\tCtrl+N", cmd::NEW), line("&Delete Note…\tCtrl+W", cmd::DELETE)]),
            (
                "&Edit",
                vec![
                    line("&Undo\tCtrl+Z", cmd::UNDO).when(self.ed.doc.can_undo()),
                    line("&Redo\tCtrl+Y", cmd::REDO).when(self.ed.doc.can_redo()),
                    gap(),
                    line("Cu&t\tCtrl+X", cmd::CUT).when(some),
                    line("&Copy\tCtrl+C", cmd::COPY).when(some),
                    line("&Paste\tCtrl+V", cmd::PASTE),
                    line("Select &All\tCtrl+A", cmd::ALL),
                ],
            ),
            (
                "F&ont",
                vec![line("&Bigger\tCtrl++", cmd::BIGGER), line("&Smaller\tCtrl+-", cmd::SMALLER), line("&Usual Size\tCtrl+0", cmd::USUAL)],
            ),
            ("&Color", colors.collect()),
            ("&Window", vec![line("&Float on Top", cmd::FLOAT).ticked(self.n.floats)]),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::NEW => cx.cmd(Cmd::Another(format!("color:{}", self.n.color))),
            cmd::DELETE => cx.cmd(Cmd::Shut),
            cmd::UNDO => self.ed.run(Act::Undo, st.hwnd),
            cmd::REDO => self.ed.run(Act::Redo, st.hwnd),
            cmd::CUT => self.ed.run(Act::Cut, st.hwnd),
            cmd::COPY => self.ed.run(Act::Copy, st.hwnd),
            cmd::PASTE => self.ed.run(Act::Paste, st.hwnd),
            cmd::ALL => self.ed.run(Act::All, st.hwnd),
            cmd::BIGGER => self.size(self.n.size + 2.0),
            cmd::SMALLER => self.size(self.n.size - 2.0),
            cmd::USUAL => self.size(14.0),
            cmd::FLOAT => {
                self.n.floats = !self.n.floats;
                self.soon();
            }
            n if n >= cmd::COLOR => {
                self.n.color = (n - cmd::COLOR) as usize;
                self.soon();
            }
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        vk != VK_ESCAPE.0 as u32 && st.focus == self.ed.id() && self.ed.key(&cx.gpu, vk)
    }

    fn typed(&mut self, _: &mut Ctx, _: &mut State, c: char) -> bool {
        self.ed.typed(c);
        true
    }
}

/// Keep a window above all others, or let it go.
pub fn float(h: isize, on: bool) {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        let _ = SetWindowPos(hw(h), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
