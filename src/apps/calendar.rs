//! Calendar: events by month and by day, and reminders of them. It keeps them on this PC.

use super::clock::{moment, sheet, written};
use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::agenda::{Agenda, Event, Repeat, KINDS};
use crate::logic::alarms::parse_time;
use crate::logic::cal;
use crate::logic::when::{self, parts};
use crate::sys::clock as sys;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn path() -> std::path::PathBuf {
    config_dir().join("calendar.json")
}

/// What is in the calendar, for anybody who wants to know.
pub fn load() -> Agenda {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Today, as a number.
pub fn today() -> i64 {
    moment().local.div_euclid(86_400_000)
}

/// The time of day as the user is used to it.
pub fn clock_time(minutes: u32) -> String {
    written(minutes / 60 % 24, minutes % 60)
}

thread_local! {
    static STORE: RefCell<Option<Agenda>> = const { RefCell::new(None) };
    /// How many reminders are there.
    static SHOWN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Agenda) -> T) -> T {
    STORE.with(|s| f(s.borrow_mut().get_or_insert_with(load)))
}

/// Change something, keep it, and let the dock's process know that the next reminder may be another one.
fn change<T>(f: impl FnOnce(&mut Agenda) -> T) -> T {
    let r = with(f);
    let text = with(|s| serde_json::to_string_pretty(s).unwrap_or_default());
    let tmp = path().with_extension("tmp");
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir())?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path())
    };
    if let Err(e) = write() {
        crate::log!("calendar: {e}");
    }
    std::thread::spawn(|| core::ask_main(crate::app::ipc::ALARMS, ""));
    r
}

/// Put in an event that comes from elsewhere, as `add:` and its description in letters and digits.
pub fn add(what: &str) {
    let e = what.strip_prefix("add:").and_then(crate::logic::text::unhex).and_then(|s| serde_json::from_str::<Event>(&s).ok());
    if let Some(e) = e.filter(|e| !e.title.trim().is_empty()) {
        change(|a| a.put(Event { id: 0, ..e }));
    }
}

/// Take out what comes as `remove:`, its number, and the only day on which it is not to take place, if it is one.
pub fn remove(what: &str) {
    let mut p = what.strip_prefix("remove:").unwrap_or_default().split(':');
    if let Some(id) = p.next().and_then(|n| n.parse().ok()) {
        let only = p.next().and_then(|d| d.parse().ok());
        change(|a| a.remove(id, only));
    }
}

/// Whatever somebody has to be reminded of now, each as something to open.
pub fn due() -> Vec<String> {
    let v = change(|a| a.take_due(moment()));
    v.into_iter().map(|(id, day)| format!("ring:event:{id}:{day}")).collect()
}

fn color(of: usize) -> Color {
    hex(KINDS[of.min(KINDS.len() - 1)].1)
}

/// From when to when, in words.
fn span(e: &Event) -> String {
    match e.start {
        Some(s) => format!("{} – {}", clock_time(s), clock_time(s + e.long)),
        None if e.days > 1 => format!("{} days", e.days),
        None => "All day".into(),
    }
}

// ---- A reminder --------------------------------------------------------------------------------

/// A banner in the corner of the screen.
pub struct Reminder {
    key: String,
    title: String,
    note: String,
    day: i64,
    at: IRect,
    until: f64,
}

const WIDE: f32 = 356.0;
const TALL: f32 = 104.0;

