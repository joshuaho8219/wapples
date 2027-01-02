//! What System Settings knows about this PC, how it finds out, and how it changes things.
//!
//! Much of this takes Windows a while, so nothing is asked or changed on the thread that draws.

use crate::gfx::image::Pixels;
use crate::logic::pods::state::Pods;
use crate::settings::*;
use crate::sys::pc::*;
use crate::sys::services::{self, RadioWhich, Radios};
use crate::sys::win::now;
use crate::sys::{core, dialogs};
use crate::ui::kit::{tag, Alert, Id, Tone};
use crate::ui::pics::Pics;
use crate::ui::pods::Pictures;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

/// A page, and what it is about if there are several like it.
#[derive(Clone, Debug, PartialEq)]
pub struct Where {
    pub page: &'static str,
    pub sub: String,
}

/// What a worker found out, and where to put it.
type Then = Box<dyn FnOnce(&mut Model) + Send>;
/// Something to change. Of several with one name, such as from a slider, only the last one counts.
type Deed = (&'static str, Box<dyn FnOnce() + Send>);

#[derive(Default)]
pub struct Facts {
    pub wifi: Option<wifi::Wifi>,
    pub joined: Option<wifi::Joined>,
    pub saved: Option<Vec<wifi::Saved>>,
    pub links: Option<Vec<net::Link>>,
    pub radios: Option<Radios>,
    pub devices: Option<Vec<bluetooth::Device>>,
    pub nearby: Vec<bluetooth::Device>,
    pub displays: Option<Vec<displays::Display>>,
    pub sharing: Option<displays::Share>,
    pub brightness: Option<f32>,
    pub energy: Option<energy::Energy>,
    pub outputs: Option<Vec<sound::Port>>,
    pub inputs: Option<Vec<sound::Port>>,
    pub level: Option<sound::Level>,
    pub input: Option<sound::Level>,
    pub voices: Vec<sound::Voice>,
    pub alerts: bool,
    pub mouse: Option<input::Mouse>,
    pub keys: Option<input::Keys>,
    /// Whether there is one at all, and what can be set.
    pub pad: Option<(bool, Option<input::Pad>)>,
    pub ease: Option<ease::Ease>,
    pub notices: Option<notices::Notices>,
    pub safety: Option<safety::Safety>,
    pub people: Option<Vec<people::Person>>,
    pub printers: Option<Vec<printers::Printer>>,
    pub updates: Option<update::Updates>,
    pub about: Option<about::About>,
    pub disks: Option<Vec<disks::Disk>>,
    pub fill: Vec<(disks::Kind, u64)>,
    /// That is all of them.
    pub filled: bool,
    pub login: Option<Vec<login::Item>>,
    pub programs: Option<Vec<programs::Program>>,
    pub clock: Option<time::Clock>,
    pub region: Option<time::Region>,
    pub saver: Option<saver::Saver>,
    pub password_after: Option<u32>,
    /// What kind of background Windows shows, as it counts them.
    pub background: u32,
    pub fit: i32,
}

/// Settings of a display that are only kept if the user can see to say so.
pub struct Trial {
    pub until: f64,
    pub undo: Box<dyn FnOnce() + Send>,
}

pub const PASSWORD: Id = tag("wifi password");
pub const PIN: Id = tag("bluetooth pin");
pub const ASK_PASSWORD: u32 = 1;
pub const ASK_KEEP: u32 = 2;
pub const ASK_FORGET: u32 = 3;
pub const ASK_UNINSTALL: u32 = 4;
pub const ASK_RESET: u32 = 5;
pub const ASK_PAIR: u32 = 6;
pub const TOLD: u32 = 9;

pub const CHOOSE_LOGIN: u32 = 1;
pub const CHOOSE_WALLPAPER: u32 = 2;
pub const CHOOSE_LOCK: u32 = 3;

pub struct Model {
    pub cfg: Settings,
    /// How the process with the dock has them.
    sent: Arc<Mutex<Settings>>,
    /// Ours have changed, and so may how this window looks.
    pub fresh: bool,
    edited: f64,
    pub hwnd: isize,
    pub f: Facts,
    pub here: Where,
    pub goto: Option<Where>,
    pub ask: Option<Alert>,
    pub choose: Option<dialogs::Ask>,
    /// The network that is being joined, or that a password is asked for.
    pub joining: Option<String>,
    /// The device that is being paired, and whoever waits for an answer to its question.
    pub pairing: Option<String>,
    pub answer: Option<Sender<Option<String>>>,
    pub wanted: Option<wifi::Net>,
    /// What a question is about.
    pub about: Option<Box<dyn FnOnce(&mut Model)>>,
    pub trial: Option<Trial>,
    /// Typed into the page, such as to find a program.
    pub filter: String,
    /// The shortcut that is waiting for its keys.
    pub binding: Option<usize>,
    pub close: bool,
    /// When to look at everything on the page again.
    pub stale: Option<f64>,
    /// Counts the pages opened, so that nobody works for one that is not there any more.
    pub visit: Arc<AtomicUsize>,
    busy: HashSet<&'static str>,
    tx: Sender<Then>,
    rx: Receiver<Then>,
    deeds: Sender<Deed>,
    pub core: isize,
    pub lock_picture: Option<Pixels>,
    pub lock_bitmap: Option<ID2D1Bitmap1>,
    /// Small copies of the built-in wallpapers, by day or by night.
    pub thumbs: (Option<bool>, Vec<Option<ID2D1Bitmap1>>),
    /// The user's own picture, and those of programs.
    pub face: Option<Option<ID2D1Bitmap1>>,
    pub icons: Pics,
    /// How the AirPods are doing, and pictures of them.
    pub pods: Option<Pods>,
    pub pictures: Pictures,
}

fn com() {
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

impl Model {
    pub fn new(cfg: Settings, core: isize) -> Model {
        let (tx, rx) = channel::<Then>();
        let (deeds, todo) = channel::<Deed>();
        let done = tx.clone();
        let news = tx.clone();
        crate::sys::pods::share::watch(move |p| {
            let sent = news.send(Box::new(move |m: &mut Model| m.pods = Some(p))).is_ok();
            core::wake(core);
            sent
        });
        // One after the other, so that the last choice is the one that stands.
        std::thread::spawn(move || {
            com();
            while let Ok(first) = todo.recv() {
                let mut all = vec![first];
                all.extend(todo.try_iter());
                let names: Vec<&str> = all.iter().map(|d| d.0).collect();
                for (i, (name, f)) in all.into_iter().enumerate() {
                    if name.is_empty() || !names[i + 1..].contains(&name) {
                        f();
                    }
                }
                let _ = done.send(Box::new(|m: &mut Model| m.stale = Some(now() + 0.45)));
                core::wake(core);
            }
        });
        Model {
            sent: Arc::new(Mutex::new(cfg.clone())),
            cfg,
            fresh: false,
            edited: 0.0,
            hwnd: 0,
            f: Facts::default(),
            here: Where { page: "general", sub: String::new() },
            goto: None,
            ask: None,
            choose: None,
            joining: None,
            pairing: None,
            answer: None,
            wanted: None,
            about: None,
            trial: None,
            filter: String::new(),
            binding: None,
            close: false,
            stale: None,
            visit: Arc::default(),
            busy: HashSet::new(),
            tx,
            rx,
            deeds,
            core,
            lock_picture: None,
            lock_bitmap: None,
            thumbs: (None, vec![]),
            face: None,
            icons: Pics::new(core, false),
            pods: crate::sys::pods::share::read(),
            pictures: Pictures::default(),
        }
    }

    /// Find something out, and do something with it once it is known. Nothing is asked twice at once.
    pub fn find<T: Send + 'static>(
        &mut self,
        name: &'static str,
        f: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Model, T) + Send + 'static,
    ) {
        if !self.busy.insert(name) {
            return;
        }
        let (tx, core) = (self.tx.clone(), self.core);
        std::thread::spawn(move || {
            com();
            let v = f();
            let _ = tx.send(Box::new(move |m: &mut Model| {
                m.busy.remove(name);
                then(m, v);
            }));
            core::wake(core);
        });
    }

    pub fn finding(&self, name: &str) -> bool {
        self.busy.contains(name)
    }

    /// For a worker that takes long: whether the page it works for is still open.
    pub fn while_here(&self) -> impl Fn() -> bool + Send + 'static {
        let (v, n) = (self.visit.clone(), self.visit.load(Ordering::Relaxed));
        move || v.load(Ordering::Relaxed) == n
    }

    /// For a worker that has something to tell before it is done.
    pub fn teller(&self) -> impl Fn(Then) + Send + 'static {
        let (tx, core) = (self.tx.clone(), self.core);
        move |t| {
            let _ = tx.send(t);
            core::wake(core);
        }
    }

    /// Change something.
    pub fn act(&self, name: &'static str, f: impl FnOnce() + Send + 'static) {
        let _ = self.deeds.send((name, Box::new(f)));
    }

    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok(f) = self.rx.try_recv() {
            f(self);
            any = true;
        }
        any | self.icons.poll()
    }

    // ---- Our own settings ----

    pub fn edit(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.cfg);
        self.cfg.sanitize();
        (self.fresh, self.edited) = (true, now());
        let (to, sent) = (self.cfg.clone(), self.sent.clone());
        self.act("settings", move || {
            let mut sent = sent.lock().unwrap();
            if let Some(p) = sent.patch(&to) {
                crate::apps::send(&p);
                *sent = to;
            }
        });
    }

    /// They were changed elsewhere.
    pub fn reloaded(&mut self, cfg: &Settings) {
        // What was changed here a moment ago may not be in the file yet.
        if now() - self.edited > 2.0 {
            self.cfg = cfg.clone();
            *self.sent.lock().unwrap() = cfg.clone();
        }
    }

    // ---- Getting about ----

    pub fn go(&mut self, page: &'static str) {
        self.go_sub(page, "");
    }

    pub fn go_sub(&mut self, page: &'static str, sub: &str) {
        self.goto = Some(Where { page, sub: sub.into() });
    }

    /// Open one of Windows' own pages.
    pub fn windows(&self, link: &str) {
        crate::sys::shell::open(link, None, None);
    }

    pub fn tell(&mut self, title: impl Into<String>, text: impl Into<String>) {
        self.ask = Some(Alert {
            about: TOLD,
            title: title.into(),
            text: text.into(),
            buttons: vec![("OK".into(), Tone::Main)],
            ..Default::default()
        });
    }

    /// Ask before doing something that cannot be undone.
    pub fn confirm(&mut self, about: u32, title: String, text: &str, yes: &str, then: impl FnOnce(&mut Model) + 'static) {
        self.about = Some(Box::new(then));
        self.ask = Some(Alert {
            about,
            title,
            text: text.into(),
            buttons: vec![(yes.into(), Tone::Danger), ("Cancel".into(), Tone::Plain)],
            ..Default::default()
        });
    }

    /// A device that is being paired has a question.
    pub fn ask_pairing(&mut self, name: &str, q: bluetooth::Question, tx: Sender<Option<String>>) {
        use bluetooth::Question::*;
        let (title, text, yes, field) = match &q {
            Same(n) => (format!("Does “{name}” show this number?"), n.clone(), "Yes", None),
            Type(n) => (format!("Type this on “{name}”"), format!("{n}\n\nThen press Enter there."), "OK", None),
            Number => (
                format!("What is the code of “{name}”?"),
                "It shows it, or it is printed on it. Often it is 0000.".into(),
                "Connect",
                Some((PIN, "Code", false)),
            ),
        };
        if matches!(q, Type(_)) {
            // It waits for what is typed there, not for anything here.
            let _ = tx.send(Some(String::new()));
        } else {
            self.answer = Some(tx);
        }
        let buttons = vec![(yes.into(), Tone::Main), ("Cancel".into(), Tone::Plain)];
        self.ask = Some(Alert { about: ASK_PAIR, title, text, buttons, field });
    }

    // ---- Wireless ----

    pub fn radio(&mut self, which: RadioWhich, on: bool) {
        match which {
            RadioWhich::Wifi if !on => self.f.wifi = Some(wifi::Wifi::Off),
            RadioWhich::Wifi => self.f.wifi = Some(wifi::Wifi::On(vec![])),
            RadioWhich::Bluetooth => {
                if let Some(r) = &mut self.f.radios {
                    r.bluetooth = Some(on);
                }
            }
        }
        self.act("radio", move || {
            services::radios(Some((which, on)));
        });
    }

    pub fn join(&mut self, n: wifi::Net, password: Option<String>) {
        let name = n.name.clone();
        self.joining = Some(name.clone());
        self.find(
            "join",
            move || wifi::join(&n, password.as_deref()),
            move |m, r| {
                m.joining = None;
                m.stale = Some(now());
                if let Err(e) = r {
                    m.tell(format!("“{name}” could not be joined"), e);
                }
            },
        );
    }
}
