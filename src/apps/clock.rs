//! Clock: the time elsewhere, alarms, a stopwatch and timers.
//!
//! Alarms ring whether this runs or not, because the process with the dock knows when the next one is
//! due and opens this for it.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::alarms::*;
use crate::sys::clock as sys;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Time::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn path() -> std::path::PathBuf {
    config_dir().join("clock.json")
}

pub fn load() -> Store {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// This moment, by the clock of the PC.
pub fn moment() -> Moment {
    let n = |f: FILETIME| ((f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64) / 10_000 - 11_644_473_600_000;
    unsafe {
        let utc = GetSystemTimeAsFileTime();
        let mut local = FILETIME::default();
        let mut s = sys::local();
        // To the same millisecond as the other one, or the two would be apart by a little.
        let _ = FileTimeToSystemTime(&utc, &mut s);
        let mut l = SYSTEMTIME::default();
        let _ = SystemTimeToTzSpecificLocalTime(None, &s, &mut l);
        let _ = SystemTimeToFileTime(&l, &mut local);
        Moment { utc: n(utc), local: n(local) }
    }
}

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
    /// How many things are ringing.
    static RINGING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    STORE.with(|s| f(s.borrow_mut().get_or_insert_with(load)))
}

/// Change something, keep it, and let the dock's process know that the next alarm may be another one.
fn change<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    let r = with(f);
    let text = with(|s| serde_json::to_string_pretty(s).unwrap_or_default());
    let tmp = path().with_extension("tmp");
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir())?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path())
    };
    if let Err(e) = write() {
        crate::log!("clock: {e}");
    }
    std::thread::spawn(|| core::ask_main(crate::app::ipc::ALARMS, ""));
    r
}

/// Set something by words: `set:timer:` and seconds, or `set:alarm:`, hour and minute, each with a name after that.
pub fn set(what: &str) {
    let now = moment();
    let p: Vec<&str> = what.splitn(4, ':').collect();
    let text = |s: &str, or: &str| if s.trim().is_empty() { or.to_string() } else { s.trim().to_string() };
    match p[..] {
        [_, "timer", secs, label] => {
            let Some(length) = secs.parse::<i64>().ok().filter(|s| (1..=86_400).contains(s)).map(|s| s * 1000) else { return };
            change(|s| {
                let id = fresh(s);
                s.timers.push(Timer { id, label: text(label, "Timer"), length, ends: Some(now.utc + length), left: length });
            });
        }
        [_, "stop", "timer"] => change(|s| s.timers.retain(|t| t.ends.is_none())),
        [_, "stop", "alarm"] => change(|s| s.alarms.iter_mut().for_each(|a| (a.on, a.snoozed) = (false, None))),
        [_, "alarm", hour, rest] => {
            let (minute, label) = rest.split_once(':').unwrap_or((rest, ""));
            let (Ok(hour), Ok(minute)) = (hour.parse(), minute.parse()) else { return };
            if hour > 23 || minute > 59 {
                return;
            }
            change(|s| {
                let id = fresh(s);
                s.alarms.push(Alarm { id, hour, minute, label: text(label, "Alarm"), since: now.utc, ..Default::default() });
            });
        }
        _ => {}
    }
}

/// Whatever should ring now, each as something to open.
pub fn due() -> Vec<String> {
    let now = moment();
    let v = change(|s| s.take_due(now));
    let name = |d| match d {
        Due::Alarm(id) => format!("ring:alarm:{id}"),
        Due::Timer(id) => format!("ring:timer:{id}"),
    };
    v.into_iter().map(name).collect()
}

fn fresh(s: &Store) -> u64 {
    s.alarms.iter().map(|a| a.id).chain(s.timers.iter().map(|t| t.id)).max().unwrap_or(0) + 1
}

// ---- Something is ringing ----------------------------------------------------------------------

fn sound(on: bool) {
    use windows::Win32::Media::Audio::*;
    let media = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()) + r"\Media\Alarm01.wav";
    unsafe {
        if !on {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
        } else if std::path::Path::new(&media).exists() {
            let _ = PlaySoundW(&HSTRING::from(media), None, SND_FILENAME | SND_ASYNC | SND_LOOP | SND_NODEFAULT);
        } else {
            let _ = PlaySoundW(w!("SystemExclamation"), None, SND_ALIAS | SND_ASYNC | SND_LOOP);
        }
    }
}

/// A banner in the corner of the screen, for as long as something rings.
pub struct Ring {
    key: String,
    due: Due,
    title: String,
    note: String,
    at: IRect,
    /// Nobody is there, so it falls silent.
    until: f64,
    silent: bool,
}

const WIDE: f32 = 356.0;
const TALL: f32 = 104.0;

