//! Photo Booth, in place of Camera. Its pictures and films go where that one puts them.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::files::{ending, free_name};
use crate::sys::clock as sys;
use crate::sys::record::{self, Camera, Seen, Trouble};
use crate::ui::kit::*;
use crate::ui::menu::Item;
use crate::ui::pics::Pics;
use player::clock;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Prefs {
    /// The one used last, by name.
    camera: String,
    /// Shown as in a mirror. What is saved is as others see it.
    mirror: bool,
    /// Count down from three first.
    wait: bool,
    films: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { camera: String::new(), mirror: true, wait: true, films: false }
    }
}

pub struct Booth {
    cam: Option<Camera>,
    why: Option<Trouble>,
    names: Vec<String>,
    prefs: Prefs,
    dir: String,
    now: Option<(ID2D1Bitmap1, (u32, u32))>,
    /// Since when a film is being made, and whether one is about to be.
    filming: Option<f64>,
    soon: bool,
    /// When the picture is taken that is being counted down to, and when one was last.
    due: Option<f64>,
    flash: f64,
    /// What has been taken, the newest first.
    near: Vec<String>,
    pics: Pics,
    tx: Sender<Vec<String>>,
    rx: Receiver<Vec<String>>,
    /// When to see whether there is a camera now.
    retry: f64,
    core: isize,
}

const TOP: f32 = 44.0;
const LOW: f32 = 104.0;

mod cmd {
    pub const TAKE: u32 = 1;
    pub const SHOW: u32 = 2;
    pub const CLOSE: u32 = 3;
    pub const MIRROR: u32 = 10;
    pub const WAIT: u32 = 11;
    pub const FULL: u32 = 12;
    pub const PHOTO: u32 = 13;
    pub const FILM: u32 = 14;
    /// One for each camera from here on.
    pub const CAMERA: u32 = 30;
}

fn prefs_path() -> PathBuf {
    config_dir().join("camera.json")
}

impl Booth {
    pub fn new(cx: &mut Ctx) -> Booth {
        let core = id(cx.core);
        let prefs: Prefs = std::fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        use windows::Win32::UI::Shell::*;
        let pictures = || folder::known(&FOLDERID_Pictures).map(|p| format!(r"{p}\Camera Roll"));
        let dir = folder::known(&FOLDERID_CameraRoll).or_else(pictures).unwrap_or_default();
        let (tx, rx) = channel();
        let mut b = Booth {
            cam: None,
            why: None,
            names: vec![],
            prefs,
            dir,
            now: None,
            filming: None,
            soon: false,
            due: None,
            flash: -1.0,
            near: vec![],
            pics: Pics::new(core, true),
            tx,
            rx,
            retry: 0.0,
            core,
        };
        b.look();
        b.open();
        b
    }

    fn open(&mut self) {
        // One after the other: a camera has room for a single visitor.
        self.cam = None;
        (self.cam, self.why, self.now) = (Some(Camera::open(&self.prefs.camera, self.core)), None, None);
        let (tx, core) = (self.tx.clone(), self.core);
        std::thread::spawn(move || {
            let _ = tx.send(record::cameras());
            core::wake(core);
        });
    }

