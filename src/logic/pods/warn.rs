//! Says when the batteries of AirPods run low, and each time only once.

/// At these, in percent, somebody should know.
const STEPS: [u8; 3] = [20, 10, 5];
/// From here on they have been charged, and it starts anew.
const WELL: u8 = 30;

#[derive(Default)]
pub struct Warn {
    /// The last step that was spoken of.
    told: Option<u8>,
}

impl Warn {
    /// The lowest level of those in use is this, if it is known. Returns true if it is worth saying.
    pub fn level(&mut self, now: Option<u8>) -> bool {
        let Some(p) = now else { return false };
        if p >= WELL {
            self.told = None;
        }
        let Some(step) = STEPS.into_iter().filter(|s| p <= *s).min() else { return false };
        let new = self.told.is_none_or(|t| step < t);
        if new {
            self.told = Some(step);
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_once() {
        let mut w = Warn::default();
        let said: Vec<u8> = [50, 21, 20, 19, 20, 11, 10, 9, 5, 4, 1].into_iter().filter(|p| w.level(Some(*p))).collect();
        assert_eq!(said, [20, 10, 5]);
        assert!(!w.level(None) && !w.level(Some(25)) && !w.level(Some(18)), "a little more is not charged");
        assert!(!w.level(Some(80)) && w.level(Some(20)));
        // One that is nearly empty from the start is not spoken of three times.
        let mut w = Warn::default();
        assert!(w.level(Some(4)) && !w.level(Some(4)));
    }
}
