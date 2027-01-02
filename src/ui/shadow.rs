//! The shadow under one of our own windows: four strips around its edge, drawn on the processor.
//! They belong to the same program as the window, so the two always move together.

use crate::geom::*;
use crate::gfx::surface::Dib;
use crate::logic::pixels::Pixels;
use crate::ui::window::Window;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Shadow {
    parts: [Window; 4],
    drawn: Option<(i32, i32, i32, bool)>,
    shown: bool,
}

/// How far it reaches, in DIPs.
const REACH: f32 = 42.0;

impl Shadow {
    pub fn new() -> Option<Shadow> {
        let p = || Window::layered("Shadow");
        Some(Shadow { parts: [p()?, p()?, p()?, p()?], drawn: None, shown: false })
    }

    pub fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            for p in &self.parts {
                unsafe {
                    let _ = ShowWindow(p.hwnd, SW_HIDE);
                }
            }
        }
    }

    /// Put the shadow around `r`, directly beneath the window it belongs to.
    pub fn place(&mut self, under: HWND, r: IRect, radius: f32, k: f32, active: bool) {
        let m = (REACH * k) as i32;
        let c = (radius * k).ceil() as i32 + 2;
        // Above, below, and the two sides between them.
        let at = [
            irect(r.l - m, r.t - m, r.r + m, r.t + c),
            irect(r.l - m, r.b - c, r.r + m, r.b + m),
            irect(r.l - m, r.t + c, r.l + 2, r.b - c),
            irect(r.r - 2, r.t + c, r.r + m, r.b - c),
        ];
        let look = (r.w(), r.h(), c, active);
        let fresh = self.drawn != Some(look);
        self.drawn = Some(look);
        for (p, a) in self.parts.iter().zip(at) {
            if fresh && !a.is_empty() {
                if let Ok(d) = Dib::new(a.w(), a.h()) {
                    d.write(&paint(r, a, radius * k, k, active).data);
                    let _ = d.push_at(p.hwnd, (a.l, a.t));
                }
            }
            unsafe {
                let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW | SWP_NOSENDCHANGING;
                let _ = SetWindowPos(p.hwnd, Some(under), a.l, a.t, 0, 0, flags);
            }
        }
        self.shown = true;
    }
}

/// The part of the shadow that falls within `a`, and nothing where the window itself is.
fn paint(r: IRect, a: IRect, radius: f32, k: f32, active: bool) -> Pixels {
    let mut out = Pixels::new(a.w() as u32, a.h() as u32);
    let (sigma, drop, peak) = if active { (15.0 * k, 11.0 * k, 0.42) } else { (11.0 * k, 6.0 * k, 0.24) };
    let (hw, hh) = (r.w() as f32 * 0.5, r.h() as f32 * 0.5);
    let dist = |x: f32, y: f32| {
        let (qx, qy) = (x.abs() - hw + radius, y.abs() - hh + radius);
        if qx > 0.0 && qy > 0.0 {
            (qx * qx + qy * qy).sqrt() - radius
        } else {
            qx.max(qy) - radius
        }
    };
    for y in 0..a.h() {
        for x in 0..a.w() {
            let (px, py) = ((a.l + x - r.l) as f32 + 0.5 - hw, (a.t + y - r.t) as f32 + 0.5 - hh);
            let own = clamp01(dist(px, py) + 0.5);
            if own <= 0.0 {
                continue;
            }
            let d = dist(px, py - drop).max(0.0);
            // A soft cast, and a tight line of contact right at the edge.
            let soft = peak * (-d * d / (2.0 * sigma * sigma)).exp() * clamp01(2.0 - d / (sigma * 1.35));
            let line = 0.20 * clamp01(1.3 - dist(px, py));
            out.data[((y * a.w() + x) * 4 + 3) as usize] = ((soft + line).min(1.0) * own * 255.0 + 0.5) as u8;
        }
    }
    out
}
