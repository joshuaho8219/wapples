//! Qwen: the assistant's panel. Whatever is asked here is answered by a model that runs on this computer.

use super::*;
use crate::ai::brain::{Brain, News, Order};
use crate::ai::setup::Fetching;
use crate::ai::voice::{Ears, Heard, Listen, Voice};
use crate::ai::{engine, reading, store};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::icons::Icon;
use crate::logic::parts::{amount, Mind, Part, EARS, ENGINE, MINDS, TONGUES, VOICE, WAKE};
use crate::logic::prose::{self, Block};
use crate::logic::symbols::Sym;
use crate::logic::text::unhex;
use crate::logic::tongues::{self, Tongue, ENGLISH};
use crate::logic::writing::{Way, LANGUAGES};
use crate::settings::{Assistant, Speak};
use crate::sys::services::FileHit;
use crate::ui::kit::*;
use crate::ui::menu::{on_accent, Item};
use std::sync::mpsc::{channel, Receiver};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// One thing in the conversation, as it is shown.
#[derive(Clone, Debug)]
enum Turn {
    User(String),
    /// Whether it is complete, and whether it can take the place of what was selected.
    Answer(String, bool, bool),
    Did(Sym, String),
    Files(Vec<FileHit>),
    /// A question, a word about it, and what the user said to it.
    Wants(String, &'static str, Option<bool>),
    Trouble(String),
}

/// What the microphone is used for at the moment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hark {
    /// Somebody can speak.
    Open,
    /// It is another process that listens, the one that waits for the name.
    Called,
    /// What they said is being written down.
    Writing,
}

/// What outlives the panel: it can be closed and opened again without anything being forgotten.
struct Home {
    brain: Brain,
    ears: Option<Ears>,
    voice: Option<Voice>,
    /// How it is to speak, and when.
    how: Assistant,
    hark: Option<Hark>,
    /// How loud it was lately.
    levels: Vec<f32>,
    /// The answer is spoken, because the question was, or because all of them are.
    aloud: bool,
    by_voice: bool,
    /// How much of the answer has been said.
    reader: prose::Reader,
    /// The language that it is in, once that is clear.
    tongue: Option<Tongue>,
    /// Somebody was speaking here the last time anybody looked.
    spoke: bool,
    /// What is heard is typed wherever the keyboard is.
    dictating: bool,
    core: isize,
    turns: Vec<Turn>,
    /// The model is in memory, or on its way there.
    awake: bool,
    /// What it is busy with, if anything.
    busy: Option<String>,
    /// It is to think before it answers.
    thinks: bool,
    /// It has listened for an answer to its own question.
    waited: bool,
    /// What the user has asked so far, to ask again.
    asked: Vec<String>,
    fetching: Option<Fetching>,
    trouble: String,
    /// What is to be fetched, apart from what it cannot do without.
    wish: [bool; 3],
    /// The natural voice is on its way, for somebody who has not had it before.
    new_voice: bool,
    mind: &'static str,
    /// Something has come to the front, so the panel goes away by itself once nothing else is going on.
    leads: bool,
    gone: Option<f64>,
    /// Show what there is to download, although it could be asked something.
    choosing: bool,
}

thread_local! {
    static HOME: RefCell<Option<Home>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Home) -> T) -> Option<T> {
    HOME.with(|h| h.borrow_mut().as_mut().map(f))
}

/// Parts that can be had as well: what they are for, and what they are.
fn extras(mind: &'static Mind) -> [(&'static str, &'static str, Vec<&'static Part>); 3] {
    [
        ("See the screen and pictures", "Ask about whatever you are looking at", vec![&mind.eyes]),
        ("Understand speech", "Talk to it, and dictate anywhere", vec![&EARS, &WAKE]),
        ("A natural voice", "In eight languages. Windows\u{2019} voices speak the others", vec![&VOICE, &TONGUES]),
    ]
}

/// Let go of everything, because the process is to end.
pub fn quit() {
    HOME.with(|h| h.borrow_mut().take());
}

/// Some settings have changed. That counts for what is going on without a panel too.
pub fn reloaded(new: &Assistant) {
    with(|h| {
        let speaks = |a: &Assistant| (a.voice.clone(), a.only().map(String::from), a.voices.clone(), a.pace);
        if speaks(new) != speaks(&h.how) {
            h.voice = None;
        }
        let mind = engine::mind(&new.mind).part.id;
        if new.mind != h.how.mind && h.mind != mind {
            h.mind = mind;
            h.brain.tell(Order::Use(mind.into()));
        }
        h.how = new.clone();
    });
}

/// Whether the process has to stay although there is no window.
pub fn stays() -> bool {
    with(|h| h.awake || h.fetching.is_some()).unwrap_or(false)
}

/// Take in what has come in the meantime. Returns whether there is anything new to show.
pub fn hear(_: &mut Ctx) -> bool {
    with(|h| {
        let mut any = false;
        while let Some(n) = h.brain.hear() {
            any = true;
            h.take(n);
        }
        while let Some(n) = h.ears.as_ref().and_then(|e| e.heard.try_recv().ok()) {
            any = true;
            h.listened(n);
        }
        h.go_on();
        // The button that stops it comes and goes.
        let speaks = h.speaking();
        any |= std::mem::replace(&mut h.spoke, speaks) != speaks;
        if let Some(over) = h.fetching.as_ref().and_then(|f| f.look().over) {
            h.fetching = None;
            let all = over.is_ok();
            // Whoever has stopped it knows that.
            h.trouble = over.err().filter(|e| *e != crate::ai::fetch::Why::Stopped).map(|e| e.words()).unwrap_or_default();
            if all {
                if std::mem::take(&mut h.new_voice) {
                    // Whoever gets it wants to hear it.
                    h.voice = None;
                }
                h.brain.tell(Order::Warm);
                (h.awake, h.choosing) = (true, false);
                // The shortcut for dictation depends on what there is.
                std::thread::spawn(|| core::ask_main(crate::app::ipc::PARTS, ""));
            }
        }
        any || h.fetching.is_some()
    })
    .unwrap_or(false)
}

impl Home {
    fn new(cx: &Ctx) -> Home {
        let mind = engine::mind(&cx.cfg.assistant.mind);
        Home {
            brain: Brain::start(id(cx.core), &cx.cfg.assistant.mind),
            ears: None,
            voice: None,
            how: cx.cfg.assistant.clone(),
            hark: None,
            levels: vec![],
            aloud: false,
            by_voice: false,
            reader: Default::default(),
            tongue: None,
            spoke: false,
            dictating: false,
            core: id(cx.core),
            turns: vec![],
            awake: false,
            busy: None,
            thinks: false,
            waited: false,
            asked: vec![],
            fetching: None,
            trouble: String::new(),
            wish: [true, true, false],
            new_voice: false,
            mind: mind.part.id,
            leads: false,
            gone: None,
            choosing: false,
        }
    }

    // ---- By voice ----

    /// Listen to what the user says next.
    fn listen(&mut self) {
        self.hush();
        // What is said may be the answer to its own question.
        if !self.asks() {
            self.brain.stop();
            self.finish();
        }
        if !store::has(&EARS) {
            (self.choosing, self.wish) = (true, [false, true, false]);
            return;
        }
        let core = self.core;
        self.ears.get_or_insert_with(|| Ears::start(core)).listen(Listen::Once);
        (self.hark, self.levels, self.gone) = (Some(Hark::Open), vec![], None);
        if self.how.speak != Speak::Never {
            self.voice().warm();
        }
    }

    /// Stop listening, and forget what was heard.
    fn deafen(&mut self) {
        if let Some(e) = &self.ears {
            e.stop();
        }
        self.hark = None;
    }

