//! Listens for "Hey Qwen", in a process of its own that does nothing else, and only if the user has switched
//! that on.
//!
//! A tiny model does that, which knows nothing but these two words. Nothing is kept but the last two seconds of
//! sound, in memory. What is said after the name goes into a file for the panel, which has it written down by
//! the larger model for speech, and deletes it.

use super::store;
use crate::logic::ears::{wav, Ear, Turn, RATE};
use crate::logic::parts::WAKE;
use crate::sys::record::Mic;
use crate::sys::win::now;
use std::ffi::{c_char, c_void, CString};
use std::ptr::null;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;

// ---- The spotter, as its own header describes it ---------------------------------------------------

#[repr(C)]
struct Features {
    rate: i32,
    dims: i32,
}

#[repr(C)]
struct Model {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    paraformer: [*const c_char; 2],
    zipformer: *const c_char,
    tokens: *const c_char,
    threads: i32,
    provider: *const c_char,
    debug: i32,
    kind: *const c_char,
    unit: *const c_char,
    vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_size: i32,
    nemo: *const c_char,
    tone: *const c_char,
    kaldi: *const c_char,
}

#[repr(C)]
struct Config {
    features: Features,
    model: Model,
    paths: i32,
    blanks: i32,
    score: f32,
    threshold: f32,
    words_file: *const c_char,
    words: *const c_char,
    words_size: i32,
}

#[repr(C)]
struct Found {
    word: *const c_char,
}

type Ptr = *const c_void;

/// The functions of its library that are needed here.
struct Calls {
    destroy: unsafe extern "C" fn(Ptr),
    stream: unsafe extern "C" fn(Ptr) -> Ptr,
    end_stream: unsafe extern "C" fn(Ptr),
    add: unsafe extern "C" fn(Ptr, i32, *const f32, i32),
    ready: unsafe extern "C" fn(Ptr, Ptr) -> i32,
    decode: unsafe extern "C" fn(Ptr, Ptr),
    reset: unsafe extern "C" fn(Ptr, Ptr),
    result: unsafe extern "C" fn(Ptr, Ptr) -> *const Found,
    end_result: unsafe extern "C" fn(*const Found),
}

pub struct Spotter {
    c: Calls,
    it: Ptr,
    stream: Ptr,
}

/// How the name sounds.
const WORDS: &str = "HH EY1 K W EH1 N @hey_qwen";

impl Spotter {
    pub fn open() -> std::result::Result<Spotter, String> {
        if !store::has(&WAKE) {
            return Err("it has not been downloaded yet".into());
        }
        let dir = store::place(&WAKE);
        let text = |s: &str| CString::new(s).unwrap_or_default();
        let file = |n: &str| text(&dir.join(n).to_string_lossy());
        let (encoder, decoder, joiner, tokens) = (file("encoder.onnx"), file("decoder.onnx"), file("joiner.onnx"), file("tokens.txt"));
        let (cpu, words, empty) = (text("cpu"), text(WORDS), text(""));
        unsafe {
            // With its own folder first: Windows has a library of the same name as one that this needs.
            let path = HSTRING::from(dir.join("sherpa-onnx-c-api.dll").as_os_str());
            let lib = LoadLibraryExW(&path, None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|e| e.message())?;
            macro_rules! find {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(lib, s!($n)).ok_or(concat!("there is no ", $n))?)
                };
            }
            let create: unsafe extern "C" fn(*const Config) -> Ptr = find!("SherpaOnnxCreateKeywordSpotter");
            let c = Calls {
                destroy: find!("SherpaOnnxDestroyKeywordSpotter"),
                stream: find!("SherpaOnnxCreateKeywordStream"),
                end_stream: find!("SherpaOnnxDestroyOnlineStream"),
                add: find!("SherpaOnnxOnlineStreamAcceptWaveform"),
                ready: find!("SherpaOnnxIsKeywordStreamReady"),
                decode: find!("SherpaOnnxDecodeKeywordStream"),
                reset: find!("SherpaOnnxResetKeywordStream"),
                result: find!("SherpaOnnxGetKeywordResult"),
                end_result: find!("SherpaOnnxDestroyKeywordResult"),
            };
            let none = empty.as_ptr();
            let config = Config {
                features: Features { rate: RATE as i32, dims: 80 },
                model: Model {
                    encoder: encoder.as_ptr(),
                    decoder: decoder.as_ptr(),
                    joiner: joiner.as_ptr(),
                    paraformer: [none; 2],
                    zipformer: none,
                    tokens: tokens.as_ptr(),
                    threads: 1,
                    provider: cpu.as_ptr(),
                    debug: 0,
                    kind: none,
                    unit: none,
                    vocab: none,
                    tokens_buf: null(),
                    tokens_size: 0,
                    nemo: none,
                    tone: none,
                    kaldi: none,
                },
                paths: 4,
                blanks: 1,
                score: 1.0,
                threshold: 0.25,
                words_file: none,
                words: words.as_ptr(),
                words_size: words.as_bytes().len() as i32,
            };
            let it = create(&config);
            if it.is_null() {
                return Err("the model for it does not open".into());
            }
            let stream = (c.stream)(it);
            Ok(Spotter { c, it, stream })
        }
    }

    /// Take in more sound. Returns whether the name was in it.
    pub fn add(&mut self, s: &[i16]) -> bool {
        let v: Vec<f32> = s.iter().map(|v| *v as f32 / 32768.0).collect();
        let mut heard = false;
        unsafe {
            (self.c.add)(self.stream, RATE as i32, v.as_ptr(), v.len() as i32);
            while (self.c.ready)(self.it, self.stream) != 0 {
                (self.c.decode)(self.it, self.stream);
                let r = (self.c.result)(self.it, self.stream);
                if !r.is_null() {
                    let w = (*r).word;
                    if !w.is_null() && *w != 0 {
                        heard = true;
                        (self.c.reset)(self.it, self.stream);
                    }
                    (self.c.end_result)(r);
                }
            }
        }
        heard
    }
}

