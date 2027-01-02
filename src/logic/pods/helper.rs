//! The program that reaches the controls of AirPods: super-airpods, or rather its service.
//!
//! Windows lets no program near them. The service takes the Bluetooth adapter over, hands it on to Windows, and
//! keeps the channel to the AirPods for itself. Whoever is signed in can talk to it through pipes: one for how it
//! is doing, one for each pair, and one for a microphone that Windows takes for a real one. This is how.

use serde::{Deserialize, Serialize};

pub const SERVICE: &str = "WPodsService";
pub const STATUS: &str = "WPods.Service";
pub const CHANNEL: &str = "WPods.Aap";
pub const MICROPHONE: &str = "WPods.Mic";
/// Its own program, which would hold the channel if it ran.
pub const PROGRAM: &str = "wair-pods.exe";

/// The version that this has been made for and tested with, and what its file has to be.
pub const VERSION: &str = "0.6.1";
pub const LINK: &str = "https://github.com/Liu223344/super-airpods/releases/download/0.6.1/super-airpods.exe";
pub const SIZE: u64 = 114_764_152;
pub const SHA256: &str = "ddbb522da85eafe8f3f99fc005e4e52d589c84c768a1b4d4720837165507fe67";
pub const HOME: &str = "https://github.com/Liu223344/super-airpods";
/// How it is known to Windows as an installed program.
pub const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{08E1B0A8-4D58-46F6-B9EC-006F5CC3A69F}_is1";
/// Where it keeps what it has to remember.
pub const STATE: &str = r"SOFTWARE\WPods\Service";

/// How it is doing.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub enum Helper {
    /// It is not there.
    #[default]
    Missing,
    /// On its way, in percent.
    Coming(u8),
    Installing,
    /// Windows has to restart first.
    Restart,
    /// It is there, but does not run.
    Stopped,
    Starting,
    Ready,
    /// It did not get on with the adapter, and has given it back to Windows.
    GaveUp,
    /// There is no adapter that it could use.
    Unable(Why),
    Updating,
    Leaving,
    Failed(String),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoAdapter,
    /// Only adapters on USB can be taken over, which those inside many PCs are too.
    NotUsb,
    /// A part of it is gone.
    Broken,
}

impl Helper {
    /// Something is going on that it is worth waiting for.
    pub fn busy(&self) -> bool {
        matches!(self, Helper::Coming(_) | Helper::Installing | Helper::Starting | Helper::Updating | Helper::Leaving)
    }

    pub fn installed(&self) -> bool {
        !matches!(self, Helper::Missing | Helper::Coming(_) | Helper::Installing | Helper::Failed(_))
    }
}

// ---- What it says ------------------------------------------------------------------------------------

/// On the channel to a pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FromPair<'a> {
    Packet(&'a [u8]),
    /// It is over, for this reason.
    Ended(u32),
    /// How opening it went. 0 is well.
    Opened(u32),
    /// A call goes through them by Windows' own way.
    Call(bool),
}

/// The channel is held by somebody else, and there is no connection to the pair.
pub const TAKEN: u32 = 170;
pub const AWAY: u32 = 1167;

fn number(b: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?))
}

pub fn from_pair(m: &[u8]) -> Option<FromPair<'_>> {
    let (kind, b) = m.split_first()?;
    Some(match kind {
        0 => FromPair::Packet(b),
        1 => FromPair::Ended(number(b)?),
        2 => FromPair::Opened(number(b)?),
        3 => FromPair::Call(*b.first()? != 0),
        _ => return None,
    })
}

/// On the pipe about itself.
#[derive(Clone, Debug, PartialEq)]
pub enum FromHelper<'a> {
    State(Helper),
    /// The version that runs, and one that is newer if there is any.
    Version(String, String),
    /// A broadcast that the adapter has heard, which Windows then does not.
    Heard {
        address: u64,
        random: bool,
        strength: i16,
        data: &'a [u8],
    },
}

pub fn from_helper(m: &[u8]) -> Option<FromHelper<'_>> {
    let (kind, b) = m.split_first()?;
    Some(match kind {
        0x20 => {
            let (state, detail) = b.split_first()?;
            FromHelper::State(match state {
                0 => Helper::Starting,
                1 => Helper::Ready,
                2 => Helper::GaveUp,
                3 => Helper::Unable(match detail {
                    b"not-usb" => Why::NotUsb,
                    b"usbip-missing" => Why::Broken,
                    _ => Why::NoAdapter,
                }),
                4 => Helper::Updating,
                _ => return None,
            })
        }
        0x22 => {
            let text = String::from_utf8_lossy(b.get(2..)?).to_string();
            let mut v = text.split('\0').map(|s| s.trim_start_matches('v').to_string());
            FromHelper::Version(v.next()?, v.next().unwrap_or_default())
        }
        0x28 if b.len() > 11 => FromHelper::Heard {
            address: u64::from_le_bytes(b[..8].try_into().ok()?),
            random: b[8] == 1,
            strength: i16::from_le_bytes([b[9], b[10]]),
            data: &b[11..],
        },
        _ => return None,
    })
}