impl Reminder {
    pub fn new(cx: &mut Ctx, what: &str) -> Option<Reminder> {
        let p: Vec<&str> = what.split(':').collect();
        let (id, day): (u64, i64) = (p.get(2)?.parse().ok()?, p.get(3)?.parse().ok()?);
        let e = with(|a| a.events.iter().find(|e| e.id == id).cloned())?;
        let when = match e.start {
            Some(s) => format!("{} at {}", when::name(day, today()), clock_time(s)),
            None => when::name(day, today()),
        };
        let note = if e.place.is_empty() { when } else { format!("{when}, {}", e.place) };
        let m = cx.primary();
        let px = |v: f32| (v * m.scale) as i32;
        let n = SHOWN.replace(SHOWN.get() + 1) as f32;
        let (x, y) = (m.work.r - px(WIDE + 14.0), m.work.t + px(12.0 + n * (TALL + 10.0)));
        unsafe {
            use windows::Win32::Media::Audio::*;
            let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_ASYNC);
        }
        let at = irect(x, y, x + px(WIDE), y + px(TALL));
        Some(Reminder { key: what.into(), title: e.title, note, day, at, until: now() + 900.0 })
    }
}

impl Drop for Reminder {
    fn drop(&mut self) {
        SHOWN.set(SHOWN.get().saturating_sub(1));
    }
}

impl App for Reminder {
    fn spec(&self) -> Spec {
        Spec { bar: TALL, dense: 0.62, bare: true, ..Spec::glass(WIDE, TALL).fixed() }
    }
    fn title(&self) -> String {
        self.title.clone()
    }
    fn about(&self) -> Option<&str> {
        Some(&self.key)
    }
    fn placed(&self) -> Option<IRect> {
        Some(self.at)
    }
    fn quiet(&self) -> bool {
        true
    }
    fn parked(&mut self) -> bool {
        true
    }

    fn view(&mut self, ui: &mut Ui) {
        let ink = ui.th.side;
        let (n, k) = (44.0, ui.c.scale());
        let px = finished(Drawn::App(crate::logic::icons::Icon::Calendar), (n * k).round() as u32, IconStyle::Tiles, ui.th.dark);
        if let Ok(b) = image::to_bitmap(&px, &ui.cx.gpu) {
            ui.c.bitmap(&b, rect(16.0, 15.0, n, n).snap(k), 1.0);
        }
        ui.text(&self.title, rect(72.0, 15.0, ui.w - 88.0, 22.0), Style::new(14.0).semi(), ink);
        ui.text(&self.note, rect(72.0, 36.0, ui.w - 88.0, 20.0), Style::new(12.5), ink.alpha(0.72));
        ui.th.ink = ink;
        let w = (ui.w - 88.0 - 8.0) * 0.5;
        let show = ui.button(rect(72.0, 64.0, w, 28.0), "Show", Tone::Plain);
        let close = ui.button(rect(80.0 + w, 64.0, w, 28.0), "Close", Tone::Main);
        if show {
            ui.cx.cmd(Cmd::Another(format!("day:{}", self.day)));
        }
        if show || close || ui.cx.now > self.until {
            ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
        }
    }

    fn again(&self) -> Option<f64> {
        Some((self.until - now()).max(0.1))
    }
}

// ---- The window --------------------------------------------------------------------------------

/// An event while it is being changed.
struct Draft {
    e: Event,
    new: bool,
    /// The day on which it was opened, for one that comes again and again.
    day: i64,
    whole: bool,
}

pub struct Calendar {
    year: i32,
    month: u32,
    /// The day that is selected.
    day: i64,
    /// Calendars that are not shown.
    hidden: [bool; KINDS.len()],
    draft: Option<Draft>,
}

const SIDE: f32 = 244.0;
const TOP: f32 = 52.0;
const TITLE: Id = tag("event title");
const PLACE: Id = tag("event place");
const DATE: Id = tag("event date");
const FROM: Id = tag("event from");
const TO: Id = tag("event to");
const NOTES: Id = tag("event notes");
const REPEATS: Id = tag("event repeats");
const ALERT: Id = tag("event alert");
const KIND: Id = tag("event calendar");
const ASK: u32 = 1;

/// Minutes before it begins.
const ALERTS: [(Option<u32>, &str); 9] = [
    (None, "None"),
    (Some(0), "At the time"),
    (Some(5), "5 minutes before"),
    (Some(10), "10 minutes before"),
    (Some(15), "15 minutes before"),
    (Some(30), "30 minutes before"),
    (Some(60), "1 hour before"),
    (Some(120), "2 hours before"),
    (Some(1440), "1 day before"),
];

