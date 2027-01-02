//! Who is around: which pair a broadcast comes from, when its case is opened and closed, and when somebody wears
//! it without being connected to anything.

use super::beacon::{self, Beacon, Keys};
use super::{by_id, can};
use std::collections::HashMap;

/// After this long without a word they are gone.
const GONE: f64 = 45.0;
/// For how long a lid has to be closed for that to be believed. While they are taken out, they say both in turn.
const CLOSED: f64 = 1.0;
/// One that changes its address falls silent under the old one. Another one counts after this time.
const ANOTHER: f64 = 5.0;
/// Without keys, a pair that is not connected has to be as close as this to be taken for ours.
const CLOSE: f32 = -62.0;
/// For how long somebody has to wear them without being connected, until that is no transition any more.
const ALONE: f64 = 3.0;

/// A pair of ours, which may have sent something.
pub struct Mine<'a> {
    pub address: u64,
    /// The number of its model, or 0.
    pub id: u16,
    pub keys: Option<&'a Keys>,
    pub up: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Opened,
    Closed,
}

#[derive(Debug, PartialEq)]
pub struct Found {
    pub pair: u64,
    pub beacon: Beacon,
    pub case: Option<Case>,
    /// Somebody wears them, and they are connected to nobody. This is only said once.
    pub alone: bool,
}

#[derive(Default)]
struct Near {
    from: u64,
    strength: f32,
    last: f64,
    open: bool,
    /// At least one is in the case, and the same was said once without being believed.
    inside: bool,
    once: bool,
    closed: Option<f64>,
    alone: Option<f64>,
    told: bool,
}

#[derive(Default)]
pub struct Around(HashMap<u64, Near>);

impl Around {
    /// A broadcast, from an address that changes now and then.
    pub fn hear(&mut self, from: u64, strength: i16, data: &[u8], mine: &[Mine], t: f64) -> Option<Found> {
        let sure = mine.iter().find(|m| m.keys.is_some_and(|k| beacon::is_from(&k.own, from)));
        let m = sure.or_else(|| self.guess(from, strength as f32, data, mine, t))?;
        let b = beacon::read(data, m.keys)?;
        let fresh = self.0.get(&m.address).is_none_or(|n| t - n.last > GONE);
        let n = self.0.entry(m.address).or_default();
        if fresh {
            *n = Near::default();
        }
        let smooth = if n.from == from { n.strength + (strength as f32 - n.strength) * 0.3 } else { strength as f32 };
        (n.from, n.strength, n.last) = (from, smooth, t);
        let case = if b.model.is_some_and(|m| m.can & can::BUDS == 0) {
            // These have none. Being heard at all is as much as opening one.
            fresh.then_some(Case::Opened)
        } else {
            n.look(&b, fresh, t)
        };
        let worn = b.worn[0] || b.worn[1];
        if worn && b.free && !m.up {
            n.alone = n.alone.or(Some(t));
        } else {
            n.alone = None;
            n.told &= worn;
        }
        let alone = !n.told && n.alone.is_some_and(|a| t - a >= ALONE);
        n.told |= alone;
        Some(Found { pair: m.address, beacon: b, case, alone })
    }

    /// Without keys, it is the one of the right model that is heard best.
    fn guess<'a>(&self, from: u64, strength: f32, data: &[u8], mine: &'a [Mine<'a>], t: f64) -> Option<&'a Mine<'a>> {
        let id = u16::from_le_bytes([*data.get(3)?, *data.get(4)?]);
        let same = |m: &&Mine| m.keys.is_none() && (m.id == id || m.id == 0 || by_id(id).is_some() && by_id(m.id) == by_id(id));
        let m = mine.iter().filter(same).max_by_key(|m| (m.up, m.id == id))?;
        let fits = match self.0.get(&m.address) {
            Some(n) if n.from == from => true,
            Some(n) if t - n.last < ANOTHER => strength > n.strength + 12.0,
            _ => m.up || strength >= CLOSE,
        };
        fits.then_some(m)
    }

    pub fn is_here(&self, pair: u64) -> bool {
        self.0.contains_key(&pair)
    }

    pub fn next(&self) -> Option<f64> {
        self.0.values().map(|n| n.last + GONE).min_by(f64::total_cmp)
    }

    /// Those that are gone by now.
    pub fn tick(&mut self, t: f64) -> Vec<u64> {
        let gone: Vec<u64> = self.0.iter().filter(|n| t >= n.1.last + GONE).map(|n| *n.0).collect();
        gone.iter().for_each(|a| drop(self.0.remove(a)));
        gone
    }
}

