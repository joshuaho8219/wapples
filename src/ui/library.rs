//! The Library: every installed app on one sheet of glass.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::fuzzy;
use crate::sys::work::Job;
use crate::ui::field::Field;
use crate::ui::menu::{Item, MenuRequest, Place};
use crate::ui::window::{Kind, Pointer, Window};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const EDGE: f32 = 44.0;
const HEAD: f32 = 66.0;
const PAD: f32 = 22.0;
const CELL_W: f32 = 108.0;
const CELL_H: f32 = 108.0;
const ICON: f32 = 60.0;
const COLS: usize = 7;
const ROWS: f32 = 5.15;
const NAME: Style = Style::new(12.0).medium().center();

pub struct Library {
    win: Window,
    plate: Option<Plate>,
    luma: f32,
    field: Field,
    /// (app key, name) of everything matching the filter.
    apps: Vec<(String, String)>,
    pick: Option<usize>,
    press: Option<usize>,
    scroll: Spring,
    open: Spring,
    drag_bar: Option<f32>,
    pointer: Pointer,
    dirty: bool,
    pub closing: bool,
    px: u32,
}

impl Library {
    pub fn new(cx: &mut Ctx) -> Option<Library> {
        let m = cx.focus_monitor();
        let k = m.scale;
        let (w, h) = (PAD * 2.0 + CELL_W * COLS as f32, HEAD + CELL_H * ROWS);
        // Smaller displays get fewer rows rather than a clipped panel.
        let h = h.min(m.work.h() as f32 / k - 40.0);
        let (pw, ph) = (((w + EDGE * 2.0) * k) as i32, ((h + EDGE * 2.0) * k) as i32);
        let (x, y) = (m.work.l + (m.work.w() - pw) / 2, m.work.t + (m.work.h() - ph) / 2);
        let win = Window::new(&cx.gpu, Kind::Focus, "Launchpad", irect(x, y, x + pw, y + ph), k).ok()?;
        let plate = cx.snapshot(&win);
        let luma = plate.as_ref().map_or(0.5, |p| p.luma.get());
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.34, 0.84);
        open.to(1.0);
        if !cx.apps.indexed {
            cx.work.send(Job::IndexApps);
        }
        let mut l = Library {
            win,
            plate,
            luma,
            field: Field::new(cx.now),
            apps: vec![],
            pick: None,
            press: None,
            scroll: Spring::new(0.0, 0.22, 1.0).eps(0.2),
            open,
            drag_bar: None,
            pointer: Pointer::default(),
            dirty: true,
            closing: false,
            px: (ICON * k).round() as u32,
        };
        l.filter(cx);
        l.draw(cx);
        l.win.show();
        crate::sys::win::activate(l.win.hwnd);
        cx.after(Tick::CaretBlink, 0.53);
        Some(l)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    /// Icon size this panel loads, so it can be released afterwards.
    pub fn icon_px(&self) -> u32 {
        self.px
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    pub fn blink(&mut self, cx: &mut Ctx) {
        self.dirty = true;
        cx.after(Tick::CaretBlink, 0.53);
    }

    pub fn filter(&mut self, cx: &mut Ctx) {
        let q = self.field.text.trim().to_string();
        let hits: Vec<(i32, usize)> = cx
            .apps
            .listed()
            .into_iter()
            .map(|i| (i, &cx.apps.installed[i]))
            .filter_map(|(i, a)| fuzzy::score(&q, &a.name).max(fuzzy::score(&q, &a.also).filter(|_| !a.also.is_empty())).map(|s| (s, i)))
            .collect();
        let mut v: Vec<(i32, String, String)> =
            hits.into_iter().map(|(s, i)| (s, cx.apps.register_installed(i), cx.apps.installed[i].name.clone())).collect();
        if !q.is_empty() {
            v.sort_by_key(|x| std::cmp::Reverse(x.0));
        }
        self.apps = v.into_iter().map(|x| (x.1, x.2)).collect();
        self.pick = (!q.is_empty() && !self.apps.is_empty()).then_some(0);
        self.scroll.snap(0.0);
        self.dirty = true;
    }

    fn panel(&self) -> Rect {
        let (w, h) = self.win.size();
        rect(EDGE, EDGE, w - EDGE * 2.0, h - EDGE * 2.0)
    }

    fn grid(&self) -> Rect {
        let p = self.panel();
        rect(p.x + PAD, p.y + HEAD, p.w - PAD * 2.0, p.h - HEAD - 6.0)
    }

    fn cell(&self, i: usize) -> Rect {
        let g = self.grid();
        rect(g.x + (i % COLS) as f32 * CELL_W, g.y + (i / COLS) as f32 * CELL_H - self.scroll.value, CELL_W, CELL_H)
    }

    fn max_scroll(&self) -> f32 {
        (self.apps.len().div_ceil(COLS) as f32 * CELL_H + 10.0 - self.grid().h).max(0.0)
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.grid().contains(x, y) {
            return None;
        }
        (0..self.apps.len()).find(|i| self.cell(*i).contains(x, y))
    }

    fn launch(&mut self, cx: &mut Ctx, i: usize) {
        if let Some((k, _)) = self.apps.get(i) {
            cx.cmd(Cmd::Launch(k.clone()));
            self.closing = true;
        }
    }

    fn go(&mut self, d: i32) {
        if self.apps.is_empty() {
            return;
        }
        let n = self.apps.len() as i32;
        let i = self.pick.map_or(0, |p| (p as i32 + d).clamp(0, n - 1));
        self.pick = Some(i as usize);
        let y = (i as usize / COLS) as f32 * CELL_H;
        let s = self.scroll.target.min(y).max(y + CELL_H - self.grid().h);
        self.scroll.to(s.clamp(0.0, self.max_scroll()));
        self.dirty = true;
    }

    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) {
        match *ev {
            Ev::Char(c) => {
                self.field.insert(c);
                self.field.blink_from = cx.now;
                self.filter(cx);
            }
            Ev::Key { vk, down: true } => match VIRTUAL_KEY(vk as u16) {
                VK_ESCAPE if self.field.is_empty() => self.closing = true,
                VK_ESCAPE => {
                    self.field.set("");
                    self.filter(cx);
                }
                VK_DOWN => self.go(if self.pick.is_none() { 0 } else { COLS as i32 }),
                VK_UP => self.go(-(COLS as i32)),
                VK_LEFT if self.pick.is_some() => self.go(-1),
                VK_RIGHT if self.pick.is_some() => self.go(1),
                VK_RETURN => self.launch(cx, self.pick.unwrap_or(0)),
                _ => {
                    if self.field.key(vk, cx.core) == Some(true) {
                        self.filter(cx);
                    }
                    self.field.blink_from = cx.now;
                    self.dirty = true;
                }
            },
            Ev::Wheel(d, ..) => {
                self.scroll.go((self.scroll.target - d * CELL_H * 0.9).clamp(0.0, self.max_scroll()), cx.calm);
                self.dirty = true;
            }
            Ev::Move(x, y) if self.pointer.moved(&self.win, x, y) => {
                let (x, y) = self.win.dip(x, y);
                if let Some(off) = self.drag_bar {
                    let g = self.grid();
                    let v = ((y - off - g.y) / (g.h - self.thumb().h)).clamp(0.0, 1.0) * self.max_scroll();
                    self.scroll.snap(v);
                    self.dirty = true;
                    return;
                }
                let h = self.at(x, y);
                if h.is_some() && h != self.pick {
                    self.pick = h;
                    self.dirty = true;
                }
            }
            Ev::Down(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let t = self.thumb();
                if t.inset(-8.0, 0.0).contains(x, y) && self.max_scroll() > 0.0 {
                    self.drag_bar = Some(y - t.y);
                } else {
                    self.press = self.at(x, y);
                }
                self.dirty = true;
            }
            Ev::Up(b, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let was = self.press.take();
                self.dirty = true;
                if self.drag_bar.take().is_some() {
                    return;
                }
                match (b, self.at(x, y)) {
                    (Btn::Left, Some(i)) if was == Some(i) => self.launch(cx, i),
                    (Btn::Right, Some(i)) => {
                        let (key, _) = self.apps[i].clone();
                        let pinned = cx.cfg.dock.pins.clone().unwrap_or_default().iter().any(|p| cx.apps.register_pin(p) == key);
                        let mut v = vec![
                            Item::new("Open", Cmd::Launch(key.clone())),
                            if pinned {
                                Item::new("Remove from Dock", Cmd::Unpin(key.clone()))
                            } else {
                                Item::new("Keep in Dock", Cmd::Pin(key.clone()))
                            },
                        ];
                        if let Some(o) = crate::logic::ours::by_key(&key) {
                            if let Some(k) = cx.apps.original(&key) {
                                v.push(Item::separator());
                                v.push(Item::new(format!("Open Windows’ {}", o.of), Cmd::Launch(k)));
                            }
                        } else if let Some(a) = cx.apps.get(&key).filter(|a| !a.path.is_empty()) {
                            v.push(Item::separator());
                            v.push(Item::new("Run as Administrator", Cmd::OpenWith(format!("runas:{}", a.path), vec![])));
                            v.push(Item::new("Show in Finder", Cmd::Reveal(a.path.clone())));
                        }
                        let (sx, sy) = crate::sys::win::cursor();
                        cx.cmd(Cmd::Menu(MenuRequest { items: v, anchor: irect(sx, sy, sx + 1, sy + 1), place: Place::At, owner: 3 }));
                    }
                    (Btn::Left, None) if !self.panel().contains(x, y) => self.closing = true,
                    _ => {}
                }
            }
            Ev::Active(false) | Ev::Close => self.closing = true,
            Ev::Paint => self.dirty = true,
            _ => {}
        }
    }

