//! The player for films and music, in place of Media Player.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::files::{ending, file_name, natural, parent};
use crate::logic::pixels::Pixels;
use crate::logic::subs;
use crate::sys::film::{Film, Said};
use crate::sys::mediakeys::{Keys, Press};
use crate::ui::kit::*;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub const FILMS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "3gp", "3g2", "ts", "m2ts", "mts", "asf"];
pub const MUSIC: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "wma", "ogg", "opus", "aif", "aiff"];

pub fn takes(path: &str) -> bool {
    let e = ending(path);
    FILMS.contains(&e.as_str()) || MUSIC.contains(&e.as_str())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Prefs {
    volume: f32,
    muted: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { volume: 1.0, muted: false }
    }
}

/// What is known about a piece of music.
struct Tags {
    title: String,
    artist: String,
    cover: Option<Pixels>,
}

pub struct Player {
    path: String,
    film: Option<Film>,
    broken: Option<String>,
    /// Everything of this kind in the same folder.
    near: Vec<String>,
    size: Option<(f32, f32)>,
    /// A new size for the window, to fit what has been opened.
    fit: Option<(f32, f32)>,
    tags: Option<Tags>,
    cover: Option<ID2D1Bitmap1>,
    lines: Vec<subs::Line>,
    words: bool,
    prefs: Prefs,
    speed: f64,
    repeat: bool,
    /// When the pointer moved last, and where it was.
    stirred: (f64, (f32, f32)),
    shown: bool,
    /// The place being looked for with the knob, and whether it went on before.
    scrub: Option<(f32, bool)>,
    /// Nothing inside, where Windows has no such thing.
    keys: Option<Option<Keys>>,
    told: Option<bool>,
    tx: Sender<(String, Tags)>,
    rx: Receiver<(String, Tags)>,
    core: isize,
    top: bool,
}

const TOP: f32 = 44.0;
const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

mod cmd {
    pub const OPEN: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const SHOW: u32 = 3;
    pub const SUBS: u32 = 4;
    pub const OPEN_WITH: u32 = 5;
    pub const PLAY: u32 = 10;
    pub const AHEAD: u32 = 11;
    pub const BEHIND: u32 = 12;
    pub const NEXT: u32 = 13;
    pub const BACK: u32 = 14;
    pub const REPEAT: u32 = 15;
    pub const LOUDER: u32 = 16;
    pub const SOFTER: u32 = 17;
    pub const MUTE: u32 = 18;
    pub const SPEED: u32 = 20;
    pub const FULL: u32 = 30;
    pub const FIT: u32 = 31;
    pub const WORDS: u32 = 32;
    pub const FLOAT: u32 = 33;
}

fn prefs_path() -> std::path::PathBuf {
    config_dir().join("player.json")
}

