//! The Finder's background work, on three threads: one reads folders, one draws pictures, and one
//! searches. A slow disk or thumbnail then only ever holds up its own kind.

use crate::gfx::{image, Gpu};
use crate::logic::files::*;
use crate::logic::pixels::Pixels;
use crate::sys::folder::{self, Place};
use crate::sys::picture;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::*;
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

pub enum Ask {
    /// Read a folder for one column of one window.
    List {
        win: isize,
        col: usize,
        gen: u32,
        place: String,
        hidden: bool,
    },
    /// Fill in the sidebar.
    Places,
    Free(isize, String),
}

pub enum Tell {
    Listed {
        win: isize,
        col: usize,
        gen: u32,
        result: Result<folder::Listing, String>,
    },
    Favorites(Vec<Place>),
    Locations(Vec<Place>),
    Free(isize, Option<u64>),
    Found {
        win: isize,
        gen: u32,
        entries: Vec<Entry>,
        done: bool,
    },
    Picture {
        key: String,
        size: u32,
        px: Pixels,
    },
    /// A change asked for by a window has been made, or not. The path is something to show for it.
    Changed {
        win: isize,
        ok: bool,
        show: Option<String>,
        then_rename: bool,
    },
}

/// Pictures still to be drawn. The newest request is served first: it is for what is on screen now.
#[derive(Default)]
struct Pile {
    list: Mutex<Vec<(String, u32, Entry)>>,
    bell: Condvar,
    /// Nobody is waiting for pictures any more.
    over: AtomicBool,
}

pub struct Workers {
    reader: Sender<Ask>,
    pile: Arc<Pile>,
    tx: Sender<Tell>,
    rx: Receiver<Tell>,
    core: isize,
    /// The newest search. Older ones notice, and give up.
    search: Arc<AtomicU32>,
}

fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).stack_size(1024 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        f();
        unsafe { CoUninitialize() };
    });
}

impl Workers {
    pub fn new(core: isize) -> Workers {
        let (tx, rx) = channel();
        let (reader, asks) = channel::<Ask>();
        let say = tx.clone();
        thread("finder-read", move || {
            let tell = |t: Tell| {
                let _ = say.send(t);
                crate::sys::core::wake(core);
            };
            while let Ok(a) = asks.recv() {
                match a {
                    Ask::List { win, col, gen, place, hidden } => {
                        tell(Tell::Listed { win, col, gen, result: folder::list(&place, hidden) })
                    }
                    Ask::Places => {
                        tell(Tell::Favorites(folder::favorites()));
                        // Network drives that are switched off can take a while to say so.
                        let say = say.clone();
                        thread("finder-drives", move || {
                            let _ = say.send(Tell::Locations(folder::locations()));
                            crate::sys::core::wake(core);
                        });
                    }
                    Ask::Free(win, p) => tell(Tell::Free(win, folder::free_space(&p))),
                }
            }
        });
        let pile = Arc::new(Pile::default());
        let (mine, say) = (pile.clone(), tx.clone());
        thread("finder-draw", move || loop {
            let (key, size, entry) = {
                let mut l = mine.list.lock().unwrap();
                while l.is_empty() {
                    if mine.over.load(Ordering::Relaxed) {
                        return;
                    }
                    l = mine.bell.wait(l).unwrap();
                }
                l.pop().unwrap()
            };
            let px = picture::of(&entry, size);
            if say.send(Tell::Picture { key, size, px }).is_err() {
                return;
            }
            crate::sys::core::wake(core);
        });
        Workers { reader, pile, tx, rx, core, search: Arc::default() }
    }

    pub fn ask(&self, a: Ask) {
        let _ = self.reader.send(a);
    }

    pub fn poll(&self) -> Option<Tell> {
        self.rx.try_recv().ok()
    }

