//! When AirPods have to be told to send their microphone, and to stop it. They do not always do it at once, and
//! they send nothing at all while it is quiet around them.

/// Sound follows within this time, or they did not listen.
const ANSWER: f64 = 1.0;
const TRIES: u32 = 5;
/// How long to wait before asking again once that has led nowhere, or after this long without any sound.
const LATER: f64 = 10.0;
const QUIET: f64 = 8.0;
/// Windows lets go of their microphone and takes it back within this time.
const SETTLE: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Start,
    Stop,
}

#[derive(Default)]
pub struct Listen {
    /// A program wants to hear it.
    wanted: bool,
    /// Windows uses it in its own way, which goes first.
    call: bool,
    on: bool,
    tries: u32,
    due: Option<f64>,
}

impl Listen {
    pub fn want(&mut self, on: bool, t: f64) -> Option<Do> {
        self.wanted = on;
        self.turn(t, 0.0)
    }

    pub fn call(&mut self, on: bool, t: f64) -> Option<Do> {
        let was = std::mem::replace(&mut self.call, on);
        self.turn(t, if was && !on { SETTLE } else { 0.0 })
    }

    fn turn(&mut self, t: f64, wait: f64) -> Option<Do> {
        let want = self.wanted && !self.call;
        if want && self.due.is_none() {
            self.tries = 0;
            self.due = Some(t + wait);
            return self.tick(t);
        }
        if !want {
            self.due = None;
            return std::mem::take(&mut self.on).then_some(Do::Stop);
        }
        None
    }

    /// Sound has come.
    pub fn heard(&mut self, t: f64) {
        if self.on {
            self.tries = 1;
            self.due = Some(t + QUIET);
        }
    }

    pub fn next(&self) -> Option<f64> {
        self.due
    }

    pub fn tick(&mut self, t: f64) -> Option<Do> {
        if self.due.is_none_or(|d| t < d) {
            return None;
        }
        self.on = true;
        self.tries += 1;
        self.due = Some(t + if self.tries < TRIES { ANSWER } else { LATER });
        Some(Do::Start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asked_until_they_do_it() {
        let mut l = Listen::default();
        assert_eq!(l.tick(0.0), None);
        assert_eq!(l.want(true, 1.0), Some(Do::Start));
        assert_eq!(l.want(true, 1.1), None, "said already");
        assert_eq!(l.tick(1.5), None);
        assert_eq!(l.tick(2.0), Some(Do::Start));
        l.heard(2.3);
        assert_eq!(l.next(), Some(10.3), "it may just be quiet");
        assert_eq!(l.tick(10.3), Some(Do::Start));
        assert_eq!(l.want(false, 11.0), Some(Do::Stop));
        assert_eq!((l.next(), l.want(false, 12.0)), (None, None));
        l.heard(12.0);
        assert_eq!(l.next(), None, "the last of it was still on its way");
    }

    #[test]
    fn after_a_few_tries_there_is_no_hurry() {
        let mut l = Listen::default();
        let mut n = l.want(true, 0.0).iter().count();
        while l.next().unwrap() < 30.0 {
            let t = l.next().unwrap();
            n += l.tick(t).iter().count();
        }
        assert_eq!(n, 7, "five in four seconds, and then every ten");
    }

    #[test]
    fn calls_go_first() {
        let mut l = Listen::default();
        l.want(true, 0.0);
        assert_eq!(l.call(true, 1.0), Some(Do::Stop));
        assert_eq!(l.want(false, 2.0), None);
        assert_eq!(l.want(true, 3.0), None);
        assert_eq!(l.call(false, 4.0), None, "Windows may take it again");
        assert_eq!(l.tick(6.9), None);
        assert_eq!(l.tick(7.0), Some(Do::Start));
        // One that nobody waited for.
        let mut l = Listen::default();
        assert_eq!((l.call(true, 0.0), l.call(false, 1.0), l.next()), (None, None, None));
    }
}
