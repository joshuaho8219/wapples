//! Takes in sound and pictures, and writes them to files that everything can play.
//!
//! The machines that run the tests have neither a microphone nor a camera. There, WAPPLES_MIC=tone
//! stands for the one, and WAPPLES_CAMERA with the path of a film for the other.

use super::core::wake;
use super::win::now;
use crate::gfx::photo::{self, Format};
use crate::logic::pixels::Pixels;
use crate::logic::waves::{best_mode, wav_head, Meter};
use std::ffi::c_void as Any;
use std::io::{Seek, Write};
use std::path::Path;
use std::ptr::{null_mut, slice_from_raw_parts};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

crate::late! { "mfplat.dll"
    fn MFStartup(version: u32, flags: u32) -> HRESULT = E_NOTIMPL;
    fn MFCreateAttributes(a: *mut Option<IMFAttributes>, n: u32) -> HRESULT = E_NOTIMPL;
    fn MFCreateMediaType(t: *mut Option<IMFMediaType>) -> HRESULT = E_NOTIMPL;
    fn MFCreateSample(s: *mut Option<IMFSample>) -> HRESULT = E_NOTIMPL;
    fn MFCreateMemoryBuffer(n: u32, b: *mut Option<IMFMediaBuffer>) -> HRESULT = E_NOTIMPL;
}
crate::late! { "mfreadwrite.dll"
    fn MFCreateSinkWriterFromURL(url: PCWSTR, s: *mut Any, a: *mut Any, w: *mut Option<IMFSinkWriter>) -> HRESULT = E_NOTIMPL;
    fn MFCreateSourceReaderFromURL(url: PCWSTR, a: *mut Any, r: *mut Option<IMFSourceReader>) -> HRESULT = E_NOTIMPL;
    fn MFCreateSourceReaderFromMediaSource(s: *mut Any, a: *mut Any, r: *mut Option<IMFSourceReader>) -> HRESULT = E_NOTIMPL;
}
crate::late! { "mf.dll"
    fn MFEnumDeviceSources(a: *mut Any, v: *mut *mut Option<IMFActivate>, n: *mut u32) -> HRESULT = E_NOTIMPL;
}

const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const PICTURES: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// What sound is written with: one channel, which is all that speech needs.
const RATE: u32 = 48_000;
/// Times are counted in these.
const SECOND: i64 = 10_000_000;

fn missing() -> Error {
    Error::from(E_FAIL)
}

fn start() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, 0).ok()
    }
}

unsafe fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut a = None;
    MFCreateAttributes(&mut a, n).ok()?;
    a.ok_or_else(missing)
}

unsafe fn media_type(major: &GUID, sub: &GUID) -> Result<IMFMediaType> {
    let mut t = None;
    MFCreateMediaType(&mut t).ok()?;
    let t = t.ok_or_else(missing)?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
    t.SetGUID(&MF_MT_SUBTYPE, sub)?;
    Ok(t)
}

unsafe fn sample(data: &[u8], at: i64, long: i64) -> Result<IMFSample> {
    let (mut b, mut s, mut p) = (None, None, null_mut());
    MFCreateMemoryBuffer(data.len() as u32, &mut b).ok()?;
    let b = b.ok_or_else(missing)?;
    b.Lock(&mut p, None, None)?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    b.Unlock()?;
    b.SetCurrentLength(data.len() as u32)?;
    MFCreateSample(&mut s).ok()?;
    let s = s.ok_or_else(missing)?;
    s.AddBuffer(&b)?;
    s.SetSampleTime(at)?;
    s.SetSampleDuration(long)?;
    Ok(s)
}

/// Two numbers in one, as Media Foundation keeps sizes and ratios.
const fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}
const fn halves(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

// ---- Writing -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Shape {
    w: u32,
    h: u32,
    /// Pictures in so many seconds.
    fps: (u32, u32),
}

/// A film or a piece of sound that is being written.
struct Writer {
    w: IMFSinkWriter,
    sound: Option<u32>,
    film: Option<u32>,
    /// How much sound there has been.
    heard: i64,
}

