//! The symbol set as Direct2D geometry.

use super::*;
use crate::logic::svgpath::{parse, Seg};
pub use crate::logic::symbols::Sym;
use windows_numerics::Vector2;

pub struct Geometry {
    pub line: Option<ID2D1PathGeometry1>,
    pub fill: Option<ID2D1PathGeometry1>,
    pub width: f32,
}

pub fn build(f: &ID2D1Factory1, s: Sym) -> Geometry {
    let (line, fill) = s.paths();
    Geometry { line: path(f, line, false), fill: path(f, fill, true), width: Sym::WIDTH }
}

fn path(f: &ID2D1Factory1, d: &str, filled: bool) -> Option<ID2D1PathGeometry1> {
    if d.is_empty() {
        return None;
    }
    let segs = parse(d)?;
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    unsafe {
        let g = f.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        s.SetFillMode(D2D1_FILL_MODE_WINDING);
        let mut open = false;
        for seg in segs {
            match seg {
                Seg::Move(x, y) => {
                    if open {
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    s.BeginFigure(v(x, y), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                    open = true;
                }
                Seg::Line(x, y) => s.AddLine(v(x, y)),
                Seg::Cubic(a, b, c, d, x, y) => s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a, b), point2: v(c, d), point3: v(x, y) }),
                Seg::Close => {
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
            }
        }
        if open {
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        s.Close().ok()?;
        Some(g)
    }
}
