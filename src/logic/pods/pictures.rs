//! Pictures of AirPods, drawn here like all the other artwork.

use super::Look;
use crate::geom::{hex, Color};
use crate::logic::art::*;
use crate::logic::pixels::Pixels;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Both beside each other, or the whole.
    Pair,
    Left,
    Right,
    Case,
    /// The case with its lid up and both in it.
    Open,
}

impl View {
    pub const ALL: [View; 5] = [View::Pair, View::Left, View::Right, View::Case, View::Open];
}

pub fn draw(look: Look, view: View, size: u32) -> Pixels {
    let mut a = Art::new(size, 0);
    match (look, view) {
        (Look::Max, _) => headphones(&mut a),
        (_, View::Left) => bud(&mut a, look),
        (_, View::Right) => return flipped(&draw(look, View::Left, size)),
        (_, View::Case) => case(&mut a, look),
        (_, View::Open) => open(&mut a, look, size),
        (_, View::Pair) => {
            // Those with tips need more room between them.
            let (n, out) = if look == Look::Pro { (78.0, 12.0) } else { (86.0, 14.0) };
            let one = draw(look, View::Left, (size as f32 * n / 100.0) as u32);
            a.picture(&flipped(&one), 100.0 - n + out, 12.0, n);
            a.picture(&one, -out, 6.0, n);
        }
    }
    a.pixels()
}

fn flipped(p: &Pixels) -> Pixels {
    let mut out = Pixels::new(p.w, p.h);
    let n = p.w as usize;
    for (to, from) in out.data.chunks_exact_mut(n * 4).zip(p.data.chunks_exact(n * 4)) {
        to.chunks_exact_mut(4).zip(from.chunks_exact(4).rev()).for_each(|(a, b)| a.copy_from_slice(b));
    }
    out
}

const WHITE: u32 = 0xffffff;
const SHADE: u32 = 0xc9ced8;
const INK: u32 = 0x1d1f24;

fn c(v: u32) -> Color {
    hex(v)
}

/// White and smooth, with the light from the top left.
fn glossy(a: &mut Art, m: &Mask, from: (f32, f32), to: (f32, f32)) {
    a.shadow(m, 1.2, 1.6, c(0x101828).alpha(0.20));
    a.fill(m, Paint::Linear(from, to, vec![(0.0, c(WHITE)), (0.45, c(0xf6f7fa)), (1.0, c(0xd9dde5))]));
    a.inner(m, -2.4, -2.6, 2.6, c(0x8e97a8).alpha(0.55));
    a.inner(m, 1.4, 1.2, 1.2, c(WHITE).alpha(0.9));
    a.inner(m, 0.0, 0.0, 0.45, c(0x7d8698).alpha(0.45));
}

