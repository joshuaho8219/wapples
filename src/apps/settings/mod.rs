//! System Settings, in place of Windows' Settings and with our own settings in it.

mod assistant;
mod input;
mod links;
mod looks;
mod model;
mod pods;
mod rows;
mod system;

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::panes::{self, Pane as Page};
use crate::settings::Hotkey;
use crate::ui::form;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use model::*;
use rows::G;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const SIDE: f32 = 224.0;
const HEAD: f32 = 52.0;
const FIND: Id = tag("search settings");
const SIDEBAR: Id = tag("sidebar");

/// What is on a page, how to find it out, and how often that changes by itself.
type Parts = (fn(&Model) -> Vec<G>, Option<fn(&mut Model)>, f64);

fn parts(id: &str) -> Parts {
    match id {
        "wifi" => (links::wifi, Some(links::find_wifi), 6.0),
        "networks" => (links::networks, Some(links::find_networks), 0.0),
        "bluetooth" => (links::bluetooth, Some(links::find_bluetooth), 5.0),
        "network" => (links::network, Some(links::find_network), 5.0),
        "link" => (
            links::link,
            Some(|m| {
                links::find_network(m);
                links::find_wifi(m);
            }),
            5.0,
        ),
        "energy" => (links::energy, Some(links::find_energy), 10.0),
        "sound" => (links::sound, Some(links::find_sound), 3.0),
        "access" => (input::access, Some(input::find_access), 0.0),
        "keyboard" => (input::keyboard, Some(input::find_keyboard), 0.0),
        "mouse" => (input::mouse, Some(input::find_mouse), 0.0),
        "trackpad" => (input::trackpad, Some(input::find_trackpad), 0.0),
        "printers" => (input::printers, Some(input::find_printers), 5.0),
        "appearance" => (looks::appearance, None, 0.0),
        "menubar" => (looks::menubar, None, 0.0),
        "qwen" => (assistant::qwen, None, 4.0),
        "desktop" => (looks::desktop, None, 0.0),
        "displays" => (looks::displays, Some(looks::find_displays), 0.0),
        "saver" => (looks::screen_saver, Some(looks::find_saver), 0.0),
        "search" => (looks::search, None, 0.0),
        "wallpaper" => (looks::wallpaper, Some(looks::find_wallpaper), 0.0),
        "notices" => (looks::notifications, Some(looks::find_notices), 0.0),
        "lock" => (looks::lock, Some(looks::find_lock), 0.0),
        "privacy" => (system::privacy, Some(system::find_privacy), 10.0),
        "users" => (system::users, Some(system::find_users), 0.0),
        "account" => (system::account, Some(system::find_users), 0.0),
        "about" => (system::about, Some(system::find_about), 0.0),
        "update" => (system::software, Some(system::find_update), 0.0),
        "storage" => (system::storage, Some(system::find_storage), 0.0),
        "login" => (system::login_items, Some(system::find_login), 0.0),
        "programs" => (system::apps, Some(system::find_programs), 0.0),
        "time" => (system::date_time, Some(system::find_time), 1.0),
        "zones" => (system::zones, Some(system::find_time), 0.0),
        "region" => (system::language, Some(system::find_region), 0.0),
        "wapples" => (system::wapples, None, 0.0),
        "windows" => (system::rest, None, 0.0),
        "welcome" => (system::welcome, None, 0.0),
        "pods" => (pods::pods, Some(pods::find), 3.0),
        "pods-audio" => (pods::audio, None, 0.0),
        "pods-controls" => (pods::controls, None, 0.0),
        "pods-hearing" => (pods::hearing, None, 0.0),
        "pods-access" => (pods::access, None, 0.0),
        "pods-battery" => (pods::battery, None, 0.0),
        "pods-heart" => (pods::heart, None, 0.0),
        "pods-about" => (pods::about, None, 0.0),
        "pods-full" => (pods::full, None, 0.0),
        _ => (system::general, None, 0.0),
    }
}

pub struct SystemSettings {
    m: Model,
    /// Pages seen, and which of them is open.
    been: Vec<Where>,
    at: usize,
    /// When to look at what is on the page again by itself.
    next: Option<f64>,
    active: bool,
    /// Bring the page into sight in the list.
    reveal: bool,
}