impl Writer {
    unsafe fn new(path: &str, sound: bool, film: Option<Shape>) -> Result<Writer> {
        let (url, mut w) = (HSTRING::from(path), None);
        MFCreateSinkWriterFromURL(PCWSTR(url.as_ptr()), null_mut(), null_mut(), &mut w).ok()?;
        let w = w.ok_or_else(missing)?;
        let (mut s, mut f) = (None, None);
        if let Some(q) = film {
            let both = |t: &IMFMediaType| -> Result<()> {
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(q.w, q.h))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(q.fps.0, q.fps.1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            };
            let out = media_type(&MFMediaType_Video, &MFVideoFormat_H264)?;
            both(&out)?;
            // About eight megabits a second for full HD.
            out.SetUINT32(&MF_MT_AVG_BITRATE, (q.w * q.h * 4).max(1_000_000))?;
            let i = w.AddStream(&out)?;
            let from = media_type(&MFMediaType_Video, &MFVideoFormat_RGB32)?;
            both(&from)?;
            from.SetUINT32(&MF_MT_DEFAULT_STRIDE, q.w * 4)?;
            w.SetInputMediaType(i, &from, None)?;
            f = Some(i);
        }
        if sound {
            let kind = |sub: &GUID, each: u32| -> Result<IMFMediaType> {
                let t = media_type(&MFMediaType_Audio, sub)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
                t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, each)?;
                Ok(t)
            };
            let i = w.AddStream(&kind(&MFAudioFormat_AAC, 16_000)?)?;
            let from = kind(&MFAudioFormat_PCM, RATE * 2)?;
            from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
            w.SetInputMediaType(i, &from, None)?;
            s = Some(i);
        }
        w.BeginWriting()?;
        Ok(Writer { w, sound: s, film: f, heard: 0 })
    }

    unsafe fn hear(&mut self, s: &[i16]) -> Result<()> {
        let Some(i) = self.sound.filter(|_| !s.is_empty()) else { return Ok(()) };
        let at = |n: i64| n * SECOND / RATE as i64;
        let (from, to) = (at(self.heard), at(self.heard + s.len() as i64));
        self.heard += s.len() as i64;
        let bytes = std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 2);
        self.w.WriteSample(i, &sample(bytes, from, to - from)?)
    }

    unsafe fn see(&mut self, px: &Pixels, at: i64, long: i64) -> Result<()> {
        let Some(i) = self.film else { return Ok(()) };
        self.w.WriteSample(i, &sample(&px.data, at, long)?)
    }
}

// ---- The microphone ----------------------------------------------------------------------------

pub enum Mic {
    Real(IAudioClient, IAudioCaptureClient),
    /// For computers without one, to test with: a sound, or whatever is in a file, and then silence.
    Tone {
        from: f64,
        given: usize,
        rate: u32,
    },
    File {
        from: f64,
        given: usize,
        rate: u32,
        sound: Vec<i16>,
    },
}

impl Mic {
    /// Open the microphone, and have Windows make so many numbers a second of what it gives.
    pub fn open(rate: u32) -> Result<Mic> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        match std::env::var("WAPPLES_MIC").ok().filter(|v| !v.is_empty()) {
            Some(v) if v == "tone" => Ok(Mic::Tone { from: now(), given: 0, rate }),
            Some(file) => {
                let (sound, its) = std::fs::read(file).ok().and_then(|b| crate::logic::ears::heard(&b)).ok_or_else(missing)?;
                let n = sound.len() as u64 * rate as u64 / its.max(1) as u64;
                let sound = (0..n).map(|i| sound[(i * its as u64 / rate as u64) as usize]).collect();
                Ok(Mic::File { from: now(), given: 0, rate, sound })
            }
            None => unsafe { Mic::real(rate) },
        }
    }

    unsafe fn real(rate: u32) -> Result<Mic> {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = all.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let f = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // Whatever the microphone gives, Windows makes this out of it.
        let how = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, how, SECOND / 2, 0, &f, None)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        Ok(Mic::Real(c, cap))
    }

    /// Everything since the last time.
    pub fn read(&mut self, out: &mut Vec<i16>) -> Result<()> {
        let so_far = |from: f64, rate: u32| ((now() - from) * rate as f64) as usize;
        match self {
            Mic::Real(_, cap) => unsafe {
                while cap.GetNextPacketSize()? > 0 {
                    let (mut p, mut n, mut flags) = (null_mut(), 0, 0);
                    cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                        out.resize(out.len() + n as usize, 0);
                    } else {
                        out.extend(std::slice::from_raw_parts(p as *const i16, n as usize));
                    }
                    cap.ReleaseBuffer(n)?;
                }
            },
            Mic::Tone { from, given, rate } => {
                let to = so_far(*from, *rate);
                out.extend((*given..to).map(|i| {
                    let t = i as f64 / *rate as f64;
                    ((t * 440.0 * std::f64::consts::TAU).sin() * (t * 2.0).sin().abs() * 20_000.0) as i16
                }));
                *given = to;
            }
            Mic::File { from, given, rate, sound } => {
                let to = so_far(*from, *rate);
                out.extend((*given..to).map(|i| sound.get(i).copied().unwrap_or(0)));
                *given = to;
            }
        }
        Ok(())
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        if let Mic::Real(c, _) = self {
            let _ = unsafe { c.Stop() };
        }
    }
}

