//! The set of open app windows, refreshed when the shell reports a change.

use super::apps::Apps;
use super::win::*;
use super::work::Workers;
use std::collections::{HashMap, HashSet};
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub pid: u32,
    pub key: String,
    pub title: String,
    pub minimized: bool,
}

#[derive(Default)]
pub struct Desk {
    /// Front to back.
    pub wins: Vec<Win>,
    /// The window being used, or 0 when the desktop itself has focus.
    pub active: isize,
    known: HashMap<isize, (u32, String)>,
    /// Windows whose program asked for them not to have a taskbar button.
    unlisted: HashSet<isize>,
}

/// How the open windows differ from the last time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    Nothing,
    /// Only in what they are called, which some programs change many times a second.
    Titles,
    Windows,
}

impl Desk {
    /// Re-read the window list, and say what is different.
    pub fn refresh(&mut self, apps: &mut Apps, work: &Workers) -> Seen {
        unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
            if is_app_window(h) {
                (*(lp.0 as *mut Vec<isize>)).push(id(h));
            }
            true.into()
        }
        let mut hs: Vec<isize> = vec![];
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut hs as *mut _ as isize));
        }
        self.unlisted.retain(|h| unsafe { IsWindow(Some(hw(*h))).as_bool() });
        hs.retain(|h| !self.unlisted.contains(h));
        let me = std::process::id();
        let mut wins = Vec::with_capacity(hs.len());
        for h in hs {
            let (pid, _) = window_pid(hw(h));
            if pid == me && class_name(hw(h)) != "WapplesSurface" {
                continue;
            }
            let key = match self.known.get(&h) {
                Some((p, k)) if *p == pid => k.clone(),
                _ => {
                    let k = if pid == me { super::apps::SETTINGS.to_string() } else { apps.identify(hw(h), pid, work) };
                    self.known.insert(h, (pid, k.clone()));
                    k
                }
            };
            wins.push(Win { hwnd: h, pid, key, title: window_text(hw(h)), minimized: unsafe { IsIconic(hw(h)).as_bool() } });
        }
        self.known.retain(|h, _| wins.iter().any(|w| w.hwnd == *h));
        let same = |(a, b): (&Win, &Win)| (a.hwnd, a.pid, &a.key, a.minimized) == (b.hwnd, b.pid, &b.key, b.minimized);
        let seen = if wins.len() != self.wins.len() || !wins.iter().zip(&self.wins).all(same) {
            Seen::Windows
        } else if wins != self.wins {
            Seen::Titles
        } else {
            Seen::Nothing
        };
        self.wins = wins;
        seen
    }

    /// A program added or removed a window's taskbar button itself.
    pub fn list(&mut self, h: isize, on: bool) {
        if on {
            self.unlisted.remove(&h);
        } else {
            self.unlisted.insert(h);
        }
    }

    /// Update the active window. Our own no-focus panels never count as switching away.
    pub fn set_active(&mut self, h: isize) -> bool {
        let root = unsafe { id(GetAncestor(hw(h), GA_ROOTOWNER)) };
        let hit = [h, root].into_iter().find(|x| self.wins.iter().any(|w| w.hwnd == *x));
        let new = match hit {
            Some(x) => x,
            None if matches!(class_name(hw(h)).as_str(), "Progman" | "WorkerW" | "WapplesDesktop") || h == 0 => 0,
            // A dialog, flyout or something else without a taskbar button: keep showing its app.
            None => {
                let (pid, _) = window_pid(hw(h));
                self.wins.iter().find(|w| w.pid == pid).map_or(self.active, |w| w.hwnd)
            }
        };
        let changed = new != self.active;
        self.active = new;
        changed
    }

    pub fn active_win(&self) -> Option<&Win> {
        self.wins.iter().find(|w| w.hwnd == self.active)
    }

    pub fn of(&self, key: &str) -> Vec<&Win> {
        self.wins.iter().filter(|w| w.key == key).collect()
    }

    /// Handles of an app's windows, front to back.
    pub fn handles(&self, key: &str) -> Vec<isize> {
        self.wins.iter().filter(|w| w.key == key).map(|w| w.hwnd).collect()
    }

    pub fn find(&self, h: isize) -> Option<&Win> {
        self.wins.iter().find(|w| w.hwnd == h)
    }
}
