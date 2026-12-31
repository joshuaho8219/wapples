//! Dock magnification. The icon under the pointer stays under the pointer while its neighbours
//! grow and slide outwards, so aiming never feels like chasing.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// Left edge and size of the icon box after magnification.
    pub x: f32,
    pub size: f32,
}

pub struct Params {
    pub size: f32,
    pub gap: f32,
    /// Peak icon scale, e.g. 1.5.
    pub peak: f32,
    /// 0 = resting layout, 1 = fully magnified.
    pub amount: f32,
}

/// `widths` are the resting widths of each slot as a multiple of `size` (separators are thin).
/// `cursor` is in the same coordinates as `left`. Returns slots plus the bar's new left and right edges.
pub fn layout(widths: &[f32], left: f32, cursor: Option<f32>, p: &Params) -> (Vec<Slot>, f32, f32) {
    let pitch = p.size + p.gap;
    let mut rest = Vec::with_capacity(widths.len());
    let mut x = left;
    for w in widths {
        let ww = w * p.size;
        rest.push((x, ww));
        x += ww + p.gap;
    }
    let right = if widths.is_empty() { left } else { x - p.gap };
    let (Some(cur), true) = (cursor, p.amount > 0.0 && p.peak > 1.0) else {
        return (rest.iter().map(|&(x, w)| Slot { x, size: w }).collect(), left, right);
    };
    let cur = cur.clamp(left, right.max(left));
    let reach = pitch * 2.6;
    let grown: Vec<f32> = rest
        .iter()
        .zip(widths)
        .map(|(&(x, w), rel)| {
            if *rel < 0.99 {
                return w;
            }
            let d = ((cur - (x + w * 0.5)).abs() / reach).min(1.0);
            let fall = 0.5 + 0.5 * (std::f32::consts::PI * d).cos();
            w * (1.0 + (p.peak - 1.0) * p.amount * fall)
        })
        .collect();
    // Find where the cursor sits in the resting layout, then place that same point under it.
    let mut before = 0.0;
    let mut anchor = 0.0;
    for (i, &(x, w)) in rest.iter().enumerate() {
        let end = x + w + if i + 1 < rest.len() { p.gap } else { 0.0 };
        if cur <= end || i + 1 == rest.len() {
            anchor = if cur <= x + w {
                before + ((cur - x) / w.max(0.001)).clamp(0.0, 1.0) * grown[i]
            } else {
                before + grown[i] + (cur - (x + w))
            };
            break;
        }
        before += grown[i] + p.gap;
    }
    let mut x = cur - anchor;
    let new_left = x;
    let mut out = Vec::with_capacity(widths.len());
    for g in &grown {
        out.push(Slot { x, size: *g });
        x += g + p.gap;
    }
    (out, new_left, x - p.gap)
}

/// Extra width the bar can gain on one side when fully magnified; used to size the window once.
pub fn max_growth(p: &Params, count: usize) -> f32 {
    let widths = vec![1.0; count];
    let mut m: f32 = 0.0;
    let total = count as f32 * (p.size + p.gap) - p.gap;
    let full = Params { amount: 1.0, ..*p };
    for i in 0..=count * 2 {
        let c = total * i as f32 / (count * 2).max(1) as f32;
        let (_, l, r) = layout(&widths, 0.0, Some(c), &full);
        m = m.max(-l).max(r - total);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Params = Params { size: 50.0, gap: 6.0, peak: 1.6, amount: 1.0 };

    #[test]
    fn rest_layout_is_even() {
        let (s, l, r) = layout(&[1.0, 1.0, 1.0], 10.0, None, &P);
        assert_eq!(s[1], Slot { x: 66.0, size: 50.0 });
        assert_eq!((l, r), (10.0, 172.0));
    }

    #[test]
    fn hovered_icon_stays_under_the_pointer() {
        let widths = [1.0; 9];
        for i in 0..widths.len() {
            for f in [0.05, 0.5, 0.95] {
                let cur = i as f32 * 56.0 + 50.0 * f;
                let (s, ..) = layout(&widths, 0.0, Some(cur), &P);
                assert!(cur >= s[i].x - 0.01 && cur <= s[i].x + s[i].size + 0.01, "icon {i} slid out from under {cur}: {:?}", s[i]);
            }
        }
    }

    #[test]
    fn order_and_gaps_survive_magnification() {
        let (s, l, r) = layout(&[1.0, 1.0, 0.1, 1.0, 1.0], 0.0, Some(120.0), &P);
        for w in s.windows(2) {
            assert!((w[1].x - (w[0].x + w[0].size) - 6.0).abs() < 0.01);
        }
        assert!((s[2].size - 5.0).abs() < 0.01, "separators never grow");
        assert!(l <= 0.0 && r >= s[4].x + s[4].size - 0.01);
    }

    #[test]
    fn motion_is_continuous() {
        let widths = [1.0; 7];
        let mut last: Option<Vec<Slot>> = None;
        let mut c = 0.0;
        while c < 386.0 {
            let (s, ..) = layout(&widths, 0.0, Some(c), &P);
            if let Some(l) = last {
                for (a, b) in l.iter().zip(&s) {
                    assert!((a.x - b.x).abs() < 2.5, "jump at {c}");
                }
            }
            last = Some(s);
            c += 1.0;
        }
    }

    #[test]
    fn growth_bound_holds() {
        let g = max_growth(&P, 9);
        let total = 9.0 * 56.0 - 6.0;
        for c in 0..(total as i32) {
            let (_, l, r) = layout(&[1.0; 9], 0.0, Some(c as f32), &P);
            assert!(-l <= g + 4.0 && r - total <= g + 4.0);
        }
    }
}
