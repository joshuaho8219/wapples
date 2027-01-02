//! Voice Memos, in place of Sound Recorder. It keeps its files in the same folder as that one.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::files::{bad_name, ending, file_name, free_name, split_name, when};
use crate::logic::waves::{bars, height, PER_SECOND};
use crate::sys::film::{Film, Said};
use crate::sys::folder::Change;
use crate::sys::record::{self, Heard, Recording, Trouble};
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use player::clock;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, PartialEq, Debug)]
struct Memo {
    path: String,
    name: String,
    /// Seconds since 1970, by the clock on the wall.
    when: i64,
    long: String,
}

enum News {
    All(Vec<Memo>),
    Wave(String, Vec<f32>, f64),
    /// Files have changed.
    Again,
    /// How much of a recording has been written down, and what came of it: its name, and the words.
    Words(f32),
    Written(String, std::result::Result<String, String>),
}

struct Live {
    r: Recording,
    path: String,
    loud: Vec<f32>,
    rest: bool,
}

pub struct Recorder {
    dir: String,
    all: Vec<Memo>,
    /// The one on show.
    at: Option<String>,
    film: Option<Film>,
    /// Where to begin once it plays, in seconds.
    from: f64,
    waves: HashMap<String, (Vec<f32>, f64)>,
    live: Option<Live>,
    tx: Sender<News>,
    rx: Receiver<News>,
    /// Counts what is on show, so that nobody works on what is not any more.
    turn: Arc<AtomicUsize>,
    core: isize,
    active: bool,
    /// The name as it is in the field.
    named: Option<String>,
    /// Where to allow it, if Windows did not.
    denied: Option<String>,
    /// A recording that is being turned into text: which one, how far that is, and a way to stop it.
    writing: Option<(String, f32, Arc<std::sync::atomic::AtomicBool>)>,
}

const SIDE: f32 = 248.0;
const LIST: Id = tag("memos");
const NAME: Id = tag("memo name");
const RED: u32 = 0xf0443a;

const TOLD: u32 = 1;

mod cmd {
    pub const NEW: u32 = 1;
    pub const SHOW: u32 = 2;
    pub const TRASH: u32 = 3;
    pub const RENAME: u32 = 4;
    pub const CLOSE: u32 = 5;
    pub const PLAY: u32 = 10;
    pub const AHEAD: u32 = 11;
    pub const BEHIND: u32 = 12;
}

/// What is in the folder, the newest first.
fn look(dir: &str) -> Vec<Memo> {
    let zone = folder::now_seconds() - std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut v: Vec<Memo> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let path = f.path().to_string_lossy().into_owned();
            let t = f.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
            let name = split_name(file_name(&path)).0.to_string();
            player::MUSIC.contains(&ending(&path).as_str()).then_some(Memo { path, name, when: t + zone, long: String::new() })
        })
        .collect();
    v.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| b.path.cmp(&a.path)));
    v
}

/// Loudness as bars, in two colours with the place between them.
fn wave(ui: &Ui, r: Rect, v: &[f32], share: f32, done: Color, rest: Color) {
    const STEP: f32 = 4.5;
    let n = (r.w / STEP) as usize;
    for (i, v) in bars(v, n).into_iter().enumerate() {
        let h = (height(v) * r.h).max(2.5);
        let c = if (i as f32 + 0.5) < share * n as f32 { done } else { rest };
        ui.c.fill_round(rect(r.x + i as f32 * STEP, r.cy() - h * 0.5, 2.5, h), 1.25, c);
    }
}

impl Recorder {
    pub fn new(cx: &mut Ctx) -> Recorder {
        let (tx, rx) = channel();
        let docs = folder::known(&windows::Win32::UI::Shell::FOLDERID_Documents).unwrap_or_default();
        let r = Recorder {
            dir: format!(r"{docs}\Sound Recordings"),
            all: vec![],
            at: None,
            film: None,
            from: 0.0,
            waves: HashMap::new(),
            live: None,
            tx,
            rx,
            turn: Arc::default(),
            core: id(cx.core),
            active: true,
            named: None,
            denied: None,
            writing: None,
        };
        r.reload();
        r
    }

