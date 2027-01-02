//! Search: apps, settings, actions, sums and conversions, files, and the web.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::panes;
use crate::logic::pods::aap::Mode;
use crate::logic::pods::state::{Link, Order};
use crate::logic::{calc, fuzzy};
use crate::sys::services::FileHit;
use crate::sys::work::Job;
use crate::ui::behind::Behind;
use crate::ui::field::Field;
use crate::ui::menu::on_accent;
use crate::ui::pods;
use crate::ui::window::{Kind, Pointer, Window};
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const W: f32 = 660.0;
const BAR: f32 = 58.0;
const EDGE: f32 = 44.0;
const ROW: f32 = 46.0;
const MAX_ROWS: usize = 9;
const ICON: f32 = 30.0;
const INPUT: Style = Style::new(21.0).medium();
/// Round buttons beside the field, shown until something is typed.
const SIDE: [(Sym, &str); 3] = [(Sym::Apps, "Launchpad"), (Sym::Overview, "Overview"), (Sym::Controls, "Settings")];

#[derive(Clone, Debug)]
enum Look {
    App(String),
    Symbol(Sym, Color),
}

#[derive(Clone, Debug)]
struct Hit {
    title: String,
    detail: String,
    look: Look,
    act: Act,
    score: i32,
}

#[derive(Clone, Debug)]
enum Act {
    Do(Cmd),
    Copy(String),
}

pub struct Search {
    win: Window,
    back: Behind,
    field: Field,
    hits: Vec<Hit>,
    files: Vec<FileHit>,
    gen: u32,
    pick: usize,
    /// A result that ends the session and is waiting for a second Enter.
    armed: Option<usize>,
    hover_side: Option<usize>,
    pointer: Pointer,
    open: Spring,
    height: Spring,
    side: Spring,
    dirty: bool,
    pub closing: bool,
}

/// Windows settings pages, by the words people use for them.
const PAGES: &[(&str, &str, &str)] = &[
    ("Display", "resolution scale monitor hdr refresh rate", "ms-settings:display"),
    ("Sound", "audio speaker microphone volume output input", "ms-settings:sound"),
    ("Notifications", "alerts do not disturb", "ms-settings:notifications"),
    ("Power & Battery", "sleep screen energy saver", "ms-settings:powersleep"),
    ("Storage", "disk space cleanup", "ms-settings:storagesense"),
    ("Multitasking", "snap windows virtual desktops", "ms-settings:multitasking"),
    ("Bluetooth & Devices", "headphones pair wireless", "ms-settings:bluetooth"),
    ("Printers & Scanners", "print scan", "ms-settings:printers"),
    ("Mouse", "pointer scroll cursor speed", "ms-settings:mousetouchpad"),
    ("Touchpad", "gestures trackpad", "ms-settings:devices-touchpad"),
    ("Typing", "keyboard autocorrect", "ms-settings:typing"),
    ("Wi-Fi", "wireless network internet", "ms-settings:network-wifi"),
    ("Network & Internet", "ethernet proxy dns", "ms-settings:network"),
    ("VPN", "private network", "ms-settings:network-vpn"),
    ("Mobile Hotspot", "tether share internet", "ms-settings:network-mobilehotspot"),
    ("Background", "wallpaper desktop picture", "ms-settings:personalization-background"),
    ("Colors", "dark light mode accent theme", "ms-settings:colors"),
    ("Lock Screen", "screensaver", "ms-settings:lockscreen"),
    ("Themes", "personalize look", "ms-settings:themes"),
    ("Fonts", "typeface", "ms-settings:fonts"),
    ("Installed Apps", "uninstall remove programs", "ms-settings:appsfeatures"),
    ("Default Apps", "browser open with", "ms-settings:defaultapps"),
    ("Startup Apps", "login boot launch", "ms-settings:startupapps"),
    ("Your Info", "account picture profile", "ms-settings:yourinfo"),
    ("Sign-in Options", "password pin fingerprint face hello", "ms-settings:signinoptions"),
    ("Date & Time", "clock timezone", "ms-settings:dateandtime"),
    ("Language & Region", "locale input keyboard layout", "ms-settings:regionlanguage"),
    ("Game Mode", "gaming", "ms-settings:gaming-gamemode"),
    ("Text Size", "bigger accessibility zoom", "ms-settings:easeofaccess-display"),
    ("Magnifier", "zoom accessibility", "ms-settings:easeofaccess-magnifier"),
    ("Narrator", "screen reader accessibility", "ms-settings:easeofaccess-narrator"),
    ("Privacy & Security", "permissions camera microphone location", "ms-settings:privacy"),
    ("Windows Security", "defender antivirus firewall virus", "windowsdefender:"),
    ("Windows Update", "patch upgrade", "ms-settings:windowsupdate"),
    ("Recovery", "reset restore", "ms-settings:recovery"),
    ("About This PC", "system specs device name version", "ms-settings:about"),
];

