//! Where displays stand beside each other, and what fills one.

use crate::geom::IRect;

/// Whether a window has a whole display to itself, as games, films and presentations do. Most give up their
/// title bar for that, but some keep it where nobody can see it. An ordinary maximised window may cover a
/// display as well, if nothing keeps an edge of it free.
pub fn fills(window: &IRect, title: bool, maximised: bool, display: &IRect, free: &IRect) -> bool {
    window.covers(display) && !(title && maximised && free == display)
}

/// A display: where it begins, and how large it is.
pub type Box4 = (i32, i32, i32, i32);

fn overlaps(a: Box4, b: Box4) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn keep(v: i32, lo: i32, hi: i32) -> i32 {
    v.max(lo).min(hi)
}

/// Let the one that was moved stand against the others, as near as possible to where it was put down.
pub fn settle(all: &mut [Box4], moved: usize) {
    let m = all[moved];
    let others: Vec<Box4> = all.iter().enumerate().filter(|o| o.0 != moved).map(|o| *o.1).collect();
    let mut best: Option<(i64, Box4)> = None;
    for o in &others {
        // At least a part of the edges has to touch for the pointer to get across.
        let (reach_x, reach_y) = (o.2.min(m.2) / 8, o.3.min(m.3) / 8);
        let x = keep(m.0, o.0 - m.2 + reach_x, o.0 + o.2 - reach_x);
        let y = keep(m.1, o.1 - m.3 + reach_y, o.1 + o.3 - reach_y);
        // Edges that nearly line up do so exactly.
        let near = |v: i32, marks: [i32; 2], by: i32| marks.into_iter().find(|k| (v - k).abs() < by).unwrap_or(v);
        let x = near(x, [o.0, o.0 + o.2 - m.2], o.2 / 16);
        let y = near(y, [o.1, o.1 + o.3 - m.3], o.3 / 16);
        for p in [(o.0 - m.2, y), (o.0 + o.2, y), (x, o.1 - m.3), (x, o.1 + o.3)] {
            let q = (p.0, p.1, m.2, m.3);
            if others.iter().any(|o| overlaps(q, *o)) {
                continue;
            }
            let d = (p.0 - m.0) as i64 * (p.0 - m.0) as i64 + (p.1 - m.1) as i64 * (p.1 - m.1) as i64;
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, q));
            }
        }
    }
    if let Some((_, q)) = best {
        all[moved] = q;
    }
}

/// Count places from the corner of one of them, which is then the main one.
pub fn from_main(all: &mut [Box4], main: usize) {
    let (x, y) = (all[main].0, all[main].1);
    for b in all {
        (b.0, b.1) = (b.0 - x, b.1 - y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Box4 = (0, 0, 1920, 1080);

    #[test]
    fn what_fills_a_display() {
        use crate::geom::irect;
        let (all, free) = (irect(0, 0, 1920, 1080), irect(0, 30, 1920, 999));
        let over = irect(-8, -8, 1928, 1088);
        assert!(fills(&all, false, false, &all, &free), "a game without a frame");
        assert!(fills(&all, true, false, &all, &free), "an app from the Store that fills the screen");
        assert!(fills(&over, true, true, &all, &free), "one that does not care for the edges that are kept free");
        assert!(!fills(&over, true, true, &all, &all), "maximised, with nothing at the edges");
        assert!(fills(&over, false, true, &all, &all));
        assert!(!fills(&irect(-8, 22, 1928, 1007), true, true, &all, &free), "maximised beside the dock");
        assert!(!fills(&all, false, false, &irect(1920, 0, 3840, 1080), &free), "on the other display");
    }

    #[test]
    fn one_display_stands_against_the_other() {
        let mut v = [A, (1700, 30, 1280, 1024)];
        settle(&mut v, 1);
        assert_eq!(v[1], (1920, 0, 1280, 1024), "to the right, and lined up at the top");
        let mut v = [A, (300, -900, 1280, 1024)];
        settle(&mut v, 1);
        assert_eq!(v[1], (300, -1024, 1280, 1024), "above, where it was put");
        let mut v = [A, (-9000, 5000, 1280, 1024)];
        settle(&mut v, 1);
        assert!(!overlaps(v[0], v[1]));
        assert!(v[1].0 + v[1].2 == 0 || v[1].1 == 1080, "touching: {:?}", v[1]);
    }

    #[test]
    fn a_third_one_finds_room_too() {
        let mut v = [A, (1920, 0, 1920, 1080), (1000, 200, 1280, 1024)];
        settle(&mut v, 2);
        assert!(!overlaps(v[2], v[0]) && !overlaps(v[2], v[1]), "{:?}", v[2]);
        from_main(&mut v, 1);
        assert_eq!((v[1].0, v[0].0), (0, -1920));
    }

    #[test]
    fn a_display_by_itself_stays() {
        let mut v = [A];
        settle(&mut v, 0);
        assert_eq!(v[0], A);
    }
}
