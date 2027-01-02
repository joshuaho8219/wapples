//! Icons on the desktop, the way a Mac has them: from the top right down, without arrows, names in
//! white underneath.
//!
//! Explorer keeps its own icons, out of sight, and everything here is a picture in front of them. Two
//! kinds of window make up the layer. One invisible sheet per display lies directly in front of
//! Explorer's desktop window and takes the pointer and the keyboard. Each icon is a small picture that
//! clicks fall through. It all runs on a thread of its own, so that dragging a file about, which
//! Windows does in a loop that it does not let go of, leaves the dock and menu bar free.
//!
//! Files are never changed from this process. That, and full menus, are errands for the Finder.

use crate::ctx::Cmd;
use crate::event::{pop, Btn, Ev};
use crate::finder::{self, file_items, openers_of, Ask, Errand, FileCmd, Tell};
use crate::geom::*;
use crate::logic::desk::*;
use crate::logic::files::*;
use crate::logic::pace::Pace;
use crate::logic::pixels::Pixels;
use crate::sys::caption::Caption;
use crate::sys::dnd::{self, Onto};
use crate::sys::folder::{self, About, Change, Watch};
use crate::sys::win::*;
use crate::sys::work::Reply;
use crate::sys::{busy, desktop, picture, shell};
use crate::ui::menu::{Item, MenuRequest, Place as At};
use crate::ui::window::{show_pixels, Window, WM_CHANGED};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One display: what the sheet covers, where icons may go, and pixels per DIP.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub sheet: IRect,
    pub icons: IRect,
    pub k: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Wanted {
    pub areas: Vec<Area>,
    /// Size of a picture, in DIPs.
    pub icon: f32,
    pub accent: Color,
    /// The dock has the Trash, so there is no need for another.
    pub no_bin: bool,
    /// Where other programs have things on the desktop that icons have to make room for.
    pub skins: Vec<IRect>,
    pub composed: bool,
}

enum Msg {
    Want(Box<Wanted>),
    Font(Caption),
    Do(FileCmd),
    /// Explorer may have started afresh.
    Look,
    Quit,
}

/// The main thread's end.
pub struct Desktop {
    tid: u32,
    tx: Sender<Msg>,
    last: Option<Wanted>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Desktop {
    pub fn start(font: Caption, out: Sender<Reply>, core: isize) -> Desktop {
        let (tx, rx) = channel();
        let (up, ready) = channel();
        let thread = std::thread::Builder::new()
            .name("wapples-desktop".into())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || unsafe {
                let _ = windows::Win32::System::Ole::OleInitialize(None);
                // Peeking creates the message queue that the main thread is about to post to.
                let _ = PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE);
                let _ = up.send(GetCurrentThreadId());
                run(Layer::new(font, out, core, rx));
                windows::Win32::System::Ole::OleUninitialize();
            })
            .ok();
        Desktop { tid: ready.recv().unwrap_or(0), tx, last: None, thread }
    }

    fn tell(&self, m: Msg) {
        let _ = self.tx.send(m);
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_APP, WPARAM(0), LPARAM(0));
        }
    }

    pub fn want(&mut self, w: Wanted) {
        if self.last.as_ref() != Some(&w) {
            self.last = Some(w.clone());
            self.tell(Msg::Want(Box::new(w)));
        }
    }

    pub fn font(&self, f: Caption) {
        self.tell(Msg::Font(f));
    }

    pub fn run(&self, c: FileCmd) {
        self.tell(Msg::Do(c));
    }

    pub fn look(&self) {
        self.tell(Msg::Look);
    }

    /// Give the desktop back to Explorer. The thread may go on for a while to finish copying files.
    pub fn stop(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.tell(Msg::Quit);
        self.thread.take()
    }
}

// ---- The thread ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Later {
    Read,
    Order,
    Hide,
    Save,
    /// A click on the name of something already picked, which no second one followed.
    Rename,
}

struct Icon {
    e: Entry,
    key: String,
    spot: Spot,
    win: Window,
    pic: Option<Pixels>,
    /// What picture was last asked for: which one, how large, and of which set of workers.
    asked: (String, i32, u32),
    name: Vec<Pixels>,
    drawn: Option<(Look, IRect)>,
}

enum Press {
    /// On an icon, which may be the start of a drag. True if it was picked already.
    Icon(usize, bool),
    /// On nothing: a box is being drawn.
    Box { kept: Picks },
}

struct Rename {
    path: String,
    edit: HWND,
    font: HFONT,
}

struct Layer {
    rx: Receiver<Msg>,
    out: Sender<Reply>,
    core: isize,
    font: Caption,
    want: Option<Wanted>,
    grids: Vec<Grid>,
    sheets: Vec<Window>,
    /// Has the keyboard for them.
    seat: Option<Window>,
    icons: Vec<Icon>,
    picks: Picks,
    work: Option<finder::Workers>,
    crew: u32,
    watch: Vec<Watch>,
    hooks: Vec<HWINEVENTHOOK>,
    /// Where everything was left, by lower-case path.
    spots: HashMap<String, Spot>,
    gen: u32,
    pace: Pace,
    reading: bool,
    /// What is on the desktop has been read at least once.
    known: bool,
    press: Option<(Press, (i32, i32), bool)>,
    frame: Option<Window>,
    rename: Option<Rename>,
    /// Something just made, to be picked when it turns up, and perhaps given a name.
    fresh: Option<(String, bool)>,
    /// Where new files were dropped, and until when that counts.
    landing: Option<((i32, i32), f64)>,
    /// Where the desktop's menu was opened, and until when what is chosen from it goes there.
    spoke: Option<((i32, i32), f64)>,
    /// What we are dragging ourselves, and how far each icon's cell is from the pointer.
    carried: Vec<(String, (i32, i32))>,
    hot: Option<usize>,
    later: Vec<(f64, Later)>,
    typed: (String, f64),
    openers: HashMap<String, Vec<(String, String)>>,
    drag: Option<Vec<String>>,
    quit: bool,
}

thread_local! {
    static LAYER: RefCell<Option<Layer>> = const { RefCell::new(None) };
    /// Explorer's list of icons, which must stay hidden.
    static LIST: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Layer) -> T) -> Option<T> {
    LAYER.with(|l| l.try_borrow_mut().ok().and_then(|mut l| l.as_mut().map(f)))
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW.0 && child == 0 && (event == EVENT_SYSTEM_FOREGROUND || id(h) == LIST.get()) {
        crate::event::push(0, Ev::WinEvent { event, hwnd: id(h) });
    }
}

