//! Ears and a voice for the assistant: what somebody says becomes text, and its answers are spoken.
//!
//! The microphone is open only while the panel says that it is listening. What is heard goes to a model on this
//! computer, and is forgotten after that.

use super::engine::{Engine, Role};
use super::store;
use crate::logic::ears::{self, Ear, Turn, RATE};
use crate::logic::parts::{EARS, ENGINE, VOICE};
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
    let n = e.send("/v1/audio/transcriptions", &kind, &body, stop, &mut |b| got.extend_from_slice(b));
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

pub struct Voice {
    to: Sender<String>,
    /// Be quiet. Whatever was to be said before that is not said any more.
    hush: Arc<AtomicU32>,
    left: Arc<AtomicU32>,
}

impl Voice {
    /// `chosen` is a voice by what Windows calls it, "natural" for the one that runs here, or nothing.
    pub fn start(core: isize, chosen: &str, pace: f32) -> Voice {
        let (to, todo) = channel::<String>();
        let (hush, left) = (Arc::<AtomicU32>::default(), Arc::<AtomicU32>::default());
        let (theirs, count, chosen) = (hush.clone(), left.clone(), chosen.to_string());
        let run = move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let mut mouth = Mouth { chosen, pace, synth: None, engine: None, hush: theirs };
            // One sentence is being made while the one before it is heard.
            let (ready, next) = std::sync::mpsc::sync_channel::<(u32, Option<Vec<u8>>)>(1);
            let (hush, left) = (mouth.hush.clone(), count.clone());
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
                let t = match todo.recv_timeout(Duration::from_secs(60)) {
                    Ok(t) => t,
                    Err(RecvTimeoutError::Timeout) => {
                        mouth.engine = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if t.is_empty() {
                    mouth.warm();
                    continue;
                }
                let when = mouth.hush.load(Acquire);
                let sound = mouth.make(&t).inspect_err(|e| crate::log!("speaking: {e}")).ok();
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
        let _ = self.to.send(String::new());
    }

    /// Say a sentence, after whatever is being said.
    pub fn say(&self, t: &str) {
        let t = prose::spoken(t);
        if !t.trim().is_empty() {
            self.left.fetch_add(1, AcqRel);
            let _ = self.to.send(t);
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

struct Mouth {
    chosen: String,
    pace: f32,
    synth: Option<(SpeechSynthesizer, String)>,
    engine: Option<Engine>,
    hush: Arc<AtomicU32>,
}

impl Mouth {
    /// Have everything there that it takes to speak.
    fn warm(&mut self) {
        if self.chosen == "natural" && store::has(&VOICE) && store::has(&ENGINE) {
            if self.engine.as_mut().is_none_or(|e| e.ready().is_err()) {
                self.engine = Engine::start(Role::Speak, &VOICE, None).ok();
            }
        } else if self.synth.is_none() {
            // Windows loads its voices when the first of them has to say something.
            let _ = self.ordinary("a", None);
        }
    }

    /// A sentence as sound.
    fn make(&mut self, t: &str) -> std::result::Result<Vec<u8>, String> {
        let letters = prose::script(t);
        // The natural one only speaks English.
        if self.chosen == "natural" && letters.is_none() && store::has(&VOICE) && store::has(&ENGINE) {
            return self.natural(t);
        }
        self.ordinary(t, letters).map_err(|e| e.to_string())
    }

    fn natural(&mut self, t: &str) -> std::result::Result<Vec<u8>, String> {
        if self.engine.as_mut().is_none_or(|e| e.ready().is_err()) {
            self.engine = Some(Engine::start(Role::Speak, &VOICE, None).map_err(|e| e.to_string())?);
        }
        let Some(e) = &mut self.engine else { return Err("no engine".into()) };
        let never = AtomicBool::new(false);
        e.wait(&never)?;
        let body = serde_json::json!({"input": t, "response_format": "wav", "speed": self.pace}).to_string();
        let mut got = vec![];
        match e.ask("/v1/audio/speech", Some(&body), &never, &mut |b| got.extend_from_slice(b)) {
            Ok(200) => Ok(got),
            Ok(n) => Err(format!("the engine answered with {n}")),
            Err(e) => Err(e.to_string()),
        }
    }

    /// With one of the voices that come with Windows, which knows the letters that this is written in.
    fn ordinary(&mut self, t: &str, letters: Option<&[&str]>) -> Result<Vec<u8>> {
        let knows = |lang: &str| letters.is_none_or(|l| l.iter().any(|l| lang.to_lowercase().starts_with(l)));
        if self.synth.as_ref().is_none_or(|s| !knows(&s.1)) {
            let fits = |v: &VoiceInformation| v.Language().is_ok_and(|l| knows(&l.to_string()));
            let chosen = installed().into_iter().find(|v| v.Id().is_ok_and(|i| i.to_string() == self.chosen));
            let mine = chosen.or_else(|| SpeechSynthesizer::DefaultVoice().ok()).filter(fits);
            let v = mine.or_else(|| installed().into_iter().find(fits));
            let Some(v) = v else { return Err(Error::new(E_FAIL, "Windows has no voice for this language")) };
            let s = SpeechSynthesizer::new()?;
            s.SetVoice(&v)?;
            if let Ok(o) = s.Options() {
                let _ = o.SetSpeakingRate((self.pace as f64).clamp(0.5, 3.0));
            }
            self.synth = Some((s, v.Language()?.to_string()));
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
fn play(file: &[u8], wanted: &dyn Fn() -> bool) -> Result<()> {
    let Some((sound, rate)) = ears::heard(file) else { return Err(Error::new(E_FAIL, "no sound in it")) };
    if std::env::var_os("WAPPLES_MUTE").is_some() || sound.is_empty() {
        // For tests, where nobody listens and there is nothing to play it with.
        std::thread::sleep(Duration::from_millis(50));
        return Ok(());
    }
    unsafe {
        let bell = CreateEventW(None, false, false, None)?;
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
            return Err(Error::new(E_FAIL, "there is nothing to play it with"));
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
