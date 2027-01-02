//! How a conversation on the control channel goes: a greeting, a request to be kept posted, and then everything
//! that they have to be told each time because they forget it.

use super::aap::{self, set, Said};
use super::state::{Own, Pair};

/// They answer the greeting within this time, or there is something wrong with the channel.
const ANSWER: f64 = 10.0;
/// And they speak of their settings within this, which can take half a minute.
const SETTINGS: f64 = 60.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Say(Vec<u8>),
    /// This leads nowhere. Close it, and begin again.
    Close(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Ask,
    Orders,
    Keys,
    Say(Vec<u8>),
    GiveUp(&'static str),
}

pub struct Care {
    due: Vec<(f64, Step)>,
    answered: bool,
    /// They have been asked to keep us posted. From here on they do what they are told.
    pub ready: bool,
    round: u8,
}

impl Care {
    /// The channel has just been opened.
    pub fn new(t: f64) -> Care {
        let due = vec![(t, Step::Say(aap::HELLO.to_vec())), (t + ANSWER, Step::GiveUp("no answer to the greeting"))];
        Care { due, answered: false, ready: false, round: 0 }
    }

    /// Something has come, whatever it was.
    pub fn heard(&mut self, s: Option<&Said>, t: f64) {
        let stop = |s: &Step| matches!(s, Step::GiveUp(_));
        if !std::mem::replace(&mut self.answered, true) {
            self.due.retain(|d| !stop(&d.1));
            self.due.extend([(t + 0.1, Step::Ask), (t + SETTINGS, Step::GiveUp("nothing was said about settings"))]);
        }
        match s {
            Some(Said::Set(..)) if self.ready => self.due.retain(|d| !stop(&d.1)),
            Some(Said::Keys(_)) => self.due.retain(|d| d.1 != Step::Keys),
            _ => {}
        }
    }

    pub fn next(&self) -> Option<f64> {
        self.due.iter().map(|d| d.0).min_by(f64::total_cmp)
    }

    /// What is due by now.
    pub fn tick(&mut self, p: &Pair, own: &Own, t: f64) -> Vec<Act> {
        let mut out = vec![];
        loop {
            let first = self.due.iter().enumerate().filter(|d| d.1 .0 <= t).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).map(|d| d.0);
            let Some((_, step)) = first.map(|i| self.due.remove(i)) else { return out };
            match step {
                Step::Ask => {
                    out.extend([Act::Say(aap::ABLE.to_vec()), Act::Say(aap::keep_posted(own.worn))]);
                    self.ready = true;
                    // They speak of everything first, so that what follows is not taken back by it.
                    self.due.push((t + 1.0, Step::Orders));
                }
                Step::Orders => {
                    out.extend(own.orders(p.can()).into_iter().map(|(n, v)| Act::Say(aap::set(n, v))));
                    out.push(Act::Say(aap::KEYS.to_vec()));
                    self.due.push((t + 3.0, Step::Keys));
                    if own.heart && p.able(super::can::HEART) {
                        self.heart(true, t);
                    }
                }
                Step::Keys => out.push(Act::Say(aap::KEYS.to_vec())),
                Step::Say(p) => out.push(Act::Say(p)),
                Step::GiveUp(why) => {
                    self.due.clear();
                    out.push(Act::Close(why));
                }
            }
        }
    }

    /// Have the heart rate measured, or stop that. It takes several packets, with pauses in between.
    pub fn heart(&mut self, on: bool, t: f64) {
        self.due.retain(|d| !matches!(d.1, Step::Say(_)));
        let mut at = t;
        for (p, pause) in aap::heart(on, self.round) {
            self.due.push((at, Step::Say(p)));
            at += pause;
        }
        self.round = self.round.wrapping_add(2) & 0x7F;
    }
}

/// The next of the modes that holding goes through, after this one.
pub fn after(mode: Option<aap::Mode>, round: u8) -> aap::Mode {
    use aap::Mode::*;
    // The way Apple's own devices go through them.
    const WAY: [aap::Mode; 4] = [Off, Cancel, Adaptive, Transparent];
    let at = mode.and_then(|m| WAY.iter().position(|w| *w == m)).unwrap_or(0);
    (1..=4).map(|i| WAY[(at + i) % 4]).find(|m| round & m.bit() != 0).unwrap_or(Cancel)
}

