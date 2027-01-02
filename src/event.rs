//! Input and system events.
//!
//! Window procedures never touch application state. They translate messages into `Ev`s on a
//! thread-local queue, and the main loop handles them afterwards. A call such as `SetWindowPos`
//! that re-enters a window procedure therefore can never find state half-updated.

use crate::logic::taskbutton::Change;
use crate::logic::traywire::NotifyMessage;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Left,
    Right,
    Middle,
    /// The extra buttons on the side of some mice.
    Back,
    Ahead,
}

#[derive(Clone, Debug)]
pub enum Ev {
    // Pointer positions are client pixels of the window that received them.
    Move(i32, i32),
    Leave,
    Down(Btn, i32, i32),
    Up(Btn, i32, i32),
    Double(i32, i32),
    Wheel(f32, i32, i32),
    Key {
        vk: u32,
        down: bool,
    },
    Char(char),
    Active(bool),
    Dpi(u32),
    /// The window was dragged to a new screen position.
    Moved(i32, i32),
    /// The window has a new size, or was maximised or restored.
    Resized,
    /// Something was chosen from the window's own menu.
    Command(u32),
    /// What the window shows has changed on disk.
    Changed,
    /// Another copy of the program passed on what it was asked to do.
    Request(u32, String),
    Close,
    Paint,
    /// Files dragged from another program.
    DragOver(i32, i32),
    DragLeave,
    Drop(i32, i32, Vec<String>),
    /// Something was let go at this point on screen, and the shell is seeing to it if need be.
    Landed(i32, i32),

    // Delivered to the core window.
    Hotkey(i32),
    Shell {
        code: u32,
        hwnd: isize,
    },
    WinEvent {
        event: u32,
        hwnd: isize,
    },
    AppBar {
        which: u32,
        code: u32,
    },
    Tray(NotifyMessage),
    /// A program changed something about a window's taskbar button.
    Button {
        hwnd: isize,
        change: Change,
    },
    TaskbarCreated,
    DisplayChange,
    SettingChange(String),
    Power(u32),
    SessionLock(bool),
    EndSession,
    /// A worker thread has replies waiting.
    Wake,
    /// Another instance was started with a command.
    Ipc(u32),
    /// While a menu or panel is open: a click or key anywhere on the system.
    OutsideClick(i32, i32),
    GrabbedKey(u32),
    /// A key went to the active app while a panel is open.
    PassedKey,
}

/// Keys held down along with a key or a click: Alt 1, Ctrl 2, Shift 4, Win 8.
pub type Held = u32;

thread_local! {
    static QUEUE: RefCell<VecDeque<(isize, Ev, Option<Held>)>> = const { RefCell::new(VecDeque::new()) };
    static HELD: Cell<Option<Held>> = const { Cell::new(None) };
    static EVERY: Cell<bool> = const { Cell::new(false) };
}

/// Whether every step that the pointer takes is wanted, as for drawing with it.
pub fn every_step(on: bool) {
    EVERY.set(on);
}

pub fn push(hwnd: isize, ev: Ev) {
    push_held(hwnd, ev, None);
}

/// The keys that were held while the event being dealt with happened. By now they may have been let go.
pub fn held() -> Option<Held> {
    HELD.get()
}

pub fn push_held(hwnd: isize, ev: Ev, held: Option<Held>) {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        // Collapse runs of pointer moves: only the latest position matters.
        if let (Ev::Move(..) | Ev::DragOver(..), Some((h, last, _))) = (&ev, q.back_mut()) {
            if *h == hwnd && std::mem::discriminant(last) == std::mem::discriminant(&ev) && !EVERY.get() {
                *last = ev;
                return;
            }
        }
        q.push_back((hwnd, ev, held));
    });
}

pub fn pop() -> Option<(isize, Ev)> {
    let e = QUEUE.with(|q| q.borrow_mut().pop_front());
    HELD.set(e.as_ref().and_then(|e| e.2));
    e.map(|e| (e.0, e.1))
}

/// Something has been queued and not dealt with yet.
pub fn waiting() -> bool {
    QUEUE.with(|q| !q.borrow().is_empty())
}

/// Named one-shot timers, checked by the main loop. Nothing ticks unless something is pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tick {
    Clock,
    /// Look again at where desktop icons may go.
    Desktop,
    DockLabel,
    DockHide,
    PreviewOpen,
    PreviewClose,
    WindowsChanged,
    /// Something may have been put on the desktop, such as a widget or a wallpaper that moves.
    Widgets,
    Overlap,
    TaskbarRecheck,
    /// See whether Explorer has shown its taskbar again while it started.
    TaskbarAgain,
    /// See whether Explorer's taskbar has come in front of the stand-in that receives tray icons.
    TrayFirst,
    Edges,
    SubmenuOpen,
    SaveSettings,
    SearchFiles,
    IndexApps,
    CaretBlink,
    Trim,
    TrashPoll,
    /// See whether there is still a reason to watch what is behind the glass.
    Watch,
    Backdrop,
    /// See whether glass can go back to the best way of watching what is behind it.
    Glass,
    DisplaySettled,
    MediaPoll,
    HotCorner,
    TrayIcons,
    TrayPictures,
    Titles,
    BarTip,
    Apply,
    Peek,
    FilesReload,
    FilesFind,
    FilesRename,
    /// An app has something to show that nothing else would bring up.
    Again,
    /// A card about AirPods has been there for long enough.
    Card,
    /// An alarm or a timer of the Clock is due, or it is time to look when the next one is.
    Alarm,
}

#[derive(Default)]
pub struct Timers {
    list: Vec<(f64, Tick)>,
}

impl Timers {
    /// Schedule (or reschedule) `t` to fire at absolute time `at`.
    pub fn set(&mut self, t: Tick, at: f64) {
        self.cancel(t);
        self.list.push((at, t));
    }
    pub fn cancel(&mut self, t: Tick) {
        self.list.retain(|(_, x)| *x != t);
    }
    /// The time `t` is set to fire at.
    pub fn at(&self, t: Tick) -> Option<f64> {
        self.list.iter().find(|(_, x)| *x == t).map(|(a, _)| *a)
    }
    pub fn pending(&self, t: Tick) -> bool {
        self.list.iter().any(|(_, x)| *x == t)
    }
    pub fn next(&self) -> Option<f64> {
        self.list.iter().map(|(a, _)| *a).min_by(f64::total_cmp)
    }
    pub fn due(&mut self, now: f64) -> Vec<Tick> {
        let mut out: Vec<(f64, Tick)> = self.list.iter().copied().filter(|(a, _)| *a <= now).collect();
        self.list.retain(|(a, _)| *a > now);
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(_, t)| t).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_collapse_but_clicks_do_not() {
        push(1, Ev::Move(1, 1));
        push(1, Ev::Move(2, 2));
        push(1, Ev::Down(Btn::Left, 2, 2));
        push(1, Ev::Move(3, 3));
        push(2, Ev::Move(4, 4));
        let mut got = vec![];
        while let Some(e) = pop() {
            got.push(e);
        }
        assert_eq!(got.len(), 4);
        assert!(matches!(got[0], (1, Ev::Move(2, 2))));
        assert!(matches!(got[1], (1, Ev::Down(..))));
    }

    #[test]
    fn timers_fire_once_in_order() {
        let mut t = Timers::default();
        t.set(Tick::Clock, 5.0);
        t.set(Tick::Trim, 3.0);
        t.set(Tick::Clock, 4.0);
        assert_eq!(t.next(), Some(3.0));
        assert_eq!(t.due(10.0), vec![Tick::Trim, Tick::Clock]);
        assert_eq!(t.next(), None);
    }
}