// ---- Recording sound ---------------------------------------------------------------------------

pub enum Heard {
    Loud(f32),
    /// All of it is in this file.
    Done(String),
    Failed(Trouble),
}

/// Why it does not work, as far as that helps.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// There is no such device.
    Nothing,
    /// Windows does not let programs use it.
    Denied,
    /// Another program has it.
    Busy,
    /// This Windows cannot do it at all.
    Unable,
    Other(String),
}

impl Trouble {
    /// What to tell the user about it: in short, and what to do.
    pub fn words(&self, device: &str) -> (String, String) {
        let (a, b) = match self {
            Trouble::Nothing => (format!("No {device} was found"), "Connect one, or switch it on, and try again."),
            Trouble::Denied => {
                (format!("Windows does not let apps use the {device}"), "Allow it under Privacy & Security, also for desktop apps.")
            }
            Trouble::Busy => (format!("Another app is using the {device}"), "Close it there, and try again."),
            Trouble::Unable => ("This edition of Windows cannot record".into(), "The Media Feature Pack adds what it needs."),
            Trouble::Other(e) => (format!("The {device} does not work"), e.as_str()),
        };
        (a, b.into())
    }
}

/// Wait for a thread that is about to end, but not for ever: a device may never answer.
fn finish(w: Option<JoinHandle<()>>, seconds: usize) {
    let Some(w) = w else { return };
    for _ in 0..seconds * 50 {
        if w.is_finished() {
            let _ = w.join();
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    crate::log!("a device does not answer any more");
}

pub fn trouble(e: &Error) -> Trouble {
    match e.code() {
        E_ACCESSDENIED => Trouble::Denied,
        E_NOTIMPL => Trouble::Unable,
        c if c == HRESULT::from_win32(ERROR_NOT_FOUND.0) || c == MF_E_NO_CAPTURE_DEVICES_AVAILABLE => Trouble::Nothing,
        AUDCLNT_E_DEVICE_IN_USE | MF_E_HW_MFT_FAILED_START_STREAMING | MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED => Trouble::Busy,
        c => Trouble::Other(Some(e.message().trim().to_string()).filter(|m| !m.is_empty()).unwrap_or(format!("{c:?}"))),
    }
}

enum Order {
    Rest(bool),
    End,
}

pub struct Recording {
    orders: Sender<Order>,
    pub rx: Receiver<Heard>,
    work: Option<JoinHandle<()>>,
}

impl Recording {
    pub fn start(path: &str, window: isize) -> Recording {
        let (orders, todo) = channel();
        let (tx, rx) = channel();
        let path = path.to_string();
        let work = std::thread::spawn(move || {
            let tell = |h| {
                let _ = tx.send(h);
                wake(window);
            };
            match start().and_then(|_| unsafe { listen(&path, &todo, &tell) }) {
                Ok(p) => tell(Heard::Done(p)),
                Err(e) => {
                    crate::log!("recording sound: {e}");
                    let _ = std::fs::remove_file(&path);
                    tell(Heard::Failed(trouble(&e)));
                }
            }
        });
        Recording { orders, rx, work: Some(work) }
    }

    pub fn rest(&self, on: bool) {
        let _ = self.orders.send(Order::Rest(on));
    }

    /// Come to an end. `Heard::Done` says when all of it is in the file.
    pub fn end(&self) {
        let _ = self.orders.send(Order::End);
    }

    /// The same, and wait for it, because there may be no later.
    pub fn end_now(&mut self) {
        self.end();
        // The encoder may not even be ready yet.
        finish(self.work.take(), 12);
    }
}

/// Where recorded sound goes. Without the encoder, which some editions of Windows lack, it is kept as it is.
enum Tape {
    Small(Writer),
    Plain(std::fs::File, u32),
}

impl Tape {
    unsafe fn new(path: &mut String) -> Result<Tape> {
        match Writer::new(path, true, None) {
            Ok(w) => Ok(Tape::Small(w)),
            Err(e) => {
                crate::log!("no encoder for sound: {e}");
                let _ = std::fs::remove_file(&*path);
                *path = format!("{}.wav", path.trim_end_matches(".m4a"));
                let mut f = std::fs::File::create(&*path)?;
                f.write_all(&wav_head(RATE, 0))?;
                Ok(Tape::Plain(f, 0))
            }
        }
    }

    unsafe fn hear(&mut self, s: &[i16]) -> Result<()> {
        match self {
            Tape::Small(w) => w.hear(s),
            Tape::Plain(f, n) => {
                *n += s.len() as u32 * 2;
                Ok(f.write_all(std::slice::from_raw_parts(s.as_ptr() as *const u8, s.len() * 2))?)
            }
        }
    }

    unsafe fn end(self) -> Result<()> {
        match self {
            Tape::Small(w) => w.w.Finalize(),
            Tape::Plain(mut f, n) => {
                f.rewind()?;
                Ok(f.write_all(&wav_head(RATE, n))?)
            }
        }
    }
}

/// Something of Media Foundation's on its way to another thread, which it does not mind.
struct Sent<T>(T);
unsafe impl<T> Send for Sent<T> {}

/// Have something made on a thread of its own. The first time, it can take Windows seconds to get its
/// encoders ready, and nobody who has begun to speak waits for that.
fn meanwhile<T: 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Receiver<Result<Sent<T>>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(start().and_then(|_| f()).map(Sent));
    });
    rx
}

