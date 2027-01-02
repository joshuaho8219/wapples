//! Control Center: separate glass tiles that pour out of the menu-bar icon and settle into a grid.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::pods::state::{Link, Order};
use crate::sys::services::{MediaCmd, RadioWhich};
use crate::sys::work::Job;
use crate::ui::bar::volume_symbol;
use crate::ui::behind::Behind;
use crate::ui::menu::on_accent;
use crate::ui::pods;
use crate::ui::window::{grab, Kind, Window};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const UNIT: f32 = 71.0;
const GAP: f32 = 10.0;
const WIDTH: f32 = UNIT * 4.0 + GAP * 3.0;
const EDGE: f32 = 36.0;
const ROW: f32 = 62.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Wifi,
    Bluetooth,
    Dark,
    Night,
    Focus,
    Capture,
    Brightness,
    Volume,
    Pods,
    Media,
    Project,
    Energy,
    Quick,
    Alerts,
}

struct Tile {
    what: What,
    rect: Rect,
}

pub struct Control {
    win: Window,
    back: Behind,
    tiles: Vec<Tile>,
    open: Spring,
    seed: Rect,
    /// What it hangs from.
    anchor: IRect,
    hover: Option<What>,
    press: Option<What>,
    art: Option<ID2D1Bitmap1>,
    art_for: String,
    dirty: bool,
}

impl Control {
    pub fn new(cx: &mut Ctx, anchor: IRect) -> Option<Control> {
        let m = cx.monitor_at(anchor.l, anchor.t);
        let k = m.scale;
        let h = ROW * 4.0 + 46.0 * 2.0 + 88.0 + GAP * 6.0;
        let (pw, ph) = (((WIDTH + EDGE * 2.0) * k) as i32, ((h + EDGE * 2.0) * k) as i32);
        let e = (EDGE * k) as i32;
        let x = (anchor.r + (60.0 * k) as i32 - pw + e).min(m.rect.r - pw + e - (10.0 * k) as i32);
        let y = anchor.b + (8.0 * k) as i32 - e;
        let win = Window::new(&cx.gpu, Kind::Panel, "Control Center", irect(x, y, x + pw, y + ph), k).ok()?;
        let back = cx.behind(&win);
        let ax = ((anchor.l + anchor.r) / 2 - x) as f32 / k;
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.42, 0.80);
        open.to(1.0);
        cx.work.send(Job::Brightness(None));
        cx.work.send(Job::Radios(None));
        cx.work.send(Job::Media(MediaCmd::Query));
        cx.after(Tick::MediaPoll, 2.0);
        grab::start(cx.core, false);
        let mut c = Control {
            win,
            back,
            tiles: vec![],
            open,
            seed: rect(ax - 16.0, EDGE - 26.0, 32.0, 20.0),
            anchor,
            hover: None,
            press: None,
            art: None,
            art_for: String::new(),
            dirty: true,
        };
        c.layout(cx);
        c.draw(cx);
        c.win.show();
        Some(c)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    fn layout(&mut self, cx: &Ctx) {
        let mut v = vec![];
        let col = |i: f32| EDGE + i * (UNIT + GAP);
        let wide = UNIT * 2.0 + GAP;
        let mut y = EDGE;
        v.push(Tile { what: What::Wifi, rect: rect(col(0.0), y, wide, ROW) });
        v.push(Tile { what: What::Bluetooth, rect: rect(col(2.0), y, wide, ROW) });
        y += ROW + GAP;
        for (i, w) in [What::Dark, What::Night, What::Focus, What::Capture].into_iter().enumerate() {
            v.push(Tile { what: w, rect: rect(col(i as f32), y, UNIT, ROW) });
        }
        y += ROW + GAP;
        if cx.status.brightness.is_some() {
            v.push(Tile { what: What::Brightness, rect: rect(EDGE, y, WIDTH, 46.0) });
            y += 46.0 + GAP;
        }
        if cx.status.volume.is_some() {
            v.push(Tile { what: What::Volume, rect: rect(EDGE, y, WIDTH, 46.0) });
            y += 46.0 + GAP;
        }
        if cx.status.pods.first().is_some_and(|p| p.link != Link::Away) {
            v.push(Tile { what: What::Pods, rect: rect(EDGE, y, WIDTH, ROW) });
            y += ROW + GAP;
        }
        if cx.status.media.is_some() {
            v.push(Tile { what: What::Media, rect: rect(EDGE, y, WIDTH, 88.0) });
            y += 88.0 + GAP;
        }
        for (i, w) in [What::Project, What::Energy, What::Quick, What::Alerts].into_iter().enumerate() {
            v.push(Tile { what: w, rect: rect(col(i as f32), y, UNIT, ROW) });
        }
        self.tiles = v;
    }