impl Near {
    /// The case can only be told from those in it. One outside goes on saying what it knew last.
    fn look(&mut self, b: &Beacon, fresh: bool, t: f64) -> Option<Case> {
        let said = b.inside.0;
        // One that has just been taken out can say once more that it is in there.
        self.inside = said && (self.inside || self.once || fresh);
        self.once = said;
        if !self.inside {
            return None;
        }
        if b.lid {
            self.closed = None;
            return (!std::mem::replace(&mut self.open, true)).then_some(Case::Opened);
        }
        let since = *self.closed.get_or_insert(t);
        let sure = b.inside.1 || t - since >= CLOSED;
        (sure && std::mem::take(&mut self.open)).then_some(Case::Closed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::beacon::tests::{sent, KEYS};
    use super::*;

    const PAIR: u64 = 0xA0B1_C2D3_E4F5;
    /// One that the key of the tests made, and one that it did not.
    const OURS: u64 = 0x4000_0365_e8b8;
    const OTHER: u64 = 0x4000_0365_e8b9;

    fn known(up: bool) -> [Mine<'static>; 1] {
        [Mine { address: PAIR, id: 0x2024, keys: Some(&KEYS), up }]
    }

    fn guessed(up: bool) -> [Mine<'static>; 1] {
        [Mine { address: PAIR, id: 0x2024, keys: None, up }]
    }

    /// Both in the case, one of them, and none, with the lid open or not.
    fn says(status: u8, open: bool) -> Vec<u8> {
        sent(0x2024, status, 0x98, 0x06, if open { 0x31 } else { 0x39 }, [83, 91, 64])
    }

    #[test]
    fn opening_and_closing_the_case() {
        let mut a = Around::default();
        let mut step = |status, open, t| a.hear(OURS, -50, &says(status, open), &known(false), t).unwrap().case;
        assert_eq!(step(0x65, true, 0.0), Some(Case::Opened));
        assert_eq!(step(0x65, true, 0.3), None);
        // The left one is taken out. For a moment they contradict each other.
        assert_eq!(step(0x31, false, 1.0), None);
        assert_eq!(step(0x31, true, 1.2), None);
        assert_eq!(step(0x31, false, 1.4), None);
        assert_eq!(step(0x31, false, 2.5), Some(Case::Closed), "closed for a while");
        assert_eq!(step(0x31, true, 3.0), Some(Case::Opened));
        assert_eq!(step(0x65, false, 4.0), Some(Case::Closed), "with both in it there is no doubt");
        // Both are out, and go on speaking of the lid.
        assert_eq!(step(0x21, true, 5.0), None);
        assert_eq!(step(0x31, true, 6.0), None, "said only once");
        assert_eq!(step(0x21, true, 6.1), None);
        assert_eq!(step(0x31, true, 7.0), None);
        assert_eq!(step(0x31, true, 7.1), Some(Case::Opened));
    }

    #[test]
    fn those_who_fall_silent_are_gone() {
        let mut a = Around::default();
        a.hear(OURS, -50, &says(0x65, true), &known(false), 0.0);
        assert_eq!(a.next(), Some(GONE));
        assert!(a.tick(40.0).is_empty());
        assert_eq!(a.tick(45.0), [PAIR]);
        assert_eq!(a.next(), None);
        let f = a.hear(OURS, -50, &says(0x65, true), &known(false), 50.0).unwrap();
        assert_eq!(f.case, Some(Case::Opened));
    }

    #[test]
    fn keys_tell_ours_from_others() {
        let mut a = Around::default();
        assert!(a.hear(OTHER, -30, &says(0x65, true), &known(false), 0.0).is_none(), "however close");
        assert!(a.hear(OURS, -90, &says(0x65, true), &known(false), 0.0).unwrap().beacon.exact);
    }

    #[test]
    fn without_keys_the_nearest_counts() {
        let mut a = Around::default();
        assert!(a.hear(OTHER, -75, &says(0x65, true), &guessed(false), 0.0).is_none(), "too far away");
        assert!(a.hear(OURS, -50, &says(0x65, true), &guessed(false), 0.1).is_some());
        assert!(a.hear(OTHER, -48, &says(0x65, true), &guessed(false), 0.2).is_none(), "a second pair beside it");
        assert!(a.hear(OTHER, -30, &says(0x65, true), &guessed(false), 0.3).is_some(), "much closer");
        assert!(a.hear(OURS, -50, &says(0x65, true), &guessed(false), 6.0).is_some(), "the other one is silent");
        // Connected ones do not have to be close.
        let mut a = Around::default();
        assert!(a.hear(OTHER, -75, &says(0x21, true), &guessed(true), 0.0).is_some());
        // Another model is somebody else's.
        let other = sent(0x200F, 0x65, 0x98, 0x06, 0x31, [83, 91, 64]);
        assert!(Around::default().hear(OURS, -40, &other, &guessed(true), 0.0).is_none());
        // The two kinds of this model are the same to Windows' records or not, which does not matter.
        let usb = sent(0x2014, 0x65, 0x98, 0x06, 0x31, [83, 91, 64]);
        assert!(Around::default().hear(OURS, -40, &usb, &guessed(true), 0.0).is_some());
    }

    #[test]
    fn worn_and_connected_to_nobody() {
        let free = |status| {
            let mut d = says(status, true);
            d[10] = 0;
            d
        };
        let mut a = Around::default();
        let mut step = |d: Vec<u8>, up, t| a.hear(OURS, -50, &d, &known(up), t).unwrap().alone;
        assert!(!step(free(0x2B), false, 0.0));
        assert!(!step(free(0x2B), false, 2.0));
        assert!(step(free(0x2B), false, 3.1));
        assert!(!step(free(0x2B), false, 4.0), "once is enough");
        assert!(!step(says(0x2B, true), false, 5.0), "a phone has taken them");
        assert!(!step(free(0x2B), false, 20.0));
        assert!(!step(free(0x2B), false, 30.0), "they are still worn, and it has been tried");
        assert!(!step(free(0x21), false, 31.0));
        assert!(!step(free(0x2B), false, 32.0));
        assert!(step(free(0x2B), false, 35.5), "put in again");
        assert!(!step(free(0x21), true, 36.0) && !step(free(0x2B), true, 50.0), "connected here already");
    }

    #[test]
    fn headphones_have_no_case_to_open() {
        let max = [Mine { address: PAIR, id: 0x201f, keys: Some(&KEYS), up: false }];
        let d = sent(0x201f, 0x23, 0xf7, 0x0f, 0x31, [0xff, 72, 0xff]);
        let mut a = Around::default();
        assert_eq!(a.hear(OURS, -50, &d, &max, 0.0).unwrap().case, Some(Case::Opened));
        assert_eq!(a.hear(OURS, -50, &d, &max, 1.0).unwrap().case, None);
        assert_eq!(a.hear(OURS, -50, &d, &max, 60.0).unwrap().case, Some(Case::Opened));
    }
}
