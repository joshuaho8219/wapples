//! The application: owns every component, routes events, and carries out commands.

use crate::ctx::*;
use crate::event::{self, Ev, Tick, Timers};
use crate::geom::*;
use crate::gfx::Gpu;
use crate::settings::*;
use crate::sys::core::EventHooks;
use crate::sys::tray::TrayHost;
use crate::sys::win::*;
use crate::sys::work::{Job, Reply, Workers};
use crate::sys::*;
use crate::ui::bar::Bar;
use crate::ui::calendar::Calendar;
use crate::ui::control::Control;
use crate::ui::dock::Dock;
use crate::ui::menu::Menu;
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

pub struct App {
    cx: Ctx,
    dock: Dock,
    bars: Vec<Bar>,
    menu: Menu,
    control: Option<Control>,
    calendar: Option<Calendar>,
    hooks: EventHooks,
    quit: bool,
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
        let mut app = App { cx, dock: Dock::default(), bars: vec![], menu: Menu::default(), control: None, calendar: None, hooks: EventHooks::new(core), quit: false, own_announce: -10.0, locked: false, closed_by_click: -1.0, settings_file: settings_path() };
        app.read_theme();
        app.take_over();
        app.start_tray();
        app.refresh_windows();
        if app.cx.cfg.dock.pins.is_none() {
            app.cx.work.send(Job::ImportPins);
        }
        app.cx.work.send(Job::TrashInfo);
        app.setup_all();
        app.cx.after(Tick::IndexApps, 1.5);
        Ok(app)
    }

    // ---- Taking over from the taskbar, and handing back ----

    fn take_over(&mut self) {
        if self.cx.cfg.hide_taskbar {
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
            self.hooks.follow(hw(self.cx.desk.active));
        }
        if changed || active {
            self.dock.sync(&mut self.cx);
            self.dock.redraw();
            self.relayout_bars();
        }
        self.check_fullscreen();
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

    fn replies(&mut self) {
        while let Some(r) = self.cx.work.poll() {
            let cx = &mut self.cx;
            match r {
                Reply::Apps(v) => {
                    cx.apps.set_installed(v);
                    self.dock.sync(cx);
                    self.relayout_bars();
                }
                Reply::Pins(mut v) => {
                    if cx.cfg.dock.pins.is_none() {
                        if v.is_empty() {
                            v = default_pins();
                        }
                        cx.cfg.dock.pins = Some(v);
                        cx.save_soon();
                        self.dock.setup(cx);
                    }
                }
                Reply::Icon { key, tiles } => {
                    let gpu = cx.gpu.clone();
                    cx.apps.loaded(&gpu, &key, &tiles);
                    self.dock.redraw();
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
                Reply::Preview { .. } | Reply::Files { .. } | Reply::LiveFrame => {}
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
            } else if self.calendar.as_ref().is_some_and(|c| c.owns(h)) && self.calendar.as_mut().unwrap().event(&mut self.cx, &ev) {
                self.calendar = None;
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
            Ev::OutsideClick(..) => self.close_panels(),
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
            EVENT_OBJECT_LOCATIONCHANGE if hwnd == self.cx.desk.active => {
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
            Tick::SubmenuOpen => self.menu.timer(cx),
            Tick::SaveSettings => self.save(),
            Tick::IndexApps => cx.work.send(Job::IndexApps),
            Tick::Backdrop => cx.reload_backdrops(),
            Tick::Overlap => self.check_fullscreen(),
            Tick::TaskbarRecheck => {
                if cx.cfg.hide_taskbar {
                    taskbar::hide();
                    self.hooks.watch_taskbar();
                    if let Some(t) = &cx.tray {
                        t.stay_first();
                    }
                }
                self.dock.setup(&mut self.cx);
            }
            Tick::DisplaySettled => {
                cx.monitors = monitors();
                if !cx.monitors.is_empty() {
                    self.setup_all();
                    self.cx.reload_backdrops();
                }
            }
            _ => {}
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
            shell::open(&a.path, None, None);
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
                let (exe, aumid) = if path.to_lowercase().ends_with(".lnk") { shell::read_shortcut(&path).unwrap_or_default() } else { (path.clone(), String::new()) };
                let name = std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let pin = Pin { name, path: if exe.is_empty() { path } else { exe }, aumid };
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
                self.menu.open(cx, rq);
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
                let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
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
                self.save();
            }
            Cmd::Apply => {
                self.read_theme();
                self.cx.gpu.set_font(self.cx.cfg.font);
                self.setup_all();
                self.cx.save_soon();
            }
            Cmd::Quit => self.quit = true,
            _ => {}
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
        busy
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
    let mut v = vec![Pin { name: "File Explorer".into(), path: format!(r"{win}\explorer.exe"), aumid: String::new() }];
    for (n, p) in [("Microsoft Edge", format!(r"{pf}\Microsoft\Edge\Application\msedge.exe")), ("Notepad", format!(r"{win}\System32\notepad.exe")), ("Command Prompt", format!(r"{win}\System32\cmd.exe"))] {
        if std::path::Path::new(&p).exists() {
            v.push(Pin { name: n.into(), path: p, aumid: String::new() });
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
