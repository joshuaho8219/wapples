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
    /// Times the strip was claimed again because the shell did not honour it.
    tries: u8,
    /// Where the shell put the strip: further in when a taskbar or toolbar is at the edge already.
    granted: IRect,
}

pub fn register(core: HWND) {
    CORE.store(id(core), std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let wc =
            WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: crate::ui::window::instance(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == MSG {
        push(CORE.load(std::sync::atomic::Ordering::Relaxed), Ev::AppBar { which: h.0 as usize as u32, code: wp.0 as u32 });
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, wp, lp)
}

fn send(msg: u32, d: &mut APPBARDATA) -> usize {
    super::tray::direct(|| unsafe { SHAppBarMessage(msg, d) }).unwrap_or(0)
}

impl AppBar {
    pub fn new(edge: Edge, monitor: IRect, thickness: i32) -> Result<AppBar> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!(""),
                WS_POPUP,
                monitor.l,
                monitor.t,
                1,
                1,
                None,
                None,
                Some(crate::ui::window::instance()),
                None,
            )?;
            let mut b = AppBar { hwnd, edge, monitor, thickness, tries: 0, granted: monitor };
            b.register();
            Ok(b)
        }
    }

    /// Announce the bar to the shell. Needed again whenever Explorer restarts and forgets it.
    pub fn register(&mut self) {
        self.tries = 0;
        self.announce();
    }

    fn announce(&mut self) {
        let mut d = self.data();
        d.uCallbackMessage = MSG;
        // Also refuses a bar it knows already, so the answer says little; see `check`.
        send(ABM_NEW, &mut d);
        self.apply();
    }

    fn data(&self) -> APPBARDATA {
        APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: if self.edge == Edge::Top { ABE_TOP } else { ABE_BOTTOM },
            ..Default::default()
        }
    }

    fn wanted(&self) -> IRect {
        let mut r = self.monitor;
        match self.edge {
            Edge::Top => r.b = r.t + self.thickness,
            Edge::Bottom => r.t = r.b - self.thickness,
        }
        r
    }

    /// Where the shell would put the strip now: further in if another bar is on this edge already.
    fn ask(&self) -> APPBARDATA {
        let mut d = self.data();
        d.rc = self.wanted().into();
        send(ABM_QUERYPOS, &mut d);
        match self.edge {
            Edge::Top => d.rc.bottom = d.rc.top + self.thickness,
            Edge::Bottom => d.rc.top = d.rc.bottom - self.thickness,
        }
        d
    }

    /// Claim the strip.
    pub fn apply(&mut self) {
        let mut d = self.ask();
        let answered = send(ABM_SETPOS, &mut d) != 0;
        self.granted = if answered { d.rc.into() } else { self.wanted() };
        if std::env::var_os("WAPPLES_VERBOSE").is_some() {
            crate::log!(
                "{:?} edge: asked for {:?}, {}",
                self.edge,
                self.wanted(),
                if answered { format!("got {:?}", self.granted) } else { "no answer".into() }
            );
        }
    }

    /// Something else at the edges moved. Claim the strip again only if it now belongs elsewhere:
    /// each claim is announced to every other bar, and two that always answered would never stop.
    pub fn reconsider(&mut self) {
        if IRect::from(self.ask().rc) != self.granted {
            self.apply();
        }
    }

    /// Make sure windows really are kept out of the strip, and claim it again if not: an Explorer that
    /// is starting up or rearranging displays can lose requests and still answer them. Returns true
    /// if it is worth looking again.
    pub fn check(&mut self) -> bool {
        const ENOUGH: u8 = 6;
        let (m, g) = (self.monitor, self.granted());
        let middle = POINT { x: (m.l + m.r) / 2, y: (m.t + m.b) / 2 };
        let monitor =
            unsafe { windows::Win32::Graphics::Gdi::MonitorFromPoint(middle, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST) };
        let kept = monitor_info(monitor).is_none_or(|i| match self.edge {
            Edge::Top => i.work.t >= g.b,
            Edge::Bottom => i.work.b <= g.t,
        });
        if kept || self.tries >= ENOUGH {
            return false;
        }
        self.tries += 1;
        if self.tries == ENOUGH {
            crate::log!("the shell does not keep the {:?} edge free", self.edge);
        }
        send(ABM_REMOVE, &mut self.data());
        self.announce();
        true
    }

    pub fn update(&mut self, monitor: IRect, thickness: i32) {
        if monitor != self.monitor || thickness != self.thickness {
            self.monitor = monitor;
            self.thickness = thickness;
            self.tries = 0;
            self.apply();
        }
    }

    pub fn code(&self) -> u32 {
        self.hwnd.0 as usize as u32
    }

    /// The strip's place, unless the shell's answer makes no sense: nobody has a taskbar a fifth of
    /// the screen high, and a dock in mid-air would be worse than one behind something.
    pub fn granted(&self) -> IRect {
        let (g, w) = (self.granted, self.wanted());
        let off = (g.t - w.t).abs().max((g.b - w.b).abs());
        if off * 5 > self.monitor.h() {
            w
        } else {
            g
        }
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        unsafe {
            send(ABM_REMOVE, &mut self.data());
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
