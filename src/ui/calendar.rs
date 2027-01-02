//! The calendar that hangs from the clock.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::agenda::{Agenda, KINDS};
use crate::logic::cal;
use crate::sys::clock;
use crate::ui::behind::Behind;
use crate::ui::menu::on_accent;
use crate::ui::window::{grab, Kind, Window};
use windows::Win32::Foundation::SYSTEMTIME;

const W: f32 = 292.0;
const H: f32 = 386.0;
const EDGE: f32 = 36.0;
const CELL: f32 = 36.0;
const ROW: f32 = 33.5;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Prev,
    Next,
    Today,
    Alerts,
    /// The app, or where there is none, the settings for date and time.
    Open,
    /// One of the days, counted from the first that is shown.
    Day(u8),
    /// One of the events today.
    Event(u8),
}

pub struct Calendar {
    win: Window,
    back: Behind,
    open: Spring,
    from_x: f32,
    year: i32,
    month: u32,
    first: u32,
    days: [String; 7],
    hover: Option<Hit>,
    dirty: bool,
    /// What is in the Calendar, if that is the one of ours, and what is still to come today: what it is, when,
    /// and its colour.
    agenda: Option<Agenda>,
    soon: Vec<(String, String, u32)>,
    /// How tall the panel is.
    tall: f32,
}

/// Room for one of today's events.
const EVENT: f32 = 30.0;