impl Ring {
    pub fn new(cx: &mut Ctx, what: &str) -> Option<Ring> {
        let mut p = what.split(':').skip(1);
        let (kind, n) = (p.next()?, p.next()?.parse().ok()?);
        let due = if kind == "timer" { Due::Timer(n) } else { Due::Alarm(n) };
        let t = sys::time(&sys::local(), false);
        let (title, note) = with(|s| match due {
            Due::Alarm(id) => s.alarms.iter().find(|a| a.id == id).map(|a| (a.label.clone(), format!("Alarm, {t}"))),
            Due::Timer(id) => s.timers.iter().find(|a| a.id == id).map(|a| {
                let name = if a.label.is_empty() { format!("{} timer", digits(a.length, false)) } else { a.label.clone() };
                (name, "Time is up".to_string())
            }),
        })?;
        let m = cx.primary();
        let px = |v: f32| (v * m.scale) as i32;
        // Below any that ring already.
        let n = RINGING.get() as f32;
        let (x, y) = (m.work.r - px(WIDE + 14.0), m.work.t + px(12.0 + n * (TALL + 10.0)));
        if RINGING.replace(RINGING.get() + 1) == 0 {
            sound(true);
        }
        let at = irect(x, y, x + px(WIDE), y + px(TALL));
        Some(Ring { key: what.into(), due, title, note, at, until: now() + 600.0, silent: false })
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        RINGING.set(RINGING.get().saturating_sub(1));
        if RINGING.get() == 0 {
            sound(false);
        }
    }
}

impl App for Ring {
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

    fn view(&mut self, ui: &mut Ui) {
        if !self.silent && ui.cx.now > self.until {
            self.silent = true;
            sound(false);
        }
        let ink = ui.th.side;
        let (n, k) = (44.0, ui.c.scale());
        let px = finished(Drawn::App(crate::logic::icons::Icon::Clock), (n * k).round() as u32, IconStyle::Tiles, ui.th.dark);
        if let Ok(b) = image::to_bitmap(&px, &ui.cx.gpu) {
            ui.c.bitmap(&b, rect(16.0, 15.0, n, n).snap(k), 1.0);
        }
        ui.text(&self.title, rect(72.0, 15.0, ui.w - 88.0, 22.0), Style::new(14.0).semi(), ink);
        ui.text(&self.note, rect(72.0, 36.0, ui.w - 88.0, 20.0), Style::new(12.5), ink.alpha(0.72));
        ui.th.ink = ink;
        let w = (ui.w - 88.0 - 8.0) * 0.5;
        let (a, b) = (rect(72.0, 64.0, w, 28.0), rect(80.0 + w, 64.0, w, 28.0));
        let now = moment();
        let (other, done) = match self.due {
            Due::Alarm(id) => {
                let snooze = ui.button(a, "Snooze", Tone::Plain);
                if snooze {
                    change(|s| s.alarms.iter_mut().filter(|a| a.id == id).for_each(|a| a.snooze(now, 9)));
                }
                (snooze, ui.button(b, "Stop", Tone::Main))
            }
            Due::Timer(id) => {
                let again = ui.button(a, "Repeat", Tone::Plain);
                if again {
                    change(|s| {
                        s.timers.iter_mut().filter(|t| t.id == id).for_each(|t| {
                            t.left = t.length;
                            t.go(now);
                        })
                    });
                }
                (again, ui.button(b, "Stop", Tone::Main))
            }
        };
        if let (true, Due::Timer(id)) = (done, self.due) {
            change(|s| s.timers.retain(|t| t.id != id));
        }
        if other || done {
            ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
        }
    }

    fn again(&self) -> Option<f64> {
        (!self.silent).then(|| (self.until - now()).max(0.1))
    }

    fn parked(&mut self) -> bool {
        true
    }
}

// ---- The window --------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    World,
    Alarms,
    Stopwatch,
    Timers,
}

const TABS: [(Tab, &str); 4] =
    [(Tab::World, "World Clock"), (Tab::Alarms, "Alarms"), (Tab::Stopwatch, "Stopwatch"), (Tab::Timers, "Timers")];

/// What is open over the rest.
enum Sheet {
    City,
    /// An alarm as it is being changed, and whether it is a new one.
    Alarm(Alarm, bool),
}

pub struct Clock {
    tab: Tab,
    sheet: Option<Sheet>,
    /// Time zones by what Windows calls them.
    zones: Vec<DYNAMIC_TIME_ZONE_INFORMATION>,
    /// Hours, minutes and seconds of the next timer.
    length: [i64; 3],
    active: bool,
}

const CITY: Id = tag("find a city");
const LABEL: Id = tag("alarm label");
const TIME: Id = tag("alarm time");
const TIMER: Id = tag("timer label");
const TOP: f32 = 52.0;

mod cmd {
    pub const CLOSE: u32 = 1;
    pub const NEW: u32 = 2;
    pub const TAB: u32 = 10;
}

/// The name for the tab in a request, such as "alarms".
fn tab_of(what: &str) -> Option<Tab> {
    TABS.iter().find(|t| t.1.to_lowercase().starts_with(what)).map(|t| t.0).filter(|_| !what.is_empty())
}

