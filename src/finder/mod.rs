//! The Finder: file windows, in a process of their own.
//!
//! Showing a file's full menu loads other programs' shell extensions into whichever process asks,
//! so the dock and menu bar are kept well away from that. It also means that every byte goes back
//! to Windows when the last window closes.

mod menu;
mod views;
mod window;
mod work;

use crate::ctx::*;
use crate::event::{self, Ev, Tick};
use crate::gfx::Gpu;
use crate::logic::files::*;
use crate::settings::*;
use crate::sys::folder::{self, About, Change, Place};
use crate::sys::win::*;
use crate::sys::work::{Job, Reply};
use crate::sys::*;
use crate::ui::menu::Menu;
use crate::ui::peek::Peek;
use std::cell::RefCell;
use std::collections::HashMap;
pub use views::View;
use window::FileWindow;
pub use window::{file_items, openers_of};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use work::*;
pub use work::{Ask, Tell, Workers};

/// What another process can ask for.
const OPEN: u32 = 1;
const SELECT: u32 = 2;
/// Settings that everything shares have changed.
pub const RELOAD: u32 = 9;
const RUN: u32 = 3;
/// Write down which files are selected: the number of a window, and the file to put that in, with a | in between.
pub const TELL: u32 = 12;

/// Something to do in a Finder window, from a menu or a key.
#[derive(Clone, Debug, PartialEq)]
pub enum FileCmd {
    Nothing,
    Open,
    OpenWith(String),
    OpenNew,
    Explorer,
    Terminal,
    NewWindow,
    NewWindowAt(String),
    NewFolder,
    Copy,
    Cut,
    Paste,
    Duplicate,
    /// Take back the last change to any file, as Ctrl+Z does in File Explorer.
    Undo,
    Trash,
    PutBack,
    EmptyTrash,
    Rename,
    Info,
    Compress,
    Shortcut,
    CopyPath,
    SelectAll,
    /// Show or hide the preview of what is picked.
    Look,
    /// Something else was picked, and a preview that is open should follow.
    Follow,
    /// Put the desktop's icons in rows again, without gaps.
    Tidy,
    Back,
    Ahead,
    Up,
    Go(String),
    /// Home, Desktop, Documents or Downloads, wherever the user keeps them.
    GoKnown(usize),
    View(View),
    Sort(SortBy),
    Reverse,
    Resort,
    Hidden,
    Refresh,
    Find,
    More,
    Close,
}

/// A job for the Finder's process that needs no window. Full menus and most commands load other
/// programs' extensions, and changing files takes its time, so the desktop leaves both to it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Errand {
    Menu { about: About, at: (i32, i32) },
    Verb { about: About, verb: String },
    Undo,
    Change(Change),
    Compress { dir: String, paths: Vec<String>, name: String },
}

/// Choices that carry over from one window to the next. Kept apart from the main settings file,
/// which belongs to another process.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Prefs {
    pub view: View,
    pub sort: SortBy,
    pub down: bool,
    pub hidden: bool,
    pub icon: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { view: View::Icons, sort: SortBy::Name, down: false, hidden: false, icon: 64.0 }
    }
}

impl Prefs {
    fn path() -> std::path::PathBuf {
        config_dir().join("finder.json")
    }
    fn load() -> Prefs {
        let p: Prefs = std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Prefs { icon: if p.icon.is_finite() { p.icon.clamp(32.0, 160.0) } else { 64.0 }, ..p }
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
}

/// What all the windows have in common.
pub struct Shared {
    pub prefs: Prefs,
    pub work: Workers,
    pub pics: Pictures,
    pub favorites: Vec<Place>,
    pub locations: Vec<Place>,
    /// Programs that open each type of file, once asked for.
    pub openers: HashMap<String, Vec<(String, String)>>,
    pub todo: Vec<Todo>,
}

struct Host {
    cx: Ctx,
    sh: Shared,
    wins: Vec<FileWindow>,
    menu: Menu,
    peek: Option<Peek>,
    peeking: Option<(String, u32)>,
    last: f64,
    /// Nothing may close this while a menu or drag started from it is still running.
    held: bool,
    /// Stay until then even without a window, in case there is more to do.
    until: f64,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Open a folder in the Finder, or show a file in its folder.
pub fn show(path: &str, select: bool) {
    let path = folder::tidy(path);
    // A Finder that is busy must not hold up the dock.
    std::thread::spawn(move || {
        if !core::ask_finder(if select { SELECT } else { OPEN }, &path, true) {
            start_process(&[if select { "--select" } else { "--files" }, &path]);
        }
    });
}

/// Open whatever this is: folders in the Finder, or else with its own program.
pub fn open(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::*;
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        // A shortcut to a folder leads there, rather than to a window of File Explorer.
        let to = if extension(&path) == ".lnk" { shell::read_shortcut(&path).map(|s| s.target).unwrap_or_default() } else { path.clone() };
        let place = matches!(to.as_str(), folder::COMPUTER | folder::BIN | folder::NETWORK);
        if place || folder::is_path(&to) && std::path::Path::new(&to).is_dir() {
            show(&to, false);
        } else if path.starts_with("::") {
            // Other parts of the shell go by a number, which has to be marked as such.
            shell::open(&format!("shell:{path}"), None, None);
        } else if !crate::apps::open(&path) {
            shell::open(&path, None, None);
        }
        CoUninitialize();
    });
}

