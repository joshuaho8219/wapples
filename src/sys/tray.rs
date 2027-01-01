//! Hosting notification-area icons.
//!
//! Programs deliver tray icons by finding a window of class `Shell_TrayWnd` and sending it a
//! structure. We create one ahead of Explorer's, take a copy of each message, and pass the
//! original on. Explorer therefore always holds the full set, and stopping costs nothing.

use super::win::*;
use crate::event::{push, Ev};
use crate::geom::{irect, IRect};
use crate::gfx::image;
use crate::logic::pixels::Pixels;
use crate::logic::traywire::{self as wire, NotifyMessage};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct TrayIcon {
    pub hwnd: u32,
    pub id: u32,
    pub guid: Option<[u8; 16]>,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    pub hidden: bool,
    pub image: Option<Pixels>,
    /// Bumped whenever the picture changes, so cached bitmaps can be refreshed.
    pub stamp: u32,
}

impl TrayIcon {
    fn same(&self, hwnd: u32, id: u32, guid: &Option<[u8; 16]>) -> bool {
        match (guid, &self.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.hwnd == hwnd && self.id == id,
        }
    }
}

/// What a message from another program means for the menu bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News {
    Nothing,
    /// An icon looks different.
    Picture,
    /// There are other icons than before.
    Icons,
}

pub struct TrayHost {
    hwnd: HWND,
    pub icons: Vec<TrayIcon>,
}

thread_local! {
    static CORE: RefCell<isize> = const { RefCell::new(0) };
    /// Screen rects of the icons we draw, for programs that ask where theirs is.
    static RECTS: RefCell<Vec<(u32, u32, [u8; 16], IRect)>> = const { RefCell::new(vec![]) };
    static PICTURES: RefCell<Vec<(u32, u32, Pixels)>> = const { RefCell::new(vec![]) };
}

static HOST: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    /// The menu bar, reported to programs that ask where the taskbar is.
    static BAR: Cell<IRect> = const { Cell::new(irect(0, 0, 0, 0)) };
}

pub fn set_bar(r: IRect) {
    BAR.set(r);
}

thread_local! {
    /// Set while asking Explorer for something on our own behalf.
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

/// Run something that must reach Explorer's tray window rather than ours, by stepping behind it.
/// Does nothing while Explorer is not running, as after a crash or early at login: the request
/// would arrive at our own window, which would pass it on to itself without end.
pub fn direct<T>(f: impl FnOnce() -> T) -> Option<T> {
    super::taskbar::explorer_tray()?;
    let h = hw(HOST.load(Relaxed));
    let place = |after: HWND| unsafe {
        if !h.is_invalid() {
            let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        }
    };
    place(HWND_BOTTOM);
    let before = ASKING.replace(true);
    let r = f();
    ASKING.set(before);
    place(HWND_TOPMOST);
    Some(r)
}

/// Another program wants to reserve a screen edge or query the taskbar. Its request cannot simply be
/// passed along, because the shared memory for the answer was set up for this process, so make the
/// call for it and put the answer where it expects to find it.
fn serve_appbar(q: &wire::AppBarRequest) -> isize {
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hw(q.hwnd as isize),
        uCallbackMessage: q.callback,
        uEdge: q.edge,
        rc: RECT { left: q.rect[0], top: q.rect[1], right: q.rect[2], bottom: q.rect[3] },
        lParam: LPARAM(q.lparam as isize),
    };
    let bar = BAR.get();
    let r = if q.message == ABM_GETTASKBARPOS && !bar.is_empty() {
        d.uEdge = ABE_TOP;
        d.rc = bar.into();
        1
    } else {
        direct(|| unsafe { SHAppBarMessage(q.message, &mut d) }).unwrap_or(0)
    };
    if q.shared != 0 {
        unsafe {
            let h = HANDLE(q.shared as usize as *mut _);
            let p = SHLockShared(h, q.process) as *mut u8;
            if !p.is_null() {
                let out = std::slice::from_raw_parts_mut(p, wire::APPBAR_SHARED);
                wire::write_appbar_answer(out, d.uEdge, [d.rc.left, d.rc.top, d.rc.right, d.rc.bottom]);
                let _ = SHUnlockShared(p as _);
            }
        }
    }
    r as isize
}

pub fn set_rects(v: Vec<(u32, u32, [u8; 16], IRect)>) {
    RECTS.with(|r| *r.borrow_mut() = v);
}