impl Search {
    pub fn new(cx: &mut Ctx) -> Option<Search> {
        let m = cx.focus_monitor();
        let k = m.scale;
        let h = BAR + 12.0 + ROW * MAX_ROWS as f32 + 20.0;
        let (pw, ph) = (((W + EDGE * 2.0) * k) as i32, ((h + EDGE * 2.0) * k) as i32);
        let x = m.rect.l + (m.rect.w() - pw) / 2;
        let y = m.rect.t + (m.rect.h() as f32 * 0.20) as i32 - (EDGE * k) as i32;
        let win = Window::new(&cx.gpu, Kind::Focus, "Search", irect(x, y, x + pw, y + ph), k).ok()?;
        let back = cx.behind(&win);
        let mut open = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.32, 0.80);
        open.to(1.0);
        let mut side = Spring::new(if cx.calm { 1.0 } else { 0.0 }, 0.46, 0.74);
        side.to(1.0);
        if !cx.apps.indexed {
            cx.work.send(Job::IndexApps);
        }
        let mut s = Search {
            win,
            back,
            field: Field::new(cx.now),
            hits: vec![],
            files: vec![],
            gen: 0,
            pick: 0,
            armed: None,
            hover_side: None,
            pointer: Pointer::default(),
            open,
            height: Spring::new(BAR, 0.26, 0.90).eps(0.1),
            side,
            dirty: true,
            closing: false,
        };
        s.draw(cx);
        s.win.show();
        crate::sys::win::activate(s.win.hwnd);
        cx.after(Tick::CaretBlink, 0.53);
        Some(s)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    pub fn blink(&mut self, cx: &mut Ctx) {
        self.dirty = true;
        cx.after(Tick::CaretBlink, 0.53);
    }

    fn typed(&mut self, cx: &mut Ctx) {
        self.field.blink_from = cx.now;
        self.pick = 0;
        self.armed = None;
        self.files.clear();
        self.gen += 1;
        self.side.go(if self.field.is_empty() { 1.0 } else { 0.0 }, cx.calm);
        if self.field.text.trim().chars().count() >= 2 && cx.cfg.search_files {
            cx.after(Tick::SearchFiles, 0.12);
        }
        self.rank(cx);
    }

    pub fn ask_files(&self, cx: &Ctx) {
        cx.work.send(Job::Files { gen: self.gen, query: self.field.text.clone() });
    }

    pub fn got_files(&mut self, cx: &mut Ctx, gen: u32, hits: Vec<FileHit>) {
        if gen == self.gen {
            self.files = hits;
            self.rank(cx);
        }
    }

