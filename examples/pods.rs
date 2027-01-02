//! For the tests: what becomes of the sound that AirPods send from their microphone.
//!
//!     pods FOLDER-OF-THE-LIBRARIES FILE [isolate]
//!
//! Says how loud the result is, and which tone it is.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, file, rest @ ..] = &args[..] else { return eprintln!("pods FOLDER FILE [isolate]") };
    match wapples::sys::pods::voice::try_out(dir.as_ref(), file.as_ref(), !rest.is_empty()) {
        Ok(v) => {
            // The beginning is not at full volume yet.
            let s: Vec<f64> = v.iter().skip(9600).take(24000).map(|v| *v as f64 / 32768.0).collect();
            let loud = (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).sqrt();
            let strength = |hz: f64| {
                let turn = |i: usize| i as f64 * hz * std::f64::consts::TAU / 48_000.0;
                let (a, b) = s.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, v)| (a + v * turn(i).sin(), b + v * turn(i).cos()));
                a.hypot(b)
            };
            let best = (1..400).map(|i| i as f64 * 20.0).max_by(|a, b| strength(*a).total_cmp(&strength(*b)));
            println!("{} values, loudness {loud:.4}, tone {} Hz", v.len(), best.unwrap_or(0.0));
        }
        Err(e) => println!("failed: {e}"),
    }
}