fn face(ui: &Ui, c: (f32, f32), r: f32, t: &SYSTEMTIME, seconds: bool) {
    let day = (6..18).contains(&t.wHour);
    let (paper, ink) = if day { (Color::WHITE, hex(0x17181c)) } else { (hex(0x24262c), Color::WHITE) };
    ui.c.circle(c.0, c.1, r + 1.0, ui.th.ink.alpha(0.12));
    ui.c.circle(c.0, c.1, r, paper);
    let at = |turn: f32, d: f32| {
        let a = (turn - 0.25) * std::f32::consts::TAU;
        (c.0 + a.cos() * d, c.1 + a.sin() * d)
    };
    for i in 0..12 {
        let (a, b) = (at(i as f32 / 12.0, r * 0.90), at(i as f32 / 12.0, r * if i % 3 == 0 { 0.76 } else { 0.82 }));
        ui.c.line(a.0, a.1, b.0, b.1, if i % 3 == 0 { 2.0 } else { 1.2 }, ink.alpha(if i % 3 == 0 { 0.8 } else { 0.4 }));
    }
    let hand = |turn: f32, from: f32, to: f32, w: f32, col: Color| {
        let (a, b) = (at(turn, from * r), at(turn, to * r));
        ui.c.line(a.0, a.1, b.0, b.1, w, col);
    };
    let (h, m, s) = (t.wHour as f32, t.wMinute as f32, t.wSecond as f32);
    hand((h % 12.0 + m / 60.0) / 12.0, 0.0, 0.50, 3.4, ink);
    hand((m + s / 60.0) / 60.0, 0.0, 0.76, 2.4, ink);
    if seconds {
        hand(s / 60.0, -0.16, 0.84, 1.2, hex(0xf08a2e));
    }
    ui.c.circle(c.0, c.1, 2.8, hex(0xf08a2e));
}

/// The time zones that Windows knows.
fn all_zones() -> Vec<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut zones = vec![];
    for i in 0.. {
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
            break;
        }
        zones.push(z);
    }
    zones
}

/// What time it is in a city, or in the capital of a country, and how that is written in the list here.
pub fn time_in(city: &str) -> Option<(String, String)> {
    let want = city.split(',').next().unwrap_or("").trim().to_lowercase();
    let found = CITIES.iter().find(|c| c.0.to_lowercase() == want).or_else(|| CITIES.iter().find(|c| c.1.to_lowercase() == want));
    let c = found.or_else(|| CITIES.iter().find(|c| want.len() > 3 && c.0.to_lowercase().contains(&want)))?;
    let t = there(&all_zones(), c.0)?;
    Some((c.0.to_string(), format!("{} on {}", sys::time(&t, false), sys::long_date(&t))))
}

fn there(zones: &[DYNAMIC_TIME_ZONE_INFORMATION], city: &str) -> Option<SYSTEMTIME> {
    let key = CITIES.iter().find(|c| c.0 == city)?.2;
    let z = zones.iter().find(|z| from_wide(&z.TimeZoneKeyName) == key)?;
    unsafe {
        let u = windows::Win32::System::SystemInformation::GetSystemTime();
        // With the rules for summer time that are good this year.
        let (mut t, mut rules) = (SYSTEMTIME::default(), TIME_ZONE_INFORMATION::default());
        GetTimeZoneInformationForYear(u.wYear, Some(z), &mut rules).ok()?;
        SystemTimeToTzSpecificLocalTime(Some(&rules), &u, &mut t).ok()?;
        Some(t)
    }
}

impl Clock {
    pub fn new(_: &mut Ctx, what: &str) -> Clock {
        Clock { tab: tab_of(what).unwrap_or(Tab::World), sheet: None, zones: all_zones(), length: [0, 5, 0], active: true }
    }

    /// What the clocks say in a city.
    fn there(&self, city: &str) -> Option<SYSTEMTIME> {
        there(&self.zones, city)
    }

    fn head(&mut self, ui: &mut Ui) {
        let names: Vec<&str> = TABS.iter().map(|t| t.1).collect();
        let w = 388f32.min(ui.w - ui.lights - 70.0);
        let x = ((ui.w - w) * 0.5).max(ui.lights);
        let cur = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        if let Some(i) = ui.segment(tag("tabs"), rect(x, 11.0, w, 30.0), &names, cur) {
            self.tab = TABS[i].0;
            ui.again();
        }
        if matches!(self.tab, Tab::World | Tab::Alarms) {
            let b = rect(ui.w - 46.0, 11.0, 30.0, 30.0);
            ui.pill(b);
            if ui.tool(b, Sym::Plus, "Add", false, true).clicked {
                self.add(ui.st);
            }
        }
        ui.c.fill(rect(0.0, TOP - 1.0, ui.w, 1.0), ui.th.line());
    }

    fn add(&mut self, st: &mut State) {
        match self.tab {
            Tab::World => {
                self.sheet = Some(Sheet::City);
                st.set_text(CITY, "");
                st.take_focus(CITY);
            }
            Tab::Alarms => {
                let t = sys::local();
                let a = Alarm { id: 0, hour: (t.wHour as u32 + 1) % 24, ..Default::default() };
                self.edit(st, a, true);
            }
            _ => {}
        }
    }