    /// Rebuild the result list for the current text.
    pub fn rank(&mut self, cx: &mut Ctx) {
        let q = self.field.text.trim().to_string();
        let mut v: Vec<Hit> = vec![];
        if !q.is_empty() {
            if let Some(a) = calc::evaluate(&q) {
                v.push(Hit {
                    title: a.text.clone(),
                    detail: format!("{}  ·  Enter to copy", a.label),
                    look: Look::Symbol(Sym::Calculator, hex(0xf08a4b)),
                    act: Act::Copy(a.text),
                    score: 2000,
                });
            }
            for i in cx.apps.listed() {
                let a = &cx.apps.installed[i];
                let s = fuzzy::score(&q, &a.name).max(fuzzy::score(&q, &a.also).filter(|_| !a.also.is_empty()));
                if let Some(s) = s {
                    let key = cx.apps.keys[i].clone();
                    let running = !cx.desk.of(&key).is_empty();
                    v.push(Hit {
                        title: a.name.clone(),
                        detail: if running { "Running".into() } else { "App".into() },
                        look: Look::App(key.clone()),
                        act: Act::Do(if running { Cmd::ActivateApp(key) } else { Cmd::Launch(key) }),
                        score: s + 60,
                    });
                }
            }
            for w in &cx.desk.wins {
                // An app with a single window is already in the list as the app itself.
                let shown = v.iter().any(|h| matches!(&h.look, Look::App(k) if *k == w.key)) && cx.desk.of(&w.key).len() == 1;
                if let Some(s) = fuzzy::score(&q, &w.title).filter(|s| *s > 450 && !shown) {
                    v.push(Hit {
                        title: w.title.clone(),
                        detail: format!("Open window  ·  {}", cx.apps.name(&w.key)),
                        look: Look::App(w.key.clone()),
                        act: Act::Do(Cmd::Activate(w.hwnd)),
                        score: s - 120,
                    });
                }
            }
            // Pages that System Settings has are found there, by what is on them.
            let ours = crate::apps::stands_in(&cx.cfg, "settings");
            if ours {
                for (i, (p, name)) in panes::search(&q).into_iter().take(4).enumerate() {
                    v.push(Hit {
                        title: name.into(),
                        detail: format!("System Settings  ·  {}", p.name),
                        look: Look::Symbol(p.sym, hex(p.color)),
                        act: Act::Do(Cmd::Settings(p.id)),
                        score: fuzzy::score(&q, name).unwrap_or(420) - 20 - i as i32,
                    });
                }
            }
            for (name, words, uri) in PAGES.iter().filter(|p| !ours || panes::by_link(p.2).is_none()) {
                let s = fuzzy::score(&q, name)
                    .or_else(|| words.split(' ').filter_map(|w| fuzzy::score(&q, w).filter(|s| *s > 700)).max().map(|s| s - 330));
                if let Some(s) = s.filter(|s| *s > 330) {
                    v.push(Hit {
                        title: name.to_string(),
                        detail: "Windows Settings".into(),
                        look: Look::Symbol(Sym::Gear, hex(0x7d8798)),
                        act: Act::Do(Cmd::Open(uri.to_string())),
                        score: s - 40,
                    });
                }
            }
            let pods = airpods(cx);
            let all = actions(&cx.cfg).into_iter().map(|a| (a.0.to_string(), "Action".to_string(), a.1, a.2));
            for (name, detail, sym, cmd) in all.chain(pods) {
                if let Some(s) = fuzzy::score(&q, &name).filter(|s| *s > 450) {
                    v.push(Hit { title: name, detail, look: Look::Symbol(sym, hex(0x5b6ee1)), act: Act::Do(cmd), score: s - 70 });
                }
            }
            for (i, f) in self.files.iter().enumerate() {
                let folder = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                v.push(Hit {
                    title: f.name.clone(),
                    detail: folder,
                    look: Look::App(format!("file:{}", f.path)),
                    act: Act::Do(Cmd::Open(f.path.clone())),
                    score: 420 - i as i32 * 6,
                });
            }
            v.sort_by_key(|h| std::cmp::Reverse(h.score));
            let ask = crate::apps::stands_in(&cx.cfg, "qwen");
            v.truncate(MAX_ROWS - 1 - ask as usize);
            if ask {
                v.push(Hit {
                    title: format!("Ask Qwen “{q}”"),
                    detail: "On this PC".into(),
                    look: Look::Symbol(Sym::Qwen, hex(0x6a5cf0)),
                    act: Act::Do(Cmd::Assistant(format!("ask:{}", crate::logic::text::hex(&q)))),
                    score: 0,
                });
            }
            v.push(Hit {
                title: format!("Search the web for “{q}”"),
                detail: crate::settings::WebEngine::ALL.iter().find(|e| e.0 == cx.cfg.web_engine).map_or("", |e| e.1).into(),
                look: Look::Symbol(Sym::Globe, hex(0x3b9ec9)),
                act: Act::Do(Cmd::WebSearch(q)),
                score: 0,
            });
        }
        // Icons are fetched by app details, so make sure those are known.
        let keys: Vec<String> = v.iter().filter_map(|h| if let Look::App(k) = &h.look { Some(k.clone()) } else { None }).collect();
        for i in 0..cx.apps.keys.len() {
            if keys.contains(&cx.apps.keys[i]) {
                cx.apps.register_installed(i);
            }
        }
        self.hits = v;
        self.pick = self.pick.min(self.hits.len().saturating_sub(1));
        self.height.go(if self.hits.is_empty() { BAR } else { BAR + 8.0 + self.hits.len() as f32 * ROW + 8.0 }, cx.calm);
        self.dirty = true;
    }

