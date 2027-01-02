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
/// Height of the menu bar.
pub const MENU_BAR: f32 = 30.0;

/// Whether the space that begins this far below the top of a screen is what is kept there for strips: right below the
/// menu bar, or at the very top where there is none. Otherwise, something of another program is in between.
pub fn kept(top: f32) -> bool {
    // The borders of a maximised window count for some programs.
    [0.0, MENU_BAR].iter().any(|t| (t - 9.0..=t + 1.0).contains(&top))
}
/// From the left edge to the middle of the first button, and from one button to the next.
pub const FIRST: f32 = 21.0;
pub const PITCH: f32 = 21.0;
const DOT: f32 = 6.5;
/// The picture of all three buttons, whose middle lies on the first button's row.
pub const LIGHTS: (f32, f32) = (64.0, 22.0);
/// What they take up at the end of a title row.
pub const ROOM: f32 = FIRST + PITCH * 2.0 + 11.0;

/// How the buttons are lined up, from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    /// Red, yellow, green, for the left end of a title row.
    Usual,
    /// The other way round for the right end, so that red is the outermost there too.
    Mirrored,
    /// Nothing but the red one, where there is no room for more.
    Lone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lights {
    pub order: Order,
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
        let slot = match s.order {
            Order::Lone if i > 0 => break,
            Order::Mirrored => 2 - i,
            _ => i,
        };
        let (x, y) = (LIGHTS.1 * 0.5 + slot as f32 * PITCH, LIGHTS.1 * 0.5);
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

/// Where in a title row the buttons are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub order: Order,
    /// From the end of the row to the middle of the red one. The others follow further in.
    first: f32,
    /// How large everything is, where the usual size would not fit.
    size: f32,
}

impl Seat {
    /// At the left end, where they are on a Mac.
    pub const LEFT: Seat = Seat { order: Order::Usual, first: FIRST, size: 1.0 };

    /// At the right end, in place of other buttons that took up this much room.
    pub fn right(room: f32) -> Seat {
        let size = (room / ROOM).min(1.0);
        if size > 0.76 {
            Seat { order: Order::Mirrored, first: FIRST * size, size }
        } else {
            Seat { order: Order::Lone, first: (room * 0.5).min(FIRST), size: 1.0 }
        }
    }

    pub fn is_right(&self) -> bool {
        self.order != Order::Usual
    }

    /// The middle of a button in a row this wide.
    pub fn at(&self, b: Button, w: f32) -> f32 {
        let d = self.first + b as usize as f32 * PITCH * self.size;
        if self.is_right() {
            w - d
        } else {
            d
        }
    }

    /// Where a point would be if the buttons were in their usual place.
    fn usual(&self, x: f32, dy: f32, w: f32) -> (f32, f32) {
        let x = if self.is_right() { w - x } else { x };
        (FIRST + (x - self.first) / self.size, dy / self.size)
    }

    /// Like the function of that name, for a row this wide.
    pub fn button_at(&self, x: f32, dy: f32, w: f32) -> Option<Button> {
        let (x, dy) = self.usual(x, dy, w);
        button_at(x, dy).filter(|b| self.order != Order::Lone || *b == Button::Close)
    }

    pub fn near_buttons(&self, x: f32, dy: f32, w: f32) -> bool {
        let (x, dy) = self.usual(x, dy, w);
        near_buttons(x, dy) && (self.order != Order::Lone || x < FIRST + 11.0)
    }

    /// The scale to draw them in, and where their picture goes in a row whose middle and width are these.
    pub fn picture(&self, w: f32, middle: f32, k: f32) -> (f32, (i32, i32)) {
        let (k2, half) = (k * self.size, LIGHTS.1 * 0.5 * k * self.size);
        let first = if self.order == Order::Mirrored { Button::Zoom } else { Button::Close };
        (k2, ((self.at(first, w / k) * k - half).round() as i32, (middle - half).round() as i32))
    }
}

