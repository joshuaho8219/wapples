//! Ears and a voice for the assistant: what somebody says becomes text, and its answers are spoken.
//!
//! The microphone is open only while the panel says that it is listening. What is heard goes to a model on this
//! computer, and is forgotten after that.

use super::engine::{Engine, Role};
use super::store;
use crate::logic::ears::{self, Ear, Turn, RATE};
use crate::logic::hanzi::Hanzi;
use crate::logic::parts::{EARS, ENGINE, TONGUES, VOICE};
use crate::logic::sounds::{self, From};
use crate::logic::tongues::{self, Tongue, ENGLISH};
use crate::logic::words::Dictionary;
use crate::logic::{prose, wire};
use crate::settings::Assistant;
use crate::sys::core::wake;
use crate::sys::pc::time::language;
use crate::sys::record::{trouble, Mic};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Media::SpeechSynthesis::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

// ---- Listening -------------------------------------------------------------------------------------

/// What to listen for.
#[derive(Debug)]
pub enum Listen {
    /// One thing that somebody says.
    Once,
    /// Whatever they say, piece by piece, until they are done.
    On,
    /// A piece that somebody else has recorded.
    File(String),
    /// Be ready before long.
    Warm,
}

#[derive(Debug, PartialEq)]
pub enum Heard {
    /// Somebody can speak now.
    Open,
    /// It is being written down.
    Writing,
    Text(String),
    /// That was all.
    Done,
    /// Nobody said anything.
    Nothing,
    Failed(String),
}

