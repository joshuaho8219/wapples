//! Icons on a Mac-style desktop: a grid that starts in the top right corner and fills downwards, and
//! what each icon looks like with its name beneath it.

use super::pixels::Pixels;
use crate::geom::*;
use std::collections::HashSet;

/// A cell of the grid: which display, how many columns in from the right, and how many rows down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Spot {
    pub screen: usize,
    pub col: i32,
    pub row: i32,
}

pub fn spot(screen: usize, col: i32, row: i32) -> Spot {
    Spot { screen, col, row }
}

/// The grid on one display, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub area: IRect,
    /// Pixels per DIP.
    pub k: f32,
    /// Size of a picture.
    pub icon: i32,
    pub w: i32,
    pub h: i32,
    pub cols: i32,
    pub rows: i32,
}

/// Space above the picture within its cell, and between picture and name, in DIPs.
const TOP: f32 = 8.0;
const GAP: f32 = 7.0;
/// Height of one line of a name.
pub const LINE: f32 = 16.0;
pub const TEXT: f32 = 12.0;

impl Grid {
    pub fn new(area: IRect, k: f32, icon: f32) -> Grid {
        let px = |v: f32| (v * k).round() as i32;
        let (w, h) = (px(icon + 46.0), px(TOP + icon + GAP + LINE * 2.0 + 6.0));
        let edge = px(6.0);
        let area = irect(area.l + edge, area.t + edge, area.r - edge, area.b - edge);
        Grid { area, k, icon: px(icon), w, h, cols: (area.w() / w).max(1), rows: (area.h() / h).max(1) }
    }

    pub fn has(&self, col: i32, row: i32) -> bool {
        (0..self.cols).contains(&col) && (0..self.rows).contains(&row)
    }

    /// Where a cell is on screen.
    pub fn cell(&self, col: i32, row: i32) -> IRect {
        let (x, y) = (self.area.r - (col + 1) * self.w, self.area.t + row * self.h);
        irect(x, y, x + self.w, y + self.h)
    }

    /// The cell whose middle is closest to a point.
    pub fn nearest(&self, x: i32, y: i32) -> (i32, i32) {
        let col = ((self.area.r - x) as f32 / self.w as f32).floor() as i32;
        let row = ((y - self.area.t) as f32 / self.h as f32).floor() as i32;
        (col.clamp(0, self.cols - 1), row.clamp(0, self.rows - 1))
    }

    /// The picture within a cell, and the room for the name under it.
    pub fn picture(&self, cell: IRect) -> IRect {
        let (x, y) = (cell.l + (self.w - self.icon) / 2, cell.t + (TOP * self.k).round() as i32);
        irect(x, y, x + self.icon, y + self.icon)
    }

    /// Top of the first line of the name, from the top of the cell.
    pub fn name_top(&self) -> i32 {
        ((TOP + GAP) * self.k).round() as i32 + self.icon
    }

    /// Widest a line of the name may be.
    pub fn room(&self) -> f32 {
        self.w as f32 - 12.0 * self.k
    }
}

