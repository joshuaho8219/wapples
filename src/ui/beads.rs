//! Coloured beads over each window's own minimise, maximise and close buttons.
//!
//! Every bead strip is a small click-through window that follows its target. Button positions
//! come from asking the target itself (the same query Windows uses for Snap Layouts), so apps that
//! draw their own title bars work too, and apps that do not answer are simply left alone.

use crate::ctx::Ctx;
use crate::geom::*;
use crate::gfx::surface::Dib;
use crate::logic::beadart::{render, Button};
use crate::sys::win::*;
use crate::ui::window::Window;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const H: f32 = 30.0;

/// Button centres, as offsets from the window's right edge, and the row's offset from its top.
#[derive(Clone, PartialEq, Debug)]
struct Layout {
    buttons: Vec<(Button, i32)>,
    y: i32,
    scale: f32,
}

struct Bead {
    target: isize,
    win: Window,
    layout: Layout,
    /// Windows draws the title bar, rather than the app.
    plain: bool,
    /// What the target looked like when it was last examined.
    shape: (bool, u32, u32),
    drawn: Option<(bool, bool)>,
}

#[derive(Default)]
pub struct Beads {
    list: Vec<Bead>,
    /// Windows without standard buttons, so they are not asked again: (window, style, zoomed).
    skip: Vec<(isize, u32, bool)>,
    /// Windows that have not shown any buttons yet: attempts so far, and when the last one was.
    tries: std::collections::HashMap<isize, (u8, f64)>,
    /// Classic windows seen so far, and whether their title bar was made translucent.
    titles: Vec<(isize, bool)>,
}

/// The app did not answer in time.
struct Busy;

/// Centre-to-centre distance of Windows' title-bar buttons, and of the last one from the edge.
const PITCH: f32 = 46.0;
const LAST: f32 = 23.5;

fn hit(h: HWND, x: i32, y: i32) -> Result<u32, Busy> {
    let at = ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as isize;
    send_timeout(h, WM_NCHITTEST, 0, at, 40).map(|c| c as u32).ok_or(Busy)
}

/// The innermost child window at a point. Explorer and Terminal keep their title bars in one.
fn child_at(h: HWND, x: i32, y: i32) -> HWND {
    let mut h = h;
    for _ in 0..8 {
        let mut p = POINT { x, y };
        let c = unsafe {
            let _ = ScreenToClient(h, &mut p);
            ChildWindowFromPointEx(h, p, CWP_SKIPINVISIBLE)
        };
        if c.is_invalid() || c == h {
            break;
        }
        h = c;
    }
    h
}

fn probe(h: isize) -> Result<Option<Layout>, Busy> {
    let w = hw(h);
    let k = unsafe { GetDpiForWindow(w) }.max(96) as f32 / 96.0;
    let (r, f) = (window_rect(w), frame_rect(w));
    if has_plain_title(h) {
        if style(w) & WS_SYSMENU.0 == 0 {
            return Ok(None);
        }
        // Windows draws these buttons itself. It still answers hit tests from outside with the
        // narrower sizes of older versions, so take the position from the compositor instead.
        let mut b = RECT::default();
        let ok =
            unsafe { DwmGetWindowAttribute(w, DWMWA_CAPTION_BUTTON_BOUNDS, &mut b as *mut _ as _, std::mem::size_of::<RECT>() as u32) }
                .is_ok();
        if !ok || b.right <= b.left || ex_style(w) & WS_EX_TOOLWINDOW.0 != 0 {
            return Ok(None);
        }
        let from_right = |i: f32| r.w() - b.right + ((LAST + PITCH * i) * k).round() as i32;
        let mut v = vec![(Button::Close, from_right(0.0))];
        if style(w) & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 != 0 {
            v.push((Button::Maximize, from_right(1.0)));
            v.push((Button::Minimize, from_right(2.0)));
        }
        return Ok(Some(Layout { buttons: v, y: (b.top + b.bottom) / 2, scale: k }));
    }
    // The app draws its own title bar. Ask whichever of its windows answers for the close button.
    let top = f.t.max(r.t);
    let y = top + (14.0 * k) as i32;
    let x0 = f.r - (14.0 * k) as i32;
    let who = if hit(w, x0, y)? == HTCLOSE {
        w
    } else {
        let c = child_at(w, x0, y);
        if hit(c, x0, y)? != HTCLOSE {
            return Ok(None);
        }
        c
    };
    let step = (5.0 * k) as i32;
    let mut found: Vec<(Button, i32, i32)> = vec![];
    let mut x = f.r - 2;
    while x > f.r - (190.0 * k) as i32 && x > f.l {
        let b = match hit(who, x, y)? {
            HTCLOSE => Button::Close,
            HTMAXBUTTON => Button::Maximize,
            HTMINBUTTON => Button::Minimize,
            _ if found.is_empty() => {
                x -= step;
                continue;
            }
            _ => break,
        };
        match found.iter_mut().find(|v| v.0 == b) {
            Some(v) => v.1 = x,
            None => found.push((b, x, x)),
        }
        x -= step;
    }
    // Buttons are full height, so the bottom of the close button gives the middle of the row.
    // A title-bar child will happily answer for points below itself, so stay within it.
    let floor = (top + (64.0 * k) as i32).min(if who == w { i32::MAX } else { window_rect(who).b });
    let mut bottom = y;
    while bottom + 2 < floor && hit(who, x0, bottom + 2)? == HTCLOSE {
        bottom += 2;
    }
    let buttons: Vec<(Button, i32)> =
        found.iter().filter(|v| v.2 - v.1 >= (24.0 * k) as i32).map(|v| (v.0, r.r - (v.1 + v.2) / 2)).collect();
    Ok((buttons.first().is_some_and(|b| b.0 == Button::Close)).then(|| Layout { buttons, y: (top + bottom) / 2 - r.t, scale: k }))
}

