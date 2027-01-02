//! The assistant's mind: a thread that keeps the model running for as long as it is needed, asks it, does what it
//! asks for, and tells the panel about all of that.

use super::deeds::{Came, Hands};
use super::engine::{self, Engine, Role};
use super::eyes::Seen;
use super::reading::Read;
use super::{eyes, store};
use crate::apps::calendar;
use crate::logic::parts::{Mind, ENGINE};
use crate::logic::phrases::{self, Task};
use crate::logic::symbols::Sym;
use crate::logic::talk::*;
use crate::logic::tongues::Tongue;
use crate::logic::writing::{self, Way};
use crate::logic::{article, prose, text, when};
use crate::sys::services::FileHit;
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the panel asks for.
#[derive(Debug)]
pub enum Order {
    /// Somebody is about to ask something.
    Warm,
    /// What the user says, and the window that was in use before.
    Ask { said: String, front: isize, own: isize, think: bool },
    /// Work on a text.
    Work { way: Way, text: String },
    /// Something to look at, which the user has given to it.
    Look { path: String, said: String },
    /// The user agrees to what it asked about, or does not.
    Allow(bool),
    /// Forget what was said so far.
    New,
    /// Use this model from now on, or whichever suits this computer.
    Use(String),
}

/// What the panel hears.
#[derive(Debug)]
pub enum News {
    /// The model is being loaded, or is there by now.
    Awake(bool),
    /// What takes a while at the moment.
    Busy(String),
    /// The answer, as far as it goes.
    Says(String),
    /// The language that the answer is going to be in.
    Tongue(Tongue),
    /// Something was done, and the files that were found.
    Did(Sym, String, Vec<FileHit>),
    /// It has read something or looked at it. What it says about that is still to come.
    Saw(Sym, String),
    /// Something has come to the front that the panel is in the way of.
    Leads,
    /// It would like to do something that the user has to agree to.
    Wants(String, &'static str),
    /// That was all.
    Done,
    Failed(String),
    /// Nobody has asked anything in a while, so the model is gone from memory.
    Asleep,
}

/// The panel's end of it.
pub struct Brain {
    to: Sender<(u32, Order)>,
    news: Receiver<(u32, News)>,
    stop: Arc<AtomicBool>,
    /// The number of the last order. What is heard about earlier ones does not matter any more.
    last: Cell<u32>,
}

impl Brain {
    /// `core` is the window to wake up when there is news.
    pub fn start(core: isize, chosen: &str) -> Brain {
        let ((to, orders), (out, news)) = (channel(), channel());
        let stop = Arc::<AtomicBool>::default();
        let mut it = Thinker {
            orders,
            later: VecDeque::new(),
            out: Mouth { out, core, about: 0 },
            stop: stop.clone(),
            chosen: chosen.to_string(),
            run: None,
            sight: None,
            talk: Talk::default(),
            hands: Hands::default(),
            said: String::new(),
            place: (0, String::new()),
            title: None,
            foreign: false,
            count: 0,
            did: false,
            spent: engine::spent(None),
            used: Instant::now(),
        };
        let _ = std::thread::Builder::new().name("wapples-brain".into()).spawn(move || it.live());
        Brain { to, news, stop, last: Cell::new(0) }
    }

    pub fn tell(&self, o: Order) {
        // Whatever was going on is over, unless this is a part of it.
        if !matches!(o, Order::Allow(_) | Order::Warm) {
            self.last.set(self.last.get() + 1);
            self.stop();
        }
        let _ = self.to.send((self.last.get(), o));
    }

    /// What there is to hear about the last order, or about the model as such.
    pub fn hear(&self) -> Option<News> {
        loop {
            let (about, n) = self.news.try_recv().ok()?;
            if about == self.last.get() || matches!(n, News::Awake(_) | News::Asleep) {
                return Some(n);
            }
        }
    }

