//! Finding a window's own buttons by what they look like.
//!
//! Some programs draw their own title bar, buttons and all, and tell Windows nothing about it. But they
//! all draw the same three signs, at even distances in the top right corner: a line, a box and a cross.
//! Small windows, such as one to sign in with, often have only some of them.

use super::pixels::Pixels;

/// Something drawn in a colour other than the background's.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

impl Mark {
    fn w(&self) -> f32 {
        (self.r - self.l) as f32
    }
    fn h(&self) -> f32 {
        (self.b - self.t) as f32
    }
    fn cx(&self) -> f32 {
        (self.l + self.r) as f32 * 0.5
    }
    fn cy(&self) -> f32 {
        (self.t + self.b) as f32 * 0.5
    }
}

struct Mask {
    w: i32,
    h: i32,
    on: Vec<bool>,
}

impl Mask {
    fn at(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.on[(y * self.w + x) as usize]
    }

    /// Whether there is anything at a point or right next to it.
    fn near(&self, x: f32, y: f32) -> bool {
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        (-1..=1).any(|d| self.at(x + d, y) || self.at(x, y + d))
    }

    /// Everything that hangs together, or nearly.
    fn marks(&self) -> Vec<Mark> {
        let mut seen = vec![false; self.on.len()];
        let mut out = vec![];
        for i in 0..self.on.len() {
            if !self.on[i] || seen[i] {
                continue;
            }
            let (x, y) = (i as i32 % self.w, i as i32 / self.w);
            let mut m = Mark { l: x, t: y, r: x + 1, b: y + 1 };
            let mut todo = vec![(x, y)];
            seen[i] = true;
            while let Some((x, y)) = todo.pop() {
                m = Mark { l: m.l.min(x), t: m.t.min(y), r: m.r.max(x + 1), b: m.b.max(y + 1) };
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        let n = (ny * self.w + nx) as usize;
                        if self.at(nx, ny) && !seen[n] {
                            seen[n] = true;
                            todo.push((nx, ny));
                        }
                    }
                }
            }
            out.push(m);
        }
        out
    }

    fn is_line(&self, m: &Mark, k: f32) -> bool {
        m.w() >= 6.0 * k && m.w() <= 19.0 * k && m.h() <= 3.2 * k && m.w() >= m.h() * 3.0
    }

    fn squarish(&self, m: &Mark, k: f32) -> bool {
        let fit = |v: f32| (6.0 * k..=19.0 * k).contains(&v);
        fit(m.w()) && fit(m.h()) && (m.w() / m.h() - 1.0).abs() <= 0.34
    }

    /// Two diagonals that meet, and nothing at the middle of any side.
    fn is_cross(&self, m: &Mark, k: f32) -> bool {
        if !self.squarish(m, k) {
            return false;
        }
        let at = |u: f32, v: f32| (m.l as f32 + u * (m.w() - 1.0) + 0.5, m.t as f32 + v * (m.h() - 1.0) + 0.5);
        let steps = 9;
        let on = (0..steps)
            .flat_map(|i| {
                let u = (i as f32 + 0.5) / steps as f32;
                [at(u, u), at(u, 1.0 - u)]
            })
            .filter(|p| self.near(p.0, p.1))
            .count();
        let sides = [at(0.0, 0.5), at(1.0, 0.5), at(0.5, 0.0), at(0.5, 1.0)];
        on >= steps * 2 - 2 && !sides.iter().any(|p| self.at(p.0 as i32, p.1 as i32))
    }

    /// An outline with nothing in it: one box, or two when the window fills the screen.
    fn is_box(&self, m: &Mark, k: f32) -> bool {
        if !self.squarish(m, k) {
            return false;
        }
        // Somewhere near the middle there is a hole, with a wall on every side of it.
        let walled = |x: i32, y: i32| {
            !self.at(x, y)
                && (m.l..x).any(|i| self.at(i, y))
                && (x + 1..m.r).any(|i| self.at(i, y))
                && (m.t..y).any(|i| self.at(x, i))
                && (y + 1..m.b).any(|i| self.at(x, i))
        };
        let (x, y) = (m.cx() as i32, m.cy() as i32);
        let d = (m.w() * 0.22) as i32;
        let holes = [(0, 0), (-d, d), (-d, 0), (0, d)].iter().filter(|o| walled(x + o.0, y + o.1)).count();
        // Most of the outline is there.
        let n = 8;
        let on = (0..n)
            .flat_map(|i| {
                let u = (i as f32 + 0.5) / n as f32;
                [(m.l as f32 + u * m.w(), m.b as f32 - 0.5), (m.l as f32 + 0.5, m.t as f32 + (0.3 + 0.7 * u) * m.h())]
            })
            .filter(|p| self.near(p.0, p.1))
            .count();
        holes >= 2 && on >= n * 2 * 3 / 5
    }
}