pub struct Ears {
    to: Sender<Listen>,
    pub heard: Receiver<Heard>,
    /// Forget it, or take what there is.
    stop: Arc<AtomicBool>,
    end: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

/// How long the model for speech stays in memory. It takes a second or two to get it back.
const KEEP: Duration = Duration::from_secs(60);

impl Ears {
    pub fn start(core: isize) -> Ears {
        let ((to, orders), (out, heard)) = (channel(), channel());
        let (stop, end, level) = (Arc::<AtomicBool>::default(), Arc::<AtomicBool>::default(), Arc::<AtomicU32>::default());
        let mut it = Listener { out, core, stop: stop.clone(), end: end.clone(), level: level.clone(), engine: None };
        let run = move || {
            let mut used = Instant::now();
            loop {
                match orders.recv_timeout(Duration::from_secs(if it.engine.is_some() { 10 } else { 3600 })) {
                    Ok(l) => {
                        if let Err(e) = it.hear(l) {
                            crate::log!("listening: {e}");
                            it.engine = None;
                            it.tell(Heard::Failed(e));
                        }
                        used = Instant::now();
                    }
                    Err(RecvTimeoutError::Timeout) if used.elapsed() > KEEP => it.engine = None,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        };
        let _ = std::thread::Builder::new().name("wapples-ears".into()).spawn(run);
        Ears { to, heard, stop, end, level }
    }

    pub fn listen(&self, l: Listen) {
        self.stop.store(false, Release);
        self.end.store(false, Release);
        let _ = self.to.send(l);
    }

    /// Forget what was heard.
    pub fn stop(&self) {
        self.stop.store(true, Release);
    }

    /// They say that they are done, so there is no need to wait for a pause.
    pub fn end(&self) {
        self.end.store(true, Release);
    }

    /// How loud it is right now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the microphone hears, piece by piece, from a thread that does nothing else. It is open until nobody wants
/// to hear any more of that.
fn microphone() -> Receiver<std::result::Result<Vec<i16>, String>> {
    let (to, from) = channel();
    let run = move || {
        let words = |e: &Error| {
            let (a, b) = trouble(e).words("microphone");
            format!("{a}. {b}")
        };
        let mut mic = match Mic::open(RATE) {
            Ok(m) => m,
            Err(e) => return drop(to.send(Err(words(&e)))),
        };
        let mut next = Ok(vec![]);
        while to.send(next).is_ok() {
            std::thread::sleep(Duration::from_millis(30));
            let mut s = vec![];
            next = mic.read(&mut s).map(|_| s).map_err(|e| words(&e));
        }
    };
    let _ = std::thread::Builder::new().name("wapples-mic".into()).spawn(run);
    from
}

struct Listener {
    out: Sender<Heard>,
    core: isize,
    stop: Arc<AtomicBool>,
    end: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    engine: Option<Engine>,
}

impl Listener {
    fn tell(&self, h: Heard) {
        let _ = self.out.send(h);
        wake(self.core);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Acquire)
    }

    /// Have the model on its way, without waiting for it.
    fn warm(&mut self) -> std::result::Result<(), String> {
        if self.engine.as_mut().is_some_and(|e| e.ready().is_err()) {
            self.engine = None;
        }
        if self.engine.is_none() {
            if !store::has(&ENGINE) || !store::has(&EARS) {
                return Err("What it takes to understand speech has not been downloaded yet".into());
            }
            self.engine = Some(Engine::start(Role::Listen, &EARS, None).map_err(|e| format!("The engine did not start: {e}"))?);
        }
        Ok(())
    }

    fn hear(&mut self, l: Listen) -> std::result::Result<(), String> {
        self.warm()?;
        match l {
            Listen::Warm => Ok(()),
            Listen::File(f) => {
                let sound = std::fs::read(&f).ok().and_then(|b| ears::heard(&b));
                let _ = std::fs::remove_file(&f);
                let (sound, _) = sound.filter(|s| s.1 == RATE).ok_or("Nothing was recorded")?;
                self.write(&sound)?;
                self.tell(Heard::Done);
                Ok(())
            }
            Listen::Once | Listen::On => self.listen(matches!(l, Listen::On)),
        }
    }

    /// Listen to the microphone. `on` is for going on after a pause.
    fn listen(&mut self, on: bool) -> std::result::Result<(), String> {
        let mic = microphone();
        // The first thing it says is that it is open.
        mic.recv().unwrap_or(Err(String::new()))?;
        self.tell(Heard::Open);
        // Somebody who dictates pauses to think, and somebody who asks is done soon.
        let (pause, wait) = if on { (0.8, 3600.0) } else { (1.0, 7.0) };
        let (mut ear, mut sound, mut any) = (Ear::new(RATE, pause, wait), vec![], false);
        let (begun, mut since) = (Instant::now(), Instant::now());
        let r = loop {
            let from = sound.len();
            match mic.recv_timeout(Duration::from_millis(200)) {
                Ok(Ok(s)) => sound.extend(s),
                Ok(Err(e)) => break Err(e),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Err("The microphone does not answer any more".into()),
            }
            let t = ear.add(&sound[from..]);
            self.level.store(ear.level.to_bits(), Relaxed);
            if self.stopped() {
                break Ok(None);
            }
            let end = self.end.load(Acquire);
            // Nobody speaks for so long without a pause, except for a radio.
            let long = sound.len() > RATE as usize * if on { 25 } else { 60 };
            match t {
                Turn::Done | Turn::Speaking if end || long || t == Turn::Done => {
                    let piece = sound[((ear.from() * RATE as f32) as usize).min(sound.len())..].to_vec();
                    if !on {
                        drop(mic);
                        break Ok(Some(piece));
                    }
                    // What is said meanwhile is not lost: somebody else is at the microphone.
                    any = true;
                    self.write(&piece)?;
                    sound.clear();
                    ear = Ear::new(RATE, pause, wait);
                    if end {
                        break Ok(None);
                    }
                }
                Turn::Nobody => break Ok(None),
                _ if end => break Ok(None),
                _ => {}
            }
            if on && ear.is_quiet() && sound.len() > RATE as usize * 4 {
                // What was before somebody speaks is of no use.
                let keep = RATE as usize;
                sound.drain(..sound.len() - keep);
                ear = Ear::new(RATE, pause, wait);
            }
            if !ear.is_quiet() {
                since = Instant::now();
            }
            // They have forgotten about it.
            if on && (since.elapsed() > Duration::from_secs(30) || begun.elapsed() > Duration::from_secs(1800)) {
                break Ok(None);
            }
        };
        self.level.store(0, Relaxed);
        match r? {
            Some(piece) => {
                self.tell(Heard::Writing);
                self.write(&piece)?;
                self.tell(Heard::Done);
            }
            None if any => self.tell(Heard::Done),
            None => self.tell(Heard::Nothing),
        }
        Ok(())
    }

    /// Have it written down.
    fn write(&mut self, sound: &[i16]) -> std::result::Result<(), String> {
        let e = self.engine.as_mut().ok_or("There is nothing to understand speech with")?;
        if let Some(t) = written(e, sound, &self.stop)? {
            self.tell(Heard::Text(t));
        }
        Ok(())
    }
}

/// What is said in a piece of sound. Nothing if there are no words in it, or nobody wants to know any more.
fn written(e: &mut Engine, sound: &[i16], stop: &AtomicBool) -> std::result::Result<Option<String>, String> {
    let t = Instant::now();
    e.wait(stop)?;
    let (kind, body) = wire::form(&[("response_format", "json")], ("file", "speech.wav", &ears::wav(sound, RATE)));
    let mut got = vec![];
    let n = e.send("/v1/audio/transcriptions", &kind, &body, &|| stop.load(Acquire), &mut |b| got.extend_from_slice(b));
    if stop.load(Acquire) {
        return Ok(None);
    }
    let text = match n {
        Ok(200) => serde_json::from_slice::<serde_json::Value>(&got).ok().and_then(|v| Some(v.get("text")?.as_str()?.trim().to_string())),
        Ok(n) => return Err(format!("The engine answered with {n}")),
        Err(e) => return Err(format!("The engine does not answer: {e}")),
    };
    crate::log!("{:.1} s of speech took {:.1} s", sound.len() as f32 / RATE as f32, t.elapsed().as_secs_f32());
    Ok(text.filter(|t| !t.is_empty()))
}

/// Everything that is said in a recording, which has `RATE` numbers a second. `tell` hears how much of it is done.
pub fn transcribe(sound: &[i16], stop: &AtomicBool, tell: &dyn Fn(f32)) -> std::result::Result<String, String> {
    if !store::has(&ENGINE) || !store::has(&EARS) {
        return Err("What it takes to understand speech has not been downloaded yet".into());
    }
    let mut e = Engine::start(Role::Listen, &EARS, None).map_err(|e| format!("The engine did not start: {e}"))?;
    let mut all = vec![];
    for r in ears::cut(sound, RATE) {
        let end = r.end;
        all.extend(written(&mut e, &sound[r], stop)?);
        if stop.load(Acquire) {
            return Err(String::new());
        }
        tell(end as f32 / sound.len().max(1) as f32);
    }
    Ok(all.join(" "))
}

// ---- Speaking --------------------------------------------------------------------------------------

/// One after the other, by their places: going through them in the other way ends the program where Windows
/// has nothing but the name of this.
fn installed() -> Vec<VoiceInformation> {
    let Ok(all) = SpeechSynthesizer::AllVoices() else { return vec![] };
    (0..all.Size().unwrap_or(0)).filter_map(|i| all.GetAt(i).ok()).collect()
}

/// One of Windows' voices: what Windows calls it, its name, its language, and whether it is a woman's.
pub struct Theirs {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub woman: bool,
}

/// Those that there are, and the language of the one that Windows itself uses.
pub fn voices() -> (Vec<Theirs>, String) {
    let text = |v: &VoiceInformation| {
        Some(Theirs { id: v.Id().ok()?.to_string(), name: v.DisplayName().ok()?.to_string(), lang: spoken(v), woman: woman(v) })
    };
    (installed().iter().filter_map(text).collect(), home())
}

fn woman(v: &VoiceInformation) -> bool {
    v.Gender().is_ok_and(|g| g == VoiceGender::Female)
}

fn spoken(v: &VoiceInformation) -> String {
    v.Language().map(|l| l.to_string()).unwrap_or_default()
}

fn home() -> String {
    SpeechSynthesizer::DefaultVoice().map(|v| spoken(&v)).unwrap_or_default()
}

/// How the choice of a voice is kept in the settings: this and its name for one of those that run here, and the next two
/// for that of espeak-ng, which sounds like a woman or like a man. Everything else is what Windows calls one of its own.
pub const NATURAL: &str = "natural:";
pub const PLAIN: &str = "plain";
pub const PLAIN_MAN: &str = "plain man";

/// Somebody who can speak.
enum Who {
    /// What the engine calls one of the natural voices, and the language that it is at home in.
    Natural(&'static str, &'static str),
    Theirs(VoiceInformation),
    /// The plain one, like a man or like a woman.
    Plain(bool),
}

/// Whether everything is there for a natural voice whose sounds come from this.
pub fn natural_speaks(from: From) -> bool {
    store::has(&VOICE) && store::has(&ENGINE) && (from == From::Engine || store::has(&TONGUES))
}

/// Something to say, and the language that it is in if that is known.
type Words = (String, Option<Tongue>);

pub struct Voice {
    to: Sender<Words>,
    /// Be quiet. Whatever was to be said before that is not said any more.
    hush: Arc<AtomicU32>,
    left: Arc<AtomicU32>,
}

impl Voice {
    /// `how` says who is to speak what.
    pub fn start(core: isize, how: &Assistant) -> Voice {
        let (to, todo) = channel::<Words>();
        let (hush, left) = (Arc::<AtomicU32>::default(), Arc::<AtomicU32>::default());
        let (theirs, count, how) = (hush.clone(), left.clone(), how.clone());
        let run = move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let mut mouth = Mouth::new(how);
            // One sentence is being made while the one before it is heard.
            let (ready, next) = std::sync::mpsc::sync_channel::<(u32, Option<Vec<u8>>)>(1);
            let (hush, left) = (theirs.clone(), count.clone());
            let play = std::thread::spawn(move || {
                while let Ok((when, sound)) = next.recv() {
                    if let Some(s) = sound.filter(|_| hush.load(Acquire) == when) {
                        if crate::log::verbose() {
                            let long = ears::heard(&s).map_or(0.0, |(s, rate)| s.len() as f32 / rate.max(1) as f32);
                            crate::log!("says something that takes {long:.1} s");
                        }
                        if let Err(e) = play(&s, &|| hush.load(Acquire) == when) {
                            crate::log!("speaking: {e}");
                        }
                    }
                    left.fetch_sub(1, AcqRel);
                    wake(core);
                }
            });
            loop {
                let (t, tongue) = match todo.recv_timeout(Duration::from_secs(60)) {
                    Ok(t) => t,
                    Err(RecvTimeoutError::Timeout) => {
                        (mouth.engine, mouth.hanzi, mouth.words) = (None, None, None);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if t.is_empty() {
                    mouth.warm();
                    continue;
                }
                let when = theirs.load(Acquire);
                let sound = mouth.make(&t, tongue).inspect_err(|e| crate::log!("speaking: {e}")).ok();
                if ready.send((when, sound)).is_err() {
                    break;
                }
            }
            drop(ready);
            let _ = play.join();
        };
        let _ = std::thread::Builder::new().name("wapples-voice".into()).spawn(run);
        Voice { to, hush, left }
    }

    /// There will be something to say soon. It can take seconds until the first word is ready, which is shorter while
    /// somebody else still speaks or thinks.
    pub fn warm(&self) {
        let _ = self.to.send((String::new(), None));
    }

    /// Say a sentence, after whatever is being said.
    pub fn say(&self, t: &str, tongue: Option<Tongue>) {
        let t = prose::spoken(t);
        // Of a part, it is harder to tell which language it is in.
        let tongue = tongues::of(&t).or(tongue);
        for part in prose::breaths(&t) {
            self.left.fetch_add(1, AcqRel);
            let _ = self.to.send((part.to_string(), tongue));
        }
    }

    pub fn stop(&self) {
        self.hush.fetch_add(1, AcqRel);
    }

    pub fn speaking(&self) -> bool {
        self.left.load(Acquire) > 0
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Makes sound of sentences.
pub struct Mouth {
    how: Assistant,
    all: std::cell::OnceCell<Vec<VoiceInformation>>,
    /// One of Windows' voices, and what Windows calls it.
    synth: Option<(SpeechSynthesizer, String)>,
    engine: Option<Engine>,
    /// Which one of the natural voices has spoken last.
    voice: &'static str,
    /// How Chinese and Japanese are read, from when that has been needed.
    hanzi: Option<Hanzi>,
    words: Option<Dictionary>,
}

impl Mouth {
    pub fn new(how: Assistant) -> Mouth {
        Mouth { how, all: Default::default(), synth: None, engine: None, voice: "", hanzi: None, words: None }
    }

    /// Windows' voices, from when one of them has been needed.
    fn all(&self) -> &[VoiceInformation] {
        self.all.get_or_init(installed)
    }

    /// Who reads a language: whoever has been chosen for it, or else a woman, and of several the one that sounds best.
    fn reader(&self, tongue: Tongue) -> Option<Who> {
        let code = tongues::code(tongue);
        let called = |id: &str| self.all().iter().find(|v| v.Id().is_ok_and(|i| i.to_string() == id)).cloned();
        let man = |v: Option<&String>| v.is_some_and(|v| v == PLAIN_MAN);
        let chosen = self.how.voices.get(code);
        let own = chosen.and_then(|v| match v.as_str() {
            PLAIN | PLAIN_MAN => store::has(&TONGUES).then_some(Who::Plain(man(chosen))),
            v => match v.strip_prefix(NATURAL) {
                Some(id) => sounds::voice(code, id).filter(|v| natural_speaks(v.1)).map(|v| Who::Natural(v.0, code)),
                None => called(v).map(Who::Theirs),
            },
        });
        // A single one of Windows' voices could be chosen before there was one for each language.
        let old = Some(self.how.voice.as_str()).filter(|v| !matches!(*v, "" | "natural"));
        let before = || called(old?).filter(|v| tongues::rank(tongue, &spoken(v), true, "").is_some()).map(Who::Theirs);
        let natural = || sounds::speaks(tongue).filter(|v| natural_speaks(v.1)).map(|v| Who::Natural(v.0, code));
        let theirs = || {
            let home = home();
            let ranked = self.all().iter().filter_map(|v| Some((tongues::rank(tongue, &spoken(v), woman(v), &home)?, v)));
            ranked.min_by_key(|v| v.0).map(|v| Who::Theirs(v.1.clone()))
        };
        let plain = || store::has(&TONGUES).then(|| Who::Plain(man(self.how.voices.get(""))));
        own.or_else(before).or_else(natural).or_else(theirs).or_else(plain)
    }

    /// The language that is most likely if a text does not tell.
    fn usual(&self) -> Tongue {
        self.how.only().and_then(tongues::by_code).or_else(|| tongues::by_code(&language())).unwrap_or(ENGLISH)
    }

    /// Have everything there that it takes to speak.
    fn warm(&mut self) {
        match self.reader(self.usual()) {
            Some(Who::Natural(..)) => {
                if self.engine.as_mut().is_none_or(|e| e.ready().is_err()) {
                    self.engine = Engine::start(Role::Speak, &VOICE, None).ok();
                }
            }
            // Windows loads its voices when the first of them has to say something.
            Some(Who::Theirs(v)) if self.synth.is_none() => {
                let _ = self.theirs("a", &v);
            }
            _ => {}
        }
    }

    /// A sentence as sound. `tongue` is the language that it should be in, if that is known.
    pub fn make(&mut self, t: &str, tongue: Option<Tongue>) -> std::result::Result<Vec<u8>, String> {
        let only = self.how.only().and_then(tongues::by_code);
        let mut why = String::new();
        if let Some((one, who)) = only.and_then(|l| Some((l, self.reader(l)?))) {
            // All of it in one voice, whatever language it is in.
            match self.alone(t, one, &who) {
                Ok(s) => return Ok(s),
                // Any voice is better than none.
                Err(e) => {
                    crate::log!("one voice for everything: {e}");
                    why = e;
                }
            }
        }
        let parts = tongues::parts(t, only.or(tongue));
        self.joined(parts.len(), |me, i| me.part(&parts[i].0, parts[i].1.unwrap_or_else(|| me.usual()))).map_err(|e| {
            if why.is_empty() {
                e
            } else {
                why
            }
        })
    }

    /// Several parts as one sound. If some of them fail, the others are heard at least.
    fn joined(
        &mut self,
        n: usize,
        mut make: impl FnMut(&mut Mouth, usize) -> std::result::Result<Vec<u8>, String>,
    ) -> std::result::Result<Vec<u8>, String> {
        let (mut all, mut rate, mut why) = (vec![], 0, String::from("there is nothing to say"));
        for i in 0..n {
            match make(self, i) {
                Ok(s) if n == 1 => return Ok(s),
                Ok(s) => {
                    if let Some((s, r)) = ears::heard(&s) {
                        rate = if rate == 0 { r } else { rate };
                        all.extend(ears::paced(&s, r, rate));
                    }
                }
                Err(e) => why = e,
            }
        }
        if all.is_empty() {
            return Err(why);
        }
        Ok(ears::wav(&all, rate))
    }

    /// A text by a single voice, which is at home in `one`. Words of other languages get its accent, but not its rules.
    fn alone(&mut self, t: &str, one: Tongue, who: &Who) -> std::result::Result<Vec<u8>, String> {
        // A name among other letters says nothing about its language, but is no Chinese.
        let known = |l: Option<Tongue>| l.unwrap_or(if tongues::ours(one) { one } else { ENGLISH });
        match who {
            Who::Natural(voice, home) => {
                let parts: Vec<_> = tongues::parts(t, Some(one)).into_iter().map(|(t, l)| (t, known(l))).collect();
                self.natural(&parts, voice, home)
            }
            Who::Plain(man) => {
                let parts = tongues::parts(t, Some(one));
                let (pace, man) = (self.how.pace, *man);
                self.joined(parts.len(), |_, i| plain(tongues::code(known(parts[i].1)), &parts[i].0, pace, man))
            }
            // These take letters, and read them in their own way. Those that they do not have they would leave out.
            Who::Theirs(v) => {
                let parts = tongues::all_in(t, one);
                self.joined(parts.len(), |me, i| match parts[i].1 {
                    Some(l) if l != one => me.part(&parts[i].0, l),
                    _ => me.theirs(&parts[i].0, v).map_err(|e| e.to_string()),
                })
            }
        }
    }

    /// A text that is in one language, by whoever reads that one.
    fn part(&mut self, t: &str, tongue: Tongue) -> std::result::Result<Vec<u8>, String> {
        let Some(who) = self.reader(tongue) else {
            return Err(format!("nobody speaks this language: {}", tongue[0]));
        };
        let why = match &who {
            Who::Natural(voice, home) => self.natural(&[(t.to_string(), tongue)], voice, home),
            Who::Theirs(v) => self.theirs(t, v).map_err(|e| e.to_string()),
            Who::Plain(man) => plain(tongues::code(tongue), t, self.how.pace, *man),
        };
        let Err(why) = why else { return why };
        crate::log!("speaking {}: {why}", tongue[0]);
        // Somebody else may do better. Letters that it knows, any voice can read.
        let other = self.all().iter().find(|v| tongues::rank(tongue, &spoken(v), true, "").is_some()).cloned();
        let any = || tongues::script(t).is_none().then(|| SpeechSynthesizer::DefaultVoice().ok()).flatten();
        match other.or_else(any).filter(|_| !matches!(who, Who::Theirs(_))) {
            Some(v) => self.theirs(t, &v).map_err(|_| why),
            None if matches!(who, Who::Plain(_)) => Err(why),
            None => plain(tongues::code(tongue), t, self.how.pace, false).map_err(|_| why),
        }
    }

    /// How a text in some language sounds, in the signs that the natural voices have learned.
    fn sounds(&mut self, t: &str, tongue: Tongue) -> std::result::Result<String, String> {
        let dir = store::place(&TONGUES);
        let foreign = |w: &str| espeak("en-us", &[w.to_string()]).ok().and_then(|s| s.into_iter().next()).unwrap_or_default();
        match sounds::speaks(tongue).map(|s| s.1) {
            Some(From::Pinyin) => {
                if self.hanzi.is_none() {
                    let read = |f: &str| std::fs::read_to_string(dir.join(f)).map_err(|e| e.to_string());
                    self.hanzi = Hanzi::new(&read("signs.json")?, &read("phrases.json")?, read("words.txt")?, &read("names.txt")?);
                }
                Ok(self.hanzi.as_ref().ok_or("its dictionary is broken")?.sounds(t, &foreign))
            }
            Some(From::Kana) => {
                if self.words.is_none() {
                    self.words = Dictionary::open(&dir);
                }
                Ok(sounds::japanese(t, self.words.as_ref().ok_or("its dictionary is broken")?, &foreign))
            }
            // Its own engine knows English, but takes either letters or sounds and not both.
            Some(_) => sounds::with_pauses(t, |w| espeak(sounds::plain_name(tongues::code(tongue)), w)),
            None => sounds::with_pauses(t, |w| {
                let said = espeak(sounds::plain_name(tongues::code(tongue)), w)?;
                Ok::<_, String>(said.iter().map(|s| sounds::with_accent(s)).collect())
            }),
        }
    }

    /// Parts of a text in one of the voices that run here, each in the sounds of its language. English is all that the
    /// engine can read by itself. Of everything else, it wants to know the sounds.
    fn natural(&mut self, parts: &[(String, Tongue)], voice: &'static str, home: &str) -> std::result::Result<Vec<u8>, String> {
        let begun = Instant::now();
        let letters =
            home == "en" && parts.iter().all(|p| tongues::code(p.1) == "en" || !store::has(&TONGUES) && tongues::script(&p.0).is_none());
        let input = if letters {
            prose::in_words(&parts.iter().map(|p| p.0.as_str()).collect::<String>())
        } else {
            let mut all = vec![];
            for (t, l) in parts {
                all.push(self.sounds(t, l)?);
            }
            all.retain(|s| !s.trim().is_empty());
            all.join(" ")
        };
        if !input.chars().any(char::is_alphabetic) {
            return Err("there is nothing to say".into());
        }
        if crate::log::verbose() && std::mem::replace(&mut self.voice, voice) != voice {
            crate::log!("speaks with the natural voice {voice}: {input:?} after {} ms", begun.elapsed().as_millis());
        }
        if self.engine.as_mut().is_none_or(|e| e.ready().is_err()) {
            self.engine = Some(Engine::start(Role::Speak, &VOICE, None).map_err(|e| e.to_string())?);
        }
        let Some(e) = &mut self.engine else { return Err("no engine".into()) };
        e.wait(&AtomicBool::new(false))?;
        let body = serde_json::json!({
            "input": input, "voice": voice, "response_format": "wav", "speed": self.how.pace, "raw_prompt": !letters
        });
        let mut got = vec![];
        match e.ask("/v1/audio/speech", Some(&body.to_string()), &|| false, &mut |b| got.extend_from_slice(b)) {
            Ok(200) => Ok(got),
            Ok(n) => Err(format!("the engine answered with {n}")),
            Err(e) => Err(e.to_string()),
        }
    }

    /// With one of the voices that come with Windows.
    fn theirs(&mut self, t: &str, v: &VoiceInformation) -> Result<Vec<u8>> {
        let name = v.Id()?.to_string();
        if self.synth.as_ref().is_none_or(|s| s.1 != name) {
            let s = SpeechSynthesizer::new()?;
            s.SetVoice(v)?;
            if let Ok(o) = s.Options() {
                let _ = o.SetSpeakingRate((self.how.pace as f64).clamp(0.5, 3.0));
            }
            if crate::log::verbose() {
                crate::log!("speaks with {}, {}", v.DisplayName().unwrap_or_default(), v.Language().unwrap_or_default());
            }
            self.synth = Some((s, name));
        }
        let Some((s, _)) = &self.synth else { return Err(E_FAIL.into()) };
        let stream = s.SynthesizeTextToStreamAsync(&HSTRING::from(t))?.join()?;
        let size = stream.Size()? as u32;
        let r = windows::Storage::Streams::DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        r.LoadAsync(size)?.join()?;
        let mut v = vec![0u8; size as usize];
        r.ReadBytes(&mut v)?;
        Ok(v)
    }
}

/// Have the program espeak-ng work on some text. Returns what it writes.
fn espeak_ng(lang: &str, more: &[&str], text: &str) -> std::result::Result<Vec<u8>, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let home = store::place(&TONGUES).join("espeak");
    let mut c = Command::new(home.join("espeak-ng.exe"));
    c.current_dir(&home).arg("--path").arg(&home).args(["-b", "1", "-v", lang, "--stdin"]).args(more);
    // It needs Microsoft's runtime too, which is where the engine is.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(store::place(&ENGINE)).chain(std::env::split_paths(&path));
    c.env("PATH", std::env::join_paths(paths).unwrap_or(path.clone()));
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    let mut run = c.spawn().map_err(|e| format!("it did not start: {e}"))?;
    let input = run.stdin.take();
    let text = text.to_string();
    // It may begin to write before it has read everything.
    let feed = std::thread::spawn(move || input.map(|mut i| i.write_all(text.as_bytes())));
    let out = run.wait_with_output().map_err(|e| e.to_string())?;
    let _ = feed.join();
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(out.status.to_string())
    }
}

/// How each of some lines sounds in a language.
fn espeak(lang: &str, lines: &[String]) -> std::result::Result<Vec<String>, String> {
    let text: String = lines.iter().map(|l| l.replace(['\r', '\n'], " ") + "\n").collect();
    let out = espeak_ng(lang, &["-q", "--ipa", "--tie=^", "-l", "9999"], &text)?;
    let said: Vec<String> = String::from_utf8_lossy(&out).lines().map(sounds::from_espeak).filter(|l| !l.is_empty()).collect();
    if said.len() == lines.len() {
        return Ok(said);
    }
    if lines.len() > 1 {
        // It has found a pause where there should be none. One by one, they cannot get mixed up.
        return lines.iter().map(|l| Ok(espeak(lang, std::slice::from_ref(l))?.join(" "))).collect();
    }
    Ok(vec![said.join(" ")])
}

/// A text as sound, in the plain voice that espeak-ng has for more than a hundred languages.
fn plain(lang: &str, t: &str, pace: f32, man: bool) -> std::result::Result<Vec<u8>, String> {
    if !store::has(&TONGUES) {
        return Err("it is not here".into());
    }
    // So many words a minute.
    let speed = ((150.0 * pace) as u32).clamp(80, 400).to_string();
    let name = sounds::plain_name(lang);
    let say = |v: &str, pitch: &str| {
        let sound = espeak_ng(v, &["-s", &speed, "-p", pitch, "--stdout"], t).ok()?;
        ears::heard(&sound).is_some_and(|s| !s.0.is_empty()).then_some(sound)
    };
    // By itself, it sounds like a man. Of its women, speech recognition understands this one best. She is a little shrill.
    let woman = || if man { None } else { say(&format!("{name}+anika"), "25") };
    let sound = woman().or_else(|| say(name, "50")).ok_or("it said nothing")?;
    if crate::log::verbose() {
        crate::log!("speaks with espeak-ng, {lang}, like a {}", if man { "man" } else { "woman" });
    }
    Ok(sound)
}

/// A short, soft sound: somebody is listening now.
pub fn chime() {
    const LONG: usize = RATE as usize * 22 / 100;
    let wave = (0..LONG).map(|i| {
        let t = i as f32 / RATE as f32;
        // Two notes, one a fifth above the other.
        let hz = if i < LONG / 2 { 587.3 } else { 880.0 };
        let part = (i % (LONG / 2)) as f32 / (LONG / 2) as f32;
        let loud = (part * 12.0).min(1.0) * (1.0 - part).powf(1.5);
        ((t * hz * std::f32::consts::TAU).sin() * loud * 5200.0) as i16
    });
    let file = ears::wav(&wave.collect::<Vec<_>>(), RATE);
    let _ = std::thread::Builder::new().name("wapples-chime".into()).spawn(move || play(&file, &|| true));
}

/// Play a sound for as long as it is wanted.
fn play(file: &[u8], wanted: &dyn Fn() -> bool) -> std::result::Result<(), String> {
    let (sound, rate) = ears::heard(file).ok_or("there is no sound in it")?;
    if std::env::var_os("WAPPLES_MUTE").is_some() || sound.is_empty() {
        // For tests, where nobody listens and there is nothing to play it with.
        std::thread::sleep(Duration::from_millis(50));
        return Ok(());
    }
    unsafe {
        let bell = CreateEventW(None, false, false, None).map_err(|e| e.message())?;
        let f = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut out = HWAVEOUT::default();
        if waveOutOpen(Some(&mut out), WAVE_MAPPER, &f, Some(bell.0 as usize), None, CALLBACK_EVENT) != 0 {
            let _ = CloseHandle(bell);
            return Err("there is nothing to play it with".into());
        }
        let mut h = WAVEHDR { lpData: PSTR(sound.as_ptr() as *mut u8), dwBufferLength: sound.len() as u32 * 2, ..Default::default() };
        let size = size_of::<WAVEHDR>() as u32;
        waveOutPrepareHeader(out, &mut h, size);
        waveOutWrite(out, &mut h, size);
        let most = Instant::now() + Duration::from_secs(sound.len() as u64 / rate.max(1) as u64 + 5);
        while (&raw const h.dwFlags).read_unaligned() & WHDR_DONE == 0 && Instant::now() < most {
            if !wanted() {
                break;
            }
            WaitForSingleObject(bell, 40);
        }
        waveOutReset(out);
        waveOutUnprepareHeader(out, &mut h, size);
        waveOutClose(out);
        let _ = CloseHandle(bell);
    }
    Ok(())
}
