//! The calendar that hangs from the clock.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::cal;
use crate::sys::clock;
use crate::ui::menu::on_accent;
use crate::ui::window::{grab, Kind, Window};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const W: f32 = 292.0;
const H: f32 = 386.0;
const EDGE: f32 = 36.0;
const CELL: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Prev,
    Next,
    Today,
    Alerts,
    Settings,
}

pub struct Calendar {
    win: Window,
    plate: Option<Plate>,
    luma: f32,
    open: Spring,
    from_x: f32,
    year: i32,
    month: u32,
    first: u32,
    days: [String; 7],
    hover: Option<Hit>,
    dirty: bool,
}

impl Calendar {
    pub fn new(cx: &mut Ctx, anchor: IRect) -> Option<Calendar> {
        let m = cx.monitor_at(anchor.l, anchor.t);
        let k = m.scale;
        let e = (EDGE * k) as i32;
        let (pw, ph) = ((W * k) as i32 + e * 2, (H * k) as i32 + e * 2);
        let x = (anchor.r - pw + e).min(m.rect.r - pw + e - (10.0 * k) as i32);
        let y = anchor.b + (8.0 * k) as i32 - e;
        let win = Window::new(&cx.gpu, Kind::Panel, "Calendar", irect(x, y, x + pw, y + ph), k).ok()?;
        let plate = cx.snapshot(&win);
        let luma = plate.as_ref().map_or(0.5, |p| p.luma.get());
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.34, 0.84);
        open.to(1.0);
        let st = clock::local();
        grab::start(cx.core, false);
        let mut c = Calendar {
            win,
            plate,
            luma,
            open,
            from_x: ((anchor.l + anchor.r) / 2 - x) as f32 / k,
            year: st.wYear as i32,
            month: st.wMonth as u32,
            first: clock::first_weekday(),
            days: clock::weekday_initials(),
            hover: None,
            dirty: true,
        };
        c.draw(cx);
        c.win.show();
        Some(c)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    fn panel() -> Rect {
        rect(EDGE, EDGE, W, H)
    }

    fn hits() -> [(Hit, Rect); 5] {
        let p = Self::panel();
        let y = p.y + 82.0;
        let b = p.bottom() - 46.0;
        [
            (Hit::Today, rect(p.x + 14.0, y, 150.0, 28.0)),
            (Hit::Prev, rect(p.right() - 78.0, y, 30.0, 28.0)),
            (Hit::Next, rect(p.right() - 44.0, y, 30.0, 28.0)),
            (Hit::Alerts, rect(p.x + 12.0, b, (W - 32.0) * 0.5, 34.0)),
            (Hit::Settings, rect(p.x + 20.0 + (W - 32.0) * 0.5, b, (W - 32.0) * 0.5, 34.0)),
        ]
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        let at = |s: &Self, x: i32, y: i32| {
            let (x, y) = s.win.dip(x, y);
            Self::hits().iter().find(|h| h.1.contains(x, y)).map(|h| h.0)
        };
        match *ev {
            Ev::Move(x, y) => {
                let h = at(self, x, y);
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
                match at(self, x, y) {
                    Some(Hit::Prev) => (self.year, self.month) = cal::add_months(self.year, self.month, -1),
                    Some(Hit::Next) => (self.year, self.month) = cal::add_months(self.year, self.month, 1),
                    Some(Hit::Today) => {
                        let st = clock::local();
                        (self.year, self.month) = (st.wYear as i32, st.wMonth as u32);
                    }
                    Some(Hit::Alerts) => {
                        cx.cmd(Cmd::Keys(vec![VK_LWIN, VK_N]));
                        return true;
                    }
                    Some(Hit::Settings) => {
                        cx.cmd(Cmd::Open("ms-settings:dateandtime".into()));
                        return true;
                    }
                    None => {
                        let (x, y) = self.win.dip(x, y);
                        return !Self::panel().contains(x, y);
                    }
                }
                self.dirty = true;
            }
            Ev::Wheel(d, ..) => {
                (self.year, self.month) = cal::add_months(self.year, self.month, if d > 0.0 { -1 } else { 1 });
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
        let p = Self::panel();
        let seed = rect(self.from_x - 40.0, p.y - 10.0, 80.0, 24.0);
        cx.glass(&self.win, self.plate.as_ref(), &[Shape::new(seed.lerp(&p, t), lerp(12.0, 24.0, clamp01(t)))], |l| {
            l.opacity = clamp01(t * 4.0);
            l.amount = l.amount.max(0.38);
            l.frost = l.frost.max(0.85);
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.5) * 2.2));
        let now = clock::local();
        c.text(&clock::time(&now, false), rect(p.x + 20.0, p.y + 14.0, W - 40.0, 40.0), Style::new(32.0).semi().tabular(), ink);
        c.text(
            &clock::date(&now, "dddd, MMMM d"),
            rect(p.x + 21.0, p.y + 53.0, W - 40.0, 20.0),
            Style::new(13.0).medium(),
            ink.alpha(0.66),
        );
        c.fill(rect(p.x + 18.0, p.y + 79.0, W - 36.0, 1.0).snap(self.win.scale), ink.alpha(0.12));
        for (h, r) in Self::hits() {
            let button = matches!(h, Hit::Alerts | Hit::Settings);
            let hot = self.hover == Some(h);
            if button || hot {
                c.fill_round(r, if button { 17.0 } else { 9.0 }, ink.alpha(if hot { 0.14 } else { 0.08 }));
            }
            match h {
                Hit::Prev => c.symbol(Sym::Left, r.inset(8.0, 7.0), ink),
                Hit::Next => c.symbol(Sym::Right, r.inset(8.0, 7.0), ink),
                Hit::Today => {
                    let st = SYSTEMTIME { wYear: self.year as u16, wMonth: self.month as u16, wDay: 1, ..Default::default() };
                    c.text(&clock::date(&st, "MMMM yyyy"), r.inset(7.0, 0.0), Style::new(14.0).semi(), ink);
                }
                Hit::Alerts => c.text("Notifications", r, Style::new(12.0).medium().center(), ink),
                Hit::Settings => c.text("Date Settings", r, Style::new(12.0).medium().center(), ink),
            }
        }
        let gx = p.x + (W - CELL * 7.0) * 0.5;
        let gy = p.y + 114.0;
        for i in 0..7u32 {
            let d = (self.first + i) % 7;
            c.text(&self.days[d as usize], rect(gx + i as f32 * CELL, gy, CELL, 18.0), Style::new(11.0).semi().center(), ink.alpha(0.48));
        }
        let ch = 33.5;
        for (i, cell) in cal::month_grid(self.year, self.month, self.first).iter().enumerate() {
            let r = rect(gx + (i % 7) as f32 * CELL, gy + 20.0 + (i / 7) as f32 * ch, CELL, ch);
            let today = cell.in_month && cell.day == now.wDay as u32 && self.month == now.wMonth as u32 && self.year == now.wYear as i32;
            if today {
                c.circle(r.cx(), r.cy(), 15.0, cx.accent);
            }
            let col = if today { on_accent(cx.accent) } else { ink.alpha(if cell.in_month { 0.95 } else { 0.28 }) };
            let st = if today { Style::new(13.0).semi() } else { Style::new(13.0).medium() };
            c.text(&cell.day.to_string(), r, st.center().tabular(), col);
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

impl Drop for Calendar {
    fn drop(&mut self) {
        grab::stop();
    }
}