impl Drop for Spotter {
    fn drop(&mut self) {
        unsafe {
            (self.c.end_stream)(self.stream);
            (self.c.destroy)(self.it);
        }
    }
}

// ---- The process -----------------------------------------------------------------------------------

/// How much sound from before the name was understood goes along with what comes after it.
const BEFORE: usize = RATE as usize * 2;

/// Listen until the process with this number has ended.
pub fn main(parent: u32) -> i32 {
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        // One pair of ears is enough.
        let alone = CreateMutexW(None, true, w!("Local\\Wapples.Ear"));
        if alone.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            return 0;
        }
        let home = OpenProcess(PROCESS_SYNCHRONIZE, false, parent).ok();
        let over = || home.is_none_or(|h| WaitForSingleObject(h, 0) == WAIT_OBJECT_0);
        let mut spotter = match Spotter::open() {
            Ok(s) => s,
            Err(e) => {
                crate::log!("\u{201c}Hey Qwen\u{201d}: {e}");
                return 1;
            }
        };
        crate::log!("listening for \u{201c}Hey Qwen\u{201d}");
        while !over() {
            // Without a microphone there may be one later.
            let Ok(mut mic) = Mic::open(RATE) else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            let (mut last, mut s) = (Vec::<i16>::new(), vec![]);
            while !over() {
                std::thread::sleep(Duration::from_millis(80));
                s.clear();
                if mic.read(&mut s).is_err() {
                    break;
                }
                last.extend(&s);
                let extra = last.len().saturating_sub(BEFORE);
                last.drain(..extra);
                if spotter.add(&s) {
                    crate::log!("called by name");
                    crate::apps::show("qwen", "woken");
                    follow(&mut mic, std::mem::take(&mut last), &over);
                    // Its own voice and whatever else is going on now is not for it.
                    let _ = mic.read(&mut s);
                }
            }
        }
        0
    }
}

/// Hear the rest of what they say, and hand it over.
fn follow(mic: &mut Mic, mut sound: Vec<i16>, over: &dyn Fn() -> bool) {
    let (mut ear, begun, mut rang) = (Ear::new(RATE, 1.0, 5.0), now(), None);
    let t = loop {
        std::thread::sleep(Duration::from_millis(40));
        let from = sound.len();
        if mic.read(&mut sound).is_err() || over() {
            break Turn::Nobody;
        }
        // Many say what they want in the same breath. Whoever waits is told that they can go on, as they may not
        // be looking.
        if rang.is_none() && ear.is_quiet() && now() - begun > 0.8 {
            super::voice::chime();
            rang = Some(now());
        }
        // The microphone hears that as well.
        if rang.is_some_and(|t| now() - t < 0.45) {
            sound.truncate(from);
            continue;
        }
        match ear.add(&sound[from..]) {
            t @ (Turn::Done | Turn::Nobody) => break t,
            _ if now() - begun > 45.0 => break Turn::Done,
            _ => {}
        }
    };
    let file = crate::settings::cache_dir().join(format!("heard-{}.wav", std::process::id()));
    let what = match t {
        Turn::Done if std::fs::write(&file, wav(&sound, RATE)).is_ok() => format!("heard:{}", file.to_string_lossy()),
        // Only the name, and then nothing.
        _ => "heard:".to_string(),
    };
    crate::apps::show("qwen", &what);
}