    /// Something shown here changed.
    pub fn refresh(&mut self, cx: &Ctx) {
        self.layout(cx);
        if let Some(m) = &cx.status.media {
            if m.title != self.art_for {
                self.art_for = m.title.clone();
                self.art = m.art.as_ref().and_then(|a| image::to_bitmap(a, &cx.gpu).ok());
            }
        }
        self.dirty = true;
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.tiles.iter().position(|t| t.rect.contains(x, y))
    }

    fn media_buttons(r: Rect) -> [Rect; 3] {
        let y = r.cy();
        [
            Rect::from_center(r.right() - 104.0, y, 34.0, 34.0),
            Rect::from_center(r.right() - 66.0, y, 38.0, 38.0),
            Rect::from_center(r.right() - 28.0, y, 34.0, 34.0),
        ]
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        match *ev {
            Ev::Move(x, y) => {
                let (x, y) = self.win.dip(x, y);
                if let Some(w @ (What::Brightness | What::Volume)) = self.press {
                    self.slide(cx, w, x);
                    return false;
                }
                let h = self.at(x, y).map(|i| self.tiles[i].what);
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
                self.press = self.at(x, y).map(|i| self.tiles[i].what);
                self.dirty = true;
                if let Some(w @ (What::Brightness | What::Volume)) = self.press {
                    // The speaker symbol is a mute button; the rest of the bar is the slider.
                    if w == What::Volume && x < EDGE + 40.0 {
                        cx.cmd(Cmd::ToggleMute);
                        self.press = None;
                    } else {
                        self.slide(cx, w, x);
                    }
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let p = self.press.take();
                self.dirty = true;
                match (p, self.at(x, y)) {
                    (Some(w), Some(i)) if self.tiles[i].what == w => return self.click(cx, w, self.tiles[i].rect, x, y),
                    (None, None) => return true,
                    _ => {}
                }
            }
            Ev::Wheel(d, x, y) => {
                let (x, y) = self.win.dip(x, y);
                match self.at(x, y).map(|i| self.tiles[i].what) {
                    Some(What::Volume) => {
                        if let Some((v, _)) = cx.status.volume {
                            cx.cmd(Cmd::SetVolume(v + d * 0.02));
                        }
                    }
                    Some(What::Brightness) => {
                        if let Some(b) = cx.status.brightness {
                            self.set_brightness(cx, b + d * 0.05);
                        }
                    }
                    _ => {}
                }
            }
            Ev::Paint => self.dirty = true,
            _ => {}
        }
        false
    }

    fn slide(&mut self, cx: &mut Ctx, w: What, x: f32) {
        let v = clamp01((x - EDGE - 6.0) / (WIDTH - 12.0));
        match w {
            What::Volume => cx.cmd(Cmd::SetVolume(v)),
            _ => self.set_brightness(cx, v),
        }
        self.dirty = true;
    }

    fn set_brightness(&mut self, cx: &mut Ctx, v: f32) {
        // Fully dark would leave no way to see the slider.
        let v = v.clamp(0.03, 1.0);
        cx.status.brightness = Some(v);
        cx.work.send(Job::Brightness(Some(v)));
        self.dirty = true;
    }

    fn click(&mut self, cx: &mut Ctx, w: What, r: Rect, x: f32, y: f32) -> bool {
        let on_button = x < r.x + ROW;
        match w {
            What::Wifi => match cx.status.radios.wifi {
                Some(on) if on_button => {
                    cx.status.radios.wifi = Some(!on);
                    cx.work.send(Job::Radios(Some((RadioWhich::Wifi, !on))));
                }
                Some(_) => {
                    cx.cmd(Cmd::Open("ms-availablenetworks:".into()));
                    return true;
                }
                None => {
                    cx.cmd(Cmd::Open("ms-settings:network".into()));
                    return true;
                }
            },
            What::Bluetooth => match cx.status.radios.bluetooth {
                Some(on) if on_button => {
                    cx.status.radios.bluetooth = Some(!on);
                    cx.work.send(Job::Radios(Some((RadioWhich::Bluetooth, !on))));
                }
                _ => {
                    cx.cmd(Cmd::Open("ms-settings:bluetooth".into()));
                    return true;
                }
            },
            What::Dark => cx.cmd(Cmd::ToggleDark),
            What::Pods => {
                let Some(p) = cx.status.pods.first() else { return false };
                let (a, here) = (p.address, p.link == Link::Connected);
                if on_button {
                    cx.cmd(Cmd::Pods(if here { Order::Disconnect(a) } else { Order::Connect(a) }));
                } else {
                    cx.cmd(Cmd::Airpods(self.anchor));
                    return true;
                }
            }
            What::Media => {
                for (b, c) in Self::media_buttons(r).iter().zip([MediaCmd::Previous, MediaCmd::PlayPause, MediaCmd::Next]) {
                    if b.contains(x, y) {
                        if c == MediaCmd::PlayPause {
                            if let Some(m) = &mut cx.status.media {
                                m.playing = !m.playing;
                            }
                        }
                        cx.work.send(Job::Media(c));
                    }
                }
            }
            What::Brightness | What::Volume => {}
            _ => {
                cx.cmd(match w {
                    What::Night => Cmd::Open("ms-settings:nightlight".into()),
                    What::Focus => Cmd::Open("ms-settings:quiethours".into()),
                    What::Capture if crate::apps::stands_in(&cx.cfg, "screenshot") => Cmd::App("screenshot"),
                    What::Capture => Cmd::Keys(vec![VK_LWIN, VK_LSHIFT, VK_S]),
                    What::Project => Cmd::Keys(vec![VK_LWIN, VK_P]),
                    What::Energy => Cmd::Open("ms-settings:powersleep".into()),
                    What::Quick => Cmd::Keys(vec![VK_LWIN, VK_A]),
                    _ => Cmd::Keys(crate::sys::win::notification_keys()),
                });
                return true;
            }
        }
        self.dirty = true;
        false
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
        let n = self.tiles.len().max(1) as f32;
        let shapes: Vec<Shape> = self
            .tiles
            .iter()
            .enumerate()
            .map(|(i, tile)| {
                // Tiles further down leave the drop slightly later.
                let lag = i as f32 / n * 0.35;
                let q = ((t - lag * (1.0 - t).max(0.0)) / 1.0).max(0.0);
                let r = self.seed.lerp(&tile.rect, q);
                Shape { rect: r, radius: lerp(12.0, if tile.rect.h < 50.0 { 23.0 } else { 20.0 }, clamp01(q)), presence: 1.0 }
            })
            .collect();
        cx.glass(&self.win, self.back.plate(), &shapes, |l| {
            l.merge = 34.0 * clamp01(1.0 - t) + 0.01;
            l.opacity = clamp01(t * 4.0);
            l.amount = l.amount.max(0.36);
            l.frost = l.frost.max(0.8);
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.55) * 2.4));
        for tile in &self.tiles {
            self.draw_tile(cx, &c, tile, ink);
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }

    fn draw_tile(&self, cx: &Ctx, c: &Canvas, tile: &Tile, ink: Color) {
        let r = tile.rect;
        let st = &cx.status;
        let hot = self.hover == Some(tile.what);
        if hot && !matches!(tile.what, What::Brightness | What::Volume | What::Media) {
            c.fill_round(r, 20.0, ink.alpha(if self.press == Some(tile.what) { 0.14 } else { 0.06 }));
        }
        match tile.what {
            What::Wifi | What::Bluetooth => {
                let (sym, name, on, sub) = if tile.what == What::Wifi {
                    let n = &st.network;
                    match st.radios.wifi {
                        Some(true) => (Sym::Wifi, "Wi-Fi", true, if n.wifi && !n.name.is_empty() { n.name.clone() } else { "On".into() }),
                        Some(false) => (Sym::WifiOff, "Wi-Fi", false, "Off".into()),
                        None => (Sym::Ethernet, "Network", n.online, if n.online { "Connected".into() } else { "Offline".into() }),
                    }
                } else {
                    (
                        Sym::Bluetooth,
                        "Bluetooth",
                        st.radios.bluetooth == Some(true),
                        match st.radios.bluetooth {
                            Some(true) => "On".into(),
                            Some(false) => "Off".into(),
                            None => "Unavailable".to_string(),
                        },
                    )
                };
                let b = Rect::from_center(r.x + 31.0, r.cy(), 36.0, 36.0);
                c.circle(b.cx(), b.cy(), 18.0, if on { cx.accent } else { ink.alpha(0.13) });
                c.symbol(sym, b.inset(8.0, 8.0), if on { on_accent(cx.accent) } else { ink });
                let w = r.w - 62.0;
                c.text(name, rect(r.x + 57.0, r.y + 12.0, w, 18.0), Style::new(13.0).semi(), ink);
                c.text(&sub, rect(r.x + 57.0, r.y + 30.0, w, 17.0), Style::new(11.5), ink.alpha(0.66));
            }
            What::Pods => {
                let Some(p) = st.pods.first() else { return };
                let on = p.link == Link::Connected;
                let b = Rect::from_center(r.x + 31.0, r.cy(), 36.0, 36.0);
                c.circle(b.cx(), b.cy(), 18.0, if on { cx.accent } else { ink.alpha(0.13) });
                c.symbol(pods::symbol(p), b.inset(8.0, 8.0), if on { on_accent(cx.accent) } else { ink });
                let w = r.w - 90.0;
                c.text(&p.name, rect(r.x + 57.0, r.y + 12.0, w, 18.0), Style::new(13.0).semi(), ink);
                let all = [Some(p.charge()).filter(|c| on && !c.is_empty()), p.mode().filter(|_| p.ready()).map(|m| m.name().into())];
                let words = all.into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
                let words = if words.is_empty() { pods::link(p).to_string() } else { words };
                c.text(&words, rect(r.x + 57.0, r.y + 30.0, w, 17.0), Style::new(11.5), ink.alpha(0.66));
                c.symbol_w(Sym::Right, Rect::from_center(r.right() - 20.0, r.cy(), 13.0, 13.0), ink.alpha(0.5), 1.5);
            }
            What::Brightness | What::Volume => {
                let (v, sym) = if tile.what == What::Volume {
                    (st.volume.map_or(0.0, |v| if v.1 { 0.0 } else { v.0 }), volume_symbol(st.volume))
                } else {
                    (st.brightness.unwrap_or(0.0), if st.brightness.unwrap_or(0.0) < 0.35 { Sym::SunSmall } else { Sym::Sun })
                };
                let track = r.inset(5.0, 5.0);
                c.fill_round(track, track.h * 0.5, ink.alpha(0.10));
                // Never narrower than its own round end, so low values still look like a slider.
                let fill = rect(track.x, track.y, lerp(track.h, track.w, v), track.h);
                c.fill_round(fill, track.h * 0.5, if ink.luma() > 0.5 { Color::WHITE.alpha(0.88) } else { Color::WHITE.alpha(0.92) });
                c.symbol(sym, Rect::from_center(track.x + track.h * 0.5 + 1.0, track.cy(), 19.0, 19.0), hex(0x3a3f4b));
                let label = format!("{:.0}", v * 100.0);
                let over = v > 0.90;
                c.text(
                    &label,
                    rect(track.right() - 50.0, track.y, 38.0, track.h),
                    Style::new(12.0).medium().right().tabular(),
                    if over { hex(0x3a3f4b).alpha(0.8) } else { ink.alpha(0.7) },
                );
            }
            What::Media => {
                let Some(m) = &st.media else { return };
                let a = rect(r.x + 14.0, r.cy() - 30.0, 60.0, 60.0);
                match &self.art {
                    Some(b) => c.bitmap_round(b, a, 12.0, 1.0),
                    None => {
                        c.fill_round(a, 12.0, ink.alpha(0.12));
                        c.symbol(Sym::Music, a.inset(17.0, 17.0), ink.alpha(0.7));
                    }
                }
                let w = r.w - 84.0 - 128.0;
                c.text(&m.title, rect(a.right() + 12.0, r.cy() - 20.0, w, 19.0), Style::new(13.0).semi(), ink);
                c.text(&m.artist, rect(a.right() + 12.0, r.cy() + 1.0, w, 17.0), Style::new(11.5), ink.alpha(0.66));
                for (b, sym) in
                    Self::media_buttons(r).iter().zip([Sym::Previous, if m.playing { Sym::Pause } else { Sym::Play }, Sym::Next])
                {
                    c.symbol(sym, b.inset(7.0, 7.0), ink);
                }
            }
            w => {
                let (sym, name, on) = match w {
                    What::Dark => (Sym::Contrast, "Dark", cx.dark),
                    What::Night => (Sym::NightLight, "Night", false),
                    What::Focus => (Sym::Moon, "Focus", false),
                    What::Capture => (Sym::Capture, "Capture", false),
                    What::Project => (Sym::Display, "Project", false),
                    What::Energy => (Sym::Leaf, "Energy", st.battery.saver),
                    What::Quick => (Sym::Controls, "Windows", false),
                    _ => (Sym::Bell, "Alerts", false),
                };
                if on {
                    c.fill_round(r, 20.0, cx.accent);
                }
                let col = if on { on_accent(cx.accent) } else { ink };
                c.symbol(sym, Rect::from_center(r.cx(), r.y + 25.0, 23.0, 23.0), col);
                c.text(name, rect(r.x, r.y + 40.0, r.w, 15.0), Style::new(10.5).medium().center(), if on { col } else { ink.alpha(0.72) });
            }
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        grab::stop();
    }
}