mod cmd {
    pub const BACK: u32 = 1;
    pub const FORWARD: u32 = 2;
    pub const FIND: u32 = 3;
    pub const CLOSE: u32 = 4;
    pub const ORIGINAL: u32 = 5;
    /// One for each page from here on.
    pub const PAGE: u32 = 100;
}

impl SystemSettings {
    pub fn new(cx: &mut Ctx, what: &str) -> SystemSettings {
        let mut s =
            SystemSettings { m: Model::new(cx.cfg.clone(), id(cx.core)), been: vec![], at: 0, next: None, active: true, reveal: true };
        // For the card at the top of the list.
        system::find_users(&mut s.m);
        s.visit(place(what));
        s
    }

    fn visit(&mut self, w: Where) {
        if self.been.get(self.at) != Some(&w) {
            self.been.truncate(self.at + 1);
            self.been.push(w);
            self.at = self.been.len() - 1;
        }
        self.enter();
    }

    /// Show the page that is the present one now.
    fn enter(&mut self) {
        let w = self.been[self.at].clone();
        if w != self.m.here {
            self.m.visit.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        self.m.here = w;
        (self.m.binding, self.m.filter, self.reveal) = (None, String::new(), true);
        self.look();
    }

    /// Find out what is on the page.
    fn look(&mut self) {
        let (_, find, every) = parts(self.m.here.page);
        if let Some(f) = find {
            f(&mut self.m);
        }
        self.next = (every > 0.0).then(|| now() + every);
    }

    fn page(&self) -> &'static Page {
        panes::by_id(self.m.here.page).unwrap_or(&panes::ALL[4])
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let ink = th.side;
        // Everything here is on glass, and has to be read on it.
        let was = ui.th.ink;
        ui.th.ink = ink;
        let e = ui.search(FIND, rect(12.0, 46.0, SIDE - 24.0, 28.0), "Search");
        let what = ui.st.text(FIND).to_string();
        let view = rect(0.0, 82.0, SIDE, ui.h - 82.0);
        if !what.trim().is_empty() {
            self.results(ui, view, &what, e.entered);
            ui.th.ink = was;
            return;
        }
        let off = ui.roll(SIDEBAR, view);
        let mut y = view.y + 2.0 - off;
        // Who is using it.
        let here = self.m.here.page;
        let r = rect(10.0, y, SIDE - 20.0, 50.0);
        let on = here == "account";
        let t = ui.touch(tag("account"), r, "Account");
        if on || t.hover {
            ui.c.fill_round(r, 10.0, if on { th.accent } else { ink.alpha(0.07) });
        }
        if let Some(p) = self.m.f.people.iter().flatten().find(|p| p.me).cloned() {
            let c = if on { on_accent(th.accent) } else { ink };
            system::face(ui, &mut self.m, &p, Rect::from_center(r.x + 25.0, r.cy(), 34.0, 34.0));
            ui.text(&p.name, rect(r.x + 50.0, r.y + 7.0, r.w - 56.0, 20.0), Style::new(13.0).semi(), c);
            ui.text("Your account", rect(r.x + 50.0, r.y + 25.0, r.w - 56.0, 16.0), Style::new(11.5), c.fade(0.65));
        }
        if t.clicked {
            self.m.go("account");
        }
        y += 60.0;
        // AirPods have a place of their own, as on a Mac.
        let page = self.page();
        let about = (page.id == "pods" || page.up == "pods").then(|| self.m.pair().map(|p| p.address)).flatten();
        let pairs: Vec<(u64, String, Sym)> =
            self.m.pods.iter().flat_map(|p| &p.pairs).map(|p| (p.address, p.name.clone(), crate::ui::pods::symbol(p))).collect();
        for (i, (a, name, sym)) in pairs.iter().enumerate() {
            let r = rect(10.0, y - 4.0, SIDE - 20.0, 30.0);
            let on = about == Some(*a);
            let t = ui.touch(nth("pair", i), r, name);
            if on || t.hover {
                ui.c.fill_round(r, 9.0, if on { th.accent } else { ink.alpha(0.07) });
            }
            form::tile(ui, rect(r.x + 8.0, r.cy() - 10.0, 20.0, 20.0), *sym, 0x8a93a3);
            let c = if on { on_accent(th.accent) } else { ink };
            ui.text(name, rect(r.x + 37.0, r.y, r.w - 42.0, r.h), Style::new(13.0).medium(), c);
            if t.clicked {
                self.m.go_sub("pods", &crate::settings::Airpods::key(*a));
            }
            y += 30.0;
        }
        if !pairs.is_empty() {
            y += 7.0;
        }
        let mut block = 0;
        // The page that led to this one is the one to see here.
        let mut shown = self.page();
        while shown.block.is_none() && !shown.up.is_empty() {
            shown = panes::by_id(shown.up).unwrap_or(shown);
        }
        for p in panes::ALL {
            let Some(b) = p.block else { continue };
            if b != block {
                (block, y) = (b, y + 11.0);
            }
            let r = rect(10.0, y, SIDE - 20.0, 30.0);
            let on = shown.id == p.id;
            if on && self.reveal {
                let at = y + off - view.y;
                ui.st.reveal(SIDEBAR, (at - 30.0).max(0.0), at + 60.0);
            }
            let t = ui.touch(tag(p.id), r, p.name);
            if on || t.hover {
                ui.c.fill_round(r, 9.0, if on { th.accent } else { ink.alpha(0.07) });
            }
            form::tile(ui, rect(r.x + 8.0, r.cy() - 10.0, 20.0, 20.0), p.sym, p.color);
            let c = if on { on_accent(th.accent) } else { ink };
            // A PC without a battery has energy to save all the same.
            let none = p.id == "energy" && !crate::sys::status::battery().present;
            ui.text(if none { "Energy" } else { p.name }, rect(r.x + 37.0, r.y, r.w - 42.0, r.h), Style::new(13.0).medium(), c);
            if t.clicked {
                self.m.go(p.id);
            }
            y += 30.0;
        }
        ui.end_roll(SIDEBAR, y + off - view.y + 10.0);
        if std::mem::take(&mut self.reveal) {
            ui.again();
        }
        ui.th.ink = was;
    }