    fn tell(&self) -> impl Fn(News) + Send + 'static {
        let (tx, core) = (self.tx.clone(), self.core);
        move |n| {
            let _ = tx.send(n);
            core::wake(core);
        }
    }

    /// Look at the folder again. How long each of them lasts takes Windows a little longer to say.
    fn reload(&self) {
        let (tell, dir) = (self.tell(), self.dir.clone());
        std::thread::spawn(move || {
            unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut v = look(&dir);
            tell(News::All(v.clone()));
            for m in &mut v {
                let [long] = shell::texts(&m.path, ["System.Media.Duration"]);
                let long = long.unwrap_or_default();
                m.long = long.strip_prefix("00:").unwrap_or(&long).to_string();
            }
            tell(News::All(v));
        });
    }

    fn memo(&self) -> Option<&Memo> {
        self.all.iter().find(|m| Some(&m.path) == self.at.as_ref())
    }

    fn select(&mut self, path: Option<String>) {
        if self.at == path {
            return;
        }
        (self.film, self.from, self.named) = (None, 0.0, None);
        let turn = self.turn.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(p) = path.clone().filter(|p| !self.waves.contains_key(p)) {
            let (tell, now) = (self.tell(), self.turn.clone());
            std::thread::spawn(move || {
                let on = || now.load(Ordering::Relaxed) == turn;
                match record::waves(&p, on) {
                    Ok((v, long)) if on() => tell(News::Wave(p, v, long)),
                    Ok(_) => {}
                    Err(e) => crate::log!("{p}: {e}"),
                }
            });
        }
        self.at = path;
    }

    fn begin(&mut self) {
        if self.live.is_some() {
            return;
        }
        self.film = None;
        let _ = std::fs::create_dir_all(&self.dir);
        let name = free_name("New Recording.m4a", |n| Path::new(&self.dir).join(n).exists());
        let path = format!(r"{}\{name}", self.dir);
        self.live = Some(Live { r: Recording::start(&path, self.core), path, loud: vec![], rest: false });
    }

    /// How long the one on show lasts.
    fn length(&self) -> f64 {
        let wave = self.at.as_ref().and_then(|p| self.waves.get(p)).map_or(0.0, |w| w.1);
        self.film.as_ref().map(|f| f.length()).filter(|l| *l > 0.0).unwrap_or(wave)
    }

    fn place(&self) -> f64 {
        self.film.as_ref().filter(|f| f.length() > 0.0).map_or(self.from, |f| f.at())
    }

    fn playing(&self) -> bool {
        self.film.as_ref().is_some_and(|f| f.playing())
    }

    fn play(&mut self, cx: &mut Ctx, st: &mut State) {
        if let Some(l) = &mut self.live {
            l.rest = !l.rest;
            return l.r.rest(l.rest);
        }
        if let Some(f) = &self.film {
            return f.play(!f.playing());
        }
        let Some(p) = &self.at else { return };
        match Film::open(&cx.gpu, p, self.core) {
            Ok(f) => self.film = Some(f),
            Err(e) => {
                crate::log!("{p}: {e}");
                Self::sorry(st, &Trouble::Unable);
            }
        }
    }

    fn seek(&mut self, t: f64) {
        self.from = t.clamp(0.0, self.length());
        if let Some(f) = &self.film {
            f.seek(self.from);
        }
    }

    fn sorry(st: &mut State, t: &Trouble) {
        let (title, text) = t.words("microphone");
        let mut buttons = vec![("OK".to_string(), Tone::Main)];
        if *t == Trouble::Denied {
            buttons.insert(0, ("Open Settings".into(), Tone::Main));
            buttons[1].1 = Tone::Plain;
        }
        st.ask(Alert { about: TOLD, title, text, buttons, ..Default::default() });
    }

    fn rename(&mut self, st: &State, to: &str) {
        let Some(m) = self.memo().cloned() else { return };
        if to == m.name || bad_name(to) {
            self.named = None;
            return;
        }
        // Nobody may be using the file.
        (self.film, self.from) = (None, 0.0);
        let name = format!("{to}{}", split_name(file_name(&m.path)).1);
        let path = format!(r"{}\{name}", self.dir);
        if let Some(w) = self.waves.remove(&m.path) {
            self.waves.insert(path.clone(), w);
        }
        let tell = self.tell();
        folder::change(st.hwnd, Change::Rename(m.path.clone(), name), move |_| tell(News::Again));
        if let Some(q) = self.all.iter_mut().find(|q| q.path == m.path) {
            (q.path, q.name) = (path.clone(), to.into());
        }
        (self.at, self.named) = (Some(path), None);
    }

    fn trash(&mut self, st: &State) {
        let Some(i) = self.all.iter().position(|m| Some(&m.path) == self.at.as_ref()) else { return };
        let p = self.all.remove(i).path;
        self.select(self.all.get(i).or(self.all.last()).map(|m| m.path.clone()));
        let tell = self.tell();
        folder::change(st.hwnd, Change::Trash(vec![p]), move |_| tell(News::Again));
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let ink = ui.th.side;
        ui.text("All Recordings", rect(18.0, 46.0, SIDE - 36.0, 24.0), Style::new(17.0).semi(), ink);
        let view = rect(0.0, 78.0, SIDE, ui.h - 78.0 - 96.0);
        let was = ui.th.ink;
        ui.th.ink = ink;
        let off = ui.roll(LIST, view);
        let now = folder::now_seconds();
        let mut go = None;
        for (i, m) in self.all.iter().enumerate() {
            let r = rect(10.0, view.y + i as f32 * 54.0 - off, SIDE - 20.0, 52.0);
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            let on = self.live.is_none() && Some(&m.path) == self.at.as_ref();
            let t = ui.touch(nth("memo", i), r, &m.name);
            if on || t.hover {
                ui.c.fill_round(r, 9.0, if on { ui.th.accent } else { ink.alpha(0.07) });
            }
            let c = if on { on_accent(ui.th.accent) } else { ink };
            ui.text(&m.name, rect(r.x + 12.0, r.y + 7.0, r.w - 24.0, 19.0), Style::new(13.5).semi(), c);
            ui.text(&when(m.when, now), rect(r.x + 12.0, r.y + 27.0, r.w - 80.0, 17.0), Style::new(11.5), c.alpha(0.72));
            let long = if m.long.is_empty() { self.waves.get(&m.path).map(|w| clock(w.1)).unwrap_or_default() } else { m.long.clone() };
            ui.text(&long, rect(r.right() - 66.0, r.y + 27.0, 54.0, 17.0), Style::new(11.5).tabular().right(), c.alpha(0.72));
            if t.clicked && self.live.is_none() {
                go = Some(m.path.clone());
            }
        }
        ui.end_roll(LIST, self.all.len() as f32 * 54.0 + 4.0);
        ui.th.ink = was;
        if go.is_some() {
            ui.st.focus = 0;
            self.select(go);
            ui.again();
        }
        // The button that everything here is about.
        let (x, y) = (SIDE * 0.5, ui.h - 50.0);
        let going = self.live.is_some();
        let t = ui.touch(tag("record"), Rect::from_center(x, y, 58.0, 58.0), if going { "Done" } else { "Record" });
        ui.c.circle(x, y, 28.0, Color::BLACK.alpha(0.16));
        ui.c.circle(x, y, 27.0, Color::WHITE);
        let red = if t.hover { hex(0xd9362d) } else { hex(RED) };
        if going {
            ui.c.fill_round(Rect::from_center(x, y, 22.0, 22.0), 5.0, red);
        } else {
            ui.c.circle(x, y, 23.0, red);
        }
        if t.clicked {
            match &self.live {
                Some(l) => l.r.end(),
                None => self.begin(),
            }
            ui.again();
        }
    }

    /// While something is being recorded.
    fn recording(&mut self, ui: &mut Ui, r: Rect) {
        let Some(l) = &self.live else { return };
        let th = ui.th;
        let t = l.loud.len() as f64 / PER_SECOND as f64;
        ui.text(split_name(file_name(&l.path)).0, rect(r.x, r.y + 64.0, r.w, 28.0), Style::new(20.0).semi().center(), th.ink);
        let state = if l.rest { "Paused" } else { "Recording" };
        ui.text(state, rect(r.x, r.y + 92.0, r.w, 20.0), Style::new(13.0).center(), if l.rest { th.dim() } else { hex(RED) });
        let w = rect(r.x + 40.0, r.y + 132.0, r.w - 80.0, (r.h - 340.0).clamp(60.0, 220.0));
        // The newest comes in on the right.
        let n = (w.w / 4.5) as usize;
        let mut v = vec![0.0; n.saturating_sub(l.loud.len())];
        v.extend(&l.loud[l.loud.len().saturating_sub(n)..]);
        ui.c.fill_round(rect(w.x, w.cy() - 0.5, w.w, 1.0), 0.5, th.line());
        wave(ui, w, &v, 1.0, hex(RED), th.faint());
        let time = format!("{}.{}", clock(t), (t * 10.0) as u64 % 10);
        ui.text(&time, rect(r.x, w.bottom() + 24.0, r.w, 54.0), Style::new(44.0).tabular().center(), th.ink);
        let (y, rest) = (w.bottom() + 96.0, l.rest);
        if ui.button(rect(r.cx() - 116.0, y, 108.0, 32.0), if rest { "Resume" } else { "Pause" }, Tone::Plain) {
            self.play(ui.cx, ui.st);
            ui.again();
        }
        if ui.button(rect(r.cx() + 8.0, y, 108.0, 32.0), "Done", Tone::Main) {
            if let Some(l) = &self.live {
                l.r.end();
            }
        }
    }

    /// The one that was picked.
    /// Have a recording turned into text, or stop that.
    fn write_down(&mut self, m: &Memo) {
        use crate::ai::voice;
        use crate::logic::ears::RATE;
        if let Some(w) = self.writing.take() {
            w.2.store(true, std::sync::atomic::Ordering::Release);
            if w.0 == m.path {
                return;
            }
        }
        if !crate::ai::store::has(&crate::logic::parts::EARS) {
            // That can be had in Qwen's panel.
            return super::show("qwen", "choose");
        }
        let stop = Arc::<std::sync::atomic::AtomicBool>::default();
        self.writing = Some((m.path.clone(), 0.0, stop.clone()));
        let (tx, core, path, name) = (self.tx.clone(), self.core, m.path.clone(), m.name.clone());
        std::thread::spawn(move || {
            let tell = |n| {
                let _ = tx.send(n);
                core::wake(core);
            };
            let sound = crate::sys::record::sound(&path, RATE, || !stop.load(std::sync::atomic::Ordering::Acquire));
            let r = sound.map_err(|e| e.message()).and_then(|s| voice::transcribe(&s, &stop, &|v| tell(News::Words(v))));
            if !stop.load(std::sync::atomic::Ordering::Acquire) {
                tell(News::Written(name, r));
            }
        });
    }

    fn one(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        let Some(m) = self.memo().cloned() else {
            let y = r.cy() - 40.0;
            let (a, b) = if self.all.is_empty() {
                ("No recordings yet", "Press the red button to make one.")
            } else {
                ("Nothing selected", "Choose a recording on the left.")
            };
            ui.text(a, rect(r.x, y, r.w, 26.0), Style::new(17.0).semi().center(), th.ink.alpha(0.75));
            ui.text(b, rect(r.x, y + 28.0, r.w, 20.0), Style::new(13.0).center(), th.dim());
            return;
        };
        if self.named.as_ref() != Some(&m.name) {
            ui.st.set_text(NAME, &m.name);
            self.named = Some(m.name.clone());
        }
        let x = r.right() - 14.0;
        let tool = |ui: &mut Ui, i: f32, s: Sym, n: &str| ui.tool(rect(x - 34.0 * i, r.y + 12.0, 32.0, 30.0), s, n, false, true).clicked;
        if tool(ui, 1.0, Sym::Trash, "Move to Trash") {
            self.trash(ui.st);
            return ui.again();
        }
        if tool(ui, 2.0, Sym::Folder, "Show in Finder") {
            ui.cx.cmd(Cmd::Reveal(m.path.clone()));
        }
        if tool(ui, 3.0, Sym::Share, "Share") {
            if let Err(e) = crate::sys::share::file(ui.st.hwnd, &m.path) {
                crate::log!("share: {e}");
            }
        }
        let busy = self.writing.as_ref().is_some_and(|w| w.0 == m.path);
        if tool(ui, 4.0, Sym::Words, if busy { "Stop" } else { "Turn into Text" }) {
            self.write_down(&m);
            ui.again();
        }
        let e = ui.field(NAME, rect(r.x + 40.0, r.y + 58.0, r.w - 80.0, 30.0), "Name", "", Style::new(20.0).semi());
        let to = ui.st.text(NAME).trim().to_string();
        if e.entered {
            ui.st.focus = 0;
        }
        if (e.entered || !e.focused) && to != m.name {
            self.rename(ui.st, &to);
            ui.again();
        }
        let about = match self.writing.as_ref().filter(|w| w.0 == m.path) {
            Some(w) => format!("Turning it into text: {:.0}%", w.1 * 100.0),
            None => when(m.when, folder::now_seconds()),
        };
        ui.text(&about, rect(r.x + 40.0, r.y + 90.0, r.w - 80.0, 20.0), Style::new(13.0), th.dim());
        // What it sounds like, and how far it has come.
        let (long, at) = (self.length(), self.place());
        let w = rect(r.x + 40.0, r.y + 128.0, r.w - 80.0, (r.h - 340.0).clamp(60.0, 220.0));
        let t = ui.touch(tag("wave"), w, "Position");
        let share = if long > 0.0 { (at / long).clamp(0.0, 1.0) as f32 } else { 0.0 };
        match self.waves.get(&m.path) {
            Some((v, _)) => wave(ui, w, v, share, hex(RED), th.ink.alpha(0.26)),
            None => ui.c.fill_round(rect(w.x, w.cy() - 1.25, w.w, 2.5), 1.25, th.line()),
        }
        let x = w.x + w.w * share;
        ui.c.fill_round(rect(x - 1.0, w.y - 6.0, 2.0, w.h + 12.0), 1.0, th.ink.alpha(0.75));
        if t.pressed || t.down && ui.st.trail.len() > 1 {
            self.seek(clamp01((ui.st.pos.0 - w.x) / w.w) as f64 * long);
            ui.again();
        }
        let st = Style::new(11.5).tabular();
        ui.text(&clock(0.0), rect(w.x, w.bottom() + 10.0, 60.0, 16.0), st, th.dim());
        ui.text(&clock(long), rect(w.right() - 60.0, w.bottom() + 10.0, 60.0, 16.0), st.right(), th.dim());
        let time = format!("{}.{}", clock(at), (at * 10.0) as u64 % 10);
        ui.text(&time, rect(r.x, w.bottom() + 24.0, r.w, 54.0), Style::new(44.0).tabular().center(), th.ink);
        let y = w.bottom() + 112.0;
        let on = self.playing();
        // Larger than elsewhere, since this is what most of the clicks here are for.
        let mut big = |x: f32, n: f32, s: Sym, name: &str| {
            let q = Rect::from_center(x, y, n * 2.0, n * 2.0);
            let t = ui.touch(tag(name), q, name);
            if t.hover {
                ui.c.circle(x, y, n, th.fill());
            }
            ui.c.symbol(s, Rect::from_center(x, y, n, n), th.ink.alpha(if t.down { 0.55 } else { 0.9 }));
            t.clicked
        };
        let (sym, name) = if on { (Sym::Pause, "Pause") } else { (Sym::Play, "Play") };
        let play = big(r.cx(), 30.0, sym, name);
        let by = if big(r.cx() - 76.0, 23.0, Sym::Previous, "Back 15 Seconds") {
            -15.0
        } else if big(r.cx() + 76.0, 23.0, Sym::Next, "Ahead 15 Seconds") {
            15.0
        } else {
            0.0
        };
        if play {
            self.play(ui.cx, ui.st);
            ui.again();
        } else if by != 0.0 {
            self.seek(at + by);
            ui.again();
        }
    }
}