    fn look(&mut self) {
        let when = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
        let kind = |p: &Path| matches!(ending(&p.to_string_lossy()).as_str(), "jpg" | "jpeg" | "png" | "heic" | "mp4" | "mov");
        let all = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| kind(p));
        let mut v: Vec<_> = all.filter_map(|p| Some((when(&p)?, p.to_string_lossy().into_owned()))).collect();
        v.sort_by(|a, b| b.cmp(a));
        self.near = v.into_iter().take(12).map(|p| p.1).collect();
    }

    fn keep(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(prefs_path(), serde_json::to_string_pretty(&self.prefs).unwrap_or_default());
    }

    /// Where the next one goes.
    fn path(&self, what: &str, ext: &str) -> String {
        let t = sys::local();
        let time = sys::time(&t, true).replace([':', '/'], ".");
        let name = format!("{what} on {}-{:02}-{:02} at {time}.{ext}", t.wYear, t.wMonth, t.wDay);
        let _ = std::fs::create_dir_all(&self.dir);
        format!(r"{}\{}", self.dir, free_name(&name, |n| Path::new(&self.dir).join(n).exists()))
    }

    /// The round button: take a picture, or begin or end a film.
    fn press(&mut self, now: f64) {
        if self.now.is_none() || self.soon {
            return;
        }
        if self.filming.take().is_some() {
            if let Some(c) = &self.cam {
                c.film(None);
            }
        } else if self.due.take().is_none() {
            // A second press before the count is over takes it back.
            self.due = Some(now + if self.prefs.wait { 3.0 } else { 0.0 });
        }
    }

    fn take(&mut self, now: f64) {
        let (films, Some(c)) = (self.prefs.films, &self.cam) else { return };
        if films {
            c.film(Some(&self.path("Movie", "mp4")));
            self.soon = true;
        } else {
            c.photo(&self.path("Photo", "jpg"));
            self.flash = now;
        }
    }

    fn low(&mut self, ui: &mut Ui) {
        let (w, y) = (ui.w, ui.h - LOW * 0.5);
        let white = |a: f32| Color::WHITE.alpha(a);
        let ready = self.now.is_some() && !self.soon;
        if self.filming.is_none() {
            let r = rect(20.0, y - 15.0, 150.0, 30.0);
            if let Some(i) = ui.segment(tag("kind"), r, &["Photo", "Movie"], self.prefs.films as usize) {
                (self.prefs.films, self.due) = (i == 1, None);
                self.keep();
                ui.again();
            }
            if ui.tool(rect(180.0, y - 16.0, 32.0, 32.0), Sym::Timer, "Countdown", self.prefs.wait, true).clicked {
                self.prefs.wait = !self.prefs.wait;
                self.keep();
                ui.again();
            }
        }
        let x = w * 0.5;
        let name = match (self.filming.is_some(), self.prefs.films) {
            (true, _) => "End Movie",
            (_, true) => "Start Movie",
            _ => "Take Photo",
        };
        let t = ui.touch(tag("take"), Rect::from_center(x, y, 64.0, 64.0), name);
        let dim = if ready { 1.0 } else { 0.35 };
        ui.c.circle(x, y, 31.0, white(0.95 * dim));
        ui.c.circle(x, y, 28.0, hex(0x17181b));
        let inner = if self.prefs.films { hex(0xf0443a) } else { Color::WHITE };
        let n = if t.down { 23.0 } else { 25.0 };
        if self.filming.is_some() {
            ui.c.fill_round(Rect::from_center(x, y, 24.0, 24.0), 5.0, inner);
        } else {
            ui.c.circle(x, y, n, inner.alpha(if t.hover { 0.88 } else { 1.0 } * dim));
        }
        if t.clicked {
            self.press(ui.cx.now);
            ui.again();
        }
        // The last few, which open in Preview or the player.
        let n = ((w * 0.5 - 60.0) / 72.0) as usize;
        for (i, p) in self.near.iter().take(n.min(5)).enumerate() {
            let r = rect(w - 20.0 - (i as f32 + 1.0) * 72.0 + 8.0, y - 24.0, 64.0, 48.0);
            let t = ui.touch(nth("taken", i), r, if i == 0 { "Newest" } else { "" });
            match self.pics.get(ui, p, 64.0) {
                Some(b) => {
                    let s = unsafe { b.GetSize() };
                    let k = (r.w / s.width).min(r.h / s.height);
                    ui.c.bitmap_round(
                        &b,
                        Rect::from_center(r.cx(), r.cy(), s.width * k, s.height * k),
                        5.0,
                        if t.hover { 0.8 } else { 1.0 },
                    );
                }
                None => ui.c.fill_round(r, 5.0, white(0.08)),
            }
            if t.clicked {
                ui.cx.cmd(Cmd::Open(p.clone()));
            }
        }
    }
}

impl App for Booth {
    fn spec(&self) -> Spec {
        // A picture of the usual shape fits exactly.
        Spec { look: Look::Tinted(0x17181b), bar: TOP, row: 22.0, ..Spec::sheet(800.0, 450.0 + TOP + LOW).least(560, 380) }
    }