/// Have the Finder's process do something that needs no window.
pub fn run_errand(e: Errand) {
    std::thread::spawn(move || {
        let Ok(text) = serde_json::to_string(&e) else { return };
        // The shell has a window for each operation, even if it is over before there is anything to show.
        // For the quickest of them that must not take the keyboard: a name may be about to be typed.
        let front = !matches!(e, Errand::Change(Change::NewFolder(..) | Change::Rename(..)) | Errand::Undo);
        if core::ask_finder(RUN, &text, front) {
            return;
        }
        start_process(&["--errands"]);
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if core::ask_finder(RUN, &text, front) {
                return;
            }
        }
        crate::log!("the finder did not start");
    });
}

fn start_process(args: &[&str]) {
    if let Err(e) = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(args).spawn()) {
        crate::log!("could not start the finder: {e}");
    }
}

/// Entry point of the process.
pub fn main(args: &[String]) -> i32 {
    let what = match args[0].as_str() {
        "--select" => SELECT,
        "--errands" => RUN,
        _ => OPEN,
    };
    let given = args.get(1).cloned().unwrap_or_default();
    let path = if what == RUN { given } else { folder::tidy(&given) };
    unsafe {
        // Two copies started at the same moment must not both become the Finder.
        let _turn = CreateMutexW(None, false, w!("Local\\Wapples.Finder.Start")).inspect(|m| {
            WaitForSingleObject(*m, 5000);
        });
        if core::ask_finder(what, &path, true) {
            return 0;
        }
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Wapples.Finder"));
        let core = match start() {
            Ok(h) => h,
            Err(e) => {
                crate::log!("the finder could not start: {e}");
                return 1;
            }
        };
        event::push(id(core), Ev::Request(what, path));
        if let Ok(m) = _turn {
            let _ = ReleaseMutex(m);
        }
    }
    run();
    // A window may be gone long before the copy that was started from it is complete.
    busy::finish();
    unsafe {
        // Files copied here can still be pasted afterwards.
        let _ = windows::Win32::System::Ole::OleFlushClipboard();
    }
    0
}

