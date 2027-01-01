//! Live window previews above a dock icon.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::sys::win::{frame_rect, hw, window_rect};
use crate::ui::behind::Behind;
use crate::ui::window::{Kind, Window};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::*;

const THUMB_W: f32 = 204.0;
const THUMB_H: f32 = 128.0;
const HEAD: f32 = 28.0;
const PAD: f32 = 10.0;
const EDGE: f32 = 34.0;

struct Card {
    hwnd: isize,
    title: String,
    rect: Rect,
    pic: Rect,
    crop: RECT,
    thumb: isize,
}

pub struct Previews {
    pub key: String,
    win: Window,
    host: Option<Window>,
    back: Behind,
    cards: Vec<Card>,
    hover: Option<usize>,
    open: Spring,
    from_x: f32,
    dirty: bool,
}

impl Previews {
    pub fn new(cx: &mut Ctx, key: &str, anchor: IRect) -> Option<Previews> {
        let wins: Vec<_> = cx.desk.of(key).into_iter().cloned().collect();
        if wins.is_empty() {
            return None;
        }
        let m = cx.monitor_at(anchor.l, anchor.t);
        let k = m.scale;
        let fit = ((m.rect.w() as f32 / k - 60.0) / (THUMB_W + PAD)) as usize;
        let n = wins.len().min(fit).min(7);
        let (w, h) = (n as f32 * (THUMB_W + PAD) + PAD, HEAD + THUMB_H + PAD * 2.0);
        let e = (EDGE * k) as i32;
        let (pw, ph) = ((w * k) as i32 + e * 2, (h * k) as i32 + e * 2);
        let ax = (anchor.l + anchor.r) / 2;
        let gap = (8.0 * k) as i32;
        let x = (ax - pw / 2).clamp(m.rect.l - e + gap, m.rect.r - pw + e - gap);
        let y = anchor.t - (44.0 * k) as i32 - ph + e;
        let r = irect(x, y, x + pw, y + ph);
        let win = Window::new(&cx.gpu, Kind::Panel, "Previews", r, k).ok()?;
        let host = Window::bare(&cx.gpu, "Preview Windows", r, k);
        let back = cx.behind(&win);
        if let Some(h) = host.as_ref().filter(|_| back.following()) {
            // Or the glass would see the previews that are in front of it.
            crate::sys::win::hide_from_duplication(h.hwnd);
        }
        let cards = wins
            .into_iter()
            .take(n)
            .enumerate()
            .map(|(i, w)| {
                let rc = rect(EDGE + PAD + i as f32 * (THUMB_W + PAD), EDGE + PAD, THUMB_W, HEAD + THUMB_H);
                let (o, f) = (window_rect(hw(w.hwnd)), frame_rect(hw(w.hwnd)));
                let mut crop = RECT { left: f.l - o.l, top: f.t - o.t, right: f.r - o.l, bottom: f.b - o.t };
                let thumb = host.as_ref().and_then(|g| unsafe { DwmRegisterThumbnail(g.hwnd, hw(w.hwnd)) }.ok()).unwrap_or(0);
                let (mut sw, mut sh) = ((crop.right - crop.left).max(1) as f32, (crop.bottom - crop.top).max(1) as f32);
                if w.minimized && thumb != 0 {
                    // A minimised window reports a token position; the compositor remembers its real size.
                    if let Ok(s) = unsafe { DwmQueryThumbnailSourceSize(thumb) } {
                        (sw, sh) = (s.cx.max(1) as f32, s.cy.max(1) as f32);
                        crop = RECT { left: 0, top: 0, right: s.cx, bottom: s.cy };
                    }
                }
                let z = (THUMB_W / sw).min(THUMB_H / sh);
                let pic = Rect::from_center(rc.cx(), rc.y + HEAD + THUMB_H * 0.5, sw * z, sh * z);
                Card { hwnd: w.hwnd, title: w.title, rect: rc, pic, crop, thumb }
            })
            .collect();
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.26, 0.88);
        open.to(1.0);
        let mut p = Previews { key: key.into(), win, host, back, cards, hover: None, open, from_x: (ax - x) as f32 / k, dirty: true };
        p.draw(cx);
        p.win.show();
        if let Some(h) = &mut p.host {
            h.show();
            h.raise();
        }
        Some(p)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    fn close_box(r: Rect) -> Rect {
        rect(r.right() - 24.0, r.y + 2.0, 22.0, 22.0)
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        let at = |s: &Self, x: i32, y: i32| {
            let (x, y) = s.win.dip(x, y);
            (s.cards.iter().position(|c| c.rect.contains(x, y)), x, y)
        };
        match *ev {
            Ev::Move(x, y) => {
                cx.timers.cancel(Tick::PreviewClose);
                let h = at(self, x, y).0;
                if h != self.hover {
                    self.hover = h;
                    self.dirty = true;
                }
            }
            Ev::Leave => {
                self.hover = None;
                self.dirty = true;
                cx.after(Tick::PreviewClose, 0.25);
            }
            Ev::Up(b, x, y) => {
                if let (Some(i), x, y) = at(self, x, y) {
                    let h = self.cards[i].hwnd;
                    if b == Btn::Middle || Self::close_box(self.cards[i].rect).contains(x, y) {
                        cx.cmd(Cmd::CloseWindow(h));
                    } else {
                        cx.cmd(Cmd::Activate(h));
                    }
                    return true;
                }
            }
            Ev::Paint => self.dirty = true,
            _ => {}
        }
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
        let k = self.win.scale;
        let (w, h) = self.win.size();
        let p = rect(EDGE, EDGE, w - EDGE * 2.0, h - EDGE * 2.0);
        let seed = rect(self.from_x - 30.0, p.bottom() - 20.0, 60.0, 20.0);
        cx.glass(&self.win, self.back.plate(), &[Shape::new(seed.lerp(&p, t), lerp(10.0, 20.0, clamp01(t)))], |l| {
            l.opacity = clamp01(t * 4.0);
            l.amount = l.amount.max(0.36);
            l.frost = l.frost.max(0.9);
        });
        for c in &self.cards {
            if c.thumb != 0 {
                let r = c.pic.scale(k);
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                    rcDestination: RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
                    rcSource: c.crop,
                    opacity: (clamp01((t - 0.55) * 2.4) * 255.0) as u8,
                    fVisible: true.into(),
                    ..Default::default()
                };
                unsafe {
                    let _ = DwmUpdateThumbnailProperties(c.thumb, &props);
                }
            }
        }
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.5) * 2.2));
        let px = (40.0 * k) as u32;
        for (i, card) in self.cards.iter().enumerate() {
            let hot = self.hover == Some(i);
            if hot {
                c.fill_round(card.rect.inset(-5.0, -5.0), 14.0, ink.alpha(0.12));
            }
            c.text(
                &card.title,
                rect(card.rect.x + 4.0, card.rect.y, card.rect.w - if hot { 32.0 } else { 8.0 }, HEAD - 4.0),
                Style::new(12.0).medium(),
                ink,
            );
            if hot {
                let b = Self::close_box(card.rect);
                c.circle(b.cx(), b.cy(), 9.0, ink.alpha(0.16));
                c.symbol_w(Sym::Close, b.inset(6.0, 6.0), ink, 1.5);
            }
            if card.thumb == 0 {
                c.fill_round(card.pic, 8.0, ink.alpha(0.10));
                if let Some(ic) = cx.icon(&self.key, &[px], px) {
                    draw_icon(&c, ic, Rect::from_center(card.pic.cx(), card.pic.cy(), 40.0, 40.0), 1.0);
                }
            }
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        for c in &self.cards {
            if c.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(c.thumb);
                }
            }
        }
    }
}
