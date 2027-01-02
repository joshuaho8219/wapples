//! Turns any app icon into a matching rounded tile.
//!
//! Icons that already fill a square are cut to the tile's outline. Everything else keeps its
//! silhouette and is centred on a plain tile, sized by its visible bounds so that small glyphs
//! and large ones carry the same visual weight.

use super::pixels::Pixels;
use crate::geom::{hex, lerp, rgba, Color};
use crate::settings::IconStyle;

/// Space around the tile, as a fraction of its size, that holds the baked shadow.
pub const MARGIN: f32 = 0.125;
/// Corner radius as a fraction of tile size.
pub const RADIUS: f32 = 0.27;
const POWER: f32 = 2.75;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Analysis {
    pub bounds: Bounds,
    /// The icon is itself a filled square or rounded square.
    pub full: bool,
    pub luma: f32,
    pub saturation: f32,
}

/// Asked for a large version of an icon that only exists small, Windows returns the small one in the
/// middle of a big, thinly outlined box. Returns the part inside that outline, if this is one.
fn framed_small_icon(p: &Pixels) -> Option<(u32, u32, u32, u32)> {
    if p.w < 128 || p.h < 128 {
        return None;
    }
    let edge = p.w / 12;
    let solid = |x: u32, y: u32| p.at(x, y)[3] > 24;
    let (mut x0, mut y0, mut x1, mut y1) = (p.w, p.h, 0, 0);
    for y in edge..p.h - edge {
        for x in edge..p.w - edge {
            if solid(x, y) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || (x1 - x0).max(y1 - y0) * 2 > p.w {
        return None;
    }
    // The outline shows up somewhere along each side's outer strip.
    let ring = [
        (0..edge).any(|d| solid(d, p.h / 2)),
        (0..edge).any(|d| solid(p.w - 1 - d, p.h / 2)),
        (0..edge).any(|d| solid(p.w / 2, d)),
        (0..edge).any(|d| solid(p.w / 2, p.h - 1 - d)),
    ];
    ring.iter().all(|r| *r).then_some((x0, y0, x1, y1))
}

pub fn analyze(p: &Pixels) -> Option<Analysis> {
    let (mut x0, mut y0, mut x1, mut y1) = (p.w, p.h, 0, 0);
    let (mut alpha, mut luma, mut sat) = (0.0f64, 0.0f64, 0.0f64);
    let (ax, ay, bx, by) = framed_small_icon(p).unwrap_or((0, 0, p.w, p.h));
    for y in ay..by {
        for x in ax..bx {
            let c = p.at(x, y);
            if c[3] > 24 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
            let a = c[3] as f64 / 255.0;
            alpha += a;
            let [b, g, r] = [c[0], c[1], c[2]].map(|v| v as f64 / 255.0);
            luma += 0.0722 * b + 0.7152 * g + 0.2126 * r;
            sat += r.max(g).max(b) - r.min(g).min(b);
        }
    }
    if x1 <= x0 || y1 <= y0 || alpha < 1.0 {
        return None;
    }
    let (w, h) = ((x1 - x0) as f64, (y1 - y0) as f64);
    let fill = alpha / (w * h);
    let square = (w / h - 1.0).abs() < 0.08;
    let covers = w.min(h) >= p.w.min(p.h) as f64 * 0.80;
    // Rounded squares keep their edge midpoints solid; circles do too, but fill only 79% of the box.
    let mid = |x: f64, y: f64| p.at((x0 as f64 + x * (w - 1.0)) as u32, (y0 as f64 + y * (h - 1.0)) as u32)[3] > 200;
    let edges = [
        (0.5, 0.02),
        (0.5, 0.98),
        (0.02, 0.5),
        (0.98, 0.5),
        (0.25, 0.03),
        (0.75, 0.03),
        (0.25, 0.97),
        (0.75, 0.97),
        (0.03, 0.25),
        (0.03, 0.75),
        (0.97, 0.25),
        (0.97, 0.75),
    ]
    .iter()
    .all(|&(x, y)| mid(x, y));
    Some(Analysis {
        bounds: Bounds { x: x0 as f32, y: y0 as f32, w: w as f32, h: h as f32 },
        full: square && covers && fill > 0.86 && edges,
        luma: (luma / alpha) as f32,
        saturation: (sat / alpha) as f32,
    })
}

/// Distance to the tile outline in pixels, negative inside. `p` is relative to the tile centre.
fn outline(px: f32, py: f32, half: f32) -> f32 {
    let r = half * 2.0 * RADIUS * 1.18;
    let (qx, qy) = (px.abs() - half + r, py.abs() - half + r);
    if qx > 0.0 && qy > 0.0 {
        let l = (qx.powf(POWER) + qy.powf(POWER)).powf(1.0 / POWER);
        let g = ((qx / l).powf(2.0 * (POWER - 1.0)) + (qy / l).powf(2.0 * (POWER - 1.0))).sqrt();
        (l - r) / g.max(0.2)
    } else {
        qx.max(qy) - r
    }
}

pub struct Backing {
    pub top: Color,
    pub bottom: Color,
    pub alpha: f32,
}

impl Backing {
    pub fn plain(dark: bool) -> Backing {
        if dark {
            Backing { top: hex(0x42454f), bottom: hex(0x23252c), alpha: 1.0 }
        } else {
            Backing { top: hex(0xffffff), bottom: hex(0xe6e9ef), alpha: 1.0 }
        }
    }
    pub fn tinted(c: Color) -> Backing {
        let (h, s, l) = c.to_hsl();
        Backing { top: Color::from_hsl(h, s, (l * 1.18 + 0.05).min(0.86)), bottom: Color::from_hsl(h, s, l * 0.80), alpha: 1.0 }
    }
    pub fn clear(dark: bool) -> Backing {
        let c = if dark { hex(0x5a5e69) } else { hex(0xffffff) };
        Backing { top: c, bottom: c, alpha: if dark { 0.34 } else { 0.40 } }
    }
}

/// Side length of the image `compose` returns for a tile of `size` pixels.
pub fn canvas_size(size: u32) -> u32 {
    size + 2 * (size as f32 * MARGIN).ceil() as u32
}

/// Render an icon at `size` pixels, shadow included. `icon` may be absent for a blank tile.
pub fn compose(icon: Option<&Pixels>, size: u32, style: IconStyle, dark: bool, backing: Option<Backing>) -> Pixels {
    let info = icon.and_then(|i| analyze(i).map(|a| (i, a)));

    if let (IconStyle::Original, Some((ic, a)), true) = (style, &info, backing.is_none()) {
        // Untouched artwork: just fit its bounds, no tile.
        let full = canvas_size(size);
        let mut out = Pixels::new(full, full);
        let c = full as f32 * 0.5;
        let k = size as f32 * 0.94 / a.bounds.w.max(a.bounds.h);
        let (cx, cy) = (a.bounds.x + a.bounds.w * 0.5, a.bounds.y + a.bounds.h * 0.5);
        for y in 0..full {
            for x in 0..full {
                put(&mut out, x, y, fetch(ic, cx, cy, k, x as f32 + 0.5 - c, y as f32 + 0.5 - c));
            }
        }
        return out;
    }

    let light_glyph = info.as_ref().is_some_and(|(_, a)| !a.full && a.luma > 0.80 && a.saturation < 0.22);
    let dark_glyph = info.as_ref().is_some_and(|(_, a)| !a.full && a.luma < 0.16 && a.saturation < 0.15);
    let clear = style == IconStyle::Clear;
    let bg = backing.unwrap_or_else(|| match style {
        IconStyle::Clear => Backing::clear(dark),
        // Pale glyphs vanish on white, and black ones on charcoal, so swap the backing for those.
        IconStyle::Dark if dark_glyph => Backing::plain(false),
        IconStyle::Dark => Backing::plain(true),
        _ if light_glyph => Backing { top: hex(0x6f7787), bottom: hex(0x454b58), alpha: 1.0 },
        _ => Backing::plain(false),
    });
    let is_full = info.as_ref().is_some_and(|(_, a)| a.full);
    let glyph = info.as_ref().map(|(ic, a)| {
        let b = a.bounds;
        // Oversize full-bleed art slightly so its own rounded corners fall outside ours.
        let k = if a.full { size as f32 * 1.035 / b.w.min(b.h) } else { size as f32 * 0.72 / b.w.max(b.h) };
        (*ic, b.x + b.w * 0.5, b.y + b.h * 0.5, k)
    });

    on_tile(size, &bg, |px, py| {
        let (ic, gx, gy, k) = glyph?;
        let g = fetch(ic, gx, gy, k, px, py);
        Some(if clear { monochrome(g, is_full, dark) } else { g })
    })
}

/// A tile from artwork that was drawn for it: the right size already, and filling it edge to edge.
pub fn art(px: &Pixels, size: u32, style: IconStyle, dark: bool) -> Pixels {
    let clear = style == IconStyle::Clear;
    let bg = if clear { Backing::clear(dark) } else { Backing { top: Color::CLEAR, bottom: Color::CLEAR, alpha: 0.0 } };
    let half = px.w as f32 * 0.5;
    on_tile(size, &bg, |x, y| {
        let g = px.bilinear(half + x, half + y);
        Some(if clear { monochrome(g, true, dark) } else { g })
    })
}

/// Draw the tile itself: outline, backing, glass rim and shadow. `content` gives the pixel at a
/// distance from the tile's centre.
fn on_tile(size: u32, bg: &Backing, content: impl Fn(f32, f32) -> Option<[f32; 4]>) -> Pixels {
    let full = canvas_size(size);
    let mut out = Pixels::new(full, full);
    let half = size as f32 * 0.5;
    let c = full as f32 * 0.5;
    let (sigma, drop) = (size as f32 * 0.045, size as f32 * 0.035);
    let solid = if bg.alpha == 0.0 { 1.0 } else { bg.alpha.max(0.4) };
    for y in 0..full {
        for x in 0..full {
            let (px, py) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = outline(px, py, half);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let sd = outline(px, py - drop, half).max(0.0);
            let shadow = 0.26 * solid * (-sd * sd / (2.0 * sigma * sigma)).exp() * (1.0 - cover);
            let mut col = [0.0, 0.0, 0.0, shadow];
            if cover > 0.0 {
                let t = (py + half) / size as f32;
                let b = bg.top.mix(bg.bottom, t.clamp(0.0, 1.0));
                let mut c4 = [b.b * bg.alpha, b.g * bg.alpha, b.r * bg.alpha, bg.alpha];
                if let Some(g) = content(px, py) {
                    for i in 0..4 {
                        c4[i] = g[i] + c4[i] * (1.0 - g[3]);
                    }
                }
                // Glass edge: lit from the upper left, with a weaker return on the lower right.
                let depth = -d;
                let rim = (1.0 - depth / (size as f32 * 0.022).max(1.0)).clamp(0.0, 1.0);
                let len = (px * px + py * py).sqrt().max(1.0);
                let facing = -(px * 0.52 + py * 0.854) / len;
                let shine = rim * (0.14 + 0.46 * facing.max(0.0).powf(1.3) + 0.22 * (-facing).max(0.0).powf(1.8)) + 0.05 * (1.0 - t);
                for (i, v) in c4.iter_mut().enumerate() {
                    *v = if i < 3 { *v + (1.0 - *v) * shine } else { (*v + (1.0 - *v) * shine).min(1.0) };
                }
                for i in 0..4 {
                    col[i] = c4[i] * cover + col[i] * (1.0 - cover) * (i == 3) as u8 as f32;
                }
                col[3] = c4[3] * cover + shadow;
            }
            put(&mut out, x, y, col);
        }
    }
    out
}

fn fetch(ic: &Pixels, cx: f32, cy: f32, k: f32, px: f32, py: f32) -> [f32; 4] {
    let (sx, sy) = (cx + px / k, cy + py / k);
    let e = 0.5 / k;
    if e > 0.5 {
        ic.sample(sx - e, sy - e, sx + e, sy + e)
    } else {
        ic.bilinear(sx, sy)
    }
}

fn monochrome(g: [f32; 4], full: bool, dark: bool) -> [f32; 4] {
    if g[3] <= 0.0 {
        return g;
    }
    let l = (0.0722 * g[0] + 0.7152 * g[1] + 0.2126 * g[2]) / g[3];
    // Full tiles keep their detail as light and shade; glyphs become a single tone.
    let a = if full { g[3] * lerp(0.10, 0.90, l) } else { g[3] * lerp(0.95, 0.60, l) };
    let v = if dark || full { 1.0 } else { 0.16 };
    [v * a, v * a, v * a, a]
}

fn put(o: &mut Pixels, x: u32, y: u32, c: [f32; 4]) {
    let i = (y as usize * o.w as usize + x as usize) * 4;
    let a = c[3].clamp(0.0, 1.0);
    for k in 0..3 {
        o.data[i + k] = (c[k].clamp(0.0, a) * 255.0 + 0.5) as u8;
    }
    o.data[i + 3] = (a * 255.0 + 0.5) as u8;
}

/// A stable, pleasant colour for something that has no icon of its own.
pub fn hue_for(name: &str) -> Color {
    let h = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let c = Color::from_hsl((h % 360) as f32 / 360.0, 0.55, 0.52);
    rgba(c.r, c.g, c.b, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(n: u32, f: impl Fn(f32, f32) -> bool, c: [u8; 4]) -> Pixels {
        let mut p = Pixels::new(n, n);
        for y in 0..n {
            for x in 0..n {
                if f((x as f32 + 0.5) / n as f32 - 0.5, (y as f32 + 0.5) / n as f32 - 0.5) {
                    let i = ((y * n + x) * 4) as usize;
                    p.data[i..i + 4].copy_from_slice(&c);
                }
            }
        }
        p
    }

    #[test]
    fn tells_tiles_from_glyphs() {
        let red = [40, 40, 220, 255];
        assert!(analyze(&shape(128, |_, _| true, red)).unwrap().full);
        let rounded = |x: f32, y: f32| {
            let (qx, qy) = (x.abs() - 0.38, y.abs() - 0.38);
            x.abs() < 0.48 && y.abs() < 0.48 && (qx < 0.0 || qy < 0.0 || qx * qx + qy * qy < 0.01)
        };
        assert!(analyze(&shape(128, rounded, red)).unwrap().full);
        assert!(!analyze(&shape(128, |x, y| x * x + y * y < 0.24, red)).unwrap().full, "circle");
        assert!(!analyze(&shape(128, |x, y| x.abs() < 0.48 && y.abs() < 0.2, red)).unwrap().full, "wide bar");
        assert!(!analyze(&shape(128, |x, y| x.abs() < 0.1 && y.abs() < 0.1, red)).unwrap().full, "small square");
        assert!(analyze(&Pixels::new(64, 64)).is_none(), "blank");
    }

    #[test]
    fn small_icons_are_lifted_out_of_their_frame() {
        let framed = shape(256, |x, y| (x.abs().max(y.abs()) > 0.485) || (x.abs() < 0.06 && y.abs() < 0.06), [40, 40, 220, 255]);
        let a = analyze(&framed).unwrap();
        assert!(a.bounds.w < 40.0 && a.bounds.h < 40.0, "{a:?}");
        // The enlarged glyph should now reach well beyond the middle of the tile, with no box around it.
        let t = compose(Some(&framed), 100, IconStyle::Tiles, false, None);
        let c = t.w / 2;
        assert!(t.at(c + 28, c)[2] > 180 && t.at(c + 28, c)[1] < 120, "glyph fills the tile: {:?}", t.at(c + 28, c));
        assert!(t.at(c + 44, c)[1] > 200, "frame is gone: {:?}", t.at(c + 44, c));
        // An ordinary small glyph with no frame is untouched by this.
        assert!(framed_small_icon(&shape(256, |x, y| x.abs() < 0.06 && y.abs() < 0.06, [1, 1, 1, 255])).is_none());
    }

    #[test]
    fn output_is_valid_premultiplied() {
        let icon = shape(128, |x, y| x * x + y * y < 0.2, [40, 40, 220, 255]);
        for style in [IconStyle::Tiles, IconStyle::Dark, IconStyle::Clear, IconStyle::Original] {
            let t = compose(Some(&icon), 64, style, false, None);
            assert_eq!(t.w, canvas_size(64));
            for p in t.data.chunks_exact(4) {
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "{style:?}");
            }
            let mid = t.at(t.w / 2, t.h / 2);
            assert!(mid[3] > 150, "{style:?} centre should be covered: {mid:?}");
            assert_eq!(t.at(0, 0)[..3], [0, 0, 0], "corners hold only shadow");
        }
    }

    #[test]
    fn pale_glyphs_get_a_darker_backing() {
        let white = shape(128, |x, y| x * x + y * y < 0.1, [255, 255, 255, 255]);
        let t = compose(Some(&white), 96, IconStyle::Tiles, false, None);
        let (edge, mid) = (t.at(t.w / 2, t.h / 2 - 40), t.at(t.w / 2, t.h / 2));
        assert!((mid[1] as i32 - edge[1] as i32) > 60, "glyph must stand out: {edge:?} vs {mid:?}");
    }

    #[test]
    fn blank_and_tiny_icons_do_not_panic() {
        compose(None, 40, IconStyle::Tiles, true, None);
        compose(Some(&Pixels::new(0, 0)), 40, IconStyle::Tiles, true, None);
        compose(Some(&shape(1, |_, _| true, [1, 2, 3, 255])), 40, IconStyle::Clear, true, None);
    }
}
