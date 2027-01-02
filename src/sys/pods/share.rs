//! Lets every process of ours know how the AirPods are doing. Only the one with the dock looks after them. It puts
//! what it knows into memory that all of them can read.

use crate::logic::pods::state::{Order, Pods};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;

const NAME: PCWSTR = w!("Local\\Wapples.Pods");
const SIZE: usize = 128 * 1024;
/// How many times it has been written to, which is odd while that is going on, and how long the text is.
const HEAD: usize = 8;

struct View {
    map: HANDLE,
    at: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl View {
    fn of(map: HANDLE, access: FILE_MAP) -> Option<View> {
        let at = unsafe { MapViewOfFile(map, access, 0, 0, SIZE) };
        let v = View { map, at };
        (!v.at.Value.is_null()).then_some(v)
    }

    fn count(&self) -> &std::sync::atomic::AtomicU32 {
        unsafe { &*(self.at.Value as *const _) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            if !self.at.Value.is_null() {
                let _ = UnmapViewOfFile(self.at);
            }
            let _ = CloseHandle(self.map);
        }
    }
}

/// For the one that knows.
pub struct Board(View);

// It is only ever written to by the thread that looks after the AirPods.
unsafe impl Send for Board {}

impl Board {
    pub fn new() -> Option<Board> {
        let map = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SIZE as u32, NAME) }.ok()?;
        View::of(map, FILE_MAP_WRITE).map(Board)
    }

    pub fn write(&self, p: &Pods) {
        use std::sync::atomic::Ordering::SeqCst;
        let Ok(s) = serde_json::to_vec(p) else { return };
        if s.len() > SIZE - HEAD {
            return;
        }
        let v = &self.0;
        v.count().fetch_add(1, SeqCst);
        unsafe {
            let at = v.at.Value as *mut u8;
            (at.add(4) as *mut u32).write_volatile(s.len() as u32);
            std::ptr::copy_nonoverlapping(s.as_ptr(), at.add(HEAD), s.len());
        }
        v.count().fetch_add(1, SeqCst);
    }
}

/// How they are doing, for everybody else. None while nobody looks after them.
pub fn read() -> Option<Pods> {
    use std::sync::atomic::Ordering::SeqCst;
    let map = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, NAME) }.ok()?;
    let v = View::of(map, FILE_MAP_READ)?;
    for _ in 0..50 {
        let before = v.count().load(SeqCst);
        let text = unsafe {
            let at = v.at.Value as *const u8;
            let n = (at.add(4) as *const u32).read_volatile() as usize;
            std::slice::from_raw_parts(at.add(HEAD), n.min(SIZE - HEAD)).to_vec()
        };
        if before % 2 == 0 && before > 0 && v.count().load(SeqCst) == before {
            return serde_json::from_slice(&text).ok();
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    None
}

/// Hear of it whenever they are doing differently, for as long as `tell` wants to.
pub fn watch(tell: impl Fn(Pods) -> bool + Send + 'static) {
    use std::sync::atomic::Ordering::SeqCst;
    let run = move || {
        let (mut view, mut last) = (None, 0);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let now = view.as_ref().map_or(0, |v: &View| v.count().load(SeqCst));
            if view.is_none() {
                // There is nothing to see until somebody looks after them.
                let map = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, NAME) }.ok();
                view = map.and_then(|m| View::of(m, FILE_MAP_READ));
            } else if now != last {
                last = now;
                if read().is_some_and(|p| !tell(p)) {
                    return;
                }
            }
        }
    };
    let _ = std::thread::Builder::new().name("wapples-pods".into()).stack_size(256 * 1024).spawn(run);
}

/// Ask for something.
pub fn ask(o: &Order) -> bool {
    serde_json::to_string(o).is_ok_and(|s| crate::sys::core::ask_main(crate::app::ipc::PODS, &s))
}

/// What `wapples --airpods` is asked for. Returns what to say, and whether it worked.
pub fn command(args: &[String]) -> (String, bool) {
    use crate::logic::pods::aap::Mode;
    use crate::sys::pc::bluetooth;
    let what = args.first().map_or("", |s| s.as_str());
    if what == "pair" {
        // Those that wait for it close by.
        let name = args.get(1).map_or("airpods", |s| s.as_str()).to_lowercase();
        let Some(search) = bluetooth::Search::start(|| {}) else { return ("There is no Bluetooth.".into(), false) };
        for _ in 0..90 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Some(d) = search.found().into_iter().find(|d| d.name.to_lowercase().contains(&name)) {
                drop(search);
                let r = bluetooth::pair(&d.id, |_| Some(String::new()));
                return match r {
                    Ok(()) => (format!("{} can be used from now on.", d.name), true),
                    Err(e) => (format!("{}: {e}", d.name), false),
                };
            }
        }
        return ("None were found. Open their case, and hold its button until the light flashes white.".into(), false);
    }
    let Some(all) = read() else { return ("Wapples does not run, or does not look after AirPods.".into(), false) };
    if what == "json" {
        return (serde_json::to_string_pretty(&all).unwrap_or_default(), true);
    }
    // For tests: an order as it goes from one process to another.
    if what.starts_with(['{', '"']) {
        return match serde_json::from_str::<Order>(what) {
            Ok(o) => (String::new(), ask(&o)),
            Err(e) => (e.to_string(), false),
        };
    }
    let Some(p) = all.first() else { return ("No AirPods are paired with this PC.".into(), false) };
    let mode = |m: Mode| {
        let able = p.ready() && p.modes(true).contains(&m);
        (if able { String::new() } else { format!("{} cannot do that at the moment.", p.name) }, able && ask(&Order::Mode(p.address, m)))
    };
    match what {
        "" => (all.pairs.iter().map(|p| p.words()).collect::<Vec<_>>().join("\n"), true),
        "connect" => (String::new(), ask(&Order::Connect(p.address))),
        "disconnect" => (String::new(), ask(&Order::Disconnect(p.address))),
        "off" => mode(Mode::Off),
        "transparency" => mode(Mode::Transparent),
        "adaptive" => mode(Mode::Adaptive),
        "cancellation" => mode(Mode::Cancel),
        _ => ("That is not something to do with AirPods. See wapples --help.".into(), false),
    }
}