/// "1:02:03" or "2:03".
pub(super) fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl Player {
    pub fn new(cx: &mut Ctx, what: &str) -> Player {
        let (tx, rx) = channel();
        let prefs: Prefs = std::fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mut p = Player {
            path: String::new(),
            film: None,
            broken: None,
            near: vec![],
            size: None,
            fit: None,
            tags: None,
            cover: None,
            lines: vec![],
            words: true,
            prefs,
            speed: 1.0,
            repeat: false,
            stirred: (now(), (0.0, 0.0)),
            shown: true,
            scrub: None,
            keys: None,
            told: None,
            tx,
            rx,
            core: id(cx.core),
            top: false,
        };
        if !what.is_empty() {
            p.open(cx, what);
        }
        p
    }

    fn is_music(&self) -> bool {
        MUSIC.contains(&ending(&self.path).as_str()) || self.film.is_some() && self.size.is_none() && self.tags.is_some()
    }

    fn open(&mut self, cx: &mut Ctx, path: &str) {
        self.path = path.into();
        (self.film, self.broken, self.size, self.tags, self.cover, self.told) = (None, None, None, None, None, None);
        self.lines.clear();
        match Film::open(&cx.gpu, path, self.core) {
            Ok(f) => {
                f.volume(self.prefs.volume, self.prefs.muted);
                f.repeat(self.repeat);
                f.speed(self.speed);
                self.film = Some(f);
            }
            Err(e) => {
                crate::log!("player: {e}");
                self.broken =
                    Some("This edition of Windows has nothing to play films and music with. The Media Feature Pack adds it.".into());
            }
        }
        shell::note_recent(path);
        // Subtitles of the same name come along.
        let stem = path.rsplit_once('.').map_or(path, |p| p.0);
        for e in ["srt", "vtt"] {
            let f = format!("{stem}.{e}");
            if std::path::Path::new(&f).is_file() {
                self.read_subs(&f);
            }
        }
        if MUSIC.contains(&ending(path).as_str()) {
            let (tx, core, p) = (self.tx.clone(), self.core, path.to_string());
            std::thread::spawn(move || {
                unsafe {
                    use windows::Win32::System::Com::*;
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                }
                let [title, artist] = shell::texts(&p, ["System.Title", "System.Music.Artist"]);
                let name = file_name(&p);
                let title = title.filter(|t| !t.is_empty()).unwrap_or_else(|| name.rsplit_once('.').map_or(name, |n| n.0).to_string());
                let cover = shell::thumbnail_only(&p, 600).filter(|c| c.w > 64);
                let _ = tx.send((p, Tags { title, artist: artist.unwrap_or_default(), cover }));
                core::wake(core);
            });
        }
        if !self.near.iter().any(|n| n.eq_ignore_ascii_case(path)) {
            let kind = if MUSIC.contains(&ending(path).as_str()) { MUSIC } else { FILMS };
            self.near = std::fs::read_dir(parent(path).unwrap_or_default())
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| f.path().to_string_lossy().into_owned())
                .filter(|f| kind.contains(&ending(f).as_str()))
                .collect();
            self.near.sort_by(|a, b| natural(file_name(a), file_name(b)));
        }
    }

    fn read_subs(&mut self, path: &str) {
        if let Ok(b) = std::fs::read(path) {
            self.lines = subs::parse(&crate::logic::encoding::decode(&b, |b| String::from_utf8_lossy(b).into_owned()).0);
            self.words = true;
        }
    }

    fn step(&mut self, cx: &mut Ctx, by: isize) {
        let Some(at) = self.near.iter().position(|n| n.eq_ignore_ascii_case(&self.path)) else { return };
        if let Some(p) = at.checked_add_signed(by).and_then(|i| self.near.get(i)).cloned() {
            self.open(cx, &p);
        }
    }

    fn playing(&self) -> bool {
        self.film.as_ref().is_some_and(|f| f.playing())
    }

    fn toggle(&mut self) {
        if let Some(f) = &self.film {
            f.play(!f.playing());
        }
        self.stirred.0 = now();
    }

    fn jump(&mut self, by: f64) {
        if let Some(f) = &self.film {
            f.seek(f.at() + by);
        }
        self.stirred.0 = now();
    }

    fn louder(&mut self, by: f32) {
        self.prefs.volume = (self.prefs.volume + by).clamp(0.0, 1.0);
        self.prefs.muted = false;
        self.set_volume();
    }

    fn set_volume(&mut self) {
        if let Some(f) = &self.film {
            f.volume(self.prefs.volume, self.prefs.muted);
        }
        self.stirred.0 = now();
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(prefs_path(), serde_json::to_string_pretty(&self.prefs).unwrap_or_default());
    }

    /// The panel with everything to control it.
    fn panel(&mut self, ui: &mut Ui, b: Rect) {
        let white = |a: f32| Color::WHITE.alpha(a);
        ui.touch(tag("panel"), b, "");
        ui.c.fill_round(b, 20.0, hex(0x1c1d21).alpha(0.82));
        ui.c.stroke_round(b, 20.0, 1.0 / ui.c.scale(), white(0.20));
        let th = ui.th;
        ui.th.ink = Color::WHITE;
        let y = b.y + 9.0;
        let c = b.cx();
        let on = self.playing();
        let many = self.near.len() > 1;
        let tool = |ui: &mut Ui, x: f32, n: f32, s: Sym, name: &str, able: bool| {
            ui.tool(rect(x - n * 0.5, y + 19.0 - n * 0.5, n, n), s, name, false, able).clicked
        };
        if tool(ui, c, 38.0, if on { Sym::Pause } else { Sym::Play }, if on { "Pause" } else { "Play" }, true) {
            self.toggle();
        }
        if tool(ui, c - 46.0, 32.0, Sym::Previous, "Back 10 Seconds", true) {
            self.jump(-10.0);
        }
        if tool(ui, c + 46.0, 32.0, Sym::Next, "Ahead 10 Seconds", true) {
            self.jump(10.0);
        }
        if many && b.w > 400.0 {
            if tool(ui, c - 84.0, 28.0, Sym::Left, "Previous One", true) {
                self.step(ui.cx, -1);
            }
            if tool(ui, c + 84.0, 28.0, Sym::Right, "Next One", true) {
                self.step(ui.cx, 1);
            }
        }
        if tool(ui, b.right() - 26.0, 30.0, Sym::Full, "Full Screen", true) {
            ui.cx.cmd(Cmd::Full(ui.st.hwnd));
        }
        // Loudness, with a knob as in the menu bar.
        let sym = match self.prefs.volume {
            _ if self.prefs.muted => Sym::Mute,
            v if v < 0.01 => Sym::Volume0,
            v if v < 0.5 => Sym::Volume1,
            _ => Sym::Volume2,
        };
        if tool(ui, b.x + 26.0, 30.0, sym, "Mute", true) {
            self.prefs.muted = !self.prefs.muted;
            self.set_volume();
        }
        let v = if self.prefs.muted { 0.0 } else { self.prefs.volume };
        let most = c - 68.0 - if many && b.w > 400.0 { 36.0 } else { 0.0 } - (b.x + 44.0);
        if most > 44.0 {
            if let Some(v) = track(ui, tag("volume"), rect(b.x + 44.0, y + 7.0, most.min(78.0), 24.0), "Volume", v) {
                (self.prefs.volume, self.prefs.muted) = (v, false);
                self.set_volume();
            }
        }
        // Where it is.
        if let Some(f) = &self.film {
            let (at, all) = (f.at(), f.length());
            let share = self.scrub.map_or(if all > 0.0 { (at / all) as f32 } else { 0.0 }, |s| s.0);
            let shown = share as f64 * all;
            let st = Style::new(11.0).tabular();
            let ly = b.y + 47.0;
            ui.text(&clock(shown), rect(b.x + 12.0, ly, 52.0, 20.0), st.right(), white(0.8));
            ui.text(&format!("−{}", clock(all - shown)), rect(b.right() - 64.0, ly, 52.0, 20.0), st, white(0.8));
            let bar = rect(b.x + 66.0, ly - 2.0, b.w - 132.0, 24.0);
            if let Some(v) = track(ui, tag("place"), bar, "Position", share) {
                if self.scrub.is_none() {
                    self.scrub = Some((v, f.playing()));
                    f.play(false);
                }
                let moved = self.scrub.is_some_and(|s| (s.0 - v).abs() > 0.0005);
                if moved || ui.st.from == ui.st.pos {
                    f.seek(v as f64 * all);
                }
                self.scrub = self.scrub.map(|s| (v, s.1));
            } else if let Some((v, went)) = self.scrub.take() {
                f.seek(v as f64 * all);
                f.play(went);
            }
        }
        ui.th = th;
    }
}

