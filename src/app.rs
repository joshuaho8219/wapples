//! The application: owns every component, routes events, and carries out commands.

use crate::ctx::*;
use crate::event::{self, Ev, Tick, Timers};
use crate::geom::*;
use crate::gfx::{image, live::Live, wallpaper, Gpu};
use crate::settings::*;
use crate::sys::core::EventHooks;
use crate::sys::tray::TrayHost;
use crate::sys::win::*;
use crate::sys::work::{Job, Reply, Workers};
use crate::sys::*;
use crate::ui::bar::Bar;
use crate::ui::beads::Beads;
use crate::ui::calendar::Calendar;
use crate::ui::control::Control;
use crate::ui::dock::{covered, Dock};
use crate::ui::library::Library;
use crate::ui::menu::Menu;
use crate::ui::overview::Overview;
use crate::ui::peek::Peek;
use crate::ui::prefs::Prefs;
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
}

const KEY_BASE: i32 = 100;
const KEY_SPACE: i32 = 120;

pub struct App {
    cx: Ctx,
    dock: Dock,
    bars: Vec<Bar>,
    menu: Menu,
    control: Option<Control>,
    calendar: Option<Calendar>,
    search: Option<Search>,
    library: Option<Library>,
    overview: Option<Overview>,
    previews: Option<Previews>,
    peek: Option<Peek>,
    /// File being loaded for Peek, and the request number expected back.
    peeking: Option<(String, u32)>,
    prefs: Option<Prefs>,
    beads: Beads,
    corners: Vec<(Window, CornerAction)>,
    /// Settings as last applied, to work out what an edit actually changed.
    applied: Settings,
    space_key: bool,
    live: Option<Live>,
    /// Set after a failure, so an unsupported system is not asked again and again.
    live_failed: bool,
    hooks: EventHooks,
    quit: bool,
    relaunch: bool,
    /// "TaskbarCreated" broadcasts to ignore because we sent them.
    own_announce: f64,
    locked: bool,
    /// When a panel was last dismissed by a press, so the same press does not reopen it.
    closed_by_click: f64,
    settings_file: std::path::PathBuf,
}

impl App {
    pub fn new(core: HWND, cfg: Settings) -> Result<App> {
        crate::ui::window::register();
        appbar::register(core);
        let gpu = Gpu::new(cfg.font)?;
        crate::log!("started on {} ({}{})", status::os_name(), gpu.adapter, if gpu.software { ", software" } else { "" });
        let work = Workers::new(id(core));
        let mut cx = Ctx {
            gpu,
            cfg,
            core,
            now: now(),
            timers: Timers::default(),
            cmds: vec![],
            work,
            monitors: monitors(),
            apps: Default::default(),
            desk: Default::default(),
            status: Default::default(),
            back: Default::default(),
            tray: None,
            dark: false,
            accent: hex(0x3b82f6),
            calm: false,
        };
        if cx.monitors.is_empty() {
            return Err(Error::new(E_FAIL, "no display"));
        }
        cx.status.battery = status::battery();
        cx.status.audio = status::Audio::new(cx.work.tx.clone(), id(core)).ok();
        cx.status.volume = cx.status.audio.as_ref().and_then(|a| a.get());
        cx.status.network = status::network();
        status::watch_network(cx.work.tx.clone(), id(core));
        let mut app = App { cx, dock: Dock::default(), bars: vec![], menu: Menu::default(), control: None, calendar: None, search: None, library: None, overview: None, previews: None, peek: None, peeking: None, prefs: None, beads: Beads::default(), corners: vec![], applied: Settings::default(), space_key: false, live: None, live_failed: false, hooks: EventHooks::new(core), quit: false, relaunch: false, own_announce: -10.0, locked: false, closed_by_click: -1.0, settings_file: settings_path() };
        app.read_theme();
        app.take_over();
        app.start_tray();
        app.refresh_windows();
        if app.cx.cfg.dock.pins.is_none() {
            app.cx.work.send(Job::ImportPins);
        }
        app.cx.work.send(Job::TrashInfo);
        app.applied = app.cx.cfg.clone();
        app.setup_all();
        app.setup_corners();
        app.register_keys();
        app.beads.sync(&mut app.cx);
        app.cx.after(Tick::IndexApps, 1.5);
        app.cx.after(Tick::Trim, 6.0);
        if !app.cx.cfg.wallpaper.theme.is_empty() {
            let t = app.cx.cfg.wallpaper.theme.clone();
            app.use_wallpaper(&t);
        }
        if !app.cx.cfg.welcomed {
            app.cx.cfg.welcomed = true;
            app.cx.save_soon();
            app.cx.cmd(Cmd::Settings("Welcome"));
        }
        Ok(app)
    }

    // ---- Taking over from the taskbar, and handing back ----

    fn take_over(&mut self) {
        if self.cx.cfg.hide_taskbar {
            if taskbar::explorer_tray().is_none() {
                // Started before Explorer, as can happen at login. Reading its settings now would
                // record the wrong thing to restore later.
                self.cx.after(Tick::TaskbarRecheck, 1.0);
                return;
            }
            taskbar::remember(&mut self.cx.cfg.restore.taskbar_state);
            // Record how to undo this before doing it.
            self.save();
            taskbar::spawn_guardian();
            taskbar::hide();
            self.hooks.watch_taskbar();
        }
    }

