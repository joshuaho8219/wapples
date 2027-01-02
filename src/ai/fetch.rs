//! Fetches files from the web, goes on where it was interrupted, and makes sure that what has arrived is what
//! it should be.

use crate::logic::parts::{amount, Keep, Piece};
use crate::logic::unpack;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;

/// Why something could not be fetched.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// Nobody answers.
    Offline,
    /// The server does not want to.
    Refused(u32),
    /// It arrived, but is not what it should be.
    Broken,
    /// There is not enough room, by so many bytes.
    Full(u64),
    Disk(String),
    /// Windows cannot open the archive, or does not let it be opened.
    Closed(String),
    /// The user does not want it any more.
    Stopped,
}

impl Why {
    pub fn words(&self) -> String {
        match self {
            Why::Offline => "The connection was lost. What is there already is kept".into(),
            Why::Refused(n) => format!("The server did not send it (answer {n})"),
            Why::Broken => "What arrived was damaged, and has been thrown away".into(),
            Why::Full(n) => format!("There is not enough room on the disk. {} more are needed", amount(*n)),
            Why::Disk(e) => format!("It could not be written to the disk: {e}"),
            Why::Closed(e) => format!("It could not be unpacked: {e}"),
            Why::Stopped => "Stopped".into(),
        }
    }
}

fn disk(e: std::io::Error) -> Why {
    Why::Disk(e.to_string())
}

