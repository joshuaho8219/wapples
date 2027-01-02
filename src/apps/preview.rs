//! Preview, for pictures and PDF files, in place of Photos.

use super::*;
use crate::geom::*;
use crate::gfx::photo::{self, Format, Photo};
use crate::gfx::surface::Surface;
use crate::gfx::*;
use crate::logic::edits::*;
use crate::logic::files::{ending, file_name, natural, parent};
use crate::logic::pixels::Pixels;
use crate::sys::ocr::{self, Word};
use crate::sys::pdf::{self, Pdf, Told};
use crate::ui::kit::*;
use crate::ui::menu::Item;
use crate::ui::pics::Pics;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What other programs call the kinds of pictures that Windows can show.
pub const PICTURES: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "ico", "jxr", "wdp", "dng",
    "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf",
];

pub fn takes(path: &str) -> bool {
    let e = ending(path);
    e == "pdf" || PICTURES.contains(&e.as_str())
}

struct Picture {
    frames: Vec<(ID2D1Bitmap1, u32)>,
    /// Kept to read the words in it.
    px: Option<Pixels>,
    size: (f32, f32),
    full: (u32, u32),
    frame: usize,
    next: f64,
    edits: Edits,
    words: Option<Vec<Word>>,
}

struct Book {
    pdf: Pdf,
    pages: Vec<(f32, f32)>,
    /// How each page looks, and how many pixels wide it was asked for.
    drawn: HashMap<u32, (ID2D1Bitmap1, u32)>,
    asked: HashMap<u32, u32>,
    small: HashMap<u32, ID2D1Bitmap1>,
    locked: bool,
}

enum Shown {
    Nothing,
    Loading,
    Picture(Box<Picture>),
    Book(Box<Book>),
    Broken(String),
}

enum News {
    Photo(u32, std::result::Result<Photo, String>),
    Words(u32, Vec<Word>),
    Facts(u32, Vec<(String, String)>),
    Saved(std::result::Result<String, String>),
}

/// What the pointer does on the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hand {
    Move,
    Words,
    Crop,
    Draw(Tool),
}

pub struct Preview {
    path: String,
    shown: Shown,
    /// Counts what was opened, so that answers about something else can be told.
    turn: u32,
    near: Vec<String>,
    at: usize,
    /// Pixels of the picture for each pixel of the screen, or nothing to fit the window.
    zoom: Option<f32>,
    /// The point of the picture, or of all the pages, that is in the middle.
    mid: (f32, f32),
    grip: Option<((f32, f32), (f32, f32))>,
    hand: Hand,
    sides: bool,
    info: bool,
    facts: Option<Vec<(String, String)>>,
    /// A part of the picture, from one corner to the other.
    part: Option<((f32, f32), (f32, f32))>,
    stroke: Vec<(f32, f32)>,
    color: u32,
    width: f32,
    pics: Pics,
    tx: Sender<News>,
    rx: Receiver<News>,
    core: isize,
    after_save: bool,
    sizing: bool,
    slides: Option<f64>,
    view: Rect,
}

const TOP: f32 = 52.0;
const SIDE: f32 = 150.0;
const MOST: u32 = 16384;
const COLORS: [u32; 7] = [0xf04438, 0xf08a2e, 0xf7c52b, 0x35b556, 0x3b82f6, 0x17181c, 0xffffff];

const ASK_SAVE: u32 = 1;
const ASK_PASSWORD: u32 = 2;
const TOLD: u32 = 9;
const PASSWORD: Id = tag("document password");
const WIDE: Id = tag("new width");
const HIGH: Id = tag("new height");

mod cmd {
    pub const OPEN: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const SAVE: u32 = 3;
    pub const EXPORT: u32 = 4;
    pub const SHOW: u32 = 5;
    pub const PRINT: u32 = 6;
    pub const TRASH: u32 = 7;
    pub const WALLPAPER: u32 = 8;
    pub const OPEN_WITH: u32 = 9;
    pub const UNDO: u32 = 10;
    pub const REDO: u32 = 11;
    pub const COPY: u32 = 12;
    pub const WORDS: u32 = 13;
    pub const ALL_WORDS: u32 = 14;
    pub const LEFT: u32 = 20;
    pub const RIGHT: u32 = 21;
    pub const FLIP: u32 = 22;
    pub const SELECT: u32 = 23;
    pub const CROP: u32 = 24;
    pub const SIZE: u32 = 25;
    pub const MARKUP: u32 = 26;
    pub const INFO: u32 = 27;
    pub const FIT: u32 = 30;
    pub const ACTUAL: u32 = 31;
    pub const IN: u32 = 32;
    pub const OUT: u32 = 33;
    pub const SIDES: u32 = 34;
    pub const FULL: u32 = 35;
    pub const SLIDES: u32 = 36;
    pub const NEXT: u32 = 40;
    pub const BACK: u32 = 41;
}

impl Preview {
    pub fn new(cx: &mut Ctx, what: &str) -> Preview {
        let (tx, rx) = channel();
        let core = id(cx.core);
        let mut p = Preview {
            path: String::new(),
            shown: Shown::Nothing,
            turn: 0,
            near: vec![],
            at: 0,
            zoom: None,
            mid: (0.0, 0.0),
            grip: None,
            hand: Hand::Move,
            sides: false,
            info: false,
            facts: None,
            part: None,
            stroke: vec![],
            color: COLORS[0],
            width: 1.0,
            pics: Pics::new(core, true),
            tx,
            rx,
            core,
            after_save: false,
            sizing: false,
            slides: None,
            view: Rect::default(),
        };
        if !what.is_empty() {
            p.open(what);
        }
        p
    }