    fn thumb(&self) -> Rect {
        let g = self.grid();
        let total = self.max_scroll() + g.h;
        let h = (g.h * g.h / total).max(36.0);
        let y = g.y + (g.h - h) * (self.scroll.value / self.max_scroll().max(1.0)).clamp(0.0, 1.0);
        rect(self.panel().right() - 11.0, y, 5.0, h)
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let busy = self.open.step(dt) | self.scroll.step(dt);
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
        busy
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let t = self.open.value;
        let p = self.panel();
        let g = lerp(0.93, 1.0, t);
        cx.glass(&self.win, self.plate.as_ref(), &[Shape::new(Rect::from_center(p.cx(), p.cy(), p.w * g, p.h * g), 32.0)], |l| {
            l.opacity = clamp01(t * 3.0);
            l.amount = l.amount.max(0.38);
            l.frost = 1.0;
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.35) * 2.0));
        let f = rect(p.cx() - 150.0, p.y + 16.0, 300.0, 36.0);
        c.fill_round(f, 18.0, ink.alpha(0.09));
        c.symbol(Sym::Search, rect(f.x + 12.0, f.y + 9.5, 17.0, 17.0), ink.alpha(0.6));
        self.field.draw(cx, &mut c, rect(f.x + 38.0, f.y, f.w - 52.0, f.h), Style::new(14.0).medium(), ink, "Search apps");
        let grid = self.grid();
        c.push_clip(rect(p.x, grid.y - 4.0, p.w, grid.h + 4.0));
        if self.apps.is_empty() {
            let msg = if !cx.apps.indexed {
                "Finding your apps…"
            } else if self.field.is_empty() {
                "No apps found"
            } else {
                "No matching apps"
            };
            c.text(msg, rect(p.x, grid.y + 60.0, p.w, 30.0), Style::new(15.0).medium().center(), ink.alpha(0.55));
        }
        for i in 0..self.apps.len() {
            let r = self.cell(i);
            if r.bottom() < grid.y - 4.0 || r.y > grid.bottom() {
                continue;
            }
            if self.pick == Some(i) {
                c.fill_round(r.inset(4.0, 3.0), 18.0, ink.alpha(if self.press == Some(i) { 0.16 } else { 0.09 }));
            }
            let ir = rect(r.cx() - ICON * 0.5, r.y + 13.0, ICON, ICON);
            match cx.icon(&self.apps[i].0, &[self.px], self.px) {
                Some(ic) => draw_icon(&c, ic, ir, 1.0),
                None => c.fill_round(ir, ICON * 0.27, ink.alpha(0.08)),
            }
            c.text(&self.apps[i].1, rect(r.x + 2.0, r.y + 78.0, r.w - 4.0, 20.0), NAME, ink.alpha(0.92));
        }
        c.pop_clip();
        if self.max_scroll() > 0.0 {
            c.fill_round(self.thumb(), 2.5, ink.alpha(if self.drag_bar.is_some() { 0.45 } else { 0.22 }));
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}
