//! Window overview layout: pack windows into rows at the largest common scale, keeping each
//! window near where it already was.

use crate::geom::{rect, Rect};

/// `wins` are current window rects. Returns one target rect per window, in the same order.
pub fn arrange(wins: &[Rect], area: Rect, gap: f32, label: f32) -> Vec<Rect> {
    let n = wins.len();
    if n == 0 {
        return vec![];
    }
    let mut by_y: Vec<usize> = (0..n).collect();
    by_y.sort_by(|&a, &b| wins[a].cy().total_cmp(&wins[b].cy()));
    let mut best: Option<(f32, Vec<Vec<usize>>)> = None;
    for rows in 1..=n.min(6) {
        let split = split_rows(wins, &by_y, rows);
        let s = fit(wins, &split, area, gap, label);
        if best.as_ref().is_none_or(|b| s > b.0 * 1.001) {
            best = Some((s, split));
        }
    }
    let (s, rows) = best.unwrap();
    // Never enlarge a window past its real size.
    let s = s.min(1.0);
    let heights: Vec<f32> = rows.iter().map(|r| r.iter().map(|&i| wins[i].h * s).fold(0.0, f32::max) + label).collect();
    let total_h = heights.iter().sum::<f32>() + gap * (rows.len() as f32 - 1.0);
    let mut y = area.y + (area.h - total_h).max(0.0) * 0.5;
    let mut out = vec![Rect::default(); n];
    for (row, h) in rows.iter().zip(&heights) {
        let w: f32 = row.iter().map(|&i| wins[i].w * s).sum::<f32>() + gap * (row.len() as f32 - 1.0);
        let mut x = area.x + (area.w - w) * 0.5;
        for &i in row {
            let (ww, wh) = (wins[i].w * s, wins[i].h * s);
            out[i] = rect(x, y + (h - label - wh) * 0.5, ww, wh);
            x += ww + gap;
        }
        y += h + gap;
    }
    out
}

fn split_rows(wins: &[Rect], by_y: &[usize], rows: usize) -> Vec<Vec<usize>> {
    let norm = |i: usize| wins[i].w / wins[i].h.max(1.0);
    let total: f32 = by_y.iter().map(|&i| norm(i)).sum();
    let mut out: Vec<Vec<usize>> = vec![vec![]];
    let mut acc = 0.0;
    for (k, &i) in by_y.iter().enumerate() {
        let left = by_y.len() - k;
        let made = out.len();
        let row_full = acc + norm(i) * 0.5 > total * made as f32 / rows as f32;
        if made < rows && !out[made - 1].is_empty() && (row_full || left == rows - made) {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(i);
        acc += norm(i);
    }
    for r in &mut out {
        r.sort_by(|&a, &b| wins[a].cx().total_cmp(&wins[b].cx()));
    }
    out
}

fn fit(wins: &[Rect], rows: &[Vec<usize>], area: Rect, gap: f32, label: f32) -> f32 {
    let mut s = f32::MAX;
    for r in rows {
        let w: f32 = r.iter().map(|&i| wins[i].w).sum();
        s = s.min((area.w - gap * (r.len() as f32 - 1.0)).max(1.0) / w.max(1.0));
    }
    let h: f32 = rows.iter().map(|r| r.iter().map(|&i| wins[i].h).fold(0.0, f32::max)).sum();
    s.min((area.h - gap * (rows.len() as f32 - 1.0) - label * rows.len() as f32).max(1.0) / h.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(wins: &[Rect]) -> Vec<Rect> {
        let area = rect(40.0, 40.0, 1840.0, 940.0);
        let out = arrange(wins, area, 28.0, 30.0);
        for (i, a) in out.iter().enumerate() {
            assert!(
                a.x >= area.x - 0.5 && a.right() <= area.right() + 0.5 && a.y >= area.y - 0.5 && a.bottom() <= area.bottom() + 0.5,
                "{a:?} outside"
            );
            assert!((a.w / a.h - wins[i].w / wins[i].h).abs() < 0.02, "aspect ratio changed");
            assert!(a.w <= wins[i].w + 0.5, "window was enlarged");
            for b in &out[i + 1..] {
                let overlap = a.x < b.right() - 0.5 && b.x < a.right() - 0.5 && a.y < b.bottom() - 0.5 && b.y < a.bottom() - 0.5;
                assert!(!overlap, "{a:?} overlaps {b:?}");
            }
        }
        out
    }

    #[test]
    fn single_window_is_centred() {
        let o = check(&[rect(0.0, 0.0, 800.0, 600.0)]);
        assert!((o[0].cx() - 960.0).abs() < 1.0);
    }

    #[test]
    fn many_shapes_never_overlap() {
        for n in 1..=24usize {
            let wins: Vec<Rect> = (0..n)
                .map(|i| {
                    let k = i as f32;
                    rect((k * 137.0) % 1100.0, (k * 211.0) % 500.0, 300.0 + (k * 97.0) % 1500.0, 200.0 + (k * 61.0) % 800.0)
                })
                .collect();
            check(&wins);
        }
    }

    #[test]
    fn left_window_stays_left() {
        let o = check(&[rect(1000.0, 100.0, 800.0, 700.0), rect(20.0, 100.0, 800.0, 700.0)]);
        assert!(o[1].x < o[0].x);
    }
}
