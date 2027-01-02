//! The near end of a pipe to the helper. Each message arrives whole, and one thread can wait for the next while
//! another one writes.

use crate::logic::pods::helper::SERVICE;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

/// Reading and writing, and nothing that only its owner may do.
const ACCESS: u32 = 0x0010_0183;
/// No message is longer than this.
const LONGEST: usize = 70_000;

struct Event(HANDLE);

impl Event {
    fn new() -> Result<Event> {
        unsafe { CreateEventW(None, true, false, None).map(Event) }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Inner {
    file: HANDLE,
    over: Event,
}

// Handles can be used from any thread, and every call has an event of its own.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Drop for Inner {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.file);
        }
    }
}

#[derive(Clone)]
pub struct Pipe(Arc<Inner>);

/// How a service of Windows is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    pub runs: bool,
    /// It is on its way up or down.
    pub moves: bool,
    pub pid: u32,
}

/// None if there is no such service.
pub fn service(name: &str) -> Option<Service> {
    unsafe {
        let m = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
        let s = OpenServiceW(m, &HSTRING::from(name), SERVICE_QUERY_STATUS);
        let out = s.ok().map(|s| {
            let mut b = [0u8; size_of::<SERVICE_STATUS_PROCESS>()];
            let mut n = 0;
            let ok = QueryServiceStatusEx(s, SC_STATUS_PROCESS_INFO, Some(&mut b), &mut n).is_ok();
            let _ = CloseServiceHandle(s);
            let p: SERVICE_STATUS_PROCESS = std::ptr::read_unaligned(b.as_ptr() as *const _);
            let is = |st: SERVICE_STATUS_CURRENT_STATE| ok && p.dwCurrentState == st;
            Service {
                runs: is(SERVICE_RUNNING),
                moves: [SERVICE_START_PENDING, SERVICE_STOP_PENDING].into_iter().any(is),
                pid: if ok { p.dwProcessId } else { 0 },
            }
        });
        let _ = CloseServiceHandle(m);
        out
    }
}

impl Pipe {
    /// Connect to one of the helper's pipes. Somebody else who calls a pipe of his the same is not talked to.
    pub fn open(name: &str) -> Result<Pipe> {
        let path = HSTRING::from(format!(r"\\.\pipe\{name}"));
        // Windows may tell the other side who we are, but not let it act for us.
        let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let connect = || unsafe { CreateFileW(&path, ACCESS, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) };
        let file = connect().or_else(|e| unsafe {
            if e.code() != ERROR_PIPE_BUSY.to_hresult() {
                return Err(e);
            }
            WaitNamedPipeW(&path, 2000).ok()?;
            connect()
        })?;
        let p = Pipe(Arc::new(Inner { file, over: Event::new()? }));
        unsafe {
            let mut pid = 0;
            GetNamedPipeServerProcessId(file, &mut pid)?;
            if service(SERVICE).is_none_or(|s| s.pid != pid) {
                return Err(Error::new(E_ACCESSDENIED, "somebody else has a pipe of that name"));
            }
            SetNamedPipeHandleState(file, Some(&PIPE_READMODE_MESSAGE), None, None)?;
        }
        Ok(p)
    }

    /// Carry out something that takes its time. Returns how much of it was done, or an error if that took too long
    /// or if the pipe has been closed meanwhile.
    fn run(&self, ms: u32, f: impl FnOnce(HANDLE, *mut OVERLAPPED) -> Result<()>) -> Result<usize> {
        let done = Event::new()?;
        let mut o = OVERLAPPED { hEvent: done.0, ..Default::default() };
        unsafe {
            if let Err(e) = f(self.0.file, &mut o) {
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return Err(e);
                }
            }
            if WaitForMultipleObjects(&[done.0, self.0.over.0], false, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.0.file, Some(&o));
            }
            let mut n = 0;
            // Waits until it is really over, so that nobody writes to what is not there any more.
            GetOverlappedResult(self.0.file, &o, &mut n, true)?;
            Ok(n as usize)
        }
    }

    /// The next message. None once there are no more.
    pub fn read(&self) -> Option<Vec<u8>> {
        self.read_within(INFINITE)
    }

    pub fn read_within(&self, ms: u32) -> Option<Vec<u8>> {
        let mut b = vec![0u8; LONGEST];
        let n = self.run(ms, |f, o| unsafe { ReadFile(f, Some(&mut b), None, Some(o)) }).ok()?;
        b.truncate(n);
        (n > 0).then_some(b)
    }

    pub fn write(&self, m: &[u8]) -> bool {
        self.run(3000, |f, o| unsafe { WriteFile(f, Some(m), None, Some(o)) }).is_ok_and(|n| n == m.len())
    }

    /// Whoever waits for something from it stops waiting.
    pub fn close(&self) {
        unsafe {
            let _ = SetEvent(self.0.over.0);
        }
    }
}
