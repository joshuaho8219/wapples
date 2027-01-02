//! The application: owns every component, routes events, and carries out commands.

mod commands;
mod events;

use crate::ctx::*;
use crate::event::{self, Ev, Tick};
use crate::geom::*;
use crate::gfx::{image, wallpaper, Gpu};
use crate::settings::*;
use crate::sys::appbar::AppBar;
use crate::sys::core::EventHooks;
use crate::sys::desktop as sys_desktop;
use crate::sys::tray::{News, TrayHost};
use crate::sys::win::*;
use crate::sys::work::{Job, Reply};
use crate::sys::*;
use crate::ui::bar::{Bar, HEIGHT};
use crate::ui::calendar::Calendar;
use crate::ui::control::Control;
use crate::ui::desktop::{Area, Desktop};
use crate::ui::dock::Dock;
use crate::ui::frames::{windows_rounds, Frames, Wanted};
use crate::ui::library::Library;
use crate::ui::menu::Menu;
use crate::ui::overview::Overview;
use crate::ui::peek::Peek;
use crate::ui::pods::{Card, Panel};
use crate::ui::previews::Previews;
use crate::ui::search::Search;
use crate::ui::window::{Kind, Window};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Commands another launch can send to the running instance.
pub mod ipc {
    pub const SETTINGS: u32 = 1;
    pub const QUIT: u32 = 2;
    pub const SEARCH: u32 = 3;
    pub const LIBRARY: u32 = 4;
    pub const OVERVIEW: u32 = 5;
    pub const CONTROL: u32 = 6;
    /// Sent with the name of an app to keep in the dock.
    pub const PIN: u32 = 7;
    /// Changes to settings, as `Settings::patch` writes them.
    pub const PATCH: u32 = 8;
    /// A built-in wallpaper by its name, "file:" and a path, or nothing for what there was before.
    pub const WALLPAPER: u32 = 9;
    pub const RESET: u32 = 10;
    /// An alarm or a timer was set or changed.
    pub const ALARMS: u32 = 11;
    /// An installed app by the name that Windows has for it, to be brought to the front or started.
    pub const LAUNCH: u32 = 12;
    /// A window by its number, and where it is to go.
    pub const ARRANGE: u32 = 13;
    /// Parts of the assistant have come or gone.
    pub const PARTS: u32 = 14;
    /// Something to do with AirPods, as JSON.
    pub const PODS: u32 = 15;
    /// One of the shortcuts of Windows' own that lead to an app of ours, and which one.
    pub const PRESSED: u32 = 100;
}

const KEY_BASE: i32 = 100;
const KEY_SPACE: i32 = 120;

pub struct App {
    cx: Ctx,
    /// Displays that one window has to itself, and which one.
    full: Vec<(isize, isize)>,
    dock: Dock,
    bars: Vec<Bar>,
    menu: Menu,
    control: Option<Control>,
    calendar: Option<Calendar>,
    /// A panel and a card about AirPods.
    airpods: Option<Panel>,
    card: Option<Card>,
    search: Option<Search>,
    library: Option<Library>,
    overview: Option<Overview>,
    previews: Option<Previews>,
    peek: Option<Peek>,
    /// File being loaded for Peek, and the request number expected back.
    peeking: Option<(String, u32)>,
    frames: Option<Frames>,
    /// Mac-style icons on the desktop.
    desktop: Option<Desktop>,
    /// The screen edges have been claimed, so it is known where icons may go.
    edges_known: bool,
    /// A thread that is still finishing what was begun on the desktop.
    leaving: Option<std::thread::JoinHandle<()>>,
    /// Room for title strips at the top of displays that have no menu bar.
    bands: Vec<AppBar>,
    corners: Vec<(Window, CornerAction)>,
    /// Settings as last applied, to work out what an edit actually changed.
    applied: Settings,
    space_key: bool,
    /// Set after a failure, so an unsupported system is not asked again and again.
    hooks: EventHooks,
    quit: bool,
    relaunch: bool,
    /// Windows is signing out or shutting down.
    ending: bool,
    /// The guardian process is running. One lasts as long as we do.
    guarded: bool,
    /// Explorer's taskbar window as last seen, or 0 while there is none, and when it went.
    shell_tray: isize,
    shell_gone: f64,
    /// How often it has been looked at again since it was hidden.
    settling: u32,
    /// How often glass has tried to go back to the best way of watching, and whether it is about to know.
    glass_tries: usize,
    glass_asked: bool,
    /// "TaskbarCreated" broadcasts to ignore because we sent them.
    own_announce: f64,
    locked: bool,
    /// Waits for "Hey Qwen".
    ear: Option<std::process::Child>,
    /// Looks after AirPods.
    pods: Option<pods::Engine>,
    /// When a panel was last dismissed by a press, so the same press does not reopen it.
    closed_by_click: f64,
    /// When a built-in wallpaper was last asked for. It takes a moment to appear.
    wall_set: f64,
    settings_file: std::path::PathBuf,
    /// Shortcuts of Windows' own that are watched for, and which.
    hotkeys: Option<hotkeys::Keys>,
    wanted: u32,
}