impl TrayHost {
    pub fn new(core: HWND) -> Result<TrayHost> {
        CORE.with(|c| *c.borrow_mut() = id(core));
        unsafe {
            let inst = crate::ui::window::instance();
            for (name, p) in [(w!("Shell_TrayWnd"), tray_proc as WndProc), (w!("TrayNotifyWnd"), plain_proc as WndProc)] {
                let wc = WNDCLASSW { lpfnWndProc: Some(p), hInstance: inst, lpszClassName: name, ..Default::default() };
                RegisterClassW(&wc);
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Shell_TrayWnd"),
                w!(""),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst),
                None,
            )?;
            let _ =
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("TrayNotifyWnd"), None, WS_CHILD, 0, 0, 0, 0, Some(hwnd), None, Some(inst), None);
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
            if let Err(e) = super::taskband::attach(hwnd, core) {
                crate::log!("badges and progress are unavailable: {e}");
            }
            HOST.store(id(hwnd), Relaxed);
            let h = TrayHost { hwnd, icons: vec![] };
            h.stay_first();
            Ok(h)
        }
    }

    /// Ask every running program to register its icon again.
    pub fn announce() {
        if super::taskbar::skip('h') {
            return;
        }
        unsafe {
            let m = RegisterWindowMessageW(w!("TaskbarCreated"));
            let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
        }
    }

    /// Programs take the topmost window of this class to be the taskbar, so ours must stay above
    /// Explorer's, which comes forward whenever Start and the like are opened.
    pub fn stay_first(&self) {
        if super::taskbar::skip('i') {
            return;
        }
        unsafe {
            if FindWindowW(w!("Shell_TrayWnd"), None).ok() != Some(self.hwnd) {
                let _ =
                    SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
            }
        }
    }

    /// Apply a message, and say what it changes in the menu bar.
    pub fn apply(&mut self, m: &NotifyMessage) -> News {
        let pic = PICTURES.with(|p| {
            let mut p = p.borrow_mut();
            p.iter().position(|x| x.0 == m.hwnd && x.1 == m.id).map(|i| p.remove(i).2)
        });
        let at = self.icons.iter().position(|i| i.same(m.hwnd, m.id, &m.guid));
        match m.op {
            wire::NIM_ADD | wire::NIM_MODIFY => {
                // A MODIFY for an icon we never saw is an app updating one it added before we started.
                let i = at.unwrap_or_else(|| {
                    self.icons.push(TrayIcon {
                        hwnd: m.hwnd,
                        id: m.id,
                        guid: m.guid,
                        callback: 0,
                        version: 0,
                        tip: String::new(),
                        hidden: false,
                        image: None,
                        stamp: 0,
                    });
                    self.icons.len() - 1
                });
                let ic = &mut self.icons[i];
                let (stamp, before) = (ic.stamp, (ic.hwnd, ic.id, ic.hidden, ic.image.is_some()));
                ic.hwnd = m.hwnd;
                ic.id = m.id;
                if m.flags & wire::NIF_MESSAGE != 0 {
                    ic.callback = m.callback;
                }
                if m.flags & wire::NIF_TIP != 0 {
                    ic.tip = m.tip.clone();
                }
                if m.flags & wire::NIF_STATE != 0 && m.state_mask & wire::NIS_HIDDEN != 0 {
                    ic.hidden = m.state & wire::NIS_HIDDEN != 0;
                }
                if m.flags & wire::NIF_ICON != 0 && pic.is_some() && pic != ic.image {
                    ic.image = pic;
                    ic.stamp += 1;
                }
                if at.is_none() || before != (ic.hwnd, ic.id, ic.hidden, ic.image.is_some()) {
                    News::Icons
                } else if stamp != ic.stamp {
                    News::Picture
                } else {
                    // Tips are read when one is about to be shown.
                    News::Nothing
                }
            }
            wire::NIM_DELETE => at.map_or(News::Nothing, |i| {
                self.icons.remove(i);
                News::Icons
            }),
            wire::NIM_SETVERSION => {
                if let Some(i) = at {
                    self.icons[i].version = m.version;
                }
                News::Nothing
            }
            _ => News::Nothing,
        }
    }

    /// Drop icons whose program has gone without saying goodbye.
    pub fn prune(&mut self) -> bool {
        let n = self.icons.len();
        self.icons.retain(|i| unsafe { IsWindow(Some(hw(i.hwnd as isize))).as_bool() });
        n != self.icons.len()
    }

    pub fn visible(&self) -> impl Iterator<Item = &TrayIcon> {
        self.icons.iter().filter(|i| !i.hidden && i.image.is_some() && !wire::is_builtin_status(&i.guid))
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        HOST.store(0, Relaxed);
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let inst = Some(crate::ui::window::instance());
            let _ = UnregisterClassW(w!("Shell_TrayWnd"), inst);
            let _ = UnregisterClassW(w!("TrayNotifyWnd"), inst);
        }
        // Programs go back to telling Explorer about their buttons.
        super::taskband::announce();
    }
}