    fn open(&mut self, path: &str) {
        self.turn += 1;
        self.path = path.into();
        (self.zoom, self.part, self.info, self.after_save) = (None, None, self.info, false);
        self.hand = Hand::Move;
        self.stroke.clear();
        self.facts = None;
        shell::note_recent(path);
        if ending(path) == "pdf" {
            self.sides = true;
            self.mid = (0.0, 0.0);
            self.zoom = None;
            self.shown = Shown::Book(Box::new(Book {
                pdf: Pdf::open(path, self.core),
                pages: vec![],
                drawn: HashMap::new(),
                asked: HashMap::new(),
                small: HashMap::new(),
                locked: false,
            }));
        } else {
            self.shown = Shown::Loading;
            let (tx, core, p, turn) = (self.tx.clone(), self.core, path.to_string(), self.turn);
            std::thread::spawn(move || {
                com();
                let r = photo::load(Path::new(&p), MOST).map_err(|e| e.message());
                let _ = tx.send(News::Photo(turn, r));
                core::wake(core);
            });
        }
        if self.info {
            self.ask_facts();
        }
        // The others in the same folder, to go on to.
        if !self.near.iter().any(|n| n.eq_ignore_ascii_case(path)) {
            let dir = parent(path).unwrap_or_default().to_string();
            self.near = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| f.path().to_string_lossy().into_owned())
                .filter(|f| PICTURES.contains(&ending(f).as_str()))
                .collect();
            self.near.sort_by(|a, b| natural(file_name(a), file_name(b)));
        }
        self.at = self.near.iter().position(|n| n.eq_ignore_ascii_case(path)).unwrap_or(0);
    }

    fn ask_facts(&self) {
        let (tx, core, p, turn) = (self.tx.clone(), self.core, self.path.clone(), self.turn);
        std::thread::spawn(move || {
            com();
            let _ = tx.send(News::Facts(turn, shell::facts(&p)));
            core::wake(core);
        });
    }

    fn step(&mut self, st: &mut State, by: isize) {
        if let Shown::Book(b) = &self.shown {
            // A page at a time.
            let n = self.page().saturating_add_signed(by).min(b.pages.len().saturating_sub(1));
            return self.to_page(n);
        }
        if self.near.len() < 2 {
            return;
        }
        if self.changed() {
            return self.ask_save(st);
        }
        let n = self.near.len() as isize;
        let p = self.near[(self.at as isize + by).rem_euclid(n) as usize].clone();
        self.open(&p);
    }

    fn picture(&mut self) -> Option<&mut Picture> {
        match &mut self.shown {
            Shown::Picture(p) => Some(p),
            _ => None,
        }
    }

    fn changed(&self) -> bool {
        matches!(&self.shown, Shown::Picture(p) if p.edits.changed())
    }

    fn edit(&mut self, op: Op) {
        if let Some(p) = self.picture() {
            p.edits.push(op);
            p.words = None;
        }
        self.part = None;
    }

    // ---- Where things are ----

    /// The picture as it is now: how large, and where it is on screen.
    fn place(&self, scale: f32) -> Option<(Layout, f32, (f32, f32))> {
        let Shown::Picture(p) = &self.shown else { return None };
        let l = p.edits.layout(p.size);
        let v = self.view;
        let one = 1.0 / scale;
        let fit = (v.w / l.size.0).min(v.h / l.size.1).min(one);
        let z = self.zoom.map_or(fit, |z| z * one);
        // Where there is room, it stands in the middle.
        let at = |mid: f32, size: f32, from: f32, room: f32| {
            if size * z <= room {
                from + (room - size * z) * 0.5
            } else {
                (from + room * 0.5 - mid * z).clamp(from + room - size * z, from)
            }
        };
        let o = (at(self.mid.0, l.size.0, v.x, v.w), at(self.mid.1, l.size.1, v.y, v.h));
        Some((l, z, o))
    }

    /// Set the size in which it is shown, with the point under the pointer staying where it is.
    fn zoom_by(&mut self, scale: f32, by: f32, at: Option<(f32, f32)>) {
        if let Shown::Book(_) = self.shown {
            let old = self.zoom.unwrap_or(1.0);
            self.zoom = Some((old * by).clamp(0.2, 6.0));
            self.mid.1 *= self.zoom.unwrap_or(1.0) / old;
            return;
        }
        let Some((l, z, o)) = self.place(scale) else { return };
        let at = at.unwrap_or((self.view.cx(), self.view.cy()));
        let p = ((at.0 - o.0) / z, (at.1 - o.1) / z);
        let to = (z * scale * by).clamp(0.02, 40.0);
        // It is easy to come past the real size, and hard to hit otherwise.
        let real = (z * scale - 1.0) * (to - 1.0) < 0.0;
        let to = if real { 1.0 } else { to };
        self.zoom = Some(to);
        let z = to / scale;
        self.mid = (p.0 - (at.0 - self.view.cx()) / z, p.1 - (at.1 - self.view.cy()) / z);
        self.mid = (self.mid.0.clamp(0.0, l.size.0), self.mid.1.clamp(0.0, l.size.1));
    }

    // ---- Pages ----

    /// Each page's place in all of them, at the present size.
    fn leaves(&self) -> Vec<Rect> {
        let Shown::Book(b) = &self.shown else { return vec![] };
        let widest = b.pages.iter().map(|p| p.0).fold(1.0, f32::max);
        // A third larger than on paper is what reads well on a screen.
        let fit = ((self.view.w - 48.0) / widest).min(1.5);
        let k = fit * self.zoom.unwrap_or(1.0);
        let mut y = 16.0;
        b.pages
            .iter()
            .map(|p| {
                let r = rect(-p.0 * k * 0.5, y, p.0 * k, p.1 * k);
                y += r.h + 16.0;
                r
            })
            .collect()
    }

    fn page(&self) -> usize {
        let mid = self.mid.1 + self.view.h * 0.4;
        self.leaves().iter().position(|r| mid < r.bottom() + 8.0).unwrap_or(0)
    }

    fn to_page(&mut self, n: usize) {
        if let Some(r) = self.leaves().get(n) {
            self.mid.1 = r.y - 16.0;
        }
    }

    // ---- Saving ----

    /// The picture with everything done to it, in its own size.
    fn result(&self, gpu: &Gpu) -> Option<Pixels> {
        let Shown::Picture(p) = &self.shown else { return None };
        let l = p.edits.layout(p.size);
        let (w, h) = ((l.size.0.round() as u32).clamp(1, MOST), (l.size.1.round() as u32).clamp(1, MOST));
        let s = Surface::offscreen(gpu, w, h, 1.0).ok()?;
        s.clear(gpu);
        let c = s.canvas(gpu);
        c.picture(&p.frames[p.frame].0, &l.base.0);
        for (m, a) in &l.marks {
            draw_mark(&c, m, a);
        }
        c.end().ok()?;
        Some(Pixels { w, h, data: s.read(gpu).ok()? })
    }

    fn save_to(&mut self, cx: &Ctx, path: String) {
        let (Some(px), Some(f)) = (self.result(&cx.gpu), Format::of(&path)) else { return };
        let (tx, core) = (self.tx.clone(), self.core);
        if path.eq_ignore_ascii_case(&self.path) {
            if let Some(p) = self.picture() {
                p.edits.mark_saved();
            }
        }
        std::thread::spawn(move || {
            com();
            // Beside it first, so that a full disk does not cost the picture that was there.
            let tmp = format!("{path}.~wapples");
            let r = photo::save(Path::new(&tmp), &px, f).map_err(|e| e.message());
            let r = r.and_then(|_| std::fs::rename(&tmp, &path).map_err(|e| e.to_string()));
            if r.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            let _ = tx.send(News::Saved(r.map(|_| path)));
            core::wake(core);
        });
    }

    fn save(&mut self, cx: &mut Ctx, st: &mut State) {
        // Neither a film nor a picture too large to be held here would be the same again.
        let less = matches!(&self.shown, Shown::Picture(p) if p.frames.len() > 1 || (p.full.0 as f32, p.full.1 as f32) != p.size);
        if Format::of(&self.path).is_some() && !less {
            self.save_to(cx, self.path.clone());
        } else {
            self.export(cx, st);
        }
    }

    fn export(&mut self, cx: &mut Ctx, st: &mut State) {
        if !matches!(self.shown, Shown::Picture(_)) {
            return;
        }
        let name = file_name(&self.path);
        let stem = name.rsplit_once('.').map_or(name, |n| n.0);
        let same = Format::of(&self.path) == Some(Format::Jpeg);
        let mut kinds = vec![("PNG".to_string(), "*.png".to_string()), ("JPEG".into(), "*.jpg;*.jpeg".into())];
        if same {
            kinds.swap(0, 1);
        }
        kinds.extend([("TIFF".into(), "*.tif;*.tiff".into()), ("BMP".into(), "*.bmp".into())]);
        cx.cmd(Cmd::Choose(dialogs::Ask {
            win: st.hwnd,
            about: cmd::EXPORT,
            save: true,
            name: format!("{stem}.{}", if same { "jpg" } else { "png" }),
            dir: parent(&self.path).unwrap_or_default().into(),
            kinds,
            ..Default::default()
        }));
    }

    fn ask_save(&mut self, st: &mut State) {
        st.ask(Alert {
            about: ASK_SAVE,
            title: format!("Do you want to save the changes to “{}”?", file_name(&self.path)),
            text: "If you don’t, they will be gone for good.".into(),
            buttons: vec![("Save".into(), Tone::Main), ("Don’t Save".into(), Tone::Danger), ("Cancel".into(), Tone::Plain)],
            ..Default::default()
        });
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

    // ---- Words ----

    /// Have the words in the picture read, if they have not been.
    fn read_words(&mut self, gpu: &Gpu) {
        let (tx, core, turn) = (self.tx.clone(), self.core, self.turn);
        let plain = matches!(&self.shown, Shown::Picture(p) if p.edits.is_empty());
        let px = if plain { self.picture().and_then(|p| p.px.clone()) } else { self.result(gpu) };
        let Some(px) = px.filter(|_| self.picture().is_some_and(|p| p.words.is_none())) else { return };
        std::thread::spawn(move || {
            com();
            let w = ocr::read(&px).unwrap_or_else(|e| {
                crate::log!("reading words: {e}");
                vec![]
            });
            let _ = tx.send(News::Words(turn, w));
            core::wake(core);
        });
    }

    /// Those between two points, in the order in which they are read.
    fn between(words: &[Word], a: (f32, f32), b: (f32, f32)) -> Vec<&Word> {
        let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let box_ = rect(a.0.min(b.0), a.1, (a.0 - b.0).abs(), b.1 - a.1);
        let line = |p: (f32, f32)| {
            let near = |w: &&Word| ((w.r.cy() - p.1).abs() * 1000.0) as i64;
            words.iter().min_by_key(near).map_or(0, |w| w.line)
        };
        let (first, last) = (line(a), line(b));
        words
            .iter()
            .filter(|w| match (w.line, first == last) {
                (l, true) => l == first && w.r.right() > box_.x && w.r.x < box_.right(),
                (l, _) if l == first => w.r.right() > a.0,
                (l, _) if l == last => w.r.x < b.0,
                (l, _) => l > first && l < last,
            })
            .collect()
    }

    fn picked_words(&self) -> Option<String> {
        let Shown::Picture(p) = &self.shown else { return None };
        let (a, b) = self.part.filter(|_| self.hand == Hand::Words)?;
        let w = Self::between(p.words.as_ref()?, a, b);
        (!w.is_empty()).then(|| written(&w))
    }

    fn copy(&mut self, cx: &Ctx, st: &mut State) {
        if let Some(s) = self.picked_words() {
            return crate::ui::field::copy(hw(st.hwnd), &s);
        }
        // Only the part that is picked, if there is one.
        let Some(px) = self.result(&cx.gpu) else { return };
        let px = match self.part.filter(|_| self.hand == Hand::Crop).map(|p| span(p.0, p.1)) {
            Some(r) if r.w >= 1.0 && r.h >= 1.0 => px.crop(r.x as i32, r.y as i32, r.w as u32, r.h as u32),
            _ => px,
        };
        if !crate::sys::clip::copy(st.hwnd, &px) {
            Self::tell(st, "It could not be copied", "Another program keeps the clipboard to itself. Try again in a moment.");
        }
    }

    // ---- Drawing ----

    fn head(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let pic = matches!(self.shown, Shown::Picture(_));
        let book = matches!(self.shown, Shown::Book(_));
        let mut x = ui.lights;
        if ui.tool(rect(x, 11.0, 32.0, 30.0), Sym::Sidebar, "Sidebar", self.sides, pic || book).clicked {
            self.sides = !self.sides;
        }
        x += 40.0;
        // From the right: what can be done.
        let mut r = ui.w - 14.0;
        let mut tool = |ui: &mut Ui, s: Sym, name: &str, on: bool, able: bool| {
            r -= 34.0;
            ui.tool(rect(r, 11.0, 32.0, 30.0), s, name, on, able).clicked
        };
        let marking = matches!(self.hand, Hand::Draw(_) | Hand::Crop);
        let info = tool(ui, Sym::Info, "Info", self.info, pic || book);
        let markup = tool(ui, Sym::Pen, "Markup", marking, pic);
        let words = tool(ui, Sym::Words, "Text in the Picture", self.hand == Hand::Words, pic);
        let turn = tool(ui, Sym::Rotate, "Rotate", false, pic);
        let share = tool(ui, Sym::Share, "Copy or Send", false, pic || book);
        let bigger = tool(ui, Sym::ZoomIn, "Zoom In", false, pic || book);
        let smaller = tool(ui, Sym::ZoomOut, "Zoom Out", false, pic || book);
        let k = ui.c.scale();
        if bigger || smaller {
            self.zoom_by(k, if bigger { 1.25 } else { 0.8 }, None);
        }
        if info {
            self.info = !self.info;
            if self.info {
                self.ask_facts();
            }
        }
        if markup {
            self.hand = if marking { Hand::Move } else { Hand::Draw(Tool::Pen) };
            self.part = None;
        }
        if words {
            (self.hand, self.part) = (if self.hand == Hand::Words { Hand::Move } else { Hand::Words }, None);
            if self.hand == Hand::Words {
                self.read_words(&ui.cx.gpu.clone());
            }
        }
        if turn {
            // With Shift, the other way round.
            for _ in 0..if key_down(VK_SHIFT) { 3 } else { 1 } {
                self.edit(Op::Turn);
            }
        }
        if share {
            let id = tag("share");
            let go = |n: &str, i: usize, on: bool| Item::new(n, Cmd::Pick(id, i)).enabled(on);
            let at = rect(r, 11.0, 32.0, 30.0);
            ui.menu(
                at,
                true,
                vec![
                    go("Copy", 0, pic),
                    go("Share…", 1, true),
                    Item::separator(),
                    go("Show in Finder", 2, true),
                    go("Open With…", 3, true),
                    go("Use as Wallpaper", 4, pic),
                ],
            );
        }
        let room = r - x - 12.0;
        let note = match &self.shown {
            Shown::Book(b) if !b.pages.is_empty() => format!("Page {} of {}", self.page() + 1, b.pages.len()),
            Shown::Picture(p) => {
                let s = p.edits.layout(p.size).size;
                let n = if self.near.len() > 1 { format!("{} of {}, ", self.at + 1, self.near.len()) } else { String::new() };
                format!("{n}{} × {}{}", s.0.round(), s.1.round(), if p.edits.changed() { ", edited" } else { "" })
            }
            _ => String::new(),
        };
        let name = if self.path.is_empty() { "Preview" } else { file_name(&self.path) };
        let y = if note.is_empty() { 16.0 } else { 7.0 };
        ui.text(name, rect(x, y, room, 20.0), Style::new(13.5).semi(), th.ink);
        ui.text(&note, rect(x, 26.0, room, 17.0), Style::new(11.5).tabular(), th.dim());
    }

    /// The tools to draw with. Returns its height.
    fn markup(&mut self, ui: &mut Ui) -> f32 {
        let marking = matches!(self.hand, Hand::Draw(_) | Hand::Crop);
        if !marking {
            return 0.0;
        }
        let th = ui.th;
        let r = rect(0.0, TOP, ui.w, 42.0);
        ui.c.fill(r, if th.dark { hex(0x26272c) } else { hex(0xf5f6f8) });
        ui.c.fill(rect(0.0, r.bottom() - 1.0, ui.w, 1.0), th.line());
        let mut x = 14.0;
        for (hand, s, name) in [
            (Hand::Crop, Sym::Crop, "Select and Crop"),
            (Hand::Draw(Tool::Pen), Sym::Pen, "Pen"),
            (Hand::Draw(Tool::Marker), Sym::Minus, "Highlighter"),
            (Hand::Draw(Tool::Arrow), Sym::Launch, "Arrow"),
            (Hand::Draw(Tool::Line), Sym::Minus, "Line"),
            (Hand::Draw(Tool::Box), Sym::Window, "Box"),
            (Hand::Draw(Tool::Oval), Sym::Droplet, "Oval"),
        ] {
            let b = rect(x, r.y + 6.0, 32.0, 30.0);
            let on = self.hand == hand;
            let t = ui.touch(tag(name), b, name);
            if on || t.hover {
                ui.c.fill_round(b, 9.0, th.ink.alpha(if on { 0.13 } else { 0.06 }));
            }
            let c = (b.cx(), b.cy());
            // Most of these are best explained by what they do.
            match hand {
                Hand::Draw(Tool::Marker) => ui.c.line(c.0 - 7.0, c.1 + 3.0, c.0 + 7.0, c.1 - 3.0, 7.0, hex(0xf7c52b).alpha(0.8)),
                Hand::Draw(Tool::Line) => ui.c.line(c.0 - 7.0, c.1 + 6.0, c.0 + 7.0, c.1 - 6.0, 1.8, th.ink),
                Hand::Draw(Tool::Arrow) => {
                    for l in arrow((c.0 - 7.0, c.1 + 6.0), (c.0 + 7.0, c.1 - 6.0), 1.8) {
                        ui.c.line(l.0 .0, l.0 .1, l.1 .0, l.1 .1, 1.8, th.ink);
                    }
                }
                Hand::Draw(Tool::Box) => ui.c.stroke_round(Rect::from_center(c.0, c.1, 16.0, 12.0), 2.0, 1.8, th.ink),
                Hand::Draw(Tool::Oval) => ui.c.oval(Rect::from_center(c.0, c.1, 16.0, 12.0), 1.8, th.ink),
                _ => ui.c.symbol(s, Rect::from_center(c.0, c.1, 17.0, 17.0), th.ink),
            }
            if t.clicked {
                (self.hand, self.part) = (hand, None);
            }
            x += 36.0;
        }
        x += 12.0;
        for (i, c) in COLORS.into_iter().enumerate() {
            let t = ui.touch(nth("color", i), rect(x - 2.0, r.y + 10.0, 22.0, 22.0), "");
            if self.color == c {
                ui.c.circle(x + 9.0, r.cy(), 11.0, th.ink.alpha(0.3));
                ui.c.circle(x + 9.0, r.cy(), 9.5, th.paper);
            }
            ui.c.circle(x + 9.0, r.cy(), 7.5, th.ink.alpha(0.25));
            ui.c.circle(x + 9.0, r.cy(), 6.8, hex(c));
            if t.clicked {
                self.color = c;
            }
            x += 24.0;
        }
        x += 14.0;
        if let Some(i) = ui.segment(tag("width"), rect(x, r.y + 7.0, 168.0, 27.0), &["Thin", "Medium", "Thick"], self.width as usize) {
            self.width = i as f32;
        }
        let some = self.part.is_some_and(|p| span(p.0, p.1).w >= 1.0) && self.hand == Hand::Crop;
        let w = ui.button_width("Crop");
        if self.hand == Hand::Crop && ui.button_if(rect(ui.w - w - 14.0, r.y + 7.0, w, 28.0), "Crop", Tone::Main, some) {
            self.crop();
            ui.again();
        }
        42.0
    }

    fn crop(&mut self) {
        let Some((l, ..)) = self.place(1.0) else { return };
        if let Some(r) = self.part.map(|p| span(p.0, p.1)) {
            let (x, y) = (r.x.round().max(0.0), r.y.round().max(0.0));
            let (w, h) = ((r.right().round().min(l.size.0) - x).max(1.0), (r.bottom().round().min(l.size.1) - y).max(1.0));
            self.edit(Op::Crop(x, y, w, h));
            (self.hand, self.zoom) = (Hand::Move, None);
        }
    }

    fn draw_picture(&mut self, ui: &mut Ui) {
        let k = ui.c.scale();
        let t = ui.touch(tag("picture"), self.view, "Picture");
        event::every_step(t.down && matches!(self.hand, Hand::Draw(Tool::Pen | Tool::Marker)));
        let Some((l, z, o)) = self.place(k) else { return };
        ui.shape(match self.hand {
            Hand::Words => IDC_IBEAM,
            Hand::Crop | Hand::Draw(_) => IDC_CROSS,
            Hand::Move if l.size.0 * z > self.view.w + 1.0 || l.size.1 * z > self.view.h + 1.0 => IDC_SIZEALL,
            Hand::Move => IDC_ARROW,
        });
        let on = rect(o.0, o.1, l.size.0 * z, l.size.1 * z);
        let screen = Affine([z, 0.0, 0.0, z, o.0, o.1]);
        let to = |p: (f32, f32)| ((p.0 - o.0) / z, (p.1 - o.1) / z);
        let (pos, from) = (to(ui.st.pos), to(ui.st.from));
        ui.push_clip(self.view);
        {
            let Shown::Picture(p) = &mut self.shown else { return };
            // Squares behind what can be seen through.
            let visible = rect(on.x.max(self.view.x), on.y.max(self.view.y), 0.0, 0.0);
            let (r, b) = (on.right().min(self.view.right()), on.bottom().min(self.view.bottom()));
            ui.c.fill(rect(visible.x, visible.y, r - visible.x, b - visible.y), if ui.th.dark { hex(0x2a2b30) } else { Color::WHITE });
            ui.c.push_clip(on);
            ui.c.picture(&p.frames[p.frame].0, &l.base.then(&screen).0);
            for (m, a) in &l.marks {
                draw_mark(&ui.c, m, &a.then(&screen));
            }
            // What is just being drawn.
            if let Hand::Draw(tool) = self.hand {
                if t.pressed || t.down || t.clicked {
                    self.stroke = match tool {
                        Tool::Pen | Tool::Marker => ui.st.trail.iter().map(|p| to(*p)).collect(),
                        _ => vec![from, pos],
                    };
                }
                let wide = (l.size.0.max(l.size.1) / 400.0).max(1.0) * [1.0, 2.2, 4.5][self.width as usize];
                let m = Mark {
                    tool,
                    points: if matches!(tool, Tool::Pen | Tool::Marker) { thin(&self.stroke, 1.5 / z) } else { self.stroke.clone() },
                    color: self.color,
                    width: if tool == Tool::Marker { wide * 4.0 } else { wide },
                };
                if t.down {
                    draw_mark(&ui.c, &m, &screen);
                } else if !self.stroke.is_empty() {
                    self.stroke.clear();
                    p.edits.push(Op::Mark(m));
                    ui.again();
                }
            }
            ui.c.pop_clip();
            // Words that can be picked.
            if self.hand == Hand::Words {
                if let Some(w) = &p.words {
                    let (a, b) = self.part.unwrap_or(((-1.0, -1.0), (-1.0, -1.0)));
                    let picked = if self.part.is_some() { Self::between(w, a, b) } else { vec![] };
                    for q in w {
                        let r = rect(o.0 + q.r.x * z, o.1 + q.r.y * z, q.r.w * z, q.r.h * z).inset(-1.5, -1.5);
                        let on = picked.iter().any(|p| std::ptr::eq(*p, q));
                        ui.c.fill_round(r, 3.0, ui.th.accent.alpha(if on { 0.45 } else { 0.10 }));
                    }
                }
            }
        }
        match self.hand {
            Hand::Move => {
                if t.pressed {
                    self.grip = Some((ui.st.pos, (self.view.cx() - o.0, self.view.cy() - o.1)));
                }
                if let (true, Some((p, m))) = (t.down, self.grip) {
                    self.mid = ((m.0 - ui.st.pos.0 + p.0) / z, (m.1 - ui.st.pos.1 + p.1) / z);
                }
                if t.double {
                    // Between the real size and all of it.
                    if self.zoom.is_some() {
                        self.zoom = None;
                    } else {
                        self.zoom_by(k, 1.0 / (z * k), Some(ui.st.pos));
                    }
                }
            }
            Hand::Words | Hand::Crop => {
                if t.pressed || t.down || t.clicked {
                    let keep = |p: (f32, f32)| (p.0.clamp(0.0, l.size.0), p.1.clamp(0.0, l.size.1));
                    self.part = Some((keep(from), keep(pos)));
                }
                if t.clicked && self.part.is_some_and(|p| span(p.0, p.1).w < 1.0) {
                    self.part = None;
                }
            }
            Hand::Draw(_) => {}
        }
        if let (Hand::Crop, Some((a, b))) = (self.hand, self.part) {
            let s = span(a, b);
            let q = rect(o.0 + s.x * z, o.1 + s.y * z, s.w * z, s.h * z);
            let shade = Color::BLACK.alpha(0.42);
            ui.c.fill(rect(on.x, on.y, on.w, q.y - on.y), shade);
            ui.c.fill(rect(on.x, q.bottom(), on.w, on.bottom() - q.bottom()), shade);
            ui.c.fill(rect(on.x, q.y, q.x - on.x, q.h), shade);
            ui.c.fill(rect(q.right(), q.y, on.right() - q.right(), q.h), shade);
            ui.c.stroke_round(q.inset(-1.0, -1.0), 0.0, 1.0, Color::WHITE);
            for c in [(q.x, q.y), (q.right(), q.y), (q.x, q.bottom()), (q.right(), q.bottom())] {
                ui.c.circle(c.0, c.1, 4.0, Color::WHITE);
            }
            let size = format!("{} × {}", s.w.round(), s.h.round());
            let w = ui.width(&size, Style::new(11.5)) + 16.0;
            let y = (q.bottom() + 6.0).min(self.view.bottom() - 24.0);
            ui.c.fill_round(rect(q.cx() - w * 0.5, y, w, 20.0), 10.0, Color::BLACK.alpha(0.6));
            ui.text(&size, rect(q.cx() - w * 0.5, y, w, 20.0), Style::new(11.5).center().tabular(), Color::WHITE);
        }
        ui.pop_clip();
        // A film goes on by itself.
        let now = ui.cx.now;
        if let Shown::Picture(p) = &mut self.shown {
            if p.frames.len() > 1 && now >= p.next {
                p.frame = (p.frame + 1) % p.frames.len();
                p.next = now + p.frames[p.frame].1 as f64 / 1000.0;
            }
        }
    }

    fn draw_book(&mut self, ui: &mut Ui) {
        let leaves = self.leaves();
        let v = self.view;
        let total = leaves.last().map_or(0.0, |r| r.bottom() + 16.0);
        let widest = leaves.iter().map(|r| r.w).fold(0.0, f32::max);
        self.mid.1 = self.mid.1.clamp(0.0, (total - v.h).max(0.0));
        let slack = ((widest - v.w) * 0.5 + 20.0).max(0.0);
        self.mid.0 = if widest > v.w { self.mid.0.clamp(-slack, slack) } else { 0.0 };
        let (t, k) = (ui.touch(tag("pages"), v, "Pages"), ui.c.scale());
        ui.push_clip(v);
        ui.c.fill(v, if ui.th.dark { hex(0x17181b) } else { hex(0xe9eaee) });
        let Shown::Book(b) = &mut self.shown else { return };
        for (i, r) in leaves.iter().enumerate() {
            let q = r.offset(v.cx() - self.mid.0, v.y - self.mid.1);
            if q.bottom() < v.y - 200.0 || q.y > v.bottom() + 200.0 {
                continue;
            }
            let i = i as u32;
            ui.c.fill(q.inset(-1.0, -1.0), Color::BLACK.alpha(0.10));
            ui.c.fill(q, Color::WHITE);
            let want = ((q.w * k).round() as u32).clamp(1, 6000);
            if let Some((p, _)) = b.drawn.get(&i) {
                ui.c.bitmap(p, q.snap(k), 1.0);
            }
            // While its size is being changed, what there is will do.
            if b.asked.get(&i) != Some(&want) && !ui.st.holding() {
                b.asked.insert(i, want);
                b.pdf.page(i, want);
            }
        }
        // Pages far away are not worth their memory.
        if b.drawn.len() > 14 {
            let here = leaves.iter().position(|r| r.bottom() > self.mid.1).unwrap_or(0) as i64;
            b.drawn.retain(|i, _| (*i as i64 - here).abs() < 7);
            b.asked.retain(|i, _| (*i as i64 - here).abs() < 7);
        }
        if t.pressed {
            self.grip = Some((ui.st.pos, self.mid));
        }
        if let (true, Some((p, m))) = (t.down, self.grip) {
            self.mid = (m.0 - ui.st.pos.0 + p.0, m.1 - ui.st.pos.1 + p.1);
        }
        if total > v.h {
            let h = (v.h * v.h / total).max(32.0);
            let y = v.y + 2.0 + (v.h - h - 4.0) * (self.mid.1 / (total - v.h)).clamp(0.0, 1.0);
            ui.c.fill_round(rect(v.right() - 8.0, y, 5.0, h), 2.5, ui.th.ink.alpha(0.25));
        }
        ui.pop_clip();
    }

    /// Small pictures of the pages, or of everything in the folder.
    fn strip(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        ui.c.fill(r, th.ink.alpha(0.025));
        ui.c.fill(rect(r.right() - 1.0, r.y, 1.0, r.h), th.line());
        let id = tag("strip");
        let book = matches!(self.shown, Shown::Book(_));
        let n = if let Shown::Book(b) = &self.shown { b.pages.len() } else { self.near.len() };
        let (h, cur) = (if book { 158.0 } else { 104.0 }, if book { self.page() } else { self.at });
        let off = ui.roll(id, r);
        let mut go = None;
        for i in (off / h) as usize..n {
            let q = rect(r.x, r.y + 8.0 + i as f32 * h - off, r.w, h);
            if q.y > r.bottom() {
                break;
            }
            let t = ui.touch(nth("thumb", i), q, "");
            let b = rect(q.x + 22.0, q.y + 4.0, q.w - 44.0, h - 26.0);
            if i == cur {
                ui.c.fill_round(q.inset(10.0, 0.0), 10.0, th.accent.alpha(0.20));
            }
            let pic = if let Shown::Book(k) = &mut self.shown {
                let p = k.small.get(&(i as u32)).cloned();
                if p.is_none() && !k.asked.contains_key(&(i as u32 + 1_000_000)) {
                    k.asked.insert(i as u32 + 1_000_000, 0);
                    k.pdf.page(i as u32, pdf::SMALL);
                }
                p
            } else {
                self.pics.get(ui, &self.near[i].clone(), 110.0)
            };
            if let Some(p) = pic {
                let s = unsafe { p.GetPixelSize() };
                let k = (b.w / s.width as f32).min(b.h / s.height as f32);
                let at = Rect::from_center(b.cx(), b.cy(), s.width as f32 * k, s.height as f32 * k);
                if book {
                    ui.c.fill(at.inset(-1.0, -1.0), Color::BLACK.alpha(0.15));
                }
                ui.c.bitmap(&p, at, 1.0);
            } else {
                ui.c.fill_round(b.inset(14.0, 0.0), 4.0, th.ink.alpha(0.06));
            }
            let label = if book { (i + 1).to_string() } else { file_name(&self.near[i]).to_string() };
            ui.text(&label, rect(q.x + 8.0, q.bottom() - 21.0, q.w - 16.0, 18.0), Style::new(11.0).center(), th.dim());
            if t.clicked && i != cur {
                go = Some(i);
            }
        }
        ui.end_roll(id, n as f32 * h + 16.0);
        match go {
            Some(i) if book => self.to_page(i),
            Some(i) => {
                if self.changed() {
                    self.ask_save(ui.st);
                } else {
                    let p = self.near[i].clone();
                    self.open(&p);
                }
            }
            None => {}
        }
    }

    fn facts(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let w = 268.0;
        let facts = self.facts.as_deref().unwrap_or(&[]);
        let rows = facts.len().max(1) as f32;
        let b = rect(ui.w - w - 12.0, self.view.y + 12.0, w, rows * 34.0 + 20.0);
        for i in 0..14 {
            let d = i as f32;
            ui.c.fill_round(b.inset(-d, -d).offset(0.0, d * 0.4), 16.0 + d, Color::BLACK.alpha(0.014));
        }
        ui.touch(tag("facts"), b, "");
        ui.c.fill_round(b, 16.0, if th.dark { hex(0x2c2e35) } else { hex(0xfcfcfd) });
        ui.c.stroke_round(b, 16.0, 1.0 / ui.c.scale(), th.ink.alpha(0.10));
        for (i, (n, v)) in facts.iter().enumerate() {
            let y = b.y + 10.0 + i as f32 * 34.0;
            ui.text(n, rect(b.x + 16.0, y, w - 32.0, 16.0), Style::new(11.0), th.dim());
            ui.text(v, rect(b.x + 16.0, y + 14.0, w - 32.0, 18.0), Style::new(12.5).medium(), th.ink);
        }
        if facts.is_empty() {
            let s = if self.facts.is_some() { "Windows knows nothing about this file" } else { "One moment…" };
            ui.text(s, b, Style::new(12.5).center(), th.dim());
        }
    }

    /// Ask for another size.
    fn resize(&mut self, ui: &mut Ui) {
        let Some((l, ..)) = self.place(1.0) else { return };
        let th = ui.th;
        let whole = rect(0.0, 0.0, ui.w, ui.h);
        ui.c.fill_round(whole, RADIUS, Color::BLACK.alpha(if th.dark { 0.34 } else { 0.16 }));
        ui.touch(tag("behind the size"), whole, "");
        let b = Rect::from_center(ui.w * 0.5, ui.h * 0.46, 300.0, 186.0);
        ui.c.fill_round(b, 22.0, if th.dark { hex(0x2c2e35) } else { hex(0xfcfcfd) });
        ui.text("Adjust Size", rect(b.x + 22.0, b.y + 16.0, 200.0, 22.0), Style::new(15.0).semi(), th.ink);
        let old = l.size;
        let e1 = ui.boxed(WIDE, rect(b.x + 110.0, b.y + 50.0, 100.0, 28.0), "Width", "");
        let e2 = ui.boxed(HIGH, rect(b.x + 110.0, b.y + 86.0, 100.0, 28.0), "Height", "");
        for (y, n) in [(50.0, "Width"), (86.0, "Height")] {
            ui.text(n, rect(b.x + 22.0, b.y + y, 80.0, 28.0), Style::new(13.0), th.ink);
            ui.text("pixels", rect(b.x + 218.0, b.y + y, 60.0, 28.0), Style::new(12.0), th.dim());
        }
        let num = |ui: &Ui, f: Id| ui.st.text(f).trim().parse::<f32>().ok().filter(|n| (1.0..=MOST as f32).contains(n));
        // One follows the other, so that nothing gets out of shape.
        if let Some(w) = num(ui, WIDE).filter(|_| e1.changed) {
            ui.st.set_text(HIGH, &format!("{}", (w * old.1 / old.0).round().max(1.0)));
        }
        if let Some(h) = num(ui, HIGH).filter(|_| e2.changed) {
            ui.st.set_text(WIDE, &format!("{}", (h * old.0 / old.1).round().max(1.0)));
        }
        let to = num(ui, WIDE).zip(num(ui, HIGH));
        let (ok, no) = (ui.button_width("OK"), ui.button_width("Cancel"));
        let y = b.bottom() - 48.0;
        if ui.button(rect(b.right() - 28.0 - ok - no, y, no, 30.0), "Cancel", Tone::Plain) {
            self.sizing = false;
        }
        if ui.button_if(rect(b.right() - 20.0 - ok, y, ok, 30.0), "OK", Tone::Main, to.is_some()) || e1.entered || e2.entered {
            if let Some((w, h)) = to {
                self.sizing = false;
                if (w, h) != old {
                    self.edit(Op::Size(w, h));
                }
                ui.again();
            }
        }
    }

    fn do_share(&mut self, cx: &mut Ctx, st: &mut State, i: usize) {
        match i {
            0 => self.copy(cx, st),
            1 => {
                if let Err(e) = crate::sys::share::file(st.hwnd, &self.path) {
                    crate::log!("share: {e}");
                }
            }
            2 => cx.cmd(Cmd::Reveal(self.path.clone())),
            3 => shell::open(&self.path, None, Some("openas")),
            _ => {
                let what = format!("file:{}", self.path);
                std::thread::spawn(move || {
                    if !core::ask_main(crate::app::ipc::WALLPAPER, &what) {
                        com();
                        wall::show_picture(&what[5..]);
                    }
                });
            }
        }
    }
}

