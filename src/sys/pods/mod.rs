//! Looks after AirPods, in the process that has the dock: connects them, knows how they are doing, and does what
//! the user has decided about them.
//!
//! One thread does all of this. It sleeps until there is news of any kind, and whatever takes its time is done by
//! a thread of its own, which sends news in turn. As long as no pair is known, it only waits for one.

pub mod air;
mod keep;
mod pipe;
pub mod setup;
pub mod share;
mod tone;
pub mod voice;

use self::air::{Ear, Line, Radio, Watch};
use self::keep::Kept;
use self::pipe::Pipe;
use self::tone::Tone;
use self::voice::{Hear, Voice};
use crate::ctx::Cmd;
use crate::logic::pods::aap::{self, set, Mode, Press, Said};
use crate::logic::pods::around::{Around, Case, Mine};
use crate::logic::pods::beacon::Keys;
use crate::logic::pods::care::{after, Act, Care};
use crate::logic::pods::helper::{self, from_helper, from_pair, FromHelper, FromPair, Helper};
use crate::logic::pods::hush::Hush;
use crate::logic::pods::listen::{self, Listen};
use crate::logic::pods::nod::Nod;
use crate::logic::pods::state::*;
use crate::logic::pods::warn::Warn;
use crate::logic::pods::wear::{self, Wear};
use crate::logic::pods::{can, spelled};
use crate::settings::Airpods;
use crate::sys::win::now;
use crate::sys::work::Reply;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::Media::Control::GlobalSystemMediaTransportControlsSession as Player;
use windows::Win32::System::Com::*;

pub enum News {
    /// Something was paired or removed.
    Devices,
    /// Bluetooth was switched on or off.
    Radio,
    /// A pair is connected to this computer, or is not any more.
    Up(u64, bool),
    /// A broadcast, without Apple's number before it.
    Heard {
        address: u64,
        strength: i16,
        data: Vec<u8>,
    },
    /// Windows has stopped listening for broadcasts, and why.
    Deaf(String),
    /// The sound of this computer goes somewhere else now.
    Sound,
    Want(Box<Airpods>, bool),
    Order(Order),
    /// From the channel to a pair. Older channels than the one in use are not listened to any more.
    Pair(u64, u32, Talk),
    /// From the pipe on which the helper tells how it is doing.
    Helper(Talk),
    /// From the pipe of its microphone.
    Microphone(u32, Talk),
    /// How far getting or removing the helper has come, and whether that is the end of it.
    Setup(Helper, bool),
    Paused(u64, Vec<Player>),
    /// Windows could not do what it was asked to about connecting a pair.
    Refused(u64, String),
    /// Calls through Windows are off for a pair because of us, or are not.
    Quiet(u64, bool),
    Stop(bool),
}

pub enum Talk {
    Open(Pipe),
    Said(Vec<u8>),
    Over,
}

/// What the rest of the program has of it.
pub struct Engine {
    tx: Sender<News>,
    thread: std::thread::JoinHandle<()>,
}

impl Engine {
    /// `rest` while nobody is there, or the battery is to last.
    pub fn start(cfg: &Airpods, rest: bool, out: Sender<Reply>, core: isize) -> Option<Engine> {
        let (tx, rx) = channel();
        let work = (cfg.clone(), rest, tx.clone());
        let run = move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            Work::new(work.0, work.1, work.2, out, core).run(rx);
        };
        let thread = std::thread::Builder::new().name("wapples-pods".into()).spawn(run);
        thread.inspect_err(|e| crate::log!("pods: {e}")).ok().map(|thread| Engine { tx, thread })
    }

    pub fn want(&self, cfg: &Airpods, rest: bool) {
        let _ = self.tx.send(News::Want(Box::new(cfg.clone()), rest));
    }

    pub fn order(&self, o: Order) {
        let _ = self.tx.send(News::Order(o));
    }

    pub fn sound(&self) {
        let _ = self.tx.send(News::Sound);
    }

    /// End, and give back to Windows what it had, unless another one of us takes over.
    pub fn stop(self, give_back: bool) {
        let _ = self.tx.send(News::Stop(give_back));
        let _ = self.thread.join();
    }
}

/// Give back to Windows what it had, in case that nobody did.
pub fn put_back() {
    for (address, mut kept) in keep::all() {
        if kept.quiet && air::set_hands_free(address, true) {
            kept.quiet = false;
            kept.save(address);
        }
    }
}

/// Do something that takes its time.
fn aside(name: &str, f: impl FnOnce() + Send + 'static) {
    let run = move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        f();
    };
    let _ = std::thread::Builder::new().name(format!("wapples-{name}")).stack_size(512 * 1024).spawn(run);
}

/// Open a pipe, say something on it, and hand on whatever comes from it until it is over.
fn talk(name: &'static str, first: Option<Vec<u8>>, tell: impl Fn(Talk) -> bool + Send + 'static) {
    aside("pipe", move || {
        match Pipe::open(name) {
            Ok(p) => {
                if first.is_none_or(|f| p.write(&f)) && tell(Talk::Open(p.clone())) {
                    while let Some(m) = p.read() {
                        if !tell(Talk::Said(m)) {
                            return;
                        }
                    }
                }
            }
            Err(e) if crate::log::verbose() => crate::log!("pods: {name}: {e}"),
            Err(_) => {}
        }
        tell(Talk::Over);
    });
}

/// Being connected, or let go of.
struct Wish {
    on: bool,
    until: f64,
    /// When to ask Windows once more.
    again: Option<f64>,
}