unsafe fn listen(path: &str, orders: &Receiver<Order>, tell: &impl Fn(Heard)) -> Result<String> {
    let mut mic = Mic::open(RATE)?;
    let mut file = path.to_string();
    let making = meanwhile(move || Tape::new(&mut file).map(|t| (t, file)));
    let mut tape: Option<(Tape, String)> = None;
    // What is heard until there is something to put it on.
    let mut early: Vec<i16> = vec![];
    let begin = |t: Result<Sent<(Tape, String)>>, early: &mut Vec<i16>| -> Result<(Tape, String)> {
        let (mut t, p) = t?.0;
        for s in early.chunks(RATE as usize) {
            t.hear(s)?;
        }
        early.clear();
        Ok((t, p))
    };
    let mut meter = Meter::new(RATE, 1);
    let (mut rest, mut on, mut s) = (false, true, vec![]);
    while on {
        let order = orders.recv_timeout(Duration::from_millis(40));
        s.clear();
        if let Err(e) = mic.read(&mut s) {
            // It was pulled out. What there is until now is kept.
            crate::log!("microphone: {e}");
            on = false;
        }
        if !rest {
            meter.add(&s, |v| tell(Heard::Loud(v)));
            match &mut tape {
                Some(t) => t.0.hear(&s)?,
                None => early.extend(&s),
            }
        }
        match order {
            Ok(Order::Rest(r)) => rest = r,
            Ok(Order::End) | Err(RecvTimeoutError::Disconnected) => on = false,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if tape.is_none() {
            if let Ok(t) = making.try_recv() {
                tape = Some(begin(t, &mut early)?);
            }
        }
    }
    let (t, p) = match tape {
        Some(t) => t,
        None => begin(making.recv().map_err(|_| missing())?, &mut early)?,
    };
    t.end().map(|_| p)
}

// ---- What is in a file -------------------------------------------------------------------------

unsafe fn buffer<T>(s: &IMFSample, f: impl FnOnce(&[u8]) -> T) -> Result<T> {
    let b = s.ConvertToContiguousBuffer()?;
    let (mut p, mut n) = (null_mut(), 0);
    b.Lock(&mut p, None, Some(&mut n))?;
    let v = f(&*slice_from_raw_parts(p, n as usize));
    b.Unlock()?;
    Ok(v)
}

/// How loud a file is from moment to moment, and how many seconds it lasts.
pub fn waves(path: &str, go_on: impl Fn() -> bool) -> Result<(Vec<f32>, f64)> {
    let (mut out, mut n, mut m) = (vec![], 0usize, None::<Meter>);
    let (rate, channels) = through(path, None, go_on, |v, rate, channels| {
        n += v.len();
        m.get_or_insert_with(|| Meter::new(rate, channels)).add(v, |v| out.push(v));
    })?;
    Ok((out, n as f64 / (rate * channels).max(1) as f64))
}

/// The sound in a file as one channel, with so many numbers a second.
pub fn sound(path: &str, rate: u32, go_on: impl Fn() -> bool) -> Result<Vec<i16>> {
    let mut out = vec![];
    through(path, Some(rate), go_on, |v, _, channels| {
        let c = channels.max(1) as usize;
        out.extend(v.chunks_exact(c).map(|s| (s.iter().map(|v| *v as i32).sum::<i32>() / c as i32) as i16));
    })?;
    Ok(out)
}

/// Go through the sound in a file, in pieces. Returns how many numbers a second there are, and how many channels.
fn through(path: &str, rate: Option<u32>, go_on: impl Fn() -> bool, mut each: impl FnMut(&[i16], u32, u32)) -> Result<(u32, u32)> {
    start()?;
    unsafe {
        let (url, mut r) = (HSTRING::from(path), None);
        MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), null_mut(), &mut r).ok()?;
        let r = r.ok_or_else(missing)?;
        r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        r.SetStreamSelection(SOUND, true)?;
        let t = media_type(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if let Some(n) = rate {
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, n)?;
        }
        r.SetCurrentMediaType(SOUND, None, &t)?;
        let t = r.GetCurrentMediaType(SOUND)?;
        let (rate, channels) = (t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?);
        while go_on() {
            let (mut flags, mut s) = (0, None);
            r.ReadSample(SOUND, 0, None, Some(&mut flags), None, Some(&mut s))?;
            if let Some(s) = &s {
                buffer(s, |b| {
                    let v: Vec<i16> = b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                    each(&v, rate, channels);
                })?;
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                break;
            }
        }
        Ok((rate, channels))
    }
}