impl App for Recorder {
    fn spec(&self) -> Spec {
        Spec::glass(840.0, 560.0).least(640, 440)
    }

    fn title(&self) -> String {
        "Voice Memos".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        if let (Some(i), Some(l)) = (ui.answer(TOLD), &self.denied) {
            if i == 0 {
                ui.cx.cmd(Cmd::Open(l.clone()));
            }
            self.denied = None;
        }
        if ui.st.active && !self.active {
            // Files may have come or gone meanwhile.
            self.reload();
        }
        self.active = ui.st.active;
        self.sidebar(ui);
        let sheet = rect(SIDE, 7.0, ui.w - SIDE - 7.0, ui.h - 14.0);
        ui.c.fill_round(sheet, 12.0, ui.th.paper);
        if self.live.is_some() {
            self.recording(ui, sheet);
        } else {
            self.one(ui, sheet);
        }
    }

    fn again(&self) -> Option<f64> {
        self.playing().then_some(0.05)
    }

    fn poll(&mut self, _: &mut Ctx, st: &mut State) -> bool {
        let mut any = false;
        let mut over = None;
        if let Some(l) = &mut self.live {
            while let Ok(h) = l.r.rx.try_recv() {
                any = true;
                match h {
                    Heard::Loud(v) => l.loud.push(v),
                    Heard::Done(p) => {
                        l.path = p;
                        over = Some(None);
                    }
                    Heard::Failed(t) => over = Some(Some(t)),
                }
            }
        }
        if let (Some(why), true) = (over, self.live.is_some()) {
            let l = self.live.take().unwrap();
            match why {
                Some(t) => {
                    self.denied = (t == Trouble::Denied).then(|| "ms-settings:privacy-microphone".into());
                    Self::sorry(st, &t);
                }
                None => {
                    let long = l.loud.len() as f64 / PER_SECOND as f64;
                    self.waves.insert(l.path.clone(), (l.loud, long));
                    self.select(Some(l.path));
                    shell::note_recent(self.at.as_deref().unwrap_or_default());
                }
            }
            self.reload();
        }
        while let Some(s) = self.film.as_ref().and_then(|f| f.rx.try_recv().ok()) {
            any = true;
            match s {
                Said::Known if self.from > 0.0 => {
                    let t = self.from;
                    self.seek(t);
                }
                Said::Ended => (self.film, self.from) = (None, 0.0),
                Said::Failed(n) => {
                    self.film = None;
                    let (title, text) = crate::sys::film::why(n);
                    st.ask(Alert { about: TOLD, title, text, buttons: vec![("OK".into(), Tone::Main)], ..Default::default() });
                }
                _ => {}
            }
        }
        while let Ok(n) = self.rx.try_recv() {
            any = true;
            match n {
                News::All(v) => {
                    self.all = v;
                    if self.memo().is_none() {
                        self.select(self.all.first().map(|m| m.path.clone()));
                    }
                }
                News::Wave(p, v, long) => {
                    self.waves.insert(p, (v, long));
                }
                News::Again => self.reload(),
                News::Words(v) => self.writing.iter_mut().for_each(|w| w.1 = v),
                News::Written(name, r) => {
                    self.writing = None;
                    let sorry = |title: &str, text: String| Alert {
                        about: TOLD + 1,
                        title: title.into(),
                        text,
                        buttons: vec![("OK".into(), Tone::Main)],
                        ..Default::default()
                    };
                    match r {
                        Ok(t) if t.trim().is_empty() => {
                            st.ask(sorry("Nobody says anything in it", "No words were recognised in this recording.".into()))
                        }
                        // As a document, where it can be corrected and kept.
                        Ok(t) => drop(crate::ai::deeds::write_document(&name, &t)),
                        Err(e) if e.is_empty() => {}
                        Err(e) => st.ask(sorry("It could not be turned into text", e)),
                    }
                }
            }
        }
        any
    }

