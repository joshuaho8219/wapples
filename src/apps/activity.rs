//! Activity Monitor, in place of Task Manager.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::text::human_size;
use crate::sys::tasks::{self, Load, Task, Watch};
use crate::ui::kit::*;
use crate::ui::menu::{on_accent, Item};
use crate::ui::pics::Pics;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Cpu,
    Memory,
    Disk,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Col {
    Name,
    Cpu,
    Time,
    Threads,
    Memory,
    Handles,
    Read,
    Written,
    Rate,
    Pid,
    User,
}

impl Col {
    fn title(self) -> &'static str {
        match self {
            Col::Name => "Process Name",
            Col::Cpu => "% CPU",
            Col::Time => "CPU Time",
            Col::Threads => "Threads",
            Col::Memory => "Memory",
            Col::Handles => "Handles",
            Col::Read => "Bytes Read",
            Col::Written => "Bytes Written",
            Col::Rate => "Per Second",
            Col::Pid => "PID",
            Col::User => "User",
        }
    }
    fn width(self) -> f32 {
        match self {
            Col::Name => 0.0,
            Col::Read | Col::Written | Col::Rate | Col::Time => 104.0,
            Col::User => 130.0,
            Col::Memory => 92.0,
            _ => 76.0,
        }
    }
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Cpu, Tab::Memory, Tab::Disk];
    fn columns(self) -> &'static [Col] {
        match self {
            Tab::Cpu => &[Col::Name, Col::Cpu, Col::Time, Col::Threads, Col::Memory, Col::Pid, Col::User],
            Tab::Memory => &[Col::Name, Col::Memory, Col::Cpu, Col::Threads, Col::Handles, Col::Pid, Col::User],
            Tab::Disk => &[Col::Name, Col::Rate, Col::Written, Col::Read, Col::Pid, Col::User],
        }
    }
    /// What it is sorted by when it is first looked at.
    fn first(self) -> Col {
        [Col::Cpu, Col::Memory, Col::Rate][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    Mine,
    Windows,
}

enum Ask {
    Look,
    Every(f64),
}

pub struct Activity {
    tab: Tab,
    sort: (Col, bool),
    which: Which,
    every: f64,
    all: Vec<Task>,
    load: Load,
    past: VecDeque<Load>,
    /// The process picked, which stays picked wherever it goes in the list.
    pick: Option<u32>,
    about: Option<Task>,
    pics: Pics,
    ask: Sender<Ask>,
    rx: Receiver<(Vec<Task>, Load)>,
    me: String,
    asleep: bool,
    /// The list as shown, for the keys.
    shown: Vec<u32>,
    /// Our own apps among them, with their icons.
    ours: Vec<(u32, &'static str, crate::logic::icons::Icon)>,
    drawn: HashMap<(u32, u32), Option<ID2D1Bitmap1>>,
}

const FIND: Id = tag("find a process");
const LIST: Id = tag("processes");
const ROW: f32 = 24.0;
const TOP: f32 = 52.0;
const FOOT: f32 = 112.0;
const PAST: usize = 90;

const ASK_QUIT: u32 = 1;
const TOLD: u32 = 9;

mod cmd {
    pub const CLOSE: u32 = 1;
    pub const CPU: u32 = 2;
    pub const QUIT: u32 = 5;
    pub const ABOUT: u32 = 6;
    pub const FIND: u32 = 7;
    pub const ALL: u32 = 10;
    pub const MINE: u32 = 11;
    pub const WINDOWS: u32 = 12;
    pub const OFTEN: u32 = 20;
    pub const NORMAL: u32 = 21;
    pub const SELDOM: u32 = 22;
    pub const ORIGINAL: u32 = 30;
}

/// How long something has worked, such as 1:02:03.45.
fn clock(secs: f64) -> String {
    let (h, m, s) = ((secs / 3600.0) as u64, (secs / 60.0) as u64 % 60, secs % 60.0);
    if h > 0 {
        format!("{h}:{m:02}:{:02}", s as u64)
    } else {
        format!("{m}:{s:05.2}")
    }
}

impl Activity {
    pub fn new(cx: &mut Ctx, what: &str) -> Activity {
        let (ask, todo) = channel::<Ask>();
        let (tx, rx) = channel();
        let core = id(cx.core);
        std::thread::spawn(move || {
            let mut w = Watch::default();
            let mut every = 2.0;
            // The first look has nothing to compare with, so the second one follows soon.
            let mut wait = 0.35;
            loop {
                let v = w.look();
                if tx.send(v).is_err() {
                    return;
                }
                core::wake(core);
                // Zero is for as long as nobody can see it.
                let r = if every == 0.0 {
                    todo.recv().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected)
                } else {
                    todo.recv_timeout(std::time::Duration::from_secs_f64(wait))
                };
                wait = every;
                match r {
                    Ok(Ask::Every(s)) => (every, wait) = (s, s.min(0.3)),
                    Ok(Ask::Look) => wait = 0.2,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
            }
        });
        let tab = match what {
            "memory" => Tab::Memory,
            "disk" => Tab::Disk,
            _ => Tab::Cpu,
        };
        Activity {
            sort: (tab.first(), true),
            tab,
            which: Which::All,
            every: 2.0,
            all: vec![],
            load: Load::default(),
            past: VecDeque::new(),
            pick: None,
            about: None,
            pics: Pics::new(core, false),
            ask,
            rx,
            me: crate::sys::pc::people::login(),
            asleep: false,
            shown: vec![],
            ours: vec![],
            drawn: HashMap::new(),
        }
    }

    fn icon(&mut self, ui: &Ui, t: &Task, size: f32) -> Option<ID2D1Bitmap1> {
        let Some(o) = self.ours.iter().find(|o| o.0 == t.pid) else { return self.pics.get(ui, &t.path, size) };
        let n = (size * ui.c.scale()).round() as u32;
        let make = || image::to_bitmap(&finished(Drawn::App(o.2), n, IconStyle::Tiles, ui.th.dark), &ui.cx.gpu).ok();
        self.drawn.entry((t.pid, n)).or_insert_with(make).clone()
    }

    fn sorted(&self, what: &str) -> Vec<&Task> {
        let what = what.to_lowercase();
        let (col, down) = self.sort;
        let mut v: Vec<&Task> = self
            .all
            .iter()
            .filter(|t| match self.which {
                Which::All => true,
                Which::Mine => t.user.eq_ignore_ascii_case(&self.me),
                Which::Windows => t.shown,
            })
            .filter(|t| what.is_empty() || t.name.to_lowercase().contains(&what) || t.pid.to_string() == what)
            .collect();
        v.sort_by(|a, b| {
            let o = match col {
                Col::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                Col::User => a.user.to_lowercase().cmp(&b.user.to_lowercase()),
                Col::Cpu => a.cpu.total_cmp(&b.cpu),
                Col::Time => a.time.total_cmp(&b.time),
                Col::Rate => a.rate.total_cmp(&b.rate),
                Col::Threads => a.threads.cmp(&b.threads),
                Col::Handles => a.handles.cmp(&b.handles),
                Col::Memory => a.memory.cmp(&b.memory),
                Col::Read => a.read.cmp(&b.read),
                Col::Written => a.written.cmp(&b.written),
                Col::Pid => a.pid.cmp(&b.pid),
            };
            let o = if down { o.reverse() } else { o };
            // Those that are alike must not change places all the time.
            o.then_with(|| a.name.cmp(&b.name)).then(a.pid.cmp(&b.pid))
        });
        v
    }

    fn cell(t: &Task, c: Col) -> String {
        match c {
            Col::Name => t.name.clone(),
            Col::Cpu => format!("{:.1}", t.cpu),
            Col::Time => clock(t.time),
            Col::Threads => t.threads.to_string(),
            Col::Handles => t.handles.to_string(),
            Col::Memory => human_size(t.memory),
            Col::Read => human_size(t.read),
            Col::Written => human_size(t.written),
            Col::Rate if t.rate < 1.0 => "–".into(),
            Col::Rate => format!("{}/s", human_size(t.rate as u64)),
            Col::Pid => t.pid.to_string(),
            Col::User => t.user.clone(),
        }
    }

    fn picked(&self) -> Option<&Task> {
        self.all.iter().find(|t| Some(t.pid) == self.pick)
    }

    fn ask_quit(&mut self, st: &mut State) {
        let Some(t) = self.picked().cloned() else { return };
        if tasks::is_vital(t.pid) {
            return st.ask(Alert {
                about: TOLD,
                title: format!("“{}” cannot be ended", t.name),
                text: "Windows itself would stop working.".into(),
                buttons: vec![("OK".into(), Tone::Main)],
                ..Default::default()
            });
        }
        st.ask(Alert {
            about: ASK_QUIT,
            title: format!("Do you want to quit “{}”?", t.name),
            text: "Force Quit ends it at once. What it has not saved is lost.".into(),
            buttons: if t.shown {
                vec![("Quit".into(), Tone::Main), ("Force Quit".into(), Tone::Danger), ("Cancel".into(), Tone::Plain)]
            } else {
                // Without a window there is nobody to ask nicely.
                vec![("Force Quit".into(), Tone::Danger), ("Cancel".into(), Tone::Plain)]
            },
            ..Default::default()
        });
    }

    fn end(&mut self, st: &mut State, force: bool) {
        let Some(t) = self.picked().cloned() else { return };
        // Another process may have taken over the number meanwhile.
        let r = if force {
            tasks::kill(t.pid)
        } else {
            tasks::quit(t.pid).then_some(()).ok_or("It has no window that could be closed.".into())
        };
        if let Err(e) = r {
            let text = format!("{e}\nTask Manager can end it, if you run that as administrator.");
            st.ask(Alert {
                about: TOLD,
                title: format!("“{}” could not be ended", t.name),
                text,
                buttons: vec![("OK".into(), Tone::Main)],
                ..Default::default()
            });
        }
        let _ = self.ask.send(Ask::Look);
    }

    fn head(&mut self, ui: &mut Ui) {
        let y = 11.0;
        let x = ui.lights;
        ui.text("Activity Monitor", rect(x, 6.0, 180.0, 22.0), Style::new(14.0).semi(), ui.th.ink);
        let note = match self.which {
            Which::All => "All processes",
            Which::Mine => "My processes",
            Which::Windows => "With windows",
        };
        ui.text(note, rect(x, 24.0, 180.0, 18.0), Style::new(11.5), ui.th.dim());
        let fx = ui.w - 186.0;
        ui.search(FIND, rect(fx, y, 172.0, 30.0), "Search");
        let w = 222.0;
        let sx = (fx - w - 14.0).max(x + 190.0);
        if let Some(i) = ui.segment(tag("tabs"), rect(sx, y, w, 30.0), &["CPU", "Memory", "Disk"], self.tab as usize) {
            self.go(i);
            ui.again();
        }
        let pill = rect(sx - 82.0, y, 68.0, 30.0);
        ui.pill(pill);
        let some = self.picked().is_some();
        if ui.tool(rect(pill.x + 2.0, y, 32.0, 30.0), Sym::Close, "Quit Process", false, some).clicked {
            self.ask_quit(ui.st);
        }
        if ui.tool(rect(pill.x + 34.0, y, 32.0, 30.0), Sym::Info, "Info", false, some).clicked {
            self.about = self.picked().cloned();
        }
    }

    fn go(&mut self, i: usize) {
        self.tab = Tab::ALL[i.min(2)];
        self.sort = (self.tab.first(), true);
    }

    fn table(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        let cols = self.tab.columns();
        let fixed: f32 = cols.iter().map(|c| c.width()).sum();
        let name = (r.w - fixed - 24.0).max(150.0);
        // What does not fit any more goes, from the right.
        let mut room = r.w - 24.0 - name;
        let cols: Vec<(Col, f32)> = cols
            .iter()
            .filter_map(|c| {
                let w = if *c == Col::Name { name } else { c.width() };
                (*c == Col::Name || {
                    room -= w;
                    room >= -1.0
                })
                .then_some((*c, w))
            })
            .collect();
        // Titles.
        let h = rect(r.x, r.y, r.w, 26.0);
        let mut x = r.x + 12.0;
        for (c, w) in &cols {
            let q = rect(x, h.y, *w, h.h);
            let t = ui.touch(nth("column", *c as usize), q, c.title());
            let on = self.sort.0 == *c;
            let st = Style::new(11.5);
            let st = if on { st.semi() } else { st.medium() };
            let left = matches!(c, Col::Name | Col::User);
            let mark = if on { 14.0 } else { 0.0 };
            let inner = if left { rect(q.x + 8.0, q.y, q.w - 22.0, q.h) } else { rect(q.x, q.y, q.w - 10.0 - mark, q.h) };
            ui.text(c.title(), inner, if left { st } else { st.right() }, th.ink.alpha(if on || t.hover { 0.9 } else { 0.6 }));
            if on {
                let sx = if left { inner.x + ui.width(c.title(), st) + 5.0 } else { q.right() - 21.0 };
                ui.c.symbol_w(if self.sort.1 { Sym::Down } else { Sym::Up }, rect(sx, q.cy() - 4.5, 9.0, 9.0), th.ink.alpha(0.6), 1.6);
            }
            if t.clicked {
                // Words begin at A, and numbers with the largest.
                self.sort = if on { (*c, !self.sort.1) } else { (*c, !left) };
            }
            x += w;
        }
        ui.c.fill(rect(r.x, h.bottom() - 1.0, r.w, 1.0), th.line());
        let view = rect(r.x, h.bottom(), r.w, r.h - h.h);
        let what = ui.st.text(FIND).to_string();
        let list: Vec<Task> = self.sorted(&what).into_iter().cloned().collect();
        self.shown = list.iter().map(|t| t.pid).collect();
        let off = ui.roll(LIST, view);
        let first = (off / ROW) as usize;
        for (i, t) in list.iter().enumerate().skip(first).take((view.h / ROW) as usize + 2) {
            let q = rect(view.x, view.y + i as f32 * ROW - off, view.w, ROW);
            let on = self.pick == Some(t.pid);
            let touch = ui.touch(nth("process", t.pid as usize), q, &t.name);
            if touch.pressed || touch.right {
                self.pick = Some(t.pid);
                ui.st.focus = LIST;
            }
            if touch.double {
                self.about = Some(t.clone());
            }
            if touch.right {
                self.context(ui, t);
            }
            if on {
                ui.c.fill_round(q.inset(6.0, 0.0), 6.0, if ui.st.active { th.accent } else { th.ink.alpha(0.12) });
            } else if i % 2 == 1 {
                ui.c.fill_round(q.inset(6.0, 0.0), 6.0, th.ink.alpha(0.032));
            }
            let ink = if on && ui.st.active { on_accent(th.accent) } else { th.ink };
            let mut x = q.x + 12.0;
            for (c, w) in &cols {
                let s = Self::cell(t, *c);
                if *c == Col::Name {
                    let b = rect(x + 6.0, q.cy() - 8.0, 16.0, 16.0);
                    match self.icon(ui, t, 16.0) {
                        Some(p) => ui.c.bitmap(&p, b, 1.0),
                        None => ui.c.symbol(Sym::Gear, b, ink.fade(0.45)),
                    }
                    ui.text(&s, rect(x + 28.0, q.y, w - 34.0, q.h), Style::new(12.5), ink);
                } else if *c == Col::User {
                    ui.text(&s, rect(x + 8.0, q.y, w - 10.0, q.h), Style::new(12.5), ink.fade(0.75));
                } else {
                    let main = *c == self.sort.0;
                    ui.text(&s, rect(x, q.y, w - 10.0, q.h), Style::new(12.5).right().tabular(), if main { ink } else { ink.fade(0.75) });
                }
                x += w;
            }
        }
        ui.end_roll(LIST, list.len() as f32 * ROW + 4.0);
    }

    fn context(&mut self, ui: &mut Ui, t: &Task) {
        let id = tag("process menu");
        let (x, y) = ui.st.pos;
        let go = |n: &str, i: usize| Item::new(n, Cmd::Pick(id, i));
        ui.menu(
            rect(x, y, 1.0, 1.0),
            false,
            vec![
                go("Quit Process…", 0),
                go("Info", 1),
                Item::separator(),
                go("Show in Finder", 2).enabled(!t.path.is_empty()),
                go("Look It Up on the Web", 3),
            ],
        );
    }

    fn graph(&self, ui: &mut Ui, r: Rect, title: &str, lines: &[(Color, &dyn Fn(&Load) -> f32)]) {
        let th = ui.th;
        ui.text(title, rect(r.x, r.y, r.w, 16.0), Style::new(11.0).medium().center(), th.dim());
        let b = rect(r.x, r.y + 18.0, r.w, r.h - 18.0);
        ui.c.fill_round(b, 7.0, th.ink.alpha(0.05));
        let step = b.w / (PAST - 1) as f32;
        let n = self.past.len();
        for (c, f) in lines {
            let at = |i: usize| (b.right() - (n - 1 - i) as f32 * step, b.bottom() - 2.0 - clamp01(f(&self.past[i])) * (b.h - 6.0));
            for i in 1..n {
                let (p, q) = (at(i - 1), at(i));
                if q.0 < b.x {
                    continue;
                }
                let x = p.0.max(b.x);
                ui.c.fill(rect(x, q.1, q.0 - x + 0.5, b.bottom() - 1.0 - q.1), c.alpha(0.20));
                ui.c.line(x, p.1, q.0, q.1, 1.6, *c);
            }
        }
    }

    fn foot(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        ui.c.fill(r, th.ink.alpha(0.025));
        ui.c.fill(rect(r.x, r.y, r.w, 1.0), th.line());
        let l = self.load;
        let (red, blue, green) = (hex(0xf04f5f), hex(0x3b82f6), hex(0x35b556));
        let gw = (r.w * 0.30).clamp(150.0, 260.0);
        let side = (r.w - gw) * 0.5;
        let middle = rect(r.x + side, r.y + 10.0, gw, r.h - 20.0);
        let rows = |ui: &mut Ui, x: f32, v: &[(&str, String, Option<Color>)]| {
            for (i, (n, s, c)) in v.iter().enumerate() {
                let y = r.y + 14.0 + i as f32 * 21.0;
                ui.text(n, rect(x, y, side - 30.0, 20.0), Style::new(12.0), th.dim());
                ui.text(s, rect(x, y, side - 30.0, 20.0), Style::new(12.0).medium().right().tabular(), c.unwrap_or(th.ink));
            }
        };
        let (left, right) = (r.x + 18.0, middle.right() + 14.0);
        let percent = |v: f32| format!("{:.1} %", v * 100.0);
        match self.tab {
            Tab::Cpu => {
                let idle = (1.0 - l.user - l.system).max(0.0);
                rows(
                    ui,
                    left,
                    &[("System", percent(l.system), Some(red)), ("User", percent(l.user), Some(blue)), ("Idle", percent(idle), None)],
                );
                self.graph(ui, middle, "CPU load", &[(blue, &|l| l.user + l.system), (red, &|l| l.system)]);
                rows(
                    ui,
                    right,
                    &[
                        ("Processes", l.tasks.to_string(), None),
                        ("Threads", l.threads.to_string(), None),
                        ("Running for", crate::logic::text::duration(tasks::now_up() as u32), None),
                    ],
                );
            }
            Tab::Memory => {
                rows(
                    ui,
                    left,
                    &[
                        ("Physical memory", human_size(l.memory), None),
                        ("Memory used", human_size(l.used), None),
                        ("Cached files", human_size(l.cached), None),
                        ("Available", human_size(l.memory.saturating_sub(l.used)), None),
                    ],
                );
                let share = l.used as f32 / l.memory.max(1) as f32;
                let c = if share > 0.92 {
                    red
                } else if share > 0.8 {
                    hex(0xf0a23a)
                } else {
                    green
                };
                self.graph(ui, middle, "Memory pressure", &[(c, &|l| l.used as f32 / l.memory.max(1) as f32)]);
                rows(ui, right, &[("Promised to apps", human_size(l.committed), None), ("Most there can be", human_size(l.limit), None)]);
            }
            Tab::Disk => {
                let rate = |v: f64| format!("{}/s", human_size(v as u64));
                let most = self.past.iter().map(|l| l.read.max(l.written)).fold(1e6, f64::max);
                rows(ui, left, &[("Read", rate(l.read), Some(blue)), ("Written", rate(l.written), Some(red))]);
                self.graph(
                    ui,
                    middle,
                    "Input and output",
                    &[(blue, &|l: &Load| (l.read / most) as f32), (red, &|l: &Load| (l.written / most) as f32)],
                );
                let (read, written) = (self.all.iter().map(|t| t.read).sum(), self.all.iter().map(|t| t.written).sum());
                rows(ui, right, &[("Read by what runs now", human_size(read), None), ("Written by it", human_size(written), None)]);
            }
        }
    }

    /// Everything about one process, over the rest.
    fn info(&mut self, ui: &mut Ui) {
        let Some(old) = &self.about else { return };
        // With the latest numbers, as long as it runs.
        let live = self.all.iter().find(|t| t.pid == old.pid && t.began == old.began).cloned();
        let (ended, t) = (live.is_none(), live.unwrap_or_else(|| old.clone()));
        let th = ui.th;
        let whole = rect(0.0, 0.0, ui.w, ui.h);
        ui.c.fill_round(whole, RADIUS, Color::BLACK.alpha(if th.dark { 0.34 } else { 0.16 }));
        let out = ui.touch(tag("behind info"), whole, "");
        let b = Rect::from_center(ui.w * 0.5, ui.h * 0.5, 460f32.min(ui.w - 30.0), 366f32.min(ui.h - 30.0));
        ui.touch(tag("info sheet"), b, "");
        for i in 0..20 {
            let d = i as f32 * 1.3;
            ui.c.fill_round(b.inset(-d, -d).offset(0.0, d * 0.45), 22.0 + d, Color::BLACK.alpha(0.016));
        }
        ui.c.fill_round(b, 22.0, if th.dark { hex(0x2c2e35) } else { hex(0xfcfcfd) });
        let p = rect(b.x + 22.0, b.y + 20.0, 36.0, 36.0);
        match self.icon(ui, &t, 36.0) {
            Some(q) => ui.c.bitmap(&q, p, 1.0),
            None => ui.c.symbol(Sym::Gear, p, th.faint()),
        }
        ui.text(&t.name, rect(b.x + 70.0, b.y + 18.0, b.w - 92.0, 22.0), Style::new(15.0).semi(), th.ink);
        let by =
            self.all.iter().find(|q| q.pid == t.parent && q.began <= t.began).map_or("a program that has ended".into(), |q| q.name.clone());
        let line = if ended { "Not running any more".to_string() } else { format!("Process {}, started by {by}", t.pid) };
        ui.text(&line, rect(b.x + 70.0, b.y + 38.0, b.w - 92.0, 18.0), Style::new(12.0), th.dim());
        let rows = [
            ("CPU", format!("{:.1} %", t.cpu)),
            ("CPU time", clock(t.time)),
            ("Memory", human_size(t.memory)),
            ("Threads and handles", format!("{} and {}", t.threads, t.handles)),
            ("Read and written", format!("{} and {}", human_size(t.read), human_size(t.written))),
            ("User", t.user.clone()),
            ("Started", tasks::started(t.began)),
            ("File", if t.path.is_empty() { "Windows does not say".into() } else { t.path.clone() }),
        ];
        for (i, (n, s)) in rows.iter().enumerate() {
            let y = b.y + 74.0 + i as f32 * 26.0;
            if i > 0 {
                ui.c.fill(rect(b.x + 22.0, y, b.w - 44.0, 1.0), th.line());
            }
            ui.text(n, rect(b.x + 22.0, y, 150.0, 26.0), Style::new(12.5), th.dim());
            ui.text(s, rect(b.x + 160.0, y, b.w - 182.0, 26.0), Style::new(12.5).medium().right().tabular(), th.ink);
        }
        let (ok, find) = (ui.button_width("Done"), ui.button_width("Show in Finder"));
        let y = b.bottom() - 48.0;
        if ui.button(rect(b.right() - 20.0 - ok, y, ok, 30.0), "Done", Tone::Main) || out.clicked {
            self.about = None;
            return;
        }
        if ui.button_if(rect(b.right() - 28.0 - ok - find, y, find, 30.0), "Show in Finder", Tone::Plain, !t.path.is_empty()) {
            ui.cx.cmd(Cmd::Reveal(t.path.clone()));
        }
        let quit = ui.button_width("Quit…");
        if ui.button_if(rect(b.x + 20.0, y, quit, 30.0), "Quit…", Tone::Danger, !ended) {
            self.pick = Some(t.pid);
            self.about = None;
            self.ask_quit(ui.st);
        }
    }

    fn step(&mut self, st: &mut State, by: isize) {
        let at = self.pick.and_then(|p| self.shown.iter().position(|s| *s == p));
        let to = match at {
            Some(i) => (i as isize + by).clamp(0, self.shown.len() as isize - 1) as usize,
            None => 0,
        };
        if let Some(p) = self.shown.get(to) {
            self.pick = Some(*p);
            st.reveal(LIST, to as f32 * ROW, (to + 1) as f32 * ROW + 4.0);
        }
    }

    fn pace(&mut self, secs: f64) {
        self.every = secs;
        let _ = self.ask.send(Ask::Every(secs));
    }
}

impl App for Activity {
    fn spec(&self) -> Spec {
        Spec { bar: TOP, row: 26.0, ..Spec::sheet(860.0, 600.0).least(640, 340) }
    }

    fn title(&self) -> String {
        "Activity Monitor".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        // Nobody can see it, so there is no need to look either.
        let hidden = unsafe { IsIconic(hw(ui.st.hwnd)).as_bool() };
        if hidden != self.asleep {
            self.asleep = hidden;
            let _ = self.ask.send(Ask::Every(if hidden { 0.0 } else { self.every }));
        }
        match (ui.answer(ASK_QUIT), self.picked().is_some_and(|t| t.shown)) {
            (Some(0), true) => self.end(ui.st, false),
            (Some(0), false) | (Some(1), true) => self.end(ui.st, true),
            _ => {}
        }
        if let Some(i) = ui.picked(tag("process menu")) {
            match i {
                0 => self.ask_quit(ui.st),
                1 => self.about = self.picked().cloned(),
                2 => {
                    if let Some(t) = self.picked() {
                        ui.cx.cmd(Cmd::Reveal(t.path.clone()));
                    }
                }
                _ => {
                    if let Some(t) = self.picked() {
                        let file = crate::logic::files::file_name(&t.path).to_string();
                        let what = format!("{} {file} process", t.name);
                        ui.cx.cmd(Cmd::Open(ui.cx.cfg.web_engine.url(&what)));
                    }
                }
            }
            ui.again();
        }
        self.head(ui);
        ui.c.fill(rect(0.0, TOP - 1.0, ui.w, 1.0), ui.th.line());
        self.table(ui, rect(0.0, TOP, ui.w, ui.h - TOP - FOOT));
        self.foot(ui, rect(0.0, ui.h - FOOT, ui.w, FOOT));
        if self.about.is_some() {
            self.info(ui);
        }
    }

    fn poll(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        let mut any = self.pics.poll();
        while let Ok((mut all, load)) = self.rx.try_recv() {
            self.ours = core::app_pids();
            for t in &mut all {
                if let Some(o) = self.ours.iter().find(|o| o.0 == t.pid) {
                    t.name = o.1.into();
                }
            }
            (self.all, self.load) = (all, load);
            self.past.push_back(load);
            if self.past.len() > PAST {
                self.past.pop_front();
            }
            any = true;
        }
        any
    }

    fn asked(&mut self, _: &mut Ctx, _: &mut State, what: &str) {
        match what {
            "cpu" => self.go(0),
            "memory" => self.go(1),
            "disk" => self.go(2),
            _ => {}
        }
    }

    fn menus(&self) -> Menus {
        let some = self.picked().is_some();
        vec![
            ("&File", vec![line("&Close\tCtrl+W", cmd::CLOSE)]),
            (
                "&View",
                vec![
                    line("&CPU\tCtrl+1", cmd::CPU).ticked(self.tab == Tab::Cpu),
                    line("&Memory\tCtrl+2", cmd::CPU + 1).ticked(self.tab == Tab::Memory),
                    line("&Disk\tCtrl+3", cmd::CPU + 2).ticked(self.tab == Tab::Disk),
                    gap(),
                    line("&All Processes", cmd::ALL).ticked(self.which == Which::All),
                    line("M&y Processes", cmd::MINE).ticked(self.which == Which::Mine),
                    line("With &Windows", cmd::WINDOWS).ticked(self.which == Which::Windows),
                    gap(),
                    line("Look Every Second", cmd::OFTEN).ticked(self.every == 1.0),
                    line("Look Every 2 Seconds", cmd::NORMAL).ticked(self.every == 2.0),
                    line("Look Every 5 Seconds", cmd::SELDOM).ticked(self.every == 5.0),
                    gap(),
                    line("&Find\tCtrl+F", cmd::FIND),
                ],
            ),
            (
                "&Process",
                vec![
                    line("&Quit Process…\tDel", cmd::QUIT).when(some),
                    line("&Info\tCtrl+I", cmd::ABOUT).when(some),
                    gap(),
                    line("Open &Task Manager", cmd::ORIGINAL),
                ],
            ),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::QUIT => self.ask_quit(st),
            cmd::ABOUT => self.about = self.picked().cloned(),
            cmd::FIND => st.take_focus(FIND),
            cmd::ALL => self.which = Which::All,
            cmd::MINE => self.which = Which::Mine,
            cmd::WINDOWS => self.which = Which::Windows,
            cmd::OFTEN => self.pace(1.0),
            cmd::NORMAL => self.pace(2.0),
            cmd::SELDOM => self.pace(5.0),
            cmd::ORIGINAL => shell::open("taskmgr.exe", None, None),
            n if (cmd::CPU..cmd::CPU + 3).contains(&n) => self.go((n - cmd::CPU) as usize),
            _ => {}
        }
    }

    fn key(&mut self, _: &mut Ctx, st: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE if self.about.is_some() => self.about = None,
            VK_RETURN if self.about.is_some() => self.about = None,
            VK_RETURN => self.about = self.picked().cloned(),
            VK_UP => self.step(st, -1),
            VK_DOWN => self.step(st, 1),
            VK_PRIOR => self.step(st, -12),
            VK_NEXT => self.step(st, 12),
            _ => return false,
        }
        true
    }
}
