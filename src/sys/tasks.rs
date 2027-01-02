//! Everything that is running, and how busy it is.
//!
//! One call to Windows describes all processes together, without having to open any of them.

use crate::sys::win::from_wide;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The beginning of SYSTEM_PROCESS_INFORMATION, the same since Windows Vista.
#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    next: u32,
    threads: u32,
    /// What Task Manager calls memory.
    private: i64,
    hard_faults: u32,
    peak_threads: u32,
    cycles: u64,
    created: i64,
    user: i64,
    kernel: i64,
    name_bytes: u16,
    name_room: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
    parent: usize,
    handles: u32,
    session: u32,
    key: usize,
    peak_virtual: usize,
    virtual_size: usize,
    page_faults: u32,
    peak_set: usize,
    set: usize,
    quota: [usize; 4],
    page_file: usize,
    peak_page_file: usize,
    committed: usize,
    /// Reads, writes and others: how many, and how many bytes.
    io: [i64; 6],
}

/// Where Windows has them.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Info>() == 0x100 && std::mem::offset_of!(Info, pid) == 0x50 && std::mem::offset_of!(Info, io) == 0xd0);

windows::core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(class: u32, p: *mut core::ffi::c_void, n: u32, need: *mut u32) -> NTSTATUS);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub path: String,
    /// Percent of the whole PC.
    pub cpu: f32,
    /// Seconds of work since it began.
    pub time: f64,
    pub threads: u32,
    pub handles: u32,
    pub memory: u64,
    /// Bytes, and bytes a second.
    pub read: u64,
    pub written: u64,
    pub rate: f64,
    pub session: u32,
    pub user: String,
    /// It has a window that can be seen.
    pub shown: bool,
    /// When it began, as Windows counts time.
    pub began: i64,
}

/// The PC as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    /// Shares from 0 to 1.
    pub user: f32,
    pub system: f32,
    pub memory: u64,
    pub used: u64,
    pub cached: u64,
    pub committed: u64,
    pub limit: u64,
    pub read: f64,
    pub written: f64,
    pub tasks: u32,
    pub threads: u32,
}

/// What does not change while a process runs.
#[derive(Clone)]
struct Known {
    began: i64,
    name: String,
    path: String,
    user: String,
}

#[derive(Default)]
pub struct Watch {
    known: HashMap<u32, Known>,
    last: HashMap<u32, (i64, i64, u64, u64)>,
    /// When the last look was, and the processor's times then.
    at: Option<std::time::Instant>,
    total: (u64, u64, u64),
    buffer: Vec<u64>,
}

impl Watch {
    pub fn look(&mut self) -> (Vec<Task>, Load) {
        let mut load = whole();
        let shown = with_windows();
        let users = users();
        let t = std::time::Instant::now();
        let gone = self.at.replace(t).map(|a| (t - a).as_secs_f64()).filter(|s| *s > 0.05);
        let times = processor();
        let spent = |now: u64, was: u64| now.saturating_sub(was);
        // Time in the kernel includes the time spent doing nothing.
        let (idle, kernel, user) = (spent(times.0, self.total.0), spent(times.1, self.total.1), spent(times.2, self.total.2));
        let all = (kernel + user).max(1);
        if gone.is_some() {
            (load.user, load.system) = (user as f32 / all as f32, kernel.saturating_sub(idle) as f32 / all as f32);
        }
        self.total = times;
        let mut out = vec![];
        let mut seen = HashMap::new();
        for i in self.all() {
            let pid = i.pid as u32;
            load.threads += i.threads;
            if pid == 0 {
                continue;
            }
            let work = i.user + i.kernel;
            let (read, written) = (i.io[3].max(0) as u64, i.io[4].max(0) as u64);
            let was = self.last.get(&pid).filter(|w| w.0 == i.created);
            let k = match self.known.get(&pid).filter(|k| k.began == i.created) {
                Some(k) => k.clone(),
                None => describe(pid, &i, &users),
            };
            let busy = was.map_or(0, |w| (work - w.1).max(0)) as f32;
            let rate = was.zip(gone).map_or(0.0, |(w, s)| (read.saturating_sub(w.2) + written.saturating_sub(w.3)) as f64 / s);
            if let Some((w, s)) = was.zip(gone) {
                load.read += read.saturating_sub(w.2) as f64 / s;
                load.written += written.saturating_sub(w.3) as f64 / s;
            }
            out.push(Task {
                pid,
                parent: i.parent as u32,
                name: k.name.clone(),
                path: k.path.clone(),
                user: k.user.clone(),
                cpu: if gone.is_some() { (busy / all as f32 * 100.0).min(100.0) } else { 0.0 },
                time: work as f64 / 1e7,
                threads: i.threads,
                handles: i.handles,
                memory: if i.private > 0 { i.private as u64 } else { i.set as u64 },
                read,
                written,
                rate,
                session: i.session,
                shown: shown.contains(&pid),
                began: i.created,
            });
            seen.insert(pid, (i.created, work, read, written));
            self.known.insert(pid, k);
        }
        self.known.retain(|p, _| seen.contains_key(p));
        self.last = seen;
        load.tasks = out.len() as u32;
        (out, load)
    }

