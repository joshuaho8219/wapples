//! AirPods on the screen: a panel that hangs from their icon in the menu bar, and a card that says when they are
//! near, have been connected, or run low.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::pods::aap::{set, yes, Mode};
use crate::logic::pods::beacon::Level;
use crate::logic::pods::helper::Helper;
use crate::logic::pods::pictures::{self, View};
use crate::logic::pods::state::{Card as About, Link, Order, Pair, Reach};
use crate::logic::pods::{can, Look};
use crate::ui::bar::HEIGHT;
use crate::ui::behind::Behind;
use crate::ui::menu::on_accent;
use crate::ui::window::{grab, Kind, Window};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

/// Pictures that have been drawn, by what they show and how large.
#[derive(Default)]
pub struct Pictures(HashMap<(Look, View, u32), Option<ID2D1Bitmap1>>);

impl Pictures {
    pub fn get(&mut self, gpu: &Gpu, look: Look, view: View, px: u32) -> Option<ID2D1Bitmap1> {
        let make = || image::to_bitmap(&pictures::draw(look, view, px), gpu).ok();
        self.0.entry((look, view, px)).or_insert_with(make).clone()
    }

    /// Draw one into a square.
    pub fn draw(&mut self, gpu: &Gpu, c: &Canvas, look: Look, view: View, r: Rect, opacity: f32) {
        let r = r.snap(c.scale());
        if let Some(b) = self.get(gpu, look, view, (r.w * c.scale()).round().max(1.0) as u32) {
            c.bitmap(&b, r, opacity);
        }
    }
}

pub fn sign(m: Mode) -> Sym {
    match m {
        Mode::Off => Sym::ModeOff,
        Mode::Cancel => Sym::ModeCancel,
        Mode::Transparent => Sym::ModeClear,
        Mode::Adaptive => Sym::ModeAdaptive,
    }
}

/// What they look like as a symbol.
pub fn symbol(p: &Pair) -> Sym {
    if p.model().look == Look::Max {
        Sym::Headphones
    } else {
        Sym::Pods
    }
}

/// The batteries that are known of, and what each belongs to.
pub fn batteries(p: &Pair) -> Vec<(&'static str, Level)> {
    let all = [("", p.whole), ("L", p.left), ("R", p.right), ("Case", p.case)];
    all.into_iter().filter_map(|(n, l)| Some((n, l?))).collect()
}

const SMALL: Style = Style::new(11.5).medium().tabular();

/// One battery in a line: what it is of, how full it is, and a picture of that. Returns how wide that is, which can
/// be found out without drawing anything.
fn battery(c: Option<&Canvas>, gpu: &Gpu, x: f32, cy: f32, (name, l): (&str, Level), ink: Color, pictured: bool) -> f32 {
    let mut at = x;
    let mut word = |s: &str, ink: Color| {
        let w = canvas::text_width(gpu, s, SMALL).ceil();
        if let Some(c) = c {
            c.text(s, rect(at, cy - 9.0, w + 2.0, 18.0), SMALL, ink);
        }
        at += w + 3.0;
    };
    if !name.is_empty() {
        word(name, ink.alpha(0.6));
    }
    word(&format!("{}%", l.percent), ink);
    if !pictured && !l.charging {
        return at - 3.0 - x;
    }
    if let Some(c) = c {
        cell(c, rect(at, cy - 4.5, 17.0, 9.0), l, ink);
    }
    at + 20.0 - x
}

/// A battery this full.
pub fn cell(c: &Canvas, b: Rect, l: Level, ink: Color) {
    c.stroke_round(b, b.h / 3.0, 1.0, ink.alpha(0.5));
    c.fill_round(rect(b.right() + 0.8, b.cy() - 1.8, 1.5, 3.6), 0.7, ink.alpha(0.5));
    let inner = b.inset(1.7, 1.7);
    let col = match l {
        Level { charging: true, .. } => hex(0x34c77b),
        Level { percent: ..=20, .. } => hex(0xf2545b),
        _ => ink,
    };
    c.fill_round(Rect { w: (inner.w * l.percent as f32 / 100.0).max(1.6), ..inner }, 1.7, col);
    if l.charging {
        c.symbol(Sym::Bolt, Rect::from_center(b.cx(), b.cy(), 8.5, 8.5), if ink.luma() > 0.5 { Color::WHITE } else { hex(0x111217) });
    }
}

