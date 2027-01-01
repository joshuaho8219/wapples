//! Listening: when somebody begins to speak and when they are done, and what is made of the sound before it is
//! turned into text.

/// What speech recognition works with: this many numbers a second.
pub const RATE: u32 = 16_000;
/// What the microphone gives.
pub const MIC: u32 = 48_000;

/// Brings sound from 48,000 numbers a second down to 16,000. What is too high for that is taken out first, or it
/// would come back as noise.
pub struct Thin {
    /// The last few, which the next ones are mixed with.
    past: Vec<f32>,
    sieve: Vec<f32>,
    at: usize,
}

impl Default for Thin {
    fn default() -> Self {
        // A short window over the wave that cuts at 7,200 a second.
        const N: usize = 47;
        let cut = 7_200.0 / MIC as f32;
        let mid = (N - 1) as f32 / 2.0;
        let pi = std::f32::consts::PI;
        let mut sieve: Vec<f32> = (0..N)
            .map(|i| {
                let x = i as f32 - mid;
                let wave = if x == 0.0 { 2.0 * cut } else { (2.0 * pi * cut * x).sin() / (pi * x) };
                wave * (0.54 - 0.46 * (2.0 * pi * i as f32 / (N - 1) as f32).cos())
            })
            .collect();
        let all: f32 = sieve.iter().sum();
        sieve.iter_mut().for_each(|v| *v /= all);
        Thin { past: vec![0.0; N - 1], sieve, at: 0 }
    }
}

impl Thin {
    pub fn add(&mut self, from: &[i16], to: &mut Vec<i16>) {
        let n = self.sieve.len();
        self.past.extend(from.iter().map(|s| *s as f32));
        while self.at + n <= self.past.len() {
            let v: f32 = self.past[self.at..self.at + n].iter().zip(&self.sieve).map(|(a, b)| a * b).sum();
            to.push(v.round().clamp(-32768.0, 32767.0) as i16);
            self.at += (MIC / RATE) as usize;
        }
        let gone = self.at.min(self.past.len());
        self.past.drain(..gone);
        self.at -= gone;
    }
}

/// How things stand with somebody who is being listened to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// Nobody has said anything yet.
    Quiet,
    Speaking,
    /// They have finished.
    Done,
    /// It has been quiet for too long.
    Nobody,
}

/// Tells speech from the noise of the room by how loud it is, compared to how quiet it gets.
#[derive(Debug)]
pub struct Ear {
    /// How many numbers make a moment, and the ones of the current one.
    long: usize,
    sum: f64,
    n: usize,
    /// The noise of the room, in decibels.
    floor: f32,
    /// Moments: in all, with speech lately, since it was last loud, and before it began.
    all: u32,
    loud: u32,
    hush: u32,
    began: Option<u32>,
    /// After how many quiet moments they are done, and after how many nobody is there.
    pause: u32,
    wait: u32,
    /// How loud it is right now, from 0 to 1.
    pub level: f32,
}

/// Moments in a second.
const MOMENTS: u32 = 50;

impl Ear {
    /// `pause` is how many seconds of silence end it, and `wait` after how many without a word to give up.
    pub fn new(rate: u32, pause: f32, wait: f32) -> Ear {
        let m = |s: f32| (s * MOMENTS as f32) as u32;
        Ear {
            long: (rate / MOMENTS) as usize,
            sum: 0.0,
            n: 0,
            floor: -50.0,
            all: 0,
            loud: 0,
            hush: 0,
            began: None,
            pause: m(pause),
            wait: m(wait),
            level: 0.0,
        }
    }

    pub fn add(&mut self, s: &[i16]) -> Turn {
        for v in s {
            self.sum += (*v as f64).powi(2);
            self.n += 1;
            if self.n == self.long {
                let power = self.sum / self.n as f64 / (32768.0 * 32768.0);
                (self.sum, self.n) = (0.0, 0);
                self.moment((10.0 * power.max(1e-9).log10()) as f32);
            }
        }
        self.turn()
    }

    fn moment(&mut self, db: f32) {
        self.all += 1;
        // The floor follows at once when it gets quieter, and only slowly when it gets louder.
        self.floor = if db < self.floor { self.floor * 0.7 + db * 0.3 } else { (self.floor + 0.04).min(db) }.clamp(-75.0, -25.0);
        self.level = self.level * 0.6 + ((db - self.floor - 4.0) / 34.0).clamp(0.0, 1.0) * 0.4;
        // Once somebody speaks, the quieter ends of words count as well.
        let need = if self.began.is_some() { 6.0 } else { 9.0 };
        if db > self.floor + need && db > -58.0 {
            self.loud = (self.loud + 1).min(10);
            self.hush = 0;
        } else {
            self.loud = self.loud.saturating_sub(1);
            self.hush += 1;
        }
        // A click is not a word yet.
        if self.began.is_none() && self.loud >= 5 {
            self.began = Some(self.all.saturating_sub(5));
        }
    }

    fn turn(&self) -> Turn {
        match self.began {
            Some(_) if self.hush >= self.pause => Turn::Done,
            Some(_) => Turn::Speaking,
            None if self.all >= self.wait => Turn::Nobody,
            None => Turn::Quiet,
        }
    }

    /// From where on there is speech, in seconds, with a little of what was before that.
    pub fn from(&self) -> f32 {
        (self.began.unwrap_or(0) as f32 / MOMENTS as f32 - 0.3).max(0.0)
    }
}

/// A file with this sound in it, in memory.
pub fn wav(s: &[i16], rate: u32) -> Vec<u8> {
    let mut out = super::waves::wav_head(rate, s.len() as u32 * 2).to_vec();
    out.extend(s.iter().flat_map(|v| v.to_le_bytes()));
    out
}

