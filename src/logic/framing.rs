//! The look of Mac-style window frames: round buttons, the title strip and rounder corners.
//!
//! Strips and corner patches are composed on the processor as plain pixels. They only change when
//! their window does, and a strip costs less to draw than asking the graphics card for one.

use super::art::{down, Art};
use super::pixels::Pixels;
use crate::geom::{clamp01, hex, Color};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Close,
    Minimize,
    Zoom,
}

impl Button {
    pub const ALL: [Button; 3] = [Button::Close, Button::Minimize, Button::Zoom];

    fn color(self) -> Color {
        match self {
            Button::Close => hex(0xff5f57),
            Button::Minimize => hex(0xfebc2e),
            Button::Zoom => hex(0x2ac840),
        }
    }
}

// All in DIPs.
/// Height of a strip that sits above a window.
pub const STRIP: f32 = 28.0;
/// From the left edge to the middle of the first button, and from one button to the next.
pub const FIRST: f32 = 21.0;
pub const PITCH: f32 = 21.0;
const DOT: f32 = 6.5;
/// The picture of all three buttons, whose middle lies on the first button's row.
pub const LIGHTS: (f32, f32) = (64.0, 22.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lights {
    pub active: bool,
    /// The pointer is over the group, which brings out the symbols.
    pub hover: bool,
    pub pressed: Option<Button>,
    /// Which of the three the window can actually do.
    pub able: [bool; 3],
    /// The strip behind them is dark.
    pub dark: bool,
}

/// The three round buttons.
pub fn lights(s: &Lights, k: f32) -> Pixels {
    let mut a = Art::sized((LIGHTS.0 * k).round() as u32, (LIGHTS.1 * k).round() as u32, k);
    for (i, b) in Button::ALL.into_iter().enumerate() {
        let (x, y) = (LIGHTS.1 * 0.5 + i as f32 * PITCH, LIGHTS.1 * 0.5);
        let m = a.circle(x, y, DOT);
        let lit = s.able[i] && (s.active || s.hover);
        let base = match (lit, s.dark) {
            (true, _) => b.color(),
            (false, true) => hex(0x63656b),
            (false, false) => hex(0xcfd1d6),
        };
        let base = if s.pressed == Some(b) { base.mix(Color::BLACK, 0.28) } else { base };
        a.fill(&m, down(y - DOT, base.mix(Color::WHITE, 0.10), y + DOT, base.mix(Color::BLACK, 0.05)));
        let ring = m.clone().without(&a.circle(x, y, DOT - 0.7));
        a.fill(&ring, Color::BLACK.alpha(if lit { 0.16 } else { 0.10 }));
        if s.hover && s.able[i] {
            let d = match b {
                Button::Close => format!("M{} {}l5 5m0-5l-5 5", x - 2.5, y - 2.5),
                Button::Minimize => format!("M{} {y}h6.4", x - 3.2),
                Button::Zoom => format!("M{} {y}h6.4m-3.2-3.2v6.4", x - 3.2),
            };
            let g = a.stroke(&d, 1.35);
            a.fill(&g, Color::BLACK.alpha(0.58));
        }
    }
    a.pixels()
}

/// Which button is at a point, measured from the left end of the strip and the buttons' row.
pub fn button_at(x: f32, dy: f32) -> Option<Button> {
    let i = ((x - FIRST) / PITCH).round();
    let near = (x - FIRST - i * PITCH).abs() <= PITCH * 0.5 && dy.abs() <= 11.0;
    (near && (0.0..3.0).contains(&i)).then(|| Button::ALL[i as usize])
}

/// Somewhere on the strip that counts as the button group, for bringing out the symbols.
pub fn near_buttons(x: f32, dy: f32) -> bool {
    x > FIRST - 11.0 && x < FIRST + PITCH * 2.0 + 11.0 && dy.abs() <= 11.0
}

/// A window's own buttons, painted over with the colours found right beside them.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// Width in from the right edge of the window.
    pub w: i32,
    /// One colour per row, from the window's top edge down.
    pub rows: Vec<[u8; 3]>,
}