    fn leave(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        self.ending();
        true
    }

    fn ending(&mut self) {
        // What has been said is not lost.
        if let Some(mut l) = self.live.take() {
            l.r.end_now();
        }
    }

    fn menus(&self) -> Menus {
        let (one, live) = (self.at.is_some() && self.live.is_none(), self.live.is_some());
        vec![
            (
                "&File",
                vec![
                    line(if live { "&End Recording\tCtrl+N" } else { "&New Recording\tCtrl+N" }, cmd::NEW),
                    gap(),
                    line("&Rename", cmd::RENAME).when(one),
                    line("Show in &Finder", cmd::SHOW).when(one),
                    line("Move to &Trash\tDelete", cmd::TRASH).when(one),
                    gap(),
                    line("&Close\tCtrl+W", cmd::CLOSE),
                ],
            ),
            (
                "&Playback",
                vec![
                    line(if self.playing() { "Pause\tSpace" } else { "Play\tSpace" }, cmd::PLAY).when(one),
                    line("Ahead 15 Seconds", cmd::AHEAD).when(one),
                    line("Back 15 Seconds", cmd::BEHIND).when(one),
                ],
            ),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::NEW => match &self.live {
                Some(l) => l.r.end(),
                None => self.begin(),
            },
            cmd::RENAME => st.take_focus(NAME),
            cmd::SHOW => cx.cmd(Cmd::Reveal(self.at.clone().unwrap_or_default())),
            cmd::TRASH => self.trash(st),
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::PLAY => self.play(cx, st),
            cmd::AHEAD => self.seek(self.place() + 15.0),
            cmd::BEHIND => self.seek(self.place() - 15.0),
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            _ if key_down(VK_CONTROL) || key_down(VK_MENU) => return false,
            VK_SPACE => self.play(cx, st),
            VK_DELETE if self.live.is_none() => self.trash(st),
            VK_LEFT => self.seek(self.place() - 5.0),
            VK_RIGHT => self.seek(self.place() + 5.0),
            k @ (VK_UP | VK_DOWN) if self.live.is_none() => {
                let i = self.all.iter().position(|m| Some(&m.path) == self.at.as_ref()).unwrap_or(0);
                let i = if k == VK_UP { i.saturating_sub(1) } else { (i + 1).min(self.all.len().saturating_sub(1)) };
                self.select(self.all.get(i).map(|m| m.path.clone()));
                st.reveal(LIST, i as f32 * 54.0, i as f32 * 54.0 + 56.0);
            }
            _ => return false,
        }
        true
    }
}