// ---- The camera --------------------------------------------------------------------------------

pub enum Seen {
    /// There is a new picture in `last`.
    Picture,
    Photo(String),
    /// A film is being made from now on.
    Rolling,
    Film(String),
    Failed(Trouble),
}

enum Do {
    Photo(String),
    Film(String),
    EndFilm,
}

pub struct Camera {
    orders: Sender<Do>,
    pub rx: Receiver<Seen>,
    /// What it sees now.
    pub last: Arc<Mutex<Option<Pixels>>>,
    /// The last one has not been drawn yet, so there is no need to say that there is another.
    told: Arc<AtomicBool>,
    work: Option<JoinHandle<()>>,
}

/// Names of the cameras there are.
pub fn cameras() -> Vec<String> {
    if std::env::var_os("WAPPLES_CAMERA").is_some() {
        return vec!["Test Camera".into()];
    }
    let name = |a: &IMFActivate| unsafe {
        let (mut p, mut n) = (PWSTR::null(), 0);
        a.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut p, &mut n).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    };
    start().and_then(|_| unsafe { sources() }).unwrap_or_default().iter().map(|a| name(a).unwrap_or_else(|| "Camera".into())).collect()
}

unsafe fn sources() -> Result<Vec<IMFActivate>> {
    let a = attributes(1)?;
    a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
    let (mut v, mut n) = (null_mut(), 0);
    MFEnumDeviceSources(a.as_raw(), &mut v, &mut n).ok()?;
    let out = (0..n as usize).filter_map(|i| (*v.add(i)).take()).collect();
    CoTaskMemFree(Some(v as _));
    Ok(out)
}

impl Camera {
    /// Use the one with this name, or else the first.
    pub fn open(name: &str, window: isize) -> Camera {
        let (orders, todo) = channel();
        let (tx, rx) = channel();
        let last = Arc::new(Mutex::new(None));
        let told = Arc::new(AtomicBool::new(false));
        let (name, l, t) = (name.to_string(), last.clone(), told.clone());
        let work = std::thread::spawn(move || {
            let tell = move |s| {
                let _ = tx.send(s);
                wake(window);
            };
            if let Err(e) = start().and_then(|_| unsafe { watch(&name, &todo, &l, &t, &tell) }) {
                crate::log!("camera: {e} ({:?})", e.code());
                tell(Seen::Failed(trouble(&e)));
            }
        });
        Camera { orders, rx, last, told, work: Some(work) }
    }

    /// The newest picture, if there has been one since the last time.
    pub fn take(&self) -> Option<Pixels> {
        self.told.store(false, Ordering::Relaxed);
        self.last.lock().unwrap().take()
    }