/// A thin line with a knob, white on dark.
fn track(ui: &mut Ui, id: Id, r: Rect, name: &str, v: f32) -> Option<f32> {
    let t = ui.touch(id, r, name);
    let l = rect(r.x + 6.0, r.cy() - 2.0, r.w - 12.0, 4.0);
    let moved = (t.down || t.clicked).then(|| clamp01((ui.st.pos.0 - l.x) / l.w));
    let v = clamp01(moved.unwrap_or(v));
    ui.c.fill_round(l, 2.0, Color::WHITE.alpha(0.25));
    ui.c.fill_round(rect(l.x, l.y, l.w * v, l.h), 2.0, Color::WHITE.alpha(0.9));
    ui.c.circle(l.x + l.w * v, l.cy(), if t.hover || t.down { 6.5 } else { 5.0 }, Color::WHITE);
    moved
}

impl App for Player {
    fn spec(&self) -> Spec {
        let size = if self.is_music() { (420.0, 480.0) } else { (760.0, 428.0) };
        Spec { look: Look::Tinted(0x000000), bar: TOP, row: 22.0, ..Spec::sheet(size.0, size.1).least(320, 180) }
    }

    fn title(&self) -> String {
        match &self.tags {
            Some(t) => t.title.clone(),
            None if self.path.is_empty() => "QuickTime Player".into(),
            None => file_name(&self.path).to_string(),
        }
    }

    fn about(&self) -> Option<&str> {
        Some(&self.path)
    }

    fn bald(&self) -> bool {
        !self.shown
    }

    fn resized(&mut self) -> Option<(f32, f32)> {
        self.fit.take()
    }

