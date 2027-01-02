//! Reacting to input, system notifications, worker replies and timers.

use super::*;
use crate::logic::pods::state as pods_state;
use crate::logic::taskbutton::Change;
use crate::ui::menu::{Item, MenuRequest, Place};

impl App {
    pub(super) fn replies(&mut self) {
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
                        self.dock.setup(cx);
                        cx.after(Tick::Watch, 0.0);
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
                Reply::JumpList { key, sections } => self.dock.jump_list(cx, &key, sections),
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
                    if let Some(p) = &self.pods {
                        p.sound();
                    }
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
                Reply::Tile { hwnd, at } => {
                    if !self.menu.is_open() {
                        cx.cmd(Cmd::Menu(MenuRequest { items: tile_menu(hwnd), anchor: at, place: Place::Below, owner: 5 }));
                    }
                }
                Reply::Do(v) => cx.cmds.extend(v),
                Reply::Pods(p) => {
                    cx.status.pods = *p;
                    if self.airpods.as_mut().is_some_and(|a| !a.refresh(cx)) {
                        self.airpods = None;
                    }
                    if let Some(c) = &mut self.card {
                        c.refresh(cx);
                    }
                    self.status_changed();
                }
                Reply::Card(c) => self.show_card(c),
                Reply::Focus => cx.after(Tick::WindowsChanged, 0.0),
                // Whoever it is for finds it with the next frame.
                Reply::LiveFrame => {
                    if self.dock.blind() {
                        cx.after(Tick::Watch, 0.0);
                    }
                    self.mind_glass();
                }
                Reply::LiveBack(good) => {
                    self.glass_asked = false;
                    if good {
                        cx.live.come_back();
                        self.look_again();
                    } else {
                        self.mind_glass();
                    }
                }
            }
        }
    }

    /// Say something about AirPods, unless somebody plays or watches something on the whole display, or has their
    /// panel open anyway.
    fn show_card(&mut self, c: pods_state::Card) {
        let cx = &mut self.cx;
        if self.card.as_mut().is_some_and(|k| k.news(cx, c)) || matches!(c, pods_state::Card::Gone(_)) {
            return;
        }
        let busy = self.locked || self.full.iter().any(|f| f.0 == cx.primary().handle);
        self.card = if busy || self.airpods.is_some() { None } else { Card::new(cx, c) };
    }

    pub(super) fn event(&mut self, h: isize, ev: Ev) {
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
            } else if self.airpods.as_ref().is_some_and(|c| c.owns(h)) {
                if self.airpods.as_mut().unwrap().event(&mut self.cx, &ev) {
                    self.airpods = None;
                }
            } else if let Some(c) = self.card.as_mut().filter(|c| c.owns(h)) {
                c.event(&mut self.cx, &ev);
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
            } else if matches!(ev, Ev::Move(..)) && self.corners.iter().any(|c| c.0.id() == h) && !self.cx.timers.pending(Tick::HotCorner) {
                self.cx.after(Tick::HotCorner, 0.14);
            }
            return;
        }
        match ev {
            Ev::Wake => self.replies(),
            Ev::Shell { code, hwnd } => {
                const REDRAW: u32 = 6;
                const FLASH: u32 = 0x8006;
                const LANGUAGE: u32 = 8;
                if code == LANGUAGE {
                    self.relayout_bars();
                }
                if code == FLASH {
                    if let Some(k) = self.cx.desk.find(hwnd).map(|w| w.key.clone()) {
                        self.dock.bounce(&self.cx, &k, 3);
                    }
                }
                // A new title is in no hurry, and there may be another right behind it.
                let (t, secs) = if code == REDRAW { (Tick::Titles, 0.25) } else { (Tick::WindowsChanged, 0.04) };
                if !self.cx.timers.pending(t) {
                    self.cx.after(t, secs);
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
                    5 => self.cx.cmd(Cmd::Assistant("toggle".into())),
                    6 => self.cx.cmd(Cmd::Assistant("dictate".into())),
                    _ => self.cx.cmd(Cmd::NextWindow),
                }
            }
            Ev::AppBar { which, code } => {
                const POSCHANGED: u32 = 1;
                const FULLSCREEN: u32 = 2;
                if code == POSCHANGED {
                    if self.dock.appbar_code() == Some(which) {
                        self.dock.reconsider_bar();
                    }
                    for b in self.bars.iter_mut().filter(|b| b.appbar_code() == Some(which)) {
                        b.reconsider();
                    }
                    self.bands.iter_mut().filter(|b| b.code() == which).for_each(AppBar::reconsider);
                    self.settle_edges();
                } else if code == FULLSCREEN {
                    self.check_fullscreen();
                }
            }
            Ev::Tray(m) => {
                // Programs often update their icon in bursts, and some never stop.
                let next = match self.cx.tray.as_mut().map_or(News::Nothing, |t| t.apply(&m)) {
                    News::Nothing => None,
                    News::Picture => Some((Tick::TrayPictures, 0.25)),
                    News::Icons => Some((Tick::TrayIcons, 0.06)),
                };
                if let Some((t, secs)) = next.filter(|n| !self.cx.timers.pending(n.0)) {
                    self.cx.after(t, secs);
                }
            }
            Ev::Button { hwnd, change } => {
                if let Change::Listed(on) = change {
                    self.cx.desk.list(hwnd, on);
                    self.cx.after(Tick::WindowsChanged, 0.05);
                } else if self.cx.buttons.apply(hwnd, change) {
                    self.dock.buttons_changed(&mut self.cx);
                }
            }
            Ev::TaskbarCreated => {
                // Explorer restarted: hide its new taskbar and claim our edges again.
                if self.cx.now - self.own_announce > 3.0 {
                    crate::log!("Explorer says it has a new taskbar");
                    self.cx.after(Tick::TaskbarRecheck, 0.5);
                }
            }
            Ev::DisplayChange => self.cx.after(Tick::DisplaySettled, 0.4),
            Ev::SettingChange(what) => self.setting_changed(&what),
            Ev::Power(why) => {
                if let Some(p) = self.pods.as_ref().filter(|_| why == PBT_APMRESUMEAUTOMATIC) {
                    p.order(pods_state::Order::Look);
                }
                // It may have slept until after an alarm.
                if self.cx.timers.pending(Tick::Alarm) {
                    self.cx.after(Tick::Alarm, 1.0);
                }
                let b = status::battery();
                if b != self.cx.status.battery {
                    let saver = b.saver != self.cx.status.battery.saver;
                    self.cx.status.battery = b;
                    if saver {
                        self.sync_pods();
                    }
                    self.status_changed();
                }
                // The clock may have slept through several minutes.
                self.cx.after(Tick::Clock, 0.0);
            }
            Ev::SessionLock(on) => {
                self.locked = on;
                self.sync_ear();
                self.sync_pods();
                if on {
                    self.rest_eyes();
                } else {
                    self.look_again();
                }
            }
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
            // Arrow keys and typing move Explorer's selection, and the preview goes with it.
            Ev::PassedKey => {
                if self.peek.is_some() {
                    self.cx.after(Tick::Peek, 0.06);
                }
            }
            Ev::Ipc(c) => match c {
                c if c == ipc::PRESSED + hotkeys::SETTINGS => self.cx.cmd(Cmd::Settings("general")),
                c if c == ipc::PRESSED + hotkeys::ACTIVITY => crate::apps::show("activity", ""),
                c if c == ipc::PRESSED + hotkeys::PICTURE => crate::apps::show("screenshot", "part"),
                c if c == ipc::PRESSED + hotkeys::DICTATE => self.cx.cmd(Cmd::Assistant("dictate".into())),
                c if c == ipc::PRESSED + hotkeys::ASSISTANT => self.cx.cmd(Cmd::Assistant("toggle".into())),
                ipc::SETTINGS => self.cx.cmd(Cmd::Settings("general")),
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
            Ev::Request(ipc::PATCH, p) => {
                if self.cx.cfg.follow(&p) {
                    self.cx.cmd(Cmd::Apply);
                }
            }
            Ev::Request(ipc::WALLPAPER, what) => self.cx.cmd(Cmd::SetWallpaper(what)),
            Ev::Request(ipc::ALARMS, _) => self.plan_alarm(),
            Ev::Request(ipc::PARTS, _) => {
                self.choose_apps();
                self.sync_ear();
            }
            Ev::Request(ipc::PODS, what) => {
                if let (Some(p), Ok(o)) = (&self.pods, serde_json::from_str(&what)) {
                    p.order(o);
                }
            }
            Ev::Request(ipc::RESET, _) => self.cx.cmd(Cmd::ResetSettings),
            Ev::Request(ipc::LAUNCH, aumid) => {
                let cx = &mut self.cx;
                let Some(k) = cx.apps.register_id(&aumid) else { return shell::open_app(&aumid) };
                let there = !cx.desk.of(&k).is_empty();
                cx.cmd(if there { Cmd::ActivateApp(k) } else { Cmd::Launch(k) });
            }
            Ev::Request(ipc::ARRANGE, what) => {
                let (h, to) = what.split_once(' ').unwrap_or_default();
                let to = match to {
                    "left" => Region::Left,
                    "right" => Region::Right,
                    "center" => Region::Center,
                    _ => Region::Fill,
                };
                if let Ok(h) = h.parse() {
                    self.cx.cmd(Cmd::Arrange(h, to));
                }
            }
            Ev::Request(ipc::QUIT, _) => self.cx.cmd(Cmd::Quit),
            Ev::Request(ipc::PIN, aumid) => {
                let cx = &mut self.cx;
                let Some(k) = cx.apps.register_id(&aumid) else { return };
                let pins = cx.cfg.dock.pins.clone().unwrap_or_default();
                if !pins.iter().any(|p| cx.apps.register_pin(p) == k) {
                    cx.cmd(Cmd::Pin(k));
                }
            }
            Ev::Close => self.quit = true,
            Ev::EndSession => (self.quit, self.ending) = (true, true),
            _ => {}
        }
    }

    pub(super) fn win_event(&mut self, event: u32, hwnd: isize) {
        match event {
            // From Explorer's taskbar only.
            EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_REORDER => {
                if event == EVENT_OBJECT_SHOW && self.cx.cfg.hide_taskbar && taskbar::all_trays().iter().any(|t| id(*t) == hwnd) {
                    taskbar::rehide();
                }
                if let Some(t) = &self.cx.tray {
                    t.stay_first();
                    // Explorer may not be done yet.
                    self.cx.after(Tick::TrayFirst, 0.25);
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                self.cx.after(Tick::WindowsChanged, 0.0);
            }
            EVENT_OBJECT_FOCUS => self.check_space(),
            EVENT_OBJECT_LOCATIONCHANGE => {
                // Widgets may move all the time, and the one being used is what somebody is looking at.
                let wait = if hwnd == self.cx.desk.active { 0.15 } else { 0.3 };
                if self.cx.desk.moved(hwnd) && self.cx.timers.at(Tick::Overlap).is_none_or(|t| t > self.cx.now + wait) {
                    self.cx.after(Tick::Overlap, wait);
                }
            }
            // This is how a wallpaper that moves gets behind the icons.
            EVENT_OBJECT_PARENTCHANGE => self.cx.after(Tick::Widgets, 0.4),
            _ => {
                if !self.cx.timers.pending(Tick::WindowsChanged) {
                    self.cx.after(Tick::WindowsChanged, 0.05);
                }
            }
        }
    }

    pub(super) fn setting_changed(&mut self, what: &str) {
        let wallpaper = what == format!("#{}", SPI_SETDESKWALLPAPER.0) || what.eq_ignore_ascii_case("Policy") || what.contains("Wallpaper");
        if matches!(what, "ImmersiveColorSet" | "Accent" | "WindowsThemeElement") && self.cx.read_theme() {
            self.theme_changed();
            // Built-in wallpapers have a version for each mode.
            let t = self.cx.cfg.wallpaper.theme.clone();
            self.use_wallpaper(&t);
        }
        if matches!(what, "ShellState" | "SHELLSTATE" | "") || what == format!("#{}", SPI_SETSCREENREADER.0) {
            // "Show desktop icons" may have been switched on or off.
            self.cx.after(Tick::Desktop, 0.3);
            self.claim_win_e();
            self.choose_apps();
        }
        if what == "intl" {
            self.relayout_bars();
        }
        if wallpaper {
            self.wallpaper_changed();
        }
        if wallpaper || what == "ImmersiveColorSet" {
            self.cx.after(Tick::Backdrop, 0.6);
            self.look_again();
        }
    }

    pub(super) fn timer(&mut self, t: Tick) {
        let cx = &mut self.cx;
        match t {
            Tick::WindowsChanged | Tick::Titles | Tick::Widgets => self.refresh_windows(),
            Tick::Clock => {
                let st = clock::local();
                cx.after(Tick::Clock, clock::until_next(&st, cx.cfg.bar.seconds));
                if st.wSecond == 0 {
                    // Not everything says when it comes or goes.
                    cx.after(Tick::WindowsChanged, 0.0);
                }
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
                // Programs with widgets have an icon here, and it is the only sign of theirs to go by.
                cx.after(Tick::Widgets, 1.5);
                self.relayout_bars();
            }
            Tick::TrayPictures => self.bars.iter_mut().for_each(|b| b.repaint_tray(cx)),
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
            Tick::Card => {
                if let Some(c) = &mut self.card {
                    c.timer(cx);
                }
            }
            Tick::Alarm => self.plan_alarm(),
            Tick::Trim => {
                if self.idle() {
                    self.cx.gpu.trim();
                }
            }
            Tick::SubmenuOpen => self.menu.timer(cx),
            Tick::SaveSettings => self.save(),
            Tick::IndexApps => cx.work.send(Job::IndexApps),
            Tick::Backdrop => cx.reload_backdrops(),
            Tick::Watch => self.update_live(false),
            Tick::Desktop => self.sync_desktop(),
            Tick::Overlap => {
                self.check_fullscreen();
                self.update_live(true);
            }
            Tick::TaskbarRecheck => {
                let Some(tray) = taskbar::explorer_tray() else {
                    // Gone, or not there yet. Look often at first; it usually takes a few seconds.
                    if self.shell_tray != 0 {
                        crate::log!("Explorer is not running");
                        self.shell_tray = 0;
                        self.shell_gone = cx.now;
                    }
                    cx.after(Tick::TaskbarRecheck, if cx.now - self.shell_gone < 90.0 { 1.0 } else { 15.0 });
                    return;
                };
                if self.shell_tray != id(tray) {
                    crate::log!("taking over from a new taskbar");
                    self.shell_tray = id(tray);
                    // Whatever glass was missing may be back along with it.
                    self.glass_tries = 0;
                    if cx.live.away() {
                        cx.after(Tick::Glass, 3.0);
                    }
                    // The new Explorer starts without anybody's icons, and does not always ask for them.
                    if cx.tray.is_some() {
                        self.own_announce = cx.now;
                        TrayHost::announce();
                        taskband::announce();
                    }
                }
                if cx.cfg.hide_taskbar {
                    if cx.cfg.restore.taskbar_state.is_none() {
                        self.take_over();
                    } else {
                        self.put_away();
                    }
                    if let Some(t) = &self.cx.tray {
                        t.stay_first();
                    }
                } else {
                    self.hand_back();
                }
                if let Some(d) = &self.desktop {
                    d.look();
                }
                self.dock.register_bar();
                self.bars.iter_mut().for_each(Bar::register);
                self.bands.iter_mut().for_each(AppBar::register);
                self.cx.after(Tick::Edges, 1.0);
                self.refresh_windows();
            }
            Tick::Glass => {
                if cx.live.away() && !std::mem::replace(&mut self.glass_asked, true) {
                    cx.live.try_again();
                }
            }
            Tick::TrayFirst => {
                if let Some(t) = &cx.tray {
                    t.stay_first();
                }
            }
            Tick::TaskbarAgain => {
                // Explorer has its taskbar long before it is done with it. What it does in the meantime can
                // undo this, and does not always show.
                if cx.cfg.hide_taskbar && cx.cfg.restore.taskbar_state.is_some() {
                    if taskbar::seen() {
                        crate::log!("the taskbar has come back");
                        taskbar::hide();
                    }
                    self.settling += 1;
                    if self.settling < 6 {
                        cx.after(Tick::TaskbarAgain, self.settling as f64);
                    }
                }
            }
            Tick::Edges => {
                if self.shell_tray != 0 {
                    let again = self.bars.iter_mut().fold(self.dock.check_bar(), |l, b| b.check_edge() || l);
                    let again = self.bands.iter_mut().fold(again, |l, b| b.check() || l);
                    self.settle_edges();
                    if again {
                        self.cx.after(Tick::Edges, 1.5);
                    }
                    self.edges_known = true;
                    self.sync_desktop();
                    self.sync_frames();
                }
            }
            Tick::DisplaySettled => {
                cx.monitors = monitors();
                cx.live.start_over();
                if !cx.monitors.is_empty() {
                    self.setup_all();
                    self.setup_corners();
                    self.cx.after(Tick::Edges, 1.0);
                    self.cx.reload_backdrops();
                    let t = self.cx.cfg.wallpaper.theme.clone();
                    self.use_wallpaper(&t);
                }
            }
            // These belong to the Finder.
            Tick::FilesReload | Tick::FilesFind | Tick::FilesRename | Tick::Again => {}
        }
    }
}

/// What resting on a window's green button offers.
fn tile_menu(h: isize) -> Vec<Item> {
    let to = |n: &str, r: Region| Item::new(n, Cmd::Arrange(h, r));
    let mut v = vec![
        Item::header("Move & Resize"),
        to("Left Half", Region::Left),
        to("Right Half", Region::Right),
        to("Top Half", Region::Top),
        to("Bottom Half", Region::Bottom),
        Item::sub(
            "Quarters",
            vec![
                to("Top Left", Region::TopLeft),
                to("Top Right", Region::TopRight),
                to("Bottom Left", Region::BottomLeft),
                to("Bottom Right", Region::BottomRight),
            ],
        ),
        Item::separator(),
        Item::header("Fill & Arrange"),
        to("Fill", Region::Fill),
        to("Center", Region::Center),
    ];
    if os_build() >= 22000 {
        v.extend([Item::separator(), Item::new("Snap Layouts…", Cmd::SnapLayouts(h))]);
    }
    v
}
