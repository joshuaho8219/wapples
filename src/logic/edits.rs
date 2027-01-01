//! What has been done to a picture, kept as a list so that all of it can be undone.

/// Turns points of one picture into points of another: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [f32; 6]);

impl Affine {
    pub const SAME: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn apply(&self, p: (f32, f32)) -> (f32, f32) {
        let m = &self.0;
        (m[0] * p.0 + m[2] * p.1 + m[4], m[1] * p.0 + m[3] * p.1 + m[5])
    }

    /// First this, and then the other.
    pub fn then(&self, o: &Affine) -> Affine {
        let (a, b) = (&self.0, &o.0);
        Affine([
            b[0] * a[0] + b[2] * a[1],
            b[1] * a[0] + b[3] * a[1],
            b[0] * a[2] + b[2] * a[3],
            b[1] * a[2] + b[3] * a[3],
            b[0] * a[4] + b[2] * a[5] + b[4],
            b[1] * a[4] + b[3] * a[5] + b[5],
        ])
    }

    /// How much longer a line gets, on average.
    pub fn grows(&self) -> f32 {
        let m = &self.0;
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Marker,
    Arrow,
    Line,
    Box,
    Oval,
}

/// Something drawn on the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub tool: Tool,
    /// A pen has all of its points here, and everything else where it begins and ends.
    pub points: Vec<(f32, f32)>,
    pub color: u32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// A quarter turn to the right.
    Turn,
    Flip,
    /// Left, top, width and height of what stays.
    Crop(f32, f32, f32, f32),
    Size(f32, f32),
    Mark(Mark),
}

#[derive(Default)]
pub struct Edits {
    ops: Vec<Op>,
    undone: Vec<Op>,
    /// How many of them are in the file.
    saved: usize,
}

/// A picture with all of that done to it.
pub struct Layout {
    pub size: (f32, f32),
    /// From the picture as it was to what it is now.
    pub base: Affine,
    pub marks: Vec<(Mark, Affine)>,
}

impl Edits {
    pub fn push(&mut self, op: Op) {
        if self.ops.len() < self.saved {
            // What was saved is no longer among the steps that can be reached.
            self.saved = usize::MAX;
        }
        self.undone.clear();
        // Four turns to the right, or two flips, are nothing at all.
        let n = self.ops.len();
        if op == Op::Turn && n >= 3 && n - 3 >= self.saved && self.ops[n - 3..].iter().all(|o| *o == Op::Turn) {
            self.ops.truncate(n - 3);
        } else {
            self.ops.push(op);
        }
    }

    pub fn undo(&mut self) -> bool {
        self.ops.pop().map(|o| self.undone.push(o)).is_some()
    }
    pub fn redo(&mut self) -> bool {
        self.undone.pop().map(|o| self.ops.push(o)).is_some()
    }
    pub fn can_undo(&self) -> bool {
        !self.ops.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
    pub fn changed(&self) -> bool {
        self.ops.len() != self.saved
    }
    pub fn mark_saved(&mut self) {
        self.saved = self.ops.len();
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn layout(&self, size: (f32, f32)) -> Layout {
        let mut l = Layout { size, base: Affine::SAME, marks: vec![] };
        for op in &self.ops {
            let (w, h) = l.size;
            let (m, size) = match op {
                Op::Turn => (Affine([0.0, 1.0, -1.0, 0.0, h, 0.0]), (h, w)),
                Op::Flip => (Affine([-1.0, 0.0, 0.0, 1.0, w, 0.0]), (w, h)),
                Op::Crop(x, y, cw, ch) => (Affine([1.0, 0.0, 0.0, 1.0, -x, -y]), (*cw, *ch)),
                Op::Size(nw, nh) => (Affine([nw / w, 0.0, 0.0, nh / h, 0.0, 0.0]), (*nw, *nh)),
                Op::Mark(k) => {
                    l.marks.push((k.clone(), Affine::SAME));
                    continue;
                }
            };
            l.size = size;
            l.base = l.base.then(&m);
            for k in &mut l.marks {
                k.1 = k.1.then(&m);
            }
        }
        l
    }
}

/// Fewer points for the same line: those closer together than `near` are left out.
pub fn thin(points: &[(f32, f32)], near: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = vec![];
    for (i, p) in points.iter().enumerate() {
        let far = out.last().is_none_or(|q| (p.0 - q.0).hypot(p.1 - q.1) >= near);
        if far || i + 1 == points.len() {
            out.push(*p);
        }
    }
    out
}

/// The three lines of an arrow, from its tail to its tip.
pub fn arrow(a: (f32, f32), b: (f32, f32), width: f32) -> [((f32, f32), (f32, f32)); 3] {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(0.01);
    let head = (width * 4.5).min(len * 0.6);
    let wing = |turn: f32| {
        let (s, c) = turn.sin_cos();
        let (ux, uy) = (-dx / len, -dy / len);
        (b.0 + (ux * c - uy * s) * head, b.1 + (ux * s + uy * c) * head)
    };
    [(a, b), (b, wing(0.55)), (b, wing(-0.55))]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} is not {b:?}");
    }