    fn row(i: usize) -> Rect {
        rect(EDGE + 8.0, EDGE + BAR + 8.0 + i as f32 * ROW, W - 16.0, ROW)
    }

    /// The field narrows while the side buttons are out.
    fn field_w(&self) -> f32 {
        W - self.side.value * (BAR + 10.0) * SIDE.len() as f32
    }

    fn side_rect(&self, i: usize) -> Rect {
        let v = self.side.value.max(0.0);
        let home = EDGE + self.field_w() - BAR;
        let out = EDGE + W - (SIDE.len() - 1 - i) as f32 * (BAR + 10.0) - BAR;
        rect(lerp(home, out, v), EDGE, BAR, BAR)
    }

    fn run(&mut self, cx: &mut Ctx, i: usize, reveal: bool) {
        let Some(h) = self.hits.get(i) else { return };
        if matches!(h.act, Act::Do(Cmd::Restart | Cmd::ShutDown | Cmd::LogOut)) && self.armed != Some(i) {
            self.armed = Some(i);
            self.hits[i].detail = "Press Enter again to confirm".into();
            self.dirty = true;
            return;
        }
        match &h.act {
            Act::Copy(s) => crate::ui::field::copy(cx.core, s),
            Act::Do(Cmd::Open(p)) if reveal && matches!(h.look, Look::App(_)) => cx.cmd(Cmd::Reveal(p.clone())),
            Act::Do(c) => cx.cmd(c.clone()),
        }
        self.closing = true;
    }

    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) {
        match *ev {
            Ev::Char(c) => {
                self.field.insert(c);
                self.typed(cx);
            }
            Ev::Key { vk, down: true } => match VIRTUAL_KEY(vk as u16) {
                VK_ESCAPE => {
                    if self.field.is_empty() {
                        self.closing = true;
                    } else {
                        self.field.set("");
                        self.typed(cx);
                    }
                }
                VK_DOWN if !self.hits.is_empty() => {
                    self.pick = (self.pick + 1) % self.hits.len();
                    self.dirty = true;
                }
                VK_UP if !self.hits.is_empty() => {
                    self.pick = (self.pick + self.hits.len() - 1) % self.hits.len();
                    self.dirty = true;
                }
                VK_RETURN => self.run(cx, self.pick, key_down_ctrl()),
                _ => {
                    if let Some(changed) = self.field.key(vk, cx.core) {
                        if changed {
                            self.typed(cx);
                        }
                        self.field.blink_from = cx.now;
                        self.dirty = true;
                    }
                }
            },
            // What was typed brings up results under a pointer that only rests there.
            Ev::Move(x, y) if self.pointer.moved(&self.win, x, y) => {
                let (x, y) = self.win.dip(x, y);
                if let Some(i) = (0..self.hits.len()).find(|i| Self::row(*i).contains(x, y)) {
                    if self.pick != i {
                        self.pick = i;
                        self.dirty = true;
                    }
                }
                let s = (0..SIDE.len()).find(|i| self.side.target > 0.5 && self.side_rect(*i).contains(x, y));
                if s != self.hover_side {
                    self.hover_side = s;
                    self.dirty = true;
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                if let Some(i) = (0..self.hits.len()).find(|i| Self::row(*i).contains(x, y)) {
                    self.run(cx, i, false);
                } else if let Some(i) = (0..SIDE.len()).find(|i| self.side.target > 0.5 && self.side_rect(*i).contains(x, y)) {
                    self.closing = true;
                    cx.cmd([Cmd::Library, Cmd::Overview, Cmd::Settings("general")][i].clone());
                } else if !rect(EDGE, EDGE, W, self.height.value).contains(x, y) {
                    self.closing = true;
                }
            }
            Ev::Active(false) => self.closing = true,
            Ev::Close => self.closing = true,
            Ev::Paint => self.dirty = true,
            _ => {}
        }
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let mut busy = self.open.step(dt);
        busy |= self.height.step(dt);
        busy |= self.side.step(dt);
        self.dirty |= self.back.fresh(&cx.gpu, cx.now);
        if busy || self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
        busy
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let t = self.open.value;
        let fw = self.field_w();
        let body = rect(EDGE, EDGE, fw.max(BAR), self.height.value);
        let grow = lerp(0.90, 1.0, t);
        let body = Rect::from_center(body.cx(), body.cy(), body.w * grow, body.h * grow);
        let mut shapes = vec![Shape::new(body, BAR * 0.5)];
        let sv = self.side.value;
        if sv > 0.02 {
            for i in 0..SIDE.len() {
                let r = self.side_rect(i);
                shapes.push(Shape::new(Rect::from_center(r.cx(), r.cy(), r.w * grow, r.h * grow), BAR * 0.5));
            }
        }
        cx.glass(&self.win, self.back.plate(), &shapes, |l| {
            // The buttons are drops that break off the field, and are drawn back in when typing starts.
            l.merge = 40.0 * clamp01(1.15 - sv) + 0.01;
            l.opacity = clamp01(t * 3.5);
            l.amount = l.amount.max(0.44);
            l.frost = 1.0;
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let ink = cx.ink(self.back.luma);
        let mut c = s.canvas(&gpu);
        c.set_opacity(clamp01((t - 0.3) * 1.8));
        c.symbol(Sym::Search, rect(EDGE + 19.0, EDGE + 17.5, 23.0, 23.0), ink.alpha(0.75));
        let fr = rect(EDGE + 54.0, EDGE, (fw - 74.0).max(10.0), BAR);
        self.field.draw(cx, &mut c, fr, INPUT, ink, "Search");
        if sv > 0.4 {
            for (i, (sym, _)) in SIDE.iter().enumerate() {
                let r = self.side_rect(i);
                let a = clamp01((sv - 0.4) * 2.0);
                if self.hover_side == Some(i) {
                    c.circle(r.cx(), r.cy(), BAR * 0.5 - 4.0, ink.alpha(0.10 * a));
                }
                c.symbol(*sym, Rect::from_center(r.cx(), r.cy(), 23.0, 23.0), ink.alpha(0.85 * a));
            }
        }
        let shown = clamp01((self.height.value - BAR - 6.0) / ROW);
        if shown > 0.0 {
            c.push_clip(rect(EDGE, EDGE + BAR, W, (self.height.value - BAR - 2.0).max(0.0)));
            c.fill(rect(EDGE + 18.0, EDGE + BAR, W - 36.0, 1.0).snap(self.win.scale), ink.alpha(0.12 * shown));
            let k = self.win.scale;
            let px = (ICON * k).round() as u32;
            for i in 0..self.hits.len() {
                let r = Self::row(i);
                let on = i == self.pick;
                if on {
                    c.fill_round(r.inset(0.0, 1.0), 14.0, cx.accent);
                }
                let col = if on { on_accent(cx.accent) } else { ink };
                let ir = rect(r.x + 12.0, r.cy() - ICON * 0.5, ICON, ICON);
                match self.hits[i].look.clone() {
                    Look::App(key) => match cx.icon(&key, &[px], px) {
                        Some(ic) => draw_icon(&c, ic, ir, 1.0),
                        None => c.fill_round(ir, ICON * 0.27, col.alpha(0.12)),
                    },
                    Look::Symbol(sym, bg) => {
                        c.fill_round(ir, ICON * 0.30, bg);
                        c.symbol(sym, ir.inset(6.0, 6.0), Color::WHITE);
                    }
                }
                let h = &self.hits[i];
                let dw = c.measure(&h.detail, Style::new(12.0), 260.0).0.min(240.0);
                c.text(&h.title, rect(r.x + 54.0, r.y, r.w - 54.0 - dw - 34.0, r.h), Style::new(14.5).medium(), col);
                c.text(
                    &h.detail,
                    rect(r.right() - dw - 16.0, r.y, dw + 2.0, r.h),
                    Style::new(12.0).right(),
                    col.fade(if on { 0.8 } else { 0.52 }),
                );
            }
            c.pop_clip();
        }
        let _ = c.end();
        let _ = s.present(&gpu);
        self.place_ime(fr);
    }

    /// Keep the input-method window next to the caret for languages that need one.
    fn place_ime(&self, r: Rect) {
        unsafe {
            let h = ImmGetContext(self.win.hwnd);
            if !h.is_invalid() {
                let k = self.win.scale;
                let f = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: windows::Win32::Foundation::POINT { x: (r.x * k) as i32, y: ((r.cy() - 12.0) * k) as i32 },
                    ..Default::default()
                };
                let _ = ImmSetCompositionWindow(h, &f);
                let _ = ImmReleaseContext(self.win.hwnd, h);
            }
        }
    }
}

fn key_down_ctrl() -> bool {
    crate::sys::win::key_down(VK_CONTROL)
}

/// What there is to do with the user's AirPods.
fn airpods(cx: &Ctx) -> Vec<(String, String, Sym, Cmd)> {
    let Some(p) = cx.status.pods.first() else { return vec![] };
    let (here, charge) = (p.link == Link::Connected, p.charge());
    let about = if charge.is_empty() { pods::link(p).to_string() } else { charge };
    let (verb, order) = if here { ("Disconnect", Order::Disconnect(p.address)) } else { ("Connect", Order::Connect(p.address)) };
    let mut v = vec![(format!("{verb} {}", p.name), about, pods::symbol(p), Cmd::Pods(order))];
    if p.ready() {
        let modes = p.modes(cx.cfg.airpods.of(p.address).allow_off).into_iter();
        // Off would not say what is off.
        v.extend(modes.filter(|m| *m != Mode::Off).map(|m| {
            let detail = if p.mode() == Some(m) { "On".into() } else { p.name.clone() };
            (m.name().to_string(), detail, pods::sign(m), Cmd::Pods(Order::Mode(p.address, m)))
        }));
    }
    v
}

fn actions(cfg: &crate::settings::Settings) -> Vec<(&'static str, Sym, Cmd)> {
    let mut v = vec![
        ("Lock Screen", Sym::Lock, Cmd::Lock),
        ("Sleep", Sym::Moon, Cmd::Sleep),
        ("Restart Computer", Sym::Restart, Cmd::Restart),
        ("Shut Down Computer", Sym::Power, Cmd::ShutDown),
        ("Log Out", Sym::LogOut, Cmd::LogOut),
        ("Toggle Dark Mode", Sym::Contrast, Cmd::ToggleDark),
        ("Show Desktop", Sym::Window, Cmd::ShowDesktop),
        ("Overview of Windows", Sym::Overview, Cmd::Overview),
        ("Task Manager", Sym::Info, Cmd::Open("taskmgr.exe".into())),
        ("Empty Trash", Sym::Trash, Cmd::EmptyTrash),
        ("Capture Screen", Sym::Capture, Cmd::Keys(vec![VK_LWIN, VK_LSHIFT, VK_S])),
        ("Clipboard History", Sym::File, Cmd::Keys(vec![VK_LWIN, VK_V])),
        ("Wapples Settings", Sym::Droplet, Cmd::Settings("wapples")),
        ("Quit Wapples", Sym::Close, Cmd::Quit),
    ];
    // Ours is among the apps, and found by the same words.
    if crate::apps::stands_in(cfg, "activity") {
        v.retain(|a| a.0 != "Task Manager");
    }
    if crate::apps::stands_in(cfg, "screenshot") {
        v.retain(|a| a.0 != "Capture Screen");
    }
    v
}
