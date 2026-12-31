//! Geometry and colour primitives. `Rect` is in DIPs (or pixels where a caller says so);
//! `IRect` is always physical screen pixels.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn from_center(cx: f32, cy: f32, w: f32, h: f32) -> Rect {
        rect(cx - w * 0.5, cy - h * 0.5, w, h)
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn scale(&self, s: f32) -> Rect {
        rect(self.x * s, self.y * s, self.w * s, self.h * s)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let l = self.x.min(o.x);
        let t = self.y.min(o.y);
        rect(l, t, self.right().max(o.right()) - l, self.bottom().max(o.bottom()) - t)
    }
    pub fn lerp(&self, o: &Rect, t: f32) -> Rect {
        rect(lerp(self.x, o.x, t), lerp(self.y, o.y, t), lerp(self.w, o.w, t), lerp(self.h, o.h, t))
    }
    /// Snap edges to whole units of `1/s` so fills land on device pixels.
    pub fn snap(&self, s: f32) -> Rect {
        let l = (self.x * s).round() / s;
        let t = (self.y * s).round() / s;
        rect(l, t, (self.right() * s).round() / s - l, (self.bottom() * s).round() / s - t)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IRect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

pub const fn irect(l: i32, t: i32, r: i32, b: i32) -> IRect {
    IRect { l, t, r, b }
}

impl IRect {
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn covers(&self, o: &IRect) -> bool {
        self.l <= o.l && self.t <= o.t && self.r >= o.r && self.b >= o.b
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        irect(self.l.max(o.l), self.t.max(o.t), self.r.min(o.r), self.b.min(o.b))
    }
    pub fn intersects(&self, o: &IRect) -> bool {
        !self.intersect(o).is_empty()
    }
    pub fn inflate(&self, d: i32) -> IRect {
        irect(self.l - d, self.t - d, self.r + d, self.b + d)
    }
    pub fn offset(&self, dx: i32, dy: i32) -> IRect {
        irect(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    pub fn area(&self) -> i64 {
        if self.is_empty() {
            0
        } else {
            self.w() as i64 * self.h() as i64
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

/// `0xRRGGBB` to an opaque colour.
pub const fn hex(v: u32) -> Color {
    Color {
        r: ((v >> 16) & 0xff) as f32 / 255.0,
        g: ((v >> 8) & 0xff) as f32 / 255.0,
        b: (v & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl Color {
    pub const WHITE: Color = rgba(1.0, 1.0, 1.0, 1.0);
    pub const BLACK: Color = rgba(0.0, 0.0, 0.0, 1.0);
    pub const CLEAR: Color = rgba(0.0, 0.0, 0.0, 0.0);

    pub const fn alpha(self, a: f32) -> Color {
        rgba(self.r, self.g, self.b, a)
    }
    pub fn fade(self, k: f32) -> Color {
        rgba(self.r, self.g, self.b, self.a * k)
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        rgba(lerp(self.r, o.r, t), lerp(self.g, o.g, t), lerp(self.b, o.b, t), lerp(self.a, o.a, t))
    }
    /// Relative luminance, treating the channels as already-perceptual (good enough for picking text colours).
    pub fn luma(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == self.r {
            (self.g - self.b) / d + if self.g < self.b { 6.0 } else { 0.0 }
        } else if max == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h / 6.0, s, l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        if s <= 0.0 {
            return rgba(l, l, l, 1.0);
        }
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let f = |mut t: f32| {
            t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        rgba(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0), 1.0)
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn irect_intersections() {
        let a = irect(0, 0, 100, 100);
        assert!(a.intersects(&irect(99, 99, 200, 200)));
        assert!(!a.intersects(&irect(100, 0, 200, 100)), "touching edges do not overlap");
        assert!(a.covers(&irect(0, 0, 100, 100)));
        assert_eq!(irect(5, 5, 1, 1).area(), 0);
    }

    #[test]
    fn hsl_round_trips() {
        for v in [0x3478f6u32, 0xf2545b, 0x808080, 0x000000, 0xffffff, 0x2bd48a] {
            let c = hex(v);
            let (h, s, l) = c.to_hsl();
            let d = Color::from_hsl(h, s, l);
            assert!((c.r - d.r).abs() < 0.01 && (c.g - d.g).abs() < 0.01 && (c.b - d.b).abs() < 0.01, "{v:06x}");
        }
    }

    #[test]
    fn snapping_lands_on_device_pixels() {
        let r = rect(1.3, 2.6, 10.2, 10.2).snap(1.5);
        for v in [r.x, r.y, r.right(), r.bottom()] {
            let px = v * 1.5;
            assert!((px - px.round()).abs() < 1e-3);
        }
    }
}