impl App {
    pub fn new(core: HWND, cfg: Settings) -> Result<App> {
        crate::ui::window::register();
        appbar::register(core);
        let gpu = Gpu::new(cfg.font)?;
        crate::log!("started on {} ({}{})", status::os_name(), gpu.adapter, if gpu.software { ", software" } else { "" });
        let mut cx = Ctx::new(gpu, cfg, core);
        if cx.monitors.is_empty() {
            return Err(Error::new(E_FAIL, "no display"));
        }
        cx.status.battery = status::battery();
        cx.status.audio = status::Audio::new(cx.work.tx.clone(), id(core)).ok();
        cx.status.volume = cx.status.audio.as_ref().and_then(|a| a.get());
        cx.status.network = status::network();
        status::watch_network(cx.work.tx.clone(), id(core));
        let mut app = App {
            cx,
            dock: Dock::default(),
            bars: vec![],
            menu: Menu::default(),
            control: None,
            calendar: None,
            airpods: None,
            card: None,
            search: None,
            library: None,
            overview: None,
            previews: None,
            peek: None,
            peeking: None,
            frames: None,
            desktop: None,
            edges_known: false,
            leaving: None,
            bands: vec![],
            corners: vec![],
            applied: Settings::default(),
            space_key: false,
            hooks: EventHooks::new(core),
            quit: false,
            relaunch: false,
            ending: false,
            guarded: false,
            shell_tray: taskbar::explorer_tray().map_or(0, id),
            shell_gone: 0.0,
            settling: 0,
            glass_tries: 0,
            glass_asked: false,
            own_announce: -10.0,
            locked: false,
            ear: None,
            pods: None,
            closed_by_click: -1.0,
            wall_set: -10.0,
            settings_file: settings_path(),
            hotkeys: None,
            full: vec![],
            wanted: 0,
        };
        app.choose_apps();
        terminal::set(app.cx.cfg.terminal);
        app.cx.read_theme();
        app.take_over();
        app.claim_win_e();
        app.start_tray();
        app.sync_ear();
        app.sync_pods();
        app.refresh_windows();
        if app.cx.cfg.dock.pins.is_none() {
            app.cx.work.send(Job::ImportPins);
        }
        app.cx.work.send(Job::TrashInfo);
        app.applied = app.cx.cfg.clone();
        app.setup_all();
        app.cx.after(Tick::Edges, 1.0);
        app.setup_corners();
        app.register_keys();
        app.sync_frames();
        app.cx.after(Tick::IndexApps, 1.5);
        app.cx.after(Tick::Trim, 6.0);
        app.cx.after(Tick::Alarm, 2.0);
        if !app.cx.cfg.wallpaper.theme.is_empty() {
            let t = app.cx.cfg.wallpaper.theme.clone();
            app.use_wallpaper(&t);
        }
        if !app.cx.cfg.welcomed {
            app.cx.cfg.welcomed = true;
            app.cx.save_soon();
            app.cx.cmd(Cmd::Settings("welcome"));
        }
        Ok(app)
    }

    // ---- Taking over from the taskbar, and handing back ----

    fn take_over(&mut self) {
        if self.cx.cfg.hide_taskbar {
            if taskbar::explorer_tray().is_none() {
                // Started before Explorer, as can happen at login.
                self.cx.after(Tick::TaskbarRecheck, 1.0);
                return;
            }
            taskbar::remember(&mut self.cx.cfg.restore.taskbar_state);
            self.cx.cfg.restore.owner = std::process::id();
            // Record how to undo this before doing it.
            self.save();
            self.guard();
            self.put_away();
        }
    }

    /// Hide Explorer's taskbar and see that it stays hidden. Explorer may still be starting.
    pub(super) fn put_away(&mut self) {
        // Listening comes first, so that nothing can happen in between.
        self.hooks.watch_taskbar(true);
        taskbar::hide();
        self.settling = 0;
        self.cx.after(Tick::TaskbarAgain, 1.0);
    }

    /// See to it that someone puts Windows back even if this process is killed.
    fn guard(&mut self) {
        if !std::mem::replace(&mut self.guarded, true) {
            taskbar::spawn_guardian();
        }
    }

    /// Win+E opens whichever file manager the dock does.
    fn claim_win_e(&mut self) {
        if self.finder_on() {
            self.guard();
            win_e::claim();
        } else {
            win_e::release();
        }
    }

    fn hand_back(&mut self) {
        if taskbar::explorer_tray().is_none() {
            // Nothing to give it back to. The guardian does so when Explorer returns.
            return;
        }
        self.hooks.watch_taskbar(false);
        let st = self.cx.cfg.restore.taskbar_state.take();
        if st.is_some() {
            taskbar::show(st);
            self.save();
        }
    }

    /// Go where the shell has made room, which can be beside a taskbar or another program's bar.
    fn settle_edges(&mut self) {
        if self.dock.misplaced() {
            self.dock.setup(&mut self.cx);
        }
        for b in &mut self.bars {
            b.settle(&mut self.cx);
        }
    }

    /// Keep up with Explorer. It announces a new taskbar when it restarts, but not dependably.
    fn check_shell(&mut self) {
        if let Some(t) = &self.cx.tray {
            t.stay_first();
        }
        if taskbar::explorer_tray().map_or(0, id) != self.shell_tray && !self.cx.timers.pending(Tick::TaskbarRecheck) {
            self.cx.after(Tick::TaskbarRecheck, 0.3);
        }
    }

