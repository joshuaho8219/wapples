//! Listening: when somebody begins to speak and when they are done, and what is made of the sound before it is
//! turned into text.

/// What speech recognition works with: this many numbers a second.
pub const RATE: u32 = 16_000;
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

    /// Nobody has said anything yet.
    pub fn is_quiet(&self) -> bool {
        self.began.is_none()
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

/// The sound in such a file, as one channel, and how many numbers there are in a second.
pub fn heard(file: &[u8]) -> Option<(Vec<i16>, u32)> {
    let word = |i: usize| Some(u16::from_le_bytes(file.get(i..i + 2)?.try_into().ok()?));
    let long = |i: usize| Some(u32::from_le_bytes(file.get(i..i + 4)?.try_into().ok()?));
    if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut shape) = (12, None);
    loop {
        let (name, size) = (file.get(at..at + 4)?, long(at + 4)? as usize);
        let body = at + 8;
        if name == b"fmt " {
            shape = Some((word(body)?, word(body + 2)? as usize, long(body + 4)?, word(body + 14)?));
        } else if name == b"data" {
            let (kind, channels, rate, bits) = shape?;
            if !matches!(kind, 1 | 0xfffe) || bits != 16 || channels == 0 || rate == 0 {
                return None;
            }
            // Files that are written while they are read do not know how long they are.
            let data = &file[body..(body.saturating_add(size)).min(file.len())];
            let all: Vec<i16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let one = all.chunks_exact(channels).map(|c| (c.iter().map(|v| *v as i32).sum::<i32>() / channels as i32) as i16);
            return Some((one.collect(), rate));
        }
        // Every part begins at an even place.
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
}

/// The same sound with another number of values for each second.
pub fn paced(s: &[i16], from: u32, to: u32) -> Vec<i16> {
    if from == to || s.is_empty() || from == 0 {
        return s.to_vec();
    }
    let long = s.len() as u64 * to as u64 / from as u64;
    let at = |i: usize| s[i.min(s.len() - 1)] as f32;
    let one = |i: u64| {
        let x = i as f64 * from as f64 / to as f64;
        let (n, part) = (x as usize, x.fract() as f32);
        (at(n) * (1.0 - part) + at(n + 1) * part) as i16
    };
    (0..long).map(one).collect()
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
    let bare = |w: &str| {
        // "Qwen, set" may be heard as "Quinn's at".
        let w = w.trim_end_matches("'s").trim_end_matches("\u{2019}s");
        w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
    };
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

/// Cut a long recording into pieces that are not too long to be written down at once, where it is quietest. What
/// has no sound in it at all is left out.
pub fn cut(sound: &[i16], rate: u32) -> Vec<std::ops::Range<usize>> {
    let (least, most) = (rate as usize * 10, rate as usize * 24);
    // A twentieth of a second.
    let step = (rate / 20).max(1) as usize;
    let loud = |r: std::ops::Range<usize>| -> f64 {
        let n = r.len().max(1) as f64;
        sound[r].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / n
    };
    let (mut all, mut at) = (vec![], 0);
    while at < sound.len() {
        let end = if sound.len() - at <= most {
            sound.len()
        } else {
            let places = (at + least..at + most).step_by(step);
            // A longer pause is a better place than a short one.
            let quiet = |i: &usize| loud(i.saturating_sub(step * 2)..(i + step * 2).min(sound.len()));
            places.min_by(|a, b| quiet(a).total_cmp(&quiet(b))).unwrap_or(at + most)
        };
        let most_of = (at..end).step_by(step).map(|i| loud(i..(i + step).min(end))).fold(0.0, f64::max);
        // Noise of a microphone is below that.
        if most_of > 40.0 * 40.0 {
            all.push(at..end);
        }
        at = end;
    }
    all
}

/// What to type for something that was dictated: whoever says "new line" wants one.
pub fn typed(text: &str) -> String {
    let mut out = String::new();
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |w: &str| w.trim_matches(|c: char| c.is_ascii_punctuation()).to_lowercase();
    let mut i = 0;
    while i < words.len() {
        let two = (bare(words[i]), words.get(i + 1).map(|w| bare(w)).unwrap_or_default());
        let gap = match (two.0.as_str(), two.1.as_str()) {
            ("new", "line") => "\n",
            ("new", "paragraph") => "\n\n",
            _ => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(words[i]);
                i += 1;
                continue;
            }
        };
        // The pause before it was taken for a comma.
        let end = out.trim_end_matches([',', ' ']).len();
        out.truncate(end);
        out.push_str(gap);
        i += 2;
    }
    // With room for the next piece, where there is any between words.
    if out.chars().last().is_some_and(|c| !c.is_whitespace() && (c as u32) < 0x2e80) {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn another_pace() {
        assert_eq!(paced(&[0, 10, 20, 30], 2, 4), [0, 5, 10, 15, 20, 25, 30, 30]);
        assert_eq!(paced(&[0, 10, 20, 30], 4, 2), [0, 20]);
        assert_eq!(paced(&[7, 8], 5, 5), [7, 8]);
        assert!(paced(&[], 5, 6).is_empty());
    }

    #[test]
    fn long_recordings_are_cut_in_their_pauses() {
        let rate = 1000;
        // Nine seconds of speech and one of silence, again and again.
        let speech = |n: usize| {
            (0..n)
                .map(|i| {
                    if i / 1000 % 10 == 9 {
                        3
                    } else if i % 2 == 0 {
                        8000
                    } else {
                        -8000
                    }
                })
                .collect::<Vec<i16>>()
        };
        let s = speech(65_000);
        let all = cut(&s, rate);
        assert_eq!((all[0].start, all.last().unwrap().end), (0, 65_000));
        for (a, b) in all.iter().zip(&all[1..]) {
            assert_eq!(a.end, b.start);
            assert!(a.len() <= 24_000 && a.end / 1000 % 10 == 9, "{a:?}");
        }
        assert_eq!(cut(&s[..5000], rate), vec![0..5000]);
        assert!(cut(&vec![5; 90_000], rate).is_empty() && cut(&[], rate).is_empty());
    }

    #[test]
    fn what_to_type() {
        for (said, want) in [
            ("Hello there.", "Hello there. "),
            ("Dear Anna, new line, thank you.", "Dear Anna\nthank you. "),
            ("The end. New paragraph. Chapter two", "The end.\n\nChapter two "),
            ("a new line of work", "a\nof work "),
            ("现在是中午。", "现在是中午。"),
            ("", ""),
        ] {
            assert_eq!(typed(said), want, "{said}");
        }
    }

    #[test]
    fn files_with_sound_in_them() {
        let sound: Vec<i16> = (0..50).map(|i| i * 300).collect();
        assert_eq!(heard(&wav(&sound, RATE)), Some((sound.clone(), RATE)));
        // Two channels, with something else in front.
        let mut f = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        f.extend([1, 0, 2, 0, 0x22, 0x56, 0, 0, 0, 0, 0, 0, 4, 0, 16, 0]);
        f.extend(b"data\x08\0\0\0");
        f.extend([100i16, 300, -50, -150].iter().flat_map(|v| v.to_le_bytes()));
        assert_eq!(heard(&f), Some((vec![200, -100], 22_050)));
        for bad in [&b""[..], b"RIFF", b"RIFF\0\0\0\0WAVEdata\xff\xff\xff\xff", &f[..30]] {
            assert_eq!(heard(bad), None);
        }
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
