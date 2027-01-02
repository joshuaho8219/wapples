//! Glass popup menus.

use crate::anim::Spring;
use crate::ctx::{Cmd, Ctx};
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::sys::win::Monitor;
use crate::ui::behind::Behind;
use crate::ui::window::{grab, Kind as WinKind, Pointer, Window};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug)]
pub enum Kind {
    Act(Box<Cmd>),
    Sub(Vec<Item>),
    /// A submenu that lives in another program and is read when opened.
    Native {
        hwnd: isize,
        menu: isize,
        index: u32,
    },
    Separator,
    /// Small, dim, not selectable.
    Header,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub key: String,
    pub enabled: bool,
    pub checked: bool,
    pub kind: Kind,
}

impl Item {
    pub fn new(label: impl Into<String>, cmd: Cmd) -> Item {
        Item { label: label.into(), key: String::new(), enabled: true, checked: false, kind: Kind::Act(Box::new(cmd)) }
    }
    pub fn sub(label: impl Into<String>, items: Vec<Item>) -> Item {
        Item { label: label.into(), key: String::new(), enabled: !items.is_empty(), checked: false, kind: Kind::Sub(items) }
    }
    pub fn separator() -> Item {
        Item { label: String::new(), key: String::new(), enabled: false, checked: false, kind: Kind::Separator }
    }
    pub fn header(label: impl Into<String>) -> Item {
        Item { label: label.into(), key: String::new(), enabled: false, checked: false, kind: Kind::Header }
    }
    pub fn key(mut self, k: impl Into<String>) -> Item {
        self.key = k.into();
        self
    }
    pub fn checked(mut self, on: bool) -> Item {
        self.checked = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Item {
        self.enabled = on;
        self
    }
    fn selectable(&self) -> bool {
        self.enabled && !matches!(self.kind, Kind::Separator | Kind::Header)
    }
    fn height(&self) -> f32 {
        match self.kind {
            Kind::Separator => 11.0,
            Kind::Header => 24.0,
            _ => ROW,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Hang from the anchor's bottom edge.
    Below,
    /// Sit centred above the anchor.
    Above,
    /// Open at the anchor's top-left corner.
    At,
    /// Beside a parent item.
    Side,
}

#[derive(Clone, Debug)]
pub struct MenuRequest {
    pub items: Vec<Item>,
    pub anchor: IRect,
    pub place: Place,
    /// Identifies who opened it, so the menu bar knows its own menus.
    pub owner: u32,
}

pub const ROW: f32 = 26.0;
const PAD: f32 = 6.0;
const EDGE: f32 = 34.0;
const TEXT: Style = Style::new(13.0).medium();

/// The one in effect, in a plain list of choices. The arrow keys start from there.
fn chosen(items: &[Item]) -> Option<usize> {
    let mut on = items.iter().enumerate().filter(|i| i.1.checked).map(|i| i.0);
    on.next().filter(|_| on.next().is_none() && items.iter().all(Item::selectable))
}

struct Level {
    win: Window,
    back: Behind,
    items: Vec<Item>,
    /// Panel rect within the window, DIPs.
    panel: Rect,
    /// Item tops relative to the panel, before scrolling.
    tops: Vec<f32>,
    total: f32,
    scroll: f32,
    hover: Option<usize>,
    child: Option<usize>,
    open: Spring,
    from: (f32, f32),
    dirty: bool,
}

#[derive(Default)]
pub struct Menu {
    levels: Vec<Level>,
    pub owner: u32,
    /// Item whose submenu opens when the hover timer fires.
    pending: Option<(usize, usize)>,
    opened_at: f64,
    pointer: Pointer,
    /// The line that is lit was reached with the keyboard.
    by_key: bool,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        !self.levels.is_empty()
    }

    pub fn owns(&self, h: isize) -> bool {
        self.levels.iter().any(|l| l.win.id() == h)
    }

    pub fn open(&mut self, cx: &mut Ctx, rq: MenuRequest) {
        self.close(cx);
        if rq.items.is_empty() {
            return;
        }
        self.owner = rq.owner;
        self.opened_at = cx.now;
        (self.pointer, self.by_key) = (Pointer::default(), false);
        let m = cx.monitor_at(rq.anchor.l.max(rq.anchor.r - 1).min(rq.anchor.l + rq.anchor.w() / 2), rq.anchor.t.max(rq.anchor.b - 1));
        if let Some(l) = Level::new(cx, rq.items, rq.anchor, rq.place, &m) {
            self.levels.push(l);
            grab::start(cx.core, true);
        }
    }

    pub fn close(&mut self, cx: &mut Ctx) {
        if self.is_open() {
            self.levels.clear();
            self.owner = 0;
            self.pending = None;
            cx.timers.cancel(Tick::SubmenuOpen);
            grab::stop();
        }
    }

    fn open_child(&mut self, cx: &mut Ctx, level: usize, item: usize) {
        self.levels.truncate(level + 1);
        let l = &self.levels[level];
        let items = match &l.items[item].kind {
            Kind::Sub(v) => v.clone(),
            Kind::Native { hwnd, menu, index } => crate::sys::menus::read(*hwnd, *menu, *index),
            _ => return,
        };
        if items.is_empty() {
            return;
        }
        let r = l.item_rect(item);
        let k = l.win.scale;
        let anchor = irect(
            l.win.rect.l + ((l.panel.x + 2.0) * k) as i32,
            l.win.rect.t + ((r.y - PAD) * k) as i32,
            l.win.rect.l + ((l.panel.right() - 2.0) * k) as i32,
            l.win.rect.t + ((r.bottom()) * k) as i32,
        );
        let m = cx.monitor_at(anchor.l, anchor.t);
        self.levels[level].child = Some(item);
        self.levels[level].dirty = true;
        if let Some(c) = Level::new(cx, items, anchor, Place::Side, &m) {
            self.levels.push(c);
        }
    }

    fn choose(&mut self, cx: &mut Ctx, level: usize, item: usize) {
        let it = &self.levels[level].items[item];
        if !it.selectable() {
            return;
        }
        match &it.kind {
            Kind::Act(c) => {
                let c = (**c).clone();
                self.close(cx);
                cx.cmd(c);
            }
            _ => self.open_child(cx, level, item),
        }
    }

    pub fn event(&mut self, cx: &mut Ctx, h: isize, ev: &Ev) {
        let Some(li) = self.levels.iter().position(|l| l.win.id() == h) else { return };
        match *ev {
            Ev::Move(x, y) => {
                let l = &mut self.levels[li];
                if !self.pointer.moved(&l.win, x, y) {
                    return;
                }
                self.by_key = false;
                let (dx, dy) = l.win.dip(x, y);
                let hit = l.hit(dx, dy);
                if hit != l.hover {
                    l.hover = hit;
                    l.dirty = true;
                    let same_child = hit.is_some() && hit == l.child;
                    if !same_child {
                        self.pending = hit.map(|i| (li, i));
                        cx.after(Tick::SubmenuOpen, 0.12);
                    }
                }
            }
            Ev::Leave if !self.by_key => {
                let l = &mut self.levels[li];
                // Keep the parent row lit while the pointer is in its submenu.
                l.hover = l.child;
                l.dirty = true;
            }
            Ev::Up(Btn::Left | Btn::Right, x, y) => {
                let l = &self.levels[li];
                let (dx, dy) = l.win.dip(x, y);
                match l.hit(dx, dy) {
                    Some(i) => self.choose(cx, li, i),
                    // Ignore the release that belongs to the press which opened the menu.
                    None if !l.panel.contains(dx, dy) && cx.now - self.opened_at > 0.25 => self.close(cx),
                    None => {}
                }
            }
            Ev::Wheel(d, ..) => {
                let l = &mut self.levels[li];
                l.scroll = (l.scroll - d * ROW * 2.0).clamp(0.0, (l.total - l.panel.h).max(0.0));
                l.dirty = true;
            }
            Ev::Paint => self.levels[li].dirty = true,
            _ => {}
        }
    }

    pub fn key(&mut self, cx: &mut Ctx, vk: u32) {
        let Some(li) = self.levels.len().checked_sub(1) else { return };
        self.by_key = true;
        let step = |l: &mut Level, d: i32| {
            let n = l.items.len() as i32;
            let mut i = l.hover.or_else(|| chosen(&l.items)).map_or(if d > 0 { -1 } else { n }, |i| i as i32);
            for _ in 0..n {
                i = (i + d).rem_euclid(n);
                if l.items[i as usize].selectable() {
                    l.hover = Some(i as usize);
                    l.reveal(i as usize);
                    break;
                }
            }
            l.dirty = true;
        };
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE => self.close(cx),
            VK_DOWN => step(&mut self.levels[li], 1),
            VK_UP => step(&mut self.levels[li], -1),
            VK_LEFT if li > 0 => {
                self.levels.pop();
                let p = &mut self.levels[li - 1];
                p.child = None;
                p.dirty = true;
            }
            VK_RIGHT => {
                if let Some(i) = self.levels[li].hover {
                    if matches!(self.levels[li].items[i].kind, Kind::Sub(_) | Kind::Native { .. }) {
                        self.open_child(cx, li, i);
                        if let Some(c) = self.levels.get_mut(li + 1) {
                            step(c, 1);
                        }
                    }
                }
            }
            VK_RETURN => {
                if let Some(i) = self.levels[li].hover {
                    self.choose(cx, li, i);
                }
            }
            // To the next one that begins with this letter.
            VIRTUAL_KEY(c @ (0x30..=0x39 | 0x41..=0x5a)) => {
                let (l, c) = (&mut self.levels[li], char::from(c as u8).to_ascii_lowercase());
                let (n, from) = (l.items.len(), l.hover.or_else(|| chosen(&l.items)).map_or(0, |i| i + 1));
                let begins = |i: &usize| l.items[*i].selectable() && l.items[*i].label.to_lowercase().starts_with(c);
                if let Some(i) = (0..n).map(|d| (from + d) % n).find(begins) {
                    l.hover = Some(i);
                    l.reveal(i);
                    l.dirty = true;
                }
            }
            _ => {}
        }
    }

    pub fn timer(&mut self, cx: &mut Ctx) {
        let Some((li, i)) = self.pending.take() else { return };
        if self.levels.get(li).is_none_or(|l| l.hover != Some(i)) {
            return;
        }
        let has_sub = self.levels[li].items[i].enabled && matches!(self.levels[li].items[i].kind, Kind::Sub(_) | Kind::Native { .. });
        if self.levels.len() > li + 1 {
            self.levels.truncate(li + 1);
            self.levels[li].child = None;
            self.levels[li].dirty = true;
        }
        if has_sub {
            self.open_child(cx, li, i);
        }
    }

    /// Advance animation and draw. Returns true while still moving.
    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let mut busy = false;
        for l in &mut self.levels {
            let moving = l.open.step(dt);
            busy |= moving;
            l.dirty |= l.back.fresh(&cx.gpu, cx.now);
            if moving || l.dirty {
                l.dirty = false;
                l.draw(cx);
            }
        }
        busy
    }
}