    fn hand_back(&mut self) {
        let st = self.cx.cfg.restore.taskbar_state.take();
        if st.is_some() {
            taskbar::show(st);
            self.save();
        }
    }

    fn start_tray(&mut self) {
        let want = self.cx.cfg.hide_taskbar && self.cx.cfg.bar.enabled && self.cx.cfg.bar.tray_icons;
        if want && self.cx.tray.is_none() {
            match TrayHost::new(self.cx.core) {
                Ok(t) => {
                    self.cx.tray = Some(t);
                    self.own_announce = now();
                    TrayHost::announce();
                }
                Err(e) => crate::log!("tray host: {e}"),
            }
        } else if !want {
            self.cx.tray = None;
        }
    }

    fn shutdown(&mut self) {
        self.close_panels();
        self.search = None;
        self.library = None;
        self.overview = None;
        self.prefs = None;
        self.corners.clear();
        self.unregister_keys();
        self.stop_live();
        self.beads.clear();
        self.restore_wallpaper();
        self.bars.clear();
        self.dock.close(&mut self.cx);
        self.cx.tray = None;
        self.hand_back();
        self.save();
        crate::log!("stopped");
    }

    fn save(&mut self) {
        self.cx.timers.cancel(Tick::SaveSettings);
        if let Err(e) = self.cx.cfg.save(&self.settings_file) {
            crate::log!("saving settings: {e}");
        }
    }

    // ---- State ----

    fn read_theme(&mut self) -> bool {
        let c = &mut self.cx;
        let dark = match c.cfg.appearance {
            Appearance::Auto => status::system_dark(),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let accent = c.cfg.accent.or_else(status::system_accent).map_or(hex(0x3b82f6), hex);
        let calm = c.cfg.glass.reduce_motion || status::wants_less_motion();
        let changed = (dark, accent, calm) != (c.dark, c.accent, c.calm);
        if dark != c.dark {
            c.apps.drop_icons();
        }
        (c.dark, c.accent, c.calm) = (dark, accent, calm);
        changed
    }

    fn setup_all(&mut self) {
        self.setup_bars();
        self.stop_live();
        self.dock.setup(&mut self.cx);
        self.cx.after(Tick::Clock, 0.0);
    }

    fn setup_bars(&mut self) {
        let cx = &mut self.cx;
        let want: Vec<Monitor> = if !cx.cfg.bar.enabled { vec![] } else { cx.monitors.iter().filter(|m| m.primary || cx.cfg.bar.all_monitors).cloned().collect() };
        // Work-area changes are caused by the bars themselves, so they do not count as a different display.
        let same = self.bars.len() == want.len() && self.bars.iter().zip(&want).all(|(b, m)| b.monitor.rect == m.rect && b.monitor.scale == m.scale && b.monitor.handle == m.handle);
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
        self.previews = None;
        self.peek = None;
        self.peeking = None;
    }

    // ---- Shortcuts and hot corners ----

    fn register_keys(&mut self) {
        self.unregister_keys();
        let s = &self.cx.cfg.shortcuts;
        for (i, k) in [s.search, s.overview, s.library, s.control_center, s.next_window].into_iter().enumerate() {
            if !k.is_off() {
                let r = unsafe { RegisterHotKey(Some(self.cx.core), KEY_BASE + i as i32, HOT_KEY_MODIFIERS(k.mods) | MOD_NOREPEAT, k.key) };
                if r.is_err() {
                    crate::log!("shortcut {} is taken by another program", k.label());
                }
            }
        }
    }

    fn unregister_keys(&mut self) {
        for i in 0..5 {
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
        let dir = cache_dir().join("wallpapers");
        let current = wall::current_wallpaper();
        if !current.is_empty() && !std::path::Path::new(&current).starts_with(&dir) {
            self.cx.cfg.wallpaper.previous = Some(current);
        }
        self.cx.cfg.wallpaper.theme = id.to_string();
        self.cx.save_soon();
        let m = self.cx.primary();
        let (w, h) = (m.rect.w() as u32, m.rect.h() as u32);
        let path = dir.join(format!("{id}-{}-{w}x{h}.png", if self.cx.dark { "dark" } else { "light" }));
        let px = if path.exists() { None } else { wallpaper::render(&self.cx.gpu, t, self.cx.dark, w, h).and_then(|x| x.read(&self.cx.gpu)).ok() };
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
            wall::set_wallpaper(&path);
        });
    }