    fn listened(&mut self, h: Heard) {
        match h {
            Heard::Open => self.hark = Some(Hark::Open),
            Heard::Writing => self.hark = Some(Hark::Writing),
            Heard::Text(t) if self.dictating => type_out(&t),
            Heard::Text(t) => {
                if crate::log::verbose() {
                    crate::log!("heard: {t}");
                }
                let said = crate::logic::ears::after_name(&t).trim().to_string();
                self.hark = None;
                if said.chars().any(char::is_alphanumeric) {
                    self.ask(&said, 0, true);
                } else {
                    // Only its name, so there is more to come.
                    self.listen();
                }
            }
            Heard::Done if self.hark == Some(Hark::Open) && !self.dictating => {}
            Heard::Done | Heard::Nothing => self.hark = None,
            Heard::Failed(e) => {
                self.hark = None;
                self.turns.push(Turn::Trouble(e));
            }
        }
        if self.hark.is_none() {
            self.dictating = false;
        }
    }

    fn voice(&mut self) -> &Voice {
        let (core, how) = (self.core, &self.how);
        self.voice.get_or_insert_with(|| Voice::start(core, how))
    }

    /// Say something of our own, which is always in English.
    fn say(&mut self, t: &str) {
        self.voice().say(t, Some(ENGLISH));
    }

    fn speaking(&self) -> bool {
        self.voice.as_ref().is_some_and(Voice::speaking)
    }

    /// Something new is asked or to be done. What comes of it is spoken if it was asked for aloud, or if everything is.
    fn begin(&mut self, by_voice: bool) {
        self.hush();
        self.by_voice = by_voice;
        self.aloud = self.how.speak == Speak::Always || by_voice && self.how.speak == Speak::Asked;
        (self.reader, self.tongue) = (Default::default(), None);
        if self.aloud {
            self.voice().warm();
        }
    }

    fn hush(&mut self) {
        if let Some(v) = &self.voice {
            v.stop();
        }
        self.aloud = false;
    }

    /// Read out what there is of the answer, sentence by sentence.
    fn read_out(&mut self, all: bool) {
        if !self.aloud {
            return;
        }
        let Some(Turn::Answer(t, ..)) = self.turns.last().cloned() else { return };
        // The first sentence may be too short to tell.
        self.tongue = self.tongue.or_else(|| tongues::of(&t));
        let tongue = self.tongue;
        while let Some(s) = self.reader.next(&t, all) {
            self.voice().say(&s, tongue);
        }
    }

    /// Whoever was asked something back can answer right away.
    fn go_on(&mut self) {
        let silent = !self.speaking();
        // Whoever has asked aloud can say yes or no aloud as well.
        if self.aloud && self.by_voice && silent && self.hark.is_none() && !self.waited && self.asks() {
            self.waited = true;
            self.listen();
        }
        if self.aloud && self.by_voice && self.busy.is_none() && silent && self.hark.is_none() {
            let asks = matches!(self.turns.last(), Some(Turn::Answer(t, true, _)) if t.trim_end().ends_with(['?', '？']));
            self.aloud = false;
            if asks {
                self.listen();
            }
        }
    }

    /// The answer that is being given.
    fn answer(&mut self) -> &mut Turn {
        if !matches!(self.turns.last(), Some(Turn::Answer(_, false, _))) {
            self.turns.push(Turn::Answer(String::new(), false, false));
        }
        self.turns.last_mut().unwrap()
    }

    /// Whether it is the user's turn to say yes or no.
    fn asks(&self) -> bool {
        self.turns.iter().any(|t| matches!(t, Turn::Wants(.., None)))
    }

    /// Nothing more comes of the last answer.
    fn finish(&mut self) {
        self.busy = None;
        match self.turns.last_mut() {
            Some(Turn::Answer(t, ..)) if t.trim().is_empty() => {
                self.turns.pop();
            }
            Some(Turn::Answer(_, done, _)) => *done = true,
            _ => {}
        }
        if self.asks() {
            nods(false);
        }
        for t in &mut self.turns {
            if let Turn::Wants(.., said @ None) = t {
                *said = Some(false);
            }
        }
    }

    /// Something was done in between.
    fn did(&mut self, sym: Sym, t: String) {
        self.read_out(true);
        self.reader = Default::default();
        // What was said before that is a part of it.
        if let Some(Turn::Answer(s, done, _)) = self.turns.last_mut() {
            if s.trim().is_empty() {
                self.turns.pop();
            } else {
                *done = true;
            }
        }
        self.turns.push(Turn::Did(sym, t));
    }

    fn take(&mut self, n: News) {
        match n {
            News::Awake(ready) => {
                self.awake = true;
                if self.busy.is_some() {
                    self.busy = Some(if ready { "Thinking" } else { "Waking up" }.into());
                }
            }
            News::Busy(t) => self.busy = Some(t),
            News::Says(t) => {
                if let Turn::Answer(s, ..) = self.answer() {
                    *s = t;
                }
                self.read_out(false);
            }
            News::Tongue(t) => self.tongue = Some(t),
            News::Did(sym, t, files) => {
                self.did(sym, t.clone());
                if self.aloud {
                    self.say(&t);
                }
                if !files.is_empty() {
                    self.turns.push(Turn::Files(files));
                }
            }
            // Nobody needs to hear that.
            News::Saw(sym, t) => self.did(sym, t),
            News::Leads => self.leads = true,
            News::Wants(q, why) => {
                if self.aloud {
                    self.say(&q);
                }
                self.turns.push(Turn::Wants(q, why, None));
                // Whoever wears AirPods can nod.
                nods(true);
                self.waited = false;
            }
            News::Done => {
                self.read_out(true);
                self.finish();
                if crate::log::verbose() {
                    let last = self.turns.iter().rev().take_while(|t| !matches!(t, Turn::User(_))).collect::<Vec<_>>();
                    crate::log!("done: {}", format!("{last:?}").chars().take(900).collect::<String>());
                }
                if std::mem::take(&mut self.leads) {
                    self.gone = Some(now() + 3.0);
                }
            }
            News::Failed(e) => {
                self.finish();
                self.leads = false;
                if self.aloud {
                    self.say(&e);
                }
                self.turns.push(Turn::Trouble(e));
            }
            News::Asleep => self.awake = false,
        }
    }

    /// The user says yes or no to what it asks about.
    fn allow(&mut self, yes: bool) {
        nods(false);
        for t in &mut self.turns {
            if let Turn::Wants(.., said @ None) = t {
                *said = Some(yes);
            }
        }
        self.brain.tell(Order::Allow(yes));
    }

    fn ask(&mut self, said: &str, own: isize, by_voice: bool) {
        let said = said.trim();
        if said.is_empty() {
            return;
        }
        // To a question of its own, yes and no are answers. Anything else is something new.
        if let Some(yes) = crate::logic::phrases::agrees(said).filter(|_| self.asks()) {
            self.deafen();
            self.hush();
            return self.allow(yes);
        }
        self.deafen();
        self.finish();
        self.begin(by_voice);
        self.turns.push(Turn::User(said.to_string()));
        self.asked.retain(|a| a != said);
        self.asked.push(said.to_string());
        (self.busy, self.awake, self.gone, self.leads) = (Some("Thinking".into()), true, None, false);
        self.brain.tell(Order::Ask { said: said.to_string(), front: front(), own, think: self.thinks });
    }

    fn work(&mut self, way: Way, text: &str) {
        self.finish();
        self.begin(false);
        if let Way::Translate(to) = way {
            self.tongue = tongues::named(to);
        }
        let name = match way {
            Way::Translate(to) => format!("Translate into {to}"),
            w => w.name().to_string(),
        };
        self.turns.push(Turn::User(name));
        self.turns.push(Turn::Answer(String::new(), false, way.replaces()));
        (self.busy, self.awake, self.gone) = (Some("Thinking".into()), true, None);
        self.brain.tell(Order::Work { way, text: text.to_string() });
    }

