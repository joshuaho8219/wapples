//! Keeping up with something that may never stop changing, without being kept busy by it.

/// How long to wait for the changes that come along with the first.
const SOON: f64 = 0.15;
/// The share of the time that reading may take up in the long run.
const SHARE: f64 = 0.03;
/// Seconds of reading allowed right away after a quiet spell.
const SAVED: f64 = 1.0;
/// What it costs to make use of what was read.
const EXTRA: f64 = 0.01;
/// However long reading takes, never leave what is on show out of date for longer than this.
const LONGEST: f64 = 3.0;
/// When to stop waiting for an answer.
const PATIENCE: f64 = 10.0;

/// Decides when to read something again: at once after a change that comes alone, and now and then
/// while there is no end to them. All times are in seconds.
pub struct Pace {
    stale: bool,
    changed: f64,
    asked: f64,
    /// Seconds of reading that may still be done, as of `settled`. If negative, it has to wait.
    credit: f64,
    settled: f64,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { stale: false, changed: 0.0, asked: 0.0, credit: SAVED, settled: 0.0 }
    }
}

impl Pace {
    pub fn changed(&mut self, now: f64) {
        if !self.stale {
            (self.stale, self.changed) = (true, now);
        }
    }

    /// It is being read, as it is now.
    pub fn asked(&mut self, now: f64) {
        (self.stale, self.asked) = (false, now);
    }

    pub fn answered(&mut self, now: f64) {
        let earned = (self.credit + (now - self.settled) * SHARE).min(SAVED);
        self.credit = (earned - (now - self.asked) - EXTRA).max(-LONGEST * SHARE);
        self.settled = now;
    }

    /// How long to wait before reading it again, if it has changed since the last time. Reading it while
    /// the last answer is still to come would only put that off.
    pub fn due(&self, now: f64, reading: bool) -> Option<f64> {
        let at = if reading { self.asked + PATIENCE } else { (self.changed + SOON).max(self.settled - self.credit.min(0.0) / SHARE) };
        self.stale.then(|| (at - now).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Change something every `gap` seconds for a minute, where reading it takes `took`. Returns how often
    /// it was read, the longest that a change went unseen, and whether it was up to date in the end.
    fn run(gap: f64, took: f64) -> (usize, f64, bool) {
        let (mut p, mut t, mut reads, mut worst, mut reading) = (Pace::default(), 0.0, 0, 0f64, None::<f64>);
        let (mut next, mut unseen) = (0.0, None::<f64>);
        while t < 80.0 {
            if t >= next && t < 60.0 {
                next += gap;
                p.changed(t);
                unseen = unseen.or(Some(t));
            }
            if reading.is_some_and(|r| t >= r) {
                reading = None;
                p.answered(t);
            }
            if reading.is_none() && p.due(t, false) == Some(0.0) {
                worst = worst.max(t - unseen.take().unwrap());
                p.asked(t);
                reads += 1;
                reading = Some(t + took);
            }
            t += 0.001;
        }
        (reads, worst, unseen.is_none())
    }

    #[test]
    fn a_change_that_comes_alone_shows_at_once() {
        let (reads, worst, done) = run(4.0, 0.05);
        assert_eq!((reads, done), (15, true));
        assert!(worst < 0.16, "{worst}");
    }

    #[test]
    fn a_stream_of_changes_takes_a_small_share() {
        for took in [0.002, 0.02, 0.08] {
            let (reads, worst, done) = run(0.02, took);
            assert!(reads as f64 * (took + EXTRA) < 60.0 * SHARE + SAVED + 0.2, "{took}: {reads}");
            assert!(reads > 15 && worst < LONGEST + took + 0.01 && done, "{took}: {reads}, {worst}");
        }
    }

    #[test]
    fn slow_folders_are_still_read_to_the_end() {
        let (reads, worst, done) = run(0.05, 0.6);
        assert!(reads >= 15 && worst < LONGEST + 0.61 && done, "{reads}, {worst}");
    }

    #[test]
    fn a_lost_answer_is_not_waited_for_forever() {
        let mut p = Pace::default();
        p.asked(1.0);
        p.changed(2.0);
        assert_eq!(p.due(3.0, true), Some(8.0));
        assert_eq!(p.due(12.0, true), Some(0.0));
    }
}
