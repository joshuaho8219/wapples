//! A small anti-aliased painter for the built-in artwork.
//!
//! Icons are drawn from shapes and gradients at the exact size asked for, so there are no image
//! files to carry, and nothing is ever blurred by scaling. Coordinates run from 0 to 100 across
//! the icon.

use super::pixels::Pixels;
use super::svgpath::{parse, Seg};
use crate::geom::{clamp01, Color};

/// How much of each pixel a shape covers, 0..1.
#[derive(Clone)]
pub struct Mask {
    w: usize,
    h: usize,
    a: Vec<f32>,
}

impl Mask {
    fn zip(mut self, o: &Mask, f: impl Fn(f32, f32) -> f32) -> Mask {
        self.a.iter_mut().zip(&o.a).for_each(|(x, y)| *x = f(*x, *y));
        self
    }
    /// The part inside both shapes.
    pub fn and(self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a * b)
    }
    pub fn or(self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a + b - a * b)
    }
    pub fn without(self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a * (1.0 - b))
    }
    pub fn fade(mut self, k: f32) -> Mask {
        self.a.iter_mut().for_each(|a| *a *= k);
        self
    }

    /// Gaussian blur, with the shape moved by (dx, dy) pixels on the way.
    fn blurred(&self, sigma: f32, dx: f32, dy: f32) -> Mask {
        let pass = |src: &[f32], n: usize, m: usize, step: usize, line: usize, shift: f32| {
            // One weight per source pixel, measured from its real distance, so small blurs stay smooth.
            let s = sigma.max(0.35);
            let r = (s * 3.0 + shift.abs()).ceil() as i32;
            let mut k: Vec<f32> = (-r..=r).map(|i| (-(i as f32 + shift).powi(2) / (2.0 * s * s)).exp()).collect();
            let sum: f32 = k.iter().sum();
            k.iter_mut().for_each(|v| *v /= sum);
            let mut out = vec![0.0; src.len()];
            for j in 0..m {
                for i in 0..n {
                    let mut v = 0.0;
                    for (t, w) in (-r..=r).zip(&k) {
                        let p = i as i32 + t;
                        if p >= 0 && (p as usize) < n {
                            v += src[j * line + p as usize * step] * w;
                        }
                    }
                    out[j * line + i * step] = v;
                }
            }
            out
        };
        let a = pass(&self.a, self.w, self.h, 1, self.w, dx);
        Mask { w: self.w, h: self.h, a: pass(&a, self.h, self.w, self.w, 1, dy) }
    }
}

#[derive(Clone)]
pub enum Paint {
    Flat(Color),
    /// From one point to another.
    Linear((f32, f32), (f32, f32), Vec<(f32, Color)>),
    /// Centre and radius.
    Radial((f32, f32), f32, Vec<(f32, Color)>),
}

impl From<Color> for Paint {
    fn from(c: Color) -> Paint {
        Paint::Flat(c)
    }
}

/// A plain top-to-bottom blend.
pub fn down(y0: f32, top: Color, y1: f32, bottom: Color) -> Paint {
    Paint::Linear((0.0, y0), (0.0, y1), vec![(0.0, top), (1.0, bottom)])
}

impl Paint {
    fn at(&self, x: f32, y: f32) -> Color {
        let pick = |t: f32, s: &[(f32, Color)]| {
            let t = clamp01(t);
            let i = s.iter().position(|q| q.0 >= t).unwrap_or(s.len() - 1);
            if i == 0 {
                return s[0].1;
            }
            let (a, b) = (s[i - 1], s[i]);
            a.1.mix(b.1, clamp01((t - a.0) / (b.0 - a.0).max(1e-6)))
        };
        match self {
            Paint::Flat(c) => *c,
            Paint::Linear(a, b, s) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                pick(((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6), s)
            }
            Paint::Radial(c, r, s) => pick(((x - c.0).powi(2) + (y - c.1).powi(2)).sqrt() / r, s),
        }
    }
}

