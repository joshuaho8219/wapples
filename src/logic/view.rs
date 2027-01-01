//! Arithmetic for pictures of the screen: displays that are turned on their side, and ones with more
//! range of brightness than an ordinary picture can hold.

use crate::geom::{irect, IRect};

/// How a display is turned. The picture that Windows hands over is as the panel has it, not as it is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// Where an area of the display, which is `w` by `h` as seen, lies in the picture handed over.
    pub fn source(self, r: IRect, w: i32, h: i32) -> IRect {
        match self {
            Turn::None => r,
            Turn::Quarter => irect(r.t, w - r.r, r.b, w - r.l),
            Turn::Half => irect(w - r.r, h - r.b, w - r.l, h - r.t),
            Turn::ThreeQuarters => irect(h - r.b, r.l, h - r.t, r.r),
        }
    }

    /// Size as seen of a piece that is `w` by `h` in the picture handed over.
    pub fn seen(self, w: u32, h: u32) -> (u32, u32) {
        match self {
            Turn::None | Turn::Half => (w, h),
            Turn::Quarter | Turn::ThreeQuarters => (h, w),
        }
    }

    /// Turn four-byte pixels the right way up. `w` and `h` are theirs before that.
    pub fn upright(self, px: &[u8], w: u32, h: u32) -> Vec<u8> {
        if self == Turn::None {
            return px.to_vec();
        }
        let (w, h) = (w as usize, h as usize);
        let (ow, oh) = self.seen(w as u32, h as u32);
        let (ow, oh) = (ow as usize, oh as usize);
        let mut out = Vec::with_capacity(px.len());
        for y in 0..oh {
            for x in 0..ow {
                let (sx, sy) = match self {
                    Turn::None => (x, y),
                    Turn::Quarter => (y, ow - 1 - x),
                    Turn::Half => (w - 1 - x, h - 1 - y),
                    Turn::ThreeQuarters => (oh - 1 - y, x),
                };
                let i = (sy * w + sx) * 4;
                out.extend_from_slice(&px[i..i + 4]);
            }
        }
        out
    }
}

/// A number with half the usual precision, which is how such displays count light.
pub fn half(h: u16) -> f32 {
    let (sign, e, m) = (h >> 15, (h >> 10) & 31, (h & 1023) as f32);
    let v = match e {
        0 => m / 1024.0 * 2f32.powi(-14),
        31 => 65504.0,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15),
    };
    if sign == 1 {
        -v
    } else {
        v
    }
}

/// Turns light into the bytes of an ordinary picture, in which ordinary white is the brightest there is.
pub struct Exposure {
    /// Brightness of ordinary white, in the units that the picture is in.
    white: f32,
    curve: Vec<u8>,
}

impl Exposure {
    pub fn new(white: f32) -> Exposure {
        let encode = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        // Steps even in the square root are fine enough in the shadows.
        let curve = (0..1024).map(|i| (encode((i as f32 / 1023.0).powi(2)) * 255.0).round() as u8).collect();
        Exposure { white: if white > 0.0 { white } else { 1.0 }, curve }
    }

    /// From four halves to a pixel, red first, to four bytes, blue first.
    pub fn develop(&self, light: &[u8], out: &mut Vec<u8>) {
        let byte = |p: &[u8]| {
            let v = (half(u16::from_le_bytes([p[0], p[1]])) / self.white).clamp(0.0, 1.0);
            self.curve[(v.sqrt() * 1023.0) as usize]
        };
        for p in light.chunks_exact(8) {
            out.extend_from_slice(&[byte(&p[4..]), byte(&p[2..]), byte(p), 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each pixel says where it is, in the picture as the panel has it.
    fn panel(w: u32, h: u32) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, 0, 255])).collect()
    }

    #[test]
    fn a_piece_of_a_turned_display_is_the_same_as_cutting_it_from_the_whole() {
        for t in [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters] {
            let (pw, ph) = (12, 7);
            let all = panel(pw, ph);
            let (w, h) = t.seen(pw, ph);
            let whole = t.upright(&all, pw, ph);
            let r = irect(1, 2, 5, 6);
            let s = t.source(r, w as i32, h as i32);
            assert!(s.l >= 0 && s.t >= 0 && s.r <= pw as i32 && s.b <= ph as i32, "{t:?} {s:?}");
            let cut = |px: &[u8], w: i32, r: IRect| -> Vec<u8> {
                (r.t..r.b).flat_map(|y| px[((y * w + r.l) * 4) as usize..((y * w + r.r) * 4) as usize].to_vec()).collect()
            };
            let piece = t.upright(&cut(&all, pw as i32, s), s.w() as u32, s.h() as u32);
            assert_eq!(piece, cut(&whole, w as i32, r), "{t:?}");
        }
    }

    #[test]
    fn a_quarter_turn_puts_the_panels_left_edge_at_the_top() {
        let up = Turn::Quarter.upright(&panel(3, 2), 3, 2);
        // Two wide and three high now; the first row is the panel's first column, from its lower end.
        assert_eq!(&up[..8], &[0, 1, 0, 255, 0, 0, 0, 255]);
        let down = Turn::ThreeQuarters.upright(&panel(3, 2), 3, 2);
        assert_eq!(&down[..8], &[2, 0, 0, 255, 2, 1, 0, 255]);
    }

    #[test]
    fn halves() {
        for (h, v) in [(0x0000, 0.0), (0x3c00, 1.0), (0x4100, 2.5), (0xc000, -2.0), (0x3800, 0.5), (0x0001, 5.960_464_5e-8)] {
            assert_eq!(half(h), v, "{h:04x}");
        }
    }

    #[test]
    fn ordinary_white_is_white_however_bright_it_is_shown() {
        let e = Exposure::new(2.5);
        let px = |r: u16, g: u16, b: u16| {
            let mut out = vec![];
            e.develop(&[r, g, b, 0x3c00].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>(), &mut out);
            out
        };
        assert_eq!(px(0x4100, 0x4100, 0x4100), [255, 255, 255, 255]);
        assert_eq!(px(0, 0, 0), [0, 0, 0, 255]);
        // Brighter than white is white, and the order of colours turns around.
        assert_eq!(px(0x4500, 0, 0), [0, 0, 255, 255]);
        // Middle grey: 0.2140 of white's light.
        let grey = px(0x3849, 0x3849, 0x3849);
        assert!((126..=129).contains(&grey[0]), "{grey:?}");
    }
}