mod cmd {
    pub const CLOSE: u32 = 1;
    pub const NEW: u32 = 2;
    pub const TODAY: u32 = 3;
    pub const BEFORE: u32 = 4;
    pub const AFTER: u32 = 5;
}

impl Calendar {
    pub fn new(_: &mut Ctx, what: &str) -> Calendar {
        let mut c = Calendar { year: 0, month: 0, day: 0, hidden: Default::default(), draft: None };
        c.go(today());
        c.turn_to(what);
        c
    }

    fn turn_to(&mut self, what: &str) {
        if let Some(d) = what.strip_prefix("day:").and_then(|d| d.parse().ok()) {
            self.go(d);
        }
    }

    fn go(&mut self, day: i64) {
        let (y, m, _) = parts(day);
        (self.year, self.month, self.day) = (y, m, day);
    }

    fn step(&mut self, months: i32) {
        let (_, _, d) = parts(self.day);
        let (y, m) = cal::add_months(self.year, self.month, months);
        let d = if (y, m) == (parts(today()).0, parts(today()).1) { parts(today()).2 } else { d.min(cal::days_in_month(y, m)) };
        self.go(cal::days(y, m, d));
    }

    fn edit(&mut self, st: &mut State, e: Event, new: bool, day: i64) {
        st.set_text(TITLE, &e.title);
        st.set_text(PLACE, &e.place);
        st.set_text(NOTES, &e.notes);
        st.set_text(DATE, &when::name(e.day, today()));
        let s = e.start.unwrap_or(540);
        st.set_text(FROM, &clock_time(s));
        st.set_text(TO, &clock_time(s + e.long));
        st.take_focus(TITLE);
        self.draft = Some(Draft { whole: e.start.is_none(), e, new, day });
    }