/// All of them beside each other, with pictures if there is room for those.
pub fn battery_row(c: &Canvas, gpu: &Gpu, r: Rect, p: &Pair, ink: Color) {
    let all = batteries(p);
    let wide: f32 = all.iter().map(|b| battery(None, gpu, 0.0, 0.0, *b, ink, true) + 10.0).sum();
    let mut x = r.x;
    for b in all {
        x += battery(Some(c), gpu, x, r.cy(), b, ink, wide <= r.w + 10.0) + 10.0;
    }
}

/// How they are connected, in a word or two.
pub fn link(p: &Pair) -> &str {
    match p.link {
        _ if !p.trouble.is_empty() => "Could not connect",
        Link::Away => "Not Connected",
        Link::Near => "Near This PC",
        Link::Connecting => "Connecting…",
        Link::Connected => "Connected",
    }
}

// ---- The panel ---------------------------------------------------------------------------------------

const WIDTH: f32 = 316.0;
const EDGE: f32 = 36.0;
const GAP: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Head,
    Mode(Mode),
    Adapt,
    Aware,
    Own,
    /// What it takes to change anything about them.
    Full,
    Link,
    More,
}

pub struct Panel {
    win: Window,
    back: Behind,
    address: u64,
    /// The plates of glass, and what can be clicked on them.
    plates: Vec<Rect>,
    spots: Vec<(What, Rect)>,
    open: Spring,
    seed: Rect,
    hover: Option<What>,
    press: Option<What>,
    art: Pictures,
    dirty: bool,
}