    fn view(&mut self, ui: &mut Ui) {
        let (w, h) = (ui.w, ui.h);
        if self.keys.is_none() && self.film.is_some() {
            self.keys = Some(Keys::new(ui.st.hwnd, self.core).inspect_err(|e| crate::log!("media keys: {e}")).ok());
        }
        if self.stirred.1 != ui.st.pos {
            self.stirred = (ui.cx.now, ui.st.pos);
        }
        let on = self.playing();
        if let Some(k) = self.keys.iter().flatten().next().filter(|_| self.told != Some(on)) {
            if self.told.is_none() {
                let (t, a) = self.tags.as_ref().map_or((self.title(), String::new()), |t| (t.title.clone(), t.artist.clone()));
                k.show(&t, &a, !self.is_music(), self.near.len() > 1);
            }
            k.playing(on);
            self.told = Some(on);
        }
        let music = self.is_music();
        // Nothing is in the way while a film plays and nobody asks for anything.
        self.shown = music || !on || self.scrub.is_some() || ui.cx.now - self.stirred.0 < 2.4 || !ui.st.active && !ui.st.full;
        let whole = rect(0.0, 0.0, w, h);
        let t = ui.touch(tag("film"), whole, "Film");
        if !self.shown {
            ui.shape(PCWSTR::null());
        }
        if t.double {
            ui.cx.cmd(Cmd::Full(ui.st.hwnd));
            // The first of the two clicks has already stopped it.
            self.toggle();
        } else if t.clicked && self.film.is_some() {
            self.toggle();
        }
        let gpu = ui.cx.gpu.clone();
        let round = if ui.st.full { 0.0 } else { RADIUS };
        if let (Some(f), Some(s)) = (&mut self.film, self.size) {
            if let Some(b) = f.picture(&gpu) {
                let k = (w / s.0).min(h / s.1);
                let r = Rect::from_center(w * 0.5, h * 0.5, s.0 * k, s.1 * k);
                // Where it reaches the corners of the window, it is as round as they are.
                if r.w > w - 1.0 && r.h > h - 1.0 && round > 0.0 {
                    ui.c.bitmap_round(&b, r, round, 1.0);
                } else {
                    ui.c.bitmap(&b, r, 1.0);
                }
            }
        }
        if music {
            if let (None, Some(px)) = (&self.cover, self.tags.as_ref().and_then(|t| t.cover.as_ref())) {
                self.cover = image::to_bitmap(px, &gpu).ok();
            }
            let n = (w - 120.0).min(h - 230.0).clamp(80.0, 420.0);
            let r = Rect::from_center(w * 0.5, 50.0 + n * 0.5, n, n);
            match &self.cover {
                Some(c) => {
                    ui.c.bitmap_round(c, whole, round, 0.22);
                    ui.c.bitmap_round(c, r, 16.0, 1.0);
                }
                None => {
                    ui.c.fill_round(r, 16.0, hex(0x26282e));
                    ui.c.symbol(Sym::Music, r.inset(n * 0.3, n * 0.3), Color::WHITE.alpha(0.35));
                }
            }
            let (title, artist) = self.tags.as_ref().map_or((self.title(), ""), |t| (t.title.clone(), t.artist.as_str()));
            ui.text(&title, rect(24.0, r.bottom() + 16.0, w - 48.0, 24.0), Style::new(17.0).semi().center(), Color::WHITE);
            ui.text(artist, rect(24.0, r.bottom() + 40.0, w - 48.0, 20.0), Style::new(13.0).center(), Color::WHITE.alpha(0.65));
        }
        if let (true, Some(f)) = (self.words && !self.lines.is_empty(), &self.film) {
            if let Some(s) = subs::at(&self.lines, f.at()) {
                let st = Style::new((h * 0.045).clamp(14.0, 40.0)).semi().center().wrapped();
                let (tw, tall) = ui.c.measure(s, st, w * 0.84);
                let up = if self.shown { 104.0 } else { h * 0.06 };
                let r = Rect::from_center(w * 0.5, h - up - tall * 0.5, tw + 22.0, tall + 8.0);
                ui.c.fill_round(r, 8.0, Color::BLACK.alpha(0.55));
                ui.text(s, r.inset(0.0, 4.0), st, Color::WHITE);
            }
        }
        if let Some(s) = &self.broken {
            ui.text(s, whole.inset(50.0, 60.0), Style::new(14.0).center().wrapped(), Color::WHITE.alpha(0.8));
        } else if self.path.is_empty() {
            ui.text(
                "Drop a film or music here",
                rect(0.0, h * 0.5 - 40.0, w, 26.0),
                Style::new(17.0).semi().center(),
                Color::WHITE.alpha(0.8),
            );
            let bw = ui.button_width("Open…");
            if ui.button(rect((w - bw) * 0.5, h * 0.5, bw, 30.0), "Open…", Tone::Main) {
                self.command(ui.cx, ui.st, cmd::OPEN);
            }
        }
        if self.shown {
            if !ui.st.full && !music {
                ui.c.fade_down(rect(0.0, 0.0, w, TOP), Color::BLACK.alpha(0.55), Color::BLACK.alpha(0.0));
            }
            ui.text(&self.title(), rect(90.0, 11.0, w - 180.0, 22.0), Style::new(13.0).semi().center(), Color::WHITE.alpha(0.92));
            if self.film.is_some() {
                let pw = (w - 40.0).min(440.0);
                self.panel(ui, rect((w - pw) * 0.5, h - 78.0 - if music { 14.0 } else { 18.0 }, pw, 78.0));
            }
        }
        if on && self.size.is_some() {
            ui.animate();
        }
    }