    fn fresh(&mut self, st: &mut State) {
        // At the next full hour, if it is for today.
        let now = (moment().local.rem_euclid(86_400_000) / 60_000) as u32;
        let start = if self.day == today() { ((now / 60 + 1) * 60).min(23 * 60) } else { 540 };
        let of = self.hidden.iter().position(|h| !h).unwrap_or(0);
        self.edit(st, Event { day: self.day, start: Some(start), of, alert: Some(10), ..Default::default() }, true, self.day);
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let was = ui.th.ink;
        let ink = ui.th.side;
        ui.th.ink = ink;
        let now = today();
        ui.text(&when::name(self.day, now), rect(18.0, 50.0, SIDE - 36.0, 24.0), Style::new(17.0).semi(), ink);
        if self.day - now == 0 || (self.day - now).abs() == 1 {
            let (_, m, d) = parts(self.day);
            let t = format!("{}, {} {d}", when::DAYS[when::weekday(self.day)], when::MONTHS[m as usize - 1]);
            ui.text(&t, rect(18.0, 73.0, SIDE - 36.0, 18.0), Style::new(12.0), ink.alpha(0.66));
        }
        // What there is on the day, and below that which calendars are shown.
        let low = KINDS.len() as f32 * 26.0 + 42.0;
        let view = rect(0.0, 100.0, SIDE, ui.h - 100.0 - low);
        let off = ui.roll(tag("agenda"), view);
        let all: Vec<(Event, i64, Option<(u32, u32)>)> =
            with(|a| a.on(self.day).into_iter().map(|o| (o.event.clone(), o.began, o.from)).collect());
        let all: Vec<_> = all.into_iter().filter(|o| !self.hidden[o.0.of.min(KINDS.len() - 1)]).collect();
        let mut y = view.y - off;
        let mut open = None;
        for (i, (e, began, from)) in all.iter().enumerate() {
            let tall = if e.place.is_empty() { 42.0 } else { 58.0 };
            let r = rect(12.0, y, SIDE - 24.0, tall);
            y += tall + 5.0;
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            let c = color(e.of);
            let t = ui.touch(nth("agenda event", i), r, &e.title);
            ui.c.fill_round(r, 8.0, c.alpha(if t.hover { 0.30 } else { 0.20 }));
            ui.c.fill_round(rect(r.x + 4.0, r.y + 5.0, 3.5, r.h - 10.0), 1.75, c);
            ui.text(&e.title, rect(r.x + 14.0, r.y + 4.0, r.w - 22.0, 18.0), Style::new(13.0).semi(), ink);
            let when = match from {
                Some((a, b)) => format!("{} – {}", clock_time(*a), clock_time(*b)),
                None => "All day".into(),
            };
            ui.text(&when, rect(r.x + 14.0, r.y + 21.0, r.w - 22.0, 16.0), Style::new(11.5).tabular(), ink.alpha(0.72));
            if !e.place.is_empty() {
                ui.text(&e.place, rect(r.x + 14.0, r.y + 37.0, r.w - 22.0, 16.0), Style::new(11.5), ink.alpha(0.72));
            }
            if t.clicked {
                open = Some((e.clone(), *began));
            }
        }
        if all.is_empty() {
            ui.text("No Events", rect(18.0, view.y + 4.0, SIDE - 36.0, 20.0), Style::new(13.0), ink.alpha(0.55));
        }
        ui.end_roll(tag("agenda"), y + off - view.y);
        if let Some((e, began)) = open {
            self.edit(ui.st, e, false, began);
            ui.again();
        }
        let y = ui.h - low + 8.0;
        ui.text("Calendars", rect(18.0, y, 120.0, 18.0), Style::new(11.5).semi(), ink.alpha(0.55));
        for (i, (name, c)) in KINDS.iter().enumerate() {
            let r = rect(14.0, y + 22.0 + i as f32 * 26.0, SIDE - 28.0, 24.0);
            let t = ui.touch(nth("calendar", i), r, name);
            let b = rect(r.x + 4.0, r.cy() - 7.5, 15.0, 15.0);
            let on = !self.hidden[i];
            ui.c.fill_round(b, 4.5, if on { hex(*c) } else { ink.alpha(0.12) });
            if on {
                ui.c.symbol_w(Sym::Check, b.inset(2.5, 2.5), Color::WHITE, 1.6);
            }
            ui.text(name, rect(r.x + 28.0, r.y, r.w - 32.0, r.h), Style::new(13.0), ink.alpha(if t.hover { 1.0 } else { 0.9 }));
            if t.clicked {
                self.hidden[i] = on;
                ui.again();
            }
        }
        ui.th.ink = was;
    }