impl Panel {
    pub fn new(cx: &mut Ctx, anchor: IRect) -> Option<Panel> {
        let address = cx.status.pods.first()?.address;
        let m = cx.monitor_at(anchor.l, anchor.t);
        let k = m.scale;
        let h = 92.0 + 96.0 + 46.0 + 62.0 + 46.0 + GAP * 4.0;
        let (pw, ph) = (((WIDTH + EDGE * 2.0) * k) as i32, ((h + EDGE * 2.0) * k) as i32);
        let e = (EDGE * k) as i32;
        let x = ((anchor.l + anchor.r) / 2 - pw / 2).min(m.rect.r - pw + e - (10.0 * k) as i32);
        let y = anchor.b + (8.0 * k) as i32 - e;
        let win = Window::new(&cx.gpu, Kind::Panel, "AirPods", irect(x, y, x + pw, y + ph), k).ok()?;
        let back = cx.behind(&win);
        let ax = ((anchor.l + anchor.r) / 2 - x) as f32 / k;
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.42, 0.80);
        open.to(1.0);
        grab::start(cx.core, false);
        let mut p = Panel {
            win,
            back,
            address,
            plates: vec![],
            spots: vec![],
            open,
            seed: rect(ax - 16.0, EDGE - 26.0, 32.0, 20.0),
            hover: None,
            press: None,
            art: Pictures::default(),
            dirty: true,
        };
        p.layout(cx);
        p.draw(cx);
        p.win.show();
        Some(p)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    fn pair<'a>(&self, cx: &'a Ctx) -> Option<&'a Pair> {
        cx.status.pods.pair(self.address)
    }

    fn layout(&mut self, cx: &Ctx) {
        (self.plates, self.spots) = (vec![], vec![]);
        let Some(p) = self.pair(cx) else { return };
        let own = cx.cfg.airpods.of(self.address);
        let mut y = EDGE;
        let mut plate = |h: f32| {
            let r = rect(EDGE, y, WIDTH, h);
            y += h + GAP;
            r
        };
        let head = plate(92.0);
        self.plates.push(head);
        self.spots.push((What::Head, head));
        let modes = p.modes(own.allow_off);
        if p.ready() {
            if !modes.is_empty() {
                // With four of them, a name takes two lines.
                let r = plate(if modes.len() > 3 { 96.0 } else { 84.0 });
                self.plates.push(r);
                let w = (r.w - 16.0) / modes.len() as f32;
                let at = |i: usize| rect(r.x + 8.0 + i as f32 * w, r.y + 6.0, w, r.h - 12.0);
                self.spots.extend(modes.iter().enumerate().map(|(i, m)| (What::Mode(*m), at(i))));
                if p.mode() == Some(Mode::Adaptive) {
                    let r = plate(46.0);
                    self.plates.push(r);
                    self.spots.push((What::Adapt, r));
                }
            }
            let both: Vec<What> =
                [(can::AWARE, What::Aware), (can::OWN_VOLUME, What::Own)].into_iter().filter(|w| p.able(w.0)).map(|w| w.1).collect();
            if !both.is_empty() {
                let r = plate(62.0);
                let w = (r.w - GAP * (both.len() - 1) as f32) / both.len() as f32;
                for (i, b) in both.into_iter().enumerate() {
                    let q = rect(r.x + i as f32 * (w + GAP), r.y, w, r.h);
                    self.plates.push(q);
                    self.spots.push((b, q));
                }
            }
        } else if p.link == Link::Connected && p.able(can::PRESS) {
            let r = plate(62.0);
            self.plates.push(r);
            self.spots.push((What::Full, r));
        }
        let r = plate(46.0);
        let w = (r.w - GAP) / 2.0;
        for (i, b) in [What::Link, What::More].into_iter().enumerate() {
            let q = rect(r.x + i as f32 * (w + GAP), r.y, w, r.h);
            self.plates.push(q);
            self.spots.push((b, q));
        }
    }

    /// Something about them has changed. Returns false if they are gone.
    pub fn refresh(&mut self, cx: &Ctx) -> bool {
        self.layout(cx);
        self.dirty = true;
        self.pair(cx).is_some()
    }

    fn at(&self, x: f32, y: f32) -> Option<What> {
        self.spots.iter().find(|t| t.1.contains(x, y)).map(|t| t.0)
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        match *ev {
            Ev::Move(x, y) => {
                let (x, y) = self.win.dip(x, y);
                if self.press == Some(What::Adapt) {
                    self.slide(cx, x);
                    return false;
                }
                let h = self.at(x, y);
                if h != self.hover {
                    self.hover = h;
                    self.dirty = true;
                }
            }
            Ev::Leave => {
                self.hover = None;
                self.dirty = true;
            }
            Ev::Down(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.press = self.at(x, y);
                self.dirty = true;
                if self.press == Some(What::Adapt) {
                    self.slide(cx, x);
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let p = self.press.take();
                self.dirty = true;
                match (p, self.at(x, y)) {
                    (Some(a), Some(b)) if a == b => return self.click(cx, a),
                    (None, None) => return true,
                    _ => {}
                }
            }
            Ev::Paint => self.dirty = true,
            _ => {}
        }
        false
    }

    fn slide(&mut self, cx: &mut Ctx, x: f32) {
        // To the right, less gets through.
        let v = (clamp01((x - EDGE - 24.0) / (WIDTH - 48.0)) * 20.0).round() as u8 * 5;
        if let Some(p) = cx.status.pods.pairs.iter_mut().find(|p| p.address == self.address) {
            if p.value(set::ADAPT) != Some(v) {
                p.set.insert(set::ADAPT, [v, 0]);
                cx.cmd(Cmd::Pods(Order::Set(self.address, set::ADAPT, [v, 0])));
                self.dirty = true;
            }
        }
    }

    fn click(&mut self, cx: &mut Ctx, w: What) -> bool {
        let Some(p) = cx.status.pods.pairs.iter_mut().find(|p| p.address == self.address) else { return true };
        let a = self.address;
        let mut flip = |which: u8| {
            let to = [yes(p.on(which) != Some(true)), 0];
            p.set.insert(which, to);
            Cmd::Pods(Order::Set(a, which, to))
        };
        let (c, close) = match w {
            What::Mode(m) => {
                p.set.insert(set::MODE, [m.value(), 0]);
                (Cmd::Pods(Order::Mode(a, m)), false)
            }
            What::Aware => (flip(set::AWARE), false),
            What::Own => (flip(set::OWN_VOLUME), false),
            What::Link if p.link == Link::Connected => (Cmd::Pods(Order::Disconnect(a)), true),
            What::Link => (Cmd::Pods(Order::Connect(a)), false),
            What::Full if p.reach == Reach::Taken => (Cmd::Pods(Order::TakeOver), false),
            What::Head | What::Full | What::More => (Cmd::Settings("pods"), true),
            What::Adapt => return false,
        };
        cx.cmd(c);
        self.layout(cx);
        self.dirty = true;
        close
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let busy = self.open.step(dt);
        self.dirty |= self.back.fresh(&cx.gpu, cx.now);
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
        busy
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let t = self.open.value;
        let n = self.plates.len().max(1) as f32;
        let pour = |(i, r): (usize, &Rect)| {
            // Plates further down leave the drop slightly later.
            let q = (t - i as f32 / n * 0.35 * (1.0 - t).max(0.0)).max(0.0);
            let round = if r.h < 50.0 { 23.0 } else { 22.0 };
            Shape { rect: self.seed.lerp(r, q), radius: lerp(12.0, round, clamp01(q)), presence: 1.0 }
        };
        let shapes: Vec<Shape> = self.plates.iter().enumerate().map(pour).collect();
        cx.glass(&self.win, self.back.plate(), &shapes, |l| {
            l.merge = 34.0 * clamp01(1.0 - t) + 0.01;
            l.opacity = clamp01(t * 4.0);
            l.amount = l.amount.max(0.36);
            l.frost = l.frost.max(0.8);
        });
        let Some(s) = &self.win.surface else { return };
        let Some(p) = cx.status.pods.pair(self.address) else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.55) * 2.4));
        for (w, r) in &self.spots {
            let (w, r) = (*w, *r);
            let down = self.press == Some(w);
            if self.hover == Some(w) && !matches!(w, What::Head | What::Adapt) {
                let q = if matches!(w, What::Mode(_)) { r.inset(2.0, 0.0) } else { r };
                c.fill_round(q, if r.h < 50.0 { 23.0 } else { 20.0 }, ink.alpha(if down { 0.14 } else { 0.06 }));
            }
            let word = |c: &Canvas, s: &str| c.text(s, r, Style::new(12.5).semi().center(), ink);
            match w {
                What::Head => {
                    self.art.draw(&gpu, &c, p.model().look, View::Pair, rect(r.x + 12.0, r.cy() - 33.0, 66.0, 66.0), 1.0);
                    let x = r.x + 86.0;
                    let w = r.right() - x - 8.0;
                    c.text(&p.name, rect(x, r.y + 16.0, w, 20.0), Style::new(14.0).semi(), ink);
                    c.text(link(p), rect(x, r.y + 35.0, w, 17.0), Style::new(11.5), ink.alpha(0.66));
                    battery_row(&c, &gpu, rect(x, r.y + 55.0, w, 20.0), p, ink);
                }
                What::Mode(m) => {
                    let on = p.mode() == Some(m);
                    let b = Rect::from_center(r.cx(), r.y + 25.0, 42.0, 42.0);
                    c.circle(b.cx(), b.cy(), 21.0, if on { cx.accent } else { ink.alpha(0.12) });
                    c.symbol(sign(m), b.inset(9.0, 9.0), if on { on_accent(cx.accent) } else { ink });
                    let st = Style::new(10.5).medium().center().wrapped();
                    c.text(m.name(), rect(r.x + 1.0, r.y + 51.0, r.w - 2.0, 30.0), st, ink.alpha(if on { 1.0 } else { 0.72 }));
                }
                What::Adapt => {
                    let v = p.value(set::ADAPT).unwrap_or(50) as f32 / 100.0;
                    let st = Style::new(10.0).medium();
                    c.text("More Sound In", rect(r.x + 24.0, r.y + 27.0, 120.0, 14.0), st, ink.alpha(0.6));
                    c.text("Less", rect(r.right() - 144.0, r.y + 27.0, 120.0, 14.0), st.right(), ink.alpha(0.6));
                    let track = rect(r.x + 24.0, r.y + 15.0, r.w - 48.0, 5.0);
                    c.fill_round(track, 2.5, ink.alpha(0.16));
                    c.fill_round(Rect { w: track.w * v, ..track }, 2.5, cx.accent);
                    c.fill_round(Rect::from_center(track.x + track.w * v, track.cy(), 24.0, 16.0), 8.0, Color::WHITE);
                }
                What::Aware | What::Own => {
                    let (which, sym, name) = match w {
                        What::Aware => (set::AWARE, Sym::Ear, "Conversation\nAwareness"),
                        _ => (set::OWN_VOLUME, Sym::Bars, "Personalized\nVolume"),
                    };
                    let on = p.on(which) == Some(true);
                    let b = Rect::from_center(r.x + 30.0, r.cy(), 36.0, 36.0);
                    c.circle(b.cx(), b.cy(), 18.0, if on { cx.accent } else { ink.alpha(0.12) });
                    c.symbol(sym, b.inset(8.0, 8.0), if on { on_accent(cx.accent) } else { ink });
                    for (i, line) in name.lines().enumerate() {
                        let y = r.cy() - 16.0 + i as f32 * 15.0;
                        c.text(line, rect(r.x + 55.0, y, r.w - 60.0, 16.0), Style::new(11.5).semi(), ink);
                    }
                }
                What::Full => {
                    let (title, text) = match (p.reach, &cx.status.pods.helper) {
                        (Reach::Taken, _) => ("Another program controls them", "Click to take over"),
                        (_, Helper::Ready | Helper::Starting) => ("One moment…", "Looking up their settings"),
                        (_, Helper::Restart) => ("Full control waits for a restart", "Click to see more"),
                        (_, h) if h.busy() => ("Setting up full control…", "Click to see more"),
                        _ => ("Listening modes and settings", "Click to set up full control"),
                    };
                    let b = Rect::from_center(r.x + 31.0, r.cy(), 36.0, 36.0);
                    c.circle(b.cx(), b.cy(), 18.0, ink.alpha(0.12));
                    c.symbol(Sym::ModeAdaptive, b.inset(8.0, 8.0), ink);
                    c.text(title, rect(r.x + 58.0, r.y + 12.0, r.w - 66.0, 18.0), Style::new(12.5).semi(), ink);
                    c.text(text, rect(r.x + 58.0, r.y + 31.0, r.w - 66.0, 17.0), Style::new(11.5), ink.alpha(0.66));
                }
                What::Link => word(&c, if p.link == Link::Connected { "Disconnect" } else { "Connect" }),
                What::More => word(&c, "Settings…"),
            }
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        grab::stop();
    }
}

