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
use crate::sys::core::wake;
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

/// Voices that there are: what Windows calls each, its name, and its language.
pub fn voices() -> Vec<(String, String, String)> {
    let text = |v: &VoiceInformation| Some((v.Id().ok()?.to_string(), v.DisplayName().ok()?.to_string(), v.Language().ok()?.to_string()));
    installed().iter().filter_map(text).collect()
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
    /// `chosen` is a voice by what Windows calls it, "natural" for the one that runs here, or nothing.
    pub fn start(core: isize, chosen: &str, pace: f32) -> Voice {
        let (to, todo) = channel::<Words>();
        let (hush, left) = (Arc::<AtomicU32>::default(), Arc::<AtomicU32>::default());
        let (theirs, count, chosen) = (hush.clone(), left.clone(), chosen.to_string());
        let run = move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let mut mouth = Mouth::new(&chosen, pace);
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
    chosen: String,
    pace: f32,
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
    pub fn new(chosen: &str, pace: f32) -> Mouth {
        Mouth { chosen: chosen.into(), pace, synth: None, engine: None, voice: "", hanzi: None, words: None }
    }

    /// The natural voice for a language, if it speaks that one and everything for it is there.
    fn own(&self, tongue: Option<Tongue>) -> Option<(&'static str, From)> {
        let own = sounds::speaks(tongue.unwrap_or(ENGLISH)).filter(|_| self.chosen == "natural")?;
        (store::has(&VOICE) && store::has(&ENGINE) && (own.1 == From::Engine || store::has(&TONGUES))).then_some(own)
    }

    /// Have everything there that it takes to speak.
    fn warm(&mut self) {
        if self.own(None).is_some() {
            if self.engine.as_mut().is_none_or(|e| e.ready().is_err()) {
                self.engine = Engine::start(Role::Speak, &VOICE, None).ok();
            }
        } else if self.synth.is_none() {
            // Windows loads its voices when the first of them has to say something.
            let _ = self.ordinary("a", None);
        }
    }

    /// A sentence as sound. `tongue` is the language that it should be in, if that is known.
    pub fn make(&mut self, t: &str, tongue: Option<Tongue>) -> std::result::Result<Vec<u8>, String> {
        let parts = tongues::parts(t, tongue);
        let (mut all, mut rate, mut why) = (vec![], 0, String::new());
        for (part, tongue) in &parts {
            match self.part(part, *tongue) {
                Ok(s) if parts.len() == 1 => return Ok(s),
                Ok(s) => {
                    if let Some((s, r)) = ears::heard(&s) {
                        rate = if rate == 0 { r } else { rate };
                        all.extend(ears::paced(&s, r, rate));
                    }
                }
                // Somebody hears the rest at least.
                Err(e) => why = e,
            }
        }
        if all.is_empty() {
            return Err(why);
        }
        Ok(ears::wav(&all, rate))
    }

    fn part(&mut self, t: &str, tongue: Option<Tongue>) -> std::result::Result<Vec<u8>, String> {
        if let Some((voice, from)) = self.own(tongue) {
            match self.natural(t, voice, from) {
                Ok(s) => return Ok(s),
                // Windows' voices may do better.
                Err(e) => crate::log!("the natural voice {voice}: {e}"),
            }
        }
        let why = match self.ordinary(t, tongue) {
            Ok(s) => return Ok(s),
            Err(e) => e,
        };
        // Windows has no voice for it either. A plain one is better than none, or than one that stumbles over it.
        let Some(l) = tongue else { return Err(why) };
        plain(l[0], t, self.pace).or_else(|e| {
            crate::log!("espeak-ng does not speak {}: {e}", l[0]);
            // Letters that it knows, any voice can read.
            if tongues::script(t).is_none() {
                self.ordinary(t, None)
            } else {
                Err(why)
            }
        })
    }

    /// With the voice that runs here. English is all that it can read by itself. Of everything else, it wants to know
    /// the sounds.
    fn natural(&mut self, t: &str, voice: &'static str, from: From) -> std::result::Result<Vec<u8>, String> {
        let begun = Instant::now();
        let dir = store::place(&TONGUES);
        let foreign = |w: &str| espeak("en-us", &[w.to_string()]).ok().and_then(|s| s.into_iter().next()).unwrap_or_default();
        let input = match from {
            From::Engine => prose::in_words(t),
            From::Espeak(l) => sounds::with_pauses(t, |w| espeak(l, w))?,
            From::Pinyin => {
                if self.hanzi.is_none() {
                    let read = |f: &str| std::fs::read_to_string(dir.join(f)).map_err(|e| e.to_string());
                    self.hanzi = Hanzi::new(&read("signs.json")?, &read("phrases.json")?, read("words.txt")?, &read("names.txt")?);
                }
                self.hanzi.as_ref().ok_or("its dictionary is broken")?.sounds(t, &foreign)
            }
            From::Kana => {
                if self.words.is_none() {
                    self.words = Dictionary::open(&dir);
                }
                sounds::japanese(t, self.words.as_ref().ok_or("its dictionary is broken")?, &foreign)
            }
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
        let raw = from != From::Engine;
        let body = serde_json::json!({
            "input": input, "voice": voice, "response_format": "wav", "speed": self.pace, "raw_prompt": raw
        });
        let mut got = vec![];
        match e.ask("/v1/audio/speech", Some(&body.to_string()), &|| false, &mut |b| got.extend_from_slice(b)) {
            Ok(200) => Ok(got),
            Ok(n) => Err(format!("the engine answered with {n}")),
            Err(e) => Err(e.to_string()),
        }
    }

    /// With one of the voices that come with Windows, for this language if it is known.
    fn ordinary(&mut self, t: &str, tongue: Option<Tongue>) -> std::result::Result<Vec<u8>, String> {
        let all = installed();
        let speaks = |v: &VoiceInformation, l: &str| v.Language().is_ok_and(|n| n.to_string().to_lowercase().starts_with(l));
        let chosen = all.iter().find(|v| v.Id().is_ok_and(|i| i.to_string() == self.chosen)).cloned();
        let mine = chosen.or_else(|| SpeechSynthesizer::DefaultVoice().ok()).or_else(|| all.first().cloned());
        let v = match tongue {
            Some(l) => mine
                .clone()
                .filter(|v| l.iter().any(|l| speaks(v, l)))
                // Those that come first fit best.
                .or_else(|| l.iter().find_map(|l| all.iter().find(|v| speaks(v, l)).cloned())),
            None => mine,
        };
        let v = v.ok_or("Windows has no voice for this language")?;
        self.with(t, &v, tongue).map_err(|e| e.to_string())
    }

    fn with(&mut self, t: &str, v: &VoiceInformation, tongue: Option<Tongue>) -> Result<Vec<u8>> {
        let name = v.Id()?.to_string();
        if self.synth.as_ref().is_none_or(|s| s.1 != name) {
            let s = SpeechSynthesizer::new()?;
            s.SetVoice(v)?;
            if let Ok(o) = s.Options() {
                let _ = o.SetSpeakingRate((self.pace as f64).clamp(0.5, 3.0));
            }
            if crate::log::verbose() {
                let words = (v.DisplayName().unwrap_or_default(), v.Language().unwrap_or_default());
                crate::log!("speaks with {}, {}, for {tongue:?}", words.0, words.1);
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
fn plain(lang: &str, t: &str, pace: f32) -> std::result::Result<Vec<u8>, String> {
    if !store::has(&TONGUES) {
        return Err("it is not here".into());
    }
    // So many words a minute.
    let speed = ((150.0 * pace) as u32).clamp(80, 400).to_string();
    let sound = espeak_ng(lang, &["-s", &speed, "--stdout"], t)?;
    if crate::log::verbose() {
        crate::log!("speaks with espeak-ng, {lang}");
    }
    if ears::heard(&sound).is_some_and(|s| !s.0.is_empty()) {
        Ok(sound)
    } else {
        Err("it said nothing".into())
    }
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