    fn again(&self) -> Option<f64> {
        // Films are drawn all the time anyway, and for music this is enough.
        self.playing().then_some(0.25)
    }

    fn poll(&mut self, cx: &mut Ctx, _: &mut State) -> bool {
        let mut any = false;
        while let Some(s) = self.film.as_ref().and_then(|f| f.rx.try_recv().ok()) {
            any = true;
            match s {
                Said::Known => {
                    self.size = self.film.as_ref().and_then(|f| f.size());
                    if let Some(s) = self.size {
                        // As large as it is, but never more than most of the screen.
                        let m = cx.focus_monitor();
                        let (mw, mh) = (m.work.w() as f32 / m.scale * 0.8, m.work.h() as f32 / m.scale * 0.8);
                        let k = (mw / s.0).min(mh / s.1).min(1.0 / m.scale.min(1.0)).min(1280.0 / s.0);
                        self.fit = Some(((s.0 * k).max(320.0), (s.1 * k).max(180.0)));
                    }
                }
                Said::Failed(n) => {
                    self.film = None;
                    self.broken = Some(format!(
                        "Windows cannot play this file ({n}). If it is a film in a rare format, an extension from the Microsoft Store may help."
                    ));
                    break;
                }
                Said::Ended if !self.repeat && self.is_music() => self.step(cx, 1),
                _ => {}
            }
        }
        while let Ok((p, t)) = self.rx.try_recv() {
            if p == self.path {
                (self.tags, self.told, any) = (Some(t), None, true);
            }
        }
        while let Some(p) = self.keys.iter().flatten().next().and_then(|k| k.rx.try_recv().ok()) {
            any = true;
            match p {
                Press::Next => self.step(cx, 1),
                Press::Previous => self.step(cx, -1),
                p => {
                    if let Some(f) = &self.film {
                        f.play(p == Press::Play);
                    }
                }
            }
        }
        any
    }

    fn wheel(&mut self, _: &mut Ctx, _: &mut State, d: f32) -> bool {
        self.louder(d * 0.05);
        true
    }

    fn dropped(&mut self, cx: &mut Ctx, _: &mut State, files: Vec<String>) {
        for f in files {
            if matches!(ending(&f).as_str(), "srt" | "vtt") {
                self.read_subs(&f);
            } else if self.path.is_empty() {
                self.open(cx, &f);
            } else {
                cx.cmd(Cmd::Another(f));
            }
        }
    }

    fn chosen(&mut self, cx: &mut Ctx, st: &mut State, _: u32, paths: Vec<String>) {
        self.dropped(cx, st, paths);
    }