pub struct Art {
    w: usize,
    h: usize,
    /// Pixels per unit, and the pixel position of the origin.
    k: f32,
    ox: f32,
    oy: f32,
    /// Premultiplied red, green, blue and alpha.
    px: Vec<[f32; 4]>,
    clip: Option<Mask>,
}

impl Art {
    /// A square picture `size` pixels wide, with `margin` more on every side for shadows.
    pub fn new(size: u32, margin: u32) -> Art {
        let n = (size + margin * 2) as usize;
        Art { w: n, h: n, k: size as f32 / 100.0, ox: margin as f32, oy: margin as f32, px: vec![[0.0; 4]; n * n], clip: None }
    }

    /// A picture of any shape, with `k` pixels to a unit.
    pub fn sized(w: u32, h: u32, k: f32) -> Art {
        Art { w: w as usize, h: h as usize, k, ox: 0.0, oy: 0.0, px: vec![[0.0; 4]; (w * h) as usize], clip: None }
    }

    /// Limit what follows to a shape, or lift the limit.
    pub fn clip(&mut self, m: Option<Mask>) {
        self.clip = m;
    }

    // ---- Shapes ----

    /// A mask from signed distances in units, negative inside.
    fn field(&self, b: (f32, f32, f32, f32), d: impl Fn(f32, f32) -> f32) -> Mask {
        let mut m = Mask { w: self.w, h: self.h, a: vec![0.0; self.w * self.h] };
        let px = |v: f32, o: f32, n: usize| ((v * self.k + o) as i32).clamp(0, n as i32) as usize;
        let (x0, x1) = (px(b.0 - 1.5 / self.k, self.ox, self.w), px(b.2 + 2.5 / self.k, self.ox, self.w));
        let (y0, y1) = (px(b.1 - 1.5 / self.k, self.oy, self.h), px(b.3 + 2.5 / self.k, self.oy, self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (ux, uy) = ((x as f32 + 0.5 - self.ox) / self.k, (y as f32 + 0.5 - self.oy) / self.k);
                m.a[y * self.w + x] = clamp01(0.5 - d(ux, uy) * self.k);
            }
        }
        m
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32) -> Mask {
        self.field((cx - r, cy - r, cx + r, cy + r), |x, y| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r)
    }