    pub fn photo(&self, path: &str) {
        let _ = self.orders.send(Do::Photo(path.into()));
    }

    /// Begin a film, or end it.
    pub fn film(&self, path: Option<&str>) {
        let _ = self.orders.send(path.map_or(Do::EndFilm, |p| Do::Film(p.into())));
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // It ends when nobody can ask it for anything any more, and finishes a film first.
        self.orders = channel().0;
        finish(self.work.take(), 5);
    }
}

unsafe fn open_camera(name: &str) -> Result<(IMFSourceReader, bool)> {
    let a = attributes(2)?;
    // So that it makes plain pictures out of whatever a camera gives.
    a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
    let mut r = None;
    if let Ok(film) = std::env::var("WAPPLES_CAMERA") {
        let url = HSTRING::from(film.as_str());
        MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), a.as_raw(), &mut r).ok()?;
        return r.map(|r| (r, true)).ok_or_else(missing);
    }
    let all = sources()?;
    let called = |s: &&IMFActivate| {
        let (mut p, mut n) = (PWSTR::null(), 0);
        let ok = s.GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut p, &mut n).is_ok();
        let same = ok && p.to_string().is_ok_and(|s| s == name);
        CoTaskMemFree(Some(p.0 as _));
        same
    };
    let one = all.iter().find(called).or(all.first()).ok_or_else(|| Error::from(MF_E_NO_CAPTURE_DEVICES_AVAILABLE))?;
    let source: IMFMediaSource = one.ActivateObject()?;
    MFCreateSourceReaderFromMediaSource(source.as_raw(), a.as_raw(), &mut r).ok()?;
    let r = r.ok_or_else(missing)?;
    let mut kinds = vec![];
    while let Ok(t) = r.GetNativeMediaType(PICTURES, kinds.len() as u32) {
        kinds.push(t);
    }
    let about = |t: &IMFMediaType| {
        let (w, h) = halves(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0));
        let (n, d) = halves(t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0));
        (w, h, n as f32 / d.max(1) as f32)
    };
    if let Some(i) = best_mode(&kinds.iter().map(about).collect::<Vec<_>>()) {
        r.SetCurrentMediaType(PICTURES, None, &kinds[i])?;
    }
    Ok((r, false))
}