    /// Have it stop whatever it is doing.
    pub fn stop(&self) {
        self.stop.store(true, Release);
    }
}

#[derive(Clone)]
struct Mouth {
    out: Sender<(u32, News)>,
    core: isize,
    /// The number of the order that is being carried out.
    about: u32,
}

impl Mouth {
    fn tell(&self, n: News) {
        if self.out.send((self.about, n)).is_ok() {
            crate::sys::core::wake(self.core);
        }
    }
}

/// A model that is running.
struct Running {
    engine: Engine,
    mind: &'static Mind,
    /// It can look at pictures.
    eyes: bool,
    /// It answers by now, and has read how every conversation begins.
    ready: bool,
    read: bool,
    begun: Instant,
}

struct Thinker {
    orders: Receiver<(u32, Order)>,
    /// What arrived while something else was going on.
    later: VecDeque<(u32, Order)>,
    out: Mouth,
    stop: Arc<AtomicBool>,
    chosen: String,
    run: Option<Running>,
    /// Another one that only looks at pictures, where the first one cannot.
    sight: Option<(Engine, Instant)>,
    talk: Talk,
    hands: Hands,
    /// What the user said last, in their own words.
    said: String,
    /// The window that was in use when they did, and its title.
    place: (isize, String),
    /// What the model has called its last answer, if that is a letter or the like.
    title: Option<String>,
    /// The model has read something by somebody else, which it may take for the user's wish.
    foreign: bool,
    /// How many questions there have been.
    count: u32,
    /// Something has been done since the last one.
    did: bool,
    /// What the processor had done when there was nothing to do here for the last time.
    spent: engine::Spent,
    used: Instant,
}

type Done<T> = Result<T, String>;

/// How long the model stays in memory once nobody asks anything more.
const KEEP: Duration = Duration::from_secs(300);
const KEEP_SIGHT: Duration = Duration::from_secs(45);
/// How many times the model may go on by itself before the user has to say something.
const STEPS: usize = 5;
/// How much of a text it reads at once, in letters of the Latin alphabet, and how many of such pieces.
const PIECE: usize = 9000;
const PIECES: usize = 6;
/// The result of a step: what to tell the model, and whether the user has heard the answer already.
struct Step {
    told: String,
    answer: Option<String>,
    /// There is nothing more to say about it.
    plain: bool,
    /// Something was done, and what there is to say about that besides.
    worked: Option<String>,
}

impl Step {
    fn told(t: impl Into<String>) -> Step {
        Step { told: t.into(), answer: None, plain: false, worked: None }
    }
}

impl Thinker {
    fn live(&mut self) {
        // Some of what it does goes through parts of Windows that want this.
        let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        loop {
            // While the model is being loaded, much can be done without it.
            let wait = match &self.run {
                Some(r) if !r.ready || !r.read => 150,
                None if self.sight.is_none() => 3_600_000,
                _ => 10_000,
            };
            let next = match self.later.pop_front() {
                Some(o) => Ok(o),
                None => self.orders.recv_timeout(Duration::from_millis(wait)),
            };
            match next {
                Ok((n, o)) => {
                    self.stop.store(false, Release);
                    self.out.about = n;
                    self.order(o);
                    self.used = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => self.rest(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Nobody wants anything at the moment: get ready for when they do, and give the memory back once nobody has
    /// in a while.
    fn rest(&mut self) {
        self.look_busy();
        if let Some(r) = self.run.as_mut().filter(|r| !r.ready) {
            match r.engine.ready() {
                Ok(true) => self.up(),
                Ok(false) => {}
                Err(_) if self.fell() => {
                    let _ = self.start();
                }
                Err(e) => {
                    crate::log!("assistant: {e}");
                    self.run = None;
                    self.out.tell(News::Failed(e));
                    self.out.tell(News::Asleep);
                }
            }
            return;
        }
        if self.run.as_ref().is_some_and(|r| !r.read) && self.used.elapsed() > Duration::from_millis(600) {
            self.stop.store(false, Release);
            self.remember();
        }
        self.sight.take_if(|s| s.1.elapsed() > KEEP_SIGHT);
        if self.run.is_some() && self.used.elapsed() > KEEP {
            self.run = None;
            self.out.tell(News::Asleep);
        }
    }

    /// The model answers from now on.
    fn up(&mut self) {
        if let Some(r) = self.run.as_mut().filter(|r| !r.ready) {
            r.ready = true;
            crate::log!("{} is ready after {:.1} s", r.mind.part.name, r.begun.elapsed().as_secs_f32());
            self.out.tell(News::Awake(true));
        }
    }

    /// Whether the engine has failed on the graphics card. It is used without that for a while, which takes longer,
    /// but works everywhere.
    fn fell(&mut self) -> bool {
        let fell = self.run.as_mut().is_some_and(|r| r.engine.fell());
        if fell {
            crate::log!("the engine has failed on the graphics card, and goes on without it");
            engine::use_graphics(false, true);
            self.run = None;
        }
        fell
    }

    /// Remember what the processor has done until now, to tell later what it has done since.
    fn look_busy(&mut self) {
        self.spent = engine::spent(self.run.as_ref().map(|r| &r.engine));
    }

    /// The engine takes as many threads as there was room for when it was started. If that has changed a lot, another
    /// one does much better, unless it would have to read a long conversation again.
    fn fit(&mut self) {
        let Some(r) = self.run.as_ref().filter(|r| r.ready) else { return };
        let others = engine::spent(Some(&r.engine)).others(&self.spent, 0.4);
        if let Some(o) = others.filter(|o| r.engine.misfit(*o) && self.talk.long() < 6000) {
            crate::log!("others use {:.0}% of the processor now, so the engine is started anew", o * 100.0);
            self.run = None;
        }
    }

    fn order(&mut self, o: Order) {
        let before = self.talk.said.clone();
        self.did = false;
        let mut r = self.obey(&o);
        // Nothing may be done twice, such as setting a timer.
        if r.as_ref().is_some_and(Result::is_err) && !self.stopped() && self.fell() && !self.did {
            self.talk.said = before;
            r = self.obey(&o);
        }
        let Some(r) = r else { return };
        match r {
            _ if self.stopped() => self.out.tell(News::Done),
            Ok(()) => self.out.tell(News::Done),
            Err(e) => {
                crate::log!("assistant: {e}");
                // One that does not answer any more is started anew the next time.
                if self.run.as_mut().is_some_and(|r| r.engine.ready().is_err()) {
                    self.run = None;
                }
                self.out.tell(News::Failed(e));
            }
        }
        if self.run.is_none() {
            // It was done without a model, so there is nothing to keep this process for.
            self.out.tell(News::Asleep);
        }
        self.look_busy();
    }

    /// Nothing comes of orders that only change something here.
    fn obey(&mut self, o: &Order) -> Option<Done<()>> {
        match o {
            Order::Warm => return self.start().err().map(Err),
            Order::Ask { said, front, own, think } => {
                (self.hands.front, self.hands.own) = (*front, *own);
                return Some(self.ask(said, *think));
            }
            Order::Work { way, text } => return Some(self.work(*way, text)),
            Order::Look { path, said } => return Some(self.given(path, said)),
            Order::Allow(_) => {}
            Order::New => {
                self.talk.said.clear();
                self.foreign = false;
            }
            Order::Use(id) => {
                if *id != self.chosen {
                    (self.chosen, self.run, self.sight) = (id.clone(), None, None);
                }
            }
        }
        None
    }

    fn stopped(&self) -> bool {
        self.stop.load(Acquire)
    }

    // ---- The engine ----

    /// Have the model on its way, without waiting for it.
    fn start(&mut self) -> Done<()> {
        let mind = engine::mind(&self.chosen);
        if self.run.as_mut().is_some_and(|r| r.mind.part.id != mind.part.id || r.engine.ready().is_err()) {
            self.run = None;
        }
        if self.run.is_none() {
            if !store::has(&ENGINE) || !store::has(&mind.part) {
                return Err(format!("{} has not been downloaded yet", mind.part.name));
            }
            self.out.tell(News::Awake(false));
            // On a graphics card it makes no difference, and there is no room for the same model twice.
            let eyes = Some(&mind.eyes).filter(|e| engine::good_graphics() && store::has(e));
            let engine = Engine::start(Role::Talk, &mind.part, eyes).map_err(|e| format!("The engine did not start: {e}"))?;
            self.run = Some(Running { engine, mind, eyes: eyes.is_some(), ready: false, read: false, begun: Instant::now() });
        }
        Ok(())
    }

    /// Have the model ready.
    fn wake(&mut self) -> Done<()> {
        self.fit();
        self.start()?;
        let r = self.run.as_mut().ok_or("The model is not running")?;
        if !r.ready {
            r.engine.wait(&self.stop)?;
            self.up();
        }
        // It takes longer to read the beginning than to remember it.
        if self.run.as_ref().is_some_and(|r| !r.read) {
            self.remember();
        }
        self.out.tell(News::Awake(true));
        Ok(())
    }

    /// Have the model read how every conversation begins, or remember that it has. Somebody who asks something
    /// in the middle of that is not kept waiting: it goes on with what it has read until then.
    fn remember(&mut self) {
        let Some(r) = &self.run else { return };
        let ask = |path: &str, body: &str| {
            let mut got = vec![];
            let n = r.engine.ask(path, Some(body), &|| self.stopped(), &mut |b| got.extend_from_slice(b));
            if !matches!(n, Ok(200)) && !self.stopped() {
                crate::log!("{path}: {n:?} {}", String::from_utf8_lossy(&got));
            }
            n.ok().filter(|n| *n == 200).map(|_| String::from_utf8_lossy(&got).into_owned())
        };
        let t = Instant::now();
        let mut read = true;
        if let Some(begin) = ask("/apply-template", &Talk::warm()).and_then(|s| beginning(&s)) {
            // The same words with the same model and engine lead to the same thoughts.
            let name = format!("{}-{:016x}.bin", r.mind.part.id, text::hash(&format!("{}{begin}", ENGINE.id)));
            let path = |what: &str| format!("/slots/{TALK}?action={what}");
            let file = serde_json::json!({ "filename": name }).to_string();
            let there = !r.eyes && engine::warm().join(&name).is_file();
            if there && ask(&path("restore"), &file).is_some() {
                crate::log!("remembered how to begin in {:.1} s", t.elapsed().as_secs_f32());
            } else {
                let body = serde_json::json!({"prompt": begin, "n_predict": 0, "cache_prompt": true, "id_slot": TALK}).to_string();
                read = ask("/completion", &body).is_some();
                if read {
                    crate::log!("read how to begin in {:.1} s", t.elapsed().as_secs_f32());
                }
                if read && !r.eyes {
                    // Only the newest is of any use.
                    for f in std::fs::read_dir(engine::warm()).into_iter().flatten().flatten() {
                        if f.file_name().to_string_lossy().starts_with(&format!("{}-", r.mind.part.id)) {
                            let _ = std::fs::remove_file(f.path());
                        }
                    }
                    ask(&path("save"), &file);
                }
            }
        }
        if let Some(r) = &mut self.run {
            r.read = read || !self.stop.load(Acquire);
        }
    }

    /// Send something to the model, and hand over its answer as it arrives.
    /// `from` is the text it works on, if there is one.
    fn stream(&self, engine: &Engine, body: &str, from: &str, tell: &mut dyn FnMut(&Answer)) -> Done<Answer> {
        let (mut a, mut told, begun) = (Answer::default(), None::<Instant>, Instant::now());
        let (free, enough) = (writing::repeats(&self.said, from), Cell::new(false));
        let r = engine.ask("/v1/chat/completions", Some(body), &|| enough.get() || self.stopped(), &mut |b| {
            if !enough.get() && a.take(b) {
                enough.set(!free && a.goes_round());
                if enough.get() || told.is_none_or(|t| t.elapsed() > Duration::from_millis(60)) {
                    told = Some(Instant::now());
                    tell(&a);
                }
            }
        });
        a.end();
        tell(&a);
        if crate::log::verbose() {
            let calls: Vec<String> = a.calls.iter().map(|c| format!("{} {}", c.name, c.args)).collect();
            let round = if enough.get() { ", and went round in circles" } else { "" };
            crate::log!("the model took {:.1} s{round}: {r:?} {:?} {calls:?}", begun.elapsed().as_secs_f32(), a.text);
        }
        match r {
            _ if enough.get() || self.stopped() => Ok(a),
            Ok(200) if a.error.is_none() => Ok(a),
            Ok(n) => Err(a.error.unwrap_or(format!("The engine answered with {n}"))),
            Err(e) => Err(format!("The engine does not answer: {e}")),
        }
    }

    fn running(&self) -> Done<&Running> {
        self.run.as_ref().ok_or("The model is not running".into())
    }

    // ---- Talking ----

    fn ask(&mut self, said: &str, think: bool) -> Done<()> {
        self.said = said.to_string();
        let now = self.hands.now();
        let place = (self.hands.front, self.hands.title());
        let moved = std::mem::replace(&mut self.place, place) != self.place;
        // Much of what people ask needs no thought, and so no model.
        let t = crate::sys::clock::local();
        let plain = phrases::plain(said, t.wHour as u32 * 60 + t.wMinute as u32);
        let file = || phrases::perhaps_file(said).filter(|w| super::deeds::is_file(w));
        let plain = plain.or_else(|| file().map(|w| Deed::Files(w, said.trim_start().to_lowercase().starts_with("open"))));
        if !matches!(plain, Some(Deed::Document(..))) {
            self.title = None;
        }
        if let Some(t) = phrases::language(said) {
            self.out.tell(News::Tongue(t));
        }
        // No tool is needed for a translation, and small models would only get lost among them.
        if let Some((text, to)) = phrases::translation(said).filter(|_| plain.is_none()) {
            self.wake()?;
            let done = self.say(&rework(&format!("Translate the text into {to}."), &text, false), &text)?;
            self.out.tell(News::Says(done.clone()));
            self.talk.user(&now, said);
            self.talk.said.push(Said::Model(done, vec![]));
            return Ok(());
        }
        // Whoever has selected something and speaks of "this" means that.
        let this = matches!(plain, Some(Deed::Read(From::This | From::It))) || plain.is_none() && phrases::points(said);
        let marked = this && super::reading::marked(self.hands.front).is_some();
        let task = phrases::task(said, marked);
        // "It" is about the last answer, if there has been one. So is "this", right after an answer that is worth it.
        // Otherwise it is about what is in the window.
        let own = match plain {
            Some(Deed::Read(From::It)) => self.talk.last(),
            Some(Deed::Read(From::This)) if !marked && !moved => {
                let long = if task == Some(Task::Tell) { 200 } else { 1 };
                self.talk.answer().filter(|t| t.chars().count() >= long)
            }
            _ => None,
        };
        if let (Some(t), Some(k)) = (own.map(String::from), task) {
            self.wake()?;
            return self.about(&now, said, &Read { text: t, ..Default::default() }, k, think);
        }
        let plain = match plain {
            Some(Deed::Read(From::This | From::It)) | None if marked => Some(Deed::Read(From::Selection)),
            Some(Deed::Read(From::This | From::It)) => Some(Deed::Read(From::Page)),
            // "Is this a good deal?", as long as it cannot be about an answer.
            None if this && phrases::task(said, true).is_some() && (moved || self.talk.answer().is_none()) => Some(Deed::Read(From::Page)),
            p => p,
        };
        self.count += 1;
        let id = format!("plain{}", self.count);
        if let Some((d, c)) = plain.as_ref().filter(|d| d.complete()).map(|d| (d, d.call(&id))) {
            let s = self.perform(d)?;
            if let Some(more) = s.worked {
                self.talk.user(&now, said);
                self.talk.said.extend([Said::Model(String::new(), vec![c]), Said::Came(id, s.told)]);
                if !more.is_empty() {
                    self.out.tell(News::Says(more.clone()));
                    self.talk.said.push(Said::Model(more, vec![]));
                }
                return Ok(());
            }
            // An app or a page of settings may go by another name, which the model can guess. There is no other
            // way to make this computer louder.
            if !matches!(d, Deed::App(_) | Deed::Quit(_) | Deed::Settings(_) | Deed::Time(_) | Deed::Event(..)) {
                self.talk.user(&now, said);
                self.talk.said.extend([Said::Model(String::new(), vec![c]), Said::Came(id, s.told.clone())]);
                self.out.tell(News::Says(s.told));
                return Ok(());
            }
        }
        self.wake()?;
        let small = self.running()?.mind.small();
        let mut how = Manner { thinking: think && !small, small, ..Default::default() };
        self.talk.shorten(how.longest);
        self.talk.user(&now, said);
        let mut before: Vec<Call> = vec![];
        if let Some((d, c)) = plain.filter(|d| !d.complete()).map(|d| (d.clone(), d.call(&id))) {
            // It is clear what to look at first. What to say about that is not.
            let task = task.filter(|k| d != Deed::Read(From::Page) || *k != Task::Tell);
            let (w, came) = self.carry_out(&d);
            if let (Some(r), Some(k)) = (&came.read, task) {
                self.talk.said.pop();
                return self.about(&now, said, r, k, think);
            }
            let s = self.took(came, w)?;
            before.push(c.clone());
            self.talk.said.extend([Said::Model(String::new(), vec![c]), Said::Came(id, s.told)]);
            if let Some(t) = s.answer {
                self.talk.said.push(Said::Model(t, vec![]));
                return Ok(());
            }
            self.out.tell(News::Awake(true));
        }
        // A letter or a poem is there to be read. It is only made a file for somebody who wants one.
        let letters = !wants_file(said) && !looks_for(said);
        for _ in 0..STEPS {
            let (body, out, guided) = (self.talk.request(how), self.out.clone(), self.talk.guided(how));
            let a = self.stream(&self.running()?.engine, &body, "", &mut |a| {
                // What they say before they choose a tool is not worth much, such as that they cannot do it.
                let t = if guided { a.chosen(letters) } else { a.shown(letters) };
                if !t.trim().is_empty() {
                    out.tell(News::Says(t));
                }
            })?;
            if self.stopped() {
                self.talk.said.push(Said::Model(a.shown(letters), vec![]));
                return Ok(());
            }
            let mut calls: Vec<Call> = a.calls.iter().filter(|c| !c.name.is_empty()).cloned().collect();
            if guided && answers(&a.text, &calls, said) {
                // It had to choose something, and nobody has asked for that.
                calls.clear();
            }
            if how.thinking && calls.is_empty() && a.text.trim().is_empty() {
                // It has thought for as long as it may, or in circles.
                how.thinking = false;
                continue;
            }
            let answered = calls.iter().find_map(|c| match deed(c) {
                Ok(Deed::Say(t)) => Some((None, t)),
                Ok(Deed::Document(title, t)) if letters && !t.trim().is_empty() => Some((Some(title), t)),
                _ => None,
            });
            if calls.is_empty() || calls.len() == 1 && answered.is_some() {
                let (title, t) = answered.unwrap_or((None, a.text));
                let t = t.trim().to_string();
                self.title = title.filter(|t| !t.trim().is_empty());
                if t.trim().is_empty() && before.is_empty() {
                    return Err("The model had nothing to say".into());
                }
                if guided {
                    self.out.tell(News::Says(t.clone()));
                }
                self.talk.said.push(Said::Model(t, vec![]));
                return Ok(());
            }
            // Small models sometimes do the same thing over and over.
            let again = calls.iter().all(|c| before.iter().any(|b| (&b.name, &b.args) == (&c.name, &c.args)));
            if again {
                return Ok(());
            }
            before.extend(calls.clone());
            self.talk.said.push(Said::Model(if guided { String::new() } else { a.text.clone() }, calls.clone()));
            let (mut plain, mut answer) = (true, None);
            for c in &calls {
                let s = match deed(c) {
                    Ok(Deed::Say(t)) => Step { told: "Said.".into(), answer: Some(t), plain: true, worked: None },
                    Ok(d) if !self.stopped() => self.perform(&d)?,
                    Ok(_) => Step::told("The user stopped this."),
                    Err(e) => Step::told(format!("That did not work: {e}")),
                };
                self.talk.said.push(Said::Came(c.id.clone(), s.told));
                plain &= s.plain;
                answer = answer.or(s.answer);
            }
            if self.stopped() {
                return Ok(());
            }
            if let Some(t) = answer.filter(|_| single(said)) {
                self.talk.said.push(Said::Model(t, vec![]));
                return Ok(());
            }
            if plain && single(said) {
                return Ok(());
            }
        }
        Ok(())
    }

    /// What "this" and "it" stand for, put in where they would end up in a note, a reminder or a search.
    fn meant(&self, d: &Deed) -> Option<Deed> {
        match d {
            Deed::Note(t) => {
                let last = self.talk.last().filter(|_| phrases::pronoun(t) == Some("it")).map(String::from);
                phrases::pronoun(t).and_then(|_| last.or_else(|| self.hands.whole())).map(Deed::Note)
            }
            Deed::Document(_, t) => {
                let last = || Some((self.title.clone(), self.talk.last()?.to_string()));
                let marked = || Some((None, super::reading::marked(self.hands.front)?));
                let it = if phrases::pronoun(t)? == "this" { marked().or_else(last) } else { last().or_else(marked) };
                let (title, text) = it?;
                Some(Deed::Document(title.unwrap_or_else(|| writing::title(&text)), prose::outside(&text)))
            }
            Deed::Web(q) => phrases::pronoun(q).and_then(|_| self.hands.this(120)).map(Deed::Web),
            Deed::Event(t, day, at, long, place) => {
                phrases::named(t, "")?;
                let t = phrases::named(t, &self.hands.this(60)?)?;
                Some(Deed::Event(t, day.clone(), *at, *long, place.clone()))
            }
            _ => None,
        }
    }

    /// Do something that the model asks for.
    fn perform(&mut self, d: &Deed) -> Done<Step> {
        let meant = self.meant(d);
        let d = meant.as_ref().unwrap_or(d);
        // Models like to work out dates, and are bad at it. What the user said is better.
        let today = calendar::today();
        let fixed = match d {
            Deed::Event(title, _, start, long, place) => when::spoken_of_with(&self.said, title, today)
                .map(|day| Deed::Event(title.clone(), when::plain(day), *start, *long, place.clone())),
            Deed::Events(_, n) => when::spoken_of(&self.said, today).map(|day| Deed::Events(when::plain(day), *n)),
            _ => None,
        };
        let d = fixed.as_ref().unwrap_or(d);
        if !asked_for(d, &self.said) {
            // What they have written may well be the answer, but not to somebody who is looking for something.
            let Some(t) = d.text().filter(|t| !looks_for(&self.said) && !t.trim().is_empty()) else {
                return Ok(Step::told("That was not done, because the user has not asked for it. Answer them, or do what they asked for."));
            };
            self.out.tell(News::Says(t.to_string()));
            if let Deed::Document(title, _) = d {
                self.title = Some(title.clone()).filter(|t| !t.trim().is_empty());
            }
            return Ok(Step { answer: Some(t.to_string()), ..Step::told("The user has seen this text. Nothing else was done with it.") });
        }
        if matches!(d, Deed::Note(t) | Deed::Document(_, t) if phrases::pronoun(t).is_some()) {
            return Ok(Step::told("There is nothing yet that could be kept."));
        }
        if let Some(q) = risk(d).filter(|_| self.foreign && !wanted(d, &self.said)) {
            self.out.tell(News::Wants(q, "The idea may come from something that was read here."));
            if !self.agreed() {
                return Ok(Step::told("The user does not want that. Do not try it again."));
            }
        }
        // What is gone from the calendar does not come back. So the user always has to say yes to that, by its full name.
        if let Deed::Unplan(words, on) = d {
            let Some(p) = super::deeds::planned(words, on) else {
                return Ok(Step::told("There is nothing like that in the calendar."));
            };
            self.out.tell(News::Wants(format!("Delete {}?", p.name), "It cannot be brought back."));
            if !self.agreed() {
                return Ok(Step { told: "The user keeps it after all.".into(), answer: None, plain: true, worked: Some(String::new()) });
            }
            // Nothing but what they have said yes to.
            if super::deeds::planned(words, on).is_none_or(|q| q.name != p.name) {
                return Ok(Step::told("The calendar has changed in the meantime, so nothing was deleted."));
            }
        }
        let (worked, c) = self.carry_out(d);
        self.took(c, worked)
    }

    /// Do it, and say so in the panel. What the first part of the answer means is in `Step::worked`.
    fn carry_out(&mut self, d: &Deed) -> (Option<String>, Came) {
        match d {
            Deed::Look(_) => self.out.tell(News::Busy("Looking".into())),
            Deed::Read(_) => self.out.tell(News::Busy("Reading".into())),
            Deed::Status => self.out.tell(News::Busy("Having a look at this PC".into())),
            _ => {}
        }
        let wide = if engine::good_graphics() { 1280 } else { 896 };
        let (out, stop) = (self.out.clone(), self.stop.clone());
        let mut c = self.hands.perform(d, wide, &mut |n, all| {
            if all > 1 {
                out.tell(News::Busy(format!("Reading page {n} of {all}")));
            }
            !stop.load(Acquire)
        });
        let worked = c
            .shown
            .as_ref()
            .and_then(|s| c.told.strip_prefix(&format!("Done: {}", s.1)))
            .map(|m| m.trim_start_matches(['.', ' ']).to_string());
        let worked = worked.or((!c.files.is_empty()).then(String::new));
        if let Some((sym, t)) = c.shown.take() {
            self.did |= d.complete();
            let only = c.read.is_some() || c.seen.is_some();
            self.out.tell(if only { News::Saw(sym, t) } else { News::Did(sym, t, std::mem::take(&mut c.files)) });
        }
        if c.leads {
            self.out.tell(News::Leads);
        }
        (worked, c)
    }

    /// What to tell the model of what came of something.
    fn took(&mut self, c: Came, worked: Option<String>) -> Done<Step> {
        let plain = worked.as_ref().is_some_and(String::is_empty);
        if let Some(s) = c.seen {
            self.foreign = true;
            let said = self.said.clone();
            let a = self.see(&s, &said)?;
            let words: String = s.about.chars().take(1500).collect();
            let told = match &a {
                Some(a) => format!("You looked, and told the user: {a}\n\n{words}"),
                None => format!("There is no picture, because what it takes to see has not been downloaded. What is known:\n{words}"),
            };
            return Ok(Step { answer: a, ..Step::told(told) });
        }
        if let Some(r) = c.read {
            self.foreign = true;
            let (head, text, whole) = self.digest(&r)?;
            return Ok(Step::told(if whole {
                // What to do with it comes first. Whatever comes after a text, small models take for a part of it.
                format!("The user asks: {}\n\n{head}<text>\n{text}\n</text>", self.said)
            } else {
                // After many notes they have forgotten that, and only go on about the numbers.
                format!("{head}\n{text}\n\n(That was the text. Now do what the user asked, in the language of the user.)")
            }));
        }
        Ok(Step { told: c.told, answer: None, plain, worked })
    }

    /// Wait for the user to say yes or no.
    fn agreed(&mut self) -> bool {
        loop {
            match self.orders.recv_timeout(Duration::from_millis(200)) {
                Ok((_, Order::Allow(yes))) => return yes,
                Ok((_, Order::Warm)) => {}
                Ok(o) => {
                    // They want something else instead.
                    self.later.push_back(o);
                    self.stop.store(true, Release);
                    return false;
                }
                Err(RecvTimeoutError::Timeout) if !self.stopped() => {}
                Err(_) => return false,
            }
        }
    }

    // ---- Reading and seeing ----

    /// What to tell the model of a text: what it is, and then all of it, or notes on each part of a long one. Last comes
    /// whether it is all of it.
    fn digest(&mut self, r: &Read) -> Done<(String, String, bool)> {
        let mut head = String::new();
        if !r.title.is_empty() {
            head += &format!("Title: {}\n", r.title);
        }
        if !r.address.is_empty() {
            head += &format!("Address: {}\n", r.address);
        }
        if r.text.len() <= PIECE {
            return Ok((head, r.text.clone(), true));
        }
        // Many a long one is short without the lines that are on every page of it.
        let once = article::once(&r.text);
        let all = article::pieces(&once, PIECE);
        if all.len() <= 1 {
            return Ok((head, once, true));
        }
        // Of a book, some parts from all over it.
        let n = all.len().min(PIECES);
        let some: Vec<&str> = (0..n).map(|i| all[i * all.len() / n]).collect();
        if n < all.len() {
            head += &format!("The text is so long that only {n} of its {} parts were read.\n", all.len());
        }
        let mut taken = vec![];
        for (i, p) in some.iter().enumerate() {
            self.out.tell(News::Busy(format!("Reading part {} of {n}", i + 1)));
            let a = self.stream(&self.running()?.engine, &notes(p), p, &mut |_| {})?;
            if self.stopped() {
                break;
            }
            taken.push(format!("Part {}: {}", i + 1, a.text.trim()));
        }
        Ok((head, format!("Notes on the parts of a long text:\n{}", taken.join("\n")), false))
    }

    /// Look at a picture, and answer the user's question about it. Nothing if there is nothing to see with.
    fn see(&mut self, s: &Seen, question: &str) -> Done<Option<String>> {
        let (mind, eyes) = (self.running()?.mind, self.running()?.eyes);
        if !store::has(&mind.eyes) {
            return Ok(None);
        }
        if !eyes && self.sight.as_mut().is_none_or(|s| s.0.ready().is_err()) {
            let mut e = Engine::start(Role::See, &mind.part, Some(&mind.eyes)).map_err(|e| format!("The engine did not start: {e}"))?;
            e.wait(&self.stop)?;
            self.sight = Some((e, Instant::now()));
        }
        let (body, out) = (look(question, &s.about, &s.picture, if eyes { WORK } else { TALK }), self.out.clone());
        let engine = if eyes { &self.running()?.engine } else { &self.sight.as_ref().ok_or("nothing to see with")?.0 };
        let a = self.stream(engine, &body, "", &mut |a| {
            if !a.text.trim().is_empty() {
                out.tell(News::Says(a.text.clone()));
            }
        })?;
        if let Some(s) = &mut self.sight {
            s.1 = Instant::now();
        }
        Ok(Some(a.text.trim().to_string()))
    }

    /// A file that the user has given to it, with a question, or to say what is in it.
    fn given(&mut self, path: &str, said: &str) -> Done<()> {
        let (out, stop) = (self.out.clone(), self.stop.clone());
        let read = super::reading::file(path, &mut |n, all| {
            out.tell(News::Busy(format!("Reading page {n} of {all}")));
            !stop.load(Acquire)
        });
        if self.stopped() {
            return Ok(());
        }
        let Some(r) = read else {
            let s = eyes::file(path).ok_or("There is nothing in this file that can be read or seen")?;
            self.wake()?;
            return self.ask_about(&s, said);
        };
        self.wake()?;
        let question = if said.trim().is_empty() { "Summarize this file briefly." } else { said };
        if let Some(t) = phrases::language(question) {
            self.out.tell(News::Tongue(t));
        }
        self.talk.shorten(Manner::default().longest);
        // Nothing has to be done for that, so nothing is offered.
        self.about(&self.hands.now(), question, &r, phrases::task(question, true).unwrap_or(Task::Tell), false)
    }

    /// A question about a picture that the user has given to it.
    fn ask_about(&mut self, s: &Seen, said: &str) -> Done<()> {
        self.foreign = true;
        self.out.tell(News::Busy("Looking".into()));
        let question = if said.trim().is_empty() { "What is this?" } else { said };
        let now = self.hands.now();
        self.talk.user(&now, &format!("{question}\n(There is a picture with that. {})", s.about));
        match self.see(s, question)? {
            Some(a) => self.talk.said.push(Said::Model(a, vec![])),
            None => return Err("What it takes to see pictures has not been downloaded yet".into()),
        }
        Ok(())
    }

    // ---- Writing ----

    fn work(&mut self, way: Way, text: &str) -> Done<()> {
        self.wake()?;
        let (rule, freely) = (way.rule(), way != Way::Proofread);
        let done = if way.by_pieces() {
            self.rewrite(text, &|t| rework(&rule, t, freely))?
        } else {
            let (_, text, _) = self.digest(&Read { text: text.to_string(), ..Default::default() })?;
            self.say(&rework(&rule, &text, freely), &text)?
        };
        self.out.tell(News::Says(done.clone()));
        self.foreign = true;
        self.wrote("", &format!("{} this text:", way.name()), text, done);
        Ok(())
    }

    /// Do what somebody wants to have done with a text, or answer their question about it.
    fn about(&mut self, now: &str, said: &str, r: &Read, task: Task, think: bool) -> Done<()> {
        self.foreign = true;
        let think = think && !self.running()?.mind.small();
        let (done, text) = match task {
            Task::Correct => (self.rewrite(&r.text, &|t| rework(&Way::Proofread.rule(), t, false))?, r.text.clone()),
            Task::Change => (self.rewrite(&r.text, &|t| about(said, t, think))?, r.text.clone()),
            Task::Reply | Task::Tell => {
                let (head, text, _) = self.digest(r)?;
                let text = format!("{head}{text}");
                (self.say(&about(said, &text, think), &text)?, text)
            }
        };
        if done.trim().is_empty() && think && !self.stopped() {
            return self.about(now, said, r, task, false);
        }
        let done = if task == Task::Correct && done.trim() == text.trim() { "I found no mistakes in it.".into() } else { done };
        self.out.tell(News::Says(done.clone()));
        self.wrote(now, said, &text, done);
        Ok(())
    }

    /// Have the model write something, without what it likes to put around that.
    fn say(&mut self, body: &str, text: &str) -> Done<String> {
        let out = self.out.clone();
        let a = self.stream(&self.running()?.engine, body, text, &mut |a| {
            if !a.text.trim().is_empty() {
                out.tell(News::Says(a.text.clone()));
            }
        })?;
        Ok(writing::bare(&a.text, text).to_string())
    }

    /// Have the model make another text out of one, piece by piece if it is long.
    fn rewrite(&mut self, text: &str, body: &dyn Fn(&str) -> String) -> Done<String> {
        let (all, out) = (article::pieces(text, PIECE), self.out.clone());
        let mut done = String::new();
        for (i, p) in all.iter().enumerate() {
            let (before, n) = (done.clone(), all.len());
            if n > 1 {
                out.tell(News::Busy(format!("Part {} of {n}", i + 1)));
            }
            let a = self.stream(&self.running()?.engine, &body(p), p, &mut |a| {
                if !a.text.trim().is_empty() {
                    out.tell(News::Says(format!("{before}{}", a.text)));
                }
            })?;
            if !done.is_empty() {
                done.push_str("\n\n");
            }
            done.push_str(writing::bare(&a.text, p));
            if self.stopped() {
                break;
            }
        }
        Ok(done)
    }

    /// What they say next may be about the text, or about what has become of it.
    fn wrote(&mut self, now: &str, said: &str, text: &str, done: String) {
        let short: String = text.chars().take(PIECE).collect();
        self.talk.user(now, &format!("{said}\n\n<text>\n{short}\n</text>"));
        self.talk.said.push(Said::Model(done, vec![]));
    }
}

/// How every conversation begins, up to what the user says first.
fn beginning(answer: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(answer).ok()?;
    let p = v.get("prompt")?.as_str()?;
    Some(p[..p.rfind(HERE)?].to_string())
}