    fn edit(&mut self, st: &mut State, a: Alarm, new: bool) {
        st.set_text(LABEL, &a.label);
        st.set_text(TIME, &written(a.hour, a.minute));
        st.take_focus(TIME);
        self.sheet = Some(Sheet::Alarm(a, new));
    }

    // ---- World clock ----

    fn world(&mut self, ui: &mut Ui, view: Rect) {
        let th = ui.th;
        let cities = with(|s| s.cities.clone());
        if cities.is_empty() {
            return nothing(ui, view, "No Cities", "Add one with the plus sign.");
        }
        let here = sys::local();
        let off = ui.roll(tag("world"), view);
        let n = ((view.w - 24.0) / 190.0).floor().max(1.0);
        let (w, h) = ((view.w - 24.0) / n, 226.0);
        for (i, name) in cities.iter().enumerate() {
            let (col, row) = (i as f32 % n, (i as f32 / n).floor());
            let r = rect(view.x + 12.0 + col * w, view.y + 12.0 + row * h - off, w, h).inset(6.0, 6.0);
            let t = ui.touch(nth("city", i), r, name);
            ui.c.fill_round(r, 16.0, th.ink.alpha(if t.hover { 0.065 } else { 0.04 }));
            let Some(at) = self.there(name) else {
                ui.text(name, r, Style::new(14.0).semi().center(), th.ink);
                continue;
            };
            face(ui, (r.cx(), r.y + 64.0), 48.0, &at, true);
            ui.text(name, rect(r.x + 8.0, r.y + 122.0, r.w - 16.0, 22.0), Style::new(14.0).semi().center(), th.ink);
            // Days are counted from the same midnight here and there.
            let num = |t: &SYSTEMTIME| crate::logic::cal::days(t.wYear as i32, t.wMonth as u32, t.wDay as u32);
            let apart =
                (num(&at) - num(&here)) * 1440 + (at.wHour as i64 - here.wHour as i64) * 60 + at.wMinute as i64 - here.wMinute as i64;
            let day = match num(&at) - num(&here) {
                0 => "Today",
                d if d > 0 => "Tomorrow",
                _ => "Yesterday",
            };
            let (hours, minutes) = (apart.abs() / 60, apart.abs() % 60);
            let gap = match (apart, minutes) {
                (0, _) => "same time".to_string(),
                (_, 0) => format!("{}{hours} h", if apart > 0 { "+" } else { "−" }),
                _ => format!("{}{hours} h {minutes}", if apart > 0 { "+" } else { "−" }),
            };
            ui.text(&format!("{day}, {gap}"), rect(r.x, r.y + 143.0, r.w, 18.0), Style::new(12.0).center(), th.dim());
            ui.text(&sys::time(&at, false), rect(r.x, r.y + 164.0, r.w, 32.0), Style::new(23.0).medium().center().tabular(), th.ink);
            if t.hover {
                let b = rect(r.right() - 30.0, r.y + 8.0, 22.0, 22.0);
                if ui.tool(b, Sym::Close, &format!("Remove {name}"), true, true).clicked {
                    change(|s| s.cities.retain(|c| c != name));
                    ui.again();
                }
            }
        }
        ui.end_roll(tag("world"), (cities.len() as f32 / n).ceil() * h + 24.0);
    }

    fn cities(&mut self, ui: &mut Ui) {
        let b = sheet(ui, 380.0, 440.0);
        let th = ui.th;
        let e = ui.search(CITY, rect(b.x + 18.0, b.y + 18.0, b.w - 36.0, 30.0), "City or country");
        let what = ui.st.text(CITY).to_lowercase();
        let have = with(|s| s.cities.clone());
        let found: Vec<_> = CITIES
            .iter()
            .filter(|c| !have.iter().any(|h| h == c.0))
            .filter(|c| what.is_empty() || c.0.to_lowercase().contains(&what) || c.1.to_lowercase().starts_with(&what))
            .collect();
        let view = rect(b.x + 8.0, b.y + 58.0, b.w - 16.0, b.h - 112.0);
        let off = ui.roll(tag("cities"), view);
        let mut pick = None;
        for (i, c) in found.iter().enumerate() {
            let r = rect(view.x, view.y + i as f32 * 30.0 - off, view.w, 30.0);
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            let t = ui.touch(tag(c.0) ^ 7, r, c.0);
            if t.hover || i == 0 && !what.is_empty() {
                ui.c.fill_round(r.inset(4.0, 1.0), 8.0, th.ink.alpha(0.07));
            }
            ui.text(c.0, rect(r.x + 16.0, r.y, r.w * 0.5, r.h), Style::new(13.0).medium(), th.ink);
            ui.text(c.1, rect(r.x + r.w * 0.5, r.y, r.w * 0.5 - 18.0, r.h), Style::new(12.0).right(), th.dim());
            if t.clicked || e.entered && i == 0 {
                pick = Some(c.0);
            }
        }
        ui.end_roll(tag("cities"), found.len() as f32 * 30.0);
        if let Some(c) = pick {
            change(|s| s.cities.push(c.into()));
            self.sheet = None;
            ui.again();
        }
        let w = ui.button_width("Cancel");
        if ui.button(rect(b.right() - 18.0 - w, b.bottom() - 42.0, w, 28.0), "Cancel", Tone::Plain) {
            self.sheet = None;
        }
    }