    fn title(&self) -> String {
        "Photo Booth".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        let now = ui.cx.now;
        if self.due.is_some_and(|d| now >= d) {
            self.due = None;
            self.take(now);
        }
        // Nothing here follows the theme: what matters is the picture.
        (ui.th.dark, ui.th.ink, ui.th.knob) = (true, Color::WHITE, hex(0x5c606c));
        let white = |a: f32| Color::WHITE.alpha(a);
        let title = match self.filming {
            Some(t) => clock(now - t),
            None => "Photo Booth".into(),
        };
        ui.text(&title, rect(90.0, 11.0, ui.w - 180.0, 22.0), Style::new(13.0).semi().tabular().center(), white(0.92));
        let view = rect(0.0, TOP, ui.w, ui.h - TOP - LOW);
        ui.c.fill(view, Color::BLACK);
        if let Some((b, (w, h))) = &self.now {
            let k = (view.w / *w as f32).min(view.h / *h as f32);
            let r = Rect::from_center(view.cx(), view.cy(), *w as f32 * k, *h as f32 * k);
            let m = if self.prefs.mirror { [-k, 0.0, 0.0, k, r.right(), r.y] } else { [k, 0.0, 0.0, k, r.x, r.y] };
            ui.c.live(b, &m);
        }
        if let Some(t) = &self.why {
            let (a, b) = t.words("camera");
            ui.text(&a, rect(view.x + 40.0, view.cy() - 40.0, view.w - 80.0, 26.0), Style::new(17.0).semi().center(), white(0.9));
            ui.text(&b, rect(view.x + 40.0, view.cy() - 10.0, view.w - 80.0, 40.0), Style::new(13.0).center().wrapped(), white(0.6));
            if *t == Trouble::Denied && ui.button(Rect::from_center(view.cx(), view.cy() + 44.0, 150.0, 30.0), "Open Settings", Tone::Main)
            {
                ui.cx.cmd(Cmd::Open("ms-settings:privacy-webcam".into()));
            }
        }
        if let Some(d) = self.due {
            let n = (d - now).ceil().max(1.0);
            let r = Rect::from_center(view.cx(), view.cy(), 130.0, 130.0);
            ui.c.circle(r.cx(), r.cy(), 65.0, Color::BLACK.alpha(0.42));
            ui.text(&format!("{n}"), rect(r.x, r.cy() - 48.0, r.w, 96.0), Style::new(76.0).semi().center(), Color::WHITE);
        }
        if self.names.len() > 1 && self.filming.is_none() {
            let id = tag("cameras");
            let r = rect(ui.w - 44.0, 7.0, 32.0, 30.0);
            if ui.tool(r, Sym::Camera, "Cameras", false, true).clicked {
                let cur = self.names.iter().position(|n| *n == self.prefs.camera).unwrap_or(0);
                let items = self.names.iter().enumerate().map(|(i, n)| Item::new(n.clone(), Cmd::Pick(id, i)).checked(i == cur)).collect();
                ui.menu(r, true, items);
            }
            if let Some(i) = ui.picked(id) {
                self.prefs.camera = self.names[i].clone();
                self.keep();
                self.open();
            }
        }
        self.low(ui);
        let lit = 1.0 - (now - self.flash) / 0.35;
        if lit > 0.0 && lit <= 1.0 {
            ui.c.fill(view, white(lit as f32 * 0.85));
            ui.animate();
        }
    }

    fn again(&self) -> Option<f64> {
        if self.why == Some(Trouble::Nothing) {
            return Some((self.retry - now()).max(0.1));
        }
        self.due.map(|d| {
            let left = (d - now()).max(0.0);
            // To the next number, and then to the picture.
            (left - (left.ceil() - 1.0)).max(0.02)
        })
    }

