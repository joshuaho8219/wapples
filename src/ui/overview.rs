//! Overview: every open window, shrunk to fit so they can all be seen at once.
//!
//! The pictures are live thumbnails drawn by the compositor itself, so even a dozen moving
//! windows cost this program nothing.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::grid;
use crate::sys::win::{frame_rect, hw, id, window_rect, Monitor};
use crate::ui::window::{Kind, Pointer, Window};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const LABEL: f32 = 34.0;

struct Card {
    hwnd: isize,
    key: String,
    title: String,
    from: Rect,
    to: Rect,
    /// The part of the source window that is visible frame, excluding its invisible borders.
    crop: RECT,
    thumb: isize,
}

pub struct Sheet {
    /// The desktop as it is, over everything there is on it.
    desk: Option<(Window, isize, RECT)>,
    /// Backdrop, labels and highlights.
    back: Window,
    /// Hosts the thumbnails, above the backdrop.
    glass: Option<Window>,
    plate: Option<Plate>,
    cards: Vec<Card>,
    dirty: bool,
}

pub struct Overview {
    sheets: Vec<Sheet>,
    open: Spring,
    pick: Option<isize>,
    pointer: Pointer,
    pub closing: bool,
    done: bool,
}

impl Overview {
    pub fn new(cx: &mut Ctx) -> Option<Overview> {
        let mut sheets = vec![];
        for m in cx.monitors.clone() {
            sheets.extend(Sheet::new(cx, &m));
        }
        let first = sheets.first()?;
        crate::sys::win::activate(first.back.hwnd);
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.38, 0.92);
        open.to(1.0);
        Some(Overview { sheets, open, pick: None, pointer: Pointer::default(), closing: false, done: false })
    }

    pub fn owns(&self, h: isize) -> bool {
        self.sheets.iter().any(|s| s.back.id() == h)
    }

    pub fn finished(&self) -> bool {
        self.done
    }

    pub fn redraw(&mut self) {
        self.sheets.iter_mut().for_each(|s| s.dirty = true);
    }

    fn close(&mut self, cx: &mut Ctx, to: Option<isize>) {
        if self.closing {
            return;
        }
        self.closing = true;
        // Activate straight away so the window is already in front when the picture lands on it.
        if let Some(h) = to {
            cx.cmd(Cmd::Activate(h));
        }
        self.open.to(0.0);
        if cx.calm {
            self.open.snap(0.0);
        }
    }

    pub fn event(&mut self, cx: &mut Ctx, h: isize, ev: &Ev) {
        let Some(si) = self.sheets.iter().position(|s| s.back.id() == h) else { return };
        let s = &self.sheets[si];
        let hit = |x: i32, y: i32| {
            let (x, y) = s.back.dip(x, y);
            s.cards.iter().find(|c| rect(c.to.x, c.to.y, c.to.w, c.to.h + LABEL).contains(x, y)).map(|c| c.hwnd)
        };
        match *ev {
            Ev::Move(x, y) if self.pointer.moved(&s.back, x, y) => {
                let p = hit(x, y);
                if p != self.pick {
                    self.pick = p;
                    self.redraw();
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let p = hit(x, y);
                self.close(cx, p);
            }
            Ev::Up(Btn::Middle, x, y) => {
                if let Some(p) = hit(x, y) {
                    cx.cmd(Cmd::CloseWindow(p));
                    self.sheets[si].drop_card(p);
                }
            }
            Ev::Key { vk, down: true } => {
                let all: Vec<isize> = self.sheets.iter().flat_map(|s| s.cards.iter().map(|c| c.hwnd)).collect();
                let step = |d: i32| -> Option<isize> {
                    let n = all.len() as i32;
                    let i = self.pick.and_then(|p| all.iter().position(|a| *a == p)).map_or(if d > 0 { -1 } else { 0 }, |i| i as i32);
                    (n > 0).then(|| all[(i + d).rem_euclid(n) as usize])
                };
                match VIRTUAL_KEY(vk as u16) {
                    VK_ESCAPE => self.close(cx, None),
                    VK_RETURN | VK_SPACE => {
                        let p = self.pick;
                        self.close(cx, p);
                    }
                    VK_RIGHT | VK_DOWN | VK_TAB => {
                        self.pick = step(1);
                        self.redraw();
                    }
                    VK_LEFT | VK_UP => {
                        self.pick = step(-1);
                        self.redraw();
                    }
                    _ => {}
                }
            }
            // Taking focus brings a backdrop to the front, over its own pictures.
            Ev::Active(true) => {
                if let Some(g) = &s.glass {
                    g.raise();
                }
            }
            // Focus passing between our own sheets, one per display, is not leaving.
            Ev::Active(false) if self.open.value > 0.6 && !self.owns(id(unsafe { GetForegroundWindow() })) => self.close(cx, None),
            Ev::Close => self.close(cx, None),
            Ev::Paint => self.sheets[si].dirty = true,
            _ => {}
        }
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let busy = self.open.step(dt);
        let t = self.open.value;
        for s in &mut self.sheets {
            if busy || s.dirty {
                s.dirty = false;
                s.draw(cx, t, self.pick);
            }
        }
        if self.closing && !busy {
            self.done = true;
        }
        busy
    }
}