    fn month(&mut self, ui: &mut Ui, s: Rect) {
        let th = ui.th;
        let now = today();
        ui.text(
            &format!("{} {}", when::MONTHS[self.month as usize - 1], self.year),
            rect(s.x + 20.0, s.y + 9.0, s.w * 0.5, 30.0),
            Style::new(20.0).semi(),
            th.ink,
        );
        let add = rect(s.right() - 42.0, s.y + 9.0, 30.0, 30.0);
        ui.pill(add);
        if ui.tool(add, Sym::Plus, "New Event", false, true).clicked {
            self.fresh(ui.st);
            ui.again();
        }
        let steps = rect(add.x - 168.0, s.y + 9.0, 158.0, 30.0);
        ui.pill(steps);
        if ui.tool(rect(steps.x, steps.y, 32.0, 30.0), Sym::Left, "Previous Month", false, true).clicked {
            self.step(-1);
            ui.again();
        }
        if ui.tool(rect(steps.right() - 32.0, steps.y, 32.0, 30.0), Sym::Right, "Next Month", false, true).clicked {
            self.step(1);
            ui.again();
        }
        let mid = rect(steps.x + 32.0, steps.y, steps.w - 64.0, 30.0);
        let t = ui.touch(tag("today"), mid, "Today");
        ui.text("Today", mid, Style::new(13.0).medium().center(), th.ink.alpha(if t.hover { 1.0 } else { 0.82 }));
        if t.clicked {
            self.go(now);
            ui.again();
        }
        let first = sys::first_weekday();
        let (w, top) = (s.w / 7.0, s.y + TOP + 22.0);
        for i in 0..7 {
            // Names begin with Monday here, and days of the week are counted from Sunday there.
            let name = when::DAYS[((first as usize + i) + 6) % 7];
            let r = rect(s.x + i as f32 * w, s.y + TOP, w - 9.0, 18.0);
            let short = if w < 92.0 { &name[..3] } else { name };
            ui.text(short, r, Style::new(11.5).medium().right(), th.dim());
        }
        let grid = cal::month_grid(self.year, self.month, first);
        let lead = grid.iter().position(|c| c.in_month).unwrap_or(0) as i64;
        let begin = cal::days(self.year, self.month, 1) - lead;
        // A sixth week is only there if it has to be.
        let rows = if grid[35..].iter().any(|c| c.in_month) { 6 } else { 5 };
        let h = (s.bottom() - top) / rows as f32;
        let room = (((h - 30.0) / 19.0).floor() as usize).max(1);
        let (mut open, mut pick, mut make) = (None, None, false);
        for i in 0..rows * 7 {
            let day = begin + i as i64;
            let r = rect(s.x + (i % 7) as f32 * w, top + (i / 7) as f32 * h, w, h);
            let inside = grid[i].in_month;
            let t = ui.touch(nth("day", i), r, &format!("Day {}", grid[i].day));
            let (sel, is) = (day == self.day, day == now);
            if sel {
                ui.c.fill(r, th.accent.alpha(if th.dark { 0.16 } else { 0.08 }));
            } else if when::weekday(day) >= 5 {
                ui.c.fill(r, th.ink.alpha(0.018));
            }
            ui.c.line(r.x, r.y, r.right(), r.y, 1.0 / ui.c.scale(), th.ink.alpha(0.12));
            if i % 7 > 0 {
                ui.c.line(r.x, r.y, r.x, r.bottom(), 1.0 / ui.c.scale(), th.ink.alpha(0.07));
            }
            let n = rect(r.right() - 31.0, r.y + 4.0, 24.0, 22.0);
            if is {
                ui.c.circle(n.cx(), n.cy(), 11.5, hex(0xf0443a));
            }
            let ink = if is { Color::WHITE } else { th.ink.alpha(if inside { 0.92 } else { 0.30 }) };
            ui.text(&grid[i].day.to_string(), n, Style::new(13.0).medium().center().tabular(), ink);
            let all: Vec<(Event, i64, Option<(u32, u32)>)> =
                with(|a| a.on(day).into_iter().map(|o| (o.event.clone(), o.began, o.from)).collect());
            let all: Vec<_> = all.into_iter().filter(|o| !self.hidden[o.0.of.min(KINDS.len() - 1)]).collect();
            let fits = if all.len() > room { room - 1 } else { all.len() };
            for (j, (e, began, from)) in all.iter().take(fits).enumerate() {
                let q = rect(r.x + 4.0, r.y + 28.0 + j as f32 * 19.0, r.w - 8.0, 17.0);
                let c = color(e.of);
                let t = ui.touch(nth("event", i * 40 + j), q, &e.title);
                let a = if inside { 1.0 } else { 0.5 };
                match from {
                    None => {
                        ui.c.fill_round(q, 5.0, c.alpha(a * if t.hover { 0.88 } else { 1.0 }));
                        ui.text(&e.title, q.inset(6.0, 0.0), Style::new(11.5).medium(), on_accent(c));
                    }
                    Some((at, _)) => {
                        if t.hover {
                            ui.c.fill_round(q, 5.0, c.alpha(0.16));
                        }
                        ui.c.circle(q.x + 7.0, q.cy(), 3.2, c.alpha(a));
                        let time = clock_time(*at);
                        let tw = if r.w > 128.0 { ui.width(&time, Style::new(10.5).tabular()) + 4.0 } else { 0.0 };
                        ui.text(&e.title, rect(q.x + 15.0, q.y, q.w - 19.0 - tw, q.h), Style::new(11.5).medium(), th.ink.alpha(a * 0.92));
                        if tw > 0.0 {
                            ui.text(
                                &time,
                                rect(q.right() - tw - 2.0, q.y, tw, q.h),
                                Style::new(10.5).right().tabular(),
                                th.ink.alpha(a * 0.55),
                            );
                        }
                    }
                }
                if t.clicked {
                    (open, pick) = (Some((e.clone(), *began)), Some(day));
                }
            }
            if all.len() > fits {
                let q = rect(r.x + 10.0, r.y + 28.0 + fits as f32 * 19.0, r.w - 14.0, 16.0);
                ui.text(&format!("{} more…", all.len() - fits), q, Style::new(11.0), th.dim());
            }
            if t.pressed {
                pick = Some(day);
            }
            make |= t.double;
        }
        if let Some(d) = pick.filter(|d| *d != self.day) {
            // Days of the month before or after are only looked at, until they are clicked twice.
            self.day = d;
            ui.again();
        }
        if let Some((e, began)) = open {
            self.edit(ui.st, e, false, began);
            ui.again();
        } else if make {
            self.go(self.day);
            self.fresh(ui.st);
            ui.again();
        }
    }