/// On the pipe for the microphone: whether a program listens to it.
pub fn wanted(m: &[u8]) -> Option<bool> {
    (m.first() == Some(&0x12)).then(|| m.get(1).is_some_and(|v| *v != 0))
}

// ---- What it is told ---------------------------------------------------------------------------------

/// Try once more with the adapter.
pub const AGAIN: [u8; 1] = [0x21];

/// The first thing on a channel: which pair it is to.
pub fn open(address: u64) -> Vec<u8> {
    [&b"AP"[..], &address.to_le_bytes()].concat()
}

/// Whose microphone it is, or nobody's.
pub fn microphone(whose: Option<(u64, &str)>) -> Vec<u8> {
    let (address, name) = whose.unwrap_or((0, ""));
    [&[0x10][..], &address.to_le_bytes(), &[whose.is_some() as u8], name.as_bytes()].concat()
}

/// Sound for it, with one channel at 48000 a second. `at` is its place on the clock of the AirPods.
pub fn samples(at: i64, pcm: &[i16]) -> Vec<u8> {
    let mut m = Vec::with_capacity(9 + pcm.len() * 2);
    m.push(0x11);
    m.extend(at.to_le_bytes());
    m.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_it_is_doing() {
        fn s(m: &[u8]) -> Option<FromHelper<'_>> {
            from_helper(m)
        }
        assert_eq!(s(b"\x20\x01"), Some(FromHelper::State(Helper::Ready)));
        assert_eq!(s(b"\x20\x03not-usb"), Some(FromHelper::State(Helper::Unable(Why::NotUsb))));
        assert_eq!(s(b"\x20\x03none"), Some(FromHelper::State(Helper::Unable(Why::NoAdapter))));
        assert_eq!(s(b"\x20\x09"), None);
        assert_eq!(s(b"\x22\x00\x01v0.6.0\x000.6.1\x00\x00"), Some(FromHelper::Version("0.6.0".into(), "0.6.1".into())));
        assert_eq!(s(b"\x22\x00\x010.6.0\0\0\0"), Some(FromHelper::Version("0.6.0".into(), "".into())));
        assert_eq!(s(b""), None);
    }

    #[test]
    fn what_the_adapter_hears() {
        let mut m = vec![0x28, 0xB8, 0xE8, 0x65, 0x03, 0, 0x40, 0, 0, 1, 0xC3, 0xFF];
        assert_eq!(from_helper(&m), None, "nothing in it");
        m.extend([7, 0x19, 1]);
        let want = FromHelper::Heard { address: 0x4000_0365_E8B8, random: true, strength: -61, data: &[7, 0x19, 1] };
        assert_eq!(from_helper(&m), Some(want));
    }

    #[test]
    fn on_the_channel_to_a_pair() {
        assert_eq!(open(0xA0B1_C2D3_E4F5), [b'A', b'P', 0xF5, 0xE4, 0xD3, 0xC2, 0xB1, 0xA0, 0, 0]);
        assert_eq!(from_pair(&[2, 0xAA, 0, 0, 0]), Some(FromPair::Opened(TAKEN)));
        assert_eq!(from_pair(&[1, 0x8F, 4, 0, 0]), Some(FromPair::Ended(AWAY)));
        assert_eq!(from_pair(&[0, 4, 0]), Some(FromPair::Packet(&[4, 0])));
        assert_eq!(from_pair(&[1, 0]), None);
        assert_eq!(from_pair(&[]), None);
    }

    #[test]
    fn the_microphone() {
        assert_eq!(wanted(&[0x12, 1]), Some(true));
        assert_eq!(wanted(&[0x12, 0]), Some(false));
        assert_eq!(wanted(&[0x10, 0]), None);
        let m = microphone(Some((1, "Pods")));
        assert_eq!((m.len(), m[9], &m[10..]), (14, 1, &b"Pods"[..]));
        assert_eq!(microphone(None), [0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(samples(-2, &[1, -1]), [0x11, 0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 1, 0, 0xFF, 0xFF]);
    }
}