    /// Have Windows describe everything, and go through it. The names stay in the buffer, and so are
    /// only good until the next time.
    fn all(&mut self) -> Vec<Info> {
        let mut out = vec![];
        unsafe {
            for _ in 0..5 {
                if self.buffer.is_empty() {
                    self.buffer = vec![0; 64 * 1024];
                }
                let mut need = 0;
                let n = (self.buffer.len() * 8) as u32;
                let r = NtQuerySystemInformation(5, self.buffer.as_mut_ptr() as _, n, &mut need);
                if r.is_ok() {
                    let mut p = self.buffer.as_ptr() as *const u8;
                    loop {
                        let i = std::ptr::read_unaligned(p as *const Info);
                        out.push(i);
                        if i.next == 0 {
                            return out;
                        }
                        p = p.add(i.next as usize);
                    }
                }
                self.buffer = vec![0; need as usize / 8 + 16 * 1024];
            }
        }
        out
    }
}

fn describe(pid: u32, i: &Info, users: &HashMap<u32, String>) -> Known {
    let image = unsafe {
        if i.name.is_null() {
            "System".to_string()
        } else {
            let b = std::slice::from_raw_parts(i.name as *const u8, i.name_bytes as usize);
            String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        }
    };
    let path = crate::sys::win::process_path(pid).unwrap_or_default();
    let named = if path.is_empty() { None } else { crate::sys::shell::file_description(&path) };
    let plain = image.trim_end_matches(".exe").to_string();
    // Many parts of Windows have the same words for quite different programs.
    let name = match named {
        Some(n) if n.len() < 50 && !n.starts_with("Host Process") => n,
        _ => plain,
    };
    Known { began: i.created, name, path, user: users.get(&pid).cloned().unwrap_or_default() }
}

/// Who each process belongs to.
fn users() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    unsafe {
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        if WTSEnumerateProcessesW(None, 0, 1, &mut p, &mut n).is_err() {
            return out;
        }
        let mut names: HashMap<Vec<u8>, String> = HashMap::new();
        for q in std::slice::from_raw_parts(p, n as usize) {
            if q.pUserSid.is_invalid() {
                continue;
            }
            let len = windows::Win32::Security::GetLengthSid(q.pUserSid) as usize;
            let sid = std::slice::from_raw_parts(q.pUserSid.0 as *const u8, len).to_vec();
            let name = names.entry(sid).or_insert_with(|| account(q.pUserSid));
            out.insert(q.ProcessId, name.clone());
        }
        WTSFreeMemory(p as _);
    }
    out
}

unsafe fn account(sid: windows::Win32::Security::PSID) -> String {
    use windows::Win32::Security::*;
    let (mut a, mut d) = ([0u16; 128], [0u16; 128]);
    let (mut n, mut m, mut kind) = (a.len() as u32, d.len() as u32, SID_NAME_USE::default());
    let r = LookupAccountSidW(None, sid, Some(PWSTR(a.as_mut_ptr())), &mut n, Some(PWSTR(d.as_mut_ptr())), &mut m, &mut kind);
    r.map_or(String::new(), |_| from_wide(&a))
}

fn with_windows() -> Vec<u32> {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() && GetWindowTextLengthW(h) > 0 && !crate::sys::win::is_cloaked(h)
        {
            (*(to.0 as *mut Vec<u32>)).push(crate::sys::win::window_pid(h).0);
        }
        true.into()
    }
    let mut v: Vec<u32> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn processor() -> (u64, u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (n(i), n(k), n(u))
}

fn whole() -> Load {
    let mut p = PERFORMANCE_INFORMATION::default();
    unsafe {
        let _ = GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32);
    }
    let bytes = |pages: usize| pages as u64 * p.PageSize as u64;
    Load {
        memory: bytes(p.PhysicalTotal),
        used: bytes(p.PhysicalTotal.saturating_sub(p.PhysicalAvailable)),
        cached: bytes(p.SystemCache),
        committed: bytes(p.CommitTotal),
        limit: bytes(p.CommitLimit),
        ..Default::default()
    }
}

/// The processes that run a program of this name, for the user who is signed in here.
pub fn pids_of(name: &str) -> Vec<u32> {
    let mut mine = 0;
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut mine);
    }
    let mut w = Watch::default();
    let all = w.all();
    let called = |i: &Info| {
        let n = if i.name.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(i.name, i.name_bytes as usize / 2) } };
        i.session == mine && String::from_utf16_lossy(n).eq_ignore_ascii_case(name)
    };
    all.iter().filter(|i| called(i)).map(|i| i.pid as u32).collect()
}

/// Ask a program to close its windows. Returns false if it has none that could.
pub fn quit(pid: u32) -> bool {
    struct To(u32, bool);
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        let to = &mut *(to.0 as *mut To);
        if crate::sys::win::window_pid(h).0 == to.0 && IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() {
            to.1 |= PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
        }
        true.into()
    }
    let mut to = To(pid, false);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut to as *mut _ as isize));
    }
    to.1
}

/// End a process at once, whatever it is doing.
pub fn kill(pid: u32) -> std::result::Result<(), String> {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| e.message())?;
        let r = TerminateProcess(h, 1).map_err(|e| e.message());
        let _ = CloseHandle(h);
        r
    }
}

/// Without this, Windows would count the whole PC as ending with some of its own processes.
pub fn is_vital(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return pid <= 4 };
        let mut yes = BOOL(0);
        let _ = IsProcessCritical(h, &mut yes);
        let _ = CloseHandle(h);
        yes.as_bool()
    }
}

/// When something began, in words.
pub fn started(began: i64) -> String {
    use crate::sys::clock;
    let f = FILETIME { dwLowDateTime: began as u32, dwHighDateTime: (began >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = windows::Win32::System::Time::FileTimeToSystemTime(&f, &mut u);
        let _ = windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    format!("{}, {}", clock::short_date(&l), clock::time(&l, false))
}

pub fn now_up() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}