    // ---- Alarms ----

    fn alarms(&mut self, ui: &mut Ui, view: Rect) {
        let th = ui.th;
        let all = with(|s| s.alarms.clone());
        if all.is_empty() {
            return nothing(ui, view, "No Alarms", "Add one with the plus sign. It rings as long as Wapples runs and the PC is awake.");
        }
        let off = ui.roll(tag("alarms"), view);
        let mut edit = None;
        for (i, a) in all.iter().enumerate() {
            let r = rect(view.x + 18.0, view.y + 12.0 + i as f32 * 78.0 - off, view.w - 36.0, 70.0);
            let t = ui.touch(nth("alarm", i), r, &a.label);
            ui.c.fill_round(r, 16.0, th.ink.alpha(if t.hover { 0.065 } else { 0.04 }));
            let ink = if a.on { th.ink } else { th.faint() };
            ui.text(&written(a.hour, a.minute), rect(r.x + 20.0, r.y + 8.0, 260.0, 36.0), Style::new(27.0).medium().tabular(), ink);
            let mut note = [a.label.clone(), a.repeats()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            if let Some(s) = a.snoozed {
                let left = (s - moment().utc) / 60_000 + 1;
                note.push_str(&format!(", snoozed for {left} min"));
            }
            ui.text(&note, rect(r.x + 20.0, r.y + 43.0, r.w - 110.0, 18.0), Style::new(12.0), ink.fade(0.7));
            let q = rect(r.right() - 62.0, r.cy() - 12.0, 42.0, 24.0);
            if ui.toggle(nth("alarm on", i), q, &format!("Alarm {}", i + 1), a.on) {
                let (id, now) = (a.id, moment().utc);
                change(|s| {
                    s.alarms.iter_mut().filter(|a| a.id == id).for_each(|a| (a.on, a.since, a.snoozed) = (!a.on, now, None));
                });
                ui.again();
            } else if t.clicked {
                edit = Some(a.clone());
            }
        }
        ui.end_roll(tag("alarms"), all.len() as f32 * 78.0 + 20.0);
        if let Some(a) = edit {
            self.edit(ui.st, a, false);
        }
    }

    fn change_alarm(&mut self, ui: &mut Ui) {
        let b = sheet(ui, 380.0, 318.0);
        let th = ui.th;
        let Some(Sheet::Alarm(a, new)) = &mut self.sheet else { return };
        let new = *new;
        ui.text(if new { "New Alarm" } else { "Alarm" }, rect(b.x + 22.0, b.y + 16.0, 200.0, 24.0), Style::new(15.0).semi(), th.ink);
        let typed = parse_time(ui.st.text(TIME));
        let f = rect(b.x + 22.0, b.y + 52.0, b.w - 44.0, 58.0);
        ui.c.fill_round(f, 14.0, th.fill());
        if typed.is_none() {
            ui.c.stroke_round(f, 14.0, 1.5, hex(0xf04438).alpha(0.7));
        }
        let e = ui.field(TIME, f.inset(18.0, 0.0), "Time", "7:30", Style::new(30.0).medium().tabular());
        ui.text("Label", rect(b.x + 22.0, b.y + 124.0, 80.0, 28.0), Style::new(13.0), th.dim());
        let e2 = ui.boxed(LABEL, rect(b.x + 92.0, b.y + 124.0, b.w - 114.0, 28.0), "Label", "Alarm");
        ui.text("Repeat", rect(b.x + 22.0, b.y + 166.0, 80.0, 30.0), Style::new(13.0), th.dim());
        for i in 0..7 {
            let q = rect(b.x + 92.0 + i as f32 * 36.0, b.y + 166.0, 30.0, 30.0);
            let on = a.days & 1 << i != 0;
            let name = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i];
            let t = ui.touch(nth("day", i), q, name);
            ui.c.fill_round(q, 15.0, if on { th.accent } else { th.ink.alpha(if t.hover { 0.13 } else { 0.075 }) });
            ui.text(&name[..1], q, Style::new(12.5).medium().center(), if on { on_accent(th.accent) } else { th.ink });
            if t.clicked {
                a.days ^= 1 << i;
            }
        }
        let words = if a.days == 0 { "Once, the next time it is that late." } else { "Every week on these days." };
        ui.text(words, rect(b.x + 92.0, b.y + 202.0, b.w - 110.0, 18.0), Style::new(11.5), th.dim());
        let y = b.bottom() - 48.0;
        let (ok, no) = (ui.button_width("Save"), ui.button_width("Cancel"));
        let save = ui.button_if(rect(b.right() - 20.0 - ok, y, ok, 30.0), "Save", Tone::Main, typed.is_some());
        let mut close = ui.button(rect(b.right() - 28.0 - ok - no, y, no, 30.0), "Cancel", Tone::Plain);
        let id = a.id;
        if !new {
            let w = ui.button_width("Delete");
            if ui.button(rect(b.x + 20.0, y, w, 30.0), "Delete", Tone::Danger) {
                change(|s| s.alarms.retain(|q| q.id != id));
                close = true;
            }
        }
        if let Some((h, m)) = typed.filter(|_| save || e.entered || e2.entered) {
            let mut a = Alarm {
                hour: h,
                minute: m,
                label: ui.st.text(LABEL).trim().to_string(),
                on: true,
                snoozed: None,
                since: moment().utc,
                ..a.clone()
            };
            change(|s| {
                if new {
                    a.id = fresh(s);
                    s.alarms.push(a);
                } else if let Some(q) = s.alarms.iter_mut().find(|q| q.id == id) {
                    *q = a;
                }
                s.alarms.sort_by_key(|a| (a.hour, a.minute));
            });
            close = true;
        }
        if close {
            self.sheet = None;
            ui.again();
        }
    }

