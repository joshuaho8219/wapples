//! Nodding for yes, and shaking the head for no, as AirPods tell how it is held.

use std::collections::VecDeque;

/// How far the head has to turn back each time, in degrees, and how often within this time.
const FAR: f32 = 6.0;
const TURNS: usize = 3;
const WHILE: f64 = 1.8;

/// One of the ways in which a head can move: to the side, or up and down.
#[derive(Default)]
struct Way {
    /// As far as it has come since it turned last.
    edge: f32,
    rising: bool,
    turns: VecDeque<f64>,
}

impl Way {
    fn held(&mut self, v: f32, t: f64) {
        let on = if self.rising { v - self.edge } else { self.edge - v };
        if on >= 0.0 {
            self.edge = v;
        } else if on <= -FAR {
            (self.edge, self.rising) = (v, !self.rising);
            self.turns.push_back(t);
        }
        while self.turns.front().is_some_and(|f| t - f > WHILE) {
            self.turns.pop_front();
        }
    }
}

#[derive(Default)]
pub struct Nod {
    ways: Option<[Way; 2]>,
}

impl Nod {
    /// The head is held like this now: to the side, and up. Returns yes or no once that is clear.
    pub fn held(&mut self, head: [f32; 2], t: f64) -> Option<bool> {
        let begin = || head.map(|v| Way { edge: v, ..Default::default() });
        let ways = self.ways.get_or_insert_with(begin);
        ways.iter_mut().zip(head).for_each(|(w, v)| w.held(v, t));
        let [side, up] = [ways[0].turns.len(), ways[1].turns.len()];
        // Nobody nods without moving a little to the side as well.
        let said = match () {
            _ if up >= TURNS && side < up - 1 => true,
            _ if side >= TURNS && up < side - 1 => false,
            _ => return None,
        };
        self.ways = None;
        Some(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A head that swings by so many degrees for a while, with some of it in the other way, and begins at an angle.
    fn swing(yaw: f32, pitch: f32, hz: f32, seconds: f32) -> Option<(bool, f32)> {
        let mut n = Nod::default();
        (0..(seconds * 25.0) as i32).find_map(|i| {
            let t = i as f32 / 25.0;
            let s = (t * hz * std::f32::consts::TAU).sin();
            n.held([30.0 + yaw * s, -12.0 + pitch * s], t as f64).map(|y| (y, t))
        })
    }

    #[test]
    fn yes_and_no() {
        let (yes, t) = swing(1.5, 9.0, 2.0, 3.0).expect("a nod");
        assert!(yes && t < 1.5, "{t}");
        let (yes, t) = swing(14.0, 2.0, 1.5, 3.0).expect("a shake");
        assert!(!yes && t < 1.8, "{t}");
    }

    #[test]
    fn a_head_that_just_moves_says_nothing() {
        assert_eq!(swing(1.0, 2.0, 2.0, 5.0), None, "music");
        assert_eq!(swing(40.0, 10.0, 0.2, 10.0), None, "looking around");
        assert_eq!(swing(12.0, 12.0, 2.0, 5.0), None, "neither one nor the other");
        // Looking down once, and up again.
        let mut n = Nod::default();
        let all = [0.0, -10.0, -25.0, -25.0, -25.0, -10.0, 0.0, 2.0];
        assert!(all.iter().enumerate().all(|(i, v)| n.held([0.0, *v], i as f64 * 0.1).is_none()));
    }

    #[test]
    fn it_begins_anew_each_time() {
        let mut n = Nod::default();
        let mut said = 0;
        for i in 0..250 {
            let t = i as f64 / 25.0;
            said += n.held([0.0, 10.0 * (t * 2.0 * std::f64::consts::TAU).sin() as f32], t).is_some() as i32;
        }
        assert!((6..=14).contains(&said), "{said}");
    }
}