fn com() {
    unsafe {
        use windows::Win32::System::Com::*;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

fn span(a: (f32, f32), b: (f32, f32)) -> Rect {
    rect(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

/// Words as text, with a new line where there is one in the picture.
fn written(w: &[&Word]) -> String {
    let mut s = String::new();
    let mut line = None;
    for q in w {
        if let Some(l) = line {
            s.push_str(if l == q.line { " " } else { "\r\n" });
        }
        s.push_str(&q.text);
        line = Some(q.line);
    }
    s
}

pub fn draw_mark(c: &Canvas, m: &Mark, a: &Affine) {
    let p: Vec<(f32, f32)> = m.points.iter().map(|p| a.apply(*p)).collect();
    let w = (m.width * a.grows()).max(0.5);
    let ink = hex(m.color);
    let (Some(f), Some(l)) = (p.first().copied(), p.last().copied()) else { return };
    match m.tool {
        Tool::Pen => c.path(&p, w, ink),
        Tool::Marker => c.path(&p, w, ink.alpha(0.38)),
        Tool::Line => c.line(f.0, f.1, l.0, l.1, w, ink),
        Tool::Arrow => arrow(f, l, w).iter().for_each(|s| c.line(s.0 .0, s.0 .1, s.1 .0, s.1 .1, w, ink)),
        Tool::Box => c.stroke_round(span(f, l), w, w, ink),
        Tool::Oval => c.oval(span(f, l), w, ink),
    }
}

impl App for Preview {
    fn spec(&self) -> Spec {
        // As large as the picture, as far as there is room.
        let s = Path::new(&self.path);
        let (w, h) = match (self.path.is_empty(), ending(&self.path) == "pdf") {
            (true, _) => (720.0, 480.0),
            (_, true) => (940.0, 860.0),
            _ if self.view.w > 0.0 => (720.0, 480.0),
            _ => photo::size(s).map_or((720.0, 480.0), |s| {
                let k = (1100.0 / s.0 as f32).min(700.0 / s.1 as f32).min(1.0);
                ((s.0 as f32 * k).max(460.0), (s.1 as f32 * k).max(260.0))
            }),
        };
        Spec { bar: TOP, row: 26.0, ..Spec::sheet(w, h + TOP).least(460, 300) }
    }

    fn title(&self) -> String {
        if self.path.is_empty() {
            "Preview".into()
        } else {
            file_name(&self.path).to_string()
        }
    }

    fn about(&self) -> Option<&str> {
        Some(&self.path)
    }

    fn told(&self, selected: bool) -> Option<String> {
        (!selected && !self.path.is_empty()).then(|| format!("file:{}", self.path))
    }

    fn bald(&self) -> bool {
        self.slides.is_some()
    }

    fn view(&mut self, ui: &mut Ui) {
        match ui.answer(ASK_SAVE) {
            Some(0) => {
                self.after_save = true;
                self.save(ui.cx, ui.st);
            }
            Some(1) => {
                if let Some(p) = self.picture() {
                    p.edits = Edits::default();
                }
                self.after_save = false;
                ui.cx.cmd(Cmd::Shut);
            }
            _ => {}
        }
        if let (Some(i), Shown::Book(b)) = (ui.answer(ASK_PASSWORD), &mut self.shown) {
            b.locked = false;
            if i == 0 {
                b.pdf.password(ui.st.text(PASSWORD));
            } else {
                self.shown = Shown::Broken("This file is protected by a password.".into());
            }
            ui.st.set_text(PASSWORD, "");
        }
        if let Some(i) = ui.picked(tag("share")) {
            self.do_share(ui.cx, ui.st, i);
        }
        if let Some(t) = self.slides {
            if !ui.st.full {
                self.slides = None;
            } else if ui.cx.now >= t {
                self.slides = Some(ui.cx.now + 5.0);
                self.step(ui.st, 1);
            }
        }
        if self.slides.is_some() {
            ui.c.fill(rect(0.0, 0.0, ui.w, ui.h), Color::BLACK);
            self.view = rect(0.0, 0.0, ui.w, ui.h);
            self.draw_picture(ui);
            return;
        }
        let bar = self.markup(ui);
        let none = match self.shown {
            Shown::Nothing => true,
            Shown::Broken(_) => ending(&self.path) == "pdf",
            _ => false,
        };
        let strip = if self.sides && ui.w > 420.0 && !none { SIDE } else { 0.0 };
        self.view = rect(strip, TOP + bar, ui.w - strip, ui.h - TOP - bar);
        let th = ui.th;
        ui.c.fill(self.view, if th.dark { hex(0x17181b) } else { hex(0xf0f1f4) });
        match &self.shown {
            Shown::Picture(_) => self.draw_picture(ui),
            Shown::Book(_) => self.draw_book(ui),
            Shown::Nothing => {
                let v = self.view;
                ui.text(
                    "Drop a picture or a PDF here",
                    rect(v.x, v.cy() - 40.0, v.w, 26.0),
                    Style::new(17.0).semi().center(),
                    th.ink.alpha(0.7),
                );
                let w = ui.button_width("Open…");
                if ui.button(rect(v.cx() - w * 0.5, v.cy(), w, 30.0), "Open…", Tone::Main) {
                    self.command(ui.cx, ui.st, cmd::OPEN);
                }
            }
            Shown::Broken(s) => {
                let (st, v) = (Style::new(13.0).center().wrapped(), self.view.inset(40.0, 0.0));
                let tall = ui.c.measure(s, st, v.w).1;
                ui.text(s, rect(v.x, v.cy() - tall * 0.5, v.w, tall + 4.0), st, th.dim());
            }
            Shown::Loading => {}
        }
        if strip > 0.0 {
            self.strip(ui, rect(0.0, TOP + bar, strip, ui.h - TOP - bar));
        }
        self.head(ui);
        ui.c.fill(rect(0.0, TOP - 1.0, ui.w, 1.0), th.line());
        if self.info {
            self.facts(ui);
        }
        if self.sizing {
            self.resize(ui);
        }
    }

    fn again(&self) -> Option<f64> {
        let film = match &self.shown {
            Shown::Picture(p) if p.frames.len() > 1 => Some((p.next - now()).max(0.001)),
            _ => None,
        };
        let slide = self.slides.map(|t| (t - now()).max(0.01));
        [film, slide].into_iter().flatten().min_by(f64::total_cmp)
    }

    fn poll(&mut self, cx: &mut Ctx, st: &mut State) -> bool {
        let mut any = self.pics.poll();
        while let Ok(n) = self.rx.try_recv() {
            any = true;
            match n {
                News::Photo(t, r) if t == self.turn => match r {
                    Ok(p) => {
                        let size = (p.frames[0].0.w as f32, p.frames[0].0.h as f32);
                        let frames: Vec<_> =
                            p.frames.iter().filter_map(|(px, ms)| Some((image::to_bitmap(px, &cx.gpu).ok()?, *ms))).collect();
                        if frames.is_empty() {
                            self.shown = Shown::Broken("The graphics card has no room for this picture.".into());
                            continue;
                        }
                        let px = p.frames.into_iter().next().map(|f| f.0);
                        self.mid = (size.0 * 0.5, size.1 * 0.5);
                        let p =
                            Picture { frames, px, size, full: p.full, frame: 0, next: cx.now + 0.1, edits: Edits::default(), words: None };
                        self.shown = Shown::Picture(Box::new(p));
                    }
                    Err(e) => self.shown = Shown::Broken(format!("Windows cannot show this file.\n{e}")),
                },
                News::Words(t, w) if t == self.turn => {
                    if let Some(p) = self.picture() {
                        p.words = Some(w);
                    }
                }
                News::Facts(t, f) if t == self.turn => self.facts = Some(f),
                News::Saved(Ok(p)) => {
                    self.pics.forget(&p);
                    if std::mem::take(&mut self.after_save) {
                        cx.cmd(Cmd::Shut);
                    }
                }
                News::Saved(Err(e)) => {
                    self.after_save = false;
                    Self::tell(st, "It could not be saved", &e);
                }
                _ => {}
            }
        }
        if let Shown::Book(b) = &mut self.shown {
            let mut broken = None;
            while let Ok(t) = b.pdf.rx.try_recv() {
                any = true;
                match t {
                    Told::Pages(p) => b.pages = p,
                    Told::Failed(e) => broken = Some(format!("Windows cannot show this file.\n{e}")),
                    Told::Locked(wrong) => {
                        b.locked = true;
                        st.ask(Alert {
                            about: ASK_PASSWORD,
                            title: "This file asks for a password".into(),
                            text: if wrong { "That one is not right.".into() } else { String::new() },
                            buttons: vec![("Open".into(), Tone::Main), ("Cancel".into(), Tone::Plain)],
                            field: Some((PASSWORD, "Password", true)),
                        });
                    }
                    Told::Page(n, px) => {
                        if let Ok(p) = image::to_bitmap(&px, &cx.gpu) {
                            if px.w <= pdf::SMALL {
                                b.small.insert(n, p);
                            } else {
                                b.drawn.insert(n, (p, px.w));
                            }
                        }
                    }
                }
            }
            if let Some(e) = broken {
                self.shown = Shown::Broken(e);
            }
        }
        any
    }

    fn wheel(&mut self, cx: &mut Ctx, st: &mut State, d: f32) -> bool {
        if !self.view.contains(st.pos.0, st.pos.1) || self.info && st.pos.0 > self.view.right() - 290.0 {
            return false;
        }
        let k = cx.monitor_of(st.hwnd).scale;
        if key_down(VK_CONTROL) {
            self.zoom_by(k, 1.15f32.powf(d), Some(st.pos));
        } else if matches!(self.shown, Shown::Book(_)) {
            self.mid.1 -= d * 96.0;
        } else if let Some((l, z, _)) = self.place(k) {
            if l.size.1 * z <= self.view.h + 1.0 && !key_down(VK_SHIFT) {
                // All of it is there to see, so this leads to the next one.
                self.step(st, if d < 0.0 { 1 } else { -1 });
            } else if key_down(VK_SHIFT) {
                self.mid.0 -= d * 90.0 / z;
            } else {
                self.mid.1 -= d * 90.0 / z;
            }
            self.mid = (self.mid.0.clamp(0.0, l.size.0), self.mid.1.clamp(0.0, l.size.1));
        }
        true
    }

    fn dropped(&mut self, cx: &mut Ctx, st: &mut State, files: Vec<String>) {
        self.chosen(cx, st, cmd::OPEN, files);
    }

    fn chosen(&mut self, cx: &mut Ctx, _: &mut State, about: u32, paths: Vec<String>) {
        if about == cmd::EXPORT {
            if let Some(mut p) = paths.into_iter().next() {
                if Format::of(&p).is_none() {
                    p.push_str(".png");
                }
                self.save_to(cx, p);
            }
            return;
        }
        let mut it = paths.into_iter();
        if matches!(self.shown, Shown::Nothing) {
            if let Some(p) = it.next() {
                self.open(&p);
            }
        }
        it.for_each(|p| cx.cmd(Cmd::Another(p)));
    }

    fn leave(&mut self, _: &mut Ctx, st: &mut State) -> bool {
        if self.changed() {
            self.ask_save(st);
            return false;
        }
        true
    }

    fn menus(&self) -> Menus {
        let pic = if let Shown::Picture(p) = &self.shown { Some(p) } else { None };
        let (p, any) = (pic.is_some(), pic.is_some() || matches!(self.shown, Shown::Book(_)));
        let many = self.near.len() > 1 || matches!(self.shown, Shown::Book(_));
        let part = self.part.is_some() && self.hand == Hand::Crop;
        vec![
            (
                "&File",
                vec![
                    line("&Open…\tCtrl+O", cmd::OPEN),
                    gap(),
                    line("&Close\tCtrl+W", cmd::CLOSE),
                    line("&Save\tCtrl+S", cmd::SAVE).when(self.changed()),
                    line("&Export…\tCtrl+Shift+S", cmd::EXPORT).when(p),
                    gap(),
                    line("Show in &Finder", cmd::SHOW).when(any),
                    line("Open &With…", cmd::OPEN_WITH).when(any),
                    line("Use as Wa&llpaper", cmd::WALLPAPER).when(p),
                    line("Move to &Trash\tDel", cmd::TRASH).when(any),
                    gap(),
                    line("&Print…\tCtrl+P", cmd::PRINT).when(any),
                ],
            ),
            (
                "&Edit",
                vec![
                    line("&Undo\tCtrl+Z", cmd::UNDO).when(pic.is_some_and(|p| p.edits.can_undo())),
                    line("&Redo\tCtrl+Y", cmd::REDO).when(pic.is_some_and(|p| p.edits.can_redo())),
                    gap(),
                    line("&Copy\tCtrl+C", cmd::COPY).when(p),
                    line("Copy All &Text", cmd::ALL_WORDS).when(p),
                ],
            ),
            (
                "&View",
                vec![
                    line("&All of It\tCtrl+9", cmd::FIT).when(any),
                    line("Ac&tual Size\tCtrl+0", cmd::ACTUAL).when(any),
                    line("Zoom &In\tCtrl++", cmd::IN).when(any),
                    line("Zoom &Out\tCtrl+-", cmd::OUT).when(any),
                    gap(),
                    line("&Sidebar\tCtrl+B", cmd::SIDES).ticked(self.sides),
                    line("S&lideshow", cmd::SLIDES).when(p && self.near.len() > 1),
                    line("&Full Screen\tF11", cmd::FULL),
                ],
            ),
            (
                "&Tools",
                vec![
                    line("&Info\tCtrl+I", cmd::INFO).ticked(self.info).when(any),
                    line("&Markup\tCtrl+E", cmd::MARKUP).ticked(matches!(self.hand, Hand::Draw(_))).when(p),
                    line("&Text in the Picture\tCtrl+T", cmd::WORDS).ticked(self.hand == Hand::Words).when(p),
                    gap(),
                    line("Rotate &Left\tCtrl+L", cmd::LEFT).when(p),
                    line("Rotate &Right\tCtrl+R", cmd::RIGHT).when(p),
                    line("&Flip", cmd::FLIP).when(p),
                    line("&Select a Part", cmd::SELECT).ticked(self.hand == Hand::Crop).when(p),
                    line("&Crop\tCtrl+K", cmd::CROP).when(part),
                    line("&Adjust Size…", cmd::SIZE).when(p),
                ],
            ),
            ("&Go", vec![line("&Next", cmd::NEXT).when(many), line("&Previous", cmd::BACK).when(many)]),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        let k = cx.monitor_of(st.hwnd).scale;
        match n {
            cmd::OPEN => {
                let all: Vec<String> = PICTURES.iter().chain(&["pdf"]).map(|e| format!("*.{e}")).collect();
                cx.cmd(Cmd::Choose(dialogs::Ask {
                    win: st.hwnd,
                    about: cmd::OPEN,
                    dir: parent(&self.path).unwrap_or_default().into(),
                    kinds: vec![("Pictures and PDF files".into(), all.join(";")), ("All files".into(), "*.*".into())],
                    ..Default::default()
                }))
            }
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::SAVE => self.save(cx, st),
            cmd::EXPORT => self.export(cx, st),
            cmd::SHOW => self.do_share(cx, st, 2),
            cmd::OPEN_WITH => self.do_share(cx, st, 3),
            cmd::WALLPAPER => self.do_share(cx, st, 4),
            cmd::PRINT => shell::open(&self.path, None, Some("print")),
            cmd::TRASH => {
                let gone = self.path.clone();
                shell::move_to_trash(vec![gone.clone()]);
                self.near.retain(|n| *n != gone);
                match self.near.get(self.at.min(self.near.len().saturating_sub(1))).cloned() {
                    Some(p) if matches!(self.shown, Shown::Picture(_)) => self.open(&p),
                    _ => {
                        self.shown = Shown::Nothing;
                        cx.cmd(Cmd::Shut);
                    }
                }
            }
            cmd::UNDO | cmd::REDO => {
                if let Some(p) = self.picture() {
                    if n == cmd::UNDO {
                        p.edits.undo()
                    } else {
                        p.edits.redo()
                    };
                    p.words = None;
                }
            }
            cmd::COPY => self.copy(cx, st),
            cmd::WORDS => {
                (self.hand, self.part) = (if self.hand == Hand::Words { Hand::Move } else { Hand::Words }, None);
                if self.hand == Hand::Words {
                    self.read_words(&cx.gpu.clone());
                }
            }
            cmd::ALL_WORDS => {
                let words = self.picture().and_then(|p| p.words.clone());
                match words {
                    Some(w) => crate::ui::field::copy(hw(st.hwnd), &written(&w.iter().collect::<Vec<_>>())),
                    None => {
                        self.hand = Hand::Words;
                        self.read_words(&cx.gpu.clone());
                    }
                }
            }
            cmd::LEFT => (0..3).for_each(|_| self.edit(Op::Turn)),
            cmd::RIGHT => self.edit(Op::Turn),
            cmd::FLIP => self.edit(Op::Flip),
            cmd::SELECT => (self.hand, self.part) = (if self.hand == Hand::Crop { Hand::Move } else { Hand::Crop }, None),
            cmd::CROP => self.crop(),
            cmd::SIZE => {
                if let Some((l, ..)) = self.place(k) {
                    st.set_text(WIDE, &format!("{}", l.size.0.round()));
                    st.set_text(HIGH, &format!("{}", l.size.1.round()));
                    st.take_focus(WIDE);
                    self.sizing = true;
                }
            }
            cmd::MARKUP => {
                (self.hand, self.part) = (if matches!(self.hand, Hand::Draw(_)) { Hand::Move } else { Hand::Draw(Tool::Pen) }, None)
            }
            cmd::INFO => {
                self.info = !self.info;
                if self.info {
                    self.ask_facts();
                }
            }
            cmd::FIT => self.zoom = None,
            cmd::ACTUAL => {
                self.zoom = Some(1.0);
            }
            cmd::IN => self.zoom_by(k, 1.25, None),
            cmd::OUT => self.zoom_by(k, 0.8, None),
            cmd::SIDES => self.sides = !self.sides,
            cmd::FULL => cx.cmd(Cmd::Full(st.hwnd)),
            cmd::SLIDES => {
                self.slides = Some(now() + 5.0);
                self.zoom = None;
                if !st.full {
                    cx.cmd(Cmd::Full(st.hwnd));
                }
            }
            cmd::NEXT => self.step(st, 1),
            cmd::BACK => self.step(st, -1),
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        if key_down(VK_CONTROL) || key_down(VK_MENU) {
            return false;
        }
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE if self.sizing => self.sizing = false,
            VK_ESCAPE if st.full => cx.cmd(Cmd::Full(st.hwnd)),
            VK_ESCAPE if self.hand != Hand::Move => (self.hand, self.part) = (Hand::Move, None),
            VK_RETURN if self.hand == Hand::Crop && self.part.is_some() => self.crop(),
            _ if self.sizing => return false,
            VK_RIGHT | VK_NEXT => self.step(st, 1),
            VK_LEFT | VK_PRIOR => self.step(st, -1),
            VK_DOWN if matches!(self.shown, Shown::Book(_)) => self.mid.1 += 60.0,
            VK_UP if matches!(self.shown, Shown::Book(_)) => self.mid.1 -= 60.0,
            VK_SPACE if matches!(self.shown, Shown::Book(_)) => self.mid.1 += self.view.h * if key_down(VK_SHIFT) { -0.9 } else { 0.9 },
            VK_HOME if matches!(self.shown, Shown::Book(_)) => self.mid.1 = 0.0,
            VK_END if matches!(self.shown, Shown::Book(_)) => self.mid.1 = f32::MAX * 0.5,
            _ => return false,
        }
        true
    }
}
