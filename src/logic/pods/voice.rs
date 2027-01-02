//! The microphone of AirPods, on its way to the programs that listen to it.
//!
//! It comes in pieces of 7.5 milliseconds, each with its time on a clock that ticks 24000 times a second, and with
//! 64000 values a second. Windows gets 48000.

/// How many ticks a piece takes, and how many values it is for Windows.
const PIECE: u32 = 180;

/// Where each piece belongs, counted in values for Windows. Pieces that got lost leave a gap.
#[derive(Default)]
pub struct Clock {
    at: i64,
    next: Option<u32>,
}

impl Clock {
    pub fn place(&mut self, ticks: u32) -> i64 {
        let missing = match self.next {
            None => {
                self.at = ticks as i64 * 2;
                0
            }
            // One that comes late does not turn it back.
            Some(n) => (ticks.wrapping_sub(n) as i32).max(0),
        };
        let here = self.at + missing as i64 * 2;
        self.next = Some(ticks.wrapping_add(PIECE));
        self.at = here + PIECE as i64 * 2;
        here
    }
}

/// Parts of the curve that smooths what lies between two values, for each third of a step.
const TAPS: usize = 24;

/// Makes three values out of four.
pub struct Fit {
    curve: [[f32; TAPS]; 3],
    past: Vec<f32>,
    third: usize,
}

impl Default for Fit {
    fn default() -> Self {
        use std::f64::consts::PI;
        let n = TAPS * 3;
        // Nothing above what 48000 values a second can hold, with a little to spare.
        let cut = 0.92 * 24_000.0 / 192_000.0;
        let value = |i: usize| {
            let x = i as f64 - (n - 1) as f64 / 2.0;
            let s = if x == 0.0 { 2.0 * cut } else { (2.0 * PI * cut * x).sin() / (PI * x) };
            let w = 2.0 * PI * i as f64 / (n - 1) as f64;
            s * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
        };
        let mut curve = [[0.0; TAPS]; 3];
        for (p, c) in curve.iter_mut().enumerate() {
            let sum: f64 = (0..TAPS).map(|j| value(p + 3 * j)).sum();
            c.iter_mut().enumerate().for_each(|(j, v)| *v = (value(p + 3 * j) / sum) as f32);
        }
        Fit { curve, past: vec![0.0; TAPS - 1], third: 0 }
    }
}

impl Fit {
    pub fn add(&mut self, s: &[f32], out: &mut Vec<f32>) {
        self.past.extend_from_slice(s);
        let mut i = self.third;
        while i / 3 + TAPS <= self.past.len() {
            let newest = i / 3 + TAPS - 1;
            out.push(self.curve[i % 3].iter().enumerate().map(|(j, c)| c * self.past[newest - j]).sum());
            i += 4;
        }
        let done = i / 3;
        self.past.drain(..done);
        self.third = i - done * 3;
    }
}

/// People who speak softly into them are still to be heard: this much louder, which is 12 decibels.
const LOUDER: f32 = 4.0;
/// From here on it gets louder more slowly, and never reaches the end.
const KNEE: f32 = 0.7;

pub fn loud(v: f32) -> f32 {
    let x = v * LOUDER;
    let over = x.abs() - KNEE;
    if over <= 0.0 {
        return x;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * (over / room).tanh()).copysign(x)
}

pub fn whole(v: f32) -> i16 {
    (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_got_lost_leaves_a_gap() {
        let mut c = Clock::default();
        assert_eq!(c.place(1000), 2000);
        assert_eq!(c.place(1180), 2360);
        assert_eq!(c.place(1540), 3080, "one is missing");
        assert_eq!(c.place(1180), 3440, "late, so it takes the next place");
        let mut c = Clock::default();
        let a = c.place(u32::MAX - 100);
        assert_eq!(c.place((u32::MAX - 100).wrapping_add(360)), a + 720, "the clock has begun from the start");
    }

    #[test]
    fn three_for_four() {
        let tone =
            |hz: f32, rate: f32, n: usize| (0..n).map(|i| (i as f32 * hz * std::f32::consts::TAU / rate).sin() * 0.5).collect::<Vec<_>>();
        for (hz, want) in [(300.0, 0.5), (1000.0, 0.5), (8000.0, 0.5), (15000.0, 0.5), (28000.0, 0.0)] {
            let (mut f, mut out) = (Fit::default(), vec![]);
            for p in tone(hz, 64_000.0, 480 * 20).chunks(480) {
                let n = out.len();
                f.add(p, &mut out);
                assert_eq!(out.len() - n, 360, "each piece gives as many as it takes time");
            }
            // How loud it is, and whether it still is the same tone.
            let s = &out[1000..6760];
            let (mut a, mut b) = (0.0f64, 0.0f64);
            for (i, v) in s.iter().enumerate() {
                let w = i as f64 * hz as f64 * std::f64::consts::TAU / 48_000.0;
                a += *v as f64 * w.sin();
                b += *v as f64 * w.cos();
            }
            let got = a.hypot(b) * 2.0 / s.len() as f64;
            assert!((got - want).abs() < 0.01, "{hz}: {got}");
            let all = (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32 * 2.0).sqrt();
            assert!((all - want as f32).abs() < 0.02, "{hz}: nothing else is in it ({all})");
        }
    }

    #[test]
    fn louder_but_never_too_loud() {
        assert!((loud(0.01) - 0.04).abs() < 1e-6);
        assert!((loud(-0.1) + 0.4).abs() < 1e-6);
        let mut last = 0.0;
        for i in 0..1000 {
            let v = loud(i as f32 / 1000.0);
            assert!(v >= last && v <= 1.0, "{i}");
            last = v;
        }
        assert!(last > 0.97);
        assert_eq!((whole(1.0), whole(-1.0), whole(0.0)), (32767, -32767, 0));
    }
}
