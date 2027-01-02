//! For the tests: what becomes of the sound that AirPods send from their microphone.
//!
//!     pods take-apart FOLDER-OF-THE-LIBRARIES FILE [isolate]
//!     pods hear NAME SECONDS
//!
//! The first takes a file of it apart as Wapples does, the second listens to a microphone that Windows has. Both say
//! how loud it is, and which tone.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    on::main();
}

#[cfg(windows)]
mod on {
    use windows::core::*;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;

    fn tell(v: &[f32], rate: f64) {
        // The beginning is not at full volume yet.
        let s: Vec<f64> = v.iter().skip(v.len() / 3).take(rate as usize / 2).map(|v| *v as f64).collect();
        let loud = (s.iter().map(|v| v * v).sum::<f64>() / s.len().max(1) as f64).sqrt();
        let strength = |hz: f64| {
            let turn = |i: usize| i as f64 * hz * std::f64::consts::TAU / rate;
            let (a, b) = s.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, v)| (a + v * turn(i).sin(), b + v * turn(i).cos()));
            a.hypot(b)
        };
        let best = (1..400).map(|i| i as f64 * 20.0).max_by(|a, b| strength(*a).total_cmp(&strength(*b)));
        println!("{} values, loudness {loud:.4}, tone {} Hz", v.len(), best.unwrap_or(0.0));
    }

    /// The first channel of what a microphone hears, and how many values a second that is.
    fn hear(name: &str, seconds: f64) -> Result<(Vec<f32>, f64)> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let all = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            let mut found = None;
            for i in 0..all.GetCount()? {
                let d = all.Item(i)?;
                let n = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
                println!("there is {n}");
                if n.contains(name) {
                    found = Some(d);
                }
            }
            let c: IAudioClient = found.ok_or_else(Error::empty)?.Activate(CLSCTX_ALL, None)?;
            let f = c.GetMixFormat()?;
            let (rate, channels, bits) = ((*f).nSamplesPerSec as f64, (*f).nChannels as usize, (*f).wBitsPerSample);
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, f, None)?;
            let g: IAudioCaptureClient = c.GetService()?;
            c.Start()?;
            let (mut out, begun) = (vec![], std::time::Instant::now());
            while begun.elapsed().as_secs_f64() < seconds {
                std::thread::sleep(std::time::Duration::from_millis(20));
                while g.GetNextPacketSize()? > 0 {
                    let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                    g.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    for i in 0..n as usize {
                        out.push(match bits {
                            _ if silent => 0.0,
                            32 => *(p as *const f32).add(i * channels),
                            _ => *(p as *const i16).add(i * channels) as f32 / 32768.0,
                        });
                    }
                    g.ReleaseBuffer(n)?;
                }
            }
            c.Stop()?;
            Ok((out, rate))
        }
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args[..] {
            ["take-apart", dir, file, ref rest @ ..] => {
                match wapples::sys::pods::voice::try_out(dir.as_ref(), file.as_ref(), !rest.is_empty()) {
                    Ok(v) => tell(&v.iter().map(|v| *v as f32 / 32768.0).collect::<Vec<_>>(), 48_000.0),
                    Err(e) => println!("failed: {e}"),
                }
            }
            ["hear", name, seconds] => match hear(name, seconds.parse().unwrap_or(3.0)) {
                Ok((v, rate)) => tell(&v, rate),
                Err(e) => println!("failed: {e}"),
            },
            _ => eprintln!("pods take-apart FOLDER FILE [isolate], or pods hear NAME SECONDS"),
        }
    }
}