    fn stop(&mut self) {
        self.brain.stop();
        self.hush();
        self.deafen();
        self.finish();
    }

    fn begin_anew(&mut self) {
        self.stop();
        self.turns.clear();
        self.gone = None;
        self.brain.tell(Order::New);
    }
}

/// Have AirPods tell whether whoever wears them nods, or not any more.
fn nods(on: bool) {
    std::thread::spawn(move || crate::sys::pods::share::ask(&crate::logic::pods::state::Order::Nod(on)));
}

/// Write something where the keyboard is, as if it had been typed.
fn type_out(t: &str) {
    let key = |wk: VIRTUAL_KEY, c: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: wk, wScan: c, dwFlags: flags, ..Default::default() } },
    };
    let (none, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    let mut all = vec![];
    for c in crate::logic::ears::typed(t).encode_utf16() {
        if c == b'\n' as u16 {
            // By itself, Enter sends what has been written in many programs.
            all.extend([key(VK_SHIFT, 0, none), key(VK_RETURN, 0, none), key(VK_RETURN, 0, up), key(VK_SHIFT, 0, up)]);
        } else {
            all.extend([key(VIRTUAL_KEY(0), c, KEYEVENTF_UNICODE), key(VIRTUAL_KEY(0), c, KEYEVENTF_UNICODE | up)]);
        }
    }
    for some in all.chunks(64) {
        unsafe { SendInput(some, size_of::<INPUT>() as i32) };
    }
}

/// The user closes the panel. What is being worked on goes on, but not aloud.
fn shut(cx: &mut Ctx, own: isize) {
    with(|h| {
        h.hush();
        h.deafen();
    });
    cx.cmd(Cmd::CloseWindow(own));
}

/// Whether there is everything that it cannot do without.
fn installed(mind: &Mind) -> bool {
    store::has(&ENGINE) && store::has(&mind.part)
}

/// The window that was in use before the panel: the first one that is somebody else's.
fn front() -> isize {
    let (mut h, me) = (unsafe { GetTopWindow(None) }.unwrap_or_default(), unsafe { GetCurrentProcessId() });
    for _ in 0..2000 {
        if h.is_invalid() {
            break;
        }
        if window_pid(h).0 != me && !unsafe { IsIconic(h).as_bool() } && is_app_window(h) {
            return id(h);
        }
        h = unsafe { GetWindow(h, GW_HWNDNEXT) }.unwrap_or_default();
    }
    0
}

/// What the user did in the panel, to be dealt with once it has been drawn.
enum Act {
    Ask(String),
    Work(Way),
    Languages(Rect),
    Allow(bool),
    Copy(String),
    Replace(String),
    Open(String),
    Reveal(String),
    Stop,
    New,
    Menu(Rect),
    Close,
    Fetch,
    NoFetch,
    /// Listen, take what was heard until now, or forget it.
    Listen,
    Heard,
    Deafen,
    Choose(bool),
}

pub struct Qwen {
    place: IRect,
    /// How tall the panel is, and how tall it would like to be.
    tall: f32,
    want: f32,
    /// How much there was to read when it was last scrolled to the end.
    read: f32,
    /// What is selected in the window in use, and who is asking that.
    marked: Option<String>,
    /// Nothing has been done with that since it was found.
    offer: bool,
    window: isize,
    asking: Option<Receiver<Option<String>>>,
    /// Which of the earlier questions is in the field.
    back: usize,
    browser: bool,
    /// How much has been said.
    count: usize,
}

const WIDE: f32 = 404.0;
const HEAD: f32 = 46.0;
const FOOT: f32 = 58.0;
const MOST: f32 = 640.0;
const FIELD: Id = tag("ask the assistant");
const BODY: Id = tag("the conversation");
const SIZE: Id = tag("which model");
const LANGUAGE: Id = tag("which language");
const TEXT: Style = Style::new(13.5).wrapped();

impl Qwen {
    pub fn new(cx: &mut Ctx, what: &str) -> Qwen {
        HOME.with(|h| {
            h.borrow_mut().get_or_insert_with(|| Home::new(cx));
        });
        let m = cx.focus_monitor();
        let px = |v: f32| (v * m.scale).round() as i32;
        let tall = HEAD + 200.0 + FOOT;
        let (x, y) = (m.work.r - px(WIDE + 12.0), m.work.t + px(10.0));
        let mut q = Qwen {
            place: irect(x, y, x + px(WIDE), y + px(tall)),
            tall,
            want: tall,
            read: 0.0,
            marked: None,
            offer: false,
            window: 0,
            asking: None,
            back: 0,
            browser: false,
            count: 0,
        };
        q.look_around(id(cx.core));
        if with(|h| installed(engine::mind(h.mind))).unwrap_or(false) {
            // It takes a moment, in which the user is still writing.
            with(|h| {
                h.awake = true;
                h.brain.tell(Order::Warm);
            });
        }
        q.request(what);
        q
    }

    /// See what the user has been doing.
    fn look_around(&mut self, core: isize) {
        self.window = front();
        self.browser = matches!(class_name(hw(self.window)).as_str(), "MozillaWindowClass")
            || class_name(hw(self.window)).starts_with("Chrome_WidgetWin");
        self.marked = None;
        let (to, from) = channel();
        let w = self.window;
        std::thread::spawn(move || {
            let _ = to.send(Some(w).filter(|w| *w != 0).and_then(reading::marked));
            core::wake(core);
        });
        self.asking = Some(from);
    }

    fn request(&mut self, what: &str) {
        if let Some(t) = what.strip_prefix("ask:").and_then(unhex) {
            with(|h| h.ask(&t, 0, false));
        } else if let Some(said) = what.strip_prefix("nod:") {
            with(|h| {
                if h.asks() {
                    h.deafen();
                    h.hush();
                    h.allow(said == "yes");
                }
            });
        } else if what == "listen" {
            with(Home::listen);
        } else if what == "choose" {
            with(|h| h.choosing = true);
        } else if what == "woken" {
            // Another process hears them out.
            with(|h| {
                h.stop();
                (h.hark, h.levels, h.gone) = (Some(Hark::Called), vec![], None);
                if h.how.speak != Speak::Never {
                    h.voice().warm();
                }
                let core = h.core;
                h.ears.get_or_insert_with(|| Ears::start(core)).listen(Listen::Warm);
            });
        } else if let Some(file) = what.strip_prefix("heard:") {
            with(|h| match file {
                "" => h.hark = None,
                f => {
                    h.hark = Some(Hark::Writing);
                    let core = h.core;
                    h.ears.get_or_insert_with(|| Ears::start(core)).listen(Listen::File(f.into()));
                }
            });
        }
    }

    // ---- The conversation ----

    fn blocks(&self, ui: &mut Ui, text: &str, x: f32, mut y: f32, w: f32) -> f32 {
        let ink = ui.th.ink;
        let from = y;
        for b in prose::blocks(text) {
            let (left, style, gap, s) = match &b {
                Block::Text(s) => (0.0, TEXT, 7.0, s),
                Block::Head(s) => (0.0, TEXT.semi(), 5.0, s),
                Block::Item(deep, mark, s) => {
                    let at = *deep as f32 * 14.0;
                    ui.text(mark, rect(x + at, y, 20.0, 20.0), Style::new(13.5), ink.alpha(0.7));
                    (at + 16.0 + (mark.chars().count().saturating_sub(1) as f32 * 4.0), TEXT, 4.0, s)
                }
                Block::Code(s) => {
                    let st = Style::new(12.0).wrapped();
                    let h = ui.c.measure(s, st, w - 20.0).1;
                    ui.c.fill_round(rect(x, y, w, h + 16.0), 9.0, ink.alpha(0.08));
                    ui.text(s, rect(x + 10.0, y + 8.0, w - 20.0, h + 2.0), st, ink.alpha(0.92));
                    y += h + 24.0;
                    continue;
                }
            };
            let h = ui.c.measure(s, style, w - left).1;
            ui.text(s, rect(x + left, y, w - left, h + 2.0), style, ink);
            y += h + gap;
        }
        y - from
    }