/// Part of a window's title row, painted over with the colours found right beside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// Width in from the edge of the window.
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
    /// The colours from left to right, where there is more than one.
    pub blend: Option<&'a [[u8; 3]]>,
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
        // A window that fills the screen has no edges to show.
        let line = if m == 0 { 0.0 } else { 1.0 };
        let edge = if dark { Color::WHITE.alpha(0.16 * line) } else { Color::BLACK.alpha(0.17 * line) };
        let even = [self.color.b, self.color.g, self.color.r];
        let blend = self.blend.filter(|b| !b.is_empty() && self.w > 0);
        // A window that has just been made wider has more columns than have been looked at.
        let fill = |x: i32| {
            let at = |b: &[[u8; 3]]| b[((x - m).clamp(0, self.w - 1) as usize * b.len() / self.w as usize).min(b.len() - 1)];
            blend.map_or(even, |b| at(b).map(|v| v as f32 / 255.0))
        };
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
                    put(&mut out.data[i..i + 4], fill(x), 1.0);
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
                    let (e, fill) = ([edge.b, edge.g, edge.r], fill(x));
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
                        put(&mut out.data[i..i + 4], fill(px), a);
                    }
                }
            }
        }
        if self.seam {
            let i = (((m + self.above) * w + m) * 4) as usize;
            (m..).zip(out.data[i..i + self.w as usize * 4].chunks_exact_mut(4)).for_each(|(x, p)| put(p, fill(x), 1.0));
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
        let (_, at) = Seat::LEFT.picture(self.w as f32, mid, k);
        lay(&mut out, self.lights, m + at.0, at.1);
        if let Some(t) = self.title {
            let clear = (FIRST + PITCH * 2.0 + 18.0) * k;
            // Centred, or as near to it as the buttons allow.
            let x = ((self.w - t.w as i32) as f32 * 0.5).max(clear);
            stamp(&mut out, t, m + x.round() as i32, (mid - t.h as f32 * 0.5).round() as i32, self.ink);
        }
        out
    }
}

/// The round buttons in a window's own title row, along with what hides the ones that it had there.
pub struct Inlay<'a> {
    /// Size of the picture. Its right end is that of the window, and its top as well.
    pub w: i32,
    pub h: i32,
    /// Hides the window's own buttons, at the right end.
    pub cover: &'a Cover,
    /// Hides an icon or a name at the left end.
    pub side: Option<&'a Cover>,
    /// The hairline around the window, which is left alone, and how round the window's corners are.
    pub line: i32,
    pub native: f32,
    pub lights: &'a Pixels,
    /// Where those go.
    pub at: (i32, i32),
    pub scale: f32,
}

impl Inlay<'_> {
    pub fn draw(&self) -> Pixels {
        let mut out = Pixels::new(self.w as u32, self.h as u32);
        for (c, right) in [(Some(self.cover), true), (self.side, false)] {
            let Some(c) = c else { continue };
            for (y, row) in c.rows.iter().enumerate().take(self.h as usize).skip(self.line as usize) {
                let rgb = row.map(|v| v as f32 / 255.0);
                for i in self.line..c.w.min(self.w) {
                    // It is as round at the corner as the window, and ends gently where it meets the rest of the row.
                    let (dx, dy) = (self.native - i as f32 - 0.5, self.native - y as f32 - 0.5);
                    let corner = if dx > 0.0 && dy > 0.0 { self.native - self.line as f32 - dx.hypot(dy) + 0.5 } else { 1.0 };
                    let end = (c.w - i) as f32 / (4.0 * self.scale);
                    let x = if right { self.w - 1 - i } else { i };
                    let p = ((y as i32 * self.w + x) * 4) as usize;
                    put(&mut out.data[p..p + 4], rgb, clamp01(corner) * clamp01(end));
                }
            }
        }
        lay(&mut out, self.lights, self.at.0, self.at.1);
        out
    }
}

/// Up to where there is something at the left end of a title row, such as an icon or a name, given a picture
/// of it and the colours it has where there is nothing. 0 if there is nothing in the first `need` pixels. None
/// if another part of the window begins before there has been nothing for `gap` pixels.
pub fn cleared(px: &Pixels, bare: &[[u8; 3]], need: i32, gap: i32) -> Option<i32> {
    let (w, h) = (px.w as i32, (px.h as i32).min(bare.len() as i32));
    let same = |x: i32, y: i32| (0..3).all(|c| px.at(x as u32, y as u32)[c].abs_diff(bare[y as usize][c]) <= 9);
    // The first rows may belong to the hairline around the window.
    let plain = |x: i32| (2..h - 1).all(|y| same(x, y));
    // Names and icons are in the middle of the row. What goes all the way up and down is something else.
    let ground = |x: i32| same(x, 3) && same(x, h - 3);
    let mut last = None;
    for x in 0..w {
        let since = last.map_or(x, |l| x - l);
        if x >= need && since >= gap {
            return Some(if last.is_some() { x } else { 0 });
        }
        if !ground(x) {
            return None;
        }
        if !plain(x) {
            last = Some(x);
        }
    }
    None
}