    /// For telling the main loop something from a thread started elsewhere.
    pub fn teller(&self) -> impl Fn(Tell) + Send + 'static {
        let (tx, core) = (self.tx.clone(), self.core);
        move |t| {
            let _ = tx.send(t);
            crate::sys::core::wake(core);
        }
    }

    /// Have a file's picture drawn.
    pub fn draw(&self, key: String, size: u32, e: &Entry) {
        self.pile.list.lock().unwrap().push((key, size, e.clone()));
        self.pile.bell.notify_one();
    }

    pub fn stop_search(&self) {
        self.search.fetch_add(1, Ordering::Relaxed);
    }

    /// Look for names in a folder and everything below it, reporting as it goes.
    pub fn find(&self, win: isize, gen: u32, place: String, text: String) {
        let (turn, latest) = (self.search.fetch_add(1, Ordering::Relaxed) + 1, self.search.clone());
        let tell = self.teller();
        thread("finder-search", move || {
            const MOST: usize = 2000;
            let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
            let mut left = std::collections::VecDeque::from([(place, 0)]);
            let (mut batch, mut total, mut told) = (vec![], 0, std::time::Instant::now());
            while let Some((dir, depth)) = left.pop_front() {
                if latest.load(Ordering::Relaxed) != turn || total >= MOST {
                    break;
                }
                let Ok(l) = folder::list(&dir, false) else { continue };
                for e in l.entries {
                    let name = e.name.to_lowercase();
                    if depth < 24 && e.class == Class::Folder && folder::is_path(&e.path) {
                        left.push_back((e.path.clone(), depth + 1));
                    }
                    if words.iter().all(|w| name.contains(w)) {
                        total += 1;
                        batch.push(e);
                    }
                }
                if !batch.is_empty() && told.elapsed().as_millis() > 120 {
                    told = std::time::Instant::now();
                    tell(Tell::Found { win, gen, entries: std::mem::take(&mut batch), done: false });
                }
            }
            if latest.load(Ordering::Relaxed) == turn {
                tell(Tell::Found { win, gen, entries: batch, done: true });
            }
        });
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.stop_search();
        self.pile.over.store(true, Ordering::Relaxed);
        let mut l = self.pile.list.lock().unwrap();
        l.clear();
        self.pile.bell.notify_all();
    }
}

/// Pictures ready to draw, and requests for the ones that are not.
#[derive(Default)]
pub struct Pictures {
    have: HashMap<(String, u32), (ID2D1Bitmap1, u32)>,
    asked: HashSet<(String, u32)>,
    clock: u32,
}

impl Pictures {
    /// A file's picture at a size in pixels, if it has been drawn yet.
    pub fn get(&mut self, w: &Workers, e: &Entry, size: u32) -> Option<ID2D1Bitmap1> {
        let k = (picture::key(e), size);
        self.clock += 1;
        if let Some(p) = self.have.get_mut(&k) {
            p.1 = self.clock;
            return Some(p.0.clone());
        }
        if self.asked.insert(k.clone()) {
            let mut l = w.pile.list.lock().unwrap();
            // Far more waiting than fit on a screen means that most were only scrolled past.
            if l.len() > 400 {
                for (key, size, _) in l.drain(..200) {
                    self.asked.remove(&(key, size));
                }
            }
            l.push((k.0, size, e.clone()));
            w.pile.bell.notify_one();
        }
        None
    }

    pub fn arrived(&mut self, gpu: &Gpu, key: String, size: u32, px: &Pixels) {
        if let Ok(b) = image::to_bitmap(px, gpu) {
            self.have.insert((key, size), (b, self.clock));
        }
        const MOST: usize = 700;
        if self.have.len() > MOST {
            let mut ages: Vec<u32> = self.have.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let cut = ages[MOST / 4];
            self.have.retain(|_, v| v.1 > cut);
            let have = &self.have;
            self.asked.retain(|k| have.contains_key(k));
        }
    }

    /// The bin fills up and empties, and its picture with it.
    pub fn forget(&mut self, key: &str) {
        self.have.retain(|k, _| k.0 != key);
        self.asked.retain(|k| k.0 != key);
    }
}

/// Something that runs a loop of its own, left until nothing else is in the middle of anything.
pub enum Todo {
    Drag { win: isize, paths: Vec<String> },
    Menu { win: isize, about: folder::About, at: (i32, i32) },
    Verb { win: isize, about: folder::About, verb: String },
    Undo { win: isize },
}
