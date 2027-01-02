//! Music stops when one of them is taken out, and goes on when it is put back.

/// How long both can be out for the music to go on by itself.
const PATIENCE: f64 = 15.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Pause whatever plays, and remember what that was.
    Pause,
    /// Have what was paused go on, unless something else plays by now.
    Resume,
    /// It is not for us any more to have it go on.
    Forget,
}

#[derive(Default)]
pub struct Wear {
    /// How many were in ears last. None until that is known, so that the first news has no consequences.
    worn: Option<u8>,
    paused: bool,
    until: Option<f64>,
}

impl Wear {
    /// This many are in ears now.
    pub fn now(&mut self, worn: u8, t: f64) -> Option<Do> {
        let before = self.worn.replace(worn)?;
        if worn > before {
            self.until = None;
            return std::mem::take(&mut self.paused).then_some(Do::Resume);
        }
        if worn < before {
            self.until = (worn == 0).then_some(t + PATIENCE);
            return Some(Do::Pause);
        }
        None
    }

    /// Whether there was anything to pause.
    pub fn did_pause(&mut self, any: bool) {
        self.paused |= any;
    }

    pub fn next(&self) -> Option<f64> {
        self.until.filter(|_| self.paused)
    }

    pub fn tick(&mut self, t: f64) -> Option<Do> {
        if self.until.is_none_or(|u| t < u) {
            return None;
        }
        self.until = None;
        std::mem::take(&mut self.paused).then_some(Do::Forget)
    }

    /// They are gone, or nobody wants this any more.
    pub fn stop(&mut self) -> Option<Do> {
        let paused = self.paused;
        *self = Wear::default();
        paused.then_some(Do::Forget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(w: &mut Wear, worn: u8, t: f64) -> Option<Do> {
        let d = w.now(worn, t);
        if d == Some(Do::Pause) {
            w.did_pause(true);
        }
        d
    }

    #[test]
    fn taking_one_out_and_putting_it_back() {
        let mut w = Wear::default();
        assert_eq!(step(&mut w, 2, 0.0), None, "they were in already");
        assert_eq!(step(&mut w, 1, 1.0), Some(Do::Pause));
        assert_eq!(w.next(), None, "one is still in, so there is no hurry");
        assert_eq!(step(&mut w, 2, 100.0), Some(Do::Resume));
        assert_eq!(step(&mut w, 2, 101.0), None);
    }

    #[test]
    fn with_both_out_it_is_soon_over() {
        let mut w = Wear::default();
        step(&mut w, 2, 0.0);
        step(&mut w, 1, 1.0);
        step(&mut w, 0, 2.0);
        assert_eq!(w.next(), Some(17.0));
        assert_eq!(w.tick(16.0), None);
        assert_eq!(w.tick(17.0), Some(Do::Forget));
        assert_eq!(step(&mut w, 2, 20.0), None);
        // Back in time.
        step(&mut w, 0, 30.0);
        assert_eq!(step(&mut w, 1, 40.0), Some(Do::Resume));
        assert_eq!(w.tick(50.0), None);
    }

    #[test]
    fn what_did_not_play_does_not_start() {
        let mut w = Wear::default();
        w.now(2, 0.0);
        assert_eq!(w.now(0, 1.0), Some(Do::Pause));
        w.did_pause(false);
        assert_eq!(w.next(), None);
        assert_eq!(w.now(2, 2.0), None);
        // Nor does it once they have been away.
        w.now(0, 3.0);
        w.did_pause(true);
        assert_eq!(w.stop(), Some(Do::Forget));
        assert_eq!(w.now(2, 4.0), None);
        assert_eq!(w.stop(), None);
    }
}
