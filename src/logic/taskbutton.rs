//! What programs show on their taskbar button besides the icon: a badge and a progress bar.

use super::pixels::Pixels;
use std::collections::HashMap;

/// `ITaskbarList3` scales every progress value to this before sending it.
const FULL: f32 = 65534.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    None,
    /// Working, with no idea how long it will take.
    Busy,
    Normal,
    Failed,
    Paused,
}

impl State {
    /// From the `TBPF_*` flags.
    pub fn from_flags(f: u32) -> State {
        match f {
            1 => State::Busy,
            2 => State::Normal,
            4 => State::Failed,
            8 => State::Paused,
            _ => State::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Value(u32),
    State(State),
    Badge(Option<Pixels>),
    /// The program asked for its window to be on the taskbar, or not to be.
    Listed(bool),
}

#[derive(Default)]
struct Button {
    state: State,
    value: f32,
    badge: Option<Pixels>,
    stamp: u32,
}

/// Every window that has said something about its button.
#[derive(Default)]
pub struct Buttons {
    map: HashMap<isize, Button>,
}

impl Buttons {
    /// Take in a message. Returns true if the picture is any different for it; programs can send
    /// progress many times a second, so steps too small to see do not count.
    pub fn apply(&mut self, h: isize, c: Change) -> bool {
        let b = self.map.entry(h).or_default();
        let look = |b: &Button| (b.state, (b.value * 100.0) as u32, b.stamp);
        let before = look(b);
        match c {
            Change::Value(v) => {
                b.value = (v as f32 / FULL).clamp(0.0, 1.0);
                // As on the taskbar, a value implies progress is being made unless an error or a pause was declared.
                if matches!(b.state, State::None | State::Busy) {
                    b.state = State::Normal;
                }
            }
            Change::State(s) => {
                b.state = s;
                if matches!(s, State::None | State::Busy) {
                    b.value = 0.0;
                }
            }
            Change::Badge(p) => {
                if p != b.badge {
                    b.badge = p;
                    b.stamp += 1;
                }
            }
            Change::Listed(_) => {}
        }
        look(b) != before
    }

    /// The progress to show for an app with these windows: trouble first, then whichever is furthest behind.
    pub fn progress(&self, wins: &[isize]) -> Option<(State, f32)> {
        let rank = |s: State| match s {
            State::Failed => 0,
            State::Paused => 1,
            State::Normal => 2,
            State::Busy => 3,
            State::None => 4,
        };
        wins.iter()
            .filter_map(|h| self.map.get(h))
            .filter(|b| b.state != State::None)
            .min_by(|a, b| (rank(a.state), a.value).partial_cmp(&(rank(b.state), b.value)).unwrap())
            .map(|b| (b.state, b.value))
    }

    /// The window whose badge stands for an app with these windows, with its picture and version.
    pub fn badge(&self, wins: &[isize]) -> Option<(isize, u32, &Pixels)> {
        wins.iter().find_map(|h| self.map.get(h).and_then(|b| b.badge.as_ref().map(|p| (*h, b.stamp, p))))
    }

    pub fn retain(&mut self, alive: impl Fn(isize) -> bool) {
        self.map.retain(|h, _| alive(*h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_implies_progress() {
        let mut b = Buttons::default();
        assert!(b.apply(1, Change::Value(32767)));
        let (s, v) = b.progress(&[1]).unwrap();
        assert_eq!(s, State::Normal);
        assert!((v - 0.5).abs() < 0.001);
    }

    #[test]
    fn values_do_not_clear_an_error() {
        let mut b = Buttons::default();
        b.apply(1, Change::State(State::Failed));
        b.apply(1, Change::Value(65534));
        assert_eq!(b.progress(&[1]), Some((State::Failed, 1.0)));
        assert!(b.apply(1, Change::State(State::None)));
        assert_eq!(b.progress(&[1]), None);
    }

    #[test]
    fn invisible_steps_are_not_worth_drawing() {
        let mut b = Buttons::default();
        b.apply(1, Change::Value(30000));
        assert!(!b.apply(1, Change::Value(30001)));
        assert!(b.apply(1, Change::Value(31000)));
    }

    #[test]
    fn an_app_shows_its_most_pressing_window() {
        let mut b = Buttons::default();
        b.apply(1, Change::Value(60000));
        b.apply(2, Change::Value(10000));
        assert!(b.progress(&[1, 2]).unwrap().1 < 0.2);
        b.apply(3, Change::State(State::Paused));
        assert_eq!(b.progress(&[1, 2, 3]).unwrap().0, State::Paused);
        assert_eq!(b.progress(&[9]), None);
    }

    #[test]
    fn badges_come_and_go() {
        let mut b = Buttons::default();
        let p = Pixels::new(16, 16);
        assert!(b.apply(5, Change::Badge(Some(p.clone()))));
        assert!(!b.apply(5, Change::Badge(Some(p))));
        assert_eq!(b.badge(&[4, 5]).unwrap().0, 5);
        assert!(b.apply(5, Change::Badge(None)));
        assert!(b.badge(&[5]).is_none());
        b.retain(|_| false);
        assert!(b.map.is_empty());
    }
}