/// Whether a setting has to be kept here, because they do not keep it themselves.
pub fn kept(which: u8) -> bool {
    matches!(which, set::ALLOW_OFF | set::ROUND | set::WORN | set::JOIN | set::MICROPHONE | set::PRESSES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aap::Mode;

    fn said(v: &[Act]) -> Vec<(u8, u8)> {
        v.iter()
            .map(|a| match a {
                Act::Say(p) => (p[4], p.get(6).copied().unwrap_or(0)),
                Act::Close(_) => (0xFF, 0),
            })
            .collect()
    }

    #[test]
    fn a_conversation() {
        let (p, own) = (Pair::new(1, "", 0x2024), Own::default());
        let mut c = Care::new(0.0);
        assert_eq!(c.tick(&p, &own, 0.0), [Act::Say(aap::HELLO.to_vec())]);
        assert_eq!(c.tick(&p, &own, 9.0), []);
        c.heard(None, 9.5);
        assert!(!c.ready);
        assert_eq!(said(&c.tick(&p, &own, 9.6)), [(0x4D, 0xFF), (0x0F, 0xFF)]);
        assert!(c.ready);
        c.heard(Some(&Said::Set(set::MODE, [2, 0])), 9.7);
        assert_eq!(c.next(), Some(10.6));
        let v = said(&c.tick(&p, &own, 10.6));
        assert_eq!(v.first(), Some(&(9, set::ALLOW_OFF)));
        assert_eq!(v.last(), Some(&(0x30, 5)));
        assert_eq!(said(&c.tick(&p, &own, 13.7)), [(0x30, 5)], "the keys are asked for twice at most");
        c.heard(Some(&Said::Keys(None)), 13.8);
        assert_eq!(c.next(), None);
    }

    #[test]
    fn silence_is_not_waited_for_forever() {
        let (p, own) = (Pair::new(1, "", 0x2024), Own::default());
        let mut c = Care::new(0.0);
        c.tick(&p, &own, 0.0);
        assert_eq!(said(&c.tick(&p, &own, 10.0)), [(0xFF, 0)]);
        assert_eq!(c.next(), None);
        // An answer, but never a word about settings.
        let mut c = Care::new(0.0);
        c.tick(&p, &own, 0.0);
        c.heard(None, 1.0);
        c.tick(&p, &own, 1.1);
        c.tick(&p, &own, 2.2);
        c.heard(Some(&Said::Keys(None)), 2.3);
        assert_eq!(said(&c.tick(&p, &own, 61.0)), [(0xFF, 0)]);
    }

    #[test]
    fn hearts_are_measured_in_steps() {
        let (p, own) = (Pair::new(1, "", 0x2027), Own { heart: true, ..Default::default() });
        let mut c = Care::new(0.0);
        c.tick(&p, &own, 0.0);
        c.heard(None, 0.0);
        c.tick(&p, &own, 0.1);
        let mut n = 0;
        let mut t = 1.2;
        while t < 2.5 {
            n += c.tick(&p, &own, t).iter().filter(|a| matches!(a, Act::Say(p) if p[4] != 9 && p[4] != 0x30)).count();
            t += 0.01;
        }
        assert_eq!(n, 6, "all but the one that is an ordinary setting");
        c.heart(false, t);
        assert_eq!(said(&c.tick(&p, &own, t + 1.0)).iter().filter(|s| s.0 == 0x17).count(), 2);
    }

    #[test]
    fn holding_goes_around() {
        let both = Mode::Cancel.bit() | Mode::Transparent.bit();
        assert_eq!(after(Some(Mode::Cancel), both), Mode::Transparent);
        assert_eq!(after(Some(Mode::Transparent), both), Mode::Cancel);
        assert_eq!(after(Some(Mode::Adaptive), both), Mode::Transparent);
        assert_eq!(after(None, both), Mode::Cancel);
        assert_eq!(after(Some(Mode::Transparent), 15), Mode::Off);
    }
}
