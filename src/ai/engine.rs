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
    Listen,
    Speak,
}

pub struct Engine {
    child: Child,
    _job: Job,
    port: u16,
    key: String,
    begun: Instant,
    ready: bool,
}

impl Engine {
    /// Start it with a model. It takes a moment until it is ready.
    pub fn start(role: Role, model: &Part, graphics: bool) -> Result<Engine> {
        let (home, files) = (store::place(&ENGINE), store::place(model));
        // Whoever is asked for a free one gets one.
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let key = fetch::secret();
        let mut c = Command::new(home.join("llama-server.exe"));
        c.current_dir(&home).env("LLAMA_API_KEY", &key);
        c.arg("-m").arg(files.join("model.gguf"));
        if role != Role::Talk {
            c.arg("--mmproj").arg(files.join("sound.gguf"));
        }
        c.args(["--host", "127.0.0.1", "--port", &port.to_string(), "-np", "1", "--no-webui", "--offline"]);
        match role {
            Role::Talk => {
                let warm = store::folder().join("warm");
                std::fs::create_dir_all(&warm)?;
                c.args(["-c", "8192", "--slot-save-path"]).arg(warm);
            }
            Role::Listen => {
                c.args(["-c", "2048", "-ub", "256"]);
            }
            Role::Speak => {}
        }
        if !graphics || !good_graphics() {
            c.args(["--device", "none"]);
        }
        let log = store::folder().join(format!("{role:?}.log").to_lowercase());
        let log = crate::log::verbose().then(|| std::fs::File::create(log).ok()).flatten();
        let out = || log.as_ref().and_then(|f| f.try_clone().ok()).map_or(Stdio::null(), Stdio::from);
        c.stdin(Stdio::null()).stdout(out()).stderr(out());
        // Whatever the user is doing comes first.
        c.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
        let job = Job::new()?;
        let child = c.spawn()?;
        job.add(HANDLE(child.as_raw_handle() as _))?;
        Ok(Engine { child, _job: job, port, key, begun: Instant::now(), ready: false })
    }

    /// Whether it can be asked by now. An error if it has ended, or never comes up.
    pub fn ready(&mut self) -> std::result::Result<bool, String> {
        if let Ok(Some(s)) = self.child.try_wait() {
            self.ready = false;
            return Err(format!("the engine has ended ({s})"));
        }
        if !self.ready {
            let mut said = vec![];
            let never = AtomicBool::new(false);
            let r = wire::ask(self.port, &self.key, "/health", None, &never, &mut |b| said.extend_from_slice(b));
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

    pub fn ask(&self, path: &str, body: Option<&str>, stop: &AtomicBool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
        wire::ask(self.port, &self.key, path, body, stop, to)
    }

    pub fn send(&self, path: &str, kind: &str, body: &[u8], stop: &AtomicBool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
        wire::send(self.port, &self.key, path, kind, body, stop, to)
    }

    /// Its process, for the tests and Activity Monitor.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Ends everything in it when it is closed, which also happens if this process is killed.
struct Job(HANDLE);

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

/// Whether the graphics card does better than the processor.
fn good_graphics() -> bool {
    graphics() >= 1.8
}

/// The model in use: the chosen one, or the one that suits this computer.
pub fn mind(chosen: &str) -> &'static Mind {
    crate::logic::parts::mind(chosen).unwrap_or_else(|| suited(memory(), graphics()))
}