    // ---- Stopwatch ----

    fn stopwatch(&mut self, ui: &mut Ui, view: Rect) {
        let th = ui.th;
        let now = moment();
        let w = with(|s| s.watch.clone());
        let show = |ms: i64| format!("{}.{:02}", digits(ms, false), ms / 10 % 100);
        let all = w.shows(now);
        let big = rect(view.x, view.y + 30.0, view.w, 86.0);
        ui.text(&show(all), big, Style::new(66.0).center().tabular(), th.ink);
        let (run, any) = (w.began.is_some(), all > 0);
        let (c, y) = (view.w * 0.5, big.bottom() + 52.0);
        let (red, green) = (hex(0xf04438), hex(0x35b556));
        if round(ui, (c - 62.0, y), if run || !any { "Lap" } else { "Reset" }, th.ink, run || any) {
            change(|s| if run { s.watch.laps.push(all) } else { s.watch = Stopwatch::default() });
            ui.again();
        }
        if round(ui, (c + 62.0, y), if run { "Stop" } else { "Start" }, if run { red } else { green }, true) {
            change(|s| s.watch.toggle(now));
            ui.again();
        }
        if run {
            ui.animate();
        }
        let each = w.each(now);
        if w.laps.is_empty() && !run {
            return;
        }
        let list = rect(view.x, y + 54.0, view.w, view.bottom() - y - 54.0);
        let off = ui.roll(tag("laps"), list);
        let done = &each[..each.len() - 1];
        let (best, worst) = (done.iter().min().copied(), done.iter().max().copied());
        let lw = 340f32.min(view.w - 40.0);
        for (k, (i, ms)) in each.iter().enumerate().rev().enumerate() {
            let r = rect(view.cx() - lw * 0.5, list.y + k as f32 * 30.0 - off, lw, 30.0);
            let ink = match Some(*ms) {
                m if done.len() > 1 && i < done.len() && m == best => green,
                m if done.len() > 1 && i < done.len() && m == worst => red,
                _ => th.ink,
            };
            ui.c.fill(rect(r.x, r.y, r.w, 1.0), th.line());
            ui.text(&format!("Lap {}", i + 1), r, Style::new(13.0), ink);
            ui.text(&show(*ms), r, Style::new(13.0).right().tabular(), ink);
        }
        ui.end_roll(tag("laps"), each.len() as f32 * 30.0 + 10.0);
    }

    // ---- Timers ----