impl Sheet {
    fn new(cx: &mut Ctx, m: &Monitor) -> Option<Sheet> {
        let k = m.scale;
        let desk = Window::bare(&cx.gpu, "Overview Desktop", m.rect, k).and_then(|mut w| {
            let from = crate::sys::desktop::background()?;
            let thumb = unsafe { DwmRegisterThumbnail(w.hwnd, from) }.ok()?;
            let (o, r) = (window_rect(from), m.rect);
            w.show();
            w.raise();
            Some((w, thumb, RECT { left: r.l - o.l, top: r.t - o.t, right: r.r - o.l, bottom: r.b - o.t }))
        });
        let back = Window::new(&cx.gpu, Kind::Focus, "Overview", m.rect, k).map_err(|e| crate::log!("overview: {e}")).ok()?;
        let mut glass = Window::bare(&cx.gpu, "Overview Windows", m.rect, k);
        // Where the compositor has no picture of the desktop, there is the wallpaper, softly blurred.
        let plate = cx.back.small.get(&m.handle).filter(|_| desk.is_none()).and_then(|px| {
            let p = Plate::new(&cx.gpu, irect(0, 0, px.w as i32, px.h as i32), 9.0 * k).ok()?;
            p.upload(&cx.gpu, &px.data);
            Some(p)
        });
        let local = |r: IRect| rect((r.l - m.rect.l) as f32 / k, (r.t - m.rect.t) as f32 / k, r.w() as f32 / k, r.h() as f32 / k);
        let mine: Vec<_> = cx.desk.wins.iter().filter(|w| !w.minimized && cx.monitor_of(w.hwnd).handle == m.handle).cloned().collect();
        let from: Vec<Rect> = mine.iter().map(|w| local(frame_rect(hw(w.hwnd)))).collect();
        let (w, h) = (m.rect.w() as f32 / k, m.rect.h() as f32 / k);
        let area = rect(56.0, 60.0, w - 112.0, h - 60.0 - 118.0);
        let to = grid::arrange(&from, area, 30.0, LABEL);
        let cards = mine
            .into_iter()
            .zip(from)
            .zip(to)
            .map(|((w, from), to)| {
                let (o, f) = (window_rect(hw(w.hwnd)), frame_rect(hw(w.hwnd)));
                let crop = RECT { left: f.l - o.l, top: f.t - o.t, right: f.r - o.l, bottom: f.b - o.t };
                let thumb = glass.as_ref().and_then(|g| unsafe { DwmRegisterThumbnail(g.hwnd, hw(w.hwnd)) }.ok()).unwrap_or(0);
                Card { hwnd: w.hwnd, key: w.key, title: w.title, from, to, crop, thumb }
            })
            .collect();
        if let Some(g) = &mut glass {
            g.show();
        }
        let mut s = Sheet { desk, back, glass, plate, cards, dirty: true };
        s.draw(cx, if cx.calm { 1.0 } else { 0.0 }, None);
        s.back.show();
        if let Some(g) = &s.glass {
            g.raise();
        }
        Some(s)
    }

