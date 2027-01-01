//! The set of open app windows, refreshed when the shell reports a change.

use super::apps::Apps;
use super::win::*;
use super::work::Workers;
use crate::geom::IRect;
use crate::logic::desk::makes_widgets;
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
    /// Everything else of other programs that shows something, such as widgets.
    pub others: Vec<(isize, IRect)>,
    /// Those among them that belong to the desktop, where icons have to make room for them.
    pub skins: Vec<IRect>,
    /// The desktop has a background that may move.
    pub alive: bool,
    /// Somebody keeps all of this up to date.
    pub kept: bool,
    known: HashMap<isize, (u32, String)>,
    /// Whether the program with this number makes widgets.
    makers: HashMap<u32, bool>,
    /// Windows whose program asked for them not to have a taskbar button.
    unlisted: HashSet<isize>,
}

/// Where a window without a taskbar button shows something, if it does.
fn shows(h: HWND) -> Option<IRect> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || window_pid(h).0 == std::process::id() {
            return None;
        }
        let r = window_rect(h);
        let whole = r.w() >= GetSystemMetrics(SM_CXSCREEN) * 9 / 10 && r.h() >= GetSystemMetrics(SM_CYSCREEN) * 9 / 10;
        // Overlays for games lie over everything all the time, mostly with nothing on them.
        if r.w() < 8 || r.h() < 8 || (whole && ex_style(h) & (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 != 0) || is_cloaked(h) {
            return None;
        }
        let c = class_name(h);
        let shell = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "WapplesSurface", "WapplesDesktop"];
        (!shell.contains(&c.as_str())).then_some(r)
    }
}

/// Whether a window of this size can be a widget. Some fill the screen with next to nothing, which is no
/// reason for icons to go anywhere.
fn fits_widget(r: &IRect) -> bool {
    let (w, t) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    r.w() >= 24 && r.h() >= 24 && (r.w() as i64 * r.h() as i64 * 2) < w as i64 * t as i64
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
            let found = &mut *(lp.0 as *mut (Vec<isize>, Vec<(isize, IRect)>));
            if is_app_window(h) {
                found.0.push(id(h));
            } else if let Some(r) = shows(h) {
                found.1.push((id(h), r));
            }
            true.into()
        }
        let mut found: (Vec<isize>, Vec<(isize, IRect)>) = Default::default();
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
        }
        let mut hs = found.0;
        self.others = found.1;
        // Those of Rainmeter are in front of everything while "Show desktop" is on, so that says nothing.
        let (makers, mut there) = (&mut self.makers, HashSet::new());
        let mut skin = |h: HWND| {
            let pid = window_pid(h).0;
            there.insert(pid);
            class_name(h) == "RainmeterMeterWindow"
                || *makers.entry(pid).or_insert_with(|| process_path(pid).is_some_and(|p| makes_widgets(&p)))
        };
        self.skins = self.others.iter().filter(|o| fits_widget(&o.1) && skin(hw(o.0))).map(|o| o.1).collect();
        self.makers.retain(|p, _| there.contains(p));
        self.alive = super::desktop::alive();
        self.kept = true;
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

    /// A window has moved. Returns false if it is none of those that matter.
    pub fn moved(&mut self, h: isize) -> bool {
        if let Some(o) = self.others.iter_mut().find(|o| o.0 == h) {
            o.1 = window_rect(hw(h));
            return true;
        }
        h == self.active || self.wins.iter().any(|w| w.hwnd == h)
    }

    /// Every window there is something to see of.
    pub fn all(&self) -> impl Iterator<Item = isize> + '_ {
        self.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).chain(self.others.iter().map(|o| o.0))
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
