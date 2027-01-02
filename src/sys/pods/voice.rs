//! The microphone of AirPods: takes apart what they send, and hands it to the microphone that the helper has put
//! into Windows.
//!
//! They send it in a way that Windows cannot read. The helper comes with the libraries for that, FFmpeg and RNNoise,
//! and they are only loaded while a program listens.

use super::pipe::Pipe;
use crate::logic::pods::helper::samples;
use crate::logic::pods::voice::{loud, whole, Clock, Fit};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use windows::core::*;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::*;

pub enum Hear {
    Pieces(Vec<(u32, Vec<u8>)>),
    /// Leave out everything but voices.
    Isolate(bool),
}

/// Somebody listens to them. Ends with this.
pub struct Voice(Sender<Hear>);

impl Voice {
    pub fn start(to: Pipe, dir: PathBuf, isolate: bool) -> Voice {
        let (tx, rx) = channel::<Hear>();
        let run = move || {
            let mut work = match Work::new(&dir, isolate) {
                Ok(w) => w,
                Err(e) => return crate::log!("pods: their microphone cannot be used: {e}"),
            };
            unsafe {
                use windows::Win32::System::Threading::*;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            }
            while let Ok(h) = rx.recv() {
                match h {
                    Hear::Isolate(on) => work.isolate(&dir, on),
                    Hear::Pieces(v) => {
                        for (ticks, p) in v {
                            if let Some((at, pcm)) = work.piece(ticks, &p) {
                                if !to.write(&samples(at, &pcm)) {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        };
        let _ = std::thread::Builder::new().name("wapples-voice".into()).stack_size(1024 * 1024).spawn(run);
        Voice(tx)
    }

    pub fn hear(&self, h: Hear) {
        let _ = self.0.send(h);
    }
}

struct Library(HMODULE);

impl Library {
    fn open(dir: &Path, name: &str) -> std::result::Result<Library, String> {
        let f = HSTRING::from(dir.join(name).as_path());
        // What it needs itself is next to it.
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        unsafe { LoadLibraryExW(&f, None, flags) }.map(Library).map_err(|e| format!("{name}: {}", e.message()))
    }

    /// One of its functions.
    ///
    /// # Safety
    /// `F` has to be the type of that function.
    unsafe fn get<F: Copy>(&self, name: &CStr) -> std::result::Result<F, String> {
        let f = GetProcAddress(self.0, PCSTR(name.as_ptr() as _)).ok_or_else(|| format!("{name:?} is missing"))?;
        Ok(std::mem::transmute_copy(&f))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

/// What they send is AAC-ELD with one channel in frames of 480 values. It says 48000 a second of itself, but they
/// send a third more than that.
const KIND: [u8; 4] = [0xF8, 0xE6, 0x30, 0x00];
const FRAME: usize = 480;
/// FFmpeg reads a little beyond the end.
const SPARE: usize = 64;

/// Where things are in the structures of FFmpeg 7, which stay there for as long as its libraries have these numbers.
mod place {
    pub const EXTRA: usize = 72;
    pub const EXTRA_SIZE: usize = 80;
    pub const RATE: usize = 344;
    pub const DATA: usize = 24;
    pub const SIZE: usize = 32;
    pub const FRAME_DATA: usize = 0;
    pub const FRAME_COUNT: usize = 112;
    pub const FRAME_KIND: usize = 116;
}
/// Values as `f32`, either way that FFmpeg puts one channel of them.
const FLOATS: [c_int; 2] = [3, 8];

type Made = *mut u8;

struct Decoder {
    send: unsafe extern "C" fn(Made, Made) -> c_int,
    receive: unsafe extern "C" fn(Made, Made) -> c_int,
    free_context: unsafe extern "C" fn(*mut Made),
    free_packet: unsafe extern "C" fn(*mut Made),
    free_frame: unsafe extern "C" fn(*mut Made),
    context: Made,
    packet: Made,
    frame: Made,
    held: Vec<u8>,
    // Dropped after everything that came from them.
    _libraries: [Library; 3],
}

// It belongs to the one thread that uses it.
unsafe impl Send for Decoder {}

impl Decoder {
    fn new(dir: &Path) -> std::result::Result<Decoder, String> {
        // The others need this one.
        let util = Library::open(dir, "avutil-59.dll")?;
        let resample = Library::open(dir, "swresample-5.dll")?;
        let codec = Library::open(dir, "avcodec-61.dll")?;
        unsafe {
            let find: unsafe extern "C" fn(*const c_char) -> *const c_void = codec.get(c"avcodec_find_decoder_by_name")?;
            let make: unsafe extern "C" fn(*const c_void) -> Made = codec.get(c"avcodec_alloc_context3")?;
            let open: unsafe extern "C" fn(Made, *const c_void, *mut c_void) -> c_int = codec.get(c"avcodec_open2")?;
            let packet: unsafe extern "C" fn() -> Made = codec.get(c"av_packet_alloc")?;
            let frame: unsafe extern "C" fn() -> Made = util.get(c"av_frame_alloc")?;
            let zeros: unsafe extern "C" fn(usize) -> Made = util.get(c"av_mallocz")?;
            let quiet: unsafe extern "C" fn(c_int) = util.get(c"av_log_set_level")?;
            let aac = find(c"aac".as_ptr());
            let mut d = Decoder {
                send: codec.get(c"avcodec_send_packet")?,
                receive: codec.get(c"avcodec_receive_frame")?,
                free_context: codec.get(c"avcodec_free_context")?,
                free_packet: codec.get(c"av_packet_free")?,
                free_frame: util.get(c"av_frame_free")?,
                context: if aac.is_null() { std::ptr::null_mut() } else { make(aac) },
                packet: packet(),
                frame: frame(),
                held: vec![0; 2048],
                _libraries: [codec, resample, util],
            };
            quiet(-8);
            let extra = zeros(KIND.len() + SPARE);
            if d.context.is_null() || d.packet.is_null() || d.frame.is_null() || extra.is_null() {
                return Err("FFmpeg has no decoder for it".into());
            }
            std::ptr::copy_nonoverlapping(KIND.as_ptr(), extra, KIND.len());
            // From here on that belongs to FFmpeg.
            (d.context.add(place::EXTRA) as *mut Made).write(extra);
            (d.context.add(place::EXTRA_SIZE) as *mut c_int).write(KIND.len() as c_int);
            (d.context.add(place::RATE) as *mut c_int).write(48_000);
            if open(d.context, aac, std::ptr::null_mut()) < 0 {
                return Err("FFmpeg could not open its decoder".into());
            }
            d.held.fill(0);
            Ok(d)
        }
    }

    /// The values in a piece. None if it is damaged.
    fn piece(&mut self, p: &[u8]) -> Option<&[f32]> {
        if p.is_empty() || p.len() + SPARE > self.held.len() {
            return None;
        }
        self.held[..p.len()].copy_from_slice(p);
        self.held[p.len()..p.len() + SPARE].fill(0);
        unsafe {
            (self.packet.add(place::DATA) as *mut *mut u8).write(self.held.as_mut_ptr());
            (self.packet.add(place::SIZE) as *mut c_int).write(p.len() as c_int);
            if (self.send)(self.context, self.packet) < 0 || (self.receive)(self.context, self.frame) < 0 {
                return None;
            }
            let data = (self.frame.add(place::FRAME_DATA) as *const *const f32).read();
            let n = (self.frame.add(place::FRAME_COUNT) as *const c_int).read();
            let kind = (self.frame.add(place::FRAME_KIND) as *const c_int).read();
            if data.is_null() || n as usize != FRAME || !FLOATS.contains(&kind) {
                return None;
            }
            Some(std::slice::from_raw_parts(data, FRAME))
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            // What the packet points to is ours, not FFmpeg's.
            if !self.packet.is_null() {
                (self.packet.add(place::DATA) as *mut *mut u8).write(std::ptr::null_mut());
                (self.packet.add(place::SIZE) as *mut c_int).write(0);
            }
            (self.free_frame)(&mut self.frame);
            (self.free_packet)(&mut self.packet);
            (self.free_context)(&mut self.context);
        }
    }
}

/// Leaves out everything but voices, 10 milliseconds at a time.
struct Quiet {
    state: *mut c_void,
    process: unsafe extern "C" fn(*mut c_void, *mut f32, *const f32) -> f32,
    destroy: unsafe extern "C" fn(*mut c_void),
    _library: Library,
}

impl Quiet {
    fn new(dir: &Path) -> std::result::Result<Quiet, String> {
        let l = Library::open(dir, "rnnoise.dll")?;
        unsafe {
            let create: unsafe extern "C" fn(*mut c_void) -> *mut c_void = l.get(c"rnnoise_create")?;
            let (process, destroy) = (l.get(c"rnnoise_process_frame")?, l.get(c"rnnoise_destroy")?);
            let state = create(std::ptr::null_mut());
            if state.is_null() {
                return Err("RNNoise does not start".into());
            }
            Ok(Quiet { state, process, destroy, _library: l })
        }
    }

    fn frame(&mut self, v: &mut [f32]) {
        let mut a = [0.0f32; FRAME];
        let mut b = [0.0f32; FRAME];
        a.iter_mut().zip(v.iter()).for_each(|(a, v)| *a = v * 32768.0);
        unsafe {
            (self.process)(self.state, b.as_mut_ptr(), a.as_ptr());
        }
        v.iter_mut().zip(b).for_each(|(v, b)| *v = b / 32768.0);
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.state) }
    }
}

struct Work {
    decoder: Decoder,
    quiet: Option<Quiet>,
    clock: Clock,
    fit: Fit,
    /// What has not been handed on yet, and where the first of it belongs.
    held: Vec<f32>,
    at: i64,
}

impl Work {
    fn new(dir: &Path, isolate: bool) -> std::result::Result<Work, String> {
        let mut w = Work { decoder: Decoder::new(dir)?, quiet: None, clock: Clock::default(), fit: Fit::default(), held: vec![], at: 0 };
        w.isolate(dir, isolate);
        Ok(w)
    }

    fn isolate(&mut self, dir: &Path, on: bool) {
        self.quiet = on.then(|| Quiet::new(dir).map_err(|e| crate::log!("pods: {e}")).ok()).flatten();
    }

    /// What a piece becomes for Windows, and where that belongs.
    fn piece(&mut self, ticks: u32, p: &[u8]) -> Option<(i64, Vec<i16>)> {
        let here = self.clock.place(ticks);
        let values = self.decoder.piece(p)?;
        if self.held.is_empty() || here != self.at + self.held.len() as i64 {
            // Something got lost, so that this does not follow what is held.
            self.held.clear();
            self.at = here;
        }
        self.fit.add(values, &mut self.held);
        let n = if let Some(q) = &mut self.quiet {
            let n = self.held.len() / FRAME * FRAME;
            self.held[..n].chunks_mut(FRAME).for_each(|f| q.frame(f));
            n
        } else {
            self.held.len()
        };
        if n == 0 {
            return None;
        }
        let out = self.held.drain(..n).map(|v| whole(loud(v))).collect();
        let at = self.at;
        self.at += n as i64;
        Some((at, out))
    }
}

/// Take apart a file of pieces, each with its length before it, for a look without AirPods. Returns what it sounds
/// like.
pub fn try_out(dir: &Path, file: &Path, isolate: bool) -> std::result::Result<Vec<i16>, String> {
    let b = std::fs::read(file).map_err(|e| e.to_string())?;
    let mut w = Work::new(dir, isolate)?;
    let (mut out, mut rest, mut ticks) = (vec![], &b[..], 0);
    while let Some((n, more)) = rest.split_first() {
        let Some((p, more)) = more.split_at_checked(*n as usize) else { break };
        out.extend(w.piece(ticks, p).map(|p| p.1).unwrap_or_default());
        (rest, ticks) = (more, ticks + 180);
    }
    Ok(out)
}