    fn drop_card(&mut self, h: isize) {
        if let Some(i) = self.cards.iter().position(|c| c.hwnd == h) {
            let c = self.cards.remove(i);
            if c.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(c.thumb);
                }
            }
            self.dirty = true;
        }
    }

    fn draw(&mut self, cx: &mut Ctx, t: f32, pick: Option<isize>) {
        let k = self.back.scale;
        for c in &self.cards {
            if c.thumb == 0 {
                continue;
            }
            let r = c.from.lerp(&c.to, t).scale(k);
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: r.x.round() as i32,
                    top: r.y.round() as i32,
                    right: r.right().round() as i32,
                    bottom: r.bottom().round() as i32,
                },
                rcSource: c.crop,
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(c.thumb, &p);
            }
        }
        let a = clamp01(t * 1.6);
        if let Some((w, thumb, from)) = &self.desk {
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: 0, top: 0, right: w.rect.w(), bottom: w.rect.h() },
                rcSource: *from,
                opacity: (a * 255.0) as u8,
                fVisible: true.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(*thumb, &p);
            }
        }
        let Some(s) = &self.back.surface else { return };
        let gpu = cx.gpu.clone();
        s.clear(&gpu);
        let mut c = s.canvas(&gpu);
        let (w, h) = self.back.size();
        c.set_opacity(a);
        if let Some(p) = &self.plate {
            if let Ok(b) = image_of(&gpu, p.soft()) {
                c.bitmap(&b, rect(0.0, 0.0, w, h), 1.0);
            }
        } else if self.desk.is_none() {
            c.fill(rect(0.0, 0.0, w, h), hex(if cx.dark { 0x16181d } else { 0xdfe3ea }));
        }
        c.fill(rect(0.0, 0.0, w, h), if cx.dark { Color::BLACK.alpha(0.34) } else { Color::BLACK.alpha(0.16) });
        if self.cards.is_empty() {
            c.text("No open windows", rect(0.0, h * 0.44, w, 40.0), Style::new(22.0).semi().center(), Color::WHITE.alpha(0.85));
        }
        let px = (26.0 * k).round() as u32;
        for card in &self.cards {
            let r = card.from.lerp(&card.to, t);
            let on = pick == Some(card.hwnd);
            if on {
                c.fill_round(r.inset(-6.0, -6.0), 14.0, cx.accent.alpha(0.95));
            }
            // Standing in for the thumbnail where the compositor cannot provide one.
            if card.thumb == 0 {
                c.fill_round(r, 9.0, if cx.dark { hex(0x2a2d34) } else { hex(0xf4f5f8) });
                let s = r.w.min(r.h) * 0.36;
                if let Some(ic) = cx.icon(&card.key, &[px], px) {
                    draw_icon(&c, ic, Rect::from_center(r.cx(), r.cy(), s.min(72.0), s.min(72.0)), 1.0);
                }
            }
            let st = Style::new(13.0).medium();
            let tw = c.measure(&card.title, st, 400.0).0.min(card.to.w.max(120.0) - 34.0).max(10.0);
            let l = Rect::from_center(r.cx(), r.bottom() + 19.0, tw + 48.0, 26.0);
            let fade = clamp01((t - 0.5) * 2.0);
            c.fill_round(l, 13.0, if on { cx.accent.alpha(0.95 * fade) } else { Color::BLACK.alpha(0.30 * fade) });
            if let Some(ic) = cx.icon(&card.key, &[px], px) {
                draw_icon(&c, ic, rect(l.x + 6.0, l.cy() - 9.0, 18.0, 18.0), fade);
            }
            c.text(&card.title, rect(l.x + 30.0, l.y, l.w - 40.0, l.h), st, Color::WHITE.alpha(fade));
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

/// View a GPU texture as a drawable bitmap.
fn image_of(gpu: &Gpu, t: &Tex) -> windows::core::Result<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::IDXGISurface;
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe { gpu.dc.CreateBitmapFromDxgiSurface(&t.tex.cast::<IDXGISurface>()?, Some(&props)) }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        if let Some((_, thumb, _)) = &self.desk {
            unsafe {
                let _ = DwmUnregisterThumbnail(*thumb);
            }
        }
        for c in &self.cards {
            if c.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(c.thumb);
                }
            }
        }
    }
}