/// A picture as we keep them, the right way up.
unsafe fn pixels(s: &IMFSample, w: u32, h: u32, stride: i32) -> Result<Pixels> {
    let mut px = Pixels::new(w, h);
    let line = w as usize * 4;
    let mut copy = |p: *const u8, pitch: isize| {
        for (y, out) in px.data.chunks_exact_mut(line).enumerate() {
            std::ptr::copy_nonoverlapping(p.offset(y as isize * pitch), out.as_mut_ptr(), line);
            out.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
    };
    if let Ok(b) = s.GetBufferByIndex(0)?.cast::<IMF2DBuffer>() {
        let (mut p, mut pitch) = (null_mut(), 0);
        b.Lock2D(&mut p, &mut pitch)?;
        copy(p, pitch as isize);
        b.Unlock2D()?;
        return Ok(px);
    }
    buffer(s, |b| {
        if b.len() >= line * h as usize {
            // Some have the lowest line first.
            let first = if stride < 0 { b.as_ptr().add(stride.unsigned_abs() as usize * (h as usize - 1)) } else { b.as_ptr() };
            copy(first, stride as isize);
        }
    })?;
    Ok(px)
}

unsafe fn watch(
    name: &str,
    orders: &Receiver<Do>,
    last: &Mutex<Option<Pixels>>,
    told: &AtomicBool,
    tell: &(impl Fn(Seen) + Clone + Send + 'static),
) -> Result<()> {
    let (r, film) = open_camera(name)?;
    r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    r.SetStreamSelection(PICTURES, true)?;
    r.SetCurrentMediaType(PICTURES, None, &media_type(&MFMediaType_Video, &MFVideoFormat_RGB32)?)?;
    let shape = || -> Result<(Shape, i32)> {
        let t = r.GetCurrentMediaType(PICTURES)?;
        let (w, h) = halves(t.GetUINT64(&MF_MT_FRAME_SIZE)?);
        let (n, d) = halves(t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(pair(30, 1)));
        let fps = if n == 0 || d == 0 { (30, 1) } else { (n, d) };
        Ok((Shape { w, h, fps }, t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w as i32 * 4, |s| s as i32)))
    };
    let (mut q, mut stride) = shape()?;
    crate::log!("camera: {} × {}, {} pictures in {} s", q.w, q.h, q.fps.0, q.fps.1);
    let mut photo = None;
    // What is being filmed: where to, when it began, and the sound that goes with it.
    let mut out: Option<(String, Writer, i64, Option<Mic>)> = None;
    // The same while it is being got ready.
    let mut soon: Option<(String, Receiver<Result<Sent<Writer>>>, Option<Mic>)> = None;
    let (mut from, mut s) = (now(), vec![]);
    let end = |out: &mut Option<(String, Writer, i64, Option<Mic>)>| {
        let Some((path, w, ..)) = out.take() else { return };
        match w.w.Finalize() {
            Ok(()) => tell(Seen::Film(path)),
            Err(e) => {
                crate::log!("film: {e}");
                let _ = std::fs::remove_file(&path);
                tell(Seen::Failed(trouble(&e)));
            }
        }
    };
    loop {
        match orders.try_recv() {
            Ok(Do::Photo(p)) => photo = Some(p),
            Ok(Do::EndFilm) => end(&mut out),
            Ok(Do::Film(p)) => {
                let mic = Mic::open(RATE).inspect_err(|e| crate::log!("a film without sound: {e}")).ok();
                let (to, sound) = (p.clone(), mic.is_some());
                soon = Some((p, meanwhile(move || Writer::new(&to, sound, Some(q))), mic));
            }
            Err(TryRecvError::Disconnected) => {
                end(&mut out);
                if let Some((p, w, _)) = soon {
                    drop(w.recv());
                    let _ = std::fs::remove_file(p);
                }
                return Ok(());
            }
            Err(TryRecvError::Empty) => {}
        }
        if let Some(w) = soon.as_ref().and_then(|s| s.1.try_recv().ok()) {
            let (p, _, mut mic) = soon.take().unwrap();
            match w {
                Ok(w) => {
                    // What has been heard so far was before the film.
                    if let Some(m) = &mut mic {
                        m.read(&mut s)?;
                    }
                    out = Some((p, w.0, -1, mic));
                    tell(Seen::Rolling);
                }
                Err(e) => {
                    crate::log!("film: {e}");
                    let _ = std::fs::remove_file(&p);
                    tell(Seen::Failed(trouble(&e)));
                }
            }
        }
        let (mut flags, mut at, mut seen) = (0, 0, None);
        if let Err(e) = r.ReadSample(PICTURES, 0, None, Some(&mut flags), Some(&mut at), Some(&mut seen)) {
            // It was pulled out. What has been filmed until now is kept.
            end(&mut out);
            return Err(e);
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            (q, stride) = shape()?;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if !film {
                end(&mut out);
                return Err(Error::from(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED));
            }
            // From the beginning again.
            let zero = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(0i64);
            r.SetCurrentPosition(&GUID::zeroed(), &zero)?;
            from = now();
            end(&mut out);
            continue;
        }
        let Some(seen) = seen else { continue };
        if film {
            // A file gives its pictures as fast as they can be had.
            std::thread::sleep(Duration::from_secs_f64((at as f64 / SECOND as f64 - (now() - from)).clamp(0.0, 1.0)));
        }
        let px = pixels(&seen, q.w, q.h, stride)?;
        if let Some(path) = photo.take() {
            let (px, tell) = (px.clone(), tell.clone());
            std::thread::spawn(move || {
                let _ = start();
                match photo::save(Path::new(&path), &px, Format::Jpeg) {
                    Ok(()) => tell(Seen::Photo(path)),
                    Err(e) => tell(Seen::Failed(trouble(&e))),
                }
            });
        }
        if let Some((_, w, first, mic)) = &mut out {
            if *first < 0 {
                *first = at;
            }
            let long = SECOND * q.fps.1 as i64 / q.fps.0.max(1) as i64;
            let mut add = || -> Result<()> {
                w.see(&px, at - *first, long)?;
                if let Some(m) = mic {
                    s.clear();
                    m.read(&mut s)?;
                    w.hear(&s)?;
                }
                Ok(())
            };
            if let Err(e) = add() {
                crate::log!("film: {e}");
                end(&mut out);
            }
        }
        *last.lock().unwrap() = Some(px);
        if !told.swap(true, Ordering::Relaxed) {
            tell(Seen::Picture);
        }
    }
}