/// The colour that most of the picture has.
fn ground(px: &Pixels) -> [u8; 3] {
    let mut n = vec![0u32; 4096];
    let key = |p: &[u8]| (p[0] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[2] as usize >> 4;
    px.data.chunks_exact(4).for_each(|p| n[key(p)] += 1);
    let best = (0..n.len()).max_by_key(|i| n[*i]).unwrap_or(0);
    px.data.chunks_exact(4).find(|p| key(p) == best).map_or([0; 3], |p| [p[0], p[1], p[2]])
}

/// Look for a window's buttons in a picture of its top right corner. Returns how far in from the right
/// edge they reach, and how far down from the top. `k` is the number of pixels per DIP.
pub fn buttons(px: &Pixels, k: f32) -> Option<(i32, i32)> {
    let back = ground(px);
    let on = px.data.chunks_exact(4).map(|p| (0..3).map(|c| p[c].abs_diff(back[c]) as u32).sum::<u32>() > 90).collect();
    let m = Mask { w: px.w as i32, h: px.h as i32, on };
    let marks = m.marks();
    let cross = marks.iter().filter(|c| m.w as f32 - c.cx() <= 48.0 * k && m.is_cross(c, k)).max_by(|a, b| a.cx().total_cmp(&b.cx()))?;
    let gap = |a: &Mark, b: &Mark| b.cx() - a.cx();
    let even = |d: f32| (17.0 * k..=62.0 * k).contains(&d);
    // The line may sit at the foot of its button.
    let level = |a: &Mark| (-5.0 * k..=9.0 * k).contains(&(a.cy() - cross.cy()));
    let boxed = marks.iter().filter(|b| even(gap(b, cross)) && (b.cy() - cross.cy()).abs() <= 4.0 * k && m.is_box(b, k));
    let boxed = boxed.max_by(|a, b| a.cx().total_cmp(&b.cx()));
    let lined = |from: &Mark, step: Option<f32>| {
        let fits = |d: f32| even(d) && step.is_none_or(|s| (d - s).abs() <= 7.0 * k);
        marks.iter().filter(|l| fits(gap(l, from)) && level(l) && m.is_line(l, k)).max_by(|a, b| a.cx().total_cmp(&b.cx())).copied()
    };
    // Windows that cannot be made larger have no box.
    let (last, step) = match boxed {
        Some(b) => {
            let s = gap(b, cross);
            match lined(b, Some(s)) {
                Some(l) => (l, s),
                None => (*b, s),
            }
        }
        None => match lined(cross, None) {
            Some(l) => (l, gap(&l, cross)),
            // A cross by itself closes the window only if it sits right in the corner. Anywhere else, it
            // may be for a tab or a message.
            None => {
                let (x, y) = (m.w as f32 - cross.cx(), cross.cy());
                if x.max(y) > 26.0 * k || (x - y).abs() > 9.0 * k {
                    return None;
                }
                (*cross, x * 2.0)
            }
        },
    };
    let reach = (m.w as f32 - last.cx() + step * 0.5).ceil().min(m.w as f32) as i32;
    // As far down as it is above, unless something else comes before that.
    let low = marks.iter().filter(|a| a.cx() >= last.cx() - step * 0.5).fold(0, |b, a| if level(a) { b.max(a.b) } else { b });
    let bottom = (cross.cy() * 2.0).ceil().max(low as f32 + 3.0 * k) as i32;
    let free = |y: i32| (m.w - reach..m.w).all(|x| !m.at(x, y));
    let deep = (low..bottom.min(m.h)).take_while(|y| free(*y)).last().map_or(low, |y| y + 1);
    Some((reach, deep))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture from drawings of its parts: each at a place, in characters, on a plain ground.
    fn draw(w: u32, h: u32, ground: [u8; 3], ink: [u8; 3], parts: &[(i32, i32, &str)]) -> Pixels {
        let mut p = Pixels::new(w, h);
        p.data.chunks_exact_mut(4).for_each(|c| c.copy_from_slice(&[ground[0], ground[1], ground[2], 255]));
        for (x, y, s) in parts {
            for (dy, row) in s.lines().filter(|r| !r.trim().is_empty()).enumerate() {
                for (dx, c) in row.trim().chars().enumerate() {
                    if c == '#' {
                        let i = (((y + dy as i32) as u32 * w + (x + dx as i32) as u32) * 4) as usize;
                        p.data[i..i + 3].copy_from_slice(&ink);
                    }
                }
            }
        }
        p
    }

    const LINE: &str = "##########";
    const BOX: &str = "
        ##########
        #........#
        #........#
        #........#
        #........#
        #........#
        #........#
        #........#
        #........#
        ##########";
    /// Edge's cross, as it came out on a real computer.
    const CROSS: &str = "
        ###......###
        .###....###.
        ..###..###..
        ...######...
        ....####....
        ....####....
        ...######...
        ..###..###..
        .###....###.
        ###......###";
    /// Opera's signs, with the two boxes of a window that fills the screen.
    const BOXES: &str = "
        ....#######...
        ..###########.
        ..##........##
        #########..##.
        ##########..##
        ##........##.##
        ##........##.##
        ##........##.##
        ##........##.##
        ##........##.##
        ##........##.##
        ##........#####
        ##........####.
        ##........##...
        .###########...
        ..##########...";
    const THIN: &str = "
        ##..........#.
        ###.......##..
        .###.....###..
        ..###...##....
        ...##.###.....
        ....#####.....
        .....###......
        ....#####.....
        ...##..###....
        ..###...###...
        .###.....###..
        ###.......###.
        ##..........#.";

    #[test]
    fn finds_what_edge_draws() {
        let p = draw(260, 48, [253, 226, 212], [30, 30, 30], &[(125, 20, LINE), (171, 15, BOX), (216, 15, CROSS)]);
        let (w, h) = buttons(&p, 1.0).unwrap();
        assert!((150..=156).contains(&w) && (38..=41).contains(&h), "{w} {h}");
    }

    #[test]
    fn finds_what_opera_draws_and_leaves_its_neighbours() {
        let ring = "
            ..#####..
            .##...##.
            ##.....##
            #.......#
            #.......#
            ##.....##
            .##...##.
            ..#####..";
        let p =
            draw(260, 48, [24, 15, 18], [74, 20, 220], &[(142, 11, ring), (170, 24, "#############"), (197, 11, BOXES), (226, 12, THIN)]);
        let (w, h) = buttons(&p, 1.0).unwrap();
        // The magnifying glass is at 146, and stays.
        assert!((92..=100).contains(&w), "{w} {h}");
        assert!((26..=38).contains(&h), "{w} {h}");
    }

    #[test]
    fn finds_them_on_a_display_with_twice_the_pixels() {
        let p = draw(260, 48, [40, 40, 40], [240, 240, 240], &[(125, 20, LINE), (171, 15, BOX), (216, 15, CROSS)]);
        let mut big = Pixels::new(520, 96);
        for y in 0..96 {
            for x in 0..520 {
                let (a, b) = (((y * 520 + x) * 4) as usize, ((y / 2 * 260 + x / 2) * 4) as usize);
                big.data[a..a + 4].copy_from_slice(&p.data[b..b + 4]);
            }
        }
        let (w, h) = buttons(&big, 2.0).unwrap();
        assert!((300..=312).contains(&w) && (76..=82).contains(&h), "{w} {h}");
    }

    #[test]
    fn a_window_of_fixed_size_has_no_box() {
        let p = draw(260, 48, [40, 40, 40], [240, 240, 240], &[(191, 20, LINE), (226, 15, CROSS)]);
        let (w, _) = buttons(&p, 1.0).unwrap();
        assert!((78..=84).contains(&w), "{w}");
    }

    #[test]
    fn a_cross_by_itself_counts_only_in_the_corner() {
        // From the window in which one signs in to Steam.
        let cross = "
            .#........#
            ###......##
            .###....###
            ..###..###.
            ...######..
            ....####...
            ....####...
            ...######..
            ..###..###.
            .###....###
            ###......##
            .#........#";
        let at = |x, y| buttons(&draw(220, 52, [42, 37, 36], [160, 152, 143], &[(x, y, cross)]), 1.0);
        let (w, h) = at(197, 10).unwrap();
        assert!((33..=36).contains(&w) && (29..=33).contains(&h), "{w} {h}");
        // Further in, or further down, it belongs to something else.
        assert_eq!(at(180, 10), None);
        assert_eq!(at(197, 30), None);
    }

    #[test]
    fn other_things_up_there_are_left_alone() {
        let plus = "
            .....##.....
            .....##.....
            .....##.....
            .....##.....
            .....##.....
            ############
            ############
            .....##.....
            .....##.....
            .....##.....
            .....##.....
            .....##.....";
        // A plus is no cross, and a cross by itself may close no more than a tab or a message.
        for parts in [
            vec![(125, 20, LINE), (171, 15, BOX), (216, 14, plus)],
            vec![(216, 15, CROSS)],
            vec![(20, 20, LINE), (216, 15, CROSS)],
            vec![(171, 15, BOX), (125, 20, LINE)],
            vec![],
        ] {
            assert_eq!(buttons(&draw(260, 48, [250, 250, 250], [30, 30, 30], &parts), 1.0), None, "{}", parts.len());
        }
    }

    #[test]
    fn stays_above_what_comes_right_below() {
        let bar = "#".repeat(200);
        let p = draw(260, 48, [250, 250, 250], [30, 30, 30], &[(125, 11, LINE), (171, 6, BOX), (216, 6, CROSS), (50, 24, bar.as_str())]);
        let (_, h) = buttons(&p, 1.0).unwrap();
        assert!((19..=24).contains(&h), "{h}");
    }
}