/// What it takes to look after one pair.
#[derive(Default)]
struct Mate {
    line: Option<Line>,
    kept: Kept,
    keys: Option<Keys>,
    wish: Option<Wish>,
    /// Since when it is connected, and what was still to be seen to shortly after that.
    settle: Option<f64>,
    settled: u8,
    /// The control channel, and which one it is. `again` is when to open another one.
    pipe: Option<Pipe>,
    round: u32,
    dialing: bool,
    again: Option<f64>,
    tries: u32,
    care: Option<Care>,
    wear: Wear,
    paused: Vec<Player>,
    hush: Hush,
    warn: Warn,
    listen: Listen,
    voice: Option<Voice>,
    tone: Option<Tone>,
    /// When to see whether Windows may use them for calls again.
    calls: Option<f64>,
    /// That is being switched on or off. It has been looked at since they were connected.
    switching: bool,
    looked: bool,
    /// The user has disconnected them, and does not want them back while they are still worn.
    declined: bool,
}

impl Mate {
    fn hang_up(&mut self) {
        if let Some(p) = self.pipe.take() {
            p.close();
        }
        (self.care, self.voice, self.dialing) = (None, None, false);
        self.listen = Listen::default();
        self.round += 1;
    }
}

/// The microphone that the helper shows to Windows, and whose it is.
struct Microphone {
    whose: u64,
    round: u32,
    pipe: Option<Pipe>,
}

struct Work {
    cfg: Airpods,
    rest: bool,
    tx: Sender<News>,
    out: Sender<Reply>,
    core: isize,
    board: Option<share::Board>,
    pods: Pods,
    /// As it was last told to everybody.
    shown: Option<Pods>,
    cards: Vec<Card>,
    mates: HashMap<u64, Mate>,
    around: Around,
    _watch: Option<Watch>,
    radio: Option<Radio>,
    ear: Option<Ear>,
    ear_again: Option<f64>,
    ear_tries: u32,
    /// When to look at all devices again. Windows tells of each part of them by itself.
    look: Option<f64>,
    helper: Option<Pipe>,
    helper_again: Option<f64>,
    helper_tries: u32,
    dialing: bool,
    /// The helper is being installed or removed.
    setup: Option<Arc<AtomicBool>>,
    microphone: Option<Microphone>,
    microphones: u32,
    /// Whoever wears this pair has been asked something, and may nod until then.
    nodding: Option<(u64, Nod, f64)>,
}

/// How long it may take until a pair is connected, and when to ask for it once more.
const CONNECT: (f64, f64) = (16.0, 7.0);
const LET_GO: (f64, f64) = (12.0, 5.0);

impl Work {
    fn new(cfg: Airpods, rest: bool, tx: Sender<News>, out: Sender<Reply>, core: isize) -> Work {
        Work {
            cfg,
            rest,
            out,
            core,
            board: share::Board::new(),
            pods: Pods::default(),
            shown: None,
            cards: vec![],
            mates: HashMap::new(),
            around: Around::default(),
            _watch: Watch::new(tx.clone()),
            radio: None,
            ear: None,
            ear_again: None,
            ear_tries: 0,
            look: None,
            helper: None,
            helper_again: None,
            helper_tries: 0,
            dialing: false,
            setup: None,
            microphone: None,
            microphones: 0,
            nodding: None,
            tx,
        }
    }

    fn run(mut self, rx: Receiver<News>) {
        self.look_around();
        loop {
            self.settle();
            self.publish();
            let first = match self.next() {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(t) => rx.recv_timeout(Duration::from_secs_f64((t - now()).clamp(0.0, 3600.0))),
            };
            let mut news = match first {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => None,
                Ok(n) => Some(n),
            };
            // Everything that waits, so that much of it at once only has to be told once.
            while let Some(n) = news.take() {
                if let News::Stop(give_back) = n {
                    return self.stop(give_back);
                }
                self.news(n);
                news = rx.try_recv().ok();
            }
            self.due();
        }
    }

    fn stop(mut self, give_back: bool) {
        self.ear = None;
        if let Some(s) = &self.setup {
            s.store(true, Relaxed);
        }
        for (a, m) in &mut self.mates {
            let out = self.pods.pair(*a).is_some_and(|p| p.output);
            if let Some(v) = air::volume(None).filter(|_| out).and_then(|v| m.hush.stop(v)) {
                air::volume(Some(v));
            }
            if let Some(p) = m.pipe.as_ref().filter(|_| m.voice.is_some()) {
                p.write(&aap::LISTEN_NO_MORE);
            }
            m.hang_up();
        }
        self.microphone_off();
        if let Some(h) = self.helper.take() {
            h.close();
        }
        if give_back {
            put_back();
        }
    }

    // ---- What there is ----