    fn poll(&mut self, cx: &mut Ctx, st: &mut State) -> bool {
        let mut any = self.pics.poll();
        let hidden = unsafe { IsIconic(hw(st.hwnd)).as_bool() };
        while let Some(s) = self.cam.as_ref().and_then(|c| c.rx.try_recv().ok()) {
            match s {
                Seen::Picture => {
                    let Some(px) = self.cam.as_ref().and_then(|c| c.take()).filter(|_| !hidden) else { continue };
                    let size = (px.w, px.h);
                    // The same bitmap is used for all of them.
                    let same = self.now.as_ref().filter(|n| n.1 == size).map(|n| n.0.clone());
                    let done = same.is_some_and(|b| unsafe { b.CopyFromMemory(None, px.data.as_ptr() as _, px.w * 4) }.is_ok());
                    if !done {
                        self.now = image::to_bitmap(&px, &cx.gpu).ok().map(|b| (b, size));
                    }
                }
                Seen::Rolling => (self.soon, self.filming) = (false, Some(now())),
                Seen::Photo(p) | Seen::Film(p) => {
                    crate::log!("taken: {p}");
                    shell::note_recent(&p);
                    self.look();
                }
                Seen::Failed(t) => {
                    (self.filming, self.soon, self.due) = (None, false, None);
                    if matches!(t, Trouble::Other(_)) && self.now.is_some() {
                        st.ask(Alert {
                            about: 1,
                            title: "It could not be saved".into(),
                            text: t.words("camera").1,
                            buttons: vec![("OK".into(), Tone::Main)],
                            ..Default::default()
                        });
                    } else {
                        (self.why, self.now, self.retry) = (Some(t), None, now() + 3.0);
                    }
                }
            }
            any = true;
        }
        while let Ok(n) = self.rx.try_recv() {
            self.names = n;
            any = true;
        }
        if self.why == Some(Trouble::Nothing) && now() >= self.retry {
            // Somebody may have plugged one in.
            self.retry = now() + 3.0;
            self.open();
        }
        any
    }

    fn menus(&self) -> Menus {
        let take = match (self.filming.is_some(), self.prefs.films) {
            (true, _) => "End &Movie\tSpace",
            (_, true) => "Start &Movie\tSpace",
            _ => "&Take Photo\tSpace",
        };
        let mut view = vec![
            line("&Photo", cmd::PHOTO).ticked(!self.prefs.films).when(self.filming.is_none()),
            line("M&ovie", cmd::FILM).ticked(self.prefs.films).when(self.filming.is_none()),
            gap(),
            line("&Mirror", cmd::MIRROR).ticked(self.prefs.mirror),
            line("&Countdown", cmd::WAIT).ticked(self.prefs.wait),
            line("&Full Screen\tCtrl+F", cmd::FULL),
        ];
        if self.names.len() > 1 {
            view.push(gap());
            view.extend(self.names.iter().enumerate().map(|(i, n)| line(n, cmd::CAMERA + i as u32).ticked(*n == self.prefs.camera)));
        }
        vec![
            (
                "&File",
                vec![
                    line(take, cmd::TAKE).when(self.now.is_some()),
                    gap(),
                    line("&Show Pictures in Finder", cmd::SHOW),
                    line("&Close\tCtrl+W", cmd::CLOSE),
                ],
            ),
            ("&View", view),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::TAKE => self.press(cx.now),
            cmd::SHOW => match self.near.first() {
                Some(p) => cx.cmd(Cmd::Reveal(p.clone())),
                None => cx.cmd(Cmd::Open(self.dir.clone())),
            },
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::MIRROR => self.prefs.mirror = !self.prefs.mirror,
            cmd::WAIT => self.prefs.wait = !self.prefs.wait,
            cmd::FULL => cx.cmd(Cmd::Full(st.hwnd)),
            cmd::PHOTO | cmd::FILM => self.prefs.films = n == cmd::FILM,
            n => {
                if let Some(c) = self.names.get((n - cmd::CAMERA) as usize).cloned() {
                    self.prefs.camera = c;
                    self.open();
                }
            }
        }
        self.keep();
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            _ if key_down(VK_CONTROL) || key_down(VK_MENU) => return false,
            VK_SPACE | VK_RETURN => self.press(cx.now),
            VK_ESCAPE if self.due.is_some() => self.due = None,
            VK_ESCAPE if st.full => cx.cmd(Cmd::Full(st.hwnd)),
            _ => return false,
        }
        true
    }

    fn leave(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        // A film that is being made is finished first.
        self.cam = None;
        true
    }

    fn ending(&mut self) {
        self.cam = None;
    }
}
