//! Our own versions of the apps that come with Windows, each in a process of its own.
//!
//! Nothing can be done about how another program draws itself, so these take the place of those that
//! come with Windows and do the same work. A process of its own means that one that fails takes
//! nothing else with it, and that every byte goes back to Windows with its last window.

pub mod activity;
pub mod calculator;
pub mod calendar;
pub mod camera;
pub mod clock;
pub mod player;
pub mod preview;
pub mod qwen;
pub mod recorder;
pub mod screenshot;
pub mod settings;
pub mod stickies;
pub mod textedit;

use crate::ctx::*;
use crate::event::{self, Ev, Tick};
use crate::gfx::{image, Gpu};
use crate::logic::icons::{finished, Drawn};
use crate::logic::ours::{self, Ours};
use crate::settings::{config_dir, settings_path, IconStyle, Settings};
use crate::sys::win::*;
use crate::sys::work::Reply;
use crate::sys::{apps, core, dialogs, folder, services, shell, wall};
use crate::ui::kit::{App, Pane};
use crate::ui::menu::Menu;
use crate::ui::window;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What another process can ask for.
const OPEN: u32 = 1;
/// Settings that everything shares have changed.
pub const RELOAD: u32 = 2;
/// Write down what is in a window, or only what is selected there: a 1 or a 0 for that, the number of the window,
/// and the file to put it in, with a | in between.
pub const TELL: u32 = 3;

/// Open one of our apps, with a file or whatever else it takes.
pub fn show(id: &'static str, what: &str) {
    let what = what.to_string();
    // One that is busy must not hold up the dock.
    std::thread::spawn(move || {
        if !core::ask_app(id, OPEN, &what, true) {
            let run = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(["--app", id, &what]).spawn());
            if let Err(e) = run {
                crate::log!("could not start {id}: {e}");
            }
        }
    });
}

/// Whether one of ours stands in for the app of Windows' that it is like. Not while something reads
/// the screen aloud: it can make sense of Windows' own, but not of a window that is only a picture.
pub fn stands_in(cfg: &Settings, id: &str) -> bool {
    !cfg.originals.iter().any(|o| o == id) && !crate::sys::status::screen_reader()
}

/// Open a file or one of Windows' settings with our own app for it, if what would open it is one of
/// those that ours replace. Returns false if it is for something else to open.
pub fn open(t: &str) -> bool {
    use crate::logic::{files, panes};
    let cfg = Settings::load(&settings_path());
    let give = |id: &'static str| {
        let on = stands_in(&cfg, id);
        if on {
            show(id, t);
        }
        on
    };
    if t.starts_with("ms-settings:") || t.starts_with("ms-availablenetworks:") {
        return panes::by_link(t).is_some() && give("settings");
    }
    if t.eq_ignore_ascii_case("taskmgr.exe") {
        return give("activity");
    }
    if !folder::is_path(t) || !std::path::Path::new(t).is_file() {
        return false;
    }
    let ext = files::extension(t);
    let (app, exe) = (folder::opener_id(&ext), folder::opener_of(&ext));
    let key = |k: String| ours::instead_of(&k);
    let o = app.as_deref().and_then(|a| key(apps::id_key(a))).or_else(|| exe.as_deref().and_then(|e| key(apps::exe_key(e))));
    match o.map(|o| o.id) {
        Some("textedit") => give("textedit"),
        Some("preview") if preview::takes(t) => give("preview"),
        Some("player") if player::takes(t) => give("player"),
        // Until something else is chosen for these, Windows opens them in its browser.
        None if ext == ".pdf" && exe.is_some_and(|e| e.to_lowercase().ends_with(r"\msedge.exe")) => give("preview"),
        _ => false,
    }
}

/// Which of ours could open a file, whatever usually does.
pub fn able(t: &str) -> Vec<&'static Ours> {
    let all = [("preview", preview::takes(t)), ("player", player::takes(t)), ("textedit", is_text(t))];
    all.iter().filter(|a| a.1).filter_map(|a| ours::by_id(a.0)).collect()
}

/// It is called what files with nothing but text in them are called.
pub fn is_text(t: &str) -> bool {
    const TEXT: [&str; 26] = [
        "txt", "md", "log", "ini", "cfg", "conf", "csv", "tsv", "json", "xml", "yml", "yaml", "toml", "html", "htm", "css", "js", "ts",
        "py", "rs", "c", "h", "cpp", "sql", "bat", "ps1",
    ];
    TEXT.contains(&crate::logic::files::ending(t).as_str())
}