    /// Find out which pairs are paired, and whether they are connected.
    fn look_around(&mut self) {
        self.look = None;
        // To look at everything without any.
        #[cfg(debug_assertions)]
        if let Some(p) = std::env::var_os("WAPPLES_PODS").and_then(|f| serde_json::from_slice(&std::fs::read(f).ok()?).ok()) {
            self.pods = p;
            let a = self.pods.first().map_or(0, |p| p.address);
            match std::env::var("WAPPLES_CARD").as_deref() {
                Ok("near") => self.card(Card::Near(a)),
                Ok("low") => self.card(Card::Low(a)),
                Ok(_) => self.card(Card::Connected(a)),
                _ => {}
            }
            return;
        }
        let known = air::known();
        self.pods.pairs.retain(|p| known.iter().any(|k| k.address == p.address));
        let gone: Vec<u64> = self.mates.keys().filter(|a| !known.iter().any(|k| k.address == **a)).copied().collect();
        for a in gone {
            crate::log!("pods: {} is not paired any more", spelled(a));
            if let Some(mut m) = self.mates.remove(&a) {
                m.hang_up();
            }
        }
        if known.is_empty() {
            (self.radio, self.ear, self.ear_again) = (None, None, None);
            self.helper_state();
            return;
        }
        if self.radio.is_none() {
            self.radio = Radio::new(self.tx.clone());
        }
        self.pods.radio = self.radio.as_ref().is_some_and(Radio::on);
        for k in known {
            let m = self.mates.entry(k.address).or_default();
            if self.pods.pair(k.address).is_none() {
                m.kept = Kept::load(k.address);
                m.keys = m.kept.keys();
                let mut p = Pair::new(k.address, &k.name, k.id);
                p.about = m.kept.about.clone();
                if !p.about.name.is_empty() {
                    p.name = p.about.name.clone();
                }
                crate::log!("pods: {} is {} ({})", spelled(k.address), p.model().name, if k.up { "connected" } else { "not connected" });
                self.pods.pairs.push(p);
            }
            // What was told about it before does not hold for another adapter.
            m.line = Line::new(k.address, self.tx.clone()).inspect_err(|e| crate::log!("pods: {e}")).ok();
            let up = m.line.as_ref().map_or(k.up, Line::up);
            self.up(k.address, up);
        }
        self.helper_state();
    }

    /// A pair is connected, or is not any more.
    fn up(&mut self, address: u64, up: bool) {
        let t = now();
        let Some(m) = self.mates.get_mut(&address) else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        if up == (p.link == Link::Connected) {
            return;
        }
        crate::log!("pods: {} is {}", p.name, if up { "connected" } else { "not connected any more" });
        if up {
            (p.link, p.trouble) = (Link::Connected, String::new());
            (m.settle, m.settled, m.tries, m.again) = (Some(t + 0.7), 0, 0, Some(t));
            (m.warn, m.looked, m.declined) = (Warn::default(), false, false);
            self.card(Card::Connected(address));
            return;
        }
        // Whatever plays would go on loudly from the speakers.
        let pause = p.output && self.cfg.of(address).worn;
        m.hang_up();
        p.leave();
        m.wear.stop();
        (m.settle, m.tone) = (None, None);
        m.paused.clear();
        if m.wish.take_if(|w| !w.on).is_none() && pause {
            let tx = self.tx.clone();
            aside("pause", move || {
                let _ = tx.send(News::Paused(0, air::pause()));
            });
        }
        if self.microphone.as_ref().is_some_and(|m| m.whose == address) {
            self.microphone_off();
        }
    }

    // ---- News ----

    fn news(&mut self, n: News) {
        let t = now();
        match n {
            News::Devices => self.look = Some(t + 0.6),
            News::Radio => {
                self.pods.radio = self.radio.as_ref().is_some_and(Radio::on);
                (self.ear, self.ear_again, self.ear_tries) = (None, None, 0);
                self.look = Some(t + 0.6);
            }
            News::Up(a, up) => self.up(a, up),
            News::Heard { address, strength, data } => self.heard(address, strength, &data),
            News::Deaf(why) => {
                // The one that said so may not be the one that listens now.
                if self.ear.take().is_some() {
                    self.ear_tries += 1;
                    self.ear_again = Some(t + (5 << self.ear_tries.min(5)) as f64);
                    crate::log!("pods: no broadcasts can be heard ({why})");
                }
            }
            News::Sound => {
                for p in self.pods.pairs.iter_mut().filter(|p| p.link == Link::Connected) {
                    p.output = air::is_output(p.address);
                }
            }
            News::Want(cfg, rest) => self.want(*cfg, rest),
            News::Order(o) => self.order(o),
            News::Pair(a, round, x) => self.pair(a, round, x),
            News::Helper(x) => self.from_helper(x),
            News::Microphone(round, x) => self.from_microphone(round, x),
            News::Setup(h, over) => {
                self.pods.helper = h;
                if over {
                    self.setup = None;
                    if !matches!(self.pods.helper, Helper::Failed(_)) {
                        self.helper_tries = 0;
                        self.helper_state();
                    }
                }
            }
            News::Paused(a, v) => {
                if let Some(m) = self.mates.get_mut(&a) {
                    m.wear.did_pause(!v.is_empty());
                    m.paused.extend(v);
                }
            }
            News::Refused(a, why) => {
                crate::log!("pods: {why}");
                self.give_up(a, why);
            }
            News::Quiet(a, quiet) => {
                if let Some(m) = self.mates.get_mut(&a) {
                    (m.switching, m.kept.quiet) = (false, quiet);
                    m.kept.save(a);
                }
            }
            News::Stop(_) => {}
        }
    }

