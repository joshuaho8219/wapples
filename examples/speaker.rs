//! Has the natural voice say sentences into files, for the tests. `speaker sentences.txt folder` fetches all that it takes
//! and writes `0.wav`, `1.wav` and so on, one for each line. Which language a line is in, it has to find out. After "[zh] ",
//! all of a line is for the Chinese voice. With a third word, it fetches nothing, and makes do with Windows' voices.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;
    use wapples::ai::{store, voice::Mouth};
    use wapples::logic::parts::{EARS, ENGINE, TONGUES, VOICE};
    use wapples::logic::tongues;
    use wapples::settings::Assistant;
    let arg = |n: usize| std::env::args().nth(n).expect("what, and where to?");
    let (lines, to) = (std::fs::read_to_string(arg(1)).expect("no sentences"), std::path::PathBuf::from(arg(2)));
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
    // All at once, because they come from different places.
    let parts: &[_] = if std::env::args().nth(3).is_some() { &[] } else { &[&ENGINE, &VOICE, &TONGUES, &EARS] };
    std::thread::scope(|s| {
        for p in parts {
            s.spawn(move || {
                let begun = Instant::now();
                let r = store::get(p, &AtomicBool::new(false), &mut |_| {}).map_err(|e| e.words());
                println!("{}: {r:?} after {:.0} s", p.id, begun.elapsed().as_secs_f32());
            });
        }
    });
    let (mut mouth, mut who) = (Mouth::new(Assistant::default()), "");
    for (i, l) in lines.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let (one, l) = l.trim().strip_prefix('[').and_then(|l| l.split_once("] ")).unwrap_or(("", l.trim()));
        if std::mem::replace(&mut who, one) != one {
            mouth = Mouth::new(Assistant { follow: one.is_empty(), tongue: one.into(), ..Default::default() });
        }
        let begun = Instant::now();
        let r = mouth.make(l, None).map(|s| std::fs::write(to.join(format!("{i}.wav")), s));
        println!("@S {i}|{}|{:?}|{r:?}", begun.elapsed().as_millis(), tongues::script(l).or_else(|| tongues::of(l)));
    }
}