/// The left one, which looks to the right.
fn bud(a: &mut Art, look: Look) {
    let (stem, head) = match look {
        Look::Classic => (
            "M27 34C27 30 43 30 43 36L42.5 88a6.3 6.3 0 0 1-12.600 0z",
            "M20 27C20 13 33 6 48 8C62 10 71 19 69 30C67 40 57 47 46 47C31 48 20 40 20 27z",
        ),
        _ => (
            "M26 36C26 31 44 31 44 38L43.400 72a7 7 0 0 1-14 0z",
            "M19 29C19 14 33 7 48 9C62 11 70 20 68 32C66 43 56 50 45 50C30 51 19 42 19 29z",
        ),
    };
    if look == Look::Pro {
        // The tip that seals, behind the rest.
        let tip = a.path("M63.500 9.500C70 4.500 80 9 84.500 18C88.500 27 86 36.500 79 38.500C72 40 64 36 61 27z");
        a.shadow(&tip, 1.0, 1.4, c(0x101828).alpha(0.18));
        a.fill(&tip, Paint::Linear((62.0, 10.0), (88.0, 34.0), vec![(0.0, c(0xf3f4f7)), (1.0, c(0xc6ccd7))]));
        a.inner(&tip, -2.0, -2.0, 2.4, c(0x8a93a5).alpha(0.5));
        let hole = a.path("M81.500 15.500C86 18.500 88 28.500 84 32.500C80.500 31 78.500 20 81.500 15.500z");
        a.fill(&hole, c(0x5b6270).alpha(0.75));
    }
    let m = a.path(stem);
    glossy(a, &m, (26.0, 30.0), (46.0, 80.0));
    // The ring at its end.
    let end = if look == Look::Classic { 90.0 } else { 74.5 };
    let ring = a.round(31.5, end, 10.0, 3.0, 1.5).and(&m);
    a.fill(&ring, down(end, c(0xb9bfca), end + 3.0, c(0x8f97a6)));
    let m = a.path(head);
    glossy(a, &m, (24.0, 8.0), (62.0, 48.0));
    // Light on the head.
    let light = a.path("M25 27C26 20 29.500 15.500 33.500 13C31 17.500 29 22.500 28.500 30C26.500 31 24.800 29.500 25 27z");
    a.fill(&light, c(WHITE).alpha(0.8));
    match look {
        Look::Pro => {
            let vent = a.stroke("M31 17.500C34.500 13.800 39 12.600 43.500 12.900", 4.4);
            a.fill(&vent, down(11.0, c(0x15171b), 19.0, c(0x3a3e47)));
            a.inner(&vent, 0.0, -0.6, 0.5, c(WHITE).alpha(0.35));
        }
        _ => {
            // Where the sound comes out.
            let mesh =
                a.path("M57 13.500C63.500 15.500 68 21.500 66.800 28C65.800 31.500 62.500 31 60.800 27.500C58.500 23 54 17 57 13.500z");
            a.fill(&mesh, Paint::Linear((56.0, 14.0), (68.0, 30.0), vec![(0.0, c(0x4a505c)), (1.0, c(0x23262c))]));
            a.inner(&mesh, 0.6, 0.6, 0.6, c(0x000000).alpha(0.5));
            let vent = a.stroke("M33 14.800C36 12.800 39.500 12 43 12", 2.6);
            a.fill(&vent, c(0x2b2f36));
        }
    }
    let eye = a.ellipse(48.0, 36.5, 2.6, 4.2);
    a.fill(&eye, down(32.0, c(INK), 41.0, c(0x4a4f5a)));
}

/// How the case is cut: where it is, how round, and where its lid begins.
fn body(look: Look) -> (f32, f32, f32, f32, f32, f32) {
    match look {
        Look::Classic => (23.0, 13.0, 54.0, 72.0, 23.0, 37.0),
        _ => (11.0, 20.0, 78.0, 60.0, 27.0, 41.0),
    }
}

fn case(a: &mut Art, look: Look) {
    let (x, y, w, h, r, lid) = body(look);
    let m = a.round(x, y, w, h, r);
    a.shadow(&m, 2.4, 2.6, c(0x101828).alpha(0.24));
    glossy(a, &m, (x, y), (x + w * 0.8, y + h));
    let seam = a.round(x - 1.0, lid, w + 2.0, 1.1, 0.0).and(&m);
    a.fill(&seam, c(0x8d95a4).alpha(0.9));
    let under = a.round(x - 1.0, lid + 1.1, w + 2.0, 1.1, 0.0).and(&m);
    a.fill(&under, c(WHITE).alpha(0.9));
    let lamp = a.circle(50.0, lid + 9.5, 1.35);
    a.fill(&lamp, c(0x34c759));
}