    pub fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32) -> Mask {
        self.field((cx - rx, cy - ry, cx + rx, cy + ry), |x, y| {
            let (px, py) = ((x - cx) / rx, (y - cy) / ry);
            let l = (px * px + py * py).sqrt();
            // First-order distance: exact enough within the pixel that matters.
            let g = ((px / rx).powi(2) + (py / ry).powi(2)).sqrt();
            if l < 1e-3 {
                -rx.min(ry)
            } else {
                (l - 1.0) * l / g.max(1e-4)
            }
        })
    }

    /// A rounded rectangle with the continuous corners of an app tile.
    pub fn round(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Mask {
        let r = r.min(w * 0.5).min(h * 0.5);
        // True semicircles for capsules, slightly squarer curves for everything else.
        let n = if r >= w.min(h) * 0.5 - 0.01 { 2.0 } else { 2.5 };
        self.field((x, y, x + w, y + h), |px, py| {
            let (qx, qy) = ((px - x - w * 0.5).abs() - w * 0.5 + r, (py - y - h * 0.5).abs() - h * 0.5 + r);
            if qx > 0.0 && qy > 0.0 {
                let l = (qx.powf(n) + qy.powf(n)).powf(1.0 / n);
                let g = ((qx / l).powf(2.0 * (n - 1.0)) + (qy / l).powf(2.0 * (n - 1.0))).sqrt();
                (l - r) / g.max(0.2)
            } else {
                qx.max(qy) - r
            }
        })
    }

    /// The inside of a closed path. Shapes drawn the other way round cut holes.
    pub fn path(&self, d: &str) -> Mask {
        let mut acc = vec![0.0f32; (self.w + 2) * self.h];
        for run in self.flat(d) {
            for p in run.windows(2) {
                edge(&mut acc, self.w, self.h, p[0], p[1]);
            }
            if let (Some(a), Some(b)) = (run.last(), run.first()) {
                edge(&mut acc, self.w, self.h, *a, *b);
            }
        }
        let mut a = Vec::with_capacity(self.w * self.h);
        for row in acc.chunks_exact(self.w + 2) {
            let mut s = 0.0;
            a.extend(row[..self.w].iter().map(|v| {
                s += v;
                s.abs().min(1.0)
            }));
        }
        Mask { w: self.w, h: self.h, a }
    }

    /// A line along a path, with round ends and joins.
    pub fn stroke(&self, d: &str, width: f32) -> Mask {
        let half = width * 0.5 * self.k;
        let mut best = vec![f32::MAX; self.w * self.h];
        for run in self.flat(d) {
            for p in run.windows(2) {
                let ((ax, ay), (bx, by)) = (p[0], p[1]);
                let (vx, vy) = (bx - ax, by - ay);
                let len = (vx * vx + vy * vy).max(1e-9);
                let r = half + 1.5;
                let lim = |v: f32, n: usize| v.clamp(0.0, n as f32) as usize;
                for y in lim(ay.min(by) - r, self.h)..lim(ay.max(by) + r + 1.0, self.h) {
                    for x in lim(ax.min(bx) - r, self.w)..lim(ax.max(bx) + r + 1.0, self.w) {
                        let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                        let t = clamp01((px * vx + py * vy) / len);
                        let d = ((px - t * vx).powi(2) + (py - t * vy).powi(2)).sqrt();
                        let b = &mut best[y * self.w + x];
                        *b = b.min(d);
                    }
                }
            }
        }
        Mask { w: self.w, h: self.h, a: best.into_iter().map(|d| clamp01(half + 0.5 - d)).collect() }
    }

    /// A path as runs of straight lines, in pixels.
    fn flat(&self, d: &str) -> Vec<Vec<(f32, f32)>> {
        let at = |x: f32, y: f32| (x * self.k + self.ox, y * self.k + self.oy);
        let mut out: Vec<Vec<(f32, f32)>> = vec![];
        let segs = parse(d);
        debug_assert!(segs.is_some(), "bad path: {d}");
        for s in segs.unwrap_or_default() {
            match s {
                Seg::Move(x, y) => out.push(vec![at(x, y)]),
                Seg::Line(x, y) => out.last_mut().unwrap().push(at(x, y)),
                Seg::Cubic(x1, y1, x2, y2, x, y) => {
                    let run = out.last_mut().unwrap();
                    let (p0, p1, p2, p3) = (*run.last().unwrap(), at(x1, y1), at(x2, y2), at(x, y));
                    let long = (p1.0 - p0.0).abs() + (p1.1 - p0.1).abs() + (p3.0 - p1.0).abs() + (p3.1 - p1.1).abs();
                    let n = (long.sqrt() * 1.6).clamp(4.0, 64.0) as i32;
                    for i in 1..=n {
                        let t = i as f32 / n as f32;
                        let u = 1.0 - t;
                        let f = |a: f32, b: f32, c: f32, e: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * e;
                        run.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
                    }
                }
                Seg::Close => {
                    let first = out.last().unwrap()[0];
                    out.last_mut().unwrap().push(first);
                    // Anything drawn next without moving starts from here.
                    out.push(vec![first]);
                }
            }
        }
        out.retain(|r| r.len() > 1);
        out
    }

    /// Work on another grid for a while: its origin at (x, y), and each of its units `scale` of ours.
    pub fn grid<T>(&mut self, x: f32, y: f32, scale: f32, f: impl FnOnce(&mut Art) -> T) -> T {
        let was = (self.ox, self.oy, self.k);
        (self.ox, self.oy, self.k) = (was.0 + x * was.2, was.1 + y * was.2, was.2 * scale);
        let r = f(self);
        (self.ox, self.oy, self.k) = was;
        r
    }

    // ---- Painting ----

    fn blend(&mut self, i: usize, c: Color, a: f32) {
        let a = a * self.clip.as_ref().map_or(1.0, |m| m.a[i]);
        if a > 0.0 {
            let (p, q) = (&mut self.px[i], a * c.a);
            for (v, s) in p.iter_mut().zip([c.r, c.g, c.b, 1.0]) {
                *v = s * q + *v * (1.0 - q);
            }
        }
    }

    pub fn fill(&mut self, m: &Mask, p: impl Into<Paint>) {
        let p = p.into();
        for i in 0..m.a.len() {
            if m.a[i] > 0.0 {
                let (x, y) = ((i % self.w) as f32 + 0.5, (i / self.w) as f32 + 0.5);
                self.blend(i, p.at((x - self.ox) / self.k, (y - self.oy) / self.k), m.a[i]);
            }
        }
    }

    /// The shadow a shape casts on what is already there.
    pub fn shadow(&mut self, m: &Mask, dy: f32, blur: f32, c: Color) {
        let b = m.blurred(blur * self.k, 0.0, dy * self.k);
        for i in 0..b.a.len() {
            self.blend(i, c, b.a[i]);
        }
    }

    /// Shade along the inside of a shape's edge, heaviest on the side it is moved away from.
    pub fn inner(&mut self, m: &Mask, dx: f32, dy: f32, blur: f32, c: Color) {
        let b = m.blurred(blur * self.k, dx * self.k, dy * self.k);
        for i in 0..b.a.len() {
            self.blend(i, c, m.a[i] * (1.0 - b.a[i]));
        }
    }

    /// Place a picture with its top-left corner at (x, y), `w` units wide.
    pub fn picture(&mut self, p: &Pixels, x: f32, y: f32, w: f32) {
        let (x0, y0, n) = (x * self.k + self.ox, y * self.k + self.oy, w * self.k);
        let step = p.w as f32 / n.max(1.0);
        let tall = p.h as f32 / step;
        for py in y0.max(0.0) as usize..((y0 + tall).ceil().max(0.0) as usize).min(self.h) {
            for px in x0.max(0.0) as usize..((x0 + n).ceil().max(0.0) as usize).min(self.w) {
                let (sx, sy) = ((px as f32 + 0.5 - x0) * step, (py as f32 + 0.5 - y0) * step);
                let e = step * 0.5;
                let c = if e > 0.5 { p.sample(sx - e, sy - e, sx + e, sy + e) } else { p.bilinear(sx, sy) };
                let i = py * self.w + px;
                let cut = self.clip.as_ref().map_or(1.0, |m| m.a[i]);
                for (v, s) in self.px[i].iter_mut().zip([c[2], c[1], c[0], c[3]]) {
                    *v = s * cut + *v * (1.0 - c[3] * cut);
                }
            }
        }
    }

    pub fn pixels(&self) -> Pixels {
        let mut out = Pixels::new(self.w as u32, self.h as u32);
        for (o, p) in out.data.chunks_exact_mut(4).zip(&self.px) {
            let a = clamp01(p[3]);
            for (v, s) in o.iter_mut().zip([p[2], p[1], p[0], a]) {
                *v = (s.clamp(0.0, a) * 255.0 + 0.5) as u8;
            }
        }
        out
    }
}

