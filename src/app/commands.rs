//! Carrying out what the interface asks for.

use super::*;

impl App {
    pub(super) fn run_cmds(&mut self) {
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

    /// Whether an app is File Explorer, and the Finder stands in for it.
    fn is_finder(&self, key: &str) -> bool {
        self.finder_on() && key == apps::exe_key(&shell::explorer_path())
    }

    /// Folders open in the Finder. Not while a screen reader is running: it can read File Explorer, but
    /// could make nothing of a window that is only a picture.
    pub(super) fn finder_on(&self) -> bool {
        self.cx.cfg.finder && !status::screen_reader()
    }

    /// Open a file, a folder or an address. Folders go to the Finder, if it is in charge of them.
    fn open(&self, t: &str) {
        // What is on the disk is looked at by the Finder, or below.
        if !folder::is_path(t) && crate::apps::open(t) {
            return;
        }
        let shell_folder = t.starts_with("shell:") && !t.contains(r"AppsFolder\");
        let on_disk = folder::is_path(t) || t.starts_with("::");
        if self.finder_on() && shell_folder {
            crate::finder::show(t, false);
        } else if self.finder_on() && on_disk {
            crate::finder::open(t);
        } else if t.starts_with("::") {
            shell::open(&format!("shell:{t}"), None, None);
        } else {
            let t = t.to_string();
            std::thread::spawn(move || {
                if !crate::apps::open(&t) {
                    shell::open(&t, None, None);
                }
            });
        }
    }

    /// Preview a file chosen in one of our own windows.
    fn peek_at(&mut self, path: String, toggle: bool) {
        let open = self.peek.is_some();
        if toggle && open {
            (self.peek, self.peeking) = (None, None);
        } else if (toggle || open) && folder::is_path(&path) && self.peek.as_ref().is_none_or(|p| p.path != path) {
            let gen = self.peeking.as_ref().map_or(1, |p| p.1 + 1);
            let (w, h) = Peek::limit(&self.cx);
            self.peeking = Some((path.clone(), gen));
            self.cx.work.send(Job::Preview { gen, path, w, h });
        }
    }

    pub(super) fn launch(&mut self, key: &str) {
        if self.is_finder(key) {
            crate::finder::show("", false);
            return;
        }
        if let Some(o) = crate::logic::ours::by_key(key) {
            return crate::apps::show(o.id, "");
        }
        let Some(a) = self.cx.apps.get(key) else { return };
        if key.starts_with("id:") {
            shell::open_app(&a.aumid);
        } else if !a.path.is_empty() {
            shell::open(&a.path, (!a.args.is_empty()).then_some(a.args.as_str()), None);
        }
    }

    pub(super) fn command(&mut self, c: Cmd) {
        let finder = self.finder_on();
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
                    let i = wins
                        .iter()
                        .position(|w| *w == cx.desk.active)
                        .map_or(0, |i| (i as i32 + dir).rem_euclid(wins.len() as i32) as usize);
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
                let m = monitor_info(unsafe {
                    windows::Win32::Graphics::Gdi::MonitorFromWindow(hw(h), windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST)
                });
                if let Some(mut m) = m {
                    // Ours never have a bar on top, and need no room for one.
                    if is_ours(hw(h)) {
                        m.work = room_without(&m, cx.cfg.windows.headroom());
                    }
                    arrange(hw(h), r, m.work);
                }
            }
            Cmd::SnapLayouts(h) => {
                activate(hw(h));
                std::thread::spawn(|| {
                    // The flyout opens for whichever window has the focus by then.
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    send_chord(&[VK_LWIN, VK_Z]);
                });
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
                let s = if path.to_lowercase().ends_with(".lnk") {
                    shell::read_shortcut(&path).unwrap_or_default()
                } else {
                    shell::Shortcut { target: path.clone(), ..Default::default() }
                };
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
            Cmd::Open(t) => self.open(&t),
            Cmd::Peek(p, toggle) => self.peek_at(p, toggle),
            Cmd::OpenWith(k, files) => {
                if let Some(p) = k.strip_prefix("runas:") {
                    shell::open(p, None, Some("runas"));
                } else if let Some(o) = crate::logic::ours::by_key(&k) {
                    files.iter().take(if o.many { 20 } else { 1 }).for_each(|f| crate::apps::show(o.id, f));
                } else if let Some(a) = cx.apps.get(&k) {
                    let args = files.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(" ");
                    let target = if a.path.is_empty() { format!(r"shell:AppsFolder\{}", a.aumid) } else { a.path.clone() };
                    shell::open(&target, Some(&args), None);
                }
            }
            Cmd::Jump(key, e) => {
                if finder && e.file && std::path::Path::new(&e.target).is_dir() {
                    return crate::finder::show(&e.target, false);
                }
                // Recent files open with the app they are listed under, if it is a plain program.
                let plain = cx.apps.get(&key).is_some_and(|a| !a.path.is_empty() && !a.aumid.contains('!'));
                if e.file && plain {
                    cx.cmd(Cmd::OpenWith(key, vec![e.target]));
                } else {
                    let args = (!e.args.is_empty()).then_some(e.args.as_str());
                    shell::open_in(&e.target, args, None, (!e.dir.is_empty()).then_some(e.dir.as_str()));
                }
            }
            Cmd::Reveal(p) if finder => crate::finder::show(&p, true),
            Cmd::Reveal(p) => shell::reveal(&p),
            // Of the files here, only those on the desktop are ours to deal with.
            Cmd::File(c) => {
                if let Some(d) = &self.desktop {
                    d.run(c);
                }
            }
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
                    self.dock.hide_label(cx.calm);
                    self.previews = None;
                    self.previews = Previews::new(cx, &k, a);
                }
            }
            Cmd::ClosePreviews => self.previews = None,
            Cmd::Settings(page) => {
                self.close_panels();
                // It reads them from the file.
                if self.cx.timers.pending(Tick::SaveSettings) {
                    self.save();
                }
                crate::apps::show("settings", page);
            }
            Cmd::App(id) => crate::apps::show(id, ""),
            Cmd::Assistant(what) => crate::apps::show("qwen", &what),
            Cmd::About => cx.cmd(Cmd::Settings("wapples")),
            Cmd::DesktopSize(n) => {
                cx.cfg.desktop.size = n as f32;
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
                if let Some(p) = id.strip_prefix("file:") {
                    // The user's own from now on, so there is nothing else to go back to.
                    wall::show_picture(p);
                    self.cx.cfg.wallpaper = Default::default();
                    self.cx.save_soon();
                } else if id.is_empty() {
                    wall::restore(&self.cx.cfg.wallpaper);
                    self.cx.cfg.wallpaper = Default::default();
                    self.cx.save_soon();
                } else {
                    self.use_wallpaper(&id);
                }
                self.applied = self.cx.cfg.clone();
            }
            Cmd::CloseMenu => self.menu.close(cx),
            Cmd::Control(a) => {
                let toggle = self.control.is_some() || cx.now - self.closed_by_click < 0.3;
                self.close_panels();
                if !toggle {
                    self.control = Control::new(&mut self.cx, a);
                }
            }
            Cmd::Airpods(a) => {
                let toggle = self.airpods.is_some() || cx.now - self.closed_by_click < 0.3;
                self.close_panels();
                if !toggle {
                    self.card = None;
                    self.airpods = Panel::new(&mut self.cx, a);
                }
            }
            Cmd::Pods(o) => {
                if let Some(p) = &self.pods {
                    p.order(o);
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
            // These are for the apps.
            Cmd::Pick(..) | Cmd::Another(_) | Cmd::Shut | Cmd::Full(_) | Cmd::Choose(_) => {}
        }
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
        let _ = SetWindowPos(
            h,
            None,
            t.l - (f.l - o.l),
            t.t - (f.t - o.t),
            t.w() + (f.l - o.l) + (o.r - f.r),
            t.h() + (f.t - o.t) + (o.b - f.b),
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}