/// What was said after calling the assistant by its name, if it was.
pub fn after_name(text: &str) -> &str {
    let t = text.trim_start();
    let words: Vec<(usize, &str)> = {
        let mut at = 0;
        t.split_whitespace()
            .take(4)
            .map(|w| {
                let i = at + t[at..].find(w).unwrap_or(0);
                at = i + w.len();
                (at, w)
            })
            .collect()
    };
    let bare = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let hey = |w: &str| ["hey", "hi", "hay", "hei", "he", "okay", "ok", "hello", "a"].contains(&w);
    let name = |w: &str| {
        const LIKE: [&str; 18] = [
            "qwen", "quen", "kwen", "cwen", "gwen", "quin", "quinn", "queen", "quan", "when", "kuen", "cuen", "chwen", "qwin", "coin",
            "quinton", "wen", "twin",
        ];
        LIKE.contains(&w)
    };
    let rest =
        |n: usize| words.get(n).map(|w| t[w.0..].trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '"' | '¿' | '¡')));
    match words.as_slice() {
        [a, b, ..] if hey(&bare(a.1)) && name(&bare(b.1)) => rest(1).unwrap_or(""),
        // In one word, or only the end of it.
        [a, ..] if name(&bare(a.1)) && !["when", "queen", "quan", "coin", "twin", "wen"].contains(&bare(a.1).as_str()) => {
            rest(0).unwrap_or("")
        }
        _ => ["嘿千问", "你好千问", "嘿，千问", "你好，千问", "千问"]
            .iter()
            .find_map(|n| t.strip_prefix(n))
            .map_or(t, |r| r.trim_start_matches(['，', '。', ',', ' '])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, secs: f32, loud: f32) -> Vec<i16> {
        (0..(rate as f32 * secs) as usize)
            .map(|i| ((i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * loud * 32767.0) as i16)
            .collect()
    }
    fn power(s: &[i16]) -> f32 {
        (s.iter().map(|v| (*v as f32 / 32768.0).powi(2)).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn sound_is_thinned_out_without_noise() {
        for (hz, want) in [(300.0, 0.35), (3000.0, 0.35), (11_000.0, 0.0), (15_500.0, 0.0)] {
            let (mut t, mut out) = (Thin::default(), vec![]);
            // In pieces of any length, as they come.
            for c in tone(hz, MIC, 0.5, 0.5).chunks(731) {
                t.add(c, &mut out);
            }
            assert!((7900..=8000).contains(&out.len()), "{}", out.len());
            assert!((power(&out[200..]) - want).abs() < 0.02, "{hz}: {}", power(&out[200..]));
        }
    }

    /// Seconds of silence or speech one after the other, in a room with some noise.
    fn listen(ear: &mut Ear, parts: &[(bool, f32)]) -> (Turn, f32) {
        let (mut seed, mut t) = (1u32, 0f32);
        for (speech, secs) in parts {
            for _ in 0..(secs * 100.0) as usize {
                t += 0.01;
                let s: Vec<i16> = (0..160)
                    .map(|i| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 16) as f32 / 65536.0 - 0.5;
                        // Words come and go a few times a second.
                        let word = if *speech { ((t * 9.0).sin().abs() * 0.2 + 0.02) * (i as f32 * 0.09).sin() } else { 0.0 };
                        ((word + noise * 0.008) * 32767.0) as i16
                    })
                    .collect();
                let r = ear.add(&s);
                if matches!(r, Turn::Done | Turn::Nobody) {
                    return (r, t);
                }
            }
        }
        (ear.turn(), t)
    }

    #[test]
    fn somebody_speaks_and_is_done() {
        let mut e = Ear::new(RATE, 0.9, 6.0);
        let (r, t) = listen(&mut e, &[(false, 1.0), (true, 2.0), (false, 0.5), (true, 1.0), (false, 3.0)]);
        assert_eq!(r, Turn::Done);
        assert!((5.3..5.7).contains(&t), "a short pause does not end it, and a long one does: {t}");
        assert!((0.5..0.95).contains(&e.from()), "{}", e.from());
    }

    #[test]
    fn nobody_speaks() {
        assert_eq!(listen(&mut Ear::new(RATE, 0.9, 4.0), &[(false, 9.0)]).0, Turn::Nobody);
        // A click in between is nothing either.
        assert_eq!(listen(&mut Ear::new(RATE, 0.9, 4.0), &[(false, 1.0), (true, 0.04), (false, 9.0)]).0, Turn::Nobody);
        assert_eq!(listen(&mut Ear::new(RATE, 0.9, 4.0), &[(false, 1.0), (true, 1.0)]).0, Turn::Speaking);
    }

    #[test]
    fn what_was_said_after_the_name() {
        for (said, want) in [
            ("Hey Quinn, what time is it?", "what time is it?"),
            ("Hey Qwen.", ""),
            ("hey, Queen! turn on dark mode", "turn on dark mode"),
            ("Qwen, open Spotify.", "open Spotify."),
            ("When is the meeting?", "When is the meeting?"),
            ("Hey, can we go now?", "Hey, can we go now?"),
            ("turn on dark mode", "turn on dark mode"),
            ("嘿，千问，打开计算器", "打开计算器"),
            ("", ""),
            ("Hi Gwen \"Hello\" is what I said", "\"Hello\" is what I said"),
        ] {
            assert_eq!(after_name(said), want, "{said}");
        }
    }

    #[test]
    fn a_file_in_memory() {
        let w = wav(&[1, -2, 300], RATE);
        assert_eq!((&w[..4], &w[8..12], w.len()), (&b"RIFF"[..], &b"WAVE"[..], 44 + 6));
        assert_eq!(&w[44..], &[1, 0, 254, 255, 44, 1]);
    }
}