/// Put a text where another process of ours waits for it.
pub fn hand_over(path: &str, text: &str) {
    let tmp = format!("{path}.part");
    let done = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = done {
        crate::log!("nothing was handed over: {e}");
    }
}

/// Let those that are running know that the settings file has changed, and the Finder too.
pub fn reload() {
    std::thread::spawn(|| {
        core::ask_finder(crate::finder::RELOAD, "", false);
        for o in &ours::ALL {
            core::ask_app(o.id, RELOAD, "", false);
        }
    });
}

/// Hand a change of the settings to the process with the dock, or make it here if there is none. That one keeps them
/// all, and would undo what it has not heard of the next time it writes them down.
pub fn send(patch: &str) {
    if !core::ask_main(crate::app::ipc::PATCH, patch) {
        let p = settings_path();
        let mut s = Settings::load(&p);
        if s.follow(patch) {
            if let Err(e) = s.save(&p) {
                crate::log!("saving settings: {e}");
            }
            reload();
        }
    }
}

/// Change a setting.
pub fn change(f: impl FnOnce(&mut Settings)) {
    let old = Settings::load(&settings_path());
    let mut new = old.clone();
    f(&mut new);
    if let Some(p) = old.patch(&new) {
        std::thread::spawn(move || send(&p));
    }
}

fn make(o: &'static Ours, cx: &mut Ctx, what: &str) -> Option<Box<dyn App>> {
    Some(match o.id {
        "calculator" => Box::new(calculator::Calculator::new(cx)),
        "camera" => Box::new(camera::Booth::new(cx)),
        "recorder" => Box::new(recorder::Recorder::new(cx)),
        "screenshot" => match what.split(':').next() {
            Some("cover") => Box::new(screenshot::Cover::new(cx, what)?),
            Some("wait") => Box::new(screenshot::Wait::new(cx, what)?),
            Some("thumb") => Box::new(screenshot::Thumb::new(cx, what)?),
            _ => return None,
        },
        "player" => Box::new(player::Player::new(cx, what)),
        "preview" => Box::new(preview::Preview::new(cx, what)),
        "calendar" if what.starts_with("ring:") => Box::new(calendar::Reminder::new(cx, what)?),
        "calendar" => Box::new(calendar::Calendar::new(cx, what)),
        "clock" if what.starts_with("ring:") => Box::new(clock::Ring::new(cx, what)?),
        "clock" => Box::new(clock::Clock::new(cx, what)),
        "activity" => Box::new(activity::Activity::new(cx, what)),
        "qwen" if what == "dictate" => Box::new(qwen::Dictation::new(cx)?),
        "qwen" => Box::new(qwen::Qwen::new(cx, what)),
        "stickies" => Box::new(stickies::Sticky::new(cx, what)),
        "settings" => Box::new(settings::SystemSettings::new(cx, what)),
        "textedit" => Box::new(textedit::TextEdit::new(cx, what)),
        _ => return None,
    })
}

struct Host {
    cx: Ctx,
    o: &'static Ours,
    wins: Vec<Pane>,
    menu: Menu,
    last: f64,
    icons: (HICON, HICON),
    /// Dialogs to put up. They run loops of their own, so nothing may be borrowed while they do.
    asks: Vec<dialogs::Ask>,
    held: bool,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Entry point of the process.
pub fn main(args: &[String]) -> i32 {
    let Some(o) = args.get(1).and_then(|a| ours::by_id(a)) else {
        crate::log!("no app called {:?}", args.get(1));
        return 2;
    };
    let given = args.get(2).cloned().unwrap_or_default();
    let what = if o.many && !given.starts_with("text:") { folder::tidy(&given) } else { given };
    unsafe {
        // Two copies started at the same moment must not both become the app.
        let turn = CreateMutexW(None, false, &HSTRING::from(format!("Local\\Wapples.{}.Start", o.id))).inspect(|m| {
            WaitForSingleObject(*m, 5000);
        });
        if core::ask_app(o.id, OPEN, &what, true) {
            return 0;
        }
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(format!("Wapples.{}", o.id)));
        let core = match start(o) {
            Ok(h) => h,
            Err(e) => {
                crate::log!("{} could not start: {e}", o.id);
                return 1;
            }
        };
        event::push(id(core), Ev::Request(OPEN, what));
        if let Ok(m) = turn {
            let _ = ReleaseMutex(m);
        }
    }
    run();
    unsafe {
        // What was copied here can still be pasted afterwards.
        let _ = windows::Win32::System::Ole::OleFlushClipboard();
    }
    0
}