    fn form(&mut self, ui: &mut Ui) {
        if let Some(i) = ui.answer(ASK) {
            if let Some(d) = self.draft.take_if(|_| i < 2) {
                // All of them, or only this one.
                change(|a| a.remove(d.e.id, (i == 0).then_some(d.day)));
                return;
            }
        }
        let b = sheet(ui, 440.0, 456.0);
        let Some(d) = &mut self.draft else { return };
        let th = ui.th;
        let now = today();
        ui.text(if d.new { "New Event" } else { "Event" }, rect(b.x + 22.0, b.y + 16.0, 200.0, 24.0), Style::new(15.0).semi(), th.ink);
        let (lx, fx, fw) = (b.x + 22.0, b.x + 112.0, b.w - 134.0);
        let label = |ui: &Ui, y: f32, t: &str| ui.text(t, rect(lx, y, 86.0, 28.0), Style::new(13.0), th.dim());
        let mut y = b.y + 50.0;
        label(ui, y, "Title");
        let mut done = ui.boxed(TITLE, rect(fx, y, fw, 28.0), "Title", "What is it?").entered;
        y += 37.0;
        label(ui, y, "Location");
        done |= ui.boxed(PLACE, rect(fx, y, fw, 28.0), "Location", "Anywhere").entered;
        y += 37.0;
        label(ui, y, "All day");
        if ui.toggle(tag("all day"), rect(fx, y + 4.0, 36.0, 20.0), "All day", d.whole) {
            d.whole = !d.whole;
            ui.again();
        }
        y += 37.0;
        label(ui, y, "Date");
        let day = when::date(ui.st.text(DATE), now);
        let r = rect(fx, y, fw, 28.0);
        done |= ui.boxed(DATE, r, "Date", "Tuesday, or January 5").entered;
        if day.is_none() {
            ui.c.stroke_round(r, 6.5, 1.5, hex(0xf04438).alpha(0.7));
        }
        y += 37.0;
        let (from, to) = (parse_time(ui.st.text(FROM)), parse_time(ui.st.text(TO)));
        if d.whole {
            label(ui, y, "Days");
            let names: Vec<String> = (1..=14).map(|n| n.to_string()).collect();
            if let Some(n) = ui.popup(tag("event days"), rect(fx, y, 92.0, 28.0), "Days", &names, d.e.days.clamp(1, 14) as usize - 1) {
                d.e.days = n as u32 + 1;
            }
        } else {
            label(ui, y, "Time");
            let w = (fw - 30.0) * 0.5;
            for (id, x, name, t) in [(FROM, fx, "From", from), (TO, fx + w + 30.0, "Until", to)] {
                let r = rect(x, y, w, 28.0);
                done |= ui.boxed(id, r, name, "9:00").entered;
                if t.is_none() {
                    ui.c.stroke_round(r, 6.5, 1.5, hex(0xf04438).alpha(0.7));
                }
            }
            ui.text("to", rect(fx + w, y, 30.0, 28.0), Style::new(13.0).center(), th.dim());
        }
        y += 37.0;
        label(ui, y, "Repeat");
        let names = Repeat::ALL.map(|r| r.1.to_string());
        let cur = Repeat::ALL.iter().position(|r| r.0 == d.e.repeat).unwrap_or(0);
        if let Some(n) = ui.popup(REPEATS, rect(fx, y, 190.0, 28.0), "Repeat", &names, cur) {
            d.e.repeat = Repeat::ALL[n].0;
        }
        y += 37.0;
        label(ui, y, "Alert");
        let names = ALERTS.map(|a| a.1.to_string());
        let cur = ALERTS.iter().position(|a| a.0 == d.e.alert).unwrap_or(0);
        if let Some(n) = ui.popup(ALERT, rect(fx, y, 190.0, 28.0), "Alert", &names, cur) {
            d.e.alert = ALERTS[n].0;
        }
        y += 37.0;
        label(ui, y, "Calendar");
        let names = KINDS.map(|k| k.0.to_string());
        if let Some(n) = ui.popup(KIND, rect(fx, y, 190.0, 28.0), "Calendar", &names, d.e.of.min(KINDS.len() - 1)) {
            d.e.of = n;
        }
        ui.c.circle(fx + 206.0, y + 14.0, 5.0, color(d.e.of));
        y += 37.0;
        label(ui, y, "Notes");
        done |= ui.boxed(NOTES, rect(fx, y, fw, 28.0), "Notes", "").entered;
        let y = b.bottom() - 48.0;
        let (ok, no) = (ui.button_width("Save"), ui.button_width("Cancel"));
        let able = day.is_some() && (d.whole || from.is_some() && to.is_some()) && !ui.st.text(TITLE).trim().is_empty();
        let save = ui.button_if(rect(b.right() - 20.0 - ok, y, ok, 30.0), "Save", Tone::Main, able);
        let mut close = ui.button(rect(b.right() - 28.0 - ok - no, y, no, 30.0), "Cancel", Tone::Plain);
        if !d.new {
            let w = ui.button_width("Delete");
            if ui.button(rect(b.x + 20.0, y, w, 30.0), "Delete", Tone::Danger) {
                if d.e.repeat == Repeat::Never {
                    let id = d.e.id;
                    change(|a| a.remove(id, None));
                    close = true;
                } else {
                    ui.st.ask(Alert {
                        about: ASK,
                        title: "Delete this event?".into(),
                        text: "It takes place again and again.".into(),
                        buttons: vec![
                            ("Delete Only This Event".into(), Tone::Main),
                            ("Delete All of Them".into(), Tone::Danger),
                            ("Cancel".into(), Tone::Plain),
                        ],
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(day) = day.filter(|_| able && (save || done)) {
            let text = |id| ui.st.text(id).trim().to_string();
            let minutes = |t: Option<(u32, u32)>| t.map(|t| t.0 * 60 + t.1).unwrap_or(540);
            let (a, z) = (minutes(from), minutes(to));
            let e = Event {
                title: text(TITLE),
                place: text(PLACE),
                notes: text(NOTES),
                day,
                start: (!d.whole).then_some(a),
                // Something that ends before it begins goes on past midnight.
                long: if z > a { z - a } else { z + 1440 - a },
                ..d.e.clone()
            };
            change(|s| s.put(e));
            self.go(day);
            close = true;
        }
        if close {
            self.draft = None;
            ui.st.focus = 0;
            ui.again();
        }
    }
}

impl App for Calendar {
    fn spec(&self) -> Spec {
        Spec { bar: TOP, row: 26.0, ..Spec::glass(980.0, 660.0).least(720, 480) }
    }

    fn title(&self) -> String {
        "Calendar".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        self.sidebar(ui);
        let s = rect(SIDE, 7.0, ui.w - SIDE - 7.0, ui.h - 14.0);
        ui.c.fill_round(s, 12.0, ui.th.paper);
        ui.push_clip(s);
        self.month(ui, s);
        ui.pop_clip();
        if self.draft.is_some() {
            self.form(ui);
        }
    }

    fn menus(&self) -> Menus {
        vec![
            ("&File", vec![line("&New Event\tCtrl+N", cmd::NEW), line("&Close\tCtrl+W", cmd::CLOSE)]),
            (
                "&View",
                vec![
                    line("Go to &Today\tCtrl+T", cmd::TODAY),
                    line("&Previous Month\tCtrl+Left", cmd::BEFORE),
                    line("&Next Month\tCtrl+Right", cmd::AFTER),
                ],
            ),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            _ if self.draft.is_some() => {}
            cmd::NEW => self.fresh(st),
            cmd::TODAY => self.go(today()),
            cmd::BEFORE => self.step(-1),
            _ => self.step(1),
        }
    }

    fn key(&mut self, _: &mut Ctx, st: &mut State, vk: u32) -> bool {
        let k = VIRTUAL_KEY(vk as u16);
        if self.draft.is_some() {
            if k == VK_ESCAPE {
                self.draft = None;
                st.focus = 0;
                return true;
            }
            return false;
        }
        if key_down(VK_CONTROL) || key_down(VK_MENU) {
            return false;
        }
        match k {
            VK_LEFT => self.go(self.day - 1),
            VK_RIGHT => self.go(self.day + 1),
            VK_UP => self.go(self.day - 7),
            VK_DOWN => self.go(self.day + 7),
            VK_PRIOR => self.step(-1),
            VK_NEXT => self.step(1),
            VK_HOME => self.go(today()),
            VK_RETURN => self.fresh(st),
            _ => return false,
        }
        true
    }

    fn wheel(&mut self, _: &mut Ctx, st: &mut State, steps: f32) -> bool {
        if self.draft.is_some() || st.pos.0 < SIDE || steps.abs() < 0.5 {
            return false;
        }
        self.step(if steps > 0.0 { -1 } else { 1 });
        true
    }

    fn asked(&mut self, _: &mut Ctx, _: &mut State, what: &str) {
        self.turn_to(what);
    }

    fn again(&self) -> Option<f64> {
        // At midnight it is another day.
        Some(((86_400_000 - moment().local.rem_euclid(86_400_000)) as f64 / 1000.0 + 0.5).min(3600.0))
    }
}

/// What is on some days, in words: for the assistant.
pub fn told(from: i64, days: u32) -> String {
    let (a, now) = (load(), today());
    let called = |day: i64| match day - now {
        0 => format!("Today, {}", when::full(day)),
        1 => format!("Tomorrow, {}", when::full(day)),
        _ => when::full(day),
    };
    let mut out = vec![];
    for day in from..from + days.max(1) as i64 {
        let on = a.on(day);
        if on.is_empty() {
            if days <= 1 {
                out.push(format!("{}: nothing in the calendar", called(day)));
            }
            continue;
        }
        let each = on.iter().map(|o| {
            let place = if o.event.place.is_empty() { String::new() } else { format!(" at {}", o.event.place) };
            format!("{}{place}, {}", o.event.title, span(o.event))
        });
        out.push(format!("{}: {}", called(day), each.collect::<Vec<_>>().join("; ")));
    }
    if out.is_empty() {
        out.push(format!("Nothing from {} on for {days} days", called(from)));
    }
    out.join("\n")
}