impl Beads {
    pub fn clear(&mut self) {
        self.list.clear();
        self.skip.clear();
        self.plain_titles();
    }

    fn plain_titles(&mut self) {
        for (h, _) in self.titles.drain(..).filter(|t| t.1) {
            set_backdrop(h, 0);
        }
    }

    /// Match beads to the current set of windows.
    pub fn sync(&mut self, cx: &mut Ctx) {
        let wanted: Vec<isize> = if cx.cfg.windows.beads {
            cx.desk.wins.iter().filter(|w| !w.minimized && w.key != crate::sys::apps::SETTINGS).map(|w| w.hwnd).take(32).collect()
        } else {
            vec![]
        };
        self.list.retain(|b| wanted.contains(&b.target));
        self.skip.retain(|s| wanted.contains(&s.0));
        self.tries.retain(|h, _| wanted.contains(h));
        for &h in &wanted {
            let w = hw(h);
            let zoomed = unsafe { IsZoomed(w).as_bool() };
            let st = style(w);
            let shape = (zoomed, st & (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0, unsafe { GetDpiForWindow(w) });
            if self.skip.contains(&(h, shape.1, zoomed)) {
                continue;
            }
            let i = self.list.iter().position(|b| b.target == h);
            // A window opening sets off a burst of events. Space the attempts out in time, so they are
            // not all spent before its title bar exists.
            if self.tries.get(&h).is_some_and(|t| cx.now - t.1 < 0.7) {
                continue;
            }
            if i.is_none_or(|i| self.list[i].shape != shape) {
                let layout = match probe(h) {
                    Ok(Some(l)) => l,
                    // No buttons, or no answer. A window still being set up looks just like one that has
                    // none, so ask a few more times before leaving it alone for good.
                    r => {
                        if let (Ok(None), Some(i)) = (&r, i) {
                            self.list.remove(i);
                        }
                        let n = self.tries.entry(h).or_insert((0, 0.0));
                        *n = (n.0 + 1, cx.now);
                        if n.0 > 4 {
                            self.tries.remove(&h);
                            self.skip.push((h, shape.1, zoomed));
                        } else {
                            cx.after(crate::event::Tick::BeadsSync, 0.8);
                        }
                        continue;
                    }
                };
                self.tries.remove(&h);
                match i {
                    Some(i) => {
                        let b = &mut self.list[i];
                        b.shape = shape;
                        if b.layout != layout {
                            b.layout = layout;
                            b.drawn = None;
                        }
                    }
                    None => {
                        if let Some(win) = Window::layered("Beads") {
                            self.list.push(Bead { target: h, win, layout, plain: has_plain_title(h), shape, drawn: None });
                        }
                    }
                }
            }
        }
        for b in &mut self.list {
            b.place(cx);
        }
        self.sync_titles(cx, &wanted);
    }

    /// The active window moved: keep its beads attached.
    pub fn follow(&mut self, cx: &Ctx, h: isize) {
        if let Some(b) = self.list.iter_mut().find(|b| b.target == h) {
            b.place(cx);
        }
    }

    /// Ask the compositor to draw classic title bars translucent.
    fn sync_titles(&mut self, cx: &Ctx, wanted: &[isize]) {
        const FIRST_BUILD: u32 = 22621;
        if !cx.cfg.windows.glass_titles || os_build() < FIRST_BUILD {
            self.plain_titles();
            return;
        }
        self.titles.retain(|t| unsafe { IsWindow(Some(hw(t.0))).as_bool() });
        for &h in wanted {
            if !self.titles.iter().any(|t| t.0 == h) && has_plain_title(h) {
                const ACRYLIC: i32 = 3;
                // An app that chose a material for itself keeps it.
                let free = backdrop(h) == 0;
                if free {
                    set_backdrop(h, ACRYLIC);
                }
                self.titles.push((h, free));
            }
        }
    }
}

/// The material a window asked for: 0 when it left the choice to Windows.
fn backdrop(h: isize) -> i32 {
    let mut v = 0;
    unsafe {
        let _ = DwmGetWindowAttribute(hw(h), DWMWA_SYSTEMBACKDROP_TYPE, &mut v as *mut _ as _, 4);
    }
    v
}

fn set_backdrop(h: isize, v: i32) {
    unsafe {
        let _ = DwmSetWindowAttribute(hw(h), DWMWA_SYSTEMBACKDROP_TYPE, &v as *const _ as _, 4);
    }
}

/// True when Windows draws the title bar, rather than the app drawing its own.
fn has_plain_title(h: isize) -> bool {
    let w = hw(h);
    if style(w) & WS_CAPTION.0 != WS_CAPTION.0 {
        return false;
    }
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(w, &mut p);
        p.y - window_rect(w).t >= GetSystemMetrics(SM_CYCAPTION)
    }
}

