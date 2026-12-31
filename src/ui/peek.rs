//! Peek: a quick look at the file selected in File Explorer.
//!
//! The panel never takes focus, so the arrow keys keep moving through files in Explorer while
//! the preview follows along.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::sys::work::PreviewContent;
use crate::ui::window::{grab, Kind, Window};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

const HEAD: f32 = 44.0;
const EDGE: f32 = 40.0;
const PAD: f32 = 8.0;
const CODE: Style = Style::new(12.5).wrapped();

enum Body {
    Image(ID2D1Bitmap1),
    Text(String),
    Icon(Option<ID2D1Bitmap1>),
}

pub struct Peek {
    pub path: String,
    win: Window,
    plate: Option<Plate>,
    luma: f32,
    body: Body,
    info: String,
    scroll: f32,
    text_h: f32,
    hover: Option<u8>,
    open: Spring,
    dirty: bool,
}

impl Peek {
    /// Largest preview worth decoding for this display, in pixels.
    pub fn limit(cx: &Ctx) -> (u32, u32) {
        let m = cx.focus_monitor();
        ((m.work.w() as f32 * 0.72) as u32, (m.work.h() as f32 * 0.74) as u32)
    }

    pub fn new(cx: &mut Ctx, path: String, content: PreviewContent, animate: bool) -> Option<Peek> {
        let m = cx.focus_monitor();
        let k = m.scale;
        let (w, h, body, info) = match content {
            PreviewContent::Image { px, info, .. } => {
                let b = image::to_bitmap(&px, &cx.gpu).ok()?;
                ((px.w as f32 / k).max(260.0), (px.h as f32 / k).max(120.0), Body::Image(b), info)
            }
            PreviewContent::Text { text, info } => {
                (720.0f32.min(m.work.w() as f32 / k * 0.7), 560.0f32.min(m.work.h() as f32 / k * 0.7), Body::Text(text), info)
            }
            PreviewContent::Icon { px, info } => (440.0, 190.0, Body::Icon(px.and_then(|p| image::to_bitmap(&p, &cx.gpu).ok())), info),
        };
        let (w, h) = (w + PAD * 2.0, h + HEAD + PAD);
        let e = (EDGE * k) as i32;
        let (pw, ph) = ((w * k).round() as i32 + e * 2, (h * k).round() as i32 + e * 2);
        let (x, y) = (m.work.l + (m.work.w() - pw) / 2, m.work.t + (m.work.h() - ph) / 2);
        let win = Window::new(&cx.gpu, Kind::Panel, "Peek", irect(x, y, x + pw, y + ph), k).ok()?;
        let plate = cx.snapshot(&win);
        let luma = plate.as_ref().map_or(0.5, |p| p.luma.get());
        let text_h = if let Body::Text(t) = &body { canvas::text_height(&cx.gpu, t, CODE, w - PAD * 2.0 - 36.0) + 30.0 } else { 0.0 };
        let mut open = Spring::new(if cx.calm || !animate { 1.0 } else { 0.0 }, 0.28, 0.86);
        open.to(1.0);
        grab::start(cx.core, false);
        if std::env::var_os("WAPPLES_VERBOSE").is_some() {
            crate::log!("peek: {}", path.rsplit('\\').next().unwrap_or(""));
        }
        let mut p = Peek { path, win, plate, luma, body, info, scroll: 0.0, text_h, hover: None, open, dirty: true };
        p.draw(cx);
        p.win.show();
        p.win.raise();
        Some(p)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    fn panel(&self) -> Rect {
        let (w, h) = self.win.size();
        rect(EDGE, EDGE, w - EDGE * 2.0, h - EDGE * 2.0)
    }

    fn content(&self) -> Rect {
        let p = self.panel();
        rect(p.x + PAD, p.y + HEAD, p.w - PAD * 2.0, p.h - HEAD - PAD)
    }

    fn close_rect(&self) -> Rect {
        let p = self.panel();
        rect(p.x + 12.0, p.y + 10.0, 24.0, 24.0)
    }

    fn open_rect(&self) -> Rect {
        let p = self.panel();
        rect(p.right() - 76.0, p.y + 9.0, 64.0, 26.0)
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        match *ev {
            Ev::Move(x, y) => {
                let (x, y) = self.win.dip(x, y);
                let h = if self.close_rect().contains(x, y) { Some(0) } else { self.open_rect().contains(x, y).then_some(1) };
                if h != self.hover {
                    self.hover = h;
                    self.dirty = true;
                }
            }
            Ev::Leave => {
                self.hover = None;
                self.dirty = true;
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                if self.open_rect().contains(x, y) {
                    cx.cmd(Cmd::Open(self.path.clone()));
                    return true;
                }
                return self.close_rect().contains(x, y) || !self.panel().contains(x, y);
            }
            Ev::Wheel(d, ..) => {
                self.scroll = (self.scroll - d * 60.0).clamp(0.0, (self.text_h - self.content().h).max(0.0));
                self.dirty = true;
            }
            Ev::Paint => self.dirty = true,
            _ => {}
        }
        false
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let busy = self.open.step(dt);
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
        busy
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let t = self.open.value;
        let p = self.panel();
        let g = lerp(0.88, 1.0, t);
        cx.glass(&self.win, self.plate.as_ref(), &[Shape::new(Rect::from_center(p.cx(), p.cy(), p.w * g, p.h * g), 22.0)], |l| {
            l.opacity = clamp01(t * 3.0);
            l.amount = l.amount.max(0.48);
            l.frost = 1.0;
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.3) * 1.8));
        let b = self.close_rect();
        c.circle(b.cx(), b.cy(), 11.0, ink.alpha(if self.hover == Some(0) { 0.22 } else { 0.11 }));
        c.symbol_w(Sym::Close, b.inset(7.0, 7.0), ink, 1.4);
        let o = self.open_rect();
        c.fill_round(o, 13.0, ink.alpha(if self.hover == Some(1) { 0.20 } else { 0.10 }));
        c.text("Open", o, Style::new(12.5).medium().center(), ink);
        let name = std::path::Path::new(&self.path).file_name().map_or(self.path.clone(), |n| n.to_string_lossy().into_owned());
        let body = self.content();
        let is_icon = matches!(self.body, Body::Icon(_));
        let title = if is_icon || self.info.is_empty() { name.clone() } else { format!("{name}   ·   {}", self.info) };
        c.text(&title, rect(p.x + 88.0, p.y, p.w - 176.0, HEAD), Style::new(13.0).medium().center(), ink);
        match &self.body {
            Body::Image(b) => {
                let z = unsafe { b.GetSize() };
                let k = (body.w / z.width).min(body.h / z.height);
                c.bitmap_round(b, Rect::from_center(body.cx(), body.cy(), z.width * k, z.height * k), 15.0, 1.0);
            }
            Body::Text(text) => {
                let page = if cx.dark { hex(0x1b1d22) } else { Color::WHITE };
                c.fill_round(body, 15.0, page.alpha(0.86));
                c.push_clip(body.inset(0.0, 6.0));
                c.text(
                    text,
                    rect(body.x + 18.0, body.y + 14.0 - self.scroll, body.w - 36.0, self.text_h.max(body.h)),
                    CODE,
                    if cx.dark { hex(0xe6e8ee) } else { hex(0x1c1e24) },
                );
                c.pop_clip();
            }
            Body::Icon(b) => {
                let r = rect(body.x + 26.0, body.cy() - 56.0, 112.0, 112.0);
                match b {
                    Some(b) => {
                        let z = unsafe { b.GetSize() };
                        let k = (r.w / z.width).min(r.h / z.height);
                        c.bitmap(b, Rect::from_center(r.cx(), r.cy(), z.width * k, z.height * k), 1.0);
                    }
                    None => c.symbol(Sym::File, r.inset(16.0, 16.0), ink.alpha(0.6)),
                }
                c.text(
                    &name,
                    rect(r.right() + 22.0, body.cy() - 30.0, body.right() - r.right() - 40.0, 28.0),
                    Style::new(17.0).semi(),
                    ink,
                );
                c.text(
                    &self.info,
                    rect(r.right() + 22.0, body.cy() + 1.0, body.right() - r.right() - 40.0, 22.0),
                    Style::new(13.0),
                    ink.alpha(0.65),
                );
            }
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

impl Drop for Peek {
    fn drop(&mut self) {
        grab::stop();
    }
}
