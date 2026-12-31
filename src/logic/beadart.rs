//! Artwork for the window buttons: a glassy capsule holding up to three lozenges.
//!
//! The capsule is opaque because it covers the native glyphs. Clicks pass through to the real
//! buttons beneath, so everything they do (including Snap Layouts on hover) keeps working.

use super::pixels::Pixels;
use crate::geom::{hex, lerp, Color};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

impl Button {
    fn color(self) -> Color {
        match self {
            Button::Minimize => hex(0xf4b63f),
            Button::Maximize => hex(0x3ec98f),
            Button::Close => hex(0xf0565e),
        }
    }
}

fn pill(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32) -> f32 {
    let qx = ((px - cx).abs() - (hw - hh)).max(0.0);
    let qy = py - cy;
    (qx * qx + qy * qy).sqrt() - hh
}

fn blend(dst: &mut [f32; 4], c: Color, a: f32) {
    let ia = 1.0 - a;
    dst[0] = c.b * a + dst[0] * ia;
    dst[1] = c.g * a + dst[1] * ia;
    dst[2] = c.r * a + dst[2] * ia;
    dst[3] = a + dst[3] * ia;
}

/// `buttons` gives each button's centre in pixels from the left of a `w` x `h` image.
pub fn render(w: u32, h: u32, buttons: &[(Button, f32)], scale: f32, active: bool, dark: bool) -> Pixels {
    let mut out = Pixels::new(w, h);
    let (Some(first), Some(last)) = (buttons.iter().map(|b| b.1).reduce(f32::min), buttons.iter().map(|b| b.1).reduce(f32::max)) else {
        return out;
    };
    let cy = h as f32 * 0.5;
    let (hh, reach) = (10.5 * scale, 18.0 * scale);
    let (cx, hw) = ((first + last) * 0.5, (last - first) * 0.5 + reach);
    let (top, bottom) = if dark { (hex(0x3d4049), hex(0x2a2c33)) } else { (hex(0xffffff), hex(0xe9ecf1)) };
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = pill(px, py, cx, cy, hw, hh);
            if d > 2.5 * scale {
                continue;
            }
            let mut c = [0.0f32; 4];
            // Soft contact shadow, then the capsule.
            let sd = pill(px, py - 0.8 * scale, cx, cy, hw, hh).max(0.0);
            blend(&mut c, Color::BLACK, 0.20 * (1.0 - sd / (2.2 * scale)).clamp(0.0, 1.0));
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let t = ((py - (cy - hh)) / (2.0 * hh)).clamp(0.0, 1.0);
            blend(&mut c, top.mix(bottom, t), cover);
            let rim = (1.0 - (-d) / (1.3 * scale)).clamp(0.0, 1.0) * cover;
            blend(&mut c, Color::WHITE, rim * lerp(if dark { 0.30 } else { 0.9 }, 0.05, t));
            for &(b, bx) in buttons {
                let (lw, lh) = (12.0 * scale, 5.6 * scale);
                let bd = pill(px, py, bx, cy, lw, lh);
                let bc = (0.5 - bd).clamp(0.0, 1.0);
                if bc > 0.0 {
                    let base = if active {
                        b.color()
                    } else if dark {
                        hex(0x5d616c)
                    } else {
                        hex(0xc3c8d1)
                    };
                    let bt = ((py - (cy - lh)) / (2.0 * lh)).clamp(0.0, 1.0);
                    let lit = base.mix(Color::WHITE, 0.26 * (1.0 - bt)).mix(Color::BLACK, 0.10 * bt);
                    blend(&mut c, lit, bc);
                    let br = (1.0 - (-bd) / (1.1 * scale)).clamp(0.0, 1.0) * bc;
                    blend(&mut c, Color::WHITE, br * 0.45 * (1.0 - bt));
                }
            }
            let i = ((y * w + x) * 4) as usize;
            for k in 0..4 {
                out.data[i + k] = (c[k].clamp(0.0, c[3]) * 255.0 + 0.5) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_every_native_glyph() {
        for scale in [1.0, 1.25, 1.5, 2.0f32] {
            let (w, h) = ((138.0 * scale) as u32, (30.0 * scale) as u32);
            let b = [(Button::Minimize, 23.0 * scale), (Button::Maximize, 69.0 * scale), (Button::Close, 115.0 * scale)];
            let p = render(w, h, &b, scale, true, false);
            // Native glyphs are at most 10 px square, centred on each button.
            for (_, cx) in b {
                let r = (5.0 * scale) as i32;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let c = p.at((cx as i32 + dx) as u32, (h as i32 / 2 + dy) as u32);
                        assert_eq!(c[3], 255, "gap at {dx},{dy} for scale {scale}");
                    }
                }
            }
            assert_eq!(p.at(0, 0)[3], 0);
        }
    }

    #[test]
    fn inactive_windows_lose_their_colour() {
        let b = [(Button::Close, 40.0)];
        let on = render(80, 30, &b, 1.0, true, false).at(40, 15);
        let off = render(80, 30, &b, 1.0, false, false).at(40, 15);
        let spread = |c: [u8; 4]| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap();
        assert!(spread(on) > 80 && spread(off) < 30);
    }
}