    fn timers(&mut self, ui: &mut Ui, view: Rect) {
        let th = ui.th;
        let all = with(|s| s.timers.clone());
        let off = ui.roll(tag("timers"), view);
        let y = view.y + 18.0 - off;
        // The length of a new one: three numbers, each with a step up and down.
        let c = view.cx();
        for (i, name) in ["hours", "min", "sec"].into_iter().enumerate() {
            let q = rect(c - 168.0 + i as f32 * 116.0, y, 104.0, 84.0);
            ui.c.fill_round(q, 16.0, th.fill());
            ui.text(
                &format!("{:02}", self.length[i]),
                rect(q.x, q.y + 8.0, q.w, 46.0),
                Style::new(36.0).medium().center().tabular(),
                th.ink,
            );
            ui.text(name, rect(q.x, q.bottom() - 27.0, q.w, 18.0), Style::new(11.5).center(), th.dim());
            let most = [23, 59, 59][i];
            let by = if key_down(VK_SHIFT) { 10 } else { [1, 1, 5][i] };
            if ui.tool(rect(q.x + 4.0, q.y + 30.0, 22.0, 22.0), Sym::Minus, &format!("Less {name}"), false, true).clicked {
                self.length[i] = if self.length[i] < by { most + 1 - by } else { self.length[i] - by };
            }
            if ui.tool(rect(q.right() - 26.0, q.y + 30.0, 22.0, 22.0), Sym::Plus, &format!("More {name}"), false, true).clicked {
                self.length[i] = if self.length[i] + by > most { 0 } else { self.length[i] + by };
            }
        }
        let y = y + 96.0;
        ui.boxed(TIMER, rect(c - 168.0, y, 236.0, 30.0), "Name", "Name, if you like");
        let ms = (self.length[0] * 3600 + self.length[1] * 60 + self.length[2]) * 1000;
        let start = ui.button_if(rect(c + 78.0, y, 90.0, 30.0), "Start", Tone::Main, ms > 0);
        let y = y + 42.0;
        let mut quick = None;
        for (i, m) in [1i64, 3, 5, 10, 15, 30, 60].into_iter().enumerate() {
            let q = rect(c - 168.0 + i as f32 * 48.6, y, 44.0, 26.0);
            let t = ui.touch(nth("quick", i), q, &format!("{m} minutes"));
            ui.c.fill_round(q, 13.0, th.ink.alpha(if t.hover { 0.13 } else { 0.06 }));
            ui.text(&format!("{m} min"), q, Style::new(11.5).medium().center(), th.ink);
            if t.clicked {
                quick = Some(m * 60_000);
            }
        }
        if let Some(length) = quick.or(start.then_some(ms)) {
            let (label, now) = (ui.st.text(TIMER).trim().to_string(), moment());
            change(|s| {
                let mut t = Timer { id: fresh(s), label, length, left: length, ends: None };
                t.go(now);
                s.timers.push(t);
            });
            ui.st.set_text(TIMER, "");
            ui.again();
        }
        let y = y + 46.0;
        let n = ((view.w - 24.0) / 196.0).floor().max(1.0);
        let (w, h) = ((view.w - 24.0) / n, 210.0);
        let now = moment();
        for (i, t) in all.iter().enumerate() {
            let r = rect(view.x + 12.0 + (i as f32 % n) * w, y + (i as f32 / n).floor() * h, w, h).inset(6.0, 6.0);
            ui.c.fill_round(r, 16.0, th.ink.alpha(0.04));
            let left = t.left(now);
            let (cx, cy, rad) = (r.cx(), r.y + 74.0, 54.0);
            ring(
                ui,
                (cx, cy),
                rad,
                left as f32 / t.length.max(1) as f32,
                if t.ends.is_some() { hex(0xf08a2e) } else { th.ink.alpha(0.35) },
            );
            // A second that has begun counts as one that is still there.
            ui.text(
                &digits(left + 999, false),
                rect(cx - rad, cy - 17.0, rad * 2.0, 24.0),
                Style::new(19.0).medium().center().tabular(),
                th.ink,
            );
            let name = if t.label.is_empty() { digits(t.length, false) } else { t.label.clone() };
            ui.text(&name, rect(cx - rad + 8.0, cy + 7.0, rad * 2.0 - 16.0, 16.0), Style::new(11.0).center(), th.dim());
            let (id, run) = (t.id, t.ends.is_some());
            let bw = (r.w - 30.0) * 0.5;
            if ui.button_as(nth("cancel timer", i), rect(r.x + 10.0, r.bottom() - 40.0, bw, 28.0), "Cancel", Tone::Plain, true) {
                change(|s| s.timers.retain(|t| t.id != id));
                ui.again();
            }
            let go = rect(r.x + 20.0 + bw, r.bottom() - 40.0, bw, 28.0);
            if ui.button_as(nth("pause timer", i), go, if run { "Pause" } else { "Resume" }, Tone::Plain, true) {
                change(|s| s.timers.iter_mut().filter(|t| t.id == id).for_each(|t| if run { t.pause(now) } else { t.go(now) }));
                ui.again();
            }
        }
        ui.end_roll(tag("timers"), 220.0 + (all.len() as f32 / n).ceil() * h);
    }
}

/// A time of day the way it is written here.
pub(super) fn written(h: u32, m: u32) -> String {
    sys::time(&SYSTEMTIME { wHour: h as u16, wMinute: m as u16, ..sys::local() }, false)
}

fn nothing(ui: &Ui, r: Rect, title: &str, text: &str) {
    ui.text(title, rect(r.x, r.cy() - 34.0, r.w, 28.0), Style::new(19.0).semi().center(), ui.th.ink.alpha(0.7));
    ui.text(text, rect(r.x + 60.0, r.cy(), r.w - 120.0, 40.0), Style::new(12.5).center().wrapped(), ui.th.dim());
}