/// Everything there is to a title strip, in pixels.
pub struct Strip<'a> {
    /// Width of the window.
    pub w: i32,
    /// Rows above the window's own top edge, and rows laid over it.
    pub above: i32,
    pub over: i32,
    /// Top corners, and the corners Windows itself gives the window underneath.
    pub radius: f32,
    pub native: f32,
    /// Room around the strip for its shadow.
    pub margin: i32,
    pub color: Color,
    pub cover: Option<&'a Cover>,
    pub lights: &'a Pixels,
    /// Hide the hairline along the window's own top edge.
    pub seam: bool,
    /// The title as an opacity mask, already cut to fit.
    pub title: Option<&'a Pixels>,
    pub ink: Color,
    pub scale: f32,
    pub active: bool,
}

impl Strip<'_> {
    /// Size of the finished picture. The window's top-left corner is at (margin, margin + above).
    pub fn size(&self) -> (i32, i32) {
        let below = self.over.max(self.cover.map_or(0, |c| c.rows.len() as i32)).max(self.native.ceil() as i32).max(self.seam as i32);
        (self.w + self.margin * 2, self.margin + self.above + below)
    }

    /// The row the buttons and title are centred on.
    pub fn middle(&self) -> f32 {
        (self.above + self.over) as f32 * 0.5
    }

    pub fn draw(&self) -> Pixels {
        let (w, h) = self.size();
        let (m, k) = (self.margin, self.scale);
        let tall = self.above + self.over;
        let mut out = Pixels::new(w as u32, h as u32);
        let dark = self.color.luma() < 0.5;
        // How strongly the shadow shows at each whole pixel of distance.
        let (sigma, peak) = (9.5 * k, if self.active { 0.30 } else { 0.17 });
        let fall: Vec<f32> = (0..(m + 2).max(1)).map(|d| peak * (-((d * d) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let reach = m as f32;
        let edge = if dark { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.17) };
        let fill = [self.color.b, self.color.g, self.color.r];
        let r = self.radius;
        // Distance outside a shape with rounded top corners and no bottom.
        let dist = |x: f32, y: f32| {
            let (qx, qy) = ((x - self.w as f32 * 0.5).abs() - self.w as f32 * 0.5 + r, r - y);
            if qx > 0.0 && qy > 0.0 {
                (qx * qx + qy * qy).sqrt() - r
            } else {
                qx.max(qy) - r
            }
        };
        for y in 0..(m + tall) {
            let sy = (y - m) as f32 + 0.5;
            // The window's own shadow takes over level with its top edge, where it has one.
            let shaded = y < m + self.above;
            let fade = clamp01((m + self.above - y) as f32 / (self.above as f32 * 0.85).max(1.0));
            for x in 0..w {
                // The long middle part is the same all the way across.
                if sy > r.max(1.0) && x > m + 1 && x < m + self.w - 2 {
                    let i = ((y * w + x) * 4) as usize;
                    put(&mut out.data[i..i + 4], fill, 1.0);
                    continue;
                }
                let sx = (x - m) as f32 + 0.5;
                let d = dist(sx, sy);
                let cover = clamp01(0.5 - d);
                let mut px = [0.0f32; 4];
                if cover < 1.0 && shaded {
                    // Cast from a little lower down, so it is faintest along the top.
                    let s = dist(sx, sy - 5.0 * k).max(0.0);
                    px[3] = fall[(s as usize).min(fall.len() - 1)] * clamp01((reach - s) / (reach * 0.5).max(1.0)) * fade;
                }
                if cover > 0.0 {
                    let line = clamp01(1.0 - (d + 0.9).abs()) * edge.a;
                    let e = [edge.b, edge.g, edge.r];
                    for c in 0..3 {
                        px[c] = (fill[c] * (1.0 - line) + e[c] * line) * cover;
                    }
                    px[3] = cover + px[3] * (1.0 - cover);
                }
                let i = ((y * w + x) * 4) as usize;
                for c in 0..4 {
                    out.data[i + c] = (px[c] * 255.0 + 0.5) as u8;
                }
            }
        }
        // Fill in the notches that the window's own rounded corners leave below the strip.
        let n = self.native.ceil() as i32;
        if self.over == 0 {
            for y in 0..n {
                for x in 0..n {
                    let (dx, dy) = (self.native - x as f32 - 0.5, self.native - y as f32 - 0.5);
                    // A little generous, to hide the window's own hairline as well.
                    let a = clamp01((dx * dx + dy * dy).sqrt() - self.native + 1.6);
                    for px in [m + x, m + self.w - 1 - x] {
                        let i = (((m + self.above + y) * w + px) * 4) as usize;
                        put(&mut out.data[i..i + 4], fill, a);
                    }
                }
            }
        }
        if self.seam {
            let i = (((m + self.above) * w + m) * 4) as usize;
            out.data[i..i + self.w as usize * 4].chunks_exact_mut(4).for_each(|p| put(p, fill, 1.0));
        }
        if let Some(c) = self.cover {
            for (y, row) in c.rows.iter().enumerate() {
                let i = (((m + self.above + y as i32) * w + m + self.w - c.w) * 4) as usize;
                let rgb = row.map(|v| v as f32 / 255.0);
                for p in out.data[i..i + c.w as usize * 4].chunks_exact_mut(4) {
                    put(p, rgb, 1.0);
                }
            }
        }
        let mid = m as f32 + self.middle();
        let at = (m as f32 + (FIRST - LIGHTS.1 * 0.5) * k, mid - LIGHTS.1 * 0.5 * k);
        lay(&mut out, self.lights, at.0.round() as i32, at.1.round() as i32);
        if let Some(t) = self.title {
            let clear = (FIRST + PITCH * 2.0 + 18.0) * k;
            // Centred, or as near to it as the buttons allow.
            let x = ((self.w - t.w as i32) as f32 * 0.5).max(clear);
            stamp(&mut out, t, m + x.round() as i32, (mid - t.h as f32 * 0.5).round() as i32, self.ink);
        }
        out
    }
}

fn put(p: &mut [u8], bgr: [f32; 3], a: f32) {
    for c in 0..3 {
        p[c] = ((bgr[c] * a + p[c] as f32 / 255.0 * (1.0 - a)) * 255.0 + 0.5) as u8;
    }
    p[3] = ((a + p[3] as f32 / 255.0 * (1.0 - a)) * 255.0 + 0.5) as u8;
}

/// Lay one picture over another.
fn lay(out: &mut Pixels, top: &Pixels, x: i32, y: i32) {
    each(out, top, x, y, |d, s| {
        let ia = 255 - s[3] as u32;
        for c in 0..4 {
            d[c] = (s[c] as u32 + (d[c] as u32 * ia + 127) / 255).min(255) as u8;
        }
    });
}

/// Print a mask in one colour.
fn stamp(out: &mut Pixels, mask: &Pixels, x: i32, y: i32, ink: Color) {
    each(out, mask, x, y, |d, s| put(d, [ink.b, ink.g, ink.r], s[3] as f32 / 255.0 * ink.a));
}

fn each(out: &mut Pixels, top: &Pixels, x: i32, y: i32, f: impl Fn(&mut [u8], &[u8])) {
    for sy in 0..top.h as i32 {
        for sx in 0..top.w as i32 {
            let (dx, dy) = (x + sx, y + sy);
            if dx >= 0 && dy >= 0 && dx < out.w as i32 && dy < out.h as i32 {
                let (i, j) = (((dy * out.w as i32 + dx) * 4) as usize, ((sy * top.w as i32 + sx) * 4) as usize);
                f(&mut out.data[i..i + 4], &top.data[j..j + 4]);
            }
        }
    }
}

/// A patch that makes a window's lower corner look rounder.
///
/// What lies behind the corner cannot be seen, but the sliver to fill is only a few pixels wide, so
/// it is carried over from just outside the window, shadow and all. `around` is a picture of the
/// screen `2r` pixels square with the corner of the window at its middle.
pub fn patch(around: &Pixels, r: i32, left: bool, rim: Color) -> Pixels {
    let mut out = Pixels::new(r as u32, r as u32);
    let side = |x: i32| if left { x } else { 2 * r - 1 - x } as u32;
    for up in 0..r {
        for inward in 0..r {
            let (dx, dy) = (r as f32 - inward as f32 - 0.5, r as f32 - up as f32 - 0.5);
            let d = (dx * dx + dy * dy).sqrt() - r as f32;
            let a = clamp01(d + 0.5);
            let line = clamp01(1.0 - (d + 0.4).abs()) * rim.a;
            if a <= 0.0 && line <= 0.0 {
                continue;
            }
            // Mirrored across whichever edge is nearer, easing from one to the other.
            let beside = around.at(side(r - 1 - inward), (r - 1 - up) as u32);
            let beneath = around.at(side(r + inward), (r + up) as u32);
            let t = (inward as f32 + 0.5) / (inward + up + 1) as f32;
            let x = if left { inward } else { r - 1 - inward };
            let i = (((r - 1 - up) * r + x) * 4) as usize;
            let rgb: [f32; 3] = std::array::from_fn(|c| (beside[c] as f32 * (1.0 - t) + beneath[c] as f32 * t) / 255.0);
            put(&mut out.data[i..i + 4], rgb, a);
            put(&mut out.data[i..i + 4], [rim.b, rim.g, rim.r], line);
        }
    }
    out
}

/// A pane of light with a bright edge, to show where a window will go.
pub fn pane(w: i32, h: i32, r: f32, k: f32) -> Pixels {
    let mut out = Pixels::new(w.max(1) as u32, h.max(1) as u32);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((x as f32 + 0.5).min(w as f32 - x as f32 - 0.5), (y as f32 + 0.5).min(h as f32 - y as f32 - 0.5));
            let d = if dx < r && dy < r { ((r - dx).powi(2) + (r - dy).powi(2)).sqrt() - r } else { -dx.min(dy) };
            let (inside, rim) = (clamp01(0.5 - d), clamp01(1.0 - (d + 1.2 * k).abs() / (1.1 * k)));
            let i = ((y * w + x) * 4) as usize;
            put(&mut out.data[i..i + 4], [1.0; 3], inside * (0.26 + 0.44 * rim));
        }
    }
    out
}