    #[test]
    fn a_picture_is_turned_and_cropped() {
        let mut e = Edits::default();
        e.push(Op::Turn);
        let l = e.layout((40.0, 30.0));
        assert_eq!(l.size, (30.0, 40.0));
        near(l.base.apply((0.0, 0.0)), (30.0, 0.0));
        near(l.base.apply((40.0, 30.0)), (0.0, 40.0));
        e.push(Op::Crop(10.0, 5.0, 10.0, 10.0));
        e.push(Op::Size(20.0, 20.0));
        let l = e.layout((40.0, 30.0));
        assert_eq!(l.size, (20.0, 20.0));
        near(l.base.apply((5.0, 20.0)), (0.0, 0.0));
        assert_eq!(l.base.grows(), 2.0);
    }

    #[test]
    fn marks_go_along_with_the_picture() {
        let mut e = Edits::default();
        let m = Mark { tool: Tool::Pen, points: vec![(3.0, 4.0)], color: 0, width: 2.0 };
        e.push(Op::Turn);
        e.push(Op::Mark(m));
        e.push(Op::Flip);
        let l = e.layout((40.0, 30.0));
        // Drawn on the turned picture, and only flipped with it since.
        near(l.marks[0].1.apply((3.0, 4.0)), (27.0, 4.0));
    }

    #[test]
    fn steps_can_be_taken_back() {
        let mut e = Edits::default();
        for _ in 0..4 {
            e.push(Op::Turn);
        }
        assert!(e.is_empty() && !e.changed(), "once around is nothing");
        e.push(Op::Flip);
        assert!(e.changed());
        e.mark_saved();
        assert!(!e.changed());
        e.undo();
        assert!(e.changed() && e.can_redo());
        e.push(Op::Turn);
        assert!(e.changed() && !e.can_redo(), "another step than the one that was saved");
        e.undo();
        assert!(e.changed());
    }

    #[test]
    fn lines_with_fewer_points_keep_their_ends() {
        let p: Vec<_> = (0..=100).map(|i| (i as f32 * 0.1, 0.0)).collect();
        let t = thin(&p, 1.0);
        assert!(t.len() < 13 && t[0] == (0.0, 0.0) && *t.last().unwrap() == (10.0, 0.0));
    }

    #[test]
    fn arrows_point_at_their_end() {
        let [shaft, l, r] = arrow((0.0, 0.0), (100.0, 0.0), 4.0);
        assert_eq!(shaft, ((0.0, 0.0), (100.0, 0.0)));
        assert!(l.1 .0 < 100.0 && r.1 .0 < 100.0);
        assert!((l.1 .1 + r.1 .1).abs() < 1e-3);
    }
}
