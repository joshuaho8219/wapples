//! Sound as a picture, and what to ask of a camera.

/// How many times a second loudness is looked at.
pub const PER_SECOND: usize = 20;

/// Says how loud each stretch of sound was, from 0 to 1.
pub struct Meter {
    step: usize,
    n: usize,
    top: u16,
}

impl Meter {
    pub fn new(rate: u32, channels: u32) -> Meter {
        Meter { step: (rate as usize * channels as usize / PER_SECOND).max(1), n: 0, top: 0 }
    }

    pub fn add(&mut self, s: &[i16], mut out: impl FnMut(f32)) {
        for v in s {
            self.top = self.top.max(v.unsigned_abs());
            self.n += 1;
            if self.n == self.step {
                out(self.top as f32 / 32768.0);
                (self.n, self.top) = (0, 0);
            }
        }
    }
}

/// How high to draw it. The ear tells soft sounds apart as well as loud ones, so this goes by decibels.
pub fn height(loud: f32) -> f32 {
    let db = 20.0 * loud.max(1e-6).log10();
    ((db + 46.0) / 46.0).clamp(0.0, 1.0)
}

/// Fit any number of values into `n` bars, each as loud as the loudest in its stretch.
pub fn bars(v: &[f32], n: usize) -> Vec<f32> {
    let at = |i: usize| i * v.len() / n.max(1);
    (0..n).map(|i| v[at(i)..at(i + 1).max(at(i) + 1).min(v.len())].iter().copied().fold(0.0, f32::max)).collect()
}

/// The start of a WAV file with one channel of 16 bits, and this many bytes of sound after it.
pub fn wav_head(rate: u32, bytes: u32) -> [u8; 44] {
    let mut h = [0; 44];
    let mut put = |at: usize, b: &[u8]| h[at..at + b.len()].copy_from_slice(b);
    put(0, b"RIFF");
    put(4, &(36 + bytes).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16u32.to_le_bytes());
    put(20, &1u16.to_le_bytes());
    put(22, &1u16.to_le_bytes());
    put(24, &rate.to_le_bytes());
    put(28, &(rate * 2).to_le_bytes());
    put(32, &2u16.to_le_bytes());
    put(34, &16u16.to_le_bytes());
    put(36, b"data");
    put(40, &bytes.to_le_bytes());
    h
}

/// Which of the sizes and speeds that a camera offers to use: large and smooth, but no more than full
/// HD and 30 pictures a second, which would only be work.
pub fn best_mode(v: &[(u32, u32, f32)]) -> Option<usize> {
    let worth = |&(w, h, fps): &(u32, u32, f32)| {
        let (fits, area) = (w <= 1920 && h <= 1080, w as i64 * h as i64);
        (fits, fps >= 23.0, if fits { area } else { -area }, -((fps - 30.0).abs() * 100.0) as i64)
    };
    (0..v.len()).max_by_key(|&i| (worth(&v[i]), std::cmp::Reverse(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loudness_is_told_in_even_steps() {
        let mut m = Meter::new(1000, 2);
        let mut out = vec![];
        // 100 values make a step here, whatever pieces they come in.
        for part in [&[0i16; 60][..], &[16384; 40], &[i16::MIN; 100], &[5; 99]] {
            m.add(part, |v| out.push(v));
        }
        assert_eq!(out, [0.5, 1.0]);
    }

    #[test]
    fn soft_sounds_can_still_be_seen() {
        assert_eq!(height(0.0), 0.0);
        assert_eq!(height(1.0), 1.0);
        assert!(height(0.02) > 0.2 && height(0.02) < 0.4);
    }

    #[test]
    fn any_length_fits_the_bars() {
        assert_eq!(bars(&[0.1, 0.9, 0.3, 0.4], 2), [0.9, 0.4]);
        assert_eq!(bars(&[0.5], 3), [0.5, 0.5, 0.5]);
        assert_eq!(bars(&[], 2), [0.0, 0.0]);
        assert!(bars(&[1.0], 0).is_empty());
    }

    #[test]
    fn a_wav_file_begins_as_it_should() {
        let h = wav_head(48_000, 10);
        assert_eq!((&h[..4], &h[8..16], &h[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!((h[4], h[40]), (46, 10));
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 96_000);
    }

    #[test]
    fn a_camera_is_used_at_its_best() {
        let all = [(640, 480, 30.0), (1280, 720, 30.0), (1920, 1080, 5.0), (1920, 1080, 30.0), (3840, 2160, 30.0), (1920, 1080, 60.0)];
        assert_eq!(best_mode(&all), Some(3));
        assert_eq!(best_mode(&all[..3]), Some(1), "a smaller one is better than one that stutters");
        assert_eq!(best_mode(&[(3840, 2160, 30.0), (2560, 1440, 30.0)]), Some(1));
        assert_eq!(best_mode(&[]), None);
    }
}