    fn heard(&mut self, from: u64, strength: i16, data: &[u8]) {
        let t = now();
        self.ear_tries = 0;
        let mine: Vec<Mine> = self
            .pods
            .pairs
            .iter()
            .map(|p| Mine {
                address: p.address,
                id: p.id,
                keys: self.mates.get(&p.address).and_then(|m| m.keys.as_ref()),
                up: p.link == Link::Connected,
            })
            .collect();
        let Some(f) = self.around.hear(from, strength, data, &mine, t) else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == f.pair) else { return };
        p.hear(&f.beacon);
        if p.link == Link::Away {
            p.link = Link::Near;
        }
        let (here, sure) = (p.link == Link::Connected, p.reach == Reach::Ready);
        let Some(m) = self.mates.get_mut(&f.pair) else { return };
        m.declined &= f.beacon.worn.contains(&true);
        let (wish, declined) = (m.wish.is_some(), m.declined);
        match f.case {
            Some(Case::Opened) if !here && !wish => self.card(Card::Near(f.pair)),
            Some(Case::Closed) => self.card(Card::Gone(f.pair)),
            _ => {}
        }
        if here && !sure {
            self.worn(f.pair);
        }
        if f.alone && !here && !wish && !declined && self.cfg.of(f.pair).join {
            crate::log!("pods: somebody wears them, and they are connected to nothing");
            self.connect(f.pair, true);
        }
    }

    /// Where they are has changed, perhaps. Music follows that.
    fn worn(&mut self, address: u64) {
        let t = now();
        let want = self.cfg.of(address).worn;
        let Some(p) = self.pods.pair(address) else { return };
        let (worn, known, output) = (p.worn(), p.placed(), p.output);
        let Some(m) = self.mates.get_mut(&address) else { return };
        if !known {
            return;
        }
        if !want {
            m.wear.stop();
            return;
        }
        let d = m.wear.now(worn, t);
        // What is heard from somewhere else goes on.
        match d.filter(|d| output || *d != wear::Do::Pause) {
            Some(wear::Do::Pause) => {
                let tx = self.tx.clone();
                aside("pause", move || {
                    let _ = tx.send(News::Paused(address, air::pause()));
                });
            }
            Some(wear::Do::Resume) => {
                let v = std::mem::take(&mut m.paused);
                aside("resume", move || air::resume(&v));
            }
            Some(wear::Do::Forget) => m.paused.clear(),
            None => {}
        }
    }

    // ---- The control channel ----

    /// Open the channel to a pair, if it is connected and there is somebody who can.
    fn dial(&mut self, address: u64) {
        let Some(m) = self.mates.get_mut(&address) else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        m.again = None;
        if p.link != Link::Connected || self.pods.helper != Helper::Ready || m.dialing || m.pipe.is_some() {
            return;
        }
        (m.dialing, p.reach) = (true, if p.reach == Reach::Taken { Reach::Taken } else { Reach::Waiting });
        m.round += 1;
        let (round, tx) = (m.round, self.tx.clone());
        talk(helper::CHANNEL, Some(helper::open(address)), move |x| tx.send(News::Pair(address, round, x)).is_ok());
    }

    /// The channel is of no use any more. Another one may be.
    fn lost(&mut self, address: u64, reach: Reach, why: &str) {
        const WAIT: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 15.0, 30.0];
        if let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) {
            crate::log!("pods: no control over {}: {why}", p.name);
            p.reach = reach;
            (p.studio, p.listens) = (false, false);
        }
        if let Some(m) = self.mates.get_mut(&address) {
            m.hang_up();
            m.again = Some(now() + WAIT[(m.tries as usize).min(5)]);
            m.tries += 1;
        }
        self.look_after_microphone();
    }

    fn pair(&mut self, address: u64, round: u32, x: Talk) {
        let t = now();
        let Some(m) = self.mates.get_mut(&address).filter(|m| m.round == round) else {
            if let Talk::Open(p) = x {
                p.close();
            }
            return;
        };
        let said = match x {
            Talk::Open(pipe) => {
                (m.pipe, m.dialing) = (Some(pipe), false);
                return;
            }
            Talk::Over => return self.lost(address, Reach::None, "the helper has closed the pipe"),
            Talk::Said(said) => said,
        };
        match from_pair(&said) {
            Some(FromPair::Opened(0)) => m.care = Some(Care::new(t)),
            Some(FromPair::Opened(helper::TAKEN)) => self.lost(address, Reach::Taken, "another program has it"),
            Some(FromPair::Opened(n) | FromPair::Ended(n)) => self.lost(address, Reach::None, &format!("error {n}")),
            Some(FromPair::Call(on)) => {
                let d = m.listen.call(on, t);
                self.listen(address, d);
            }
            Some(FromPair::Packet(p)) => self.said(address, p),
            None => {}
        }
    }

    /// The pair itself has said something.
    fn said(&mut self, address: u64, packet: &[u8]) {
        let t = now();
        let said = aap::read(packet);
        let Some(m) = self.mates.get_mut(&address) else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        let Some(c) = &mut m.care else { return };
        c.heard(said.as_ref(), t);
        let Some(s) = said else { return };
        if let Said::Sound(pieces) = &s {
            m.listen.heard(t);
            if let Some(v) = &m.voice {
                v.hear(Hear::Pieces(pieces.iter().map(|q| (q.0, q.1.to_vec())).collect()));
            }
            return;
        }
        p.take(&s, t);
        let first = c.ready && p.reach != Reach::Ready && matches!(s, Said::Set(..) | Said::Levels(_));
        if first {
            crate::log!("pods: {} can be controlled", p.name);
            (p.reach, m.tries) = (Reach::Ready, 0);
        }
        let own = self.cfg.of(address);
        match s {
            Said::Places(_) | Said::Leads(_) => self.worn(address),
            Said::About(a) => {
                crate::log!("pods: this is {} with firmware {}", p.model().name, a.firmware);
                if m.kept.about != a {
                    m.kept.about = a;
                    m.kept.save(address);
                }
            }
            Said::Keys(Some(k)) if m.keys != Some(k) => {
                m.keys = Some(k);
                m.kept.set_keys(&k);
                m.kept.save(address);
            }
            Said::Speaking(step) if p.output && p.on(set::AWARE) == Some(true) => {
                let to = air::volume(None).and_then(|v| m.hush.speaking(step, v, own.hush as f32 / 100.0, t));
                if to.is_some() {
                    air::volume(to);
                }
            }
            Said::Head(h) => {
                let yes = self.nodding.as_mut().filter(|n| n.0 == address).and_then(|n| n.1.held(h, t));
                if let Some(yes) = yes {
                    self.nod(false);
                    self.tell(Reply::Do(vec![Cmd::Assistant(if yes { "nod:yes" } else { "nod:no" }.into())]));
                }
            }
            Said::Pressed(Press::Hold, left) => {
                if own.hold[if left { 0 } else { 1 }] == Hold::Qwen {
                    self.tell(Reply::Do(vec![Cmd::Assistant("listen".into())]));
                } else {
                    let next = after(p.mode(), own.round_for(p.can()));
                    self.order(Order::Mode(address, next));
                }
            }
            _ => {}
        }
        if first {
            self.look_after_microphone();
        }
    }

    /// Say something to a pair.
    fn say(&mut self, address: u64, v: &[Vec<u8>]) {
        let Some(pipe) = self.mates.get(&address).and_then(|m| m.pipe.as_ref()) else { return };
        if !v.iter().all(|p| pipe.write(p)) {
            self.lost(address, Reach::None, "it does not take anything any more");
        }
    }

    // ---- What is wanted ----

    fn want(&mut self, cfg: Airpods, rest: bool) {
        let old = std::mem::replace(&mut self.cfg, cfg);
        self.rest = rest;
        let t = now();
        let all: Vec<u64> = self.mates.keys().copied().collect();
        for a in all {
            let (was, own) = (old.of(a), self.cfg.of(a));
            if was == own {
                continue;
            }
            let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == a) else { continue };
            let Some(m) = self.mates.get_mut(&a) else { continue };
            let ready = p.ready();
            if was.isolate != own.isolate {
                if let Some(v) = &m.voice {
                    v.hear(Hear::Isolate(own.isolate));
                }
            }
            if was.awake != own.awake {
                m.tone = (own.awake && p.link == Link::Connected).then(|| Tone::start(a));
            }
            if was.heart != own.heart && ready && p.able(can::HEART) {
                p.heart = None;
                if let Some(c) = &mut m.care {
                    c.heart(own.heart, t);
                }
            }
            let (before, can) = (was.orders(p.can()), p.can());
            let new: Vec<(u8, [u8; 2])> = own.orders(can).into_iter().filter(|o| !before.contains(o)).collect();
            if ready {
                new.iter().for_each(|o| p.told(o.0, o.1, t));
                let mut v: Vec<Vec<u8>> = new.iter().map(|o| aap::set(o.0, o.1)).collect();
                if was.worn != own.worn {
                    v.push(aap::keep_posted(own.worn));
                }
                // Off is not a mode any more.
                if can & can::ALLOW_OFF != 0 && was.allow_off && !own.allow_off && p.mode() == Some(Mode::Off) {
                    let m = after(None, own.round_for(can));
                    p.told(set::MODE, [m.value(), 0], t);
                    v.push(aap::set(set::MODE, [m.value(), 0]));
                }
                self.say(a, &v);
            }
            self.worn(a);
            if (was.studio, was.full) != (own.studio, own.full) {
                if let Some(m) = self.mates.get_mut(&a) {
                    m.looked = false;
                }
                self.calls(a, true);
            }
        }
        self.look_after_microphone();
    }

    fn order(&mut self, o: Order) {
        let t = now();
        if crate::log::verbose() {
            crate::log!("pods: {o:?}");
        }
        let (a, say) = match o {
            Order::Connect(a) => return self.connect(a, true),
            Order::Disconnect(a) => return self.connect(a, false),
            Order::Install => return self.get(true),
            Order::Remove => return self.get(false),
            Order::Again => {
                if let Some(h) = &self.helper {
                    h.write(&helper::AGAIN);
                } else {
                    aside("helper", || {
                        let _ = setup::start();
                    });
                }
                (self.helper_again, self.helper_tries) = (Some(t + 1.0), 0);
                return;
            }
            Order::TakeOver => {
                let tx = self.tx.clone();
                self.mates.values_mut().filter(|m| m.pipe.is_none()).for_each(|m| (m.again, m.tries) = (Some(t + 2.0), 0));
                return aside("rival", move || {
                    setup::end_rival();
                    let _ = tx.send(News::Order(Order::Look));
                });
            }
            Order::Look => {
                // After a rest, Windows may have stopped listening without a word.
                self.ear = None;
                return self.look_around();
            }
            Order::Nod(on) => return self.nod(on),
            Order::Set(a, which, to) => (a, vec![(which, to)]),
            Order::Mode(a, m) => (a, vec![(set::MODE, [m.value(), 0])]),
            Order::Equalizer(a, e) => {
                if let Some(p) = self.ready(a) {
                    p.equalizer = Some(e);
                    self.say(a, &[aap::equalizer(&e)]);
                }
                return;
            }
            Order::Rename(a, name) => {
                let Some(packet) = aap::rename(&name) else { return };
                if let Some(p) = self.ready(a) {
                    p.name = name.trim().to_string();
                    p.about.name = p.name.clone();
                    let about = p.about.clone();
                    self.say(a, &[packet]);
                    if let Some(m) = self.mates.get_mut(&a) {
                        m.kept.about = about;
                        m.kept.save(a);
                    }
                }
                return;
            }
            Order::HearingAid(a, on) => {
                if let Some(p) = self.ready(a) {
                    let (calls, media) = p.assists().unwrap_or_default();
                    let v = hearing(p, on, calls, media);
                    self.say(a, &v);
                }
                return;
            }
            Order::Assist(a, calls, media) => {
                if let Some(p) = self.ready(a) {
                    let aid = p.hearing_aid() == Some(true);
                    let v = hearing(p, aid, calls, media);
                    self.say(a, &v);
                }
                return;
            }
        };
        if let Some(p) = self.ready(a) {
            say.iter().for_each(|s| p.told(s.0, s.1, t));
            let v: Vec<Vec<u8>> = say.iter().map(|s| aap::set(s.0, s.1)).collect();
            self.say(a, &v);
        }
    }

    /// Watch for an answer with the head, or stop that.
    fn nod(&mut self, on: bool) {
        const PATIENCE: f64 = 60.0;
        if let Some((a, ..)) = self.nodding.take() {
            self.say(a, &[aap::head(false)]);
        }
        let able = |p: &&Pair| p.ready() && p.able(can::H2 | can::BUDS) && p.worn() > 0 && self.cfg.of(p.address).nod;
        if let Some(a) = self.pods.connected().filter(able).map(|p| p.address).filter(|_| on) {
            self.nodding = Some((a, Nod::default(), now() + PATIENCE));
            self.say(a, &[aap::head(true)]);
        }
    }

    fn ready(&mut self, address: u64) -> Option<&mut Pair> {
        self.pods.pairs.iter_mut().find(|p| p.address == address && p.ready())
    }

    // ---- Connecting ----

    fn connect(&mut self, address: u64, on: bool) {
        let t = now();
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        let Some(m) = self.mates.get_mut(&address) else { return };
        p.trouble.clear();
        if on && p.link == Link::Connected && p.output || !on && p.link != Link::Connected {
            return;
        }
        let (until, again) = if on { CONNECT } else { LET_GO };
        m.wish = Some(Wish { on, until: t + until, again: Some(t + again) });
        m.declined = !on;
        if on && p.link == Link::Connected {
            // They are connected, but the sound goes somewhere else.
            (m.settle, m.settled) = (Some(t), 0);
        }
        if on && p.link != Link::Connected {
            p.link = Link::Connecting;
        }
        self.ask(address, on);
    }

    fn ask(&self, address: u64, on: bool) {
        let tx = self.tx.clone();
        aside("connect", move || {
            if let Err(e) = air::connect(address, on) {
                let _ = tx.send(News::Refused(address, e));
            }
        });
    }

    /// It did not work out.
    fn give_up(&mut self, address: u64, why: String) {
        let Some(m) = self.mates.get_mut(&address) else { return };
        let Some(w) = m.wish.take() else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        if w.on && p.link == Link::Connecting {
            (p.link, p.trouble) = (if self.around.is_here(address) { Link::Near } else { Link::Away }, why);
        } else if !w.on && p.link == Link::Connected {
            p.trouble = why;
        }
    }

    /// A pair has been connected for a moment. By now Windows should be done with it.
    fn settled(&mut self, address: u64) {
        let t = now();
        let own = self.cfg.of(address);
        let Some(m) = self.mates.get_mut(&address) else { return };
        let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == address) else { return };
        m.settled += 1;
        p.output = air::is_output(address);
        let wanted = m.wish.as_ref().is_some_and(|w| w.on);
        if wanted && !p.output && m.settled > 1 {
            // Windows does this by itself as a rule, but not if another device was chosen before.
            air::make_output(address);
            p.output = air::is_output(address);
        }
        if p.output && wanted {
            m.wish = None;
        }
        m.settle = (!p.output && m.settled < 12).then_some(t + 1.0);
        if m.settled == 1 {
            if own.awake {
                m.tone = Some(Tone::start(address));
            }
            self.calls(address, false);
        }
    }

    /// See to it that Windows uses a pair for calls only if it should. Without their good microphone it has to,
    /// but that can be gone for just a moment. `now` if the user wants something else from now on.
    fn calls(&mut self, address: u64, now: bool) {
        const PATIENCE: f64 = 20.0;
        let own = self.cfg.of(address);
        let Some(p) = self.pods.pair(address).filter(|p| p.link == Link::Connected) else { return };
        let Some(m) = self.mates.get_mut(&address) else { return };
        let quiet = own.full || own.studio && p.studio;
        let due = m.calls.take().is_some_and(|c| crate::sys::win::now() >= c);
        if m.switching || quiet == m.kept.quiet && (m.looked || !quiet) {
            return;
        }
        if !quiet && !now && !due {
            m.calls = Some(crate::sys::win::now() + PATIENCE);
            return;
        }
        (m.switching, m.looked) = (true, true);
        let (was, tx) = (m.kept.quiet, self.tx.clone());
        aside("calls", move || {
            // To take them away from somebody who speaks would end the sound for good.
            while quiet && air::calling(address) {
                std::thread::sleep(Duration::from_secs(3));
            }
            let now = if !quiet {
                !air::set_hands_free(address, true)
            } else if air::hands_free(address) == Some(true) {
                // How to undo it is written down before it is done.
                let mut k = Kept::load(address);
                k.quiet = true;
                k.save(address);
                air::set_hands_free(address, false) || was
            } else {
                // If it was off before, it is not for us to switch it on again.
                was
            };
            let _ = tx.send(News::Quiet(address, now));
        });
    }

    // ---- The microphone ----

    /// Have the helper show a microphone to Windows for a pair that can send its own in good quality.
    fn look_after_microphone(&mut self) {
        let good = |p: &&Pair| p.ready() && p.able(can::H2) && self.cfg.of(p.address).studio;
        let whose = self.pods.pairs.iter().find(good).map(|p| (p.address, p.name.clone()));
        if self.microphone.as_ref().map(|m| m.whose) == whose.as_ref().map(|w| w.0) {
            return;
        }
        self.microphone_off();
        let Some((whose, name)) = whose else { return };
        self.microphones += 1;
        let (round, tx) = (self.microphones, self.tx.clone());
        self.microphone = Some(Microphone { whose, round, pipe: None });
        talk(helper::MICROPHONE, Some(helper::microphone(Some((whose, &name)))), move |x| tx.send(News::Microphone(round, x)).is_ok());
    }

    fn microphone_off(&mut self) {
        let Some(m) = self.microphone.take() else { return };
        if let Some(p) = m.pipe {
            p.write(&helper::microphone(None));
            p.close();
        }
        let t = now();
        let d = self.mates.get_mut(&m.whose).and_then(|m| m.listen.want(false, t));
        self.listen(m.whose, d);
        if let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == m.whose) {
            (p.studio, p.listens) = (false, false);
        }
        self.calls(m.whose, false);
    }

    fn from_microphone(&mut self, round: u32, x: Talk) {
        let t = now();
        let Some(mic) = self.microphone.as_mut().filter(|m| m.round == round) else {
            if let Talk::Open(p) = x {
                p.close();
            }
            return;
        };
        let whose = mic.whose;
        match x {
            Talk::Open(p) => {
                mic.pipe = Some(p);
                if let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == whose) {
                    p.studio = true;
                }
                self.calls(whose, false);
            }
            Talk::Said(m) => {
                let Some(on) = helper::wanted(&m) else { return };
                let Some(d) = self.mates.get_mut(&whose).map(|m| m.listen.want(on, t)) else { return };
                if let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == whose) {
                    p.listens = on;
                }
                self.listen(whose, d);
            }
            Talk::Over => {
                self.microphone_off();
                // There is another one with the next channel. If this one is fine, somebody else has it for now.
                if let Some(m) = self.mates.get_mut(&whose).filter(|m| m.pipe.is_some()) {
                    m.again = Some(t + 20.0);
                }
            }
        }
    }

    /// Have a pair send its microphone, or stop that.
    fn listen(&mut self, address: u64, d: Option<listen::Do>) {
        let Some(d) = d else { return };
        let to = self.microphone.as_ref().filter(|m| m.whose == address).and_then(|m| m.pipe.clone());
        let isolate = self.cfg.of(address).isolate;
        let Some(m) = self.mates.get_mut(&address) else { return };
        match d {
            listen::Do::Start => {
                if m.voice.is_none() {
                    m.voice = to.zip(setup::folder()).map(|(p, dir)| Voice::start(p, dir, isolate));
                }
                self.say(address, &[aap::LISTEN.to_vec()]);
            }
            listen::Do::Stop => {
                m.voice = None;
                self.say(address, &[aap::LISTEN_NO_MORE.to_vec()]);
            }
        }
    }

    // ---- The helper ----

    /// Look how the helper is doing, as long as it does not say so itself.
    fn helper_state(&mut self) {
        self.helper_again = None;
        if self.setup.is_some() || self.helper.is_some() || self.dialing {
            return;
        }
        let was = std::mem::replace(&mut self.pods.helper, setup::state());
        // What went wrong stays to be read until something else happens.
        if matches!((&was, &self.pods.helper), (Helper::Failed(_), Helper::Missing)) {
            self.pods.helper = was;
        }
        if self.pods.helper != Helper::Starting || self.pods.pairs.is_empty() {
            return;
        }
        self.dialing = true;
        let tx = self.tx.clone();
        talk(helper::STATUS, None, move |x| tx.send(News::Helper(x)).is_ok());
    }

    fn from_helper(&mut self, x: Talk) {
        let t = now();
        match x {
            Talk::Open(p) => (self.helper, self.dialing, self.helper_tries) = (Some(p), false, 0),
            Talk::Over => {
                (self.helper, self.dialing) = (None, false);
                self.helper_tries += 1;
                // It takes a while to start, and may be replaced by another version of itself.
                self.helper_again = Some(t + if self.helper_tries < 40 { 1.5 } else { 60.0 });
                if self.pods.helper == Helper::Ready {
                    self.pods.helper = Helper::Starting;
                }
            }
            Talk::Said(m) => match from_helper(&m) {
                Some(FromHelper::State(s)) => {
                    if s != self.pods.helper {
                        crate::log!("pods: the helper is {s:?}");
                    }
                    self.pods.helper = s;
                    if self.pods.helper == Helper::Ready {
                        let all: Vec<u64> = self.mates.keys().copied().collect();
                        all.into_iter().for_each(|a| self.dial(a));
                    }
                }
                Some(FromHelper::Version(v, _)) => self.pods.version = v,
                Some(FromHelper::Heard { address, random, strength, data }) => {
                    if crate::logic::pods::beacon::is_one(address, random, data) {
                        self.heard(address, strength, data);
                    }
                }
                None => {}
            },
        }
    }

    /// Get the helper, or take it away again.
    fn get(&mut self, on: bool) {
        if self.setup.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.setup = Some(stop.clone());
        self.pods.helper = if on { Helper::Coming(0) } else { Helper::Leaving };
        if !on {
            self.microphone_off();
            self.mates.values_mut().for_each(Mate::hang_up);
            self.pods.pairs.iter_mut().for_each(|p| p.reach = Reach::None);
        }
        let tx = self.tx.clone();
        aside("setup", move || {
            let tell = tx.clone();
            let r = if on {
                setup::get(&stop, &mut |h| {
                    let _ = tell.send(News::Setup(h, false));
                })
            } else {
                setup::remove()
            };
            let _ = tx.send(News::Setup(r.map_or_else(Helper::Failed, |_| Helper::Starting), true));
        });
    }

    // ---- Time ----

    /// Listen to broadcasts whenever they are of use.
    fn settle(&mut self) {
        let quiet = self.rest || !(self.cfg.card || self.pods.pairs.iter().any(|p| self.cfg.of(p.address).join));
        let of_use = |p: &Pair| if p.link == Link::Connected { p.reach != Reach::Ready } else { !quiet };
        let want = self.pods.radio && self.pods.pairs.iter().any(of_use);
        if !want {
            (self.ear, self.ear_again) = (None, None);
        } else if self.ear.is_none() && self.ear_again.is_none() {
            match Ear::new(self.tx.clone()) {
                Ok(e) => self.ear = Some(e),
                Err(e) => {
                    self.ear_tries += 1;
                    self.ear_again = Some(now() + (5 << self.ear_tries.min(5)) as f64);
                    crate::log!("pods: no broadcasts can be heard ({e})");
                }
            }
        }
    }

    /// When there is something to do next.
    fn next(&self) -> Option<f64> {
        let mut all = vec![self.look, self.ear_again, self.helper_again, self.around.next(), self.nodding.as_ref().map(|n| n.2)];
        for (a, m) in &self.mates {
            let w = m.wish.as_ref();
            all.extend([m.settle, m.again, m.wear.next(), m.listen.next(), m.calls, w.map(|w| w.until), w.and_then(|w| w.again)]);
            all.push(m.care.as_ref().and_then(Care::next));
            // While the sound goes somewhere else, its volume is not for us to change.
            all.push(m.hush.next().filter(|_| self.pods.pair(*a).is_some_and(|p| p.output)));
        }
        all.into_iter().flatten().min_by(f64::total_cmp)
    }

    fn due(&mut self) {
        let t = now();
        let is = |x: Option<f64>| x.is_some_and(|x| t >= x);
        if is(self.look) {
            self.look_around();
        }
        if is(self.ear_again) {
            self.ear_again = None;
        }
        if is(self.helper_again) {
            self.helper_state();
        }
        if is(self.nodding.as_ref().map(|n| n.2)) {
            self.nod(false);
        }
        for a in self.around.tick(t) {
            if let Some(p) = self.pods.pairs.iter_mut().find(|p| p.address == a && p.link == Link::Near) {
                p.link = Link::Away;
                (p.left, p.right, p.case, p.whole, p.lid) = (None, None, None, None, false);
                self.card(Card::Gone(a));
            }
        }
        let all: Vec<u64> = self.mates.keys().copied().collect();
        for a in all {
            self.due_for(a, t);
        }
    }

    fn due_for(&mut self, a: u64, t: f64) {
        let is = |x: Option<f64>| x.is_some_and(|x| t >= x);
        let Some(m) = self.mates.get_mut(&a) else { return };
        let Some(p) = self.pods.pairs.iter().find(|p| p.address == a) else { return };
        let settle = is(m.settle);
        let dial = is(m.again);
        let calls = is(m.calls);
        if m.wear.tick(t).is_some() {
            m.paused.clear();
        }
        if p.output && is(m.hush.next()) {
            let to = air::volume(None).and_then(|v| m.hush.tick(v, t));
            if to.is_some() {
                air::volume(to);
            }
        }
        let low = p.link == Link::Connected && m.warn.level(p.lowest());
        let listen = m.listen.tick(t);
        let acts = m.care.as_mut().map(|c| c.tick(p, &self.cfg.of(a), t)).unwrap_or_default();
        let (mut ask, mut late) = (None, false);
        if let Some(w) = &mut m.wish {
            late = t >= w.until;
            if is(w.again) {
                w.again = None;
                ask = Some(w.on);
            }
        }
        if low && self.cfg.card {
            self.card(Card::Low(a));
        }
        self.listen(a, listen);
        let mut say = vec![];
        for x in acts {
            match x {
                Act::Say(p) => say.push(p),
                Act::Close(why) => return self.lost(a, Reach::None, why),
            }
        }
        self.say(a, &say);
        if settle {
            self.settled(a);
        }
        if calls {
            self.calls(a, false);
        }
        if dial {
            self.dial(a);
            self.look_after_microphone();
        }
        if late {
            self.give_up(a, "They did not answer. Open their case or put them in your ears, and try again.".into());
        } else if let Some(on) = ask {
            self.ask(a, on);
        }
    }

    // ---- Telling ----

    fn tell(&self, r: Reply) {
        if self.out.send(r).is_ok() {
            crate::sys::core::wake(self.core);
        }
    }

    fn card(&mut self, c: Card) {
        if self.cfg.card {
            self.cards.push(c);
        }
    }

    fn publish(&mut self) {
        if self.shown.as_ref() != Some(&self.pods) {
            if let Some(b) = &self.board {
                b.write(&self.pods);
            }
            self.tell(Reply::Pods(Box::new(self.pods.clone())));
            self.shown = Some(self.pods.clone());
        }
        // Whoever shows a card has to know what it is about by then.
        for c in std::mem::take(&mut self.cards) {
            self.tell(Reply::Card(c));
        }
    }
}
