//! Receiving what programs put on their taskbar buttons.
//!
//! `ITaskbarList` finds the taskbar through a property on the `Shell_TrayWnd` window, and then
//! sends it plain messages. Our stand-in tray carries that property too, so the messages come here.
//! Each one is passed on, so Explorer's own taskbar is up to date whenever it is shown again.

use super::win::*;
use crate::event::{push, Ev};
use crate::gfx::image;
use crate::logic::taskbutton::{Change, State};
use std::cell::Cell;
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PROP: PCWSTR = w!("TaskbandHWND");

const SET_PROGRESS_VALUE: u32 = WM_USER + 64;
const SET_PROGRESS_STATE: u32 = WM_USER + 65;
const SET_OVERLAY_ICON: u32 = WM_USER + 79;
/// These point at memory shared with the process that owns the receiving window, which is us, so
/// they would mean nothing to Explorer: thumbnail buttons, tooltips and clips, and descriptions.
const SHARED: [u32; 6] = [WM_USER + 76, WM_USER + 77, WM_USER + 80, WM_USER + 81, WM_USER + 85, WM_USER + 87];

const WINDOW_CREATED: usize = 1;
const WINDOW_DESTROYED: usize = 2;

thread_local! {
    static CORE: Cell<isize> = const { Cell::new(0) };
}

fn shell_hook() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Make the window that stands in for the taskbar's row of buttons, inside our stand-in tray.
pub fn attach(tray: HWND, core: HWND) -> Result<()> {
    CORE.set(id(core));
    unsafe {
        let inst = crate::ui::window::instance();
        let class = w!("WapplesTaskband");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WS_CHILD, 0, 0, 0, 0, Some(tray), None, Some(inst), None)?;
        for m in [SET_PROGRESS_VALUE, SET_PROGRESS_STATE, SET_OVERLAY_ICON, shell_hook()] {
            let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
        }
        if super::taskbar::skip('p') {
            return Ok(());
        }
        SetPropW(tray, PROP, Some(HANDLE(h.0)))
    }
}

/// Tell every app window that its taskbar button is new. Programs answer by setting their badge and
/// progress again, and by finding out where to send them from now on.
pub fn announce() {
    if super::taskbar::skip('h') {
        return;
    }
    unsafe extern "system" fn each(h: HWND, m: LPARAM) -> BOOL {
        if is_app_window(h) {
            let _ = SendNotifyMessageW(h, m.0 as u32, WPARAM(0), LPARAM(0));
        }
        true.into()
    }
    unsafe {
        let m = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        let _ = EnumWindows(Some(each), LPARAM(m as isize));
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tell = |hwnd: isize, change: Change| push(CORE.get(), Ev::Button { hwnd, change });
    let win = wp.0 as isize;
    match msg {
        SET_PROGRESS_VALUE => tell(win, Change::Value(lp.0 as u32)),
        SET_PROGRESS_STATE => tell(win, Change::State(State::from_flags(lp.0 as u32))),
        SET_OVERLAY_ICON => {
            // Copied now: the program may destroy its icon as soon as we return.
            let px = if lp.0 != 0 { image::from_hicon(HICON(lp.0 as *mut _)) } else { None };
            tell(win, Change::Badge(px));
        }
        _ if msg == shell_hook() && wp.0 == WINDOW_CREATED => tell(lp.0, Change::Listed(true)),
        _ if msg == shell_hook() && wp.0 == WINDOW_DESTROYED => tell(lp.0, Change::Listed(false)),
        _ if msg < WM_USER => return DefWindowProcW(h, msg, wp, lp),
        _ => {}
    }
    if std::env::var_os("WAPPLES_VERBOSE").is_some() {
        crate::log!("taskbar button: {} {:x} {:x}", msg.wrapping_sub(WM_USER), wp.0, lp.0);
    }
    if SHARED.contains(&msg) {
        return LRESULT(0);
    }
    let real = super::taskbar::explorer_tray()
        .filter(|_| !super::taskbar::skip('d'))
        .map(|t| HWND(GetPropW(t, PROP).0))
        .filter(|b| !b.is_invalid());
    LRESULT(real.and_then(|b| send_timeout(b, msg, wp.0, lp.0, 1500)).unwrap_or(0) as isize)
}