/// Fetch one file, and go on with it if a part of it is there. `tell` hears how much there is by now.
pub fn piece(p: &Piece, to: &Path, stop: &AtomicBool, tell: &mut dyn FnMut(u64)) -> std::result::Result<(), Why> {
    let (mut tries, mut broken, mut most) = (0, 0, 0);
    loop {
        let mut reached = 0;
        let r = attempt(p, to, tries % 2 == 0, stop, &mut |n| {
            reached = n;
            tell(n);
        });
        // As long as it gets further, there is no reason to give up.
        if reached > most + 1_000_000 {
            (most, tries) = (reached, 0);
        }
        match r {
            Err(Why::Broken) => {
                crate::log!("{} is damaged", p.url);
                let _ = std::fs::remove_file(to);
                broken += 1;
                if broken == 2 {
                    return Err(Why::Broken);
                }
            }
            Err(e @ (Why::Offline | Why::Refused(408 | 429 | 500..))) if tries < WAITS.len() => {
                crate::log!("{}: {e:?}, trying again", p.url);
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(WAITS[tries]) {
                    if stop.load(Relaxed) {
                        return Err(Why::Stopped);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                tries += 1;
            }
            r => return r,
        }
    }
}

/// Seconds from one try to the next.
const WAITS: [u64; 6] = [1, 2, 4, 8, 15, 30];
/// For how long nothing at all may come before it is tried again. Windows has limits of its own, but now and then
/// it waits forever all the same.
const PATIENCE: Duration = Duration::from_secs(40);

/// As little as this in a minute means that the server is stuck. Another one may do better.
const TRICKLE: u64 = 2_000_000;

/// What a thread that fetches something hears from the server.
enum Came {
    Status(u32),
    Data(Vec<u8>),
}

fn attempt(p: &Piece, to: &Path, proxy: bool, stop: &AtomicBool, tell: &mut dyn FnMut(u64)) -> std::result::Result<(), Why> {
    let mut file = OpenOptions::new().read(true).append(true).create(true).open(to).map_err(disk)?;
    let mut sum = Sum::new()?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut at = 0;
    if file.metadata().map_err(disk)?.len() > p.size {
        file.set_len(0).map_err(disk)?;
    }
    // What is there counts as well.
    loop {
        let n = file.read(&mut buf).map_err(disk)?;
        if n == 0 {
            break;
        }
        sum.add(&buf[..n]);
        at += n as u64;
        if stop.load(Relaxed) {
            return Err(Why::Stopped);
        }
    }
    tell(at);
    if at < p.size {
        let (url, from) = (p.url, at);
        // Nobody waits for that thread, so it does no harm if it never comes back. Without anybody to give
        // something to, it ends.
        let (give, came) = sync_channel(16);
        let run = move || listen(url, from, proxy, &give);
        std::thread::Builder::new().name("wapples-fetch".into()).spawn(run).map_err(disk)?;
        let (mut heard, mut since, mut then) = (Instant::now(), Instant::now(), at);
        while at < p.size {
            if stop.load(Relaxed) {
                return Err(Why::Stopped);
            }
            if since.elapsed() > Duration::from_secs(60) {
                let n = at.saturating_sub(then);
                if crate::log::verbose() || n < TRICKLE {
                    crate::log!("{} in the last minute", amount(n));
                }
                if n < TRICKLE {
                    return Err(Why::Offline);
                }
                (since, then) = (Instant::now(), at);
            }
            match came.recv_timeout(Duration::from_millis(100)) {
                Ok(Came::Status(206)) => {}
                Ok(Came::Status(200)) if from == 0 => {}
                // It only sends all of it.
                Ok(Came::Status(200)) => {
                    file.set_len(0).map_err(disk)?;
                    (at, sum) = (0, Sum::new()?);
                }
                Ok(Came::Status(s)) => return Err(Why::Refused(s)),
                Ok(Came::Data(new)) => {
                    file.write_all(&new).map_err(disk)?;
                    sum.add(&new);
                    at += new.len() as u64;
                    tell(at);
                }
                Err(RecvTimeoutError::Timeout) if heard.elapsed() < PATIENCE => {
                    // So that it is seen how slow it is.
                    tell(at);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {
                    crate::log!("nothing comes any more");
                    return Err(Why::Offline);
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Why::Offline),
            }
            heard = Instant::now();
        }
    }
    file.flush().map_err(disk)?;
    if at == p.size && sum.end() == p.sum {
        Ok(())
    } else {
        Err(Why::Broken)
    }
}

// ---- Asking ---------------------------------------------------------------------------------------

/// Ask for a file, and hand on what comes, until there is no more of it or nobody wants it.
fn listen(url: &str, from: u64, proxy: bool, to: &SyncSender<Came>) {
    let Some(a) = ask(url, from, proxy).ok().filter(|a| to.send(Came::Status(a.status)).is_ok()) else { return };
    let mut buf = vec![0u8; 256 * 1024];
    while matches!(a.status, 200 | 206) {
        let mut n = 0;
        let r = unsafe { WinHttpReadData(a.request.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) };
        if r.is_err() || n == 0 || to.send(Came::Data(buf[..n as usize].to_vec())).is_err() {
            return;
        }
    }
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

struct Answer {
    request: Handle,
    _server: Handle,
    _session: Handle,
    status: u32,
}

/// Ask for a file, from some byte on. Should it not work in the way in which Windows would do it, it may without
/// looking for a proxy.
fn ask(url: &str, from: u64, proxy: bool) -> std::result::Result<Answer, Why> {
    let (host, path) = url.strip_prefix("https://").and_then(|r| r.split_once('/')).ok_or(Why::Refused(0))?;
    let some = |h: *mut c_void| if h.is_null() { Err(Why::Offline) } else { Ok(Handle(h)) };
    unsafe {
        let begun = Instant::now();
        let way = if proxy { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY };
        let session = some(WinHttpOpen(w!("Wapples"), way, None, None, 0))?;
        let _ = WinHttpSetTimeouts(session.0, 15_000, 20_000, 30_000, 30_000);
        let server = some(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let path = HSTRING::from(format!("/{path}"));
        let request = some(WinHttpOpenRequest(server.0, w!("GET"), &path, None, None, null(), WINHTTP_FLAG_SECURE))?;
        if from > 0 {
            let range: Vec<u16> = format!("Range: bytes={from}-").encode_utf16().collect();
            let _ = WinHttpAddRequestHeaders(request.0, &range, WINHTTP_ADDREQ_FLAG_ADD);
        }
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(offline)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(offline)?;
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, what, None, Some(&mut status as *mut _ as _), &mut size, null_mut()).map_err(offline)?;
        if crate::log::verbose() {
            // Whoever has it may be somebody else than who was asked.
            let (mut at, mut long) = (vec![0u16; 4096], 8192u32);
            let _ = WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, Some(at.as_mut_ptr() as _), &mut long);
            let at = String::from_utf16_lossy(&at[..(long as usize / 2).min(4096)]);
            let host = at.split('/').nth(2).unwrap_or_default();
            crate::log!("{host} answers with {status} after {:.1} s", begun.elapsed().as_secs_f32());
        }
        Ok(Answer { request, _server: server, _session: session, status })
    }
}

fn offline(e: Error) -> Why {
    crate::log!("no answer: {e}");
    Why::Offline
}

// ---- Checking -------------------------------------------------------------------------------------

/// SHA-256 of something that comes bit by bit.
struct Sum(BCRYPT_HASH_HANDLE);

impl Sum {
    fn new() -> std::result::Result<Sum, Why> {
        let mut h = BCRYPT_HASH_HANDLE::default();
        let r = unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0) };
        r.ok().map_err(|e| Why::Closed(e.message())).map(|_| Sum(h))
    }
    fn add(&mut self, data: &[u8]) {
        let _ = unsafe { BCryptHashData(self.0, data, 0) };
    }
    fn end(self) -> String {
        let mut out = [0u8; 32];
        let _ = unsafe { BCryptFinishHash(self.0, &mut out, 0) };
        out.iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl Drop for Sum {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

/// The sum of a file that is already open.
pub fn sum_of(mut f: &File) -> Option<String> {
    let mut sum = Sum::new().ok()?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match f.read(&mut buf).ok()? {
            0 => return Some(sum.end()),
            n => sum.add(&buf[..n]),
        }
    }
}

/// A word that nobody can guess.
pub fn secret() -> String {
    let mut b = [0u8; 24];
    let _ = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    b.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- Unpacking ------------------------------------------------------------------------------------

/// Take what is wanted out of an archive.
pub fn unpack(p: &Piece, from: &Path, dir: &Path) -> std::result::Result<(), Why> {
    let wanted = |name: &str| match p.keep {
        Keep::Some(v) => v.iter().find(|w| name.replace('\\', "/").ends_with(w.0)).map(|w| w.1.to_string()),
        _ => Some(name.to_string()),
    };
    if p.url.ends_with(".tar.bz2") {
        let data = std::fs::read(from).map_err(disk)?;
        let tar = unpack::bunzip(&data, 1 << 30).ok_or(Why::Broken)?;
        for (name, body) in unpack::untar(&tar) {
            // None of them may lead out of the folder.
            if let Some(to) = wanted(&name).filter(|n| !n.contains("..") && !n.contains(':') && !n.starts_with(['/', '\\'])) {
                let to = dir.join(to);
                let _ = to.parent().map(std::fs::create_dir_all);
                std::fs::write(to, body).map_err(disk)?;
            }
        }
        return Ok(());
    }
    // Windows comes with programs that open all kinds of archives.
    let out = dir.join("unpacking");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).map_err(disk)?;
    use std::os::windows::process::CommandExt;
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32");
    let setup = p.url.ends_with(".msi");
    let mut c = std::process::Command::new(system.join(if setup { "msiexec.exe" } else { "tar.exe" }));
    if setup {
        // This only takes the files out of it. Nothing is installed.
        c.raw_arg(format!("/a \"{}\" /qn TARGETDIR=\"{}\"", from.display(), out.display()));
    } else {
        c.arg("-xf").arg(from).arg("-C").arg(&out);
    }
    c.creation_flags(0x0800_0000);
    let mut run = c.output();
    // While something else is being installed, it wants to be asked again later.
    for _ in 0..30 {
        if !run.as_ref().is_ok_and(|o| setup && o.status.code() == Some(1618)) {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
        run = c.output();
    }
    match run {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let words = String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("").trim().to_string();
            return Err(Why::Closed(if words.is_empty() { format!("It could not be unpacked ({})", o.status) } else { words }));
        }
        Err(e) => return Err(Why::Closed(e.to_string())),
    }
    let mut todo = vec![out.clone()];
    while let Some(d) = todo.pop() {
        if let Keep::Folder(file, name) = p.keep {
            if d.join(file).is_file() {
                let to = dir.join(name);
                let _ = std::fs::remove_dir_all(&to);
                std::fs::rename(&d, to).map_err(disk)?;
                let _ = std::fs::remove_dir_all(&out);
                return Ok(());
            }
        }
        for f in std::fs::read_dir(d).map_err(disk)?.flatten() {
            let path = f.path();
            if path.is_dir() {
                todo.push(path);
                continue;
            }
            if matches!(p.keep, Keep::Folder(..)) {
                continue;
            }
            let name = path.strip_prefix(&out).unwrap_or(&path).to_string_lossy().into_owned();
            if let Some(to) = wanted(&name) {
                // Folders inside an archive are of no use here.
                let to = dir.join(Path::new(&to).file_name().unwrap_or_default());
                let _ = std::fs::remove_file(&to);
                std::fs::rename(&path, to).map_err(disk)?;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    if matches!(p.keep, Keep::Folder(..)) {
        return Err(Why::Broken);
    }
    Ok(())
}

/// A file of which nothing more will change.
pub fn whole(f: &Path, size: u64) -> bool {
    File::open(f).and_then(|f| f.metadata()).is_ok_and(|m| m.len() == size)
}
