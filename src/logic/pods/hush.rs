//! Conversation Awareness: the sound of the computer gets lower while somebody who wears them speaks, and then
//! comes back step by step.
//!
//! They say how far along that is: 1 and 2 are for somebody who begins to speak, higher numbers for the way back,
//! and 8 and more for the usual volume. That last one often never comes, so after a while it is taken as said.

/// How long to wait for the next step on the way back.
const QUIET: f64 = 2.0;
/// And how long while somebody speaks, in case that nothing is ever heard again.
const LONG: f64 = 15.0;
/// Windows rounds volumes, so what one has set can come back a little different.
const SAME: f32 = 0.006;

#[derive(Default)]
pub struct Hush {
    /// The volume before, and the one that was set last.
    held: Option<(f32, f32)>,
    due: Option<f64>,
}

impl Hush {
    /// They say this, and the volume is that. `share` is what should be left of the volume. Returns the volume to
    /// set, if it has to change.
    pub fn speaking(&mut self, step: u8, volume: f32, share: f32, t: f64) -> Option<f32> {
        if self.meddled(volume) {
            return None;
        }
        let before = match self.held {
            Some((b, _)) => b,
            // The way back leads nowhere if nobody has spoken.
            None if matches!(step, 1 | 2) => volume,
            None => return None,
        };
        if step == 0 || step > 7 {
            return self.stop(volume);
        }
        let low = before * share.clamp(0.0, 1.0);
        let back = step.saturating_sub(2) as f32 / 6.0;
        let to = low + (before - low) * back;
        self.held = Some((before, to));
        self.due = Some(t + if step > 2 { QUIET } else { LONG });
        ((to - volume).abs() > SAME).then_some(to)
    }

    /// Somebody else has changed the volume meanwhile. Then theirs counts, and this is over.
    fn meddled(&mut self, volume: f32) -> bool {
        let m = self.held.is_some_and(|(_, last)| (last - volume).abs() > SAME);
        if m {
            *self = Hush::default();
        }
        m
    }

    pub fn next(&self) -> Option<f64> {
        self.due
    }

    pub fn tick(&mut self, volume: f32, t: f64) -> Option<f32> {
        if self.due.is_none_or(|d| t < d) {
            return None;
        }
        self.stop(volume)
    }

    /// Put it back as it was.
    pub fn stop(&mut self, volume: f32) -> Option<f32> {
        if self.meddled(volume) {
            return None;
        }
        let (before, _) = std::mem::take(self).held?;
        ((before - volume).abs() > SAME).then_some(before)
    }

    pub fn busy(&self) -> bool {
        self.held.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Option<f32>, b: f32) -> bool {
        a.is_some_and(|a| (a - b).abs() < 0.001)
    }

    #[test]
    fn lower_and_back_again() {
        let mut h = Hush::default();
        assert!(near(h.speaking(1, 0.8, 0.4, 0.0), 0.32));
        assert_eq!(h.speaking(2, 0.32, 0.4, 0.5), None, "it is that low already");
        assert!(near(h.speaking(3, 0.32, 0.4, 3.0), 0.40));
        assert!(near(h.speaking(7, 0.40, 0.4, 3.5), 0.72));
        assert!(near(h.speaking(8, 0.72, 0.4, 4.0), 0.8));
        assert!(!h.busy() && h.next().is_none());
    }

    #[test]
    fn it_comes_back_when_nothing_more_is_said() {
        let mut h = Hush::default();
        h.speaking(1, 0.5, 0.4, 0.0);
        assert_eq!(h.next(), Some(15.0));
        h.speaking(3, 0.2, 0.4, 5.0);
        assert_eq!(h.tick(0.25, 6.9), None);
        assert!(near(h.tick(0.25, 7.0), 0.5));
        assert_eq!(h.tick(0.5, 99.0), None);
    }

    #[test]
    fn whoever_turns_it_up_meanwhile_is_right() {
        let mut h = Hush::default();
        h.speaking(1, 0.5, 0.4, 0.0);
        assert_eq!(h.speaking(3, 0.9, 0.4, 1.0), None);
        assert!(!h.busy());
        assert_eq!(h.stop(0.9), None);
        // The end of something that never began changes nothing.
        assert_eq!(h.speaking(5, 0.9, 0.4, 2.0), None);
        assert_eq!(h.speaking(9, 0.9, 0.4, 2.0), None);
    }
}