/// Whether a program puts widgets on the desktop, going by the path of its file. Rainmeter's have a name of
/// their own, so they are not in here. Gadgets, which Windows 7 had and GadgetPack brings back, all belong to
/// the sidebar.
pub fn makes_widgets(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    ["sidebar.exe", "xwidget.exe"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Cells that something else on the desktop lies over, such as a clock or a list of tasks.
pub fn shaded(grids: &[Grid], by: &[IRect]) -> HashSet<Spot> {
    let cells = grids.iter().enumerate().flat_map(|(i, g)| (0..g.cols).flat_map(move |c| (0..g.rows).map(move |r| (spot(i, c, r), g))));
    // Nothing of an icon reaches right to the edge of its cell.
    let under = |s: &Spot, g: &Grid| {
        let c = g.cell(s.col, s.row).inflate((-7.0 * g.k) as i32);
        by.iter().any(|b| b.intersects(&c))
    };
    cells.filter(|(s, g)| under(s, g)).map(|c| c.0).collect()
}

/// Find everything a place. What has one already keeps it if it is there, in the open, and nobody came
/// first; the rest go to the first free cells, down the right-hand side of the main display.
pub fn settle(known: &[Option<Spot>], grids: &[Grid], shade: &HashSet<Spot>) -> Vec<Spot> {
    let mut taken = shade.clone();
    let fits = |s: &Spot| grids.get(s.screen).is_some_and(|g| g.has(s.col, s.row));
    let mut out: Vec<Option<Spot>> = known.iter().map(|k| k.filter(|s| fits(s) && taken.insert(*s))).collect();
    // Something that lost its cell to another stays as near to it as it can.
    for (o, k) in out.iter_mut().zip(known).filter(|(o, _)| o.is_none()) {
        *o = k.filter(fits).and_then(|s| beside(s, &grids[s.screen], &taken));
        taken.extend(*o);
    }
    let all = || grids.iter().enumerate().flat_map(|(i, g)| (0..g.cols).flat_map(move |c| (0..g.rows).map(move |r| spot(i, c, r))));
    // Only when there is no room left in the open do any go under something.
    let mut free = all().filter(|s| !taken.contains(s)).chain(all().filter(|s| shade.contains(s)));
    for o in out.iter_mut().filter(|o| o.is_none()) {
        *o = free.next();
    }
    // More icons than cells: the last one holds the remainder.
    let last = grids.first().map_or(Spot::default(), |g| spot(0, g.cols - 1, g.rows - 1));
    out.into_iter().map(|o| o.unwrap_or(last)).collect()
}

/// The free cell nearest to one that is taken.
fn beside(s: Spot, g: &Grid, taken: &HashSet<Spot>) -> Option<Spot> {
    (0..g.cols)
        .flat_map(|c| (0..g.rows).map(move |r| spot(s.screen, c, r)))
        .filter(|t| !taken.contains(t))
        .min_by_key(|t| ((t.col - s.col).pow(2) + (t.row - s.row).pow(2), t.col, t.row))
}

/// The icon an arrow key leads to: the nearest one in that direction, preferring those in line.
pub fn toward(from: (i32, i32), to: impl Iterator<Item = (usize, (i32, i32))>, dx: i32, dy: i32) -> Option<usize> {
    to.filter_map(|(i, p)| {
        let (x, y) = (p.0 - from.0, p.1 - from.1);
        let (along, across) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
        (along > 0 && across <= along * 2).then_some((along + across * 2, i))
    })
    .min()
    .map(|v| v.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Look {
    pub picked: bool,
    /// Something is being dragged over it that it would take.
    pub hot: bool,
    /// Hidden, or about to be moved by a paste.
    pub faint: bool,
    /// Its name is being edited in a box of its own.
    pub nameless: bool,
}

/// Draw one icon: a cell-sized picture with everything in place.
pub fn face(g: &Grid, pic: Option<&Pixels>, name: &[Pixels], look: Look, accent: Color) -> Pixels {
    let mut out = Pixels::new(g.w as u32, g.h as u32);
    let (k, cell) = (g.k, irect(0, 0, g.w, g.h));
    let p = g.picture(cell);
    let lit = look.picked || look.hot;
    if lit {
        let r = p.inflate((5.0 * k) as i32);
        let fill = if look.hot { accent.alpha(0.42) } else { Color::BLACK.alpha(0.30) };
        block(&mut out, r, 9.0 * k, fill, Some((Color::WHITE.alpha(0.30), k)));
    }
    if let Some(pic) = pic {
        over(&mut out, pic, p.l, p.t);
    }
    if !look.nameless {
        let (top, line) = (g.name_top(), (LINE * k).round() as i32);
        let at: Vec<(i32, i32)> =
            name.iter().enumerate().map(|(i, t)| ((g.w - t.w as i32) / 2, top + i as i32 * line + (line - t.h as i32) / 2)).collect();
        if lit {
            for (i, t) in name.iter().enumerate() {
                let (w, y) = (t.w as i32 + (9.0 * k) as i32, top + i as i32 * line);
                let x = (g.w - w) / 2;
                block(&mut out, irect(x, y, x + w, y + line), 4.0 * k, accent, None);
            }
        } else {
            shade(&mut out, name, &at, k);
        }
        let ink = if lit && accent.luma() > 0.72 { Color::BLACK } else { Color::WHITE };
        for (t, (x, y)) in name.iter().zip(&at) {
            print(&mut out, t, *x, *y, ink);
        }
    }
    if look.faint {
        out.data.iter_mut().for_each(|b| *b /= 2);
    }
    out
}

/// The shadow that keeps white letters readable on any picture: a tight one and a wide one.
fn shade(out: &mut Pixels, name: &[Pixels], at: &[(i32, i32)], k: f32) {
    let (w, h) = (out.w as usize, out.h as usize);
    let mut a = vec![0.0f32; w * h];
    let drop = (1.0 * k).round() as i32;
    for (t, (x, y)) in name.iter().zip(at) {
        for ty in 0..t.h as i32 {
            for tx in 0..t.w as i32 {
                let (px, py) = (x + tx, y + ty + drop);
                if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                    a[py as usize * w + px as usize] = t.at(tx as u32, ty as u32)[3] as f32 / 255.0;
                }
            }
        }
    }
    let tight = soften(&a, w, h, (1.0 * k).round().max(1.0) as usize);
    let wide = soften(&a, w, h, (2.6 * k).round().max(2.0) as usize);
    for (i, p) in out.data.chunks_exact_mut(4).enumerate() {
        let s = (tight[i] * 0.95 + wide[i] * 0.95).min(0.82);
        if s > 0.004 {
            p[3] = ((s + p[3] as f32 / 255.0 * (1.0 - s)) * 255.0 + 0.5) as u8;
            for c in 0..3 {
                p[c] = (p[c] as f32 * (1.0 - s)) as u8;
            }
        }
    }
}

/// Blur by averaging over a window of `2r + 1`, twice each way.
fn soften(a: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut v = a.to_vec();
    let mut pass = |n: usize, lines: usize, step: usize, stride: usize| {
        let mut line = vec![0.0; n];
        for l in 0..lines {
            let at = |i: usize| l * stride + i * step;
            let mut sum: f32 = (0..r.min(n)).map(|i| v[at(i)]).sum();
            for (i, o) in line.iter_mut().enumerate() {
                if i + r < n {
                    sum += v[at(i + r)];
                }
                if i > r {
                    sum -= v[at(i - r - 1)];
                }
                *o = sum / (2 * r + 1) as f32;
            }
            line.iter().enumerate().for_each(|(i, x)| v[at(i)] = *x);
        }
    };
    for _ in 0..2 {
        pass(w, h, 1, w);
        pass(h, w, w, 1);
    }
    v
}

/// The box drawn while selecting with the mouse.
pub fn marquee(w: i32, h: i32) -> Pixels {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = Pixels::new(w as u32, h as u32);
    let paint = |a: f32| [(a * 255.0) as u8; 4];
    let (edge, fill) = (paint(0.72), paint(0.20));
    let row = |c: [u8; 4]| -> Vec<u8> { (0..w).flat_map(|x| if x == 0 || x == w - 1 { edge } else { c }).collect() };
    let (rim, mid) = (row(edge), row(fill));
    for (y, r) in out.data.chunks_exact_mut(w as usize * 4).enumerate() {
        r.copy_from_slice(if y == 0 || y as i32 == h - 1 { &rim } else { &mid });
    }
    out
}

fn blend(p: &mut [u8], c: Color, a: f32) {
    for (i, v) in [c.b, c.g, c.r, 1.0].into_iter().enumerate() {
        p[i] = ((v * a + p[i] as f32 / 255.0 * (1.0 - a)) * 255.0 + 0.5).min(255.0) as u8;
    }
}

/// A rounded block of one colour, with an optional rim of its own width.
fn block(out: &mut Pixels, r: IRect, radius: f32, fill: Color, rim: Option<(Color, f32)>) {
    let (cx, cy) = ((r.l + r.r) as f32 * 0.5, (r.t + r.b) as f32 * 0.5);
    let (hw, hh) = (r.w() as f32 * 0.5 - radius, r.h() as f32 * 0.5 - radius);
    for y in r.t.max(0)..r.b.min(out.h as i32) {
        for x in r.l.max(0)..r.r.min(out.w as i32) {
            let (qx, qy) = ((x as f32 + 0.5 - cx).abs() - hw, (y as f32 + 0.5 - cy).abs() - hh);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            let a = clamp01(0.5 - d);
            if a <= 0.0 {
                continue;
            }
            let i = ((y * out.w as i32 + x) * 4) as usize;
            blend(&mut out.data[i..i + 4], fill, fill.a * a);
            if let Some((c, w)) = rim {
                blend(&mut out.data[i..i + 4], c, c.a * a * clamp01(w + 0.5 + d));
            }
        }
    }
}

fn over(out: &mut Pixels, top: &Pixels, x: i32, y: i32) {
    for sy in 0..top.h as i32 {
        for sx in 0..top.w as i32 {
            let (dx, dy) = (x + sx, y + sy);
            if dx >= 0 && dy >= 0 && dx < out.w as i32 && dy < out.h as i32 {
                let s = top.at(sx as u32, sy as u32);
                let i = ((dy * out.w as i32 + dx) * 4) as usize;
                let ia = 255 - s[3] as u32;
                for c in 0..4 {
                    out.data[i + c] = (s[c] as u32 + (out.data[i + c] as u32 * ia + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}

fn print(out: &mut Pixels, mask: &Pixels, x: i32, y: i32, ink: Color) {
    for sy in 0..mask.h as i32 {
        for sx in 0..mask.w as i32 {
            let (dx, dy) = (x + sx, y + sy);
            if dx >= 0 && dy >= 0 && dx < out.w as i32 && dy < out.h as i32 {
                let a = mask.at(sx as u32, sy as u32)[3] as f32 / 255.0;
                let i = ((dy * out.w as i32 + dx) * 4) as usize;
                blend(&mut out.data[i..i + 4], ink, a * ink.a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        Grid::new(irect(0, 30, 1920, 999), 1.0, 64.0)
    }

    #[test]
    fn widgets_are_known_by_their_program() {
        assert!(makes_widgets(r"C:\Program Files\Windows Sidebar\sidebar.exe"));
        assert!(makes_widgets(r"C:\Program Files (x86)\XWidget\XWidget.EXE"));
        // Windows' own board of widgets slides in over everything, and out again.
        assert!(!makes_widgets(r"C:\Program Files\WindowsApps\MicrosoftWindows.Client.WebExperience\Dashboard\Widgets.exe"));
        assert!(!makes_widgets(r"C:\Tools\mysidebar.exe"));
        assert!(!makes_widgets(""));
    }

    #[test]
    fn the_first_icon_is_at_the_top_right() {
        let g = grid();
        assert_eq!((g.cols, g.rows), (17, 8));
        let v = settle(&[None; 10], &[g], &HashSet::new());
        assert_eq!((v[0], v[7], v[8]), (spot(0, 0, 0), spot(0, 0, 7), spot(0, 1, 0)));
        let c = g.cell(0, 0);
        assert_eq!((c.r, c.t), (1914, 36));
        // Every cell finds itself from any point within it.
        for (col, row) in [(0, 0), (3, 5), (16, 7)] {
            let c = g.cell(col, row);
            for (x, y) in [(c.l + 1, c.t + 1), (c.r - 2, c.b - 2), (c.l + 50, c.t + 50)] {
                assert_eq!(g.nearest(x, y), (col, row));
            }
        }
        assert_eq!(g.nearest(-500, 9000), (16, 7));
    }

    #[test]
    fn places_are_kept_and_never_shared() {
        let g = grid();
        let v = settle(&[None, Some(spot(0, 0, 0)), None, Some(spot(0, 5, 2)), Some(spot(0, 0, 0))], &[g], &HashSet::new());
        assert_eq!(v[1], spot(0, 0, 0));
        assert_eq!(v[3], spot(0, 5, 2));
        // Two wanted the same cell: the second is right next to it.
        assert_eq!(v[4], spot(0, 0, 1));
        let mut all = v.clone();
        all.sort_by_key(|s| (s.screen, s.col, s.row));
        all.dedup();
        assert_eq!(all.len(), 5);
    }

    #[test]
    fn a_display_that_is_gone_sends_its_icons_home() {
        let g = grid();
        let v = settle(&[Some(spot(1, 3, 3)), Some(spot(0, 40, 2))], &[g], &HashSet::new());
        assert_eq!(v, [spot(0, 0, 0), spot(0, 0, 1)]);
        let two = settle(&[Some(spot(1, 3, 3))], &[g, g], &HashSet::new());
        assert_eq!(two, [spot(1, 3, 3)]);
    }

    #[test]
    fn more_icons_than_cells() {
        let g = Grid::new(irect(0, 0, 250, 250), 1.0, 64.0);
        let v = settle(&[None; 20], &[g], &HashSet::new());
        assert_eq!(v.len(), 20);
        assert!(v.iter().all(|s| g.has(s.col, s.row)));
    }

    #[test]
    fn arrows_go_to_the_nearest_in_line() {
        let at = [(0, 0), (0, 100), (0, 200), (100, 90), (300, 0)];
        let go = |from: usize, dx, dy| toward(at[from], at.iter().copied().enumerate().filter(|v| v.0 != from), dx, dy);
        assert_eq!(go(0, 0, 1), Some(1));
        assert_eq!(go(2, 0, -1), Some(1));
        assert_eq!(go(1, 1, 0), Some(3));
        assert_eq!(go(0, -1, 0), None);
    }

    #[test]
    fn a_face_fills_its_cell() {
        let g = grid();
        let mut pic = Pixels::new(64, 64);
        pic.data.fill(255);
        let mut word = Pixels::new(40, 14);
        word.data.fill(255);
        let plain = face(&g, Some(&pic), &[word.clone()], Look::default(), hex(0x3b82f6));
        assert_eq!((plain.w as i32, plain.h as i32), (g.w, g.h));
        assert_eq!(plain.at(0, 0)[3], 0);
        let p = g.picture(irect(0, 0, g.w, g.h));
        assert_eq!(plain.at(p.l as u32 + 5, p.t as u32 + 5), [255; 4]);
        // The name casts a shadow, but sits on a solid block when picked.
        let (x, y) = (g.w as u32 / 2 - 22, g.name_top() as u32 + 8);
        assert!(plain.at(x, y)[3] > 30 && plain.at(x, y)[0] == 0);
        let picked = face(&g, Some(&pic), &[word], Look { picked: true, ..Default::default() }, hex(0x3b82f6));
        assert!(picked.at(x, y)[3] > 200 && picked.at(x, y)[0] > 200);
        assert_eq!(marquee(4, 3).at(1, 1)[3], 51);
    }

    #[test]
    fn icons_make_room_for_what_else_is_on_the_desktop() {
        let g = Grid::new(irect(0, 30, 1920, 999), 1.0, 64.0);
        let gs = [g];
        // A clock in the top right corner, over the first two rows of the first two columns.
        let clock = irect(1710, 30, 1920, 200);
        let shade = shaded(&gs, &[clock]);
        assert!(shade.contains(&spot(0, 0, 0)) && shade.contains(&spot(0, 1, 1)) && !shade.contains(&spot(0, 0, 2)), "{shade:?}");
        // New ones start below it, one that was there moves over, and one in the open stays.
        let v = settle(&[None, Some(spot(0, 0, 0)), Some(spot(0, 3, 0)), None], &gs, &shade);
        assert_eq!(v[2], spot(0, 3, 0));
        assert!(v.iter().all(|s| !shade.contains(s)), "{v:?}");
        assert_eq!(v.iter().collect::<HashSet<_>>().len(), 4);
        // With the clock gone it is back.
        assert_eq!(settle(&[Some(spot(0, 0, 0))], &gs, &HashSet::new())[0], spot(0, 0, 0));
        // Something that covers everything keeps nobody off.
        let all = shaded(&gs, &[irect(0, 0, 1920, 1080)]);
        assert_eq!(settle(&[None], &gs, &all)[0], spot(0, 0, 0));
    }
}