    /// Draw one thing that was said or done. Returns how tall it is.
    fn turn(&self, ui: &mut Ui, i: usize, t: &Turn, y: f32, acts: &mut Vec<Act>) -> f32 {
        let (x, w, ink) = (16.0, ui.w - 32.0, ui.th.ink);
        match t {
            Turn::User(s) => {
                let most = w * 0.82;
                let (tw, th) = ui.c.measure(s, TEXT, most - 24.0);
                let b = rect(x + w - tw - 24.0, y, tw + 24.0, th + 14.0);
                let c = ui.th.accent;
                ui.c.fill_round(b, 15.0, c);
                ui.text(s, rect(b.x + 12.0, b.y + 7.0, tw + 2.0, th + 2.0), TEXT, on_accent(c));
                b.h + 12.0
            }
            Turn::Answer(s, done, replaces) => {
                let mut h = self.blocks(ui, s, x, y, w);
                // Only the last one, or the panel would be full of them.
                let last = i + 1 == self.count;
                if *done && last && !s.trim().is_empty() {
                    let b = rect(x - 5.0, y + h, 26.0, 24.0);
                    let t = ui.touch(nth("copy answer", i), b, "Copy");
                    ui.c.symbol(Sym::Copy, Rect::from_center(b.cx(), b.cy(), 14.0, 14.0), ink.alpha(if t.hover { 0.95 } else { 0.5 }));
                    if t.clicked {
                        acts.push(Act::Copy(s.clone()));
                    }
                    let mut right = b.right();
                    // In place of what was selected there, or wherever the caret is.
                    if self.window != 0 {
                        let name = if *replaces { "Replace" } else { "Insert" };
                        let n = ui.width(name, Style::new(12.0).medium()) + 22.0;
                        let r = rect(b.right() + 4.0, y + h, n, 24.0);
                        let t = ui.touch(nth("replace", i), r, name);
                        ui.c.fill_round(r, 12.0, ink.alpha(if t.hover { 0.16 } else { 0.08 }));
                        ui.text(name, r, Style::new(12.0).medium().center(), ink.alpha(0.85));
                        if t.clicked {
                            acts.push(Act::Replace(s.clone()));
                        }
                        right = r.right();
                    }
                    // For what is long enough to be one.
                    if s.chars().count() >= 120 {
                        let name = "Save as Document";
                        let n = ui.width(name, Style::new(12.0).medium()) + 22.0;
                        let r = rect(right + 6.0, y + h, n, 24.0);
                        let t = ui.touch(nth("save answer", i), r, name);
                        ui.c.fill_round(r, 12.0, ink.alpha(if t.hover { 0.16 } else { 0.08 }));
                        ui.text(name, r, Style::new(12.0).medium().center(), ink.alpha(0.85));
                        if t.clicked {
                            // The same as saying so.
                            acts.push(Act::Ask("Save it as a document".into()));
                        }
                    }
                    h += 28.0;
                }
                h + 8.0
            }
            Turn::Did(sym, s) => {
                let th = ui.c.measure(s, TEXT, w - 54.0).1;
                let b = rect(x, y, w, (th + 16.0).max(36.0));
                ui.c.fill_round(b, 12.0, ink.alpha(0.07));
                ui.c.symbol(*sym, rect(b.x + 11.0, b.y + 9.0, 18.0, 18.0), ink.alpha(0.8));
                ui.text(s, rect(b.x + 40.0, b.y + 8.0, w - 52.0, th + 2.0), TEXT, ink);
                b.h + 10.0
            }
            Turn::Files(all) => {
                let b = rect(x, y, w, all.len() as f32 * 40.0 + 8.0);
                ui.c.fill_round(b, 12.0, ink.alpha(0.07));
                for (n, f) in all.iter().enumerate() {
                    let r = rect(b.x + 4.0, b.y + 4.0 + n as f32 * 40.0, b.w - 8.0, 40.0);
                    let t = ui.touch(nth("found file", i * 16 + n), r, &f.name);
                    if t.hover {
                        ui.c.fill_round(r, 9.0, ink.alpha(0.09));
                    }
                    ui.c.symbol(Sym::File, rect(r.x + 8.0, r.cy() - 9.0, 18.0, 18.0), ink.alpha(0.75));
                    ui.text(&f.name, rect(r.x + 36.0, r.y + 4.0, r.w - 70.0, 17.0), Style::new(13.0).medium(), ink);
                    let dir = f.path.rsplit_once('\\').map_or("", |p| p.0);
                    ui.text(dir, rect(r.x + 36.0, r.y + 20.0, r.w - 70.0, 15.0), Style::new(11.0), ink.alpha(0.6));
                    let b = rect(r.right() - 32.0, r.cy() - 13.0, 26.0, 26.0);
                    let s = ui.touch(nth("reveal file", i * 16 + n), b, "Show in Finder");
                    ui.c.symbol(Sym::Folder, b.inset(6.0, 6.0), ink.alpha(if s.hover { 0.95 } else { 0.45 }));
                    if s.clicked {
                        acts.push(Act::Reveal(f.path.clone()));
                    } else if t.clicked {
                        acts.push(Act::Open(f.path.clone()));
                    }
                }
                b.h + 10.0
            }
            Turn::Wants(q, why, said) => {
                let th = ui.c.measure(q, TEXT.medium(), w - 24.0).1;
                let b = rect(x, y, w, th + 32.0 + if said.is_none() { 40.0 } else { 4.0 });
                ui.c.fill_round(b, 12.0, ink.alpha(0.07));
                ui.text(q, rect(b.x + 12.0, b.y + 9.0, w - 24.0, th + 2.0), TEXT.medium(), ink);
                let note = match said {
                    None => why,
                    Some(true) => "You agreed.",
                    Some(false) => "Not done.",
                };
                ui.text(note, rect(b.x + 12.0, b.y + 10.0 + th, w - 24.0, 18.0), Style::new(11.5), ink.alpha(0.62));
                if said.is_none() {
                    let n = (w - 32.0) * 0.5;
                    let at = b.bottom() - 36.0;
                    if ui.button_as(nth("disagree", i), rect(b.x + 12.0, at, n, 28.0), "Don\u{2019}t", Tone::Plain, true) {
                        acts.push(Act::Allow(false));
                    }
                    if ui.button_as(nth("agree", i), rect(b.x + 20.0 + n, at, n, 28.0), "Go Ahead", Tone::Main, true) {
                        acts.push(Act::Allow(true));
                    }
                }
                b.h + 10.0
            }
            Turn::Trouble(s) => {
                let th = ui.c.measure(s, TEXT, w - 54.0).1;
                let b = rect(x, y, w, (th + 16.0).max(36.0));
                ui.c.fill_round(b, 12.0, hex(0xf04438).alpha(0.16));
                ui.c.symbol(Sym::Info, rect(b.x + 11.0, b.y + 9.0, 18.0, 18.0), ink.alpha(0.85));
                ui.text(s, rect(b.x + 40.0, b.y + 8.0, w - 52.0, th + 2.0), TEXT, ink);
                b.h + 10.0
            }
        }
    }

