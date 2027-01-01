//! Fetches what the assistant needs, on a thread of its own, one part after the other.

use super::fetch::Why;
use super::store;
use crate::logic::parts::Part;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How far it is.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// What is being fetched at the moment.
    pub name: &'static str,
    /// Bytes a second, as they come lately, once that is known.
    pub speed: Option<f64>,
    pub over: Option<Result<(), Why>>,
}

impl Progress {
    /// How much longer it takes, in words.
    pub fn left(&self) -> String {
        let rest = self.total.saturating_sub(self.done) as f64;
        let Some(speed) = self.speed else { return String::new() };
        if speed < 1000.0 {
            return "waiting for the server".into();
        }
        match rest / speed {
            s if s < 60.0 => "less than a minute left".into(),
            s if s < 90.0 => "about a minute left".into(),
            s if s < 3600.0 => format!("about {:.0} minutes left", s / 60.0),
            s => format!("about {:.1} hours left", s / 3600.0),
        }
    }
}

pub struct Fetching {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Progress>>,
}

impl Fetching {
    /// `core` is the window to wake up whenever there is something new to show.
    pub fn start(parts: Vec<&'static Part>, core: isize) -> Fetching {
        let total = parts.iter().filter(|p| !store::has(p)).map(|p| p.size()).sum();
        let state = Arc::new(Mutex::new(Progress { total, ..Default::default() }));
        let stop = Arc::<AtomicBool>::default();
        let f = Fetching { stop: stop.clone(), state: state.clone() };
        let run = move || {
            let set = |f: &dyn Fn(&mut Progress)| {
                f(&mut state.lock().unwrap_or_else(|e| e.into_inner()));
                crate::sys::core::wake(core);
            };
            store::tidy();
            let (mut before, mut end) = (0, Ok(()));
            // The speed of the last few seconds.
            let (mut since, mut then, mut told) = (Instant::now(), 0u64, Instant::now());
            for p in parts.iter().filter(|p| !store::has(p)) {
                set(&|s| s.name = p.name);
                let mut begun = None;
                let r = store::get(p, &stop, &mut |n| {
                    let all = before + n;
                    // What was there already took no time.
                    if begun.is_none() {
                        begun = Some(());
                        (since, then) = (Instant::now(), all);
                    }
                    if told.elapsed() < Duration::from_millis(250) {
                        return;
                    }
                    told = Instant::now();
                    let t = since.elapsed().as_secs_f64();
                    let speed = (t > 1.0).then(|| all.saturating_sub(then) as f64 / t);
                    if t > 8.0 {
                        (since, then) = (Instant::now() - Duration::from_secs(3), all.saturating_sub((speed.unwrap_or(0.0) * 3.0) as u64));
                    }
                    set(&|s| {
                        s.done = all;
                        s.speed = speed.or(s.speed);
                    });
                });
                if let Err(e) = r {
                    crate::log!("could not fetch {}: {}", p.name, e.words());
                    end = Err(e);
                    break;
                }
                crate::log!("fetched {}", p.name);
                before += p.size();
                set(&|s| s.done = before);
            }
            set(&|s| s.over = Some(end.clone()));
        };
        let _ = std::thread::Builder::new().name("wapples-fetch".into()).spawn(run);
        f
    }

    pub fn look(&self) -> Progress {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn stop(&self) {
        self.stop.store(true, Release);
    }
}

impl Drop for Fetching {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_in_words() {
        let p = |done, speed| Progress { done, total: 1_000_000_000, speed, ..Default::default() }.left();
        assert_eq!(p(0, None), "");
        assert_eq!(p(0, Some(0.0)), "waiting for the server");
        assert_eq!(p(0, Some(1e6)), "about 17 minutes left");
        assert_eq!(p(930_000_000, Some(1e6)), "about a minute left");
        assert_eq!(p(990_000_000, Some(1e6)), "less than a minute left");
        assert_eq!(p(0, Some(1e5)), "about 2.8 hours left");
    }
}