    /// Put the user's own wallpaper back, unless they have since picked another themselves.
    fn restore_wallpaper(&mut self) {
        let ours = std::path::Path::new(&wall::current_wallpaper()).starts_with(cache_dir().join("wallpapers"));
        if let Some(p) = self.cx.cfg.wallpaper.previous.clone().filter(|_| ours) {
            wall::set_wallpaper(std::path::Path::new(&p));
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
        let theme = self.read_theme();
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
        if new.bar != old.bar || new.font != old.font {
            self.setup_bars();
        }
        if new.dock != old.dock || new.glass.live != old.glass.live {
            self.stop_live();
            self.dock.setup(&mut self.cx);
            self.update_live();
        }
        if theme || new.glass != old.glass || new.font != old.font || new.accent != old.accent {
            self.theme_changed();
        }
        if new.shortcuts != old.shortcuts {
            self.register_keys();
        }
        if new.corners != old.corners {
            self.setup_corners();
        }
        if new.windows != old.windows {
            self.beads.sync(&mut self.cx);
        }
        self.check_space();
        self.applied = self.cx.cfg.clone();
        if let Some(p) = &mut self.prefs {
            p.refresh(&self.cx);
        }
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
    }

    fn refresh_windows(&mut self) {
        let Ctx { desk, apps, work, .. } = &mut self.cx;
        let changed = desk.refresh(apps, work);
        let fg = unsafe { id(GetForegroundWindow()) };
        let active = desk.set_active(fg);
        if active {
            // On the desktop there is no active window, but its icons can still be peeked at.
            self.hooks.follow(hw(if self.cx.desk.active != 0 { self.cx.desk.active } else { fg }));
        }
        if changed || active {
            self.dock.sync(&mut self.cx);
            if self.dock.outgrown() {
                self.stop_live();
                self.dock.setup(&mut self.cx);
            }
            self.dock.redraw();
            self.relayout_bars();
        }
        // Coming to the front lifts a window above its own beads even when nothing else changed.
        self.beads.sync(&mut self.cx);
        self.check_fullscreen();
        self.update_live();
        self.check_space();
        if self.peek.is_some() && !explorer::is_explorer(unsafe { GetForegroundWindow() }) {
            self.peek = None;
        }
    }

    /// Step aside while a game, video or presentation covers the whole screen.
    fn check_fullscreen(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        let r = window_rect(fg);
        let real = !fg.is_invalid() && !matches!(class_name(fg).as_str(), "Progman" | "WorkerW" | "WapplesSurface" | "Shell_TrayWnd") && unsafe { IsWindowVisible(fg).as_bool() } && style(fg) & WS_CAPTION.0 != WS_CAPTION.0 && !is_cloaked(fg);
        let full = |m: &Monitor| real && r.covers(&m.rect);
        self.dock.suspend(full(&self.cx.primary()));
        for b in &mut self.bars {
            let on = full(&b.monitor);
            b.suspend(on);
        }
    }

    /// Capture the strip behind the dock only while a window is actually under it.
    fn update_live(&mut self) {
        const EXCLUDE_FROM_CAPTURE_BUILD: u32 = 19041;
        let want = self.cx.cfg.glass.live == LiveGlass::Auto && !self.live_failed && !self.cx.status.battery.saver && os_build() >= EXCLUDE_FROM_CAPTURE_BUILD && self.dock.screen_rect().is_some_and(|r| covered(&self.cx, r));
        if !want {
            if self.live.is_some() && !self.cx.timers.pending(Tick::LiveStop) {
                self.cx.after(Tick::LiveStop, 0.8);
            }
            return;
        }
        self.cx.timers.cancel(Tick::LiveStop);
        if self.live.is_none() {
            let (tx, core) = (self.cx.work.tx.clone(), id(self.cx.core));
            let r = self.dock.go_live(&self.cx).map(|(p, dev)| Live::start(&self.cx.gpu, &dev, p, tx, core));
            match r {
                Some(Ok(l)) => self.live = Some(l),
                Some(Err(e)) => {
                    crate::log!("live glass is not available here, using the wallpaper: {e}");
                    self.live_failed = true;
                    self.dock.end_live();
                }
                None => {}
            }
        }
    }

    fn stop_live(&mut self) {
        // The thread writes into the dock's plate, so it goes first.
        self.live = None;
        self.dock.end_live();
    }

    fn replies(&mut self) {
        while let Some(r) = self.cx.work.poll() {
            let cx = &mut self.cx;
            match r {
                Reply::Apps(v) => {
                    cx.apps.set_installed(v);
                    self.dock.sync(cx);
                    if let Some(l) = &mut self.library {
                        l.filter(cx);
                    }
                    if let Some(x) = &mut self.search {
                        x.rank(cx);
                    }
                    self.relayout_bars();
                }
                Reply::Pins(mut v) => {
                    if cx.cfg.dock.pins.is_none() {
                        if v.is_empty() {
                            v = default_pins();
                        }
                        cx.cfg.dock.pins = Some(v);
                        cx.save_soon();
                        self.live = None;
                        self.dock.end_live();
                        self.dock.setup(cx);
                    }
                }
                Reply::Icon { key, tiles } => {
                    let gpu = cx.gpu.clone();
                    cx.apps.loaded(&gpu, &key, &tiles);
                    self.dock.redraw();
                    if let Some(x) = &mut self.search {
                        x.redraw();
                    }
                    if let Some(x) = &mut self.library {
                        x.redraw();
                    }
                    if let Some(x) = &mut self.overview {
                        x.redraw();
                    }
                }
                Reply::Name { key, name } => {
                    cx.apps.set_name(&key, name);
                    self.relayout_bars();
                }
                Reply::Trash(n) => {
                    if n != cx.status.trash_items {
                        cx.status.trash_items = n;
                        self.dock.redraw();
                    }
                }
                Reply::Wallpaper(v) => cx.back.arrived(v),
                Reply::Brightness(b) => {
                    // Ignore a late read-back while the slider is being dragged.
                    if cx.status.brightness.is_none() || b.is_none() {
                        cx.status.brightness = b;
                        self.status_changed();
                    }
                }
                Reply::Radios(r) => {
                    cx.status.radios = r;
                    self.status_changed();
                }
                Reply::Media(m) => {
                    if m != cx.status.media {
                        cx.status.media = m;
                        self.status_changed();
                    }
                }
                Reply::AudioChanged => {
                    let v = cx.status.audio.as_ref().and_then(|a| a.get());
                    if v != cx.status.volume {
                        cx.status.volume = v;
                        self.status_changed();
                    }
                }
                Reply::AudioDeviceChanged => {
                    if let Some(a) = &mut cx.status.audio {
                        a.rebind();
                    }
                    cx.status.volume = cx.status.audio.as_ref().and_then(|a| a.get());
                    self.status_changed();
                }
                Reply::NetworkChanged => {
                    cx.status.network = status::network();
                    self.status_changed();
                }
                Reply::Files { gen, hits } => {
                    if let Some(x) = &mut self.search {
                        x.got_files(cx, gen, hits);
                    }
                }
                Reply::Preview { gen, content } => {
                    if self.peeking.as_ref().is_some_and(|p| p.1 == gen) {
                        let path = self.peeking.as_ref().unwrap().0.clone();
                        let first = self.peek.take().is_none();
                        self.peek = Peek::new(cx, path, content, first);
                    }
                }
                Reply::LiveFrame => {
                    self.dock.live_frame(cx);
                    if let Some(l) = &self.live {
                        l.consumed();
                    }
                }
            }
        }
    }

    // ---- Events ----

    fn event(&mut self, h: isize, ev: Ev) {
        if h != id(self.cx.core) {
            if matches!(ev, Ev::Down(..)) {
                self.clicked_elsewhere(h);
            }
            if self.menu.owns(h) {
                self.menu.event(&mut self.cx, h, &ev);
            } else if self.dock.owns(h) {
                self.dock.event(&mut self.cx, h, &ev);
            } else if let Some(b) = self.bars.iter_mut().find(|b| b.owns(h)) {
                b.event(&mut self.cx, &ev, self.menu.owner);
            } else if self.control.as_ref().is_some_and(|c| c.owns(h)) {
                if self.control.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.control = None;
                }
            } else if self.calendar.as_ref().is_some_and(|c| c.owns(h)) {
                if self.calendar.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.calendar = None;
                }
            } else if self.previews.as_ref().is_some_and(|c| c.owns(h)) {
                if self.previews.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.previews = None;
                }
            } else if self.peek.as_ref().is_some_and(|c| c.owns(h)) {
                if self.peek.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.peek = None;
                    self.peeking = None;
                }
            } else if let Some(s) = self.search.as_mut().filter(|s| s.owns(h)) {
                s.event(&mut self.cx, &ev);
            } else if let Some(l) = self.library.as_mut().filter(|l| l.owns(h)) {
                // Opening a context menu over the Library is not leaving it.
                if !(matches!(ev, Ev::Active(false)) && self.menu.is_open()) {
                    l.event(&mut self.cx, &ev);
                }
            } else if let Some(o) = self.overview.as_mut().filter(|o| o.owns(h)) {
                o.event(&mut self.cx, h, &ev);
            } else if self.prefs.as_ref().is_some_and(|p| p.owns(h)) {
                if self.prefs.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.prefs = None;
                    self.cx.after(Tick::Trim, 1.0);
                }
            } else if matches!(ev, Ev::Move(..)) && self.corners.iter().any(|c| c.0.id() == h) && !self.cx.timers.pending(Tick::HotCorner) {
                self.cx.after(Tick::HotCorner, 0.14);
            }
            return;
        }
        match ev {
            Ev::Wake => self.replies(),
            Ev::Shell { code, hwnd } => {
                const FLASH: u32 = 0x8006;
                if code == FLASH {
                    if let Some(k) = self.cx.desk.find(hwnd).map(|w| w.key.clone()) {
                        self.dock.bounce(&self.cx, &k, 3);
                    }
                }
                if !self.cx.timers.pending(Tick::WindowsChanged) {
                    self.cx.after(Tick::WindowsChanged, 0.04);
                }
            }
            Ev::WinEvent { event, hwnd } => self.win_event(event, hwnd),
            Ev::Hotkey(KEY_SPACE) => {
                if self.peek.take().is_some() {
                    self.peeking = None;
                } else {
                    self.start_peek();
                }
            }
            Ev::Hotkey(i) => {
                let control = self.bars.first().map(Bar::anchor_control);
                match i - KEY_BASE {
                    0 => self.cx.cmd(Cmd::Search),
                    1 => self.cx.cmd(Cmd::Overview),
                    2 => self.cx.cmd(Cmd::Library),
                    3 => self.cx.cmds.extend(control.map(Cmd::Control)),
                    _ => self.cx.cmd(Cmd::NextWindow),
                }
            }
            Ev::AppBar { which, code, on } => {
                const POSCHANGED: u32 = 1;
                const FULLSCREEN: u32 = 2;
                if code == POSCHANGED {
                    if self.dock.appbar_code() == Some(which) {
                        self.dock.reapply_bar();
                    }
                    for b in self.bars.iter_mut().filter(|b| b.appbar_code() == Some(which)) {
                        b.reapply();
                    }
                } else if code == FULLSCREEN {
                    let _ = on;
                    self.check_fullscreen();
                }
            }
            Ev::Tray(m) => {
                if self.cx.tray.as_mut().is_some_and(|t| t.apply(&m)) && !self.cx.timers.pending(Tick::TrayIcons) {
                    // Programs often update their icon in bursts.
                    self.cx.after(Tick::TrayIcons, 0.06);
                }
            }
            Ev::TaskbarCreated => {
                // Explorer restarted: hide its new taskbar and claim our edges again.
                if self.cx.now - self.own_announce > 3.0 {
                    self.cx.after(Tick::TaskbarRecheck, 0.5);
                }
            }
            Ev::DisplayChange => self.cx.after(Tick::DisplaySettled, 0.4),
            Ev::SettingChange(what) => self.setting_changed(&what),
            Ev::Power(_) => {
                let b = status::battery();
                if b != self.cx.status.battery {
                    self.cx.status.battery = b;
                    self.status_changed();
                }
                // The clock may have slept through several minutes.
                self.cx.after(Tick::Clock, 0.0);
            }
            Ev::SessionLock(on) => self.locked = on,
            Ev::OutsideClick(..) => {
                // Clicking another file in Explorer moves the preview along instead of closing it.
                let fg = unsafe { GetForegroundWindow() };
                if self.peek.is_some() && !self.menu.is_open() && explorer::is_explorer(fg) {
                    self.cx.after(Tick::Peek, 0.12);
                } else {
                    self.close_panels();
                }
            }
            Ev::GrabbedKey(vk) => {
                if self.menu.is_open() {
                    self.menu.key(&mut self.cx, vk);
                } else {
                    self.close_panels();
                }
            }
            Ev::Ipc(c) => match c {
                ipc::SETTINGS => self.cx.cmd(Cmd::Settings("Glass")),
                ipc::QUIT => self.cx.cmd(Cmd::Quit),
                ipc::SEARCH => self.cx.cmd(Cmd::Search),
                ipc::LIBRARY => self.cx.cmd(Cmd::Library),
                ipc::OVERVIEW => self.cx.cmd(Cmd::Overview),
                ipc::CONTROL => {
                    if let Some(a) = self.bars.first().map(Bar::anchor_control) {
                        self.cx.cmd(Cmd::Control(a));
                    }
                }
                _ => {}
            },
            Ev::Close | Ev::EndSession => self.quit = true,
            _ => {}
        }
    }

    fn win_event(&mut self, event: u32, hwnd: isize) {
        match event {
            EVENT_OBJECT_SHOW => {
                if self.cx.cfg.hide_taskbar && taskbar::all_trays().iter().any(|t| id(*t) == hwnd) {
                    taskbar::rehide();
                    if let Some(t) = &self.cx.tray {
                        t.stay_first();
                    }
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                self.cx.after(Tick::WindowsChanged, 0.0);
            }
            EVENT_OBJECT_FOCUS | EVENT_OBJECT_SELECTION => {
                self.check_space();
                if self.peek.is_some() {
                    self.cx.after(Tick::Peek, 0.08);
                }
            }
            EVENT_OBJECT_LOCATIONCHANGE if hwnd == self.cx.desk.active => {
                self.beads.follow(&self.cx, hwnd);
                if !self.cx.timers.pending(Tick::Overlap) {
                    self.cx.after(Tick::Overlap, 0.15);
                }
            }
            EVENT_OBJECT_LOCATIONCHANGE => {}
            _ => {
                if !self.cx.timers.pending(Tick::WindowsChanged) {
                    self.cx.after(Tick::WindowsChanged, 0.05);
                }
            }
        }
    }

    fn setting_changed(&mut self, what: &str) {
        let wallpaper = what == format!("#{}", SPI_SETDESKWALLPAPER.0) || what.eq_ignore_ascii_case("Policy") || what.contains("Wallpaper");
        if matches!(what, "ImmersiveColorSet" | "Accent" | "WindowsThemeElement") && self.read_theme() {
            self.theme_changed();
            // Built-in wallpapers have a version for each mode.
            let t = self.cx.cfg.wallpaper.theme.clone();
            self.use_wallpaper(&t);
        }
        if what == "intl" {
            self.relayout_bars();
        }
        if wallpaper || what == "ImmersiveColorSet" {
            self.cx.after(Tick::Backdrop, 0.6);
        }
    }

    fn theme_changed(&mut self) {
        self.dock.redraw();
        for b in &mut self.bars {
            b.theme_changed();
        }
        if let Some(p) = &mut self.prefs {
            p.theme_changed();
        }
        self.beads.sync(&mut self.cx);
        self.status_changed();
    }

    fn timer(&mut self, t: Tick) {
        let cx = &mut self.cx;
        match t {
            Tick::WindowsChanged => self.refresh_windows(),
            Tick::Clock => {
                let st = clock::local();
                cx.after(Tick::Clock, clock::until_next(&st, cx.cfg.bar.seconds));
                self.relayout_bars();
                if let Some(c) = &mut self.calendar {
                    c.redraw();
                }
            }
            Tick::BarTip => {
                for b in &mut self.bars {
                    b.show_tip(cx);
                }
            }
            Tick::TrayIcons => {
                if let Some(t) = &mut cx.tray {
                    t.prune();
                }
                self.relayout_bars();
            }
            Tick::MediaPoll => {
                if self.control.is_some() {
                    cx.work.send(Job::Media(services::MediaCmd::Query));
                    cx.after(Tick::MediaPoll, 2.0);
                }
            }
            Tick::TrashPoll => cx.work.send(Job::TrashInfo),
            Tick::DockLabel => self.dock.timer_menu(cx),
            Tick::DockHide => self.dock.timer_hide(cx),
            Tick::PreviewOpen => self.dock.timer_preview(cx),
            Tick::PreviewClose => self.previews = None,
            Tick::Peek => {
                if self.peek.is_some() {
                    self.start_peek();
                }
            }
            Tick::Apply => self.apply_settings(),
            Tick::CaretBlink => {
                if let Some(x) = &mut self.search {
                    x.blink(cx);
                } else if let Some(x) = &mut self.library {
                    x.blink(cx);
                }
            }
            Tick::SearchFiles => {
                if let Some(x) = &self.search {
                    x.ask_files(cx);
                }
            }
            Tick::HotCorner => {
                let (x, y) = cursor();
                if let Some(a) = self.corners.iter().find(|c| c.0.rect.contains(x, y)).map(|c| c.1) {
                    self.corner_action(a);
                }
            }
            Tick::Trim => {
                if self.idle() {
                    self.cx.gpu.trim();
                }
            }
            Tick::SubmenuOpen => self.menu.timer(cx),
            Tick::SaveSettings => self.save(),
            Tick::IndexApps => cx.work.send(Job::IndexApps),
            Tick::Backdrop => cx.reload_backdrops(),
            Tick::LiveStop => self.stop_live(),
            Tick::Overlap => {
                self.check_fullscreen();
                self.update_live();
                self.beads.sync(&mut self.cx);
            }
            Tick::TaskbarRecheck => {
                if cx.cfg.hide_taskbar {
                    if cx.cfg.restore.taskbar_state.is_none() {
                        self.take_over();
                    } else {
                        taskbar::hide();
                        self.hooks.watch_taskbar();
                    }
                    if let Some(t) = &self.cx.tray {
                        t.stay_first();
                    }
                }
                self.dock.register_bar();
                self.bars.iter_mut().for_each(Bar::register);
                self.refresh_windows();
            }
            Tick::BeadsSync => self.beads.sync(cx),
            Tick::DisplaySettled => {
                cx.monitors = monitors();
                if !cx.monitors.is_empty() {
                    self.setup_all();
                    self.setup_corners();
                    self.cx.reload_backdrops();
                    let t = self.cx.cfg.wallpaper.theme.clone();
                    self.use_wallpaper(&t);
                }
            }
        }
    }

    // ---- Commands ----

    fn run_cmds(&mut self) {
        // Commands may queue further commands.
        for _ in 0..16 {
            let v = std::mem::take(&mut self.cx.cmds);
            if v.is_empty() {
                return;
            }
            for c in v {
                self.command(c);
            }
        }
    }

    fn launch(&mut self, key: &str) {
        let Some(a) = self.cx.apps.get(key) else { return };
        if key.starts_with("id:") {
            shell::open_app(&a.aumid);
        } else if !a.path.is_empty() {
            shell::open(&a.path, (!a.args.is_empty()).then_some(a.args.as_str()), None);
        }
    }

    fn command(&mut self, c: Cmd) {
        let cx = &mut self.cx;
        match c {
            Cmd::Launch(k) | Cmd::NewWindow(k) => self.launch(&k),
            Cmd::ActivateApp(k) => {
                let wins: Vec<(isize, bool)> = cx.desk.of(&k).iter().map(|w| (w.hwnd, w.minimized)).collect();
                let active = wins.iter().position(|w| w.0 == cx.desk.active);
                match active {
                    Some(_) if wins.len() > 1 => cx.cmd(Cmd::CycleApp(k, 1)),
                    Some(i) if cx.cfg.dock.click_minimizes => cx.cmd(Cmd::Minimize(wins[i].0)),
                    Some(_) => {}
                    None => {
                        if let Some(w) = wins.iter().find(|w| !w.1).or(wins.first()) {
                            activate(hw(w.0));
                        }
                    }
                }
            }
            Cmd::CycleApp(k, dir) => {
                // Handle order is stable, unlike front-to-back order, so repeated steps visit every window.
                let mut wins: Vec<isize> = cx.desk.of(&k).iter().map(|w| w.hwnd).collect();
                wins.sort_unstable();
                if !wins.is_empty() {
                    let i = wins.iter().position(|w| *w == cx.desk.active).map_or(0, |i| (i as i32 + dir).rem_euclid(wins.len() as i32) as usize);
                    activate(hw(wins[i]));
                }
            }
            Cmd::NextWindow => {
                if let Some(k) = cx.desk.active_win().map(|w| w.key.clone()) {
                    cx.cmd(Cmd::CycleApp(k, 1));
                }
            }
            Cmd::Activate(h) => activate(hw(h)),
            Cmd::Minimize(h) => unsafe {
                let _ = ShowWindowAsync(hw(h), SW_MINIMIZE);
            },
            Cmd::ZoomWindow(h) => unsafe {
                let how = if IsZoomed(hw(h)).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                let _ = ShowWindowAsync(hw(h), how);
            },
            Cmd::CloseWindow(h) => unsafe {
                let _ = PostMessageW(Some(hw(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Cmd::Arrange(h, r) => {
                let work = monitor_info(unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(hw(h), windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST) }).map(|m| m.work);
                if let Some(w) = work {
                    arrange(hw(h), r, w);
                }
            }
            Cmd::HideApp(k) => {
                for w in cx.desk.of(&k) {
                    unsafe {
                        let _ = ShowWindowAsync(hw(w.hwnd), SW_MINIMIZE);
                    }
                }
            }
            Cmd::HideOthers(k) => {
                for w in cx.desk.wins.iter().filter(|w| w.key != k && !w.minimized) {
                    unsafe {
                        let _ = ShowWindowAsync(hw(w.hwnd), SW_MINIMIZE);
                    }
                }
            }
            Cmd::QuitApp(k) => {
                for w in cx.desk.of(&k) {
                    unsafe {
                        let _ = PostMessageW(Some(hw(w.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            Cmd::Pin(k) => {
                if let Some(p) = cx.apps.pin_for(&k) {
                    cx.cfg.dock.pins.get_or_insert_default().push(p);
                    cx.save_soon();
                    self.dock.sync(cx);
                }
            }
            Cmd::PinPath(path, at) => {
                let s = if path.to_lowercase().ends_with(".lnk") { shell::read_shortcut(&path).unwrap_or_default() } else { shell::Shortcut { target: path.clone(), ..Default::default() } };
                let name = std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let pin = Pin { name, path: if s.target.is_empty() { path } else { s.target }, args: s.args, aumid: s.aumid };
                let pins = cx.cfg.dock.pins.get_or_insert_default();
                if !pins.iter().any(|p| p.path.eq_ignore_ascii_case(&pin.path) && p.aumid == pin.aumid) {
                    pins.insert(at.unwrap_or(pins.len()).min(pins.len()), pin);
                    cx.save_soon();
                    self.dock.sync(cx);
                }
            }
            Cmd::Unpin(k) => {
                if let Some(mut pins) = cx.cfg.dock.pins.take() {
                    pins.retain(|p| cx.apps.register_pin(p) != k);
                    cx.cfg.dock.pins = Some(pins);
                    cx.save_soon();
                    self.dock.sync(cx);
                }
            }
            Cmd::Open(t) => shell::open(&t, None, None),
            Cmd::OpenWith(k, files) => {
                if let Some(p) = k.strip_prefix("runas:") {
                    shell::open(p, None, Some("runas"));
                } else if let Some(a) = cx.apps.get(&k) {
                    let args = files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" ");
                    let target = if a.path.is_empty() { format!(r"shell:AppsFolder\{}", a.aumid) } else { a.path.clone() };
                    shell::open(&target, Some(&args), None);
                }
            }
            Cmd::Reveal(p) => shell::reveal(&p),
            Cmd::WebSearch(q) => shell::open(&cx.cfg.web_engine.url(&q), None, None),
            Cmd::TrashFiles(v) => {
                shell::move_to_trash(v);
                cx.after(Tick::TrashPoll, 1.5);
            }
            Cmd::EmptyTrash => {
                shell::empty_trash();
                cx.after(Tick::TrashPoll, 2.0);
            }
            Cmd::Menu(rq) => {
                self.control = None;
                self.calendar = None;
                self.previews = None;
                self.menu.open(cx, rq);
            }
            Cmd::Search => {
                let open = self.search.is_some();
                self.close_panels();
                self.library = None;
                self.search = if open { None } else { Search::new(&mut self.cx) };
            }
            Cmd::Library => {
                let open = self.library.is_some();
                self.close_panels();
                self.search = None;
                if open {
                    self.close_library();
                } else {
                    self.library = Library::new(&mut self.cx);
                }
            }
            Cmd::Overview => {
                self.close_panels();
                self.search = None;
                self.library = None;
                if self.overview.is_none() {
                    self.overview = Overview::new(&mut self.cx);
                    // The dock and menu bar stay usable on top of it.
                    self.dock.raise();
                    self.bars.iter().for_each(|b| b.window().raise());
                }
            }
            Cmd::Previews(k, a) => {
                if self.previews.as_ref().is_none_or(|p| p.key != k) && !self.menu.is_open() {
                    self.dock.hide_label();
                    self.previews = None;
                    self.previews = Previews::new(cx, &k, a);
                }
            }
            Cmd::ClosePreviews => self.previews = None,
            Cmd::Settings(page) => {
                self.close_panels();
                match &mut self.prefs {
                    Some(p) => {
                        p.goto(&self.cx, page);
                        p.front();
                    }
                    None => self.prefs = Prefs::new(&mut self.cx, page),
                }
            }
            Cmd::About => cx.cmd(Cmd::Settings("General")),
            Cmd::CloseSettings => self.prefs = None,
            Cmd::Edit(f, i) => {
                f(&mut cx.cfg, i);
                cx.cmd(Cmd::Apply);
            }
            Cmd::ResetSettings => {
                let keep = std::mem::take(&mut cx.cfg);
                cx.cfg.welcomed = true;
                cx.cfg.dock.pins = keep.dock.pins;
                cx.cfg.restore = keep.restore;
                cx.cfg.wallpaper = keep.wallpaper;
                cx.cmd(Cmd::Apply);
            }
            Cmd::SetWallpaper(id) => {
                if id.is_empty() {
                    self.restore_wallpaper();
                    self.cx.cfg.wallpaper = Default::default();
                    self.cx.save_soon();
                } else {
                    self.use_wallpaper(&id);
                }
                self.applied = self.cx.cfg.clone();
                if let Some(p) = &mut self.prefs {
                    p.refresh(&self.cx);
                }
            }
            Cmd::CloseMenu => self.menu.close(cx),
            Cmd::Control(a) => {
                let toggle = self.control.is_some() || cx.now - self.closed_by_click < 0.3;
                self.close_panels();
                if !toggle {
                    self.control = Control::new(&mut self.cx, a);
                }
            }
            Cmd::Calendar(a) => {
                let toggle = self.calendar.is_some() || cx.now - self.closed_by_click < 0.3;
                self.close_panels();
                if !toggle {
                    self.calendar = Calendar::new(&mut self.cx, a);
                }
            }
            Cmd::Keys(k) => send_chord(&k),
            Cmd::NativeMenu(h, i) => menus::choose(h, i),
            Cmd::SysCommand(h, code) => unsafe {
                let _ = PostMessageW(Some(hw(h)), WM_SYSCOMMAND, WPARAM(code as usize), LPARAM(0));
            },
            Cmd::Lock => unsafe {
                let _ = windows::Win32::System::Shutdown::LockWorkStation();
            },
            Cmd::Sleep => {
                std::thread::spawn(|| unsafe {
                    let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
                });
            }
            Cmd::DisplaySleep => unsafe {
                let _ = PostMessageW(Some(cx.core), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
            },
            Cmd::Restart => power::exit_windows(power::Exit::Restart),
            Cmd::ShutDown => power::exit_windows(power::Exit::ShutDown),
            Cmd::LogOut => power::exit_windows(power::Exit::LogOut),
            Cmd::ShowDesktop => send_chord(&[VK_LWIN, VK_D]),
            Cmd::ToggleDark => status::set_system_dark(!cx.dark),
            Cmd::SetVolume(v) => {
                if let Some(a) = &cx.status.audio {
                    a.set(v);
                    cx.status.volume = a.get();
                }
            }
            Cmd::ToggleMute => {
                if let Some(a) = &cx.status.audio {
                    a.toggle_mute();
                }
            }
            Cmd::ShowTaskbar(on) => {
                cx.cfg.hide_taskbar = !on;
                if on {
                    self.hand_back();
                } else {
                    self.take_over();
                }
                self.start_tray();
                self.applied = self.cx.cfg.clone();
                self.save();
            }
            // Sliders send many of these; one pass every few frames is plenty.
            Cmd::Apply => {
                if !cx.timers.pending(Tick::Apply) {
                    cx.after(Tick::Apply, 0.045);
                }
            }
            Cmd::Quit => self.quit = true,
        }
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
        if let Some(p) = &mut self.prefs {
            p.frame(cx);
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
        self.search.is_none() && self.library.is_none() && self.overview.is_none() && self.prefs.is_none() && !self.menu.is_open()
    }

    pub fn run(mut self) {
        let mut pacer = Pacer::new();
        let mut stats = Stats::default();
        let mut last = now();
        while !self.quit {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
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
            crate::log!("{} frames, {:.0} fps, {:.2} ms each, worst {:.2} ms", self.n, self.n as f64 / self.span.max(0.001), self.cpu * 1000.0 / self.n as f64, self.worst * 1000.0);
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

/// Move a window to part of the work area, allowing for its invisible resize borders.
fn arrange(h: HWND, r: Region, w: IRect) {
    let (hw2, hh) = (w.w() / 2, w.h() / 2);
    let t = match r {
        Region::Left => irect(w.l, w.t, w.l + hw2, w.b),
        Region::Right => irect(w.l + hw2, w.t, w.r, w.b),
        Region::Top => irect(w.l, w.t, w.r, w.t + hh),
        Region::Bottom => irect(w.l, w.t + hh, w.r, w.b),
        Region::TopLeft => irect(w.l, w.t, w.l + hw2, w.t + hh),
        Region::TopRight => irect(w.l + hw2, w.t, w.r, w.t + hh),
        Region::BottomLeft => irect(w.l, w.t + hh, w.l + hw2, w.b),
        Region::BottomRight => irect(w.l + hw2, w.t + hh, w.r, w.b),
        Region::Fill => w,
        Region::Center => {
            let c = frame_rect(h);
            let (cw, ch) = (c.w().min(w.w()), c.h().min(w.h()));
            let (x, y) = (w.l + (w.w() - cw) / 2, w.t + (w.h() - ch) / 2);
            irect(x, y, x + cw, y + ch)
        }
    };
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let (o, f) = (window_rect(h), frame_rect(h));
        let _ = SetWindowPos(h, None, t.l - (f.l - o.l), t.t - (f.t - o.t), t.w() + (f.l - o.l) + (o.r - f.r), t.h() + (f.t - o.t) + (o.b - f.b), SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

/// Something sensible for a machine with no taskbar pins to import.
fn default_pins() -> Vec<Pin> {
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let pf = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let mut v = vec![Pin { name: "File Explorer".into(), path: shell::explorer_path(), ..Default::default() }];
    for (n, p) in [("Microsoft Edge", format!(r"{pf}\Microsoft\Edge\Application\msedge.exe")), ("Notepad", format!(r"{win}\System32\notepad.exe")), ("Command Prompt", format!(r"{win}\System32\cmd.exe"))] {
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
        taskbar::restore_if_needed();
    }));
    let core = match core::create() {
        Ok(h) => h,
        Err(e) => {
            crate::log!("core window: {e}");
            return 1;
        }
    };
    match App::new(core, cfg) {
        Ok(a) => {
            a.run();
            0
        }
        Err(e) => {
            crate::log!("could not start: {e}");
            taskbar::restore_if_needed();
            1
        }
    }
}