    /// What to begin with.
    fn ideas(&self, ui: &mut Ui, mut y: f32, acts: &mut Vec<Act>) -> f32 {
        let (x, w, ink, from) = (16.0, ui.w - 32.0, ui.th.ink, y);
        if let Some(t) = &self.marked {
            return self.tools(ui, t, y, acts);
        }
        ui.text("How can I help?", rect(x, y, w, 26.0), Style::new(18.0).semi(), ink);
        y += 34.0;
        let first = if self.browser { ("Summarize this page", Sym::Words) } else { ("What is on my screen?", Sym::Eye) };
        let all = [
            first,
            ("What is on my calendar today?", Sym::Calendar),
            ("Set a timer for 10 minutes", Sym::Timer),
            ("Why is my PC slow?", Sym::Chip),
        ];
        for (i, (s, sym)) in all.into_iter().enumerate() {
            let r = rect(x, y, w, 36.0);
            let t = ui.touch(nth("idea", i), r, s);
            ui.c.fill_round(r, 11.0, ink.alpha(if t.hover { 0.13 } else { 0.065 }));
            ui.c.symbol(sym, rect(r.x + 11.0, r.cy() - 8.5, 17.0, 17.0), ink.alpha(0.78));
            ui.text(s, rect(r.x + 40.0, r.y, w - 52.0, r.h), Style::new(13.0), ink);
            if t.clicked {
                acts.push(Act::Ask(s.into()));
            }
            y += 41.0;
        }
        y - from
    }

    /// What can be done with a text that is selected.
    fn tools(&self, ui: &mut Ui, text: &str, mut y: f32, acts: &mut Vec<Act>) -> f32 {
        let (x, w, ink, from) = (16.0, ui.w - 32.0, ui.th.ink, y);
        ui.text("Selected Text", rect(x, y, w, 20.0), Style::new(12.0).semi(), ink.alpha(0.62));
        y += 22.0;
        let short: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(150).collect();
        let st = Style::new(13.0).wrapped();
        let h = ui.c.measure(&short, st, w - 24.0).1.min(52.0);
        ui.c.fill_round(rect(x, y, w, h + 16.0), 11.0, ink.alpha(0.065));
        ui.text(&short, rect(x + 12.0, y + 8.0, w - 24.0, h + 2.0), st, ink.alpha(0.9));
        y += h + 26.0;
        let n = 3;
        let cell = (w - 8.0 * (n - 1) as f32) / n as f32;
        for (i, way) in Way::ALL.into_iter().map(Some).chain([None]).enumerate() {
            let r = rect(x + (i % n) as f32 * (cell + 8.0), y + (i / n) as f32 * 38.0, cell, 32.0);
            let name = way.map_or("Translate\u{2026}", |w| w.name());
            let t = ui.touch(nth("way", i), r, name);
            ui.c.fill_round(r, 11.0, ink.alpha(if t.hover { 0.15 } else { 0.075 }));
            ui.text(name, r, Style::new(12.5).medium().center(), ink);
            if t.clicked {
                acts.push(way.map_or(Act::Languages(r), Act::Work));
            }
        }
        y += (Way::ALL.len() + 1).div_ceil(n) as f32 * 38.0;
        y - from
    }

    /// Where the next question is written, with a button to send it, to speak instead, or to stop an answer.
    fn write(&mut self, ui: &mut Ui, pill: Rect, b: Rect, busy: bool, acts: &mut Vec<Act>) {
        let (ink, accent) = (ui.th.ink, ui.th.accent);
        let some = !ui.st.text(FIELD).trim().is_empty();
        let e = ui.field(FIELD, rect(pill.x + 15.0, pill.y, pill.w - 62.0, pill.h), "Ask Qwen", "Ask Qwen", Style::new(13.5));
        let name = match (some, busy) {
            (true, _) => "Send",
            (_, true) => "Stop",
            _ => "Speak",
        };
        let t = ui.touch(tag("send"), b, name);
        if some {
            ui.c.circle(b.cx(), b.cy(), 14.0, if t.hover { accent.mix(Color::WHITE, 0.12) } else { accent });
            ui.c.symbol_w(Sym::Up, b.inset(7.0, 7.0), on_accent(accent), 2.2);
            if t.clicked || e.entered {
                let s = ui.st.text(FIELD).to_string();
                ui.st.set_text(FIELD, "");
                self.back = 0;
                acts.push(Act::Ask(s));
            }
        } else {
            ui.c.circle(b.cx(), b.cy(), 14.0, ink.alpha(if t.hover { 0.22 } else { 0.13 }));
            ui.c.symbol(if busy { Sym::Stop } else { Sym::Mic }, b.inset(6.0, 6.0), ink.alpha(0.9));
            if t.clicked {
                acts.push(if busy { Act::Stop } else { Act::Listen });
            }
        }
    }

    /// What is shown there while somebody speaks.
    fn waves(&self, ui: &mut Ui, pill: Rect, b: Rect, hark: Hark, acts: &mut Vec<Act>) {
        let (ink, accent) = (ui.th.ink, ui.th.accent);
        let levels = with(|h| {
            let l = h.ears.as_ref().map_or(0.0, Ears::level);
            h.levels.push(l);
            let extra = h.levels.len().saturating_sub(60);
            h.levels.drain(..extra);
            h.levels.clone()
        })
        .unwrap_or_default();
        let words = if hark == Hark::Writing { "One moment" } else { "Listening" };
        ui.text(words, rect(pill.x + 15.0, pill.y, 90.0, pill.h), Style::new(13.5), ink.alpha(0.75));
        let (from, to) = (pill.x + 100.0, b.x - 44.0);
        let n = ((to - from) / 6.0) as usize;
        for i in 0..n {
            let t = ui.cx.now as f32;
            let v = match hark {
                // The newest on the right.
                Hark::Open => (levels.len() + i).checked_sub(n).and_then(|i| levels.get(i)).copied().unwrap_or(0.0),
                // Nobody knows here how loud it is there.
                Hark::Called => 0.28 + 0.24 * (t * 5.0 + i as f32 * 0.55).sin() * (t * 2.1 + i as f32 * 0.23).cos(),
                Hark::Writing => 0.0,
            };
            let h = (v * 26.0).clamp(3.0, 26.0);
            ui.c.fill_round(rect(from + i as f32 * 6.0, pill.cy() - h * 0.5, 3.0, h), 1.5, accent.alpha(0.85));
        }
        if ui.tool(rect(b.x - 34.0, b.y, 30.0, 30.0), Sym::Close, "Stop Listening", false, true).clicked {
            acts.push(Act::Deafen);
        }
        if hark == Hark::Open {
            let t = ui.touch(tag("heard"), b, "Done");
            ui.c.circle(b.cx(), b.cy(), 14.0, if t.hover { accent.mix(Color::WHITE, 0.12) } else { accent });
            ui.c.symbol_w(Sym::Check, b.inset(7.0, 7.0), on_accent(accent), 2.0);
            if t.clicked {
                acts.push(Act::Heard);
            }
        }
    }