/// The colour most of a row of pixels shares, if there is one.
pub fn prevailing(bgra: &[u8]) -> Option<Color> {
    let px: Vec<[i32; 3]> = bgra.chunks_exact(4).map(|p| [p[2] as i32, p[1] as i32, p[0] as i32]).collect();
    let near = |a: &[i32; 3], b: &[i32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 6);
    let step = (px.len() / 24).max(1);
    let (n, c) = px.iter().step_by(step).map(|c| (px.iter().filter(|p| near(p, c)).count(), *c)).max_by_key(|v| v.0)?;
    (n * 10 >= px.len() * 6).then(|| hex((c[0] << 16 | c[1] << 8 | c[2]) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(cover: Option<&Cover>, native: f32, over: i32) -> Pixels {
        let l = lights(&Lights { active: true, hover: false, pressed: None, able: [true; 3], dark: false }, 1.0);
        let s = Strip {
            w: 400,
            above: 28,
            over,
            radius: 18.0,
            native,
            margin: 20,
            color: hex(0xf0f2f5),
            cover,
            lights: &l,
            seam: false,
            title: None,
            ink: Color::BLACK,
            scale: 1.0,
            active: true,
        };
        let p = s.draw();
        assert_eq!((p.w as i32, p.h as i32), s.size());
        p
    }

    #[test]
    fn buttons_are_found_where_they_are_drawn() {
        let p = sample(None, 0.0, 0);
        for (i, want) in Button::ALL.into_iter().enumerate() {
            let x = FIRST + i as f32 * PITCH;
            assert_eq!(button_at(x, 0.0), Some(want));
            let c = p.at(20 + x as u32, 20 + 14);
            let w = want.color();
            let near = |a: u8, b: f32| (a as f32 / 255.0 - b).abs() < 0.08;
            assert!(near(c[2], w.r) && near(c[1], w.g) && near(c[0], w.b), "{want:?}: {c:?}");
        }
        assert_eq!(button_at(2.0, 0.0), None);
        assert_eq!(button_at(FIRST + PITCH * 3.0, 0.0), None);
        assert_eq!(button_at(FIRST, 20.0), None);
    }

    #[test]
    fn a_strip_is_solid_inside_and_rounded_at_the_top() {
        let p = sample(None, 8.0, 0);
        assert_eq!(p.at(200, 21)[3], 255);
        assert!(p.at(20, 20)[3] < 90, "the corner shows only shadow");
        assert_eq!(p.at(21, 20 + 27)[3], 255, "square where it meets the window");
        assert!(p.at(0, 20)[3] < 12, "the shadow has faded out at the edge of the picture");
        // Notches under the strip are filled, and the window itself is left alone.
        assert_eq!((p.at(20, 48)[3], p.at(419, 48)[3]), (255, 255));
        assert_eq!((p.at(28, 56 - 1)[3], p.at(200, 50)[3]), (0, 0));
    }

    #[test]
    fn a_cover_hides_exactly_the_buttons() {
        let c = Cover { w: 138, rows: (0..32).map(|i| [i as u8, 0, 0]).collect() };
        let p = sample(Some(&c), 8.0, 0);
        assert_eq!(p.at(20 + 400 - 138, 48 + 31), [31, 0, 0, 255]);
        assert_eq!(p.at(20 + 399, 48), [0, 0, 0, 255], "the corner too");
        assert_eq!(p.at(20 + 400 - 139, 48 + 31)[3], 0);
    }

    #[test]
    fn a_patch_continues_what_is_outside() {
        let r = 16;
        // Blue beside the window, red beneath it, and white where the window is.
        let mut around = Pixels::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                let c = if y >= 16 {
                    [0, 0, 255, 255]
                } else if x < 16 {
                    [255, 0, 0, 255]
                } else {
                    [255, 255, 255, 255]
                };
                let i = (y * 32 + x) * 4;
                around.data[i..i + 4].copy_from_slice(&c);
            }
        }
        let p = patch(&around, r, true, Color::CLEAR);
        assert_eq!(p.at(15, 0)[3], 0, "the inside of the window is left alone");
        let corner = p.at(0, 15);
        assert!(corner[3] == 255 && corner[0] > 90 && corner[2] > 90, "{corner:?}");
        let (side, foot) = (p.at(0, 4), p.at(11, 15));
        assert!(side[0] > side[2] && foot[2] > foot[0], "{side:?} {foot:?}");
        // The right-hand corner is the mirror image.
        let mut flip = Pixels::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                let i = ((y * 32 + x) * 4) as usize;
                flip.data[i..i + 4].copy_from_slice(&around.at(31 - x, y));
            }
        }
        let q = patch(&flip, r, false, Color::CLEAR);
        assert!((0..16).all(|y| (0..16).all(|x| p.at(x, y) == q.at(15 - x, y))));
    }

    #[test]
    fn prevailing_colour() {
        let row = |f: &dyn Fn(usize) -> [u8; 4]| (0..100).flat_map(f).collect::<Vec<u8>>();
        assert_eq!(prevailing(&row(&|i| if i % 5 == 0 { [0, 0, 0, 255] } else { [10, 20, 30, 255] })), Some(hex(0x1e140a)));
        assert_eq!(prevailing(&row(&|i| [(i * 2) as u8, 0, 0, 255])), None, "a picture has no single colour");
    }
}