// ---- The card ----------------------------------------------------------------------------------------

const CARD: f32 = 330.0;
/// How long each of them stays, in seconds.
const NEAR: f64 = 20.0;
const SHORT: f64 = 5.0;

pub struct Card {
    win: Window,
    back: Behind,
    pub about: About,
    address: u64,
    shown: Spring,
    /// When it goes by itself.
    until: f64,
    hover: bool,
    down: bool,
    asked: bool,
    art: Pictures,
    dirty: bool,
}

fn whose(a: About) -> u64 {
    match a {
        About::Near(a) | About::Gone(a) | About::Connected(a) | About::Low(a) => a,
    }
}

impl Card {
    pub fn new(cx: &mut Ctx, about: About) -> Option<Card> {
        let address = whose(about);
        cx.status.pods.pair(address)?;
        let m = cx.primary();
        let k = m.scale;
        let h = if matches!(about, About::Near(_)) { 124.0 } else { 88.0 };
        let (pw, ph) = (((CARD + EDGE * 2.0) * k) as i32, ((h + EDGE * 2.0) * k) as i32);
        let e = (EDGE * k) as i32;
        let x = m.rect.r - pw + e - (12.0 * k) as i32;
        let top = if cx.cfg.bar.enabled { m.rect.t + (HEIGHT * k) as i32 } else { m.work.t };
        let y = top + (10.0 * k) as i32 - e;
        let win = Window::new(&cx.gpu, Kind::Panel, "AirPods Card", irect(x, y, x + pw, y + ph), k).ok()?;
        let back = cx.behind(&win);
        let mut shown = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.45, 0.82);
        shown.to(1.0);
        let until = cx.now + if matches!(about, About::Near(_)) { NEAR } else { SHORT };
        cx.timers.set(Tick::Card, until);
        let mut c = Card {
            win,
            back,
            about,
            address,
            shown,
            until,
            hover: false,
            down: false,
            asked: false,
            art: Pictures::default(),
            dirty: true,
        };
        c.draw(cx);
        c.win.show();
        Some(c)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    fn plate(&self) -> Rect {
        let (w, h) = self.win.size();
        // It comes in from the edge of the screen.
        rect(EDGE, EDGE, w - EDGE * 2.0, h - EDGE * 2.0).offset((1.0 - self.shown.value) * 60.0, 0.0)
    }