    /// Before anything can be asked, it has to be fetched.
    fn setup(&mut self, ui: &mut Ui, mut y: f32, acts: &mut Vec<Act>) -> f32 {
        let (x, w, ink, from) = (16.0, ui.w - 32.0, ui.th.ink, y);
        let th = ui.th;
        let Some((mind, wish, going, trouble)) =
            with(|h| (engine::mind(h.mind), h.wish, h.fetching.as_ref().map(Fetching::look), h.trouble.clone()))
        else {
            return 0.0;
        };
        ui.text("Qwen runs on this PC", rect(x, y, w, 26.0), Style::new(18.0).semi(), ink);
        y += 30.0;
        let t = "Nothing that you ask it or show to it leaves your computer. For that, it has to be downloaded once.";
        let h = ui.c.measure(t, TEXT, w).1;
        ui.text(t, rect(x, y, w, h + 2.0), TEXT, ink.alpha(0.82));
        y += h + 14.0;
        if let Some(p) = going {
            let part = p.done as f32 / p.total.max(1) as f32;
            ui.text(&format!("Downloading: {}", p.name), rect(x, y, w, 20.0), Style::new(13.0).semi(), ink);
            y += 26.0;
            let bar = rect(x, y, w, 8.0);
            ui.c.fill_round(bar, 4.0, ink.alpha(0.14));
            ui.c.fill_round(rect(bar.x, bar.y, (bar.w * part).max(8.0), 8.0), 4.0, th.accent);
            y += 16.0;
            let left = p.left();
            let words = format!("{} of {}{}{left}", amount(p.done), amount(p.total), if left.is_empty() { "" } else { ", " });
            ui.text(&words, rect(x, y, w, 18.0), Style::new(12.0).tabular(), ink.alpha(0.66));
            y += 30.0;
            let n = ui.button_width("Stop");
            if ui.button(rect(x + w - n, y, n, 30.0), "Stop", Tone::Plain) {
                acts.push(Act::NoFetch);
            }
            ui.text("You can close this panel meanwhile.", rect(x, y, w - n - 10.0, 30.0), Style::new(12.0), ink.alpha(0.66));
            return y + 40.0 - from;
        }
        // The model.
        let size = |m: &Mind| if store::has(&m.part) { "installed".into() } else { amount(m.part.size()) };
        let names: Vec<String> = MINDS.iter().map(|m| format!("{}, {}", m.part.name, size(m))).collect();
        let cur = MINDS.iter().position(|m| m.part.id == mind.part.id).unwrap_or(0);
        ui.text("Model", rect(x, y, 60.0, 28.0), Style::new(13.0), ink.alpha(0.66));
        if let Some(n) = ui.popup(SIZE, rect(x + 64.0, y, w - 64.0, 28.0), "Model", &names, cur) {
            with(|h| h.mind = MINDS[n].part.id);
            ui.again();
        }
        y += 32.0;
        let best = engine::best();
        let note = if best.part.id == mind.part.id { format!("{}. Suits this PC.", mind.about) } else { format!("{}.", mind.about) };
        let st = Style::new(11.5).wrapped();
        let h = ui.c.measure(&note, st, w - 64.0).1;
        ui.text(&note, rect(x + 64.0, y, w - 64.0, h + 2.0), st, ink.alpha(0.66));
        y += h + 12.0;
        let mut all: Vec<&'static Part> = vec![&ENGINE, &mind.part];
        for (i, (name, about, p)) in extras(mind).into_iter().enumerate() {
            let missing: Vec<&&Part> = p.iter().filter(|p| !store::has(p)).collect();
            // Of something that has got more since then, only that is fetched.
            let size: u64 = if missing.is_empty() { &p[..] } else { &[] }.iter().chain(missing.iter().copied()).map(|p| p.size()).sum();
            let there = missing.is_empty();
            let r = rect(x, y, w, 40.0);
            let t = ui.touch(nth("extra", i), r, name);
            let b = rect(r.x + 1.0, r.y + 4.0, 16.0, 16.0);
            let on = wish[i] || there;
            ui.c.fill_round(b, 5.0, if on { th.accent } else { ink.alpha(if t.hover { 0.22 } else { 0.14 }) });
            if on {
                ui.c.symbol_w(Sym::Check, b.inset(2.5, 2.5), on_accent(th.accent), 1.6);
                all.extend(p);
            }
            ui.text(name, rect(x + 28.0, r.y, w - 110.0, 20.0), Style::new(13.0).medium(), ink);
            ui.text(about, rect(x + 28.0, r.y + 19.0, w - 40.0, 16.0), Style::new(11.5), ink.alpha(0.66));
            let size = if there { "Installed".to_string() } else { amount(size) };
            ui.text(&size, rect(x + w - 80.0, r.y, 80.0, 20.0), Style::new(12.0).right().tabular(), ink.alpha(0.66));
            if t.clicked {
                with(|h| h.wish[i] = !wish[i]);
                ui.again();
            }
            y += 46.0;
        }
        if !trouble.is_empty() {
            let h = ui.c.measure(&trouble, TEXT, w).1;
            ui.text(&trouble, rect(x, y, w, h + 2.0), TEXT, hex(0xf04438));
            y += h + 10.0;
        }
        let rest: u64 = all.iter().filter(|p| !store::has(p)).map(|p| p.size() - store::begun(p).min(p.size())).sum();
        let begun = all.iter().any(|p| !store::has(p) && store::begun(p) > 0);
        let label = format!("{} {}", if begun { "Continue" } else { "Download" }, amount(rest));
        if rest == 0 {
            if ui.button_as(tag("download"), rect(x, y + 4.0, w, 34.0), "Done", Tone::Main, true) {
                with(|h| h.brain.tell(Order::Use(mind.part.id.into())));
                save_mind(mind.part.id);
                acts.push(Act::Choose(false));
            }
            return y + 50.0 - from;
        }
        let back = with(|h| h.choosing).unwrap_or(false);
        let n = if back { ui.button_width("Not Now") + 8.0 } else { 0.0 };
        if back && ui.button(rect(x, y + 4.0, n - 8.0, 34.0), "Not Now", Tone::Plain) {
            acts.push(Act::Choose(false));
        }
        if ui.button_as(tag("download"), rect(x + n, y + 4.0, w - n, 34.0), &label, Tone::Main, true) {
            acts.push(Act::Fetch);
        }
        y + 50.0 - from
    }

    fn act(&mut self, ui: &mut Ui, a: Act) {
        let own = ui.st.hwnd;
        if matches!(a, Act::Ask(_) | Act::Work(_) | Act::Listen) {
            self.offer = false;
        }
        match a {
            Act::Ask(s) => {
                with(|h| h.ask(&s, own, false));
                self.read = 0.0;
            }
            Act::Work(way) => {
                if let Some(t) = self.marked.clone() {
                    with(|h| h.work(way, &t));
                    self.read = 0.0;
                }
            }
            Act::Languages(r) => {
                let all = LANGUAGES.iter().enumerate().map(|(i, l)| {
                    let name = if l.0 == l.1 { l.0.to_string() } else { format!("{}  {}", l.0, l.1) };
                    Item::new(name, Cmd::Pick(LANGUAGE, i))
                });
                ui.menu(r, true, all.collect());
            }
            Act::Allow(yes) => {
                with(|h| h.allow(yes));
            }
            Act::Copy(s) => crate::ui::field::copy(hw(own), &prose::outside(&s)),
            Act::Replace(s) => {
                // The panel will be gone by then, and whoever uses the clipboard needs a window.
                let (w, core, s) = (self.window, id(ui.cx.core), prose::outside(&s));
                std::thread::spawn(move || {
                    if !reading::write(w, core, &s) {
                        crate::log!("the window did not come to the front");
                    }
                });
                ui.cx.cmd(Cmd::CloseWindow(own));
            }
            Act::Open(p) => {
                crate::finder::open(&p);
                ui.cx.cmd(Cmd::CloseWindow(own));
            }
            Act::Reveal(p) => ui.cx.cmd(Cmd::Reveal(p)),
            Act::Stop => {
                with(Home::stop);
            }
            Act::New => {
                with(Home::begin_anew);
                let core = id(ui.cx.core);
                self.look_around(core);
                ui.st.take_focus(FIELD);
            }
            Act::Menu(r) => {
                // Small models only get confused by that.
                let able = with(|h| (!engine::mind(h.mind).small()).then_some(h.thinks)).flatten();
                let think = able.map(|on| [Item::new("Think First", Cmd::Pick(tag("think"), 0)).checked(on), Item::separator()]);
                let mut items: Vec<Item> = think.into_iter().flatten().collect();
                let always = with(|h| h.how.speak == Speak::Always).unwrap_or(false);
                items.extend([
                    Item::new("Always Speak Answers", Cmd::Pick(tag("speak"), 0)).checked(always),
                    Item::separator(),
                    Item::new("Models and Voices\u{2026}", Cmd::Pick(tag("choose"), 0)),
                    Item::new("Settings\u{2026}", Cmd::Pick(tag("settings"), 0)),
                    Item::separator(),
                    Item::new("End Qwen", Cmd::Pick(tag("end"), 0)),
                ]);
                ui.menu(r, true, items);
            }
            Act::Close => shut(ui.cx, own),
            Act::Fetch => {
                let core = id(ui.cx.core);
                with(|h| {
                    let mind = engine::mind(h.mind);
                    save_mind(mind.part.id);
                    let wish = h.wish;
                    let more = extras(mind).into_iter().enumerate().filter(|e| wish[e.0]).flat_map(|e| e.1 .2);
                    h.trouble.clear();
                    h.new_voice = wish[2] && !store::has(&VOICE);
                    h.fetching = Some(Fetching::start([&ENGINE, &mind.part].into_iter().chain(more).collect(), core));
                    h.brain.tell(Order::Use(mind.part.id.into()));
                });
            }
            Act::NoFetch => {
                with(|h| h.fetching.as_ref().map(Fetching::stop));
            }
            Act::Listen => {
                with(Home::listen);
            }
            Act::Heard => {
                with(|h| h.ears.as_ref().map(Ears::end));
            }
            Act::Deafen => {
                with(Home::deafen);
            }
            Act::Choose(on) => {
                with(|h| h.choosing = on);
            }
        }
        ui.again();
    }
}