    /// What the search found, in place of the list of pages.
    fn results(&mut self, ui: &mut Ui, view: Rect, what: &str, entered: bool) {
        let ink = ui.th.ink;
        let found = panes::search(what);
        const ROLL: Id = tag("found");
        let off = ui.roll(ROLL, view);
        let mut y = view.y + 2.0 - off;
        if found.is_empty() {
            ui.text("Nothing found", rect(20.0, y, SIDE - 40.0, 40.0), Style::new(13.0), ink.alpha(0.6));
            y += 40.0;
        }
        for (i, (p, name)) in found.iter().enumerate() {
            let r = rect(10.0, y, SIDE - 20.0, 42.0);
            let t = ui.touch(nth("found", i), r, name);
            if t.hover || i == 0 {
                ui.c.fill_round(r, 9.0, ink.alpha(if t.hover { 0.10 } else { 0.05 }));
            }
            form::tile(ui, rect(r.x + 8.0, r.cy() - 11.0, 22.0, 22.0), p.sym, p.color);
            ui.text(name, rect(r.x + 39.0, r.y + 4.0, r.w - 44.0, 18.0), Style::new(13.0).medium(), ink);
            ui.text(p.name, rect(r.x + 39.0, r.y + 21.0, r.w - 44.0, 16.0), Style::new(11.5), ink.alpha(0.6));
            if t.clicked || entered && i == 0 {
                self.m.go(p.id);
            }
            y += 44.0;
        }
        ui.end_roll(ROLL, y + off - view.y + 8.0);
    }

    fn head(&mut self, ui: &mut Ui, sheet: Rect) {
        let y = sheet.y + 11.0;
        let pill = rect(sheet.x + 14.0, y, 62.0, 30.0);
        ui.pill(pill);
        if ui.tool(rect(pill.x + 1.0, y, 30.0, 30.0), Sym::Left, "Back", false, self.at > 0).clicked {
            self.step(-1);
        }
        if ui.tool(rect(pill.x + 31.0, y, 30.0, 30.0), Sym::Right, "Forward", false, self.at + 1 < self.been.len()).clicked {
            self.step(1);
        }
        let title = match self.m.here.page {
            "link" => self.m.here.sub.clone(),
            "pods" => self.m.pair().map_or("AirPods".into(), |p| p.name.clone()),
            "energy" if self.m.f.energy.as_ref().is_some_and(|e| !e.battery.present) => "Energy".into(),
            _ => self.page().name.to_string(),
        };
        ui.text(&title, rect(pill.right() + 14.0, y, sheet.w - 120.0, 30.0), Style::new(16.0).semi(), ui.th.ink);
    }