    fn button(&self) -> Option<Rect> {
        let r = self.plate();
        matches!(self.about, About::Near(_)).then(|| rect(r.x + 116.0, r.bottom() - 44.0, r.w - 132.0, 30.0))
    }

    /// It is not true any more, or something else is. Returns false if it should go.
    pub fn news(&mut self, cx: &mut Ctx, about: About) -> bool {
        match (self.about, about) {
            (About::Near(a), About::Gone(b)) if a == b && !self.asked => self.leave(cx),
            (About::Gone(_), _) | (_, About::Gone(_)) => {}
            // This is what it has been waiting for.
            _ => return false,
        }
        true
    }

    /// Something about them has changed.
    pub fn refresh(&mut self, cx: &mut Ctx) {
        self.dirty = true;
        if self.asked && cx.status.pods.pair(self.address).is_some_and(|p| !p.trouble.is_empty()) {
            self.until = cx.now + SHORT;
            cx.timers.set(Tick::Card, self.until);
        }
    }

    fn leave(&mut self, cx: &Ctx) {
        self.shown.go(0.0, cx.calm);
        self.dirty = true;
    }

    /// Its time is over, unless somebody is about to use it.
    pub fn timer(&mut self, cx: &mut Ctx) {
        if self.hover {
            cx.after(Tick::Card, 1.5);
        } else if cx.now >= self.until - 0.05 {
            self.leave(cx);
        }
    }

    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) {
        let hit = |s: &Card, x: i32, y: i32| {
            let (x, y) = s.win.dip(x, y);
            s.button().is_some_and(|b| b.contains(x, y))
        };
        match *ev {
            Ev::Move(..) => self.hover = true,
            Ev::Leave => (self.hover, self.down) = (false, false),
            Ev::Down(Btn::Left, x, y) => self.down = hit(self, x, y),
            Ev::Up(Btn::Left, x, y) => {
                let on = hit(self, x, y);
                if on && std::mem::take(&mut self.down) {
                    self.asked = true;
                    self.until = cx.now + NEAR;
                    cx.timers.set(Tick::Card, self.until);
                    cx.cmd(Cmd::Pods(Order::Connect(self.address)));
                } else if !on {
                    cx.cmd(Cmd::Settings("pods"));
                    self.leave(cx);
                }
            }
            // Anything else sends it away.
            Ev::Down(..) => self.leave(cx),
            Ev::Paint => {}
            _ => return,
        }
        self.dirty = true;
    }

    pub fn finished(&self) -> bool {
        self.shown.target == 0.0 && self.shown.settled()
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let busy = self.shown.step(dt);
        self.dirty |= self.back.fresh(&cx.gpu, cx.now);
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
        busy
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let (t, r) = (clamp01(self.shown.value), self.plate());
        cx.glass(&self.win, self.back.plate(), &[Shape::new(r, 24.0)], |l| {
            l.opacity = t;
            l.amount = l.amount.max(0.40);
            l.frost = l.frost.max(0.8);
        });
        let Some(s) = &self.win.surface else { return };
        let Some(p) = cx.status.pods.pair(self.address) else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
        let button = self.button();
        let mut c = s.canvas(&gpu);
        c.set_opacity(t);
        let near = button.is_some();
        let size = if near { 92.0 } else { 62.0 };
        let view = if near { View::Open } else { View::Pair };
        let side = if near { 116.0 } else { 90.0 };
        self.art.draw(&gpu, &c, p.model().look, view, Rect::from_center(r.x + side / 2.0, r.cy(), size, size), 1.0);
        let (x, w) = (r.x + side, r.w - side - 14.0);
        let words = match self.about {
            About::Low(_) => format!("Battery Low: {}% Remaining", p.lowest().unwrap_or(0)),
            _ => link(p).to_string(),
        };
        let y = if near { r.y + 14.0 } else { r.cy() - 30.0 };
        c.text(&p.name, rect(x, y, w, 20.0), Style::new(13.5).semi(), ink);
        c.text(&words, rect(x, y + 19.0, w, 17.0), Style::new(11.5), ink.alpha(0.66));
        battery_row(&c, &gpu, rect(x, y + 38.0, w, 20.0), p, ink);
        if let Some(b) = button {
            let busy = p.link == Link::Connecting;
            let (fill, text) = if busy { (ink.alpha(0.12), ink.alpha(0.6)) } else { (cx.accent, on_accent(cx.accent)) };
            c.fill_round(b, 15.0, if self.down { fill.fade(0.8) } else { fill });
            let word = if busy { "Connecting…" } else { "Connect" };
            c.text(word, b, Style::new(13.0).semi().center(), text);
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}