/// Keep the choice of a model, for the next time too.
fn save_mind(id: &'static str) {
    // Nothing is for whichever suits the computer, now and later.
    let id = if engine::best().part.id == id { "" } else { id };
    super::change(|s| s.assistant.mind = id.into());
}

impl App for Qwen {
    fn spec(&self) -> Spec {
        Spec { bar: HEAD, dense: 0.56, bare: true, over: true, ..Spec::glass(WIDE, self.tall).fixed() }
    }

    fn title(&self) -> String {
        "Qwen".into()
    }

    fn placed(&self) -> Option<IRect> {
        Some(self.place)
    }

    fn parked(&mut self) -> bool {
        true
    }

    fn view(&mut self, ui: &mut Ui) {
        ui.th.ink = ui.th.side;
        let (ink, k) = (ui.th.ink, ui.c.scale());
        let mut acts: Vec<Act> = vec![];
        if let Some(i) = ui.picked(LANGUAGE) {
            acts.push(Act::Work(Way::Translate(LANGUAGES[i.min(LANGUAGES.len() - 1)].0)));
        }
        if ui.picked(tag("choose")).is_some() {
            acts.push(Act::Choose(true));
        }
        if ui.picked(tag("settings")).is_some() {
            super::show("settings", "qwen");
        }
        if ui.picked(tag("think")).is_some() {
            with(|h| h.thinks = !h.thinks);
        }
        if ui.picked(tag("end")).is_some() {
            with(|h| {
                h.stop();
                h.awake = false;
            });
            HOME.with(|h| h.borrow_mut().take());
            acts.push(Act::Close);
        }
        let ready = with(|h| h.fetching.is_none() && !h.choosing && installed(engine::mind(h.mind))).unwrap_or(false);
        let hark = with(|h| h.hark).flatten().filter(|_| ready);
        let (busy, talking, speaking) = with(|h| (h.busy.clone(), !h.turns.is_empty(), h.speaking())).unwrap_or_default();
        if ui.picked(tag("speak")).is_some() {
            let to = with(|h| {
                let on = h.how.speak != Speak::Always;
                if !on {
                    h.hush();
                }
                h.how.speak = if on { Speak::Always } else { Speak::Asked };
                h.how.speak
            });
            to.map(|to| super::change(|s| s.assistant.speak = to));
        }
        // ---- The head
        let px = finished(Drawn::App(Icon::Qwen), (24.0 * k).round() as u32, IconStyle::Tiles, ui.th.dark);
        if let Ok(b) = image::to_bitmap(&px, &ui.cx.gpu) {
            ui.c.bitmap(&b, rect(14.0, 11.0, 24.0, 24.0).snap(k), 1.0);
        }
        ui.text("Qwen", rect(46.0, 11.0, 120.0, 24.0), Style::new(14.0).semi(), ink);
        let mut x = ui.w - 40.0;
        if ui.tool(rect(x, 9.0, 28.0, 28.0), Sym::Close, "Close", false, true).clicked {
            acts.push(Act::Close);
        }
        x -= 30.0;
        let r = rect(x, 9.0, 28.0, 28.0);
        if ui.tool(r, Sym::More, "More", false, true).clicked {
            acts.push(Act::Menu(r));
        }
        x -= 30.0;
        if talking && ui.tool(rect(x, 9.0, 28.0, 28.0), Sym::Plus, "New Conversation", false, true).clicked {
            acts.push(Act::New);
        }
        // ---- What was said
        let foot = if ready { FOOT } else { 8.0 };
        let view = rect(0.0, HEAD, ui.w, ui.h - HEAD - foot);
        let off = ui.roll(BODY, view);
        let top = view.y + 6.0 - off;
        let mut y = top;
        if !ready {
            y += self.setup(ui, y, &mut acts);
        } else if !talking {
            y += self.ideas(ui, y, &mut acts);
        } else {
            let turns = with(|h| std::mem::take(&mut h.turns)).unwrap_or_default();
            self.count = turns.len();
            for (i, t) in turns.iter().enumerate() {
                y += self.turn(ui, i, t, y, &mut acts);
            }
            with(|h| h.turns = turns);
            // Whoever comes back with something selected wants to do something with that.
            if let (Some(t), true, None) = (self.marked.clone(), self.offer, &busy) {
                y += 4.0;
                y += self.tools(ui, &t, y, &mut acts);
            }
            if let Some(b) = busy.as_ref().filter(|_| !with(|h| h.asks()).unwrap_or(false)) {
                // Three dots that take turns.
                let at = (ui.cx.now * 2.4) as usize % 3;
                for i in 0..3 {
                    ui.c.circle(22.0 + i as f32 * 10.0, y + 9.0, 3.0, ink.alpha(if i == at { 0.85 } else { 0.32 }));
                }
                ui.text(b, rect(56.0, y, ui.w - 72.0, 18.0), Style::new(12.5), ink.alpha(0.66));
                y += 26.0;
            }
        }
        let total = y - top + 10.0;
        ui.end_roll(BODY, total);
        // ---- What to say next
        if ready {
            let pill = rect(12.0, ui.h - 50.0, ui.w - 24.0, 38.0);
            ui.c.fill_round(pill, 19.0, ink.alpha(0.085));
            ui.c.stroke_round(pill, 19.0, 1.0 / k, ink.alpha(0.16));
            let b = rect(pill.right() - 34.0, pill.cy() - 15.0, 30.0, 30.0);
            match hark {
                Some(h) => self.waves(ui, pill, b, h, &mut acts),
                None => self.write(ui, pill, b, busy.is_some() || speaking, &mut acts),
            }
        }
        // ---- As tall as what there is to read, up to a point
        let m = ui.cx.monitor_at(ui.screen_at().0, ui.screen_at().1);
        let most = MOST.min((m.work.b - m.work.t) as f32 / k - 24.0);
        self.want = (HEAD + total + foot).clamp(HEAD + 120.0, most).round();
        // Whoever has scrolled up to read something is left alone.
        let end = (total - view.h).max(0.0);
        if (total - self.read).abs() > 0.5 {
            let near = ui.st.rolled(BODY) > (self.read - view.h).max(0.0) - 60.0;
            if talking && near {
                ui.st.roll_to(BODY, end);
                ui.animate();
            }
            self.read = total;
        }
        for a in acts {
            self.act(ui, a);
        }
        if let Some(t) = with(|h| h.gone).flatten() {
            if ui.cx.now >= t && ui.st.text(FIELD).is_empty() {
                with(|h| h.gone = None);
                ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
            }
        }
    }