    fn menus(&self) -> Menus {
        let some = self.film.is_some();
        let many = self.near.len() > 1;
        let mut play = vec![
            line(if self.playing() { "Pause\tSpace" } else { "Play\tSpace" }, cmd::PLAY).when(some),
            line("Ahead 10 Seconds", cmd::AHEAD).when(some),
            line("Back 10 Seconds", cmd::BEHIND).when(some),
            gap(),
            line("&Next\tCtrl+Right", cmd::NEXT).when(many),
            line("Pre&vious\tCtrl+Left", cmd::BACK).when(many),
            line("&Repeat\tCtrl+R", cmd::REPEAT).ticked(self.repeat),
            gap(),
            line("&Louder", cmd::LOUDER),
            line("&Softer", cmd::SOFTER),
            line("&Mute", cmd::MUTE).ticked(self.prefs.muted),
            gap(),
        ];
        play.extend(SPEEDS.iter().enumerate().map(|(i, s)| line(&format!("{s}× Speed"), cmd::SPEED + i as u32).ticked(self.speed == *s)));
        vec![
            (
                "&File",
                vec![
                    line("&Open…\tCtrl+O", cmd::OPEN),
                    line("Open &Subtitles…", cmd::SUBS).when(some),
                    gap(),
                    line("&Close\tCtrl+W", cmd::CLOSE),
                    line("Show in &Finder", cmd::SHOW).when(some),
                    line("Open &With…", cmd::OPEN_WITH).when(!self.path.is_empty()),
                ],
            ),
            (
                "&View",
                vec![
                    line("&Full Screen\tCtrl+F", cmd::FULL),
                    line("&Actual Size\tCtrl+0", cmd::FIT).when(self.size.is_some()),
                    line("&Subtitles", cmd::WORDS).ticked(self.words && !self.lines.is_empty()).when(!self.lines.is_empty()),
                    line("Float on &Top", cmd::FLOAT).ticked(self.top),
                ],
            ),
            ("&Playback", play),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::OPEN | cmd::SUBS => {
                let list = |v: &[&str]| v.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
                let kinds = if n == cmd::SUBS {
                    vec![("Subtitles".to_string(), "*.srt;*.vtt".to_string())]
                } else {
                    vec![("Films and music".into(), format!("{};{}", list(FILMS), list(MUSIC))), ("All files".into(), "*.*".into())]
                };
                let dir = parent(&self.path).unwrap_or_default().into();
                cx.cmd(Cmd::Choose(dialogs::Ask { win: st.hwnd, about: n, dir, kinds, ..Default::default() }));
            }
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::SHOW => cx.cmd(Cmd::Reveal(self.path.clone())),
            cmd::OPEN_WITH => shell::open(&self.path, None, Some("openas")),
            cmd::PLAY => self.toggle(),
            cmd::AHEAD => self.jump(10.0),
            cmd::BEHIND => self.jump(-10.0),
            cmd::NEXT => self.step(cx, 1),
            cmd::BACK => self.step(cx, -1),
            cmd::REPEAT => {
                self.repeat = !self.repeat;
                if let Some(f) = &self.film {
                    f.repeat(self.repeat);
                }
            }
            cmd::LOUDER => self.louder(0.1),
            cmd::SOFTER => self.louder(-0.1),
            cmd::MUTE => {
                self.prefs.muted = !self.prefs.muted;
                self.set_volume();
            }
            cmd::FULL => cx.cmd(Cmd::Full(st.hwnd)),
            cmd::FIT => {
                let k = cx.monitor_of(st.hwnd).scale;
                self.fit = self.size.map(|s| (s.0 / k, s.1 / k));
            }
            cmd::WORDS => self.words = !self.words,
            cmd::FLOAT => {
                self.top = !self.top;
                super::stickies::float(st.hwnd, self.top);
            }
            n if (cmd::SPEED..cmd::SPEED + SPEEDS.len() as u32).contains(&n) => {
                self.speed = SPEEDS[(n - cmd::SPEED) as usize];
                if let Some(f) = &self.film {
                    f.speed(self.speed);
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        if key_down(VK_CONTROL) || key_down(VK_MENU) {
            return false;
        }
        match VIRTUAL_KEY(vk as u16) {
            VK_SPACE | VK_K => self.toggle(),
            VK_RIGHT => self.jump(5.0),
            VK_LEFT => self.jump(-5.0),
            VK_L => self.jump(10.0),
            VK_J => self.jump(-10.0),
            VK_UP => self.louder(0.05),
            VK_DOWN => self.louder(-0.05),
            VK_M => self.command(cx, st, cmd::MUTE),
            VK_F | VK_F11 => cx.cmd(Cmd::Full(st.hwnd)),
            VK_ESCAPE if st.full => cx.cmd(Cmd::Full(st.hwnd)),
            VK_HOME => {
                if let Some(f) = &self.film {
                    f.seek(0.0);
                }
            }
            _ => return false,
        }
        true
    }
}
