//! Runs a model in the engine's own program, which nobody but us can ask anything.
//!
//! It listens on this computer only, wants a secret word that is made up anew each time, and is tied to this
//! process, so that it ends with it in any case.

use super::{fetch, store};
use crate::logic::parts::*;
use crate::logic::wire;
use std::io::Result;
use std::net::TcpListener;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;

/// What a model is for, which decides how it is run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Talk,
    /// Look at a picture, and be done.
    See,
    Listen,
    Speak,
}

pub struct Engine {
    /// Its process, unless a test has started one.
    child: Option<Child>,
    _job: Option<Job>,
    port: u16,
    key: String,
    begun: Instant,
    ready: bool,
    /// It computes on the graphics card.
    card: bool,
    /// With how many threads it computes.
    threads: usize,
}

impl Engine {
    /// Start it with a model, and with what that takes to look at pictures. It takes a moment until it is ready.
    pub fn start(role: Role, model: &Part, eyes: Option<&Part>) -> Result<Engine> {
        // For tests where the engine itself does not run: one that runs elsewhere, by its port and the word it wants.
        if let Some((port, key)) = std::env::var("WAPPLES_ENGINE").ok().as_deref().and_then(|e| e.split_once(':')) {
            let port = port.parse().unwrap_or(0);
            return Ok(Engine {
                child: None,
                _job: None,
                port,
                key: key.into(),
                begun: Instant::now(),
                ready: false,
                card: false,
                threads: 0,
            });
        }
        let (home, files) = (store::place(&ENGINE), store::place(model));
        // Whoever is asked for a free one gets one.
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let key = fetch::secret();
        let mut c = Command::new(home.join("llama-server.exe"));
        c.current_dir(&home).env("LLAMA_API_KEY", &key);
        c.arg("-m").arg(files.join("model.gguf"));
        if matches!(role, Role::Listen | Role::Speak) {
            c.arg("--mmproj").arg(files.join("sound.gguf"));
        }
        if let Some(e) = eyes {
            c.arg("--mmproj").arg(store::place(e).join("sight.gguf"));
        }
        c.args(["--host", "127.0.0.1", "--port", &port.to_string(), "--no-webui", "--offline"]);
        match role {
            Role::Talk => {
                let warm = warm();
                std::fs::create_dir_all(&warm)?;
                // Two conversations at the same time, which share the room.
                c.args(["-np", "2", "-c", "16384", "--slot-save-path"]).arg(warm);
            }
            Role::See => {
                c.args(["-np", "1", "-c", "4096"]);
            }
            Role::Listen => {
                c.args(["-np", "1", "-c", "2048", "-ub", "256"]);
            }
            Role::Speak => {
                c.args(["-np", "1"]);
            }
        }
        let card = matches!(role, Role::Talk | Role::See) && good_graphics();
        if !card {
            c.args(["--device", "none"]);
        }
        // What others are doing at the moment shows within a moment.
        let before = spent(None);
        std::thread::sleep(Duration::from_millis(150));
        let others = spent(None).others(&before, 0.1).unwrap_or(0.0);
        let threads = fitting(others);
        c.args(["-t", &threads.to_string()]);
        if crate::log::verbose() {
            crate::log!("{role:?} computes with {threads} threads, while others use {:.0}% of the processor", others * 100.0);
        }
        let log = store::folder().join(format!("{role:?}.log").to_lowercase());
        let log = crate::log::verbose().then(|| std::fs::File::create(log).ok()).flatten();
        let out = || log.as_ref().and_then(|f| f.try_clone().ok()).map_or(Stdio::null(), Stdio::from);
        c.stdin(Stdio::null()).stdout(out()).stderr(out());
        // Whatever the user is doing comes first. But where nothing is left over, it would never get its turn.
        let rank = if others > 0.6 { NORMAL_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS };
        c.creation_flags(CREATE_NO_WINDOW.0 | rank.0);
        let job = Job::new()?;
        let child = c.spawn()?;
        job.add(HANDLE(child.as_raw_handle() as _))?;
        Ok(Engine { child: Some(child), _job: Some(job), port, key, begun: Instant::now(), ready: false, card, threads })
    }

    /// Whether another one would do much better by now, because there is much less or more room on the processor than
    /// there was when this one was started.
    pub fn misfit(&self, others: f32) -> bool {
        let want = fitting(others);
        !self.card && self.threads > 0 && (want * 4 <= self.threads * 3 || want * 2 >= self.threads * 3)
    }