fn start() -> Result<HWND> {
    let core = core::create_finder()?;
    busy::begin();
    crate::ui::window::register();
    crate::ui::window::set_pump(pump);
    crate::ui::window::set_smallest(560, 320);
    let cfg = Settings::load(&settings_path());
    let gpu = Gpu::new(cfg.font)?;
    let mut cx = Ctx::new(gpu, cfg, core);
    cx.read_theme();
    let work = Workers::new(id(core));
    work.ask(Ask::Places);
    let sh = Shared {
        prefs: Prefs::load(),
        work,
        pics: Pictures::default(),
        favorites: vec![],
        locations: vec![],
        openers: HashMap::new(),
        todo: vec![],
    };
    let host = Host { cx, sh, wins: vec![], menu: Menu::default(), peek: None, peeking: None, last: now(), held: false, until: 0.0 };
    HOST.with(|h| *h.borrow_mut() = Some(host));
    dnd::set_resolver(|hwnd, x, y| HOST.with(|h| h.try_borrow().ok().and_then(|h| h.as_ref()?.target_at(hwnd, x, y)).map(dnd::Onto::Into)));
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
        let (busy, next, todo) = HOST.with(|h| {
            let mut h = h.borrow_mut();
            let h = h.as_mut().unwrap();
            let busy = h.turn();
            (busy, h.cx.timers.next(), std::mem::take(&mut h.sh.todo))
        });
        if todo.is_empty() && leave() {
            break;
        }
        // These run loops of their own, so nothing may be borrowed while they do.
        for t in todo {
            HOST.with(|h| h.borrow_mut().as_mut().unwrap().held = true);
            perform(t);
            HOST.with(|h| h.borrow_mut().as_mut().unwrap().held = false);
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
        if !h.wins.is_empty() || h.cx.now < h.until {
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

fn perform(t: Todo) {
    let (win, r) = match t {
        Todo::Drag { win, paths } => (win, dnd::drag(hw(win), &paths)),
        Todo::Menu { win, about, at } => (win, folder::native_menu(hw(win), &about, at)),
        Todo::Undo { win } => (win, folder::undo()),
        Todo::Verb { win, about, verb } => (win, folder::verb(hw(win), &about, &verb)),
    };
    if let Err(e) = r {
        crate::log!("finder: {e}");
    }
    event::push(win, Ev::Changed);
}

impl Host {
    fn target_at(&self, h: isize, x: i32, y: i32) -> Option<String> {
        self.wins.iter().find(|w| w.owns(h))?.target_at(&self.sh, x, y)
    }

    /// The window being used, for commands that do not say which they are for.
    fn front(&self) -> usize {
        let fg = unsafe { id(GetForegroundWindow()) };
        self.wins.iter().position(|w| w.owns(fg)).or(self.wins.iter().position(|w| w.active)).unwrap_or(0)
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
            busy |= w.frame(&mut self.cx, &mut self.sh, dt);
        }
        if let Some(p) = &mut self.peek {
            busy |= p.frame(&mut self.cx, dt);
        }
        self.run_cmds();
        busy
    }

    fn event(&mut self, h: isize, ev: Ev) {
        if h != id(self.cx.core) {
            if self.menu.owns(h) {
                self.menu.event(&mut self.cx, h, &ev);
                return;
            }
            if self.menu.is_open() && matches!(ev, Ev::Down(..)) {
                self.menu.close(&mut self.cx);
                return;
            }
            if self.peek.as_ref().is_some_and(|p| p.owns(h)) {
                if self.peek.as_mut().unwrap().event(&mut self.cx, &ev) {
                    (self.peek, self.peeking) = (None, None);
                }
                return;
            }
            let Some(i) = self.wins.iter().position(|w| w.owns(h)) else { return };
            let (cx, sh) = (&mut self.cx, &mut self.sh);
            match &ev {
                Ev::DragOver(x, y) => {
                    let to = self.wins[i].target_at(sh, *x, *y);
                    if to != self.wins[i].drop_on {
                        self.wins[i].drop_on = to;
                        self.wins[i].dirty = true;
                    }
                }
                Ev::DragLeave | Ev::Drop(..) => {
                    self.wins[i].drop_on = None;
                    self.wins[i].dirty = true;
                }
                ev => self.wins[i].event(cx, sh, ev),
            }
            return;
        }
        match ev {
            Ev::Wake => self.replies(),
            Ev::Request(RELOAD, _) => self.reload(),
            Ev::Request(TELL, what) => {
                let (h, path) = what.split_once('|').unwrap_or_default();
                let w = self.wins.iter().find(|w| w.win.id().to_string() == h);
                crate::apps::hand_over(path, &w.map(|w| w.picked().join("\n")).unwrap_or_default());
            }
            Ev::Request(what, path) => self.request(what, &path),
            Ev::DisplayChange => {
                self.cx.monitors = monitors();
                self.cx.after(Tick::Backdrop, 0.5);
            }
            Ev::SettingChange(_) => {
                self.reload();
                self.cx.after(Tick::Backdrop, 0.6);
            }
            Ev::OutsideClick(..) => {
                self.menu.close(&mut self.cx);
                (self.peek, self.peeking) = (None, None);
            }
            Ev::GrabbedKey(vk) => {
                if self.menu.is_open() {
                    self.menu.key(&mut self.cx, vk);
                } else {
                    (self.peek, self.peeking) = (None, None);
                }
            }
            Ev::EndSession | Ev::Close => {
                self.wins.clear();
                self.until = 0.0;
            }
            _ => {}
        }
    }

    /// Settings shared with the rest of Wapples, or Windows' own, have changed.
    fn reload(&mut self) {
        self.cx.cfg = Settings::load(&settings_path());
        self.cx.gpu.set_font(self.cx.cfg.font);
        self.wins.iter_mut().for_each(|w| {
            w.see_cap(&self.cx);
            w.reconsider(&self.cx);
        });
        if self.cx.read_theme() {
            self.wins.iter_mut().for_each(|w| w.dirty = true);
        }
    }

    fn request(&mut self, what: u32, path: &str) {
        if what == RUN {
            self.linger();
            if let Ok(e) = serde_json::from_str(path) {
                self.errand(e);
            }
            return;
        }
        let home = || folder::known(&FOLDERID_Profile).unwrap_or_else(|| folder::COMPUTER.into());
        let select = what == SELECT;
        let place = match path {
            "" => home(),
            p if select => parent(p).map_or_else(home, str::to_string),
            // Short names for the shell's own folders, and anything else it can make sense of.
            p if p.starts_with("shell:") && p != folder::APPS => {
                folder::item(p).ok().and_then(|i| unsafe { folder::entry(&i) }).map_or_else(home, |e| e.path)
            }
            p => p.to_string(),
        };
        // A folder that is already on show is brought forward instead of opened again.
        if let Some(w) = self.wins.iter_mut().find(|w| w.place().eq_ignore_ascii_case(&place) && !path.is_empty()) {
            activate(w.win.hwnd);
            if select {
                w.expect(&self.sh, path.into(), false);
            }
            return;
        }
        self.open(&place, if select { vec![path.to_string()] } else { vec![] });
    }

    /// Stay a while after changing something, because only this process can undo it.
    fn linger(&mut self) {
        const LONG: f64 = 180.0;
        self.until = self.cx.now + LONG;
        // Wakes the process up to leave.
        self.cx.after(Tick::Trim, LONG + 0.1);
    }

    fn errand(&mut self, e: Errand) {
        if crate::log::verbose() {
            crate::log!("finder: asked to {e:?}");
        }
        match e {
            Errand::Undo => self.sh.todo.push(Todo::Undo { win: 0 }),
            Errand::Menu { about, at } => self.sh.todo.push(Todo::Menu { win: 0, about, at }),
            Errand::Verb { about, verb } => self.sh.todo.push(Todo::Verb { win: 0, about, verb }),
            Errand::Change(c) => folder::change(0, c, |_| {}),
            Errand::Compress { dir, paths, name } => shell::compress(&dir, &paths, &name, |_| {}),
        }
    }

    fn open(&mut self, place: &str, pick: Vec<String>) {
        let near = (!self.wins.is_empty()).then(|| self.wins[self.front()].win.rect);
        if let Some(mut w) = FileWindow::new(&mut self.cx, &mut self.sh, place, near) {
            dnd::accept(w.win.hwnd);
            if let Some(p) = pick.into_iter().next() {
                w.expect(&self.sh, p, false);
            }
            self.wins.push(w);
        }
    }

    fn replies(&mut self) {
        let mut changed = false;
        while let Some(t) = self.sh.work.poll() {
            let (cx, sh) = (&mut self.cx, &mut self.sh);
            match t {
                Tell::Listed { win, col, gen, result } => {
                    if let Some(w) = self.wins.iter_mut().find(|w| w.owns(win)) {
                        w.listed(cx, sh, col, gen, result);
                    }
                }
                Tell::Favorites(v) => {
                    sh.favorites = v;
                    self.wins.iter_mut().for_each(|w| w.dirty = true);
                }
                Tell::Locations(v) => {
                    sh.locations = v;
                    self.wins.iter_mut().for_each(|w| w.dirty = true);
                }
                Tell::Free(win, n) => {
                    if let Some(w) = self.wins.iter_mut().find(|w| w.owns(win)) {
                        (w.free, w.dirty) = (n, true);
                    }
                }
                Tell::Found { win, gen, entries, done } => {
                    if let Some(w) = self.wins.iter_mut().find(|w| w.owns(win)) {
                        w.found(gen, entries, done);
                    }
                }
                Tell::Picture { key, size, px } => {
                    sh.pics.arrived(&cx.gpu, key, size, &px);
                    self.wins.iter_mut().for_each(|w| w.dirty = true);
                }
                Tell::Changed { win, ok, show, then_rename } => {
                    changed = true;
                    if let Some(w) = self.wins.iter_mut().find(|w| w.owns(win)) {
                        match show.filter(|_| ok) {
                            Some(p) => w.expect(sh, p, then_rename),
                            None => w.reload(sh),
                        }
                    }
                }
            }
        }
        if changed {
            self.linger();
        }
        while let Some(r) = self.cx.work.poll() {
            match r {
                Reply::Wallpaper(v) => self.cx.back.arrived(v),
                Reply::Preview { gen, content } if self.peeking.as_ref().is_some_and(|p| p.1 == gen) => {
                    let path = self.peeking.as_ref().unwrap().0.clone();
                    let first = self.peek.take().is_none();
                    self.peek = Peek::new(&mut self.cx, path, content, first);
                }
                _ => {}
            }
        }
    }

    fn timer(&mut self, t: Tick) {
        let (cx, sh) = (&mut self.cx, &mut self.sh);
        match t {
            Tick::SubmenuOpen => self.menu.timer(cx),
            Tick::CaretBlink => self.wins.iter_mut().for_each(|w| w.blink(cx)),
            // Only where the wallpaper has to do for what is behind a window.
            Tick::Backdrop if cx.back.small.is_empty() => {}
            Tick::Backdrop => cx.reload_backdrops(),
            Tick::FilesReload => {
                sh.pics.forget("trash");
                self.wins.iter_mut().for_each(|w| w.freshen(cx, sh));
            }
            Tick::FilesFind => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.active) {
                    w.find_now(sh);
                }
            }
            Tick::FilesRename => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.active) {
                    w.rename_slowly(cx);
                }
            }
            _ => {}
        }
    }

    fn look(&mut self) {
        let i = self.front();
        let Some(path) = self.wins.get(i).and_then(|w| w.single().map(|e| e.path.clone())) else { return };
        if self.peeking.as_ref().is_some_and(|p| p.0 == path) {
            return;
        }
        let gen = self.peeking.as_ref().map_or(1, |p| p.1 + 1);
        let (w, h) = Peek::limit(&self.cx);
        self.peeking = Some((path.clone(), gen));
        self.cx.work.send(Job::Preview { gen, path, w, h });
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
        let (cx, sh) = (&mut self.cx, &mut self.sh);
        match c {
            Cmd::Menu(rq) => self.menu.open(cx, rq),
            Cmd::CloseMenu => self.menu.close(cx),
            Cmd::Open(p) => {
                open(&p);
                (self.peek, self.peeking) = (None, None);
            }
            Cmd::OpenWith(k, _) => {
                if let Some(p) = k.strip_prefix("runas:") {
                    shell::open(p, None, Some("runas"));
                }
            }
            Cmd::Pin(k) => {
                core::ask_main(crate::app::ipc::PIN, &k);
            }
            Cmd::File(FileCmd::NewWindow) => self.request(OPEN, ""),
            Cmd::File(FileCmd::NewWindowAt(p)) => self.open(&p, vec![]),
            Cmd::File(FileCmd::Look) => {
                if self.peek.take().is_some() {
                    self.peeking = None;
                } else {
                    self.look();
                }
            }
            Cmd::File(FileCmd::Follow) => {
                if self.peek.is_some() {
                    self.look();
                }
            }
            Cmd::File(c @ (FileCmd::Sort(_) | FileCmd::Reverse | FileCmd::Hidden | FileCmd::Resort)) => {
                match c {
                    FileCmd::Sort(s) => (sh.prefs.sort, sh.prefs.down) = (s, false),
                    FileCmd::Reverse => sh.prefs.down = !sh.prefs.down,
                    FileCmd::Hidden => sh.prefs.hidden = !sh.prefs.hidden,
                    _ => {}
                }
                sh.prefs.save();
                for w in &mut self.wins {
                    w.resort(sh);
                    if c == FileCmd::Hidden {
                        w.reload(sh);
                    }
                }
            }
            Cmd::File(FileCmd::GoKnown(i)) => {
                let id = [&FOLDERID_Profile, &FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads][i.min(3)];
                if let Some(p) = folder::known(id) {
                    cx.cmd(Cmd::File(FileCmd::Go(p)));
                }
            }
            Cmd::File(c) => {
                let i = self.front();
                if let Some(w) = self.wins.get_mut(i) {
                    w.command(&mut self.cx, &mut self.sh, c);
                }
            }
            _ => {}
        }
    }
}
