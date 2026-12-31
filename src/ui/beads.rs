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
use crate::ui::window::{Kind, Window};
use windows::Win32::Graphics::Dwm::*;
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
    /// What the target looked like when it was last examined.
    shape: (bool, u32, u32),
    drawn: Option<(bool, bool)>,
}

#[derive(Default)]
pub struct Beads {
    list: Vec<Bead>,
    /// Windows without standard buttons, so they are not asked again: (window, style, zoomed).
    skip: Vec<(isize, u32, bool)>,
    /// Classic windows whose title bar was made translucent.
    glassy: Vec<isize>,
}

fn probe(h: isize) -> Option<Layout> {
    let w = hw(h);
    let dpi = unsafe { GetDpiForWindow(w) }.max(96);
    let k = dpi as f32 / 96.0;
    let r = window_rect(w);
    let f = frame_rect(w);
    let y = f.t.max(r.t) + (15.0 * k) as i32;
    let step = (6.0 * k) as i32;
    let mut found: Vec<(Button, i32, i32)> = vec![];
    let mut x = f.r - 3;
    while x > f.r - (230.0 * k) as i32 && x > f.l {
        let at = ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as isize;
        // One slow answer means the app is busy; try again another time.
        let code = send_timeout(w, WM_NCHITTEST, 0, at, 40)? as u32;
        let b = match code {
            HTCLOSE => Some(Button::Close),
            HTMAXBUTTON => Some(Button::Maximize),
            HTMINBUTTON => Some(Button::Minimize),
            _ => None,
        };
        match b {
            Some(b) => match found.iter_mut().find(|v| v.0 == b) {
                Some(v) => v.1 = x,
                None => found.push((b, x, x)),
            },
            // Past the last button: stop asking.
            None if !found.is_empty() && found.last().unwrap().1 - x > step * 2 => break,
            None => {}
        }
        x -= step;
    }
    // Real caption buttons are at least this wide; narrower hits are borders or odd shapes.
    found.retain(|v| v.2 - v.1 >= (18.0 * k) as i32);
    if !found.iter().any(|v| v.0 == Button::Close) {
        return None;
    }
    Some(Layout { buttons: found.iter().map(|v| (v.0, r.r - (v.1 + v.2) / 2)).collect(), y: y - r.t, scale: k })
}

impl Beads {
    pub fn clear(&mut self) {
        self.list.clear();
        self.skip.clear();
        for h in self.glassy.drain(..) {
            set_backdrop(h, 0);
        }
    }

    /// Match beads to the current set of windows.
    pub fn sync(&mut self, cx: &mut Ctx) {
        let wanted: Vec<isize> = if cx.cfg.windows.beads { cx.desk.wins.iter().filter(|w| !w.minimized && w.key != crate::sys::apps::SETTINGS).map(|w| w.hwnd).take(32).collect() } else { vec![] };
        self.list.retain(|b| wanted.contains(&b.target));
        self.skip.retain(|s| wanted.contains(&s.0));
        for &h in &wanted {
            let w = hw(h);
            let zoomed = unsafe { IsZoomed(w).as_bool() };
            let st = style(w);
            let shape = (zoomed, st & (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0, unsafe { GetDpiForWindow(w) });
            if self.skip.contains(&(h, shape.1, zoomed)) {
                continue;
            }
            let i = self.list.iter().position(|b| b.target == h);
            if i.is_none_or(|i| self.list[i].shape != shape) {
                let Some(layout) = probe(h) else {
                    if let Some(i) = i {
                        self.list.remove(i);
                    }
                    self.skip.push((h, shape.1, zoomed));
                    continue;
                };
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
                            self.list.push(Bead { target: h, win, layout, shape, drawn: None });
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
            for h in self.glassy.drain(..) {
                set_backdrop(h, 0);
            }
            return;
        }
        self.glassy.retain(|h| unsafe { IsWindow(Some(hw(*h))).as_bool() });
        for &h in wanted {
            if !self.glassy.contains(&h) && has_plain_title(h) {
                const ACRYLIC: i32 = 3;
                set_backdrop(h, ACRYLIC);
                self.glassy.push(h);
            }
        }
    }
}

fn set_backdrop(h: isize, v: i32) {
    unsafe {
        let _ = DwmSetWindowAttribute(hw(h), DWMWA_SYSTEMBACKDROP_TYPE, &v as *const _ as _, 4);
    }
}

/// True when Windows draws the title bar, rather than the app drawing its own.
fn has_plain_title(h: isize) -> bool {
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let w = hw(h);
    if style(w) & WS_CAPTION.0 != WS_CAPTION.0 {
        return false;
    }
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = ClientToScreen(w, &mut p);
        p.y - window_rect(w).t >= GetSystemMetrics(SM_CYCAPTION)
    }
}

impl Bead {
    fn place(&mut self, cx: &Ctx) {
        let w = hw(self.target);
        let r = window_rect(w);
        let k = self.layout.scale;
        let (far, near) = (self.layout.buttons.iter().map(|b| b.1).max().unwrap_or(0), self.layout.buttons.iter().map(|b| b.1).min().unwrap_or(0));
        let pad = (23.0 * k) as i32;
        let (bw, bh) = (far - near + pad * 2, (H * k) as i32);
        let x = r.r - far - pad;
        let y = r.t + self.layout.y - bh / 2;
        let active = self.target == cx.desk.active;
        let look = (active, cx.dark);
        if self.drawn != Some(look) {
            let centres: Vec<(Button, f32)> = self.layout.buttons.iter().map(|b| (b.0, (r.r - b.1 - x) as f32)).collect();
            let px = render(bw as u32, bh as u32, &centres, k, active, cx.dark);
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
        let _ = Kind::Overlay;
    }
}