    /// Whether it has failed on the graphics card: some drivers end whoever asks them to compute something, and
    /// some never answer. The end of a process can take a moment.
    pub fn fell(&mut self) -> bool {
        let t = Instant::now();
        while self.card && t.elapsed() < Duration::from_secs(3) {
            if self.ready().is_err() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// Whether it can be asked by now. An error if it has ended, or never comes up.
    pub fn ready(&mut self) -> std::result::Result<bool, String> {
        if let Some(Ok(Some(s))) = self.child.as_mut().map(Child::try_wait) {
            self.ready = false;
            if s.code() == Some(STATUS_DLL_NOT_FOUND.0) {
                // One from before, on a computer without Microsoft's runtime. That is fetched with it now.
                store::lacks(&ENGINE);
            }
            return Err(format!("the engine has ended ({s})"));
        }
        if !self.ready {
            // Windows tries for two seconds before it says that nobody is there.
            let at = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, self.port));
            if std::net::TcpStream::connect_timeout(&at, Duration::from_millis(60)).is_err() {
                return if self.begun.elapsed() > Duration::from_secs(180) {
                    Err("the engine does not get ready".into())
                } else {
                    Ok(false)
                };
            }
            let mut said = vec![];
            let r = wire::ask(self.port, &self.key, "/health", None, &|| false, &mut |b| said.extend_from_slice(b));
            self.ready = matches!(r, Ok(200));
            if !self.ready && self.begun.elapsed() > Duration::from_secs(180) {
                return Err("the engine does not get ready".into());
            }
        }
        Ok(self.ready)
    }

    /// Wait until it is ready.
    pub fn wait(&mut self, stop: &AtomicBool) -> std::result::Result<(), String> {
        while !self.ready()? {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(String::new());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Ok(())
    }

    pub fn ask(&self, path: &str, body: Option<&str>, stop: &dyn Fn() -> bool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
        wire::ask(self.port, &self.key, path, body, stop, to)
    }

    pub fn send(&self, path: &str, kind: &str, body: &[u8], stop: &dyn Fn() -> bool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
        wire::send(self.port, &self.key, path, kind, body, stop, to)
    }

    /// Its process, for the tests and Activity Monitor.
    pub fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Ends everything in it when it is closed, which also happens if this process is killed.
struct Job(HANDLE);

// It is only a number, which means the same to every thread.
unsafe impl Send for Job {}

impl Job {
    fn new() -> windows::core::Result<Job> {
        unsafe {
            let job = Job(CreateJobObjectW(None, None)?);
            let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &i as *const _ as _, size_of_val(&i) as u32)?;
            Ok(job)
        }
    }
    fn add(&self, process: HANDLE) -> windows::core::Result<()> {
        unsafe { AssignProcessToJobObject(self.0, process) }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// ---- The computer ---------------------------------------------------------------------------------

/// How many cores there are, and how many threads they take at the same time.
fn cores() -> (usize, usize) {
    use windows::Win32::System::SystemInformation::*;
    let takes = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut size = 0;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut size);
        let mut all = vec![0u64; size as usize / 8 + 1];
        if size == 0 || GetLogicalProcessorInformationEx(RelationProcessorCore, Some(all.as_mut_ptr() as _), &mut size).is_err() {
            return (takes, takes);
        }
        // Each of them begins with what it is about, and how long it is.
        let (from, mut at, mut n) = (all.as_ptr() as *const u8, 0, 0);
        while at + 8 <= size as usize {
            match (from.add(at + 4) as *const u32).read_unaligned() as usize {
                0 => break,
                long => at += long,
            }
            n += 1;
        }
        (n.clamp(1, takes), takes)
    }
}

/// With how many threads to compute while others use this share of the processor.
fn fitting(others: f32) -> usize {
    let (cores, takes) = cores();
    threads(cores, takes, others)
}

/// What the processor has done since the computer was started: all of its time, how much of that it was busy, and
/// how much for us.
#[derive(Clone, Copy, Debug)]
pub struct Spent {
    all: u64,
    busy: u64,
    ours: u64,
}

/// Look at that now. What an engine takes counts as ours.
pub fn spent(e: Option<&Engine>) -> Spent {
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    let of = |process: HANDLE| unsafe {
        let (mut a, mut b, mut k, mut u) = Default::default();
        GetProcessTimes(process, &mut a, &mut b, &mut k, &mut u).map_or(0, |_| n(k) + n(u))
    };
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
        let engine = e.and_then(|e| e.child.as_ref()).map_or(0, |c| of(HANDLE(c.as_raw_handle() as _)));
        // The time in which there is nothing to do counts as the system's.
        Spent { all: n(k) + n(u), busy: (n(k) + n(u)).saturating_sub(n(i)), ours: of(GetCurrentProcess()) + engine }
    }
}

