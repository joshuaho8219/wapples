//! Premultiplied BGRA images on the CPU.

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Pixels {
    pub fn new(w: u32, h: u32) -> Pixels {
        Pixels { w, h, data: vec![0; w as usize * h as usize * 4] }
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.w as usize + x as usize) * 4;
        self.data[i..i + 4].try_into().unwrap()
    }

    /// Copy a rectangle, repeating edge pixels where it runs off the image.
    pub fn crop(&self, x: i32, y: i32, w: u32, h: u32) -> Pixels {
        let mut out = Pixels::new(w, h);
        if self.w == 0 || self.h == 0 {
            return out;
        }
        for oy in 0..h as i32 {
            let sy = (y + oy).clamp(0, self.h as i32 - 1) as usize;
            for ox in 0..w as i32 {
                let sx = (x + ox).clamp(0, self.w as i32 - 1) as usize;
                let (s, d) = ((sy * self.w as usize + sx) * 4, (oy as usize * w as usize + ox as usize) * 4);
                out.data[d..d + 4].copy_from_slice(&self.data[s..s + 4]);
            }
        }
        out
    }

    /// The same picture in another size.
    pub fn resized(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.max(1), h.max(1));
        let (kx, ky) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        let mut out = Pixels::new(w, h);
        for (i, p) in out.data.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
            let c = if kx > 1.0 || ky > 1.0 {
                self.sample(x * kx, y * ky, (x + 1.0) * kx, (y + 1.0) * ky)
            } else {
                self.bilinear((x + 0.5) * kx, (y + 0.5) * ky)
            };
            for (to, v) in p.iter_mut().zip(c) {
                *to = (v * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        out
    }

    pub fn has_alpha(&self) -> bool {
        self.data.chunks_exact(4).any(|p| p[3] != 0)
    }

    /// Average the source over a rectangle given in source pixels.
    pub fn sample(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> [f32; 4] {
        let (ix0, iy0) = (x0.floor().max(0.0) as i32, y0.floor().max(0.0) as i32);
        let (ix1, iy1) = ((x1.ceil() as i32).min(self.w as i32), (y1.ceil() as i32).min(self.h as i32));
        let mut s = [0.0f32; 4];
        for y in iy0..iy1 {
            let wy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
            for x in ix0..ix1 {
                let w = wy * (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
                let i = (y as usize * self.w as usize + x as usize) * 4;
                for (c, v) in s.iter_mut().enumerate() {
                    *v += self.data[i + c] as f32 * w;
                }
            }
        }
        let area = ((x1 - x0) * (y1 - y0)).max(1e-6);
        s.map(|v| v / area / 255.0)
    }

    /// Bilinear lookup with transparent borders.
    pub fn bilinear(&self, x: f32, y: f32) -> [f32; 4] {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let g = |dx: i32, dy: i32| {
            let (px, py) = (x0 as i32 + dx, y0 as i32 + dy);
            if px < 0 || py < 0 || px >= self.w as i32 || py >= self.h as i32 {
                [0.0; 4]
            } else {
                self.at(px as u32, py as u32).map(|v| v as f32 / 255.0)
            }
        };
        let (a, b, c, d) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
        std::array::from_fn(|i| (a[i] * (1.0 - tx) + b[i] * tx) * (1.0 - ty) + (c[i] * (1.0 - tx) + d[i] * tx) * ty)
    }
}