fn open(a: &mut Art, look: Look, size: u32) {
    // Where the case is, how round, where its lid begins, and how large both are in it.
    let (x, y, w, h, r, lid, n) = match look {
        Look::Classic => (24.0, 34.0, 52.0, 60.0, 21.0, 52.0, 45.0),
        Look::Pro => (11.0, 35.0, 78.0, 56.0, 26.0, 55.0, 51.0),
        _ => (11.0, 35.0, 78.0, 56.0, 26.0, 55.0, 56.0),
    };
    // The lid leans back, and its inside can be seen.
    let up = a.round(x + 1.0, 6.0, w - 2.0, lid - 2.0, r * 0.9);
    let back = up.and(&a.round(0.0, 0.0, 100.0, lid + 1.0, 0.0));
    a.shadow(&back, 1.0, 1.6, c(0x101828).alpha(0.18));
    a.fill(&back, down(6.0, c(0xf0f2f5), lid, c(0xbfc5d0)));
    a.inner(&back, 0.0, 3.0, 3.0, c(0x8790a2).alpha(0.45));
    a.inner(&back, 0.0, 0.0, 0.5, c(0x7d8698).alpha(0.5));
    // Both stand in it with their heads out.
    let one = draw(look, View::Left, (size as f32 * n / 100.0) as u32);
    let (left, top) = (x + 3.5 - n * 0.19, lid - n * 0.44);
    a.picture(&one, left, top, n);
    a.picture(&flipped(&one), 100.0 - left - n, top, n);
    let m = a.round(x, y, w, h, r).and(&a.round(0.0, lid, 100.0, 100.0, 0.0));
    a.shadow(&m, 1.6, 2.0, c(0x101828).alpha(0.22));
    glossy(a, &m, (x, lid), (x + w * 0.8, y + h));
    let edge = a.round(x - 1.0, lid, w + 2.0, 1.6, 0.0).and(&m);
    a.fill(&edge, c(WHITE));
    let lamp = a.circle(50.0, lid + 11.0, 1.35);
    a.fill(&lamp, c(0x34c759));
}

/// Those that go over the ears.
fn headphones(a: &mut Art) {
    let band = a.stroke("M19 52C17 24 32 9 50 9C68 9 83 24 81 52", 5.2);
    a.shadow(&band, 1.0, 1.4, c(0x101828).alpha(0.2));
    a.fill(&band, Paint::Linear((20.0, 10.0), (80.0, 50.0), vec![(0.0, c(0xeceef2)), (1.0, c(0xa9b0bd))]));
    a.inner(&band, 0.0, 0.0, 0.5, c(0x6f7888).alpha(0.6));
    let pad = a.stroke("M27.500 27C32.500 18 40.500 13.800 50 13.800C59.500 13.800 67.500 18 72.500 27", 5.6);
    a.fill(&pad, down(13.0, c(0x8b93a2), 28.0, c(0x666e7d)));
    for (x, turn) in [(8.0, 1.0f32), (70.0, -1.0)] {
        // The cushion is on the inside.
        let soft = a.round(if turn > 0.0 { x + 14.0 } else { x - 6.0 }, 47.0, 14.0, 42.0, 7.0);
        a.fill(&soft, down(47.0, c(0x6b7382), 89.0, c(0x4b515d)));
        a.inner(&soft, 0.0, 0.0, 0.8, c(0x22262e).alpha(0.6));
        let cup = a.round(x, 43.0, 22.0, 50.0, 10.5);
        a.shadow(&cup, 1.4, 1.8, c(0x101828).alpha(0.25));
        a.fill(&cup, Paint::Linear((x, 43.0), (x + 22.0, 92.0), vec![(0.0, c(0xf1f3f6)), (0.5, c(0xd5dae2)), (1.0, c(0xaeb5c2))]));
        a.inner(&cup, -1.8, -2.0, 2.0, c(SHADE).alpha(0.9));
        a.inner(&cup, 0.0, 0.0, 0.5, c(0x6f7888).alpha(0.55));
        a.inner(&cup, 1.2, 1.2, 1.0, c(WHITE).alpha(0.7));
    }
    let crown = a.round(73.0, 38.5, 7.0, 5.5, 1.4);
    a.fill(&crown, down(38.0, c(0xdfe3ea), 44.0, c(0x9aa2b0)));
    a.inner(&crown, 0.0, 0.0, 0.4, c(0x5f6775).alpha(0.7));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_fills_its_frame_and_no_more() {
        for look in [Look::Classic, Look::Short, Look::Pro, Look::Max] {
            for v in View::ALL {
                let p = draw(look, v, 96);
                let seen = |x: u32, y: u32| p.at(x, y)[3] > 24;
                let any = (0..96 * 96).filter(|i| seen(i % 96, i / 96)).count();
                assert!(any > 900, "{look:?} {v:?}: {any}");
                let edge = (0..96).filter(|i| seen(*i, 0) || seen(*i, 95) || seen(0, *i) || seen(95, *i)).count();
                assert_eq!(edge, 0, "{look:?} {v:?}");
            }
        }
    }
}