impl Level {
    fn new(cx: &mut Ctx, items: Vec<Item>, anchor: IRect, place: Place, m: &Monitor) -> Option<Level> {
        let k = m.scale;
        let (mut wl, mut wk) = (0.0f32, 0.0f32);
        for i in &items {
            wl = wl.max(canvas::text_width(&cx.gpu, &i.label, TEXT));
            wk = wk.max(canvas::text_width(&cx.gpu, &i.key, TEXT));
        }
        let any_check = items.iter().any(|i| i.checked);
        let any_sub = items.iter().any(|i| matches!(i.kind, Kind::Sub(_) | Kind::Native { .. }));
        let lead = if any_check { 26.0 } else { 14.0 };
        let trail = if any_sub { 28.0 } else { 14.0 };
        let w = (lead + wl + if wk > 0.0 { wk + 28.0 } else { 0.0 } + trail + PAD * 2.0).clamp(170.0, 460.0).ceil();
        let mut tops = vec![];
        let mut y = PAD;
        for i in &items {
            tops.push(y);
            y += i.height();
        }
        let total = y + PAD;
        let work = if place == Place::Side || place == Place::At { m.work } else { m.rect };
        let maxh = (work.h() as f32 / k - 48.0).max(120.0);
        let h = total.min(maxh);
        let (pw, ph) = ((w * k).round() as i32, (h * k).round() as i32);
        let (mut x, mut y) = match place {
            Place::Below => (anchor.l, anchor.b + (5.0 * k) as i32),
            Place::Above => (anchor.l + anchor.w() / 2 - pw / 2, anchor.t - ph - (10.0 * k) as i32),
            Place::At => (anchor.l, anchor.t),
            Place::Side => (anchor.r, anchor.t),
        };
        let gap = (6.0 * k) as i32;
        if place == Place::Side && x + pw > m.rect.r - gap {
            x = anchor.l - pw;
        }
        if place == Place::At && y + ph > work.b - gap {
            y = (anchor.t - ph).max(work.t + gap);
        }
        x = x.clamp(m.rect.l + gap, (m.rect.r - pw - gap).max(m.rect.l + gap));
        y = y.clamp(m.rect.t + gap, (m.rect.b - ph - gap).max(m.rect.t + gap));
        let e = (EDGE * k).round() as i32;
        let wr = irect(x - e, y - e, x + pw + e, y + ph + e);
        let win = Window::new(&cx.gpu, WinKind::Panel, "Menu", wr, k).ok()?;
        let back = cx.behind(&win);
        let panel = rect(EDGE, EDGE, pw as f32 / k, ph as f32 / k);
        let from = ((anchor.l + anchor.w() / 2 - wr.l) as f32 / k, if place == Place::Above { panel.bottom() } else { panel.y });
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.26, 0.86);
        open.to(1.0);
        let mut l = Level { win, back, items, panel, tops, total, scroll: 0.0, hover: None, child: None, open, from, dirty: true };
        // A long list begins where the choice is now.
        if let Some(i) = l.items.iter().position(|i| i.checked).filter(|_| total > panel.h) {
            l.scroll = (l.tops[i] - panel.h * 0.4).clamp(0.0, total - panel.h);
        }
        l.draw(cx);
        l.win.show();
        l.win.raise();
        Some(l)
    }

    fn item_rect(&self, i: usize) -> Rect {
        rect(self.panel.x + PAD, self.panel.y + self.tops[i] - self.scroll, self.panel.w - PAD * 2.0, self.items[i].height())
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.panel.contains(x, y) {
            return None;
        }
        (0..self.items.len()).find(|&i| self.item_rect(i).contains(x, y) && self.items[i].selectable())
    }

    fn reveal(&mut self, i: usize) {
        let (t, h) = (self.tops[i], self.items[i].height());
        self.scroll = self.scroll.min(t - PAD).max(t + h + PAD - self.panel.h).clamp(0.0, (self.total - self.panel.h).max(0.0));
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let t = self.open.value;
        // Grow out of whatever was clicked.
        let seed = rect(
            self.from.0.clamp(self.panel.x + 20.0, self.panel.right() - 20.0) - 20.0,
            self.from.1 - if self.from.1 > self.panel.cy() { 24.0 } else { 0.0 },
            40.0,
            24.0,
        );
        let shape = seed.lerp(&self.panel, t);
        cx.glass(&self.win, self.back.plate(), &[Shape::new(shape, lerp(12.0, 14.0, t))], |l| {
            l.opacity = clamp01(t * 3.0);
            // Menus are for reading, so never let them get quite as clear as the dock.
            l.amount = l.amount.max(if l.tint.luma() < 0.5 { 0.60 } else { 0.58 });
            l.frost = 1.0;
        });
        let Some(s) = &self.win.surface else { return };
        let ink = cx.ink(self.back.luma);
        let mut c = s.canvas(&cx.gpu);
        c.set_opacity(clamp01((t - 0.45) * 2.2));
        c.push_clip(shape.inset(0.0, 2.0));
        let any_check = self.items.iter().any(|i| i.checked);
        let lead = if any_check { 26.0 } else { 12.0 };
        for (i, it) in self.items.iter().enumerate() {
            let r = self.item_rect(i);
            if r.bottom() < self.panel.y || r.y > self.panel.bottom() {
                continue;
            }
            match it.kind {
                Kind::Separator => {
                    c.fill(rect(r.x + 8.0, r.cy(), r.w - 16.0, 1.0).snap(self.win.scale), ink.alpha(0.13));
                    continue;
                }
                Kind::Header => {
                    c.text(&it.label, rect(r.x + 12.0, r.y, r.w - 24.0, r.h), Style::new(11.0).semi(), ink.alpha(0.50));
                    continue;
                }
                _ => {}
            }
            let lit = self.hover == Some(i) || self.child == Some(i);
            if lit {
                c.fill_round(r, 8.0, cx.accent);
            }
            let col = if lit { on_accent(cx.accent) } else { ink.alpha(if it.enabled { 0.95 } else { 0.32 }) };
            if it.checked {
                c.symbol(Sym::Check, rect(r.x + 7.0, r.cy() - 7.0, 14.0, 14.0), col);
            }
            c.text(&it.label, rect(r.x + lead, r.y, r.w - lead - 10.0, r.h), TEXT, col);
            if matches!(it.kind, Kind::Sub(_) | Kind::Native { .. }) {
                c.symbol_w(Sym::Right, rect(r.right() - 20.0, r.cy() - 6.0, 12.0, 12.0), col.fade(0.7), 1.3);
            } else if !it.key.is_empty() {
                c.text(
                    &it.key,
                    rect(r.x + lead, r.y, r.w - lead - 12.0, r.h),
                    TEXT.right(),
                    if lit { col.fade(0.85) } else { col.fade(0.5) },
                );
            }
        }
        let _ = c.end();
        let _ = s.present(&cx.gpu);
    }
}

/// Black or white, whichever reads better on the accent colour.
pub fn on_accent(a: Color) -> Color {
    if a.luma() > 0.62 {
        hex(0x14151a)
    } else {
        Color::WHITE
    }
}