/// Add one edge to an accumulation buffer, whose running sum along a row is the area covered.
fn edge(acc: &mut [f32], w: usize, h: usize, a: (f32, f32), b: (f32, f32)) {
    if a.1 == b.1 {
        return;
    }
    let (dir, a, b) = if a.1 < b.1 { (1.0, a, b) } else { (-1.0, b, a) };
    let slope = (b.0 - a.0) / (b.1 - a.1);
    let first = a.1.max(0.0) as usize;
    for y in first..h.min(b.1.ceil().max(0.0) as usize) {
        let (top, bottom) = ((y as f32).max(a.1), (y as f32 + 1.0).min(b.1));
        let d = (bottom - top) * dir;
        let at = |t: f32| (a.0 + (t - a.1) * slope).clamp(0.0, w as f32);
        let (p, q) = (at(top), at(bottom));
        let (x0, x1) = if p < q { (p, q) } else { (q, p) };
        let row = &mut acc[y * (w + 2)..];
        let (i0, i1) = (x0.floor(), x1.ceil());
        if i1 <= i0 + 1.0 {
            let mid = 0.5 * (x0 + x1) - i0;
            row[i0 as usize] += d * (1.0 - mid);
            row[i0 as usize + 1] += d * mid;
            continue;
        }
        // The edge crosses several pixels: give each the share of area to the right of it.
        let run = 1.0 / (x1 - x0);
        let mut before = 0.0;
        for i in i0 as usize..i1 as usize {
            let (l, r) = ((i as f32).max(x0), (i as f32 + 1.0).min(x1));
            // Area covered within this pixel, then what carries over to the next.
            let (hl, hr) = ((l - x0) * run, (r - x0) * run);
            let cover = 0.5 * (hl + hr) * (r - l) + hr * (i as f32 + 1.0 - r);
            row[i] += d * (cover - before);
            before = cover;
        }
        row[i1 as usize] += d * (1.0 - before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::hex;

    fn area(m: &Mask) -> f32 {
        m.a.iter().sum()
    }

    #[test]
    fn shapes_cover_the_right_area() {
        let a = Art::new(100, 10);
        let close = |got: f32, want: f32, what: &str| assert!((got / want - 1.0).abs() < 0.01, "{what}: {got} instead of {want}");
        close(area(&a.circle(50.0, 50.0, 30.0)), 2827.4, "circle");
        close(area(&a.ellipse(50.0, 50.0, 40.0, 10.0)), 1256.6, "ellipse");
        close(area(&a.path("M10 10h60v30h-60z")), 1800.0, "rectangle");
        close(area(&a.path("M10.3 10.7L80.2 15.1L40.9 77.7z")), 0.5 * (69.9 * 67.0 - 30.6 * 4.4), "triangle");
        close(area(&a.path("M20 50a30 30 0 1 1 60 0a30 30 0 1 1-60 0z")), 2827.4, "circular path");
        close(area(&a.stroke("M20 50H80", 10.0)), 600.0 + 78.5, "line with round ends");
    }

    #[test]
    fn paths_and_distances_agree() {
        let a = Art::new(64, 0);
        let (p, c) = (a.path("M20 50a30 30 0 1 1 60 0a30 30 0 1 1-60 0z"), a.circle(50.0, 50.0, 30.0));
        let worst = p.a.iter().zip(&c.a).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        assert!(worst < 0.12, "{worst}");
    }

    #[test]
    fn holes_cut_through_and_edges_are_soft() {
        let a = Art::new(100, 0);
        let m = a.path("M10 10h80v80h-80z M30 30v40h40v-40z");
        assert_eq!((m.a[20 * 100 + 20], m.a[50 * 100 + 50]), (1.0, 0.0));
        let half = a.path("M10.5 10h10v10h-10z");
        assert!((half.a[15 * 100 + 10] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn shadows_keep_their_weight_and_move_down() {
        let a = Art::new(100, 20);
        let m = a.circle(50.0, 50.0, 10.0);
        let b = m.blurred(4.0, 0.0, 6.0);
        assert!((area(&b) / area(&m) - 1.0).abs() < 0.01);
        let mean = |m: &Mask| m.a.iter().enumerate().map(|(i, v)| (i / m.w) as f32 * v).sum::<f32>() / area(m);
        assert!((mean(&b) - mean(&m) - 6.0).abs() < 0.05);
    }

    #[test]
    fn pixels_are_premultiplied() {
        let mut a = Art::new(10, 0);
        let m = a.round(0.0, 0.0, 100.0, 100.0, 0.0);
        a.fill(&m, hex(0xff8000).alpha(0.5));
        assert_eq!(a.pixels().at(5, 5), [0, 64, 128, 128]);
    }
}