impl Spent {
    /// The share of the processor that others have used since then, if that was so many seconds ago.
    pub fn others(&self, then: &Spent, least: f32) -> Option<f32> {
        let (all, busy) = (self.all.checked_sub(then.all)?, self.busy.checked_sub(then.busy)?);
        let ours = self.ours.saturating_sub(then.ours);
        (all as f32 / 1e7 / cores().1 as f32 >= least).then(|| busy.saturating_sub(ours) as f32 / all.max(1) as f32)
    }
}

/// Memory in gigabytes.
pub fn memory() -> f32 {
    use windows::Win32::System::SystemInformation::*;
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPhys as f64 / (1u64 << 30) as f64) as f32
}

/// The most memory that a graphics card has to itself, in gigabytes. The ones inside processors have hardly
/// any, and borrow the rest.
pub fn graphics() -> f32 {
    // For tests, where a graphics card may only pretend to be one.
    if let Some(n) = std::env::var("WAPPLES_GRAPHICS").ok().and_then(|v| v.parse().ok()) {
        return n;
    }
    let look = || -> windows::core::Result<u64> {
        unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1()?;
            let real = |d: &DXGI_ADAPTER_DESC1| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0;
            let all = (0..).map_while(|i| f.EnumAdapters1(i).ok()).filter_map(|a| a.GetDesc1().ok()).filter(real);
            Ok(all.map(|d| d.DedicatedVideoMemory as u64).max().unwrap_or(0))
        }
    };
    (look().unwrap_or(0) as f64 / (1u64 << 30) as f64) as f32
}

/// Where it is kept what a model has read before every conversation, so that it does not have to read that again.
pub fn warm() -> std::path::PathBuf {
    store::folder().join("warm")
}

/// Whether there is a graphics card that is good enough for the engine.
pub fn has_graphics() -> bool {
    graphics() >= 1.8
}

/// Whether the engine uses it. It does, unless the user does not want that, or it has failed on it lately.
pub fn good_graphics() -> bool {
    let wanted = || match std::fs::read_to_string(without()) {
        Ok(s) => s == FAILED && !failed_graphics(),
        Err(_) => true,
    };
    has_graphics() && wanted()
}

/// Says to leave the graphics card alone.
fn without() -> std::path::PathBuf {
    store::folder().join("without-graphics.txt")
}

/// Whether the engine has failed on it lately. It may have been a game that took all of its memory, so this is
/// forgotten after a day.
pub fn failed_graphics() -> bool {
    let day = Duration::from_secs(86_400);
    let lately = || without().metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t < day));
    std::fs::read_to_string(without()).is_ok_and(|s| s == FAILED) && lately()
}

const FAILED: &str = "failed";

/// Use the graphics card from now on, or leave it alone. It takes an engine that is started after that.
pub fn use_graphics(on: bool, failed: bool) {
    let r = match on {
        true => std::fs::remove_file(without()),
        false => std::fs::create_dir_all(store::folder()).and_then(|_| std::fs::write(without(), if failed { FAILED } else { "" })),
    };
    if let Err(e) = r.as_ref().err().filter(|e| e.kind() != std::io::ErrorKind::NotFound).map_or(Ok(()), Err) {
        crate::log!("graphics card: {e}");
    }
}

/// The model that suits this computer best.
pub fn best() -> &'static Mind {
    suited(memory(), if good_graphics() { graphics() } else { 0.0 })
}

/// The model in use: the chosen one, or the one that suits this computer best, as long as there is no other here
/// that would do.
pub fn mind(chosen: &str) -> &'static Mind {
    let there = |m: &&Mind| store::has(&m.part);
    crate::logic::parts::mind(chosen)
        .unwrap_or_else(|| Some(best()).filter(there).or_else(|| MINDS.iter().rev().find(there)).unwrap_or_else(best))
}