impl Calendar {
    pub fn new(cx: &mut Ctx, anchor: IRect) -> Option<Calendar> {
        let m = cx.monitor_at(anchor.l, anchor.t);
        let k = m.scale;
        let e = (EDGE * k) as i32;
        let agenda = crate::apps::stands_in(&cx.cfg, "calendar").then(crate::apps::calendar::load);
        let st = clock::local();
        let (today, now) = (crate::apps::calendar::today(), st.wHour as u32 * 60 + st.wMinute as u32);
        let soon: Vec<(String, String, u32)> = agenda.as_ref().map_or(vec![], |a| {
            let still = a.on(today).into_iter().filter(|o| o.from.is_none_or(|f| f.1 > now));
            let when = |f: Option<(u32, u32)>| f.map_or("All day".into(), |f| crate::apps::calendar::clock_time(f.0));
            still.take(3).map(|o| (o.event.title.clone(), when(o.from), KINDS[o.event.of.min(KINDS.len() - 1)].1)).collect()
        });
        let tall = H + if soon.is_empty() { 0.0 } else { soon.len() as f32 * EVENT + 8.0 };
        let (pw, ph) = ((W * k) as i32 + e * 2, (tall * k) as i32 + e * 2);
        let x = (anchor.r - pw + e).min(m.rect.r - pw + e - (10.0 * k) as i32);
        let y = anchor.b + (8.0 * k) as i32 - e;
        let win = Window::new(&cx.gpu, Kind::Panel, "Calendar", irect(x, y, x + pw, y + ph), k).ok()?;
        let back = cx.behind(&win);
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.34, 0.84);
        open.to(1.0);
        grab::start(cx.core, false);
        let mut c = Calendar {
            win,
            back,
            open,
            from_x: ((anchor.l + anchor.r) / 2 - x) as f32 / k,
            year: st.wYear as i32,
            month: st.wMonth as u32,
            first: clock::first_weekday(),
            days: clock::weekday_initials(),
            hover: None,
            dirty: true,
            agenda,
            soon,
            tall,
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

    fn panel(&self) -> Rect {
        rect(EDGE, EDGE, W, self.tall)
    }

    /// Where a day is, counted from the first that is shown.
    fn cell(&self, i: usize) -> Rect {
        let p = self.panel();
        rect(p.x + (W - CELL * 7.0) * 0.5 + (i % 7) as f32 * CELL, p.y + 134.0 + (i / 7) as f32 * ROW, CELL, ROW)
    }

    fn hits(&self) -> Vec<(Hit, Rect)> {
        let p = self.panel();
        let y = p.y + 82.0;
        let b = p.bottom() - 46.0;
        let mut v = vec![
            (Hit::Today, rect(p.x + 14.0, y, 150.0, 28.0)),
            (Hit::Prev, rect(p.right() - 78.0, y, 30.0, 28.0)),
            (Hit::Next, rect(p.right() - 44.0, y, 30.0, 28.0)),
            (Hit::Alerts, rect(p.x + 12.0, b, (W - 32.0) * 0.5, 34.0)),
            (Hit::Open, rect(p.x + 20.0 + (W - 32.0) * 0.5, b, (W - 32.0) * 0.5, 34.0)),
        ];
        let first = p.bottom() - 54.0 - self.soon.len() as f32 * EVENT;
        v.extend((0..self.soon.len()).map(|i| (Hit::Event(i as u8), rect(p.x + 12.0, first + i as f32 * EVENT, W - 24.0, EVENT - 3.0))));
        if self.agenda.is_some() {
            v.extend((0..42).map(|i| (Hit::Day(i as u8), self.cell(i))));
        }
        v
    }

    /// Returns true when the panel should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        let at = |s: &Self, x: i32, y: i32| {
            let (x, y) = s.win.dip(x, y);
            s.hits().iter().find(|h| h.1.contains(x, y)).map(|h| h.0)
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
                        cx.cmd(Cmd::Keys(crate::sys::win::notification_keys()));
                        return true;
                    }
                    Some(Hit::Open) if self.agenda.is_none() => {
                        cx.cmd(Cmd::Open("ms-settings:dateandtime".into()));
                        return true;
                    }
                    Some(h @ (Hit::Open | Hit::Day(_) | Hit::Event(_))) => {
                        let day = match h {
                            Hit::Day(i) => self.begin() + i as i64,
                            _ => crate::apps::calendar::today(),
                        };
                        crate::apps::show("calendar", &format!("day:{day}"));
                        return true;
                    }
                    None => {
                        let (x, y) = self.win.dip(x, y);
                        return !self.panel().contains(x, y);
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

    /// The first day that is shown, as a number.
    fn begin(&self) -> i64 {
        let lead = cal::month_grid(self.year, self.month, self.first).iter().position(|c| c.in_month).unwrap_or(0);
        cal::days(self.year, self.month, 1) - lead as i64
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
        let p = self.panel();
        let seed = rect(self.from_x - 40.0, p.y - 10.0, 80.0, 24.0);
        cx.glass(&self.win, self.back.plate(), &[Shape::new(seed.lerp(&p, t), lerp(12.0, 24.0, clamp01(t)))], |l| {
            l.opacity = clamp01(t * 4.0);
            l.amount = l.amount.max(0.38);
            l.frost = l.frost.max(0.85);
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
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
        for (h, r) in self.hits() {
            if let Hit::Day(_) = h {
                continue;
            }
            let button = matches!(h, Hit::Alerts | Hit::Open);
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
                Hit::Open => c.text(
                    if self.agenda.is_some() { "Open Calendar" } else { "Date Settings" },
                    r,
                    Style::new(12.0).medium().center(),
                    ink,
                ),
                Hit::Event(i) => {
                    let (name, when, color) = &self.soon[i as usize];
                    c.fill_round(rect(r.x + 8.0, r.y + 5.0, 3.5, r.h - 10.0), 1.75, hex(*color));
                    let tw = c.measure(when, Style::new(12.0).tabular(), 200.0).0 + 2.0;
                    c.text(name, rect(r.x + 19.0, r.y, r.w - 34.0 - tw, r.h), Style::new(13.0).medium(), ink);
                    c.text(when, rect(r.right() - tw - 8.0, r.y, tw, r.h), Style::new(12.0).tabular().right(), ink.alpha(0.62));
                }
                Hit::Day(_) => {}
            }
        }
        let gx = p.x + (W - CELL * 7.0) * 0.5;
        let gy = p.y + 114.0;
        for i in 0..7u32 {
            let d = (self.first + i) % 7;
            c.text(&self.days[d as usize], rect(gx + i as f32 * CELL, gy, CELL, 18.0), Style::new(11.0).semi().center(), ink.alpha(0.48));
        }
        let begin = self.begin();
        for (i, cell) in cal::month_grid(self.year, self.month, self.first).iter().enumerate() {
            let r = self.cell(i);
            if self.hover == Some(Hit::Day(i as u8)) {
                c.fill_round(Rect::from_center(r.cx(), r.cy(), 31.0, 31.0), 15.5, ink.alpha(0.10));
            }
            let today = cell.in_month && cell.day == now.wDay as u32 && self.month == now.wMonth as u32 && self.year == now.wYear as i32;
            if today {
                c.circle(r.cx(), r.cy(), 15.0, cx.accent);
            }
            let col = if today { on_accent(cx.accent) } else { ink.alpha(if cell.in_month { 0.95 } else { 0.28 }) };
            let st = if today { Style::new(13.0).semi() } else { Style::new(13.0).medium() };
            c.text(&cell.day.to_string(), r, st.center().tabular(), col);
            // A dot for each thing on that day, up to a point.
            if let Some(a) = self.agenda.as_ref().filter(|_| cell.in_month) {
                let on = a.on(begin + i as i64);
                let n = on.len().min(3);
                for (j, o) in on.iter().take(n).enumerate() {
                    let x = r.cx() + (j as f32 - (n as f32 - 1.0) * 0.5) * 5.0;
                    let kind = hex(KINDS[o.event.of.min(KINDS.len() - 1)].1);
                    c.circle(x, r.cy() + 11.0, 1.7, if today { on_accent(cx.accent) } else { kind });
                }
            }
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
