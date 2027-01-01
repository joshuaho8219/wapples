//! Icons of files and programs, looked up one after the other on a thread of their own.

use crate::gfx::image::{self, Pixels};
use crate::sys::{core, shell};
use crate::ui::kit::Ui;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub struct Pics {
    map: HashMap<String, Option<ID2D1Bitmap1>>,
    /// Found, and waiting to be made into something that can be drawn.
    found: Vec<(String, Option<Pixels>)>,
    ask: Option<Sender<(String, i32)>>,
    tx: Sender<(String, Option<Pixels>)>,
    rx: Receiver<(String, Option<Pixels>)>,
    core: isize,
    /// Pictures of what is in a file, rather than its icon.
    inside: bool,
}

impl Pics {
    pub fn new(core: isize, inside: bool) -> Pics {
        let (tx, rx) = channel();
        Pics { map: HashMap::new(), found: vec![], ask: None, tx, rx, core, inside }
    }

    /// The icon of a file, in the size it is first asked for. Nothing until it has been found.
    pub fn get(&mut self, ui: &Ui, path: &str, size: f32) -> Option<ID2D1Bitmap1> {
        for (p, px) in std::mem::take(&mut self.found) {
            self.map.insert(p, px.and_then(|px| image::to_bitmap(&px, &ui.cx.gpu).ok()));
        }
        if let Some(b) = self.map.get(path) {
            return b.clone();
        }
        self.map.insert(path.into(), None);
        if !path.is_empty() {
            let n = (size * ui.c.scale()).round() as i32;
            let _ = self.ask.get_or_insert_with(|| worker(self.tx.clone(), self.core, self.inside)).send((path.into(), n));
        }
        None
    }

    /// Whether any have been found since the last time.
    pub fn poll(&mut self) -> bool {
        self.found.extend(self.rx.try_iter());
        !self.found.is_empty()
    }

    pub fn forget(&mut self, path: &str) {
        self.map.remove(path);
    }
}

fn worker(tx: Sender<(String, Option<Pixels>)>, core: isize, inside: bool) -> Sender<(String, i32)> {
    let (ask, todo) = channel::<(String, i32)>();
    std::thread::spawn(move || {
        unsafe {
            use windows::Win32::System::Com::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        while let Ok((p, n)) = todo.recv() {
            let px = if inside { shell::thumbnail(&p, n) } else { shell::icon_pixels(&shell::IconSource::Item(p.clone()), n) };
            if tx.send((p, px)).is_err() {
                return;
            }
            core::wake(core);
        }
    });
    ask
}