fn start(o: &'static Ours) -> Result<HWND> {
    let core = core::create_app(o.id)?;
    window::register();
    window::register_app(o.id);
    window::set_pump(pump);
    let cfg = Settings::load(&settings_path());
    crate::gfx::FILMS.store(o.id == "player", std::sync::atomic::Ordering::Relaxed);
    let gpu = Gpu::new(cfg.font)?;
    let mut cx = Ctx::new(gpu, cfg, core);
    cx.read_theme();
    let icon = |n: u32| image::to_hicon(&finished(Drawn::App(o.icon), n, IconStyle::Tiles, false)).unwrap_or_default();
    let host = Host { cx, o, wins: vec![], menu: Menu::default(), last: now(), icons: (icon(20), icon(48)), asks: vec![], held: false };
    HOST.with(|h| *h.borrow_mut() = Some(host));
    Ok(core)
}

/// One turn of the main loop from inside one of Windows' own.
fn pump() {
    HOST.with(|h| {
        if let Ok(mut h) = h.try_borrow_mut() {
            if let Some(h) = h.as_mut() {
                h.turn();
            }
        }
    });
}

fn run() {
    loop {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        let (busy, next, asks) = HOST.with(|h| {
            let mut h = h.borrow_mut();
            let h = h.as_mut().unwrap();
            (h.turn(), h.cx.timers.next(), std::mem::take(&mut h.asks))
        });
        if !asks.is_empty() {
            for a in asks {
                HOST.with(|h| h.borrow_mut().as_mut().unwrap().held = true);
                let paths = dialogs::ask(&a);
                HOST.with(|h| {
                    let mut h = h.borrow_mut();
                    let h = h.as_mut().unwrap();
                    h.held = false;
                    h.chosen(&a, paths.unwrap_or_default());
                });
            }
            continue;
        }
        if leave() {
            break;
        }
        if busy {
            let t = now();
            unsafe {
                let _ = DwmFlush();
            }
            if now() - t < 0.0005 {
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        } else {
            let ms = next.map_or(INFINITE, |t| ((t - now()).max(0.0) * 1000.0).ceil().min(3.6e6) as u32);
            unsafe { MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            HOST.with(|h| h.borrow_mut().as_mut().unwrap().last = now() - 0.008);
        }
    }
    // Let go of the graphics card in order, while COM is still there.
    HOST.with(|h| h.borrow_mut().take());
}

/// Whether to end the process now. Once this says so, nobody can send it anything more.
fn leave() -> bool {
    HOST.with(|h| {
        let mut h = h.borrow_mut();
        let h = h.as_mut().unwrap();
        if !h.wins.is_empty() || qwen::stays() {
            return false;
        }
        unsafe {
            // Take in whatever is being sent at this moment.
            let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
            if event::waiting() {
                return false;
            }
            let _ = DestroyWindow(h.cx.core);
        }
        true
    })
}

impl Host {
    /// The window being used, for commands that do not say which they are for.
    fn front(&mut self) -> Option<&mut Pane> {
        let fg = unsafe { id(GetForegroundWindow()) };
        let i = self.wins.iter().position(|w| w.owns(fg)).or(self.wins.iter().position(|w| w.st.active)).unwrap_or(0);
        self.wins.get_mut(i)
    }

    fn turn(&mut self) -> bool {
        self.cx.now = now();
        while let Some((h, ev)) = event::pop() {
            self.event(h, ev);
            self.run_cmds();
        }
        for t in self.cx.timers.due(self.cx.now) {
            self.timer(t);
            self.run_cmds();
        }
        if !self.held {
            self.wins.retain(|w| !w.closing);
        }
        let t = now();
        let dt = (t - self.last).clamp(0.0, 0.05) as f32;
        self.last = t;
        let mut busy = self.menu.frame(&mut self.cx, dt);
        for w in &mut self.wins {
            busy |= w.frame(&mut self.cx, dt);
        }
        self.run_cmds();
        self.plan();
        // One that has been closed while it was drawn is not to stay until something else happens.
        busy || !self.held && self.wins.iter().any(|w| w.closing)
    }

    /// Wake up for whatever changes by itself.
    fn plan(&mut self) {
        let again = self.wins.iter().filter_map(|w| w.app.again()).min_by(f64::total_cmp);
        if let Some(s) = again.filter(|s| self.cx.timers.at(Tick::Again).is_none_or(|t| t > self.cx.now + s)) {
            self.cx.after(Tick::Again, s);
        }
        if self.wins.iter().any(Pane::typing) && !self.cx.timers.pending(Tick::CaretBlink) {
            self.cx.after(Tick::CaretBlink, 0.53);
        }
    }

    fn event(&mut self, h: isize, ev: Ev) {
        if h != id(self.cx.core) {
            if self.menu.owns(h) {
                return self.menu.event(&mut self.cx, h, &ev);
            }
            if self.menu.is_open() && matches!(ev, Ev::Down(..)) {
                return self.menu.close(&mut self.cx);
            }
            if let Some(w) = self.wins.iter_mut().find(|w| w.owns(h)) {
                w.event(&mut self.cx, &ev);
            }
            return;
        }
        match ev {
            Ev::Wake => self.replies(),
            Ev::Request(OPEN, what) => self.open(&what),
            Ev::Request(TELL, what) => {
                let mut p = what.splitn(3, '|');
                let (selected, h) = (p.next() == Some("1"), p.next().and_then(|h| h.parse().ok()).unwrap_or(0));
                let t = self.wins.iter().find(|w| w.owns(h)).and_then(|w| w.app.told(selected));
                hand_over(p.next().unwrap_or_default(), &t.unwrap_or_default());
            }
            Ev::Request(..) => self.reload(),
            Ev::DisplayChange => {
                self.cx.monitors = monitors();
                self.cx.after(Tick::Backdrop, 0.5);
                self.wins.iter_mut().for_each(|w| w.dirty = true);
            }
            Ev::SettingChange(_) => {
                self.reload();
                self.cx.after(Tick::Backdrop, 0.6);
            }
            Ev::OutsideClick(..) => self.menu.close(&mut self.cx),
            Ev::GrabbedKey(vk) => self.menu.key(&mut self.cx, vk),
            // There may be no time left to ask anything.
            Ev::EndSession => {
                qwen::quit();
                for w in &mut self.wins {
                    w.app.ending();
                    w.closing = true;
                }
            }
            Ev::Close => {
                qwen::quit();
                for w in &mut self.wins {
                    if w.app.parked() {
                        w.closing = true;
                    } else {
                        w.close(&mut self.cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn chosen(&mut self, a: &dialogs::Ask, paths: Vec<String>) {
        if let Some(w) = self.wins.iter_mut().find(|w| w.owns(a.win)) {
            if !paths.is_empty() {
                w.app.chosen(&mut self.cx, &mut w.st, a.about, paths);
            }
            w.dirty = true;
            activate(w.win.hwnd);
        }
        self.run_cmds();
    }

    fn reload(&mut self) {
        self.cx.cfg = Settings::load(&settings_path());
        self.cx.gpu.set_font(self.cx.cfg.font);
        self.cx.read_theme();
        qwen::reloaded(&self.cx.cfg.assistant);
        for w in &mut self.wins {
            w.see_cap(&self.cx);
            w.app.reloaded(&mut self.cx);
            w.reconsider(&self.cx);
            w.dirty = true;
        }
    }

    fn open(&mut self, what: &str) {
        // Whoever calls does not mean a window that is about to go.
        if !self.held {
            self.wins.retain(|w| !w.closing);
        }
        // Notes belong together, and all come to the front when asked for.
        if self.o.id == "stickies" && what.is_empty() && !self.wins.is_empty() {
            return self.wins.iter().for_each(|w| activate(w.win.hwnd));
        }
        if self.o.id == "clock" && what == "ring" {
            return clock::due().iter().for_each(|d| self.open(d));
        }
        if self.o.id == "calendar" && what == "ring" {
            return calendar::due().iter().for_each(|d| self.open(d));
        }
        // Set from elsewhere, which takes no window.
        let set: Option<fn(&str)> = match self.o.id {
            "clock" if what.starts_with("set:") => Some(clock::set),
            "calendar" if what.starts_with("add:") => Some(calendar::add),
            "calendar" if what.starts_with("remove:") => Some(calendar::remove),
            _ => None,
        };
        if let Some(f) = set {
            f(what);
            self.wins.iter_mut().for_each(|w| w.dirty = true);
            return;
        }
        if self.o.id == "screenshot" && !what.contains(':') {
            // Again while it is open already is for ending it.
            let open = self.wins.iter().any(|w| w.app.about().is_some_and(|a| a.starts_with("cover:")));
            self.shut_covers();
            if open && what != "anew" {
                return;
            }
            return screenshot::begin(&self.cx, what).iter().for_each(|w| self.open(w));
        }
        if self.o.id == "screenshot" && what.starts_with("now:") {
            self.wins.clear();
            if let Some(t) = screenshot::take_now(what) {
                self.open(&t);
            }
            return;
        }
        if what.starts_with("wait:") {
            self.shut_covers();
        }
        // Again while somebody dictates is for ending it, without a window coming to the front.
        if self.o.id == "qwen" && what == "dictate" && qwen::end_dictation() {
            return;
        }
        // Something that rings has a small window of its own.
        let alone = |s: &str| ["ring:", "cover:", "wait:", "thumb:", "dictate"].iter().any(|p| s.starts_with(p));
        let same = self.wins.iter().position(|w| match w.app.about() {
            Some(a) if self.o.many || alone(a) => !what.is_empty() && a.eq_ignore_ascii_case(what),
            _ => !self.o.many && !alone(what),
        });
        if let Some(i) = same {
            let w = &mut self.wins[i];
            activate(w.win.hwnd);
            w.app.asked(&mut self.cx, &mut w.st, what);
            w.dirty = true;
            return;
        }
        let near = self.front().map(|w| w.win.rect);
        let Some(app) = make(self.o, &mut self.cx, what) else { return };
        if let Some(w) = Pane::new(&mut self.cx, app, near, self.o.id) {
            unsafe {
                SendMessageW(w.win.hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(self.icons.0 .0 as isize)));
                SendMessageW(w.win.hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(self.icons.1 .0 as isize)));
            }
            self.wins.push(w);
        }
    }

    fn shut_covers(&mut self) {
        self.wins.retain(|w| !w.app.about().is_some_and(|a| a.starts_with("cover:")));
    }

    fn replies(&mut self) {
        while let Some(r) = self.cx.work.poll() {
            if let Reply::Wallpaper(v) = r {
                self.cx.back.arrived(v);
            }
        }
        qwen::hear(&mut self.cx);
        for w in &mut self.wins {
            w.answered(&mut self.cx);
        }
    }

    fn timer(&mut self, t: Tick) {
        match t {
            Tick::SubmenuOpen => self.menu.timer(&mut self.cx),
            Tick::CaretBlink => self.wins.iter_mut().filter(|w| w.typing()).for_each(|w| w.dirty = true),
            Tick::Again => self.wins.iter_mut().filter(|w| w.app.again().is_some()).for_each(|w| w.dirty = true),
            // Only where the wallpaper has to do for what is behind a window.
            Tick::Backdrop if self.cx.back.small.is_empty() => {}
            Tick::Backdrop => self.cx.reload_backdrops(),
            _ => {}
        }
    }

    fn run_cmds(&mut self) {
        for _ in 0..8 {
            let v = std::mem::take(&mut self.cx.cmds);
            if v.is_empty() {
                return;
            }
            for c in v {
                self.command(c);
            }
        }
    }

    fn command(&mut self, c: Cmd) {
        let cx = &mut self.cx;
        match c {
            Cmd::Menu(rq) => self.menu.open(cx, rq),
            Cmd::CloseMenu => self.menu.close(cx),
            Cmd::Open(p) => shell::open(&p, None, None),
            Cmd::Reveal(p) => crate::finder::show(&p, true),
            Cmd::Another(what) => self.open(&what),
            Cmd::Choose(a) => self.asks.push(a),
            Cmd::Full(h) => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.owns(h)) {
                    w.toggle_full();
                }
            }
            // None in particular is for all that lie over the screen.
            Cmd::CloseWindow(0) => self.shut_covers(),
            Cmd::CloseWindow(h) => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.owns(h)) {
                    w.closing = true;
                }
            }
            Cmd::Pick(id, n) => {
                let of = crate::ui::kit::MENU_OF.get();
                if let Some(w) = self.wins.iter_mut().find(|w| w.owns(of)) {
                    w.pick(id, n);
                }
            }
            Cmd::Shut => {
                if let Some(h) = self.front().map(|w| w.win.id()) {
                    event::push(h, Ev::Close);
                }
            }
            _ => {}
        }
    }
}