impl Bead {
    /// Classic windows often keep a light title bar in dark mode; the capsule should match it.
    fn dark_title(&self, cx: &Ctx) -> bool {
        if !self.plain {
            return cx.dark;
        }
        let mut v = 0i32;
        unsafe { DwmGetWindowAttribute(hw(self.target), DWMWA_USE_IMMERSIVE_DARK_MODE, &mut v as *mut _ as _, 4) }.is_ok() && v != 0
    }

    fn place(&mut self, cx: &Ctx) {
        let w = hw(self.target);
        let r = window_rect(w);
        let k = self.layout.scale;
        let (far, near) =
            (self.layout.buttons.iter().map(|b| b.1).max().unwrap_or(0), self.layout.buttons.iter().map(|b| b.1).min().unwrap_or(0));
        let pad = (23.0 * k) as i32;
        let (bw, bh) = (far - near + pad * 2, (H * k) as i32);
        let x = r.r - far - pad;
        let y = r.t + self.layout.y - bh / 2;
        let active = self.target == cx.desk.active;
        let dark = self.dark_title(cx);
        let look = (active, dark);
        if self.drawn != Some(look) {
            let centres: Vec<(Button, f32)> = self.layout.buttons.iter().map(|b| (b.0, (r.r - b.1 - x) as f32)).collect();
            let px = render(bw as u32, bh as u32, &centres, k, active, dark);
            if let Ok(d) = Dib::new(bw, bh) {
                d.write(&px.data);
                let _ = d.push_to_layered(self.win.hwnd, 255);
                self.drawn = Some(look);
            }
        }
        unsafe {
            // Sit directly above the target, and below whatever is above it.
            let me = self.win.hwnd;
            let above = GetWindow(w, GW_HWNDPREV).ok().filter(|p| !p.is_invalid());
            if above == Some(me) && self.win.rect == irect(x, y, x + bw, y + bh) {
                return;
            }
            let top = ex_style(w) & WS_EX_TOPMOST.0 != 0;
            let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING | SWP_SHOWWINDOW;
            let after = match above {
                Some(p) if p == me => {
                    flags |= SWP_NOZORDER;
                    None
                }
                // Inserting after a topmost window would make this one topmost as well.
                Some(p) if top || ex_style(p) & WS_EX_TOPMOST.0 == 0 => Some(p),
                _ => Some(if top { HWND_TOPMOST } else { HWND_TOP }),
            };
            let _ = SetWindowPos(me, after, x, y, bw, bh, flags);
        }
        self.win.rect = irect(x, y, x + bw, y + bh);
    }
}
