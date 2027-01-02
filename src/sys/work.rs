//! Background workers. Two threads sleep on channels until given something to do: one for shell
//! items (which want a single-threaded apartment) and one for everything else.

use super::jumplist::Section;
use super::services::*;
use super::shell::{self, IconSource, InstalledApp};
use super::wall::{WallJob, WallResult};
use crate::ctx::Cmd;
use crate::geom::IRect;
use crate::logic::icons::{finished, Drawn};
use crate::logic::pixels::Pixels;
use crate::logic::pods::state::{Card, Pods};
use crate::logic::tile;
use crate::settings::{IconStyle, Pin};
use std::sync::mpsc::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

pub enum Job {
    IndexApps,
    ImportPins,
    Icon {
        key: String,
        sources: Vec<IconSource>,
        /// Drawn by Wapples instead of taken from the app.
        art: Option<Drawn>,
        sizes: Vec<u32>,
        style: IconStyle,
        dark: bool,
    },
    /// The product name of an executable.
    Name {
        key: String,
        path: String,
    },
    TrashInfo,
    Preview {
        gen: u32,
        path: String,
        w: u32,
        h: u32,
    },
    Wallpaper(Vec<WallJob>),
    Files {
        gen: u32,
        query: String,
    },
    Brightness(Option<f32>),
    Radios(Option<(RadioWhich, bool)>),
    Media(MediaCmd),
}

pub enum Reply {
    Apps(Vec<InstalledApp>),
    Pins(Vec<Pin>),
    Icon {
        key: String,
        tiles: Vec<Pixels>,
    },
    Name {
        key: String,
        name: String,
    },
    Trash(i64),
    JumpList {
        key: String,
        sections: Vec<Section>,
    },
    Preview {
        gen: u32,
        content: PreviewContent,
    },
    Wallpaper(Vec<WallResult>),
    Files {
        gen: u32,
        hits: Vec<FileHit>,
    },
    Brightness(Option<f32>),
    Radios(Radios),
    Media(Option<Media>),
    AudioChanged,
    AudioDeviceChanged,
    NetworkChanged,
    /// The pointer rested on a window's green button, which is at this place on screen.
    Tile {
        hwnd: isize,
        at: IRect,
    },
    /// Commands from a thread that has something to show.
    Do(Vec<Cmd>),
    /// One of our own windows got or lost the keyboard, which Windows does not tell us.
    Focus,
    /// There is a new picture of what is behind some glass, or there can be none for now.
    LiveFrame,
    /// Whether the best way of getting such pictures works again.
    LiveBack(bool),
    /// How the AirPods are doing.
    Pods(Box<Pods>),
    Card(Card),
}

pub enum PreviewContent {
    Image { px: Pixels, full: (u32, u32), info: String },
    Text { text: String, info: String },
    Icon { px: Option<Pixels>, info: String },
}

pub struct Workers {
    shell: Sender<Job>,
    misc: Sender<Job>,
    pub tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

impl Workers {
    pub fn new(core: isize) -> Workers {
        let (tx, rx) = channel();
        let start = |name: &str, apartment: COINIT| -> Sender<Job> {
            let (jt, jr) = channel::<Job>();
            let out = tx.clone();
            std::thread::Builder::new()
                .name(name.into())
                .stack_size(512 * 1024)
                .spawn(move || unsafe {
                    let _ = CoInitializeEx(None, apartment);
                    // Never compete with whatever the user is actually doing.
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    let mut held: Option<Job> = None;
                    while let Some(mut j) = held.take().or_else(|| jr.recv().ok()) {
                        // While dragging a slider or typing, only the newest request matters.
                        while let Ok(next) = jr.try_recv() {
                            if supersedes(&next, &j) {
                                j = next;
                            } else {
                                held = Some(next);
                                break;
                            }
                        }
                        if let Some(r) = run(j) {
                            if out.send(r).is_err() {
                                break;
                            }
                            super::core::wake(core);
                        }
                    }
                })
                .expect("worker thread");
            jt
        };
        let shell = start("wapples-shell", COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let misc = start("wapples-misc", COINIT_MULTITHREADED);
        Workers { shell, misc, tx, rx }
    }

    pub fn send(&self, j: Job) {
        let to = match j {
            Job::IndexApps | Job::ImportPins | Job::Icon { .. } | Job::Name { .. } | Job::TrashInfo | Job::Preview { .. } => &self.shell,
            _ => &self.misc,
        };
        let _ = to.send(j);
    }

    pub fn poll(&self) -> Option<Reply> {
        self.rx.try_recv().ok()
    }
}

fn supersedes(new: &Job, old: &Job) -> bool {
    matches!(
        (new, old),
        (Job::Brightness(Some(_)), Job::Brightness(_))
            | (Job::Files { .. }, Job::Files { .. })
            | (Job::Preview { .. }, Job::Preview { .. })
            | (Job::Wallpaper(_), Job::Wallpaper(_))
            | (Job::TrashInfo, Job::TrashInfo)
    )
}

fn run(j: Job) -> Option<Reply> {
    Some(match j {
        Job::IndexApps => Reply::Apps(shell::installed_apps()),
        Job::ImportPins => Reply::Pins(shell::taskbar_pins()),
        Job::Icon { key, art: Some(d), sizes, style, dark, .. } => {
            Reply::Icon { key, tiles: sizes.iter().map(|&n| finished(d, n, style, dark)).collect() }
        }
        Job::Icon { key, sources, sizes, style, dark, .. } => {
            let px = sources.iter().find_map(|s| shell::icon_pixels(s, 256));
            let backing = px.is_none().then(|| tile::Backing::tinted(tile::hue_for(&key)));
            let mut b = Some(backing);
            let tiles = sizes
                .iter()
                .map(|&n| {
                    let bk = b.take().flatten().or_else(|| px.is_none().then(|| tile::Backing::tinted(tile::hue_for(&key))));
                    tile::compose(px.as_ref(), n, style, dark, bk)
                })
                .collect();
            Reply::Icon { key, tiles }
        }
        Job::Name { key, path } => Reply::Name { name: shell::file_description(&path)?, key },
        Job::TrashInfo => Reply::Trash(shell::trash_info().0),
        Job::Preview { gen, path, w, h } => Reply::Preview { gen, content: super::preview::load(&path, w, h) },
        Job::Wallpaper(jobs) => Reply::Wallpaper(
            jobs.iter()
                .filter_map(|j| match super::wall::load(j) {
                    Ok(r) => Some(r),
                    Err(e) => {
                        crate::log!("wallpaper: {e}");
                        None
                    }
                })
                .collect(),
        ),
        Job::Files { gen, query } => Reply::Files { gen, hits: find_files(&query) },
        Job::Brightness(v) => Reply::Brightness(brightness(v)),
        Job::Radios(v) => Reply::Radios(radios(v)),
        Job::Media(c) => Reply::Media(media(c)),
    })
}
