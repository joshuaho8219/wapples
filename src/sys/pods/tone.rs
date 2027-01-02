//! Keeps the connection to AirPods awake with a sound that nobody can hear. Without that, they doze off when it
//! is quiet, and the beginning of the next sound is lost.

use super::air;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Ends with this.
pub struct Tone(#[allow(dead_code)] Sender<()>);

/// 100 decibels below the loudest there is, and as low as ears go.
const LOUD: f32 = 0.00001;
const HZ: f32 = 20.0;
const PAUSE: Duration = Duration::from_millis(400);

impl Tone {
    pub fn start(address: u64) -> Tone {
        let (tx, rx) = channel::<()>();
        let run = move || {
            let over = |d: Duration| rx.recv_timeout(d) != Err(RecvTimeoutError::Timeout);
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            loop {
                match play(address, &over) {
                    Ok(()) => return,
                    // They may not be there yet, or have just gone.
                    Err(_) if over(Duration::from_secs(5)) => return,
                    Err(_) => {}
                }
            }
        };
        let _ = std::thread::Builder::new().name("wapples-tone".into()).stack_size(256 * 1024).spawn(run);
        Tone(tx)
    }
}

/// Goes on until somebody says that it is over, or the device is gone.
fn play(address: u64, over: &dyn Fn(Duration) -> bool) -> Result<()> {
    unsafe {
        let d = air::music(address).ok_or_else(Error::empty)?;
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (rate, channels, bits) = ((*f).nSamplesPerSec, (*f).nChannels as usize, (*f).wBitsPerSample);
        let r = c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        r?;
        let (size, out) = (c.GetBufferSize()?, c.GetService::<IAudioRenderClient>()?);
        let mut at = 0u32;
        let mut started = false;
        loop {
            let n = size - c.GetCurrentPadding()?;
            if n > 0 {
                let b = out.GetBuffer(n)?;
                // Windows mixes in floating point. Should it ever be anything else, silence has to do.
                if bits == 32 {
                    let b = std::slice::from_raw_parts_mut(b as *mut f32, n as usize * channels);
                    for s in b.chunks_exact_mut(channels) {
                        s.fill((at as f32 * HZ * std::f32::consts::TAU / rate as f32).sin() * LOUD);
                        at = (at + 1) % rate;
                    }
                }
                out.ReleaseBuffer(n, if bits == 32 { 0 } else { AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 })?;
            }
            if !std::mem::replace(&mut started, true) {
                c.Start()?;
            }
            if over(PAUSE) {
                return c.Stop();
            }
        }
    }
}
