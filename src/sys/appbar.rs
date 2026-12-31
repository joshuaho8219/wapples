//! Reserving screen edges through the documented app-bar interface, so maximised and snapped
//! windows leave room for the menu bar and dock.

use super::win::*;
use crate::event::{push, Ev};
use crate::geom::IRect;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MSG: u32 = WM_APP + 40;
const CLASS: PCWSTR = w!("WapplesEdge");
static CORE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    Top,
    Bottom,
}

pub struct AppBar {
    hwnd: HWND,
    edge: Edge,
    monitor: IRect,
    thickness: i32,
}

pub fn register(core: HWND) {
    CORE.store(id(core), std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: crate::ui::window::instance(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == MSG {
        push(CORE.load(std::sync::atomic::Ordering::Relaxed), Ev::AppBar { which: h.0 as usize as u32, code: wp.0 as u32, on: lp.0 != 0 });
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, wp, lp)
}

impl AppBar {
    pub fn new(edge: Edge, monitor: IRect, thickness: i32) -> Result<AppBar> {
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!(""), WS_POPUP, monitor.l, monitor.t, 1, 1, None, None, Some(crate::ui::window::instance()), None)?;
            let mut b = AppBar { hwnd, edge, monitor, thickness };
            let mut d = b.data();
            d.uCallbackMessage = MSG;
            let ok = SHAppBarMessage(ABM_NEW, &mut d);
            b.apply();
            if ok == 0 {
                crate::log!("the shell refused to reserve the {edge:?} edge");
            }
            Ok(b)
        }
    }

    fn data(&self) -> APPBARDATA {
        APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, uEdge: if self.edge == Edge::Top { ABE_TOP } else { ABE_BOTTOM }, ..Default::default() }
    }

    fn wanted(&self) -> IRect {
        let mut r = self.monitor;
        match self.edge {
            Edge::Top => r.b = r.t + self.thickness,
            Edge::Bottom => r.t = r.b - self.thickness,
        }
        r
    }

    /// Claim the strip. The shell may move it if another bar is already on this edge.
    pub fn apply(&mut self) {
        let mut d = self.data();
        d.rc = self.wanted().into();
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            match self.edge {
                Edge::Top => d.rc.bottom = d.rc.top + self.thickness,
                Edge::Bottom => d.rc.top = d.rc.bottom - self.thickness,
            }
            let ok = SHAppBarMessage(ABM_SETPOS, &mut d);
            if std::env::var_os("WAPPLES_VERBOSE").is_some() {
                let mut w = RECT::default();
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut w as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                crate::log!("{:?} edge: set {ok}, strip {:?}, work area {:?}", self.edge, IRect::from(d.rc), IRect::from(w));
            }
        }
    }

    pub fn update(&mut self, monitor: IRect, thickness: i32) {
        if monitor != self.monitor || thickness != self.thickness {
            self.monitor = monitor;
            self.thickness = thickness;
            self.apply();
        }
    }

    pub fn code(&self) -> u32 {
        self.hwnd.0 as usize as u32
    }

    pub fn monitor(&self) -> IRect {
        self.monitor
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut self.data());
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