    fn resized(&mut self) -> Option<(f32, f32)> {
        ((self.want - self.tall).abs() > 0.5).then(|| {
            self.tall = self.want;
            (WIDE, self.tall)
        })
    }

    fn key(&mut self, cx: &mut Ctx, st: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE => {
                let busy = with(|h| h.busy.is_some() || h.hark.is_some() || h.speaking());
                if busy.unwrap_or(false) {
                    with(Home::stop);
                } else {
                    shut(cx, st.hwnd);
                }
            }
            // What was asked before.
            k @ (VK_UP | VK_DOWN) => {
                let all = with(|h| h.asked.clone()).unwrap_or_default();
                self.back = if k == VK_UP { (self.back + 1).min(all.len()) } else { self.back.saturating_sub(1) };
                let t = if self.back == 0 { "" } else { &all[all.len() - self.back] };
                st.set_text(FIELD, t);
            }
            _ => return false,
        }
        true
    }

    fn poll(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        if let Some(Ok(m)) = self.asking.as_ref().map(|a| a.try_recv()) {
            self.asking = None;
            self.offer = m.is_some();
            self.marked = m;
        }
        true
    }

    fn dropped(&mut self, _: &mut Ctx, st: &mut State, paths: Vec<String>) {
        let Some(p) = paths.into_iter().next() else { return };
        let said = st.text(FIELD).to_string();
        st.set_text(FIELD, "");
        with(|h| {
            h.finish();
            h.begin(false);
            let name = crate::logic::files::file_name(&p);
            h.turns.push(Turn::User(if said.trim().is_empty() { name.to_string() } else { format!("{said}\n{name}") }));
            (h.busy, h.awake) = (Some("Looking".into()), true);
            h.brain.tell(Order::Look { path: p, said });
        });
    }

    fn again(&self) -> Option<f64> {
        with(|h| {
            let gone = h.gone.map(|t| (t - now()).max(0.05));
            let dots = (h.busy.is_some() && !h.asks() || h.fetching.is_some()).then_some(0.2);
            let dots = if h.hark.is_some() { Some(0.05) } else { dots };
            gone.into_iter().chain(dots).min_by(f64::total_cmp)
        })
        .flatten()
    }

    fn asked(&mut self, cx: &mut Ctx, st: &mut State, what: &str) {
        match what {
            "toggle" if st.active => shut(cx, st.hwnd),
            _ => {
                // It was about to make room for something else, but is wanted after all.
                with(|h| h.gone = None);
                let core = id(cx.core);
                self.look_around(core);
                st.take_focus(FIELD);
                self.request(what);
            }
        }
    }

    fn ending(&mut self) {
        HOME.with(|h| h.borrow_mut().take());
    }
}

// ---- Dictation ---------------------------------------------------------------------------------------

/// Whoever dictates is done. Returns whether anybody was.
pub fn end_dictation() -> bool {
    with(|h| {
        let on = h.dictating;
        if on {
            h.ears.as_ref().map(Ears::end);
        }
        on
    })
    .unwrap_or(false)
}

/// A small capsule above the dock while somebody dictates into whatever program they are using.
pub struct Dictation {
    place: IRect,
    /// What went wrong, and until when to say so.
    trouble: Option<(String, f64)>,
}

const CAPSULE: (f32, f32) = (300.0, 48.0);

impl Dictation {
    pub fn new(cx: &mut Ctx) -> Option<Dictation> {
        HOME.with(|h| {
            h.borrow_mut().get_or_insert_with(|| Home::new(cx));
        });
        if !store::has(&EARS) || !store::has(&ENGINE) {
            with(|h| (h.choosing, h.wish) = (true, [false, true, false]));
            cx.cmd(Cmd::Another("choose".into()));
            return None;
        }
        with(|h| {
            let core = h.core;
            h.stop();
            h.ears.get_or_insert_with(|| Ears::start(core)).listen(Listen::On);
            (h.hark, h.dictating, h.levels) = (Some(Hark::Open), true, vec![]);
        });
        let m = cx.focus_monitor();
        let px = |v: f32| (v * m.scale).round() as i32;
        let (x, y) = (m.work.l + (m.work.w() - px(CAPSULE.0)) / 2, m.work.b - px(CAPSULE.1 + 14.0));
        Some(Dictation { place: irect(x, y, x + px(CAPSULE.0), y + px(CAPSULE.1)), trouble: None })
    }
}

impl App for Dictation {
    fn spec(&self) -> Spec {
        Spec { bar: CAPSULE.1, dense: 0.62, bare: true, ..Spec::glass(CAPSULE.0, CAPSULE.1).fixed() }
    }
    fn title(&self) -> String {
        "Dictation".into()
    }
    fn about(&self) -> Option<&str> {
        Some("dictate")
    }
    fn placed(&self) -> Option<IRect> {
        Some(self.place)
    }
    fn quiet(&self) -> bool {
        true
    }
    fn parked(&mut self) -> bool {
        true
    }
    fn poll(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        true
    }

    fn view(&mut self, ui: &mut Ui) {
        ui.th.ink = ui.th.side;
        let (ink, accent) = (ui.th.ink, ui.th.accent);
        let (on, levels) = with(|h| {
            let l = h.ears.as_ref().map_or(0.0, Ears::level);
            h.levels.push(l);
            let extra = h.levels.len().saturating_sub(60);
            h.levels.drain(..extra);
            (h.dictating, h.levels.clone())
        })
        .unwrap_or_default();
        if !on && self.trouble.is_none() {
            let why = with(|h| match h.turns.last() {
                Some(Turn::Trouble(e)) => {
                    let e = e.clone();
                    h.turns.pop();
                    Some(e)
                }
                _ => None,
            });
            self.trouble = why.flatten().map(|e| (e, now() + 5.0));
        }
        let mid = ui.h * 0.5;
        if let Some((e, until)) = &self.trouble {
            ui.c.symbol(Sym::Info, rect(16.0, mid - 9.0, 18.0, 18.0), ink);
            ui.text(e, rect(44.0, 4.0, ui.w - 56.0, ui.h - 8.0), Style::new(12.0).wrapped(), ink);
            if ui.cx.now > *until {
                ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
            }
            return;
        }
        if !on {
            ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
            return;
        }
        ui.c.symbol(Sym::Mic, rect(16.0, mid - 9.5, 19.0, 19.0), accent);
        let (from, to) = (48.0, ui.w - 52.0);
        let n = ((to - from) / 6.0) as usize;
        for i in 0..n {
            let v = (levels.len() + i).checked_sub(n).and_then(|i| levels.get(i)).copied().unwrap_or(0.0);
            let h = (v * 28.0).clamp(3.0, 28.0);
            ui.c.fill_round(rect(from + i as f32 * 6.0, mid - h * 0.5, 3.0, h), 1.5, ink.alpha(0.8));
        }
        let b = rect(ui.w - 42.0, mid - 15.0, 30.0, 30.0);
        let t = ui.touch(tag("end dictation"), b, "Stop Dictation");
        ui.c.circle(b.cx(), b.cy(), 14.0, if t.hover { accent.mix(Color::WHITE, 0.12) } else { accent });
        ui.c.symbol_w(Sym::Check, b.inset(7.0, 7.0), on_accent(accent), 2.0);
        if t.clicked {
            end_dictation();
        }
    }

    fn again(&self) -> Option<f64> {
        Some(0.05)
    }
}