/// From where on there is nothing for `gap` pixels in a part of a title row, as far as can be told without
/// knowing what it looks like where there is nothing. None if another part of the window begins before that.
pub fn begins(px: &Pixels, gap: i32) -> Option<i32> {
    let (w, h) = (px.w as i32, px.h as i32);
    if h < 8 {
        return None;
    }
    let at = |x: i32, y: i32, c: usize| px.at(x as u32, y as u32)[c] as i32;
    let same = |a: i32, b: i32, y: i32| (0..3).all(|c| (at(a, y, c) - at(b, y, c)).abs() <= 9);
    // What is in the middle has no other colour than what is above and below it, apart from a gradient.
    let flat = |x: i32| {
        (2..h - 1).all(|y| {
            (0..3).all(|c| {
                let (a, b) = (at(x, 3, c), at(x, h - 3, c));
                (a.min(b) - 12..=a.max(b) + 12).contains(&at(x, y, c))
            })
        })
    };
    let mut from = 0;
    for x in 0..w {
        if !same(0, x, 3) || !same(0, x, h - 3) {
            return None;
        }
        if !flat(x) {
            from = x + 1;
        } else if !(2..h - 1).all(|y| same(from, x, y)) {
            from = x;
        }
        if x - from >= gap {
            return Some(from);
        }
    }
    None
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

/// Which corner of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corner {
    pub left: bool,
    pub top: bool,
}