fn run(layer: Layer) {
    busy::begin();
    LAYER.with(|l| *l.borrow_mut() = Some(layer));
    crate::ui::window::set_pump(|| {
        with(Layer::turn);
    });
    dnd::set_resolver(|_, x, y| with(|l| l.target_at(x, y)).flatten());
    dnd::set_taker(|paths, to, copy| {
        let (v, d) = (paths.to_vec(), to.to_string());
        finder::run_errand(Errand::Change(if copy { Change::Copy(v, d) } else { Change::Move(v, d) }));
    });
    loop {
        let wait = with(|l| l.wait()).unwrap_or(INFINITE);
        unsafe {
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if !with(|l| l.rename_key(&m)).unwrap_or(false) {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
        with(Layer::turn);
        // This runs a loop of its own, so nothing may be borrowed meanwhile.
        if let Some((h, paths)) = with(|l| l.drag.take().map(|d| (l.sheets.first().map_or(HWND::default(), |s| s.hwnd), d))).flatten() {
            if let Err(e) = dnd::drag(h, &paths) {
                crate::log!("desktop: {e}");
            }
            with(|l| {
                // Where they were let go is only dealt with now.
                l.turn();
                l.carried.clear();
            });
        }
        if with(|l| l.quit).unwrap_or(true) {
            break;
        }
    }
    // Explorer's icons first, so that there is never nothing at all.
    desktop::show_icons();
    LAYER.with(|l| l.borrow_mut().take());
    busy::finish();
}

/// Give one of our windows the keyboard, even if another program has just been handed it by accident.
fn take_keyboard(h: HWND) {
    unsafe {
        let _ = SetForegroundWindow(h);
        let front = GetForegroundWindow();
        if front != h && !front.is_invalid() && !IsHungAppWindow(front).as_bool() {
            let (me, them) = (GetCurrentThreadId(), window_pid(front).1);
            if AttachThreadInput(me, them, true).as_bool() {
                let _ = SetForegroundWindow(h);
                let _ = AttachThreadInput(me, them, false);
            }
        }
        let _ = SetFocus(Some(h));
    }
}

fn file() -> std::path::PathBuf {
    crate::settings::config_dir().join("desktop.json")
}

impl Layer {
    fn new(font: Caption, out: Sender<Reply>, core: isize, rx: Receiver<Msg>) -> Layer {
        Layer {
            rx,
            out,
            core,
            font,
            want: None,
            grids: vec![],
            sheets: vec![],
            seat: None,
            icons: vec![],
            picks: Picks::default(),
            work: None,
            crew: 0,
            watch: vec![],
            hooks: vec![],
            spots: std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
            gen: 0,
            pace: Pace::default(),
            reading: false,
            known: false,
            press: None,
            frame: None,
            rename: None,
            fresh: None,
            landing: None,
            spoke: None,
            carried: vec![],
            hot: None,
            later: vec![],
            typed: (String::new(), 0.0),
            openers: HashMap::new(),
            drag: None,
            quit: false,
        }
    }

    fn say(&self, r: Reply) {
        let _ = self.out.send(r);
        crate::sys::core::wake(self.core);
    }

    fn ask(&self, c: Cmd) {
        self.say(Reply::Do(vec![c]));
    }

    fn after(&mut self, secs: f64, what: Later) {
        self.later.retain(|l| l.1 != what);
        self.later.push((now() + secs, what));
    }

    fn wait(&self) -> u32 {
        let next = self.later.iter().map(|l| l.0).min_by(f64::total_cmp);
        next.map_or(INFINITE, |t| ((t - now()).max(0.0) * 1000.0).ceil() as u32)
    }

    fn turn(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Want(w) => self.set_up(*w),
                Msg::Font(f) => {
                    self.font = f;
                    self.icons.iter_mut().for_each(|i| (i.name.clear(), i.drawn = None).1);
                    self.show_all();
                }
                Msg::Do(c) => self.command(c),
                Msg::Look => {
                    self.after(0.3, Later::Hide);
                    // By then a new Explorer knows what is on the desktop.
                    self.after(3.0, Later::Read);
                }
                Msg::Quit => self.quit = true,
            }
        }
        while let Some((h, ev)) = pop() {
            self.event(h, ev);
        }
        while let Some(t) = self.work.as_ref().and_then(|w| w.poll()) {
            match t {
                Tell::Listed { gen, result, .. } if gen == self.gen => {
                    self.reading = false;
                    self.pace.answered(now());
                    self.keep_up();
                    if let Ok(l) = result {
                        self.listed(l.entries);
                    }
                }
                Tell::Picture { key, size, px } => {
                    for i in 0..self.icons.len() {
                        if self.icons[i].key == key && self.grids[self.icons[i].spot.screen].icon == size as i32 {
                            self.icons[i].pic = Some(px.clone());
                            self.icons[i].drawn = None;
                            self.show(i);
                        }
                    }
                }
                _ => {}
            }
        }
        let t = now();
        let due: Vec<Later> = self.later.iter().filter(|l| l.0 <= t).map(|l| l.1).collect();
        self.later.retain(|l| l.0 > t);
        for d in due {
            match d {
                Later::Read => self.read(),
                Later::Order => self.order(),
                Later::Hide => self.hide_explorers(),
                Later::Save => self.save(),
                Later::Rename => {
                    if let Some(i) = self.single().filter(|_| self.active()) {
                        self.start_rename(i);
                    }
                }
            }
        }
        if let Some(r) = &self.rename {
            // Clicking anywhere else settles the name.
            if unsafe { GetFocus() } != r.edit {
                self.end_rename(true);
            }
        }
    }

    /// The desktop has the keyboard.
    fn active(&self) -> bool {
        self.seat.as_ref().is_some_and(|s| s.hwnd == unsafe { GetForegroundWindow() })
    }

    /// Have the keyboard, after a click on this sheet.
    fn sit(&self, sheet: IRect) {
        let Some(s) = self.seat.as_ref().filter(|_| !self.active()) else { return };
        unsafe {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(s.hwnd, None, sheet.l, sheet.t, 0, 0, flags);
        }
        take_keyboard(s.hwnd);
    }

    // ---- Keeping up with Windows ----

    fn set_up(&mut self, w: Wanted) {
        let grids: Vec<Grid> = w.areas.iter().map(|a| Grid::new(a.icons, a.k, w.icon)).collect();
        let sheets = self.want.as_ref().map(|o| (o.areas.iter().map(|a| a.sheet).collect::<Vec<_>>(), o.composed));
        if sheets != Some((w.areas.iter().map(|a| a.sheet).collect(), w.composed)) {
            self.sheets.iter().for_each(|s| dnd::revoke(s.hwnd));
            self.watch.clear();
            self.sheets = w.areas.iter().filter_map(|a| Window::ground(a.sheet, a.k, w.composed)).collect();
            self.sheets.iter().for_each(|s| dnd::accept(s.hwnd));
            self.seat = self.seat.take().or_else(Window::seat);
            if let Some(h) = self.sheets.first().map(|s| s.hwnd) {
                self.watch = [Some("shell:Desktop".to_string()), folder::known(&FOLDERID_Desktop), folder::known(&FOLDERID_PublicDesktop)]
                    .into_iter()
                    .flatten()
                    .filter_map(|p| Watch::new(h, WM_CHANGED, &p))
                    .collect();
                self.work = Some(finder::Workers::new(id(h)));
                self.crew += 1;
            }
        }
        if grids.iter().zip(&self.grids).any(|(a, b)| a.icon != b.icon || a.k != b.k) || grids.len() != self.grids.len() {
            self.icons.iter_mut().for_each(|i| i.name.clear());
        }
        let first = self.want.is_none();
        self.icons.iter_mut().for_each(|i| i.drawn = None);
        (self.grids, self.want) = (grids, Some(w));
        // At once, and not only when the desktop has been read again: nothing may be on a display that
        // has just been unplugged.
        let known: Vec<Option<Spot>> =
            self.icons.iter().map(|i| self.spots.get(&i.e.path.to_lowercase()).copied().or(Some(i.spot))).collect();
        for (i, s) in settle(&known, &self.grids, &self.shade()).into_iter().enumerate() {
            self.icons[i].spot = s;
        }
        self.show_all();
        if first {
            let hook = |lo, hi, pid| unsafe {
                SetWinEventHook(lo, hi, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
            };
            self.hooks.push(hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0));
        }
        self.read();
    }

    /// Cells that are no place for an icon at the moment.
    fn shade(&self) -> std::collections::HashSet<Spot> {
        self.want.as_ref().map_or(Default::default(), |w| shaded(&self.grids, &w.skins))
    }

    fn read(&mut self) {
        self.gen += 1;
        if let (Some(w), Some(s)) = (&self.work, self.sheets.first()) {
            w.ask(Ask::List { win: s.id(), col: 0, gen: self.gen, place: folder::DESKTOP.into(), hidden: false });
            self.pace.asked(now());
            self.reading = true;
        }
    }

    /// Read the desktop again when it is time to, if it has changed.
    fn keep_up(&mut self) {
        if let Some(s) = self.pace.due(now(), self.reading) {
            let t = now() + s;
            if !self.later.iter().any(|l| l.1 == Later::Read && l.0 <= t) {
                self.after(s, Later::Read);
            }
        }
    }

    fn listed(&mut self, mut v: Vec<Entry>) {
        let no_bin = self.want.as_ref().is_some_and(|w| w.no_bin);
        v.retain(|e| !(no_bin && e.class == Class::Trash));
        sort(&mut v, SortBy::Name, false);
        for e in v.iter_mut().filter(|e| e.class == Class::Trash) {
            e.name = "Trash".into();
        }
        let old: Vec<Entry> = self.icons.iter().map(|i| i.e.clone()).collect();
        self.follow_renames(&old, &v);
        self.picks = self.picks.carry(&old, &v);
        let known: Vec<Option<Spot>> =
            v.iter().map(|e| self.spots.get(&e.path.to_lowercase()).copied().or_else(|| self.landed())).collect();
        let shade = self.shade();
        let places = settle(&known, &self.grids, &shade);
        let mut had: HashMap<String, Icon> = self.icons.drain(..).map(|i| (i.e.path.clone(), i)).collect();
        for ((e, s), k) in v.into_iter().zip(places).zip(known) {
            let key = picture::key(&e);
            let mut i = match had.remove(&e.path) {
                Some(mut i) => {
                    if i.e.name != e.name || i.e.hidden != e.hidden {
                        i.name.clear();
                        i.drawn = None;
                    }
                    if e.class == Class::Trash {
                        // It may have been filled or emptied, which changes nothing else about it.
                        i.asked = Default::default();
                    }
                    (i.e, i.key) = (e, key);
                    i
                }
                None => {
                    let Some(win) = Window::layered("Icon") else { continue };
                    Icon { e, key, spot: s, win, pic: None, asked: Default::default(), name: vec![], drawn: None }
                }
            };
            i.spot = s;
            // A display that is away for now keeps its icons' places for when it is back. So does a cell
            // that something else lies over.
            if k.is_none_or(|k| k.screen < self.grids.len() && !shade.contains(&k)) {
                self.spots.insert(i.e.path.to_lowercase(), s);
            }
            self.icons.push(i);
        }
        drop(had);
        if let Some((p, rename)) = self.fresh.clone() {
            if let Some(i) = self.icons.iter().position(|i| i.e.path.eq_ignore_ascii_case(&p)) {
                self.fresh = None;
                self.pick(|p| p.only(i));
                if rename {
                    self.start_rename(i);
                }
            }
        }
        self.show_all();
        self.report();
        self.order();
        if !std::mem::replace(&mut self.known, true) {
            self.hide_explorers();
        }
        self.after(1.0, Later::Save);
    }

    /// A file that goes while another comes has most likely been renamed, and stays where it was.
    fn follow_renames(&mut self, old: &[Entry], new: &[Entry]) {
        let gone: Vec<&Entry> = old.iter().filter(|o| !new.iter().any(|n| n.path == o.path)).collect();
        let come: Vec<&Entry> = new.iter().filter(|n| !old.iter().any(|o| o.path == n.path)).collect();
        if let ([g], [c]) = (gone.as_slice(), come.as_slice()) {
            if g.class == c.class {
                if let Some(s) = self.spots.get(&g.path.to_lowercase()).copied() {
                    self.spots.insert(c.path.to_lowercase(), s);
                }
            }
        }
    }

    /// Where something dropped a moment ago belongs.
    fn landed(&self) -> Option<Spot> {
        let ((x, y), until) = self.landing?;
        if now() > until {
            return None;
        }
        let s = self.sheets.iter().position(|s| s.rect.contains(x, y))?;
        let (c, r) = self.grids.get(s)?.nearest(x, y);
        Some(spot(s, c, r))
    }

    /// See that an icon has the picture it should. Until there is a new one, the old one stays.
    fn ask_picture(&mut self, i: usize) {
        let (Some(w), Some(g)) = (&self.work, self.grids.get(self.icons[i].spot.screen)) else { return };
        let want = (self.icons[i].key.clone(), g.icon, self.crew);
        if self.icons[i].asked == want {
            return;
        }
        // Folders, and files of one type, look alike.
        let twin = self.icons.iter().find(|t| t.asked == want && t.e.class != Class::Trash).map(|t| t.pic.clone());
        match twin {
            Some(p @ Some(_)) => (self.icons[i].pic, self.icons[i].drawn) = (p, None),
            // On its way already, for both.
            Some(None) => {}
            None => w.draw(want.0.clone(), g.icon as u32, &self.icons[i].e),
        }
        self.icons[i].asked = want;
    }

    fn save(&mut self) {
        // Things that are gone need no place any more.
        let here: Vec<String> = self.icons.iter().map(|i| i.e.path.to_lowercase()).collect();
        self.spots.retain(|p, _| here.contains(p));
        let _ = std::fs::create_dir_all(crate::settings::config_dir());
        if let Ok(s) = serde_json::to_string_pretty(&self.spots) {
            let _ = std::fs::write(file(), s);
        }
    }

    /// Put Explorer's icons away, now that ours are there. It may still be starting up.
    fn hide_explorers(&mut self) {
        if !self.known {
            return;
        }
        if desktop::hide_icons() {
            if let Some(v) = desktop::list() {
                if LIST.replace(id(v)) != id(v) {
                    let (pid, tid) = window_pid(v);
                    let (on, off) = (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW);
                    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                    self.hooks.push(unsafe { SetWinEventHook(on, off, None, Some(on_event), pid, tid, flags) });
                }
            }
            self.order();
        } else {
            self.after(1.0, Later::Hide);
        }
    }

    /// Stay directly in front of Explorer's desktop window, wherever that is. Normally it lies behind
    /// everything else, but "Show desktop" brings it forward.
    fn order(&mut self) {
        const KEEP: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(
            SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_NOSENDCHANGING.0 | SWP_SHOWWINDOW.0,
        );
        let mine: Vec<HWND> = self.icons.iter().map(|i| i.win.hwnd).chain(self.sheets.iter().chain(&self.seat).map(|s| s.hwnd)).collect();
        // In a pile, right behind a given window. Windows refuses if that one belongs to an administrator
        // and we do not.
        let stack = |first: HWND| {
            let mut after = first;
            mine.iter().all(|h| unsafe { SetWindowPos(*h, Some(std::mem::replace(&mut after, *h)), 0, 0, 0, 0, KEEP) }.is_ok())
        };
        // Behind everything there is. Explorer's desktop stays behind that by itself.
        let sink = || {
            mine.iter().for_each(|h| unsafe {
                let _ = SetWindowPos(*h, Some(HWND_BOTTOM), 0, 0, 0, 0, KEEP);
            })
        };
        let ready = || unsafe { mine.iter().all(|h| IsWindowVisible(*h).as_bool() && !IsIconic(*h).as_bool()) };
        let Some(host) = desktop::host() else {
            // No Explorer to keep to.
            if !ready() {
                sink();
            }
            return;
        };
        // How many of ours are right in front of a window, and the first visible one of anyone else's.
        let look = |from: HWND| {
            let (mut p, mut n) = (from, 0);
            loop {
                p = match unsafe { GetWindow(p, GW_HWNDPREV) } {
                    Ok(w) if !w.is_invalid() => w,
                    _ => return (None, n),
                };
                if mine.contains(&p) {
                    n += 1;
                } else if unsafe { IsWindowVisible(p).as_bool() } {
                    return (Some(p), n);
                }
            }
        };
        let topmost = |h: HWND| ex_style(h) & WS_EX_TOPMOST.0 != 0;
        let (next, n) = look(host);
        if n == mine.len() && ready() {
            return;
        }
        for h in &mine {
            unsafe {
                if IsIconic(*h).as_bool() {
                    let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
                }
            }
        }
        match next.filter(|w| !topmost(*w)) {
            Some(w) => {
                if !stack(w) {
                    sink();
                }
            }
            None => {
                // Windows lets nobody put a window in front of the one being used, except among those that
                // are always in front. Then join them, as far to the back as we may.
                if !stack(HWND_TOP) || look(host).1 < mine.len() {
                    stack(HWND_TOPMOST);
                    let mut p = look(host).0;
                    while let Some(w) = p.filter(|w| topmost(*w)) {
                        if stack(w) {
                            break;
                        }
                        p = look(w).0;
                    }
                }
            }
        }
        if crate::log::verbose() {
            let (w, n) = look(host);
            let after = w.map_or(String::new(), class_name);
            crate::log!("desktop: {n} of {} in front of {}, behind {after}", mine.len(), class_name(host));
        }
    }

    // ---- Drawing ----

    fn show_all(&mut self) {
        for i in 0..self.icons.len() {
            self.show(i);
        }
    }

    fn show(&mut self, i: usize) {
        let Some(accent) = self.want.as_ref().map(|w| w.accent) else { return };
        self.ask_picture(i);
        let look = Look {
            picked: self.picks.has(i),
            hot: self.hot == Some(i),
            faint: self.icons[i].e.hidden,
            nameless: self.rename.as_ref().is_some_and(|r| r.path == self.icons[i].e.path),
        };
        let g = self.grids[self.icons[i].spot.screen];
        let ic = &mut self.icons[i];
        let cell = g.cell(ic.spot.col, ic.spot.row);
        if ic.drawn == Some((look, cell)) {
            return;
        }
        if ic.name.is_empty() {
            let (size, room) = (TEXT * g.k, g.room());
            let (a, b) = two_lines(&ic.e.name, |s| self.font.width(s, size, 500) <= room);
            ic.name = [a, b].iter().filter_map(|s| self.font.print(s, size, room + 2.0, 500)).collect();
        }
        show_pixels(ic.win.hwnd, &face(&g, ic.pic.as_ref(), &ic.name, look, accent), (cell.l, cell.t));
        ic.drawn = Some((look, cell));
    }

    fn report(&self) {
        if crate::log::verbose() {
            let at = |i: &Icon| {
                let g = &self.grids[i.spot.screen];
                let p = g.picture(g.cell(i.spot.col, i.spot.row));
                format!("{}={},{}", i.e.name, (p.l + p.r) / 2, (p.t + p.b) / 2)
            };
            crate::log!("desktop icons: {}", self.icons.iter().map(at).collect::<Vec<_>>().join("; "));
        }
    }

    /// Change what is picked, and redraw what that affects.
    fn pick(&mut self, f: impl FnOnce(&mut Picks)) {
        f(&mut self.picks);
        self.show_all();
        if let Some(p) = self.single().map(|i| self.icons[i].e.path.clone()) {
            self.ask(Cmd::Peek(p, false));
        }
    }

    // ---- What is where ----

    fn icon_at(&self, x: i32, y: i32) -> Option<usize> {
        let near = |i: &Icon| {
            let g = &self.grids[i.spot.screen];
            let c = g.cell(i.spot.col, i.spot.row);
            if g.picture(c).inflate((3.0 * g.k) as i32).contains(x, y) {
                return true;
            }
            let wide = i.name.iter().map(|n| n.w as i32).max().unwrap_or(0) + (8.0 * g.k) as i32;
            let (l, t) = (c.l + (g.w - wide) / 2, c.t + g.name_top());
            irect(l, t, l + wide, t + (LINE * g.k) as i32 * i.name.len().max(1) as i32).contains(x, y)
        };
        self.icons.iter().position(near)
    }

    fn on_name(&self, i: usize, y: i32) -> bool {
        let (g, s) = (&self.grids[self.icons[i].spot.screen], self.icons[i].spot);
        y >= g.cell(s.col, s.row).t + g.name_top()
    }

    fn target_at(&mut self, x: i32, y: i32) -> Option<Onto> {
        let over = self.icon_at(x, y).filter(|i| {
            let e = &self.icons[*i].e;
            let mine = self.carried.iter().any(|c| c.0 == e.path);
            !mine && (e.is_place() || matches!(e.extension().as_str(), ".exe" | ".lnk" | ".bat" | ".cmd"))
        });
        if over != self.hot {
            let was = std::mem::replace(&mut self.hot, over);
            let n = self.icons.len();
            for i in [was, over].into_iter().flatten().filter(|i| *i < n) {
                self.show(i);
            }
        }
        match over {
            Some(i) => Some(Onto::Into(self.icons[i].e.path.clone())),
            None if !self.carried.is_empty() && !key_down(VK_CONTROL) && !key_down(VK_MENU) => Some(Onto::Stay),
            None => folder::known(&FOLDERID_Desktop).map(Onto::Into),
        }
    }

    fn single(&self) -> Option<usize> {
        self.picks.set.first().copied().filter(|i| self.picks.set.len() == 1 && *i < self.icons.len())
    }

    fn picked(&self) -> Vec<String> {
        self.picks.set.iter().filter_map(|i| self.icons.get(*i)).map(|i| i.e.path.clone()).collect()
    }

    // ---- Input ----

    fn event(&mut self, h: isize, ev: Ev) {
        if let Ev::WinEvent { event, .. } = ev {
            match event {
                EVENT_OBJECT_SHOW => self.after(0.0, Later::Hide),
                _ => {
                    self.order();
                    // Windows says so before it has finished rearranging them.
                    self.after(0.12, Later::Order);
                }
            }
            return;
        }
        let Some(o) = self.sheets.iter().chain(&self.seat).find(|s| s.id() == h).map(|s| s.rect) else { return };
        if let Ev::Down(..) = ev {
            self.sit(o);
        }
        match ev {
            Ev::Active(_) => self.say(Reply::Focus),
            Ev::Changed => {
                self.pace.changed(now());
                self.keep_up();
            }
            Ev::Down(Btn::Left, x, y) => self.pressed(x + o.l, y + o.t),
            Ev::Move(..) => self.moved(),
            Ev::Up(Btn::Left, ..) => self.released(),
            Ev::Double(x, y) => {
                self.press = None;
                self.later.retain(|l| l.1 != Later::Rename);
                if self.icon_at(x + o.l, y + o.t).is_some() {
                    self.command(FileCmd::Open);
                }
            }
            Ev::Down(Btn::Right, x, y) => {
                let at = self.icon_at(x + o.l, y + o.t);
                match at {
                    Some(i) if self.picks.has(i) => {}
                    Some(i) => self.pick(|p| p.only(i)),
                    None => self.pick(Picks::clear),
                }
            }
            Ev::Up(Btn::Right, x, y) => self.menu((x + o.l, y + o.t)),
            Ev::Landed(x, y) => self.let_go(x, y),
            Ev::DragLeave => {
                if let Some(i) = self.hot.take().filter(|i| *i < self.icons.len()) {
                    self.show(i);
                }
            }
            Ev::Wheel(d, ..) if key_down(VK_CONTROL) => {
                if let Some(w) = &self.want {
                    let to = (w.icon + d.signum() * 8.0).clamp(40.0, 112.0) as usize;
                    self.ask(Cmd::DesktopSize(to));
                }
            }
            Ev::Char(c) => self.char(c),
            Ev::Key { vk, down: true } => self.key(VIRTUAL_KEY(vk as u16)),
            // Alt+F4 here means the whole computer.
            Ev::Close => {
                std::thread::spawn(|| unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    if let Ok(s) = CoCreateInstance::<_, IShellDispatch>(&Shell, None, CLSCTX_ALL) {
                        let _ = s.ShutdownWindows();
                    }
                    CoUninitialize();
                });
            }
            _ => {}
        }
    }

    fn pressed(&mut self, x: i32, y: i32) {
        self.spoke = None;
        let more = key_down(VK_CONTROL) || key_down(VK_SHIFT);
        let p = match self.icon_at(x, y) {
            Some(i) => {
                let was = self.picks.has(i);
                if key_down(VK_CONTROL) {
                    self.pick(|p| p.toggle(i));
                } else if key_down(VK_SHIFT) {
                    self.pick(|p| p.through(i));
                } else if !was {
                    self.pick(|p| p.only(i));
                }
                Press::Icon(i, was && !more)
            }
            None => {
                if !more {
                    self.pick(Picks::clear);
                }
                Press::Box { kept: self.picks.clone() }
            }
        };
        self.press = Some((p, (x, y), false));
    }

    fn moved(&mut self) {
        let (x, y) = cursor();
        let Some((p, from, moving)) = &mut self.press else { return };
        *moving |= (x - from.0).abs().max((y - from.1).abs()) > 5;
        if !*moving {
            return;
        }
        let from = *from;
        match p {
            Press::Icon(..) => {
                self.press = None;
                let cell = |i: &usize| {
                    let ic = &self.icons[*i];
                    let c = self.grids[ic.spot.screen].cell(ic.spot.col, ic.spot.row);
                    (ic.e.path.clone(), (c.l - from.0, c.t - from.1))
                };
                self.carried = self.picks.set.iter().filter(|i| **i < self.icons.len()).map(cell).collect();
                self.drag = Some(self.picked());
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            Press::Box { kept } => {
                let kept = kept.clone();
                let r = irect(from.0.min(x), from.1.min(y), from.0.max(x) + 1, from.1.max(y) + 1);
                let inside = |i: &Icon| {
                    let g = &self.grids[i.spot.screen];
                    let c = g.cell(i.spot.col, i.spot.row);
                    let p = g.picture(c);
                    irect(p.l, p.t, p.r, c.b - (LINE * g.k) as i32).intersects(&r)
                };
                let hit = self.icons.iter().enumerate().filter(|i| inside(i.1)).map(|i| i.0).collect();
                let set = kept.set.symmetric_difference(&hit).copied().collect();
                if set != self.picks.set {
                    self.picks.set = set;
                    self.picks.at = self.picks.set.last().copied();
                    self.show_all();
                }
                if self.frame.is_none() {
                    self.frame = Window::layered("Selection");
                }
                if let Some(f) = &self.frame {
                    show_pixels(f.hwnd, &marquee(r.w(), r.h()), (r.l, r.t));
                    unsafe {
                        // In front of the icons, but behind every real window.
                        let first = self.icons.first().map(|i| i.win.hwnd).or(self.sheets.first().map(|s| s.hwnd));
                        let above = first.and_then(|h| GetWindow(h, GW_HWNDPREV).ok()).filter(|h| *h != f.hwnd && !h.is_invalid());
                        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
                        let above = above.filter(|a| ex_style(*a) & WS_EX_TOPMOST.0 == 0);
                        if above.is_none_or(|a| SetWindowPos(f.hwnd, Some(a), 0, 0, 0, 0, flags).is_err()) {
                            let _ = SetWindowPos(f.hwnd, None, 0, 0, 0, 0, flags | SWP_NOZORDER);
                        }
                    }
                }
            }
        }
    }

    fn released(&mut self) {
        self.frame = None;
        let Some((p, at, moving)) = self.press.take() else { return };
        if let (Press::Icon(i, true), false) = (p, moving) {
            if self.picks.set.len() > 1 {
                self.pick(|p| p.only(i));
            } else if self.on_name(i, at.1) {
                // A second click on a name, well after the first, means it is to be changed.
                self.after(unsafe { GetDoubleClickTime() } as f64 / 1000.0 + 0.05, Later::Rename);
            }
        }
    }

    /// Something was let go over the desktop: icons of ours take their new places, and files from
    /// elsewhere will turn up where they were dropped.
    fn let_go(&mut self, x: i32, y: i32) {
        if self.hot.is_some() {
            return;
        }
        if self.carried.is_empty() || key_down(VK_CONTROL) {
            self.landing = Some(((x, y), now() + 20.0));
            return;
        }
        let Some(s) = self.sheets.iter().position(|s| s.rect.contains(x, y)) else { return };
        let g = self.grids[s];
        let moved: Vec<(usize, Spot)> = self
            .carried
            .iter()
            .filter_map(|(p, (dx, dy))| {
                let i = self.icons.iter().position(|i| i.e.path == *p)?;
                let (c, r) = g.nearest(x + dx + g.w / 2, y + dy + g.h / 2);
                Some((i, spot(s, c, r)))
            })
            .collect();
        // Those that stay put come first, so that nothing is pushed aside.
        let still: Vec<usize> = (0..self.icons.len()).filter(|i| !moved.iter().any(|m| m.0 == *i)).collect();
        let want: Vec<Option<Spot>> = still.iter().map(|i| Some(self.icons[*i].spot)).chain(moved.iter().map(|m| Some(m.1))).collect();
        let who: Vec<usize> = still.into_iter().chain(moved.iter().map(|m| m.0)).collect();
        for (i, s) in who.into_iter().zip(settle(&want, &self.grids, &self.shade())) {
            self.move_to(i, s);
        }
        self.report();
        self.after(0.5, Later::Save);
    }

    fn move_to(&mut self, i: usize, s: Spot) {
        if self.grids[self.icons[i].spot.screen].icon != self.grids[s.screen].icon {
            // Another scale, where the name has to be printed afresh as well.
            self.icons[i].name.clear();
        }
        self.icons[i].spot = s;
        self.spots.insert(self.icons[i].e.path.to_lowercase(), s);
        self.show(i);
    }

    /// Line everything up afresh, in this order.
    fn arrange(&mut self, order: Vec<usize>) {
        let places = settle(&vec![None; order.len()], &self.grids, &self.shade());
        for (i, s) in order.into_iter().zip(places) {
            self.move_to(i, s);
        }
        self.report();
        self.after(0.5, Later::Save);
    }

    fn char(&mut self, c: char) {
        if now() - self.typed.1 > 0.9 {
            self.typed.0.clear();
        }
        if c == ' ' && self.typed.0.is_empty() {
            self.command(FileCmd::Look);
            return;
        }
        self.typed.0.push(c);
        self.typed.1 = now();
        let from = self.picks.at.map_or(0, |a| if self.typed.0.chars().count() == 1 { a + 1 } else { a });
        let names: Vec<Entry> = self.icons.iter().map(|i| i.e.clone()).collect();
        if let Some(i) = type_ahead(&names, &self.typed.0, from) {
            self.pick(|p| p.only(i));
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY) {
        let (ctrl, shift, alt) = (key_down(VK_CONTROL), key_down(VK_SHIFT), key_down(VK_MENU));
        let c = match k {
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let (dx, dy) = match k {
                    VK_LEFT => (-1, 0),
                    VK_RIGHT => (1, 0),
                    VK_UP => (0, -1),
                    _ => (0, 1),
                };
                let middle = |i: usize| {
                    let s = self.icons[i].spot;
                    let c = self.grids[s.screen].cell(s.col, s.row);
                    ((c.l + c.r) / 2, (c.t + c.b) / 2)
                };
                let n = self.icons.len();
                let to = match self.picks.at.filter(|i| *i < n && !self.picks.set.is_empty()) {
                    Some(a) => toward(middle(a), (0..n).filter(|i| *i != a).map(|i| (i, middle(i))), dx, dy),
                    // Nothing picked yet: begin where the icons do.
                    None => (0..n).min_by_key(|i| (self.icons[*i].spot.screen, self.icons[*i].spot.col, self.icons[*i].spot.row)),
                };
                if let Some(i) = to {
                    self.pick(|p| {
                        if shift && !p.set.is_empty() {
                            p.set.insert(i);
                            p.at = Some(i);
                        } else {
                            p.only(i);
                        }
                    });
                }
                return;
            }
            VK_APPS => {
                let at = self.picks.at.filter(|i| *i < self.icons.len()).map(|i| {
                    let s = self.icons[i].spot;
                    let c = self.grids[s.screen].cell(s.col, s.row);
                    ((c.l + c.r) / 2, (c.t + c.b) / 2)
                });
                return self.menu(at.unwrap_or_else(cursor));
            }
            VK_ESCAPE => return self.pick(Picks::clear),
            VK_RETURN if alt => FileCmd::Info,
            VK_RETURN => FileCmd::Open,
            VK_DELETE | VK_BACK if !ctrl => FileCmd::Trash,
            VK_F2 => FileCmd::Rename,
            VK_F5 => FileCmd::Refresh,
            VK_N if ctrl && shift => FileCmd::NewFolder,
            VK_N if ctrl => FileCmd::NewWindow,
            VK_C if ctrl && shift => FileCmd::CopyPath,
            VK_C if ctrl => FileCmd::Copy,
            VK_X if ctrl => FileCmd::Cut,
            VK_V if ctrl => FileCmd::Paste,
            VK_A if ctrl => FileCmd::SelectAll,
            VK_Z if ctrl => FileCmd::Undo,
            VK_D if ctrl => FileCmd::Duplicate,
            _ => return,
        };
        self.command(c);
    }

    fn menu(&mut self, at: (i32, i32)) {
        let f = |n: &str, c: FileCmd| Item::new(n, Cmd::File(c));
        let n = self.picks.set.len();
        let items = if n == 0 {
            self.spoke = Some((at, now() + 60.0));
            let sort = [("Name", SortBy::Name), ("Date Modified", SortBy::Date), ("Size", SortBy::Size), ("Kind", SortBy::Kind)];
            vec![
                f("New Folder", FileCmd::NewFolder).key("Ctrl+Shift+N"),
                Item::separator(),
                f("Paste", FileCmd::Paste).key("Ctrl+V"),
                f("Open in Terminal", FileCmd::Terminal),
                Item::separator(),
                Item::new("Change Wallpaper…", Cmd::Settings("wallpaper")),
                Item::new("Display Settings…", Cmd::Open("ms-settings:display".into())),
                Item::separator(),
                f("Clean Up", FileCmd::Tidy),
                Item::sub("Sort By", sort.into_iter().map(|(n, s)| f(n, FileCmd::Sort(s))).collect()),
                Item::separator(),
                f("More Options…", FileCmd::More),
            ]
        } else {
            let one = self.single().map(|i| self.icons[i].e.clone());
            let paths = self.picked();
            let real = paths.iter().all(|p| folder::is_path(p));
            if one.as_ref().is_some_and(|e| e.class == Class::Trash) {
                vec![
                    f("Open", FileCmd::Open),
                    Item::separator(),
                    Item::new("Empty Trash…", Cmd::EmptyTrash),
                    Item::separator(),
                    f("More Options…", FileCmd::More),
                ]
            } else {
                let with = one.as_ref().map(|e| self.openers.entry(e.extension()).or_insert_with(|| openers_of(e)).as_slice());
                file_items(one.as_ref(), n, real, real, with.unwrap_or(&[]))
            }
        };
        let anchor = irect(at.0, at.1, at.0 + 1, at.1 + 1);
        self.ask(Cmd::Menu(MenuRequest { items, anchor, place: At::At, owner: 8 }));
    }

    // ---- Doing things ----

    fn command(&mut self, c: FileCmd) {
        let paths = self.picked();
        let some = !paths.is_empty();
        let real: Vec<String> = paths.iter().filter(|p| folder::is_path(p)).cloned().collect();
        let Some(home) = folder::known(&FOLDERID_Desktop) else { return };
        // Copies and archives go beside the originals, which may be on the desktop everyone shares.
        let dir = real.first().and_then(|p| parent(p)).unwrap_or(&home).to_string();
        let free = |n: &str| free_name(n, |n| std::path::Path::new(&dir).join(n).exists());
        let verb = |v: &str| finder::run_errand(Errand::Verb { about: About::Items(paths.clone()), verb: v.into() });
        if matches!(c, FileCmd::NewFolder | FileCmd::Paste) {
            self.landing = self.spoke.take().filter(|s| now() < s.1).map(|s| (s.0, now() + 20.0));
        }
        match c {
            FileCmd::Open => self.say(Reply::Do(paths.into_iter().take(20).map(Cmd::Open).collect())),
            FileCmd::OpenNew => paths.iter().take(8).for_each(|p| finder::show(p, false)),
            FileCmd::OpenWith(p) => {
                if let Some(e) = self.single().map(|i| self.icons[i].e.path.clone()) {
                    if let Err(e) = folder::open_with(&e, &p) {
                        crate::log!("open with: {e}");
                    }
                }
            }
            FileCmd::NewWindow => finder::show("", false),
            FileCmd::Terminal => {
                let one = self.single().map(|i| &self.icons[i].e).filter(|e| e.class == Class::Folder);
                shell::terminal(one.map_or(&home, |e| &e.path));
            }
            FileCmd::NewFolder => {
                let name = free_name("untitled folder", |n| std::path::Path::new(&home).join(n).exists());
                self.fresh = Some((format!(r"{home}\{name}"), true));
                finder::run_errand(Errand::Change(Change::NewFolder(home, name)));
            }
            FileCmd::Copy if some => verb("copy"),
            FileCmd::Cut if some => verb("cut"),
            FileCmd::Paste => {
                finder::run_errand(Errand::Verb { about: About::Folder(home), verb: "paste".into() });
            }
            FileCmd::Undo => finder::run_errand(Errand::Undo),
            FileCmd::Info => match some {
                true => verb("properties"),
                false => finder::run_errand(Errand::Verb { about: About::Folder(home), verb: "properties".into() }),
            },
            FileCmd::Shortcut if some => verb("link"),
            FileCmd::Duplicate if !real.is_empty() => {
                let copy = |p: &String| {
                    let (stem, ext) = split_name(file_name(p));
                    (p.clone(), free(&format!("{stem} copy{ext}")))
                };
                finder::run_errand(Errand::Change(Change::Duplicate(real.iter().map(copy).collect())));
            }
            FileCmd::Compress if !real.is_empty() => {
                let stem = if real.len() == 1 { split_name(file_name(&real[0])).0 } else { "Archive" };
                let name = free(&format!("{stem}.zip"));
                let paths = real.iter().filter(|p| parent(p) == Some(&dir)).cloned().collect();
                finder::run_errand(Errand::Compress { dir: dir.clone(), paths, name });
            }
            FileCmd::Trash if !real.is_empty() => finder::run_errand(Errand::Change(Change::Trash(real))),
            FileCmd::EmptyTrash => self.ask(Cmd::EmptyTrash),
            FileCmd::Rename => {
                if let Some(i) = self.single() {
                    self.start_rename(i);
                }
            }
            FileCmd::CopyPath if some => {
                if let Some(s) = self.sheets.first() {
                    crate::ui::field::copy(s.hwnd, &paths.join("\r\n"));
                }
            }
            FileCmd::SelectAll => {
                let n = self.icons.len();
                self.pick(|p| p.all(n));
            }
            FileCmd::Look => {
                if let Some(i) = self.single() {
                    self.ask(Cmd::Peek(self.icons[i].e.path.clone(), true));
                }
            }
            FileCmd::Sort(by) => {
                let mut v: Vec<Entry> = self.icons.iter().map(|i| i.e.clone()).collect();
                sort(&mut v, by, false);
                let order = v.iter().filter_map(|e| self.icons.iter().position(|i| i.e.path == e.path)).collect();
                self.arrange(order);
            }
            FileCmd::Tidy => {
                let mut order: Vec<usize> = (0..self.icons.len()).collect();
                order.sort_by_key(|i| (self.icons[*i].spot.screen, self.icons[*i].spot.col, self.icons[*i].spot.row));
                self.arrange(order);
            }
            FileCmd::Refresh => {
                self.icons.iter_mut().for_each(|i| i.asked = Default::default());
                self.read();
            }
            FileCmd::More if some => finder::run_errand(Errand::Menu { about: About::Items(paths), at: cursor() }),
            FileCmd::More => {
                // Explorer's own menu for the desktop, from Explorer.
                let (x, y) = cursor();
                if let (Some(v), Some(h)) = (desktop::view(), desktop::host()) {
                    unsafe {
                        let _ = SetForegroundWindow(h);
                        let at = ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as isize;
                        let _ = PostMessageW(Some(v), WM_CONTEXTMENU, WPARAM(v.0 as usize), LPARAM(at));
                    }
                }
            }
            _ => {}
        }
    }

    // ---- Renaming ----

    fn start_rename(&mut self, i: usize) {
        self.end_rename(true);
        let ic = &self.icons[i];
        if !folder::is_path(&ic.e.path) {
            return;
        }
        let (g, name) = (self.grids[ic.spot.screen], ic.e.name.clone());
        let c = g.cell(ic.spot.col, ic.spot.row);
        let stem = if ic.e.is_place() { name.as_str() } else { split_name(&name).0 };
        let (h, y) = ((20.0 * g.k) as i32, c.t + g.name_top() - g.k as i32);
        unsafe {
            let how = WINDOW_STYLE(WS_POPUP.0 | WS_BORDER.0 | WS_VISIBLE.0 | (ES_CENTER | ES_AUTOHSCROLL) as u32);
            let (text, inst) = (HSTRING::from(name.as_str()), crate::ui::window::instance());
            let (x, w) = (c.l + (3.0 * g.k) as i32, g.w - (6.0 * g.k) as i32);
            let Ok(edit) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("EDIT"), &text, how, x, y, w, h, None, None, Some(inst), None) else {
                return;
            };
            let face = if os_build() >= 22000 { w!("Segoe UI Variable Text") } else { w!("Segoe UI") };
            let size = -(TEXT * g.k).round() as i32;
            let (set, out, clip) = (DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS);
            let font = CreateFontW(size, 0, 0, 0, 400, 0, 0, 0, set, out, clip, CLEARTYPE_QUALITY, 0, face);
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            // Typing replaces the name but leaves the extension.
            let end = stem.encode_utf16().count();
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(end as isize)));
            take_keyboard(edit);
            self.rename = Some(Rename { path: self.icons[i].e.path.clone(), edit, font });
        }
        self.show(i);
    }

    /// Keys that mean something other than typing while a name is being edited. True if this was one.
    fn rename_key(&mut self, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN || self.rename.as_ref().is_none_or(|r| r.edit != m.hwnd) {
            return false;
        }
        match VIRTUAL_KEY(m.wParam.0 as u16) {
            VK_RETURN | VK_TAB => self.end_rename(true),
            VK_ESCAPE => self.end_rename(false),
            _ => return false,
        }
        if let Some(s) = &self.seat {
            unsafe {
                let _ = SetForegroundWindow(s.hwnd);
            }
        }
        true
    }

    fn end_rename(&mut self, keep: bool) {
        let Some(r) = self.rename.take() else { return };
        let mut b = [0u16; 300];
        unsafe {
            let n = GetWindowTextW(r.edit, &mut b);
            let _ = DestroyWindow(r.edit);
            let _ = DeleteObject(r.font.into());
            let name = String::from_utf16_lossy(&b[..n.max(0) as usize]).trim().to_string();
            let Some(i) = self.icons.iter().position(|i| i.e.path == r.path) else { return };
            self.show(i);
            let e = self.icons[i].e.clone();
            if !keep || name == e.name || name.is_empty() {
                return;
            }
            // The extension may not be on show, but it is still part of the name.
            let ext = if e.is_place() || file_name(&e.path) == e.name { "" } else { split_name(file_name(&e.path)).1 };
            let full = format!("{name}{ext}");
            if bad_name(&full) {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONWARNING);
                return;
            }
            if let Some(p) = parent(&e.path) {
                let to = format!(r"{p}\{full}");
                self.spots.insert(to.to_lowercase(), self.icons[i].spot);
                self.fresh = Some((to, false));
            }
            // Show it at once, and look again later in case nothing came of it.
            self.icons[i].e.name = name;
            self.icons[i].name.clear();
            self.icons[i].drawn = None;
            self.show(i);
            self.after(5.0, Later::Read);
            finder::run_errand(Errand::Change(Change::Rename(e.path, full)));
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.save();
        self.sheets.iter().for_each(|s| dnd::revoke(s.hwnd));
        for h in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}