    /// Have somebody wait for "Hey Qwen", if that is wanted and there is somebody in front of the screen.
    pub(super) fn sync_ear(&mut self) {
        use crate::logic::parts::{EARS, WAKE};
        use std::os::windows::process::CommandExt;
        let cfg = &self.cx.cfg;
        let want = cfg.assistant.wake
            && crate::apps::stands_in(cfg, "qwen")
            && !self.locked
            && [&WAKE, &EARS].iter().all(|p| crate::ai::store::has(p));
        if self.ear.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            self.ear = None;
        }
        if want && self.ear.is_none() {
            let me = std::env::current_exe();
            let run = me.and_then(|e| {
                std::process::Command::new(e)
                    .args(["--ear", &std::process::id().to_string()])
                    .creation_flags(crate::sys::trouble::ITS_OWN_BOXES)
                    .spawn()
            });
            self.ear = run.inspect_err(|e| crate::log!("nobody listens: {e}")).ok();
        } else if !want {
            if let Some(mut c) = self.ear.take() {
                let _ = c.kill();
            }
        }
    }

    /// Look after AirPods, if that is wanted.
    pub(super) fn sync_pods(&mut self) {
        let cx = &self.cx;
        let cfg = &cx.cfg.airpods;
        let rest = self.locked || cx.status.battery.saver;
        match &self.pods {
            Some(p) if cfg.on => p.want(cfg, rest),
            None if cfg.on => self.pods = pods::Engine::start(cfg, rest, cx.work.tx.clone(), id(cx.core)),
            _ => {
                if let Some(p) = self.pods.take() {
                    // This can take a few seconds.
                    std::thread::spawn(move || p.stop(true));
                }
                self.cx.status.pods = Default::default();
            }
        }
    }

    fn start_tray(&mut self) {
        // The bar shows tray icons, and the dock what programs put on their taskbar buttons.
        let want = self.cx.cfg.hide_taskbar && (self.cx.cfg.bar.enabled || self.cx.cfg.dock.enabled);
        if want && self.cx.tray.is_none() {
            match TrayHost::new(self.cx.core) {
                Ok(t) => {
                    self.cx.tray = Some(t);
                    self.own_announce = now();
                    TrayHost::announce();
                    taskband::announce();
                }
                Err(e) => crate::log!("tray host: {e}"),
            }
        } else if !want {
            self.cx.tray = None;
        }
    }

    fn shutdown(&mut self) {
        core::close_finder();
        core::close_apps();
        if let Some(mut e) = self.ear.take() {
            let _ = e.kill();
        }
        terminal::set(false);
        win_e::release();
        if let Some(mut d) = self.desktop.take() {
            self.leaving = d.stop();
        }
        self.close_panels();
        self.card = None;
        self.search = None;
        self.library = None;
        self.overview = None;
        self.corners.clear();
        self.unregister_keys();
        self.rest_eyes();
        self.frames = None;
        self.bands.clear();
        wall::restore(&self.cx.cfg.wallpaper);
        self.bars.clear();
        self.dock.close(&mut self.cx);
        self.cx.tray = None;
        self.hand_back();
        self.save();
        if self.leaving.is_some() || self.pods.is_some() {
            // Files dropped on the desktop may still be on their way there, and Windows can need a few seconds to
            // use AirPods for calls again.
            core::retire(self.cx.core);
            if let Some(p) = self.pods.take() {
                // Whoever comes next would only take it again.
                p.stop(!self.relaunch && !(self.ending && autostart::enabled()));
            }
            if let Some(t) = self.leaving.take() {
                let _ = t.join();
            }
        }
        crate::log!("stopped");
    }

    fn save(&mut self) {
        self.cx.timers.cancel(Tick::SaveSettings);
        if let Err(e) = self.cx.cfg.save(&self.settings_file) {
            crate::log!("saving settings: {e}");
        }
        if !self.quit {
            crate::apps::reload();
        }
    }

    /// Have our own apps stand in for Windows', as far as that is wanted.
    fn choose_apps(&mut self) {
        let cfg = &self.cx.cfg;
        if self.cx.apps.stand_in(|id| crate::apps::stands_in(cfg, id)) && self.edges_known {
            self.dock.setup(&mut self.cx);
        }
        let cfg = &self.cx.cfg;
        let all = [
            ("settings", hotkeys::SETTINGS),
            ("activity", hotkeys::ACTIVITY),
            ("screenshot", hotkeys::PICTURE),
            ("qwen", hotkeys::ASSISTANT),
            ("qwen", hotkeys::DICTATE),
        ];
        // Windows' own dictation, and Copilot, stay until there is something to put in their place.
        use crate::logic::parts::{EARS, ENGINE, MINDS};
        let has = crate::ai::store::has;
        let able = |k: u32| match k {
            hotkeys::DICTATE => has(&EARS),
            hotkeys::ASSISTANT => has(&ENGINE) && MINDS.iter().any(|m| has(&m.part)),
            _ => true,
        };
        let wanted = all.iter().filter(|k| cfg.keys && crate::apps::stands_in(cfg, k.0) && able(k.1)).map(|k| k.1).sum();
        if wanted != self.wanted {
            (self.wanted, self.hotkeys) = (wanted, None);
            self.hotkeys = hotkeys::Keys::start(id(self.cx.core), wanted);
        }
    }

    /// Let the Clock ring and the Calendar remind if something is due, and find out when to do so next.
    fn plan_alarm(&mut self) {
        use crate::apps::{calendar, clock};
        let now = clock::moment();
        let mut next: Option<i64> = None;
        let all = [("clock", clock::load().next(now).map(|n| n.0)), ("calendar", calendar::load().next_alert(now))];
        for (app, at) in all {
            match at {
                Some(t) if t <= now.utc => {
                    crate::apps::show(app, "ring");
                    // It tells us what comes next once it has dealt with this.
                    next = Some(next.map_or(now.utc + 20_000, |n| n.min(now.utc + 20_000)));
                }
                Some(t) => next = Some(next.map_or(t, |n| n.min(t))),
                None => {}
            }
        }
        match next {
            // Looked at now and then in between, because the clock may have been set.
            Some(t) => self.cx.after(Tick::Alarm, ((t - now.utc) as f64 / 1000.0 + 0.05).min(600.0)),
            None => self.cx.timers.cancel(Tick::Alarm),
        }
    }

    // ---- State ----

    fn setup_all(&mut self) {
        self.setup_bars();
        self.dock.setup(&mut self.cx);
        self.cx.after(Tick::Clock, 0.0);
        self.cx.after(Tick::Watch, 0.1);
    }

    fn setup_bars(&mut self) {
        let cx = &mut self.cx;
        let want: Vec<Monitor> = if !cx.cfg.bar.enabled {
            vec![]
        } else {
            cx.monitors.iter().filter(|m| m.primary || cx.cfg.bar.all_monitors).cloned().collect()
        };
        // Work-area changes are caused by the bars themselves, so they do not count as a different display.
        let same = self.bars.len() == want.len()
            && self
                .bars
                .iter()
                .zip(&want)
                .all(|(b, m)| b.monitor.rect == m.rect && b.monitor.scale == m.scale && b.monitor.handle == m.handle);
        if same {
            for b in &mut self.bars {
                b.theme_changed();
                b.relayout(cx);
            }
            return;
        }
        for b in self.bars.drain(..) {
            cx.back.forget(b.tag());
        }
        self.bars = want.iter().enumerate().filter_map(|(i, m)| Bar::new(cx, m, i as u32)).collect();
        // A maximised window needs somewhere for a bar to go, menu bar or not.
        let band = cx.cfg.windows.headroom();
        let bare = cx.monitors.iter().filter(|m| band > 0.0 && !want.iter().any(|w| w.handle == m.handle));
        self.bands = bare.filter_map(|m| AppBar::new(appbar::Edge::Top, m.rect, (band * m.scale).round() as i32).ok()).collect();
        // New ones do not know of a game that has been there before them.
        self.check_fullscreen();
    }

    /// Tell the thread that draws title strips which windows there are, and how things look.
    fn sync_frames(&mut self) {
        let cx = &self.cx;
        if !cx.cfg.windows.frames {
            self.frames = None;
            return;
        }
        let f = self.frames.get_or_insert_with(|| Frames::start(cx.gpu.caption(), cx.work.tx.clone(), id(cx.core)));
        // Our own windows say what they are about right below.
        let title = |w: &desk::Win| if is_ours(hw(w.hwnd)) { String::new() } else { w.title.clone() };
        f.want(Wanted {
            on: true,
            wins: cx.desk.wins.iter().filter(|w| w.key != apps::SETTINGS).map(|w| (w.hwnd, title(w))).collect(),
            active: cx.desk.active,
            dark: cx.dark,
            calm: status::wants_less_motion(),
            round: windows_rounds(cx.gpu.software),
            titles: cx.cfg.windows.titles,
            bars: !cx.cfg.windows.right,
            alive: cx.desk.alive,
            areas: monitors().iter().map(|m| m.work).collect(),
        });
    }

    /// Tell the thread that looks after the desktop where icons may go, and how they should look.
    fn sync_desktop(&mut self) {
        let cx = &self.cx;
        if !cx.cfg.desktop.icons || !sys_desktop::icons_wanted() || status::screen_reader() {
            if let Some(mut d) = self.desktop.take() {
                self.leaving = d.stop();
            }
            return;
        }
        let band = cx.cfg.windows.headroom();
        let area = |m: &Monitor| {
            let bar = self.bars.iter().any(|b| b.monitor.handle == m.handle);
            let top = m.rect.t + if bar { (HEIGHT * m.scale).round() as i32 } else { 1 };
            // Windows may be kept clear of the menu bar by the height of a bar. Icons need not be.
            let free = (m.work.t - (band * m.scale).round() as i32).max(top);
            Area { sheet: irect(m.rect.l, top, m.rect.r, m.rect.b - 1), icons: irect(m.work.l, free, m.work.r, m.work.b), k: m.scale }
        };
        let w = crate::ui::desktop::Wanted {
            areas: monitors().iter().map(area).collect(),
            icon: cx.cfg.desktop.size,
            accent: cx.accent,
            no_bin: cx.cfg.dock.enabled && cx.cfg.dock.show_trash,
            skins: if cx.cfg.desktop.make_room { cx.desk.skins.clone() } else { vec![] },
            composed: cx.gpu.dcomp.is_some(),
        };
        if w.areas.is_empty() {
            return;
        }
        if self.desktop.is_none() {
            self.guard();
            self.desktop = Some(Desktop::start(self.cx.gpu.caption(), self.cx.work.tx.clone(), id(self.cx.core)));
        }
        if let Some(d) = &mut self.desktop {
            d.want(w);
        }
    }

    fn relayout_bars(&mut self) {
        for b in &mut self.bars {
            b.relayout(&mut self.cx);
        }
    }

    /// Status that both the menu bar and Control Center show has changed.
    fn status_changed(&mut self) {
        self.relayout_bars();
        if let Some(c) = &mut self.control {
            c.refresh(&self.cx);
        }
    }

    fn close_panels(&mut self) {
        self.menu.close(&mut self.cx);
        self.control = None;
        self.calendar = None;
        self.airpods = None;
        self.previews = None;
        self.peek = None;
        self.peeking = None;
    }

    // ---- Shortcuts and hot corners ----

    fn register_keys(&mut self) {
        self.unregister_keys();
        let s = &self.cx.cfg.shortcuts;
        for (i, k) in [s.search, s.overview, s.library, s.control_center, s.next_window, s.assistant, s.dictation].into_iter().enumerate() {
            if !k.is_off() {
                let r = unsafe { RegisterHotKey(Some(self.cx.core), KEY_BASE + i as i32, HOT_KEY_MODIFIERS(k.mods) | MOD_NOREPEAT, k.key) };
                if r.is_err() {
                    crate::log!("shortcut {} is taken by another program", k.label());
                }
            }
        }
    }

    fn unregister_keys(&mut self) {
        for i in 0..7 {
            unsafe {
                let _ = UnregisterHotKey(Some(self.cx.core), KEY_BASE + i);
            }
        }
        self.claim_space(false);
    }

    /// Space previews a file, but only while Explorer's file list has the keyboard.
    fn claim_space(&mut self, on: bool) {
        if on != self.space_key {
            unsafe {
                if on {
                    if RegisterHotKey(Some(self.cx.core), KEY_SPACE, MOD_NOREPEAT, VK_SPACE.0 as u32).is_err() {
                        return;
                    }
                } else {
                    let _ = UnregisterHotKey(Some(self.cx.core), KEY_SPACE);
                }
            }
            self.space_key = on;
        }
    }

    fn check_space(&mut self) {
        let on = self.cx.cfg.peek && explorer::files_have_focus(unsafe { GetForegroundWindow() });
        self.claim_space(on);
    }

    fn setup_corners(&mut self) {
        self.corners.clear();
        let m = self.cx.primary();
        for (i, a) in self.cx.cfg.corners.into_iter().enumerate() {
            if a == CornerAction::None {
                continue;
            }
            let n = 3;
            let x = if i % 2 == 0 { m.rect.l } else { m.rect.r - n };
            let y = if i < 2 { m.rect.t } else { m.rect.b - n };
            if let Ok(mut w) = Window::new(&self.cx.gpu, Kind::Sensor, "Corner", irect(x, y, x + n, y + n), 1.0) {
                w.show();
                w.raise();
                self.corners.push((w, a));
            }
        }
    }

    fn corner_action(&mut self, a: CornerAction) {
        let anchor = self.bars.first().map_or(IRect::default(), Bar::anchor_control);
        match a {
            CornerAction::None => {}
            CornerAction::Overview => self.cx.cmd(Cmd::Overview),
            CornerAction::Library => self.cx.cmd(Cmd::Library),
            CornerAction::Search => self.cx.cmd(Cmd::Search),
            CornerAction::ControlCenter => self.cx.cmd(Cmd::Control(anchor)),
            CornerAction::ShowDesktop => self.cx.cmd(Cmd::ShowDesktop),
            CornerAction::Lock => self.cx.cmd(Cmd::Lock),
            CornerAction::DisplaySleep => self.cx.cmd(Cmd::DisplaySleep),
        }
    }

    // ---- Wallpaper ----

    /// Render a built-in wallpaper for the main display and set it, remembering the user's own.
    fn use_wallpaper(&mut self, id: &str) {
        let Some(t) = wallpaper::theme(id) else { return };
        let own = &mut self.cx.cfg.wallpaper.own;
        if match wall::is_built_in() {
            Some(ours) => !ours,
            None => own.is_none(),
        } {
            *own = Some(wall::remember());
        }
        self.cx.cfg.wallpaper.theme = id.to_string();
        self.wall_set = self.cx.now;
        // Saved now, not soon: from here on this is the only record of what was there.
        self.save();
        let dir = wall::built_in_dir();
        let m = self.cx.primary();
        let (w, h) = (m.rect.w() as u32, m.rect.h() as u32);
        let path = dir.join(format!("{id}-{}-{w}x{h}.png", if self.cx.dark { "dark" } else { "light" }));
        let px = if path.exists() {
            None
        } else {
            wallpaper::render(&self.cx.gpu, t, self.cx.dark, w, h).and_then(|x| x.read(&self.cx.gpu)).ok()
        };
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            if let Some(px) = px {
                let _ = std::fs::create_dir_all(&dir);
                // Write beside it first, so a half-written picture is never mistaken for a finished one.
                let tmp = path.with_extension("part");
                let ok = image::wic_factory().and_then(|wic| image::save_png(&wic, &tmp, w, h, &px));
                if ok.is_err() || std::fs::rename(&tmp, &path).is_err() {
                    crate::log!("could not write wallpaper: {ok:?}");
                    return;
                }
            }
            wall::show_built_in(&path);
        });
    }

    /// The desktop background changed. If the user picked something else in Windows, let it stand.
    fn wallpaper_changed(&mut self) {
        let w = &mut self.cx.cfg.wallpaper;
        if !w.theme.is_empty() && self.cx.now - self.wall_set > 4.0 && wall::is_built_in() == Some(false) {
            *w = Default::default();
            self.applied.wallpaper = Default::default();
            self.cx.save_soon();
        }
    }

    // ---- Peek ----

    fn start_peek(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        let Some(path) = explorer::selected(fg) else { return };
        if self.peek.as_ref().is_some_and(|p| p.path == path) || self.peeking.as_ref().is_some_and(|p| p.0 == path) {
            return;
        }
        let gen = self.peeking.as_ref().map_or(1, |p| p.1 + 1);
        let (w, h) = Peek::limit(&self.cx);
        self.peeking = Some((path.clone(), gen));
        self.cx.work.send(Job::Preview { gen, path, w, h });
    }

    // ---- Applying settings ----

    /// Compare with what is in effect and rebuild only what an edit touched.
    fn apply_settings(&mut self) {
        let (new, old) = (self.cx.cfg.clone(), std::mem::replace(&mut self.applied, self.cx.cfg.clone()));
        if new == old {
            return;
        }
        self.cx.save_soon();
        self.cx.gpu.set_font(new.font);
        let was_dark = self.cx.dark;
        let theme = self.cx.read_theme();
        if new.dock.icons != old.dock.icons || self.cx.dark != was_dark {
            self.cx.apps.drop_icons();
        }
        if new.hide_taskbar != old.hide_taskbar {
            if new.hide_taskbar {
                self.take_over();
            } else {
                self.hand_back();
            }
        }
        self.start_tray();
        self.sync_ear();
        if new.airpods != old.airpods {
            self.sync_pods();
            self.status_changed();
        }
        if new.bar != old.bar || new.font != old.font {
            self.setup_bars();
        }
        if new.dock != old.dock || new.glass.live != old.glass.live {
            self.dock.setup(&mut self.cx);
            self.cx.after(Tick::Watch, 0.0);
        }
        if theme || new.glass != old.glass || new.font != old.font || new.accent != old.accent {
            self.theme_changed();
        }
        if new.finder != old.finder {
            self.claim_win_e();
        }
        if new.shortcuts != old.shortcuts {
            self.register_keys();
        }
        if new.corners != old.corners {
            self.setup_corners();
        }
        if new.windows != old.windows {
            // The bars also keep room for title strips, so they have to ask for a different amount.
            self.bars.clear();
            self.setup_bars();
            self.sync_frames();
            self.cx.after(Tick::Edges, 1.0);
        }
        if new.originals != old.originals || new.keys != old.keys {
            self.choose_apps();
        }
        if new.terminal != old.terminal {
            terminal::set(new.terminal);
        }
        if (&new.desktop, &new.dock, &new.bar, &new.windows, &new.accent) != (&old.desktop, &old.dock, &old.bar, &old.windows, &old.accent)
        {
            // Once the edges of the screen have settled.
            self.cx.after(Tick::Desktop, 0.6);
        }
        self.check_space();
        self.applied = self.cx.cfg.clone();
    }

    /// Any click on the dock or bar dismisses what is open, as it would anywhere else.
    fn clicked_elsewhere(&mut self, h: isize) {
        let on_bar = self.bars.iter().any(|b| b.owns(h));
        if self.menu.is_open() && !self.menu.owns(h) && !on_bar {
            self.menu.close(&mut self.cx);
        }
        if self.control.as_ref().is_some_and(|c| !c.owns(h)) {
            self.control = None;
            self.closed_by_click = self.cx.now;
        }
        if self.calendar.as_ref().is_some_and(|c| !c.owns(h)) {
            self.calendar = None;
            self.closed_by_click = self.cx.now;
        }
        if self.airpods.as_ref().is_some_and(|c| !c.owns(h)) {
            self.airpods = None;
            self.closed_by_click = self.cx.now;
        }
    }

    fn refresh_windows(&mut self) {
        self.check_shell();
        let Ctx { desk, apps, work, buttons, .. } = &mut self.cx;
        let skins = std::mem::take(&mut desk.skins);
        let seen = desk.refresh(apps, work);
        let pushed = desk.skins != skins;
        buttons.retain(|h| unsafe { IsWindow(Some(hw(h))).as_bool() });
        let fg = unsafe { id(GetForegroundWindow()) };
        let active = desk.set_active(fg);
        // On the desktop there is no active window, but its icons can still be peeked at.
        let front = hw(if desk.active != 0 { desk.active } else { fg });
        self.hooks.follow(front, desk.all());
        if seen == desk::Seen::Windows || active {
            self.dock.sync(&mut self.cx);
            if self.dock.outgrown() {
                self.dock.setup(&mut self.cx);
            }
            self.dock.redraw();
            self.relayout_bars();
        } else if seen == desk::Seen::Titles && self.bars.first().is_some_and(|b| b.outdated(&self.cx)) {
            // Opening a document can bring other menus along with the new title.
            self.relayout_bars();
        }
        self.sync_frames();
        if pushed {
            // They come one after the other, and Windows does not say when another one has.
            self.cx.after(Tick::Widgets, 1.5);
        }
        // "Show desktop icons" can be switched at any time, and Windows does not always say so.
        let icons = self.cx.cfg.desktop.icons && sys_desktop::icons_wanted();
        if self.edges_known && (pushed || icons != self.desktop.is_some()) && !self.cx.timers.pending(Tick::Desktop) {
            self.cx.after(Tick::Desktop, 0.2);
        }
        self.check_fullscreen();
        self.update_live(false);
        self.check_space();
        let fg = unsafe { GetForegroundWindow() };
        if self.peek.is_some() && !explorer::is_explorer(fg) && class_name(fg) != "WapplesDesktop" {
            self.peek = None;
        }
    }

    /// Step aside on every display that a game, a film or a presentation has to itself, also while another
    /// display is in use. What is on no display is in no picture or recording of it either.
    fn check_fullscreen(&mut self) {
        // A wallpaper that moves can have the keyboard too, as a part of the desktop's window.
        let front = unsafe { id(GetAncestor(GetForegroundWindow(), GA_ROOT)) };
        let was = std::mem::take(&mut self.full);
        for m in &self.cx.monitors {
            let before = was.iter().find(|f| f.0 == m.handle).map_or(0, |f| f.1);
            // One that is not in use any more has to be what there is to see.
            let by = if fills(front, m) { Some(front) } else { Some(before).filter(|h| fills(*h, m) && is_seen(*h, m)) };
            self.full.extend(by.map(|h| (m.handle, h)));
        }
        let full = |m: &Monitor| self.full.iter().any(|f| f.0 == m.handle);
        self.dock.suspend(full(&self.cx.primary()));
        for b in &mut self.bars {
            let on = full(&b.monitor);
            b.suspend(on);
        }
        // Nobody says what becomes of a window that is not in use.
        if self.full.iter().any(|f| f.1 != front) && !self.cx.timers.pending(Tick::Overlap) {
            self.cx.after(Tick::Overlap, 2.0);
        }
    }

    /// Have the glass follow what is behind it, wherever something there can move. `moved` when a window
    /// has just come to rest after moving.
    fn update_live(&mut self, moved: bool) {
        if self.locked {
            return;
        }
        let mut again = self.dock.mind(&self.cx, moved);
        for b in &mut self.bars {
            again |= b.mind(&self.cx);
        }
        if again && !self.cx.timers.pending(Tick::Watch) {
            self.cx.after(Tick::Watch, 1.0);
        }
    }

    /// The background may have changed without a window doing so.
    fn look_again(&mut self) {
        self.dock.look(self.cx.now);
        for b in &mut self.bars {
            b.look(self.cx.now);
        }
        self.cx.after(Tick::Watch, 0.0);
    }

    /// Glass that had to fall back on another way of watching tries the best one again now and then. Programs
    /// that record the screen may not see the glass until then.
    pub(super) fn mind_glass(&mut self) {
        const PAUSES: [f64; 7] = [4.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0];
        if self.cx.live.away() && !self.glass_asked && !self.cx.timers.pending(Tick::Glass) {
            self.cx.after(Tick::Glass, PAUSES[self.glass_tries.min(PAUSES.len() - 1)]);
            self.glass_tries += 1;
        }
    }

    /// Nobody is there to see any glass.
    fn rest_eyes(&mut self) {
        self.dock.rest();
        self.bars.iter_mut().for_each(Bar::rest);
    }

    fn theme_changed(&mut self) {
        self.dock.redraw();
        for b in &mut self.bars {
            b.theme_changed();
        }
        self.sync_frames();
        if let Some(f) = &self.frames {
            f.font(self.cx.gpu.caption());
        }
        if let Some(d) = &self.desktop {
            d.font(self.cx.gpu.caption());
            self.cx.after(Tick::Desktop, 0.1);
        }
        self.status_changed();
    }

    // ---- Main loop ----

    fn frame(&mut self, dt: f32) -> bool {
        let cx = &mut self.cx;
        let mut busy = self.dock.frame(cx, dt);
        for b in &mut self.bars {
            b.menu_changed(self.menu.owner);
            b.frame(cx);
        }
        busy |= self.menu.frame(cx, dt);
        if let Some(c) = &mut self.control {
            busy |= c.frame(cx, dt);
        }
        if let Some(c) = &mut self.calendar {
            busy |= c.frame(cx, dt);
        }
        if let Some(c) = &mut self.airpods {
            busy |= c.frame(cx, dt);
        }
        if let Some(c) = &mut self.card {
            busy |= c.frame(cx, dt);
            if c.finished() {
                self.card = None;
                cx.timers.cancel(Tick::Card);
                cx.after(Tick::Trim, 1.0);
            }
        }
        if let Some(c) = &mut self.previews {
            busy |= c.frame(cx, dt);
        }
        if let Some(c) = &mut self.peek {
            busy |= c.frame(cx, dt);
        }
        if let Some(c) = &mut self.search {
            busy |= c.frame(cx, dt);
            if c.closing {
                self.search = None;
                cx.apps.evict_files();
                cx.timers.cancel(Tick::CaretBlink);
                cx.after(Tick::Trim, 1.0);
            }
        }
        if let Some(c) = &mut self.overview {
            busy |= c.frame(cx, dt);
            if c.finished() {
                self.overview = None;
                cx.after(Tick::Trim, 1.0);
            }
        }
        if let Some(c) = &mut self.library {
            busy |= c.frame(cx, dt);
            if c.closing {
                self.close_library();
            }
        }
        busy
    }

    fn close_library(&mut self) {
        if let Some(l) = self.library.take() {
            // Hundreds of icons are only worth holding while they are on show.
            self.cx.apps.evict(l.icon_px());
            self.cx.timers.cancel(Tick::CaretBlink);
            self.cx.after(Tick::Trim, 1.0);
        }
    }

    fn idle(&self) -> bool {
        self.search.is_none() && self.library.is_none() && self.overview.is_none() && !self.menu.is_open()
    }

    pub fn run(mut self) {
        let mut pacer = Pacer::new();
        let mut stats = Stats::default();
        let mut last = now();
        while !self.quit {
            trouble::turn(false);
            unsafe {
                let mut msg = MSG::default();
                // However much comes in, everything else has its turn as well.
                for _ in 0..1000 {
                    if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        break;
                    }
                    if msg.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            self.cx.now = now();
            while let Some((h, ev)) = event::pop() {
                self.event(h, ev);
                self.run_cmds();
            }
            for t in self.cx.timers.due(self.cx.now) {
                self.timer(t);
                self.run_cmds();
            }
            let t = now();
            // Clamp the step so a stall does not turn into a visible jump.
            let dt = (t - last).clamp(0.0, 0.05) as f32;
            last = t;
            let busy = !self.locked && self.frame(dt);
            if busy {
                stats.add(now() - t, dt);
            } else {
                stats.flush();
            }
            self.run_cmds();
            if crate::gfx::surface::LOST.load(std::sync::atomic::Ordering::Relaxed) {
                // Starting afresh is simpler and surer than rebuilding every GPU resource in place.
                crate::log!("the graphics device was reset; restarting");
                self.relaunch = true;
                self.quit = true;
            }
            if self.quit {
                break;
            }
            if busy {
                pacer.wait();
            } else {
                let ms = self.cx.timers.next().map_or(INFINITE, |t| ((t - now()).max(0.0) * 1000.0).ceil().min(3.6e6) as u32);
                trouble::turn(true);
                unsafe { MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
                last = now() - 0.008;
            }
        }
        self.shutdown();
        if self.relaunch {
            if let Ok(e) = std::env::current_exe() {
                let _ = std::process::Command::new(e).args(["--after", &std::process::id().to_string()]).spawn();
            }
        }
    }
}

/// Frame timing, logged after each burst of animation when `WAPPLES_VERBOSE` is set.
#[derive(Default)]
struct Stats {
    n: u32,
    cpu: f64,
    worst: f64,
    span: f64,
}

impl Stats {
    fn add(&mut self, cpu: f64, dt: f32) {
        self.n += 1;
        self.cpu += cpu;
        self.worst = self.worst.max(cpu);
        self.span += dt as f64;
    }
    fn flush(&mut self) {
        if self.n > 5 && std::env::var_os("WAPPLES_VERBOSE").is_some() {
            crate::log!(
                "{} frames, {:.0} fps, {:.2} ms each, worst {:.2} ms",
                self.n,
                self.n as f64 / self.span.max(0.001),
                self.cpu * 1000.0 / self.n as f64,
                self.worst * 1000.0
            );
        }
        *self = Stats::default();
    }
}

/// Waits for the compositor's next frame while something is animating.
struct Pacer {
    last: f64,
}

impl Pacer {
    fn new() -> Pacer {
        Pacer { last: 0.0 }
    }

    fn wait(&mut self) {
        let t = now();
        unsafe {
            let _ = DwmFlush();
        }
        // Without a compositor to pace us, hold to about 60 frames a second.
        if now() - t < 0.0005 {
            let left = self.last + 1.0 / 60.0 - now();
            if left > 0.0 {
                std::thread::sleep(std::time::Duration::from_secs_f64(left));
            }
        }
        self.last = now();
    }
}

/// Something sensible for a machine with no taskbar pins to import.
fn default_pins() -> Vec<Pin> {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let pf = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let mut v = vec![Pin { name: "Finder".into(), path: shell::explorer_path(), ..Default::default() }];
    for (n, p) in [
        ("Microsoft Edge", format!(r"{pf}\Microsoft\Edge\Application\msedge.exe")),
        ("Notepad", format!(r"{win}\System32\notepad.exe")),
        ("Command Prompt", format!(r"{win}\System32\cmd.exe")),
    ] {
        if std::path::Path::new(&p).exists() {
            v.push(Pin { name: n.into(), path: p, ..Default::default() });
        }
    }
    v
}

/// Run until quit. Returns the process exit code.
pub fn start(cfg: Settings) -> i32 {
    // Whatever happens, never leave the user without a taskbar.
    std::panic::set_hook(Box::new(|i| {
        crate::log!("fatal: {i}");
        taskbar::restore_if_needed(None);
    }));
    let core = match core::create() {
        Ok(h) => h,
        Err(e) => {
            crate::log!("core window: {e}");
            return 1;
        }
    };
    trouble::watch();
    match App::new(core, cfg) {
        Ok(a) => {
            a.run();
            0
        }
        Err(e) => {
            crate::log!("could not start: {e}");
            taskbar::restore_if_needed(None);
            1
        }
    }
}

/// Whether a window of another program has all of a display to itself.
fn fills(h: isize, m: &Monitor) -> bool {
    let w = hw(h);
    let real = h != 0
        && !matches!(class_name(w).as_str(), "Progman" | "WorkerW" | "WapplesSurface" | "Shell_TrayWnd" | "#32769")
        && unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() }
        && !is_cloaked(w);
    let title = style(w) & WS_CAPTION.0 == WS_CAPTION.0;
    real && crate::logic::arrange::fills(&window_rect(w), title, unsafe { IsZoomed(w).as_bool() }, &m.rect, &m.work)
}

/// Whether it is what there is to see there, for the most part.
fn is_seen(h: isize, m: &Monitor) -> bool {
    let at = |x: i32, y: i32| {
        let p = POINT { x: m.rect.l + m.rect.w() * x / 8, y: m.rect.t + m.rect.h() * y / 8 };
        unsafe { id(GetAncestor(WindowFromPoint(p), GA_ROOT)) == h }
    };
    [(4, 4), (1, 2), (7, 2), (1, 6), (7, 6)].iter().filter(|p| at(p.0, p.1)).count() >= 3
}
