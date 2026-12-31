//! A small SVG path-data parser. The built-in symbols are written as path strings and flattened
//! to moves, lines and cubics, which is all the renderer needs.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b',' | b'\n' | b'\t' | b'\r') {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    fn at_number(&mut self) -> bool {
        self.skip();
        matches!(self.s.get(self.i), Some(b'0'..=b'9' | b'-' | b'+' | b'.'))
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            match c {
                b'0'..=b'9' => self.i += 1,
                b'.' if !dot => {
                    dot = true;
                    self.i += 1;
                }
                _ => break,
            }
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
    /// Arc flags may be written without separators ("a5 5 0 01 10 0").
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

/// Parse path data. Returns `None` on malformed input rather than drawing something half-right.
pub fn parse(d: &str) -> Option<Vec<Seg>> {
    let mut lx = Lexer { s: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    loop {
        lx.skip();
        if lx.i >= lx.s.len() {
            return Some(out);
        }
        let mut cmd = lx.command()?;
        loop {
            let rel = cmd.is_ascii_lowercase();
            let (bx, by) = if rel { (x, y) } else { (0.0, 0.0) };
            let mut ctrl = None;
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    x = bx + lx.number()?;
                    y = by + lx.number()?;
                    (sx, sy) = (x, y);
                    out.push(Seg::Move(x, y));
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'L' => {
                    x = bx + lx.number()?;
                    y = by + lx.number()?;
                    out.push(Seg::Line(x, y));
                }
                b'H' => {
                    x = bx + lx.number()?;
                    out.push(Seg::Line(x, y));
                }
                b'V' => {
                    y = by + lx.number()?;
                    out.push(Seg::Line(x, y));
                }
                b'C' => {
                    let (x1, y1) = (bx + lx.number()?, by + lx.number()?);
                    let (x2, y2) = (bx + lx.number()?, by + lx.number()?);
                    x = bx + lx.number()?;
                    y = by + lx.number()?;
                    out.push(Seg::Cubic(x1, y1, x2, y2, x, y));
                    ctrl = Some((x2, y2));
                }
                b'S' => {
                    let (x1, y1) = last_ctrl.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy));
                    let (x2, y2) = (bx + lx.number()?, by + lx.number()?);
                    x = bx + lx.number()?;
                    y = by + lx.number()?;
                    out.push(Seg::Cubic(x1, y1, x2, y2, x, y));
                    ctrl = Some((x2, y2));
                }
                b'Q' => {
                    let (qx, qy) = (bx + lx.number()?, by + lx.number()?);
                    let (nx, ny) = (bx + lx.number()?, by + lx.number()?);
                    let k = 2.0 / 3.0;
                    out.push(Seg::Cubic(x + k * (qx - x), y + k * (qy - y), nx + k * (qx - nx), ny + k * (qy - ny), nx, ny));
                    (x, y) = (nx, ny);
                }
                b'A' => {
                    let (rx, ry, rot) = (lx.number()?, lx.number()?, lx.number()?);
                    let (large, sweep) = (lx.flag()?, lx.flag()?);
                    let (nx, ny) = (bx + lx.number()?, by + lx.number()?);
                    arc(&mut out, x, y, rx, ry, rot, large, sweep, nx, ny);
                    (x, y) = (nx, ny);
                }
                b'Z' => {
                    out.push(Seg::Close);
                    (x, y) = (sx, sy);
                    last_ctrl = None;
                    break;
                }
                _ => return None,
            }
            last_ctrl = ctrl;
            if !lx.at_number() {
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Seg>, x0: f32, y0: f32, rx: f32, ry: f32, rot: f32, large: bool, sweep: bool, x1: f32, y1: f32) {
    let (mut rx, mut ry) = (rx.abs() as f64, ry.abs() as f64);
    let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
    if rx < 1e-6 || ry < 1e-6 || ((x0 - x1).abs() < 1e-9 && (y0 - y1).abs() < 1e-9) {
        out.push(Seg::Line(x1 as f32, y1 as f32));
        return;
    }
    let (sin, cos) = (rot as f64).to_radians().sin_cos();
    let (dx, dy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
    let (xp, yp) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let lam = (xp * xp) / (rx * rx) + (yp * yp) / (ry * ry);
    if lam > 1.0 {
        rx *= lam.sqrt();
        ry *= lam.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * yp * yp - ry * ry * xp * xp).max(0.0);
    let mut k = (num / (rx * rx * yp * yp + ry * ry * xp * xp)).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cxp, cyp) = (k * rx * yp / ry, -k * ry * xp / rx);
    let (cx, cy) = (cos * cxp - sin * cyp + (x0 + x1) / 2.0, sin * cxp + cos * cyp + (y0 + y1) / 2.0);
    let a0 = ((yp - cyp) / ry).atan2((xp - cxp) / rx);
    let a1 = ((-yp - cyp) / ry).atan2((-xp - cxp) / rx);
    let mut da = a1 - a0;
    let tau = std::f64::consts::TAU;
    if sweep && da < 0.0 {
        da += tau;
    } else if !sweep && da > 0.0 {
        da -= tau;
    }
    let n = (da.abs() / (tau / 4.0) - 1e-6).ceil().max(1.0) as i32;
    let step = da / n as f64;
    let t = 4.0 / 3.0 * (step / 4.0).tan();
    let pt = |a: f64, tx: f64, ty: f64| {
        let (px, py) = (rx * (a.cos() + tx), ry * (a.sin() + ty));
        ((cos * px - sin * py + cx) as f32, (sin * px + cos * py + cy) as f32)
    };
    for i in 0..n {
        let a = a0 + step * i as f64;
        let b = a + step;
        let (c1x, c1y) = pt(a, -t * a.sin(), t * a.cos());
        let (c2x, c2y) = pt(b, t * b.sin(), -t * b.cos());
        let (ex, ey) = if i == n - 1 { (x1 as f32, y1 as f32) } else { pt(b, 0.0, 0.0) };
        out.push(Seg::Cubic(c1x, c1y, c2x, c2y, ex, ey));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_and_implicit_commands() {
        let p = parse("m1 1 2 0 0 2h-2z").unwrap();
        assert_eq!(p, vec![Seg::Move(1.0, 1.0), Seg::Line(3.0, 1.0), Seg::Line(3.0, 3.0), Seg::Line(1.0, 3.0), Seg::Close]);
    }

    #[test]
    fn full_circle_from_two_arcs() {
        let p = parse("M2 12a10 10 0 1 1 20 0a10 10 0 1 1-20 0z").unwrap();
        let mut n = 0;
        for s in &p {
            if let Seg::Cubic(.., x, y) = s {
                let r = ((x - 12.0).powi(2) + (y - 12.0).powi(2)).sqrt();
                assert!((r - 10.0).abs() < 0.01, "arc end point left the circle: {r}");
                n += 1;
            }
        }
        assert_eq!(n, 4);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("M1").is_none());
        assert!(parse("X5 5").is_none());
        assert!(parse("M0 0 L").is_none());
    }
}