/// A large round button with a word on it.
fn round(ui: &mut Ui, c: (f32, f32), name: &str, color: Color, able: bool) -> bool {
    let b = Rect::from_center(c.0, c.1, 78.0, 78.0);
    let t = if able { ui.touch(tag(name), b, name) } else { Touch::default() };
    let a = if able { 1.0 } else { 0.4 };
    ui.c.circle(
        c.0,
        c.1,
        39.0,
        color.alpha(
            if t.down {
                0.30
            } else if t.hover {
                0.22
            } else {
                0.15
            } * a,
        ),
    );
    ui.c.circle(c.0, c.1, 36.5, ui.th.paper);
    ui.c.circle(
        c.0,
        c.1,
        35.5,
        color.alpha(
            if t.down {
                0.30
            } else if t.hover {
                0.22
            } else {
                0.15
            } * a,
        ),
    );
    ui.text(name, b, Style::new(14.0).medium().center(), color.alpha(a));
    t.clicked
}

/// How much is left, as an arc that gets shorter.
fn ring(ui: &Ui, c: (f32, f32), r: f32, share: f32, color: Color) {
    let n = 96;
    let at = |i: usize| {
        let a = (i as f32 / n as f32 - 0.25) * std::f32::consts::TAU;
        (c.0 + a.cos() * r, c.1 + a.sin() * r)
    };
    let end = (share.clamp(0.0, 1.0) * n as f32).round() as usize;
    for i in 0..n {
        let (p, q) = (at(i), at(i + 1));
        ui.c.line(p.0, p.1, q.0, q.1, 5.0, if i < end { color } else { ui.th.ink.alpha(0.08) });
    }
}

/// Something to fill in, over the rest of the window.
pub(super) fn sheet(ui: &mut Ui, w: f32, h: f32) -> Rect {
    let whole = rect(0.0, 0.0, ui.w, ui.h);
    ui.c.fill_round(whole, RADIUS, Color::BLACK.alpha(if ui.th.dark { 0.34 } else { 0.16 }));
    ui.touch(tag("behind the sheet"), whole, "");
    let b = Rect::from_center(ui.w * 0.5, ui.h * 0.5, w.min(ui.w - 24.0), h.min(ui.h - 24.0));
    for i in 0..20 {
        let d = i as f32 * 1.3;
        ui.c.fill_round(b.inset(-d, -d).offset(0.0, d * 0.45), 22.0 + d, Color::BLACK.alpha(0.016));
    }
    ui.c.fill_round(b, 22.0, if ui.th.dark { hex(0x2c2e35) } else { hex(0xfcfcfd) });
    b
}

impl App for Clock {
    fn spec(&self) -> Spec {
        Spec { bar: TOP, row: 26.0, ..Spec::sheet(660.0, 520.0).least(500, 380) }
    }

    fn title(&self) -> String {
        "Clock".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        self.active = ui.st.active;
        self.head(ui);
        let view = rect(0.0, TOP, ui.w, ui.h - TOP);
        match self.tab {
            Tab::World => self.world(ui, view),
            Tab::Alarms => self.alarms(ui, view),
            Tab::Stopwatch => self.stopwatch(ui, view),
            Tab::Timers => self.timers(ui, view),
        }
        match self.sheet {
            Some(Sheet::City) => self.cities(ui),
            Some(Sheet::Alarm(..)) => self.change_alarm(ui),
            None => {}
        }
        // Also while the dock does not run.
        if with(|s| s.next(moment())).is_some_and(|d| d.0 <= moment().utc) {
            ui.cx.cmd(Cmd::Another("ring".into()));
        }
    }

    fn again(&self) -> Option<f64> {
        let now = moment();
        // Just after the next full second.
        let tick = (1000 - now.utc.rem_euclid(1000)) as f64 / 1000.0 + 0.004;
        let ring = with(|s| s.next(now)).map(|d| ((d.0 - now.utc).max(0) as f64 / 1000.0 + 0.01).min(900.0));
        let moves = match self.tab {
            Tab::World => true,
            Tab::Timers => with(|s| s.timers.iter().any(|t| t.ends.is_some())),
            _ => false,
        };
        [moves.then_some(tick), ring].into_iter().flatten().min_by(f64::total_cmp)
    }

    fn asked(&mut self, _: &mut Ctx, _: &mut State, what: &str) {
        if let Some(t) = tab_of(what) {
            self.tab = t;
        }
    }

    fn menus(&self) -> Menus {
        let add = matches!(self.tab, Tab::World | Tab::Alarms);
        let tabs =
            TABS.iter().enumerate().map(|(i, t)| line(&format!("{}\tCtrl+{}", t.1, i + 1), cmd::TAB + i as u32).ticked(self.tab == t.0));
        vec![("&File", vec![line("&Add…\tCtrl+N", cmd::NEW).when(add), line("&Close\tCtrl+W", cmd::CLOSE)]), ("&View", tabs.collect())]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::NEW => self.add(st),
            n => self.tab = TABS[((n - cmd::TAB) as usize).min(3)].0,
        }
    }

    fn key(&mut self, _: &mut Ctx, _: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE if self.sheet.is_some() => self.sheet = None,
            VK_SPACE if self.tab == Tab::Stopwatch => change(|s| s.watch.toggle(moment())),
            _ => return false,
        }
        true
    }
}