/// Report a click to the icon's owner, in whichever format it asked for.
/// `anchor` is the screen point the program should open its menu at.
pub fn click(ic: &TrayIcon, messages: &[u32], anchor: (i32, i32)) {
    if ic.callback == 0 {
        return;
    }
    let h = hw(ic.hwnd as isize);
    unsafe {
        // The owner needs the right to come forward, or its menu would not close properly.
        let _ = AllowSetForegroundWindow(window_pid(h).0);
        for &m in messages {
            let (wp, lp) = if ic.version >= 4 {
                (((anchor.1 as u32 & 0xffff) << 16 | (anchor.0 as u32 & 0xffff)) as usize, ((ic.id & 0xffff) << 16 | (m & 0xffff)) as isize)
            } else {
                (ic.id as usize, m as isize)
            };
            let _ = SendNotifyMessageW(h, ic.callback, WPARAM(wp), LPARAM(lp));
        }
    }
}

const NIN_SELECT: u32 = WM_USER;

pub fn left_click(ic: &TrayIcon, at: (i32, i32)) {
    let m: &[u32] = if ic.version >= 3 { &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT] } else { &[WM_LBUTTONDOWN, WM_LBUTTONUP] };
    click(ic, m, at);
}

pub fn right_click(ic: &TrayIcon, at: (i32, i32)) {
    let m: &[u32] = if ic.version >= 3 { &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU] } else { &[WM_RBUTTONDOWN, WM_RBUTTONUP] };
    click(ic, m, at);
}

pub fn double_click(ic: &TrayIcon, at: (i32, i32)) {
    click(ic, &[WM_LBUTTONDBLCLK, WM_LBUTTONUP], at);
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

unsafe extern "system" fn plain_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, wp, lp)
}

unsafe extern "system" fn tray_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if (msg == WM_COPYDATA || msg == WM_ACTIVATEAPP || msg == WM_COMMAND || msg >= WM_USER) && crate::log::verbose() {
        let what = if msg == WM_COPYDATA && lp.0 != 0 { (*(lp.0 as *const COPYDATASTRUCT)).dwData } else { 0 };
        crate::log!("tray: {msg:#x} {:#x} {:#x} {what}", wp.0, lp.0);
    }
    let forward =
        || match crate::sys::taskbar::explorer_tray().filter(|_| !crate::sys::taskbar::skip(if msg == WM_COPYDATA { 'c' } else { 'a' })) {
            // A hung Explorer must not take us down with it.
            Some(real) => send_timeout(real, msg, wp.0, lp.0, 1500).map(|r| r as isize),
            None => None,
        };
    if msg == WM_COPYDATA && lp.0 != 0 {
        let cd = &*(lp.0 as *const COPYDATASTRUCT);
        let bytes = if cd.lpData.is_null() { &[][..] } else { std::slice::from_raw_parts(cd.lpData as *const u8, cd.cbData as usize) };
        match cd.dwData {
            // Our own request, back at our door: Explorer went away a moment ago.
            0 if ASKING.get() => return LRESULT(0),
            0 if crate::sys::taskbar::skip('b') => return LRESULT(0),
            0 => {
                if let Some(q) = wire::parse_appbar(bytes) {
                    if crate::log::verbose() {
                        crate::log!("appbar request {} for {:x} from {}", q.message, q.hwnd, q.process);
                    }
                    return LRESULT(serve_appbar(&q));
                }
            }
            1 => {
                if let Some(m) = wire::parse(bytes) {
                    if m.flags & wire::NIF_ICON != 0 && m.icon != 0 && m.op <= wire::NIM_MODIFY {
                        // Copy the picture now: the sender may destroy its icon once we return.
                        if let Some(px) = image::from_hicon(HICON(m.icon as usize as *mut _)) {
                            PICTURES.with(|p| {
                                let mut p = p.borrow_mut();
                                p.retain(|x| !(x.0 == m.hwnd && x.1 == m.id));
                                p.push((m.hwnd, m.id, px));
                            });
                        }
                    }
                    push(CORE.with(|c| *c.borrow()), Ev::Tray(m));
                    // Explorer refuses to add an icon it already has; the sender should still see success.
                    let _ = forward();
                    return LRESULT(1);
                }
            }
            3 => {
                if let Some(q) = wire::parse_rect_query(bytes) {
                    let r = RECTS.with(|r| {
                        r.borrow().iter().find(|x| (x.0 == q.hwnd && x.1 == q.id) || (q.guid != [0; 16] && x.2 == q.guid)).map(|x| x.3)
                    });
                    if let Some(r) = r {
                        return LRESULT(wire::rect_answer(q.part, [r.l, r.t, r.r, r.b]));
                    }
                }
            }
            _ => {}
        }
        return LRESULT(forward().unwrap_or(0));
    }
    if msg == WM_ACTIVATEAPP || msg == WM_COMMAND || msg >= WM_USER {
        return LRESULT(forward().unwrap_or(0));
    }
    DefWindowProcW(h, msg, wp, lp)
}