    fn step(&mut self, by: isize) {
        if let Some(i) = self.at.checked_add_signed(by).filter(|i| *i < self.been.len()) {
            self.at = i;
            self.enter();
        }
    }

    /// Ask whether the display can be seen, and count down meanwhile.
    fn trial(&mut self, ui: &mut Ui) {
        if let Some(i) = ui.answer(ASK_KEEP) {
            if let Some(t) = self.m.trial.take().filter(|_| i != 0) {
                self.m.act("", t.undo);
            }
        }
        let Some(left) = self.m.trial.as_ref().map(|t| (t.until - ui.cx.now).ceil()) else { return };
        if left <= 0.0 {
            ui.st.dismiss();
            if let Some(t) = self.m.trial.take() {
                self.m.act("", t.undo);
            }
            return;
        }
        ui.st.ask(Alert {
            about: ASK_KEEP,
            title: "Keep it like this?".into(),
            text: format!("It goes back to how it was in {left} seconds."),
            buttons: vec![("Keep".into(), Tone::Main), ("Go Back".into(), Tone::Plain)],
            ..Default::default()
        });
    }
}

/// What the pages would show, for a look without the window. Updates only if asked for by name, since
/// Windows takes its time over those.
pub fn facts(only: &str, mut say: impl FnMut(String)) {
    use crate::sys::pc::*;
    type Fact = (&'static str, fn() -> String);
    let all: [Fact; 20] = [
        ("wifi", || format!("{:?} {:?} {:?}", wifi::look(), wifi::joined(), wifi::saved())),
        ("bluetooth", || format!("{:?} {:?}", services::radios(None), bluetooth::paired())),
        ("network", || format!("{:#?}", net::links())),
        ("energy", || format!("{:#?}", energy::energy())),
        ("displays", || format!("{:#?} {:?} brightness {:?}", displays::list(), displays::sharing(), services::brightness(None))),
        ("sound", || {
            let ports = (sound::ports(false), sound::ports(true));
            format!("{ports:?} {:?} {:?} alerts {}", sound::level(false), sound::voices(), sound::alerts())
        }),
        ("input", || format!("{:?} {:?} {} {:?}", input::mouse(), input::keys(), input::has_pad(), input::pad())),
        ("ease", || format!("{:?}", ease::ease())),
        ("notices", || format!("{:#?}", notices::notices())),
        ("safety", || format!("{:#?}", safety::safety())),
        ("people", || format!("{:#?}", people::everybody())),
        ("printers", || format!("{:?}", printers::list())),
        ("about", || format!("{:#?}", about::about())),
        ("disks", || format!("{:?}", disks::disks())),
        ("login", || format!("{:#?}", login::items())),
        ("programs", || format!("{:#?}", programs::list())),
        ("region", || format!("{:#?}", time::region())),
        ("clock", || {
            let c = time::clock();
            let missing: Vec<_> =
                crate::logic::alarms::CITIES.iter().filter(|q| !c.zones.iter().any(|z| z.key == q.2)).map(|q| q.0).collect();
            format!(
                "{:?} of {}, 24 hours {}, synced {} by {}; cities without a zone: {missing:?}",
                c.zones.get(c.zone),
                c.zones.len(),
                c.day,
                c.synced,
                c.server
            )
        }),
        ("saver", || format!("{:#?} {:?} {:?}", saver::saver(), saver::password_after(), saver::lock_picture().map(|p| p.len()))),
        ("updates", || format!("{:#?}", update::look(false))),
    ];
    for (name, f) in all.iter().filter(|a| a.0 == only || only.is_empty() && a.0 != "updates") {
        let t = now();
        let s = f();
        say(format!("{name} ({:.0} ms): {s}", (now() - t) * 1000.0));
    }
}

/// A page by its name, or for one of Windows' own.
fn place(what: &str) -> Where {
    let p = panes::by_id(what).or_else(|| panes::by_link(what));
    Where { page: p.map_or("general", |p| p.id), sub: String::new() }
}

impl App for SystemSettings {
    fn spec(&self) -> Spec {
        Spec { bar: HEAD + 4.0, ..Spec::glass(880.0, 660.0).least(720, 440) }
    }

    fn title(&self) -> String {
        "System Settings".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        self.m.hwnd = ui.st.hwnd;
        if self.m.fresh {
            self.m.fresh = false;
            ui.cx.cfg = self.m.cfg.clone();
            ui.cx.gpu.set_font(ui.cx.cfg.font);
            ui.cx.read_theme();
            ui.again();
        }
        // Answers to what was asked.
        match ui.answer(ASK_PASSWORD) {
            Some(0) => {
                let p = ui.st.text(PASSWORD).to_string();
                if let Some(n) = self.m.wanted.take() {
                    self.m.join(n, Some(p));
                }
            }
            Some(_) => self.m.wanted = None,
            None => {}
        }
        if self.m.wanted.is_none() && !ui.st.text(PASSWORD).is_empty() {
            ui.st.set_text(PASSWORD, "");
        }
        if let Some(i) = ui.answer(ASK_PAIR) {
            let said = ui.st.text(PIN).to_string();
            ui.st.set_text(PIN, "");
            if let Some(tx) = self.m.answer.take() {
                let _ = tx.send((i == 0).then_some(said));
            }
        }
        for a in [ASK_FORGET, ASK_UNINSTALL, ASK_RESET] {
            if let Some(i) = ui.answer(a) {
                if let Some(f) = self.m.about.take().filter(|_| i == 0) {
                    f(&mut self.m);
                }
            }
        }
        self.trial(ui);

        // While something is being moved, nothing may change it from the other side.
        let t = ui.cx.now;
        let due = self.m.stale.is_some_and(|s| t >= s) || self.next.is_some_and(|n| t >= n) && ui.st.active;
        if due && !ui.st.holding() {
            self.m.stale = None;
            self.look();
        }
        if ui.st.active && !self.active {
            // Windows' own Settings may have been open meanwhile.
            self.look();
        }
        self.active = ui.st.active;

        self.sidebar(ui);
        let sheet = rect(SIDE, 7.0, ui.w - SIDE - 7.0, ui.h - 14.0);
        ui.c.fill_round(sheet, 12.0, ui.th.page);
        self.head(ui, sheet);
        let (view, _, _) = parts(self.m.here.page);
        let mut groups = view(&self.m);
        if let Some(l) = self.page().more().filter(|_| !matches!(self.m.here.page, "update" | "storage" | "windows")) {
            groups.push(more(l));
        }
        let roll = tag(self.m.here.page);
        form::page(ui, &mut self.m, rect(sheet.x, sheet.y + HEAD, sheet.w, sheet.h - HEAD - 6.0), roll, groups);

        if let Some(w) = self.m.goto.take() {
            self.visit(w);
            ui.st.set_text(FIND, "");
            ui.st.set_text(system::FILTER, "");
            ui.st.set_text(system::ZONE, "");
            ui.st.focus = 0;
            ui.again();
        }
        if let Some(a) = self.m.ask.take() {
            ui.st.ask(a);
        }
        if let Some(c) = self.m.choose.take() {
            ui.cx.cmd(Cmd::Choose(c));
        }
        if std::mem::take(&mut self.m.close) {
            ui.cx.cmd(Cmd::Shut);
        }
        if self.m.fresh {
            ui.again();
        }
    }

    fn again(&self) -> Option<f64> {
        let t = now();
        let trial = self.m.trial.as_ref().map(|_| 1.0);
        let next = self.next.filter(|_| self.active).map(|n| (n - t).max(0.05));
        let stale = self.m.stale.map(|s| (s - t).max(0.03));
        [trial, next, stale].into_iter().flatten().min_by(f64::total_cmp)
    }

    fn poll(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        self.m.poll()
    }

    fn reloaded(&mut self, cx: &mut Ctx) {
        self.m.reloaded(&cx.cfg);
    }

    fn asked(&mut self, _: &mut Ctx, _: &mut State, what: &str) {
        if !what.is_empty() {
            self.m.goto = Some(place(what));
        }
    }

    fn chosen(&mut self, _: &mut Ctx, _: &mut State, about: u32, paths: Vec<String>) {
        let Some(p) = paths.into_iter().next() else { return };
        match about {
            CHOOSE_LOGIN => self.m.act("", move || {
                crate::sys::pc::login::add(&p);
            }),
            CHOOSE_WALLPAPER => {
                self.m.cfg.wallpaper.theme.clear();
                looks::set_wallpaper(&mut self.m, format!("file:{p}"));
            }
            CHOOSE_LOCK => looks::set_lock(&mut self.m, p),
            _ => {}
        }
    }

    fn leave(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        // Nobody is there any more to say that the display can be seen.
        if let Some(t) = self.m.trial.take() {
            (t.undo)();
        }
        true
    }

    fn menus(&self) -> Menus {
        let mut view = vec![
            line("&Back\tCtrl+[", cmd::BACK).when(self.at > 0),
            line("&Forward\tCtrl+]", cmd::FORWARD).when(self.at + 1 < self.been.len()),
            gap(),
            line("&Search\tCtrl+F", cmd::FIND),
            gap(),
        ];
        let mut block = 0;
        for (i, p) in panes::ALL.iter().enumerate() {
            let Some(b) = p.block else { continue };
            if b != block {
                (block, view) = (b, view.into_iter().chain([gap()]).collect());
            }
            view.push(line(p.name, cmd::PAGE + i as u32).ticked(self.m.here.page == p.id));
        }
        vec![
            ("&File", vec![line("&Close\tCtrl+W", cmd::CLOSE)]),
            ("&View", view),
            ("&Window", vec![line("Open &Windows Settings", cmd::ORIGINAL)]),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            cmd::BACK => self.step(-1),
            cmd::FORWARD => self.step(1),
            cmd::FIND => st.take_focus(FIND),
            cmd::CLOSE => cx.cmd(Cmd::Shut),
            cmd::ORIGINAL => shell::open("ms-settings:", None, None),
            n => {
                if let Some(p) = panes::ALL.get((n - cmd::PAGE) as usize) {
                    self.visit(place(p.id));
                }
            }
        }
    }

    fn key(&mut self, cx: &mut Ctx, _: &mut State, vk: u32) -> bool {
        if let Some(i) = self.m.binding {
            return self.bind(cx, i, VIRTUAL_KEY(vk as u16));
        }
        if self.m.here.page == "welcome" && vk == VK_ESCAPE.0 as u32 {
            cx.cmd(Cmd::Shut);
            return true;
        }
        false
    }
}

impl SystemSettings {
    /// Take the keys pressed as the new shortcut.
    fn bind(&mut self, cx: &mut Ctx, i: usize, k: VIRTUAL_KEY) -> bool {
        if [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].contains(&k) {
            return true;
        }
        self.m.binding = None;
        if k == VK_ESCAPE {
            return true;
        }
        let win = key_down(VK_LWIN) || key_down(VK_RWIN);
        let mods = key_down(VK_MENU) as u32 | (key_down(VK_CONTROL) as u32) << 1 | (key_down(VK_SHIFT) as u32) << 2 | (win as u32) << 3;
        let off = matches!(k, VK_BACK | VK_DELETE) && mods == 0;
        // A bare letter would swallow normal typing everywhere.
        if off || mods & !4 != 0 || (VK_F1.0..=VK_F24.0).contains(&k.0) {
            let to = if off { Hotkey::OFF } else { Hotkey { mods, key: k.0 as u32 } };
            self.m.edit(|s| *input::SHORTCUTS[i].1(s) = to);
            cx.cfg = self.m.cfg.clone();
        }
        true
    }
}

/// The way to everything about a page that is not here.
fn more(link: String) -> G {
    let draw = move |ui: &mut Ui, r: Rect, m: &mut Model| {
        let w = ui.button_width("More in Windows…");
        if ui.button(rect(r.right() - w, r.y + 2.0, w, 27.0), "More in Windows…", Tone::Plain) {
            m.windows(&link);
        }
    };
    let mut g = form::group("", vec![form::row("", "", rows::own(32.0, draw))]);
    g.bare = true;
    g
}