/// A patch that makes a corner of a window look rounder.
///
/// What lies behind the corner cannot be seen, but the sliver to fill is only a few pixels wide, so
/// it is carried over from just outside the window, shadow and all. `around` is a picture of the
/// screen `2r` pixels square with the corner of the window at its middle. Only `beyond` rows of it past
/// the window's edge show what is behind; further on there is something else, such as the menu bar.
pub fn patch(around: &Pixels, r: i32, corner: Corner, beyond: i32, rim: Color) -> Pixels {
    let mut out = Pixels::new(r as u32, r as u32);
    let side = |x: i32| if corner.left { x } else { 2 * r - 1 - x } as u32;
    let row = |y: i32| if corner.top { 2 * r - 1 - y } else { y } as u32;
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
            let beside = around.at(side(r - 1 - inward), row(r - 1 - up));
            let beneath = around.at(side(r + inward), row(r + up.min(beyond - 1).max(0)));
            let t = if beyond > 0 { (inward as f32 + 0.5) / (inward + up + 1) as f32 } else { 0.0 };
            let x = if corner.left { inward } else { r - 1 - inward };
            let y = if corner.top { up } else { r - 1 - up };
            let i = ((y * r + x) * 4) as usize;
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

/// A row of pixels as colours from left to right, if they only change little by little: a gradient, or glass. Nothing if
/// there is something in it that has an end, or if it has the same colour all along.
pub fn blended(bgra: &[u8]) -> Option<Vec<[u8; 3]>> {
    let px: Vec<[u8; 3]> = bgra.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
    let apart = |a: &[u8; 3], b: &[u8; 3]| (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
    let first = px.first()?;
    let even = px.iter().all(|p| apart(p, first) <= 2);
    // Glass is a little restless, so what counts is where it is a few pixels further on.
    let smooth = px.windows(5).all(|w| apart(&w[0], &w[4]) <= 20);
    (!even && smooth).then_some(px)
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

    fn look(order: Order) -> Lights {
        Lights { order, active: true, hover: false, pressed: None, able: [true; 3], dark: false }
    }

    fn sample(cover: Option<&Cover>, native: f32, over: i32) -> Pixels {
        let l = lights(&look(Order::Usual), 1.0);
        let s = strip(&l, cover, native, over);
        let p = s.draw();
        assert_eq!((p.w as i32, p.h as i32), s.size());
        p
    }

    fn strip<'a>(l: &'a Pixels, cover: Option<&'a Cover>, native: f32, over: i32) -> Strip<'a> {
        Strip {
            w: 400,
            above: 28,
            over,
            radius: 18.0,
            native,
            margin: 20,
            color: hex(0xf0f2f5),
            blend: None,
            cover,
            lights: l,
            seam: false,
            title: None,
            ink: Color::BLACK,
            scale: 1.0,
            active: true,
        }
    }

    #[test]
    fn a_strip_on_a_window_that_fills_the_screen_has_no_edges() {
        let l = lights(&look(Order::Usual), 1.0);
        let p = Strip { radius: 0.0, margin: 0, ..strip(&l, None, 0.0, 0) }.draw();
        let plain = [0xf5, 0xf2, 0xf0, 255];
        assert!([(0, 0), (0, 14), (399, 27), (200, 0), (399, 0)].iter().all(|(x, y)| p.at(*x, *y) == plain));
        // Anywhere else, there is a fine line all around it.
        assert!(sample(None, 8.0, 0).at(20, 20 + 24) != plain);
    }

    #[test]
    fn strips_keep_to_their_room() {
        // Maximised below the menu bar, without one, and with borders that count.
        assert!([58.0, 28.0, 50.0, 20.0].iter().all(|t| kept(t - STRIP)));
        // Right below the menu bar without any room, and with a toolbar of another program in between.
        assert!(![0.0, 30.0, 90.0, 106.0, 68.0].iter().any(|t| kept(t - STRIP)));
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
    fn a_strip_goes_on_with_a_gradient() {
        let row: Vec<u8> = (0..400).flat_map(|x| [(x / 2) as u8, 100, 200, 255]).collect();
        let b = blended(&row).expect("a gradient");
        let l = lights(&look(Order::Usual), 1.0);
        let p = Strip { blend: Some(&b), ..strip(&l, None, 8.0, 0) }.draw();
        for x in [100u32, 200, 390] {
            assert_eq!(p.at(20 + x, 20 + 24), [(x / 2) as u8, 100, 200, 255]);
        }
        // Wider than when it was looked at, it is stretched.
        let wide = Strip { w: 800, blend: Some(&b), ..strip(&l, None, 8.0, 0) }.draw();
        assert_eq!(wide.at(20 + 400, 20 + 24)[0], 100);
        // One colour is one colour, and a tab is not to be drawn up into it.
        let plain = |f: &dyn Fn(i32) -> u8| blended(&(0..400).flat_map(|x| [f(x), 9, 9, 255]).collect::<Vec<u8>>());
        assert_eq!(plain(&|x| 50 + (x % 2) as u8), None);
        assert_eq!(plain(&|x| if (100..180).contains(&x) { 255 } else { 90 }), None);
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
        let low = |left| Corner { left, top: false };
        let p = patch(&around, r, low(true), r, Color::CLEAR);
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
        let q = patch(&flip, r, low(false), r, Color::CLEAR);
        assert!((0..16).all(|y| (0..16).all(|x| p.at(x, y) == q.at(15 - x, y))));
        // And so is the one above it.
        let mut flip = Pixels::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                let i = ((y * 32 + x) * 4) as usize;
                flip.data[i..i + 4].copy_from_slice(&around.at(x, 31 - y));
            }
        }
        let q = patch(&flip, r, Corner { left: true, top: true }, r, Color::CLEAR);
        assert!((0..16).all(|y| (0..16).all(|x| p.at(x, y) == q.at(x, 15 - y))));
        // Right under the menu bar, only what is beside the window counts.
        let q = patch(&flip, r, Corner { left: true, top: true }, 0, Color::CLEAR);
        assert_eq!(q.at(0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn buttons_at_the_right_end_are_the_mirror_image() {
        let (w, k) = (138.0, 1.5);
        let seat = Seat::right(w);
        assert_eq!((seat.at(Button::Close, w), seat.at(Button::Zoom, w)), (w - FIRST, w - FIRST - PITCH * 2.0));
        let cover = Cover { w: 207, rows: vec![[40, 30, 20]; 60] };
        let (k2, at) = seat.picture(207.0, 30.0, k);
        let l = lights(&look(seat.order), k2);
        let p = Inlay { w: 207, h: 60, cover: &cover, side: None, line: 0, native: 12.0, lights: &l, at, scale: k }.draw();
        for b in Button::ALL {
            let x = seat.at(b, w);
            assert_eq!(seat.button_at(x, 0.0, w), Some(b));
            assert!(seat.near_buttons(x, 0.0, w));
            let (c, want) = (p.at((x * k) as u32, 30), b.color());
            let near = |a: u8, b: f32| (a as f32 / 255.0 - b).abs() < 0.08;
            assert!(near(c[2], want.r) && near(c[1], want.g) && near(c[0], want.b), "{b:?}: {c:?}");
        }
        assert_eq!(seat.button_at(20.0, 0.0, w), None);
        // It hides what was there, but leaves the window's round corner alone.
        assert_eq!((p.at(40, 30), p.at(206, 59), p.at(206, 0)[3]), ([40, 30, 20, 255], [40, 30, 20, 255], 0));
    }

    #[test]
    fn buttons_shrink_to_fit_or_make_do_with_one() {
        let small = Seat::right(60.0);
        assert!(small.order == Order::Mirrored && small.at(Button::Zoom, 60.0) > 60.0 - ROOM * 0.9);
        assert_eq!(small.button_at(small.at(Button::Minimize, 60.0), 0.0, 60.0), Some(Button::Minimize));
        // A lone cross.
        let one = Seat::right(30.0);
        assert_eq!((one.order, one.at(Button::Close, 30.0)), (Order::Lone, 15.0));
        assert_eq!((one.button_at(15.0, 0.0, 30.0), one.button_at(-6.0, 0.0, 30.0)), (Some(Button::Close), None));
        assert_eq!(lights(&look(Order::Lone), 1.0).at(32, 11)[3], 0);
    }

    #[test]
    fn the_left_end_is_cleared_up_to_the_end_of_a_name() {
        let bare = vec![[50u8, 40, 30]; 32];
        let row = |marks: &[(i32, i32)], other: i32| {
            let mut p = Pixels::new(300, 32);
            for y in 0..32 {
                for x in 0..300 {
                    let on = (10..22).contains(&y) && marks.iter().any(|m| (m.0..m.1).contains(&x));
                    let c = if x >= other { [200, 200, 200, 255] } else { [[50, 40, 30, 255], [255; 4]][on as usize] };
                    let i = ((y * 300 + x) * 4) as usize;
                    p.data[i..i + 4].copy_from_slice(&c);
                }
            }
            p
        };
        let see = |p: &Pixels| cleared(p, &bare, 78, 12);
        assert_eq!(see(&row(&[], 300)), Some(0));
        assert_eq!(see(&row(&[(12, 28)], 300)), Some(78), "an icon");
        assert_eq!(see(&row(&[(12, 28), (40, 90), (95, 140)], 300)), Some(139 + 12), "an icon and a name of two words");
        assert_eq!(see(&row(&[], 60)), None, "another part of the window begins too soon");
        assert_eq!(see(&row(&[(40, 130)], 135)), None);
        assert_eq!(see(&row(&[], 100)), Some(0));
        assert_eq!(see(&row(&[(40, 299)], 300)), None, "a name that goes on and on");
        // The same from somewhere in the middle, without knowing the colours.
        let see = |p: &Pixels| begins(p, 12);
        assert_eq!(see(&row(&[], 300)), Some(0));
        assert_eq!(see(&row(&[(0, 20), (25, 62)], 300)), Some(62), "the rest of a name");
        assert_eq!(see(&row(&[(5, 62)], 300)), Some(62), "the end of a word, and another one");
        assert_eq!(see(&row(&[(0, 50)], 55)), None, "another part of the window begins too soon");
        assert_eq!(see(&row(&[(0, 300)], 300)), None, "a name that goes on and on");
    }

    #[test]
    fn prevailing_colour() {
        let row = |f: &dyn Fn(usize) -> [u8; 4]| (0..100).flat_map(f).collect::<Vec<u8>>();
        assert_eq!(prevailing(&row(&|i| if i % 5 == 0 { [0, 0, 0, 255] } else { [10, 20, 30, 255] })), Some(hex(0x1e140a)));
        assert_eq!(prevailing(&row(&|i| [(i * 2) as u8, 0, 0, 255])), None, "a picture has no single colour");
    }
}
