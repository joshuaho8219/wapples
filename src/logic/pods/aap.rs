//! The language of the channel by which AirPods are controlled: what can be said to them, and what they say.
//!
//! Nearly everything is a packet that begins with 04 00 04 00, a number for what it is about, and then whatever
//! belongs to that.

use super::beacon::{Keys, Level, Place};
use super::{by_number, Model};
use serde::{Deserialize, Serialize};

const HEAD: [u8; 4] = [4, 0, 4, 0];

/// Settings that the pair keeps by itself, by their numbers.
pub mod set {
    /// Which of the two listens: 0 whichever is better, 1 the right one, 2 the left one.
    pub const MICROPHONE: u8 = 0x01;
    pub const WORN: u8 = 0x0A;
    /// 1 off, 2 noise cancellation, 3 transparency, 4 adaptive.
    pub const MODE: u8 = 0x0D;
    /// How fast presses have to follow each other: 0 the usual, 1 slower, 2 slowest.
    pub const SPEED: u8 = 0x17;
    /// How long is held: 0 the usual, 1 shorter, 2 shortest.
    pub const HOLD: u8 = 0x18;
    /// Which listening modes holding goes through, as a sum: 1 off, 2 noise cancellation, 4 transparency, 8 adaptive.
    pub const ROUND: u8 = 0x1A;
    pub const ONE: u8 = 0x1B;
    /// 1 if turning the crown works the other way around.
    pub const CROWN: u8 = 0x1C;
    /// How loud its own sounds are, in percent.
    pub const TONES: u8 = 0x1F;
    /// 1 if it connects to this computer by itself.
    pub const JOIN: u8 = 0x20;
    /// Time between two swipes: 0 the usual, 1 longer, 2 longest.
    pub const SWIPE_WAIT: u8 = 0x23;
    /// In a call, its second value is 3 to mute with one press and hang up with two, or 2 for the reverse.
    pub const CALLS: u8 = 0x24;
    pub const SWIPE: u8 = 0x25;
    pub const OWN_VOLUME: u8 = 0x26;
    pub const AWARE: u8 = 0x28;
    /// Whether a hearing aid has been set up, and whether it is on.
    pub const HEARING_AID: u8 = 0x2C;
    /// How much of the surroundings Adaptive keeps away, in percent.
    pub const ADAPT: u8 = 0x2E;
    pub const CASE_SOUNDS: u8 = 0x31;
    /// What the hearing aid and Media Assist both need.
    pub const HEARING: u8 = 0x33;
    /// Whether the listening mode can be off.
    pub const ALLOW_OFF: u8 = 0x34;
    pub const SLEEP: u8 = 0x35;
    /// Presses that are left to the computer, as a sum: 1 one, 2 two, 4 three, 8 holding.
    pub const PRESSES: u8 = 0x39;
    pub const CHARGE: u8 = 0x3B;
}

/// How much noise gets through.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Cancel,
    Transparent,
    Adaptive,
}

impl Mode {
    /// In the order in which they are shown.
    pub const ALL: [Mode; 4] = [Mode::Off, Mode::Transparent, Mode::Adaptive, Mode::Cancel];

    pub fn from(v: u8) -> Option<Mode> {
        Some(match v {
            1 => Mode::Off,
            2 => Mode::Cancel,
            3 => Mode::Transparent,
            4 => Mode::Adaptive,
            _ => return None,
        })
    }

    pub fn value(self) -> u8 {
        match self {
            Mode::Off => 1,
            Mode::Cancel => 2,
            Mode::Transparent => 3,
            Mode::Adaptive => 4,
        }
    }

    /// Its part of the sum that `ROUND` is.
    pub fn bit(self) -> u8 {
        1 << (self.value() - 1)
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "Off",
            Mode::Cancel => "Noise Cancellation",
            Mode::Transparent => "Transparency",
            Mode::Adaptive => "Adaptive",
        }
    }
}

// ---- What can be said to them ------------------------------------------------------------------------

/// The first thing to say. Before that, they answer nothing.
pub const HELLO: [u8; 16] = [0, 0, 4, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// That this is somebody who knows about Adaptive and the like.
pub const ABLE: [u8; 14] = [4, 0, 4, 0, 0x4D, 0, 0xFF, 0, 0, 0, 0, 0, 0, 0];
/// A request for the keys to its broadcasts.
pub const KEYS: [u8; 8] = [4, 0, 4, 0, 0x30, 0, 5, 0];
/// Have it send its microphone beside the music, and stop that.
pub const LISTEN: [u8; 19] = [4, 0, 4, 0, 0x58, 0, 0, 0, 9, 0, 0, 1, 0x82, 0, 0, 0, 4, 0x96, 0];
pub const LISTEN_NO_MORE: [u8; 12] = [4, 0, 4, 0, 0x58, 0, 0, 0, 2, 0, 3, 1];

fn packet(about: u16, body: &[u8]) -> Vec<u8> {
    let mut p = HEAD.to_vec();
    p.extend(about.to_le_bytes());
    p.extend(body);
    p
}

/// A request to be told of everything from now on.
pub fn keep_posted(worn: bool) -> Vec<u8> {
    packet(0x0F, &[0xFF, 0xFF, if worn { 0xFF } else { 0xFD }, 0xFF])
}

pub fn set(which: u8, to: [u8; 2]) -> Vec<u8> {
    packet(0x09, &[which, to[0], to[1], 0, 0])
}

/// How they write down yes and no.
pub fn yes(on: bool) -> u8 {
    if on {
        1
    } else {
        2
    }
}

/// Names are at most 32 bytes long here, which no part of a letter may be lost to.
pub fn rename(name: &str) -> Option<Vec<u8>> {
    let mut n = name.trim();
    while n.len() > 32 {
        n = &n[..n.char_indices().next_back()?.0];
    }
    let n = n.trim_end();
    (!n.is_empty()).then(|| {
        let mut b = vec![1, n.len() as u8, 0];
        b.extend(n.as_bytes());
        packet(0x1A, &b)
    })
}

/// Low, middle and high, each from 0 to 100, with 50 as it is meant to be.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Equalizer {
    pub on: bool,
    pub bands: [u8; 3],
}

impl Default for Equalizer {
    fn default() -> Self {
        Equalizer { on: false, bands: [50; 3] }
    }
}

pub fn equalizer(e: &Equalizer) -> Vec<u8> {
    let b = e.bands.map(|b| b.min(100));
    packet(0x63, &[5, 0, 1, if e.on { 2 } else { 1 }, b[0], b[1], b[2]])
}

/// Its own record of Media Assist, with nothing changed but what it is for.
pub fn assist(record: &[u8], calls: bool, media: bool) -> Option<Vec<u8>> {
    let mut b = record.to_vec();
    *b.get_mut(4)? = yes(calls);
    *b.get_mut(5)? = yes(media);
    Some(packet(0x53, &b))
}

/// Have it tell how the head is held, or stop that.
pub fn head(on: bool) -> Vec<u8> {
    let start = [0, 0, 0x10, 0, 0x10, 0, 0x08, 0xA1, 0x02, 0x42, 0x0B, 0x08, 0x0E, 0x10, 0x02, 0x1A, 5, 1, 0x40, 0x9C, 0, 0];
    let stop = [0, 0, 0x10, 0, 0x11, 0, 0x08, 0x7E, 0x10, 2, 0x42, 0x0B, 0x08, 0x4E, 0x10, 2, 0x1A, 5, 1, 0, 0, 0, 0];
    packet(0x17, if on { &start } else { &stop })
}

/// What it takes to have the heart rate measured: packets, and how long to wait after each.
pub fn heart(on: bool, round: u8) -> Vec<(Vec<u8>, f64)> {
    let stream = |n: u8, service: u8| {
        let period: u32 = if on { 1_000_000 } else { 0 };
        let mut b = vec![0, 0, 0x10, 0, 0x11, 0, 8, n & 0x7F, 0x10, 2, 0x42, 0x0B, 8, service, 0x10, 2, 0x1A, 5, 1];
        b.extend(period.to_le_bytes());
        packet(0x17, &b)
    };
    let hello = |service: u8| [0, 0, service, 0, 1, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0].to_vec();
    let able = |service: u8| vec![4, 0, service, 0, 1, 0, 0];
    let mut out = vec![];
    if on {
        out = vec![(hello(0), 0.18), (able(0), 0.22), (hello(4), 0.18), (able(4), 0.22), (set(0x30, [1, 0]), 0.12)];
    }
    out.extend([(stream(round, 0x54), 0.12), (stream(round.wrapping_add(1), 0x13), 0.0)]);
    out
}

// ---- What they say -----------------------------------------------------------------------------------

/// Which battery a level is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Left,
    Right,
    Case,
    Whole,
}

/// What it says of itself once it is connected.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct About {
    pub name: String,
    pub number: String,
    pub firmware: String,
    /// Of the case or the whole, the left one and the right one.
    pub serials: [String; 3],
}

impl About {
    pub fn model(&self) -> Option<&'static Model> {
        by_number(&self.number)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Once,
    Twice,
    Thrice,
    Hold,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said<'a> {
    /// None for a part that is not there at the moment.
    Levels(Vec<(Part, Option<Level>)>),
    /// Of the one that is in charge, and of the other. None if it is only just being moved.
    Places([Option<Place>; 2]),
    /// Whether the left one is in charge.
    Leads(bool),
    Set(u8, [u8; 2]),
    About(About),
    /// Somebody who wears them speaks. 1 and 2 are for the start of it, and more means that it ends.
    Speaking(u8),
    /// A press that was left to the computer, and whether it was on the left.
    Pressed(Press, bool),
    Equalizer(Equalizer),
    /// The whole record, to be given back the same way.
    Assist(&'a [u8]),
    Keys(Option<Keys>),
    /// How the head is held, in degrees: to the side, and up.
    Head([f32; 2]),
    Heart(u8),
    /// Pieces of sound from its microphone, each with its time.
    Sound(Vec<(u32, &'a [u8])>),
    /// What its microphone is used for: for calls, and for us.
    Listens(bool, bool),
}

pub fn read(p: &[u8]) -> Option<Said<'_>> {
    if p.len() < 7 || p[..4] != HEAD {
        return None;
    }
    let b = &p[6..];
    Some(match u16::from_le_bytes([p[4], p[5]]) {
        0x04 => Said::Levels(levels(b)),
        0x06 if b.len() >= 2 => Said::Places([place(b[0]), place(b[1])]),
        0x08 if matches!(b[0], 1 | 2) => Said::Leads(b[0] == 1),
        0x09 if b.len() >= 2 => Said::Set(b[0], [b[1], b.get(2).copied().unwrap_or(0)]),
        0x0E if p.len() == 13 => Said::Listens(b[6] & 1 != 0, b[6] & 0x20 != 0),
        0x17 => heart_rate(b).map(Said::Heart).or_else(|| posture(p).map(Said::Head))?,
        0x19 if b.len() >= 2 => {
            let kind = match b[0] {
                5 => Press::Once,
                6 => Press::Twice,
                7 => Press::Thrice,
                8 => Press::Hold,
                _ => return None,
            };
            Said::Pressed(kind, b[1] == 1)
        }
        0x1D if b.len() > 5 => Said::About(about(&b[5..])),
        0x31 => Said::Keys(keys(b)),
        0x4B if b.len() >= 4 => Said::Speaking(b[3]),
        0x53 if b.len() == 134 && b[..3] == [0x84, 0, 2] && b[3..6].iter().all(|v| *v <= 2) => Said::Assist(b),
        0x58 if b.len() > 16 && b[0] == 1 && b[1] == 0 => Said::Sound(sound(&b[16..])),
        0x63 if b.len() >= 7 => Said::Equalizer(Equalizer { on: b[3] == 2, bands: [b[4], b[5], b[6]].map(|v| v.min(100)) }),
        _ => return None,
    })
}

fn levels(b: &[u8]) -> Vec<(Part, Option<Level>)> {
    let one = |c: &[u8]| {
        let part = match c[0] {
            1 => Part::Whole,
            2 => Part::Right,
            4 => Part::Left,
            8 => Part::Case,
            _ => return None,
        };
        // A level of 255 or a state of 4 means that it is not within reach.
        let level = (c[2] != 0xFF && c[3] != 4).then(|| Level { percent: c[2].min(100), charging: matches!(c[3], 1 | 5) });
        Some((part, level))
    };
    b[1..].chunks_exact(5).take(b[0] as usize).filter_map(one).collect()
}

fn place(v: u8) -> Option<Place> {
    Some(match v {
        0 => Place::Ear,
        1 => Place::Out,
        2 => Place::Case,
        4 => return None,
        _ => Place::Unknown,
    })
}

fn about(b: &[u8]) -> About {
    let mut v = b.split(|c| *c == 0).map(|s| String::from_utf8_lossy(s).trim().to_string());
    let mut next = || v.next().unwrap_or_default();
    let (name, number, _, serial, firmware) = (next(), next(), next(), next(), next());
    let (_, _, _, left, right) = (next(), next(), next(), next(), next());
    About { name, number, firmware, serials: [serial, left, right] }
}

fn keys(b: &[u8]) -> Option<Keys> {
    let (mut own, mut levels) = (None, None);
    let mut rest = &b[1..];
    for _ in 0..b[0] {
        let (head, more) = rest.split_at_checked(4)?;
        let (key, more) = more.split_at_checked(u16::from_le_bytes([head[2], head[3]]) as usize)?;
        match u16::from_le_bytes([head[0], head[1]]) {
            1 => own = key.try_into().ok(),
            4 => levels = key.try_into().ok(),
            _ => {}
        }
        rest = more;
    }
    Some(Keys { own: own?, levels: levels? })
}

fn sound(mut b: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = vec![];
    while let Some((h, more)) = b.split_at_checked(5) {
        let Some((piece, more)) = more.split_at_checked(h[4] as usize).filter(|p| !p.0.is_empty()) else { break };
        out.push((u32::from_le_bytes([h[0], h[1], h[2], h[3]]), piece));
        b = more;
    }
    out
}

fn posture(p: &[u8]) -> Option<[f32; 2]> {
    if p.len() < 70 || p[8] != 0x10 {
        return None;
    }
    let at = |i: usize| i16::from_le_bytes([p[i], p[i + 1]]) as f32;
    let (a, b) = (at(45), at(47));
    Some([(a - b) / 64000.0 * 180.0, (a + b) / 64000.0 * 180.0])
}

/// A reading is buried a few layers deep in a message with numbered fields, one inside the other.
fn heart_rate(b: &[u8]) -> Option<u8> {
    if b.len() < 6 || b[2] != 0x10 || b[3] != 0 {
        return None;
    }
    let all = fields(b.get(6..6 + u16::from_le_bytes([b[4], b[5]]) as usize)?)?;
    if !all.iter().any(|f| f.0 == 2 && matches!(f.1, 1 | 3)) {
        return None;
    }
    all.iter().find_map(|f| sensor(f.2, 0))
}

type Field<'a> = (u64, u64, &'a [u8]);

fn sensor(b: &[u8], deep: u32) -> Option<u8> {
    let all = fields(b).filter(|_| deep < 4)?;
    let heart = all.iter().any(|f| f.0 == 1 && matches!(f.1, 19 | 20 | 84) && f.2.is_empty());
    let here = heart.then(|| all.iter().filter(|f| f.0 == 3).find_map(|f| reading(f.2, 0))).flatten();
    here.or_else(|| all.iter().find_map(|f| sensor(f.2, deep + 1)))
}

fn reading(b: &[u8], deep: u32) -> Option<u8> {
    let end: [u8; 3] = b.get(15..18).and_then(|e| e.try_into().ok()).unwrap_or_default();
    let known = matches!(end, [0x10, 0, 0 | 0x80] | [0x20, 0 | 0x80, 0] | [0x20, 2 | 0x82, 0x80]);
    // One that the sensor is not sure of is none.
    if b.len() == 18 && known && (30..=220).contains(&b[1]) && b[2] >= 0x80 {
        return Some(b[1]);
    }
    fields(b).filter(|_| deep < 3)?.iter().find_map(|f| reading(f.2, deep + 1))
}

/// The fields of such a message: number, value if it is one, and content if it has any. None if it is none.
fn fields(mut b: &[u8]) -> Option<Vec<Field<'_>>> {
    fn number(b: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let (c, rest) = b.split_first()?;
            *b = rest;
            v |= ((c & 0x7f) as u64).checked_shl(7 * i)?;
            if c & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = vec![];
    while !b.is_empty() && out.len() < 96 {
        let k = number(&mut b)?;
        let (n, mut v, mut inner) = (k >> 3, 0, &b[..0]);
        let long = match k & 7 {
            0 => {
                v = number(&mut b)?;
                0
            }
            1 => 8,
            2 => number(&mut b)? as usize,
            5 => 4,
            _ => return None,
        };
        let (body, rest) = b.split_at_checked(long)?;
        if k & 7 == 2 {
            inner = body;
        }
        b = rest;
        if n == 0 {
            return None;
        }
        out.push((n, v, inner));
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }

    #[test]
    fn what_is_said_looks_as_it_is_written_down() {
        assert_eq!(set(set::MODE, [3, 0]), hex("04 00 04 00 09 00 0D 03 00 00 00"));
        assert_eq!(set(set::AWARE, [yes(false), 0]), hex("04 00 04 00 09 00 28 02 00 00 00"));
        assert_eq!(keep_posted(true), hex("04 00 04 00 0F 00 FF FF FF FF"));
        assert_eq!(keep_posted(false)[8], 0xFD);
        assert_eq!(rename(" Pods ").unwrap(), hex("04 00 04 00 1A 00 01 04 00 50 6F 64 73"));
        assert_eq!(rename("  "), None);
        let long = rename(&"ä".repeat(40)).unwrap();
        assert_eq!((long[7], long.len()), (32, 41), "only whole letters");
        assert_eq!(equalizer(&Equalizer { on: true, bands: [60, 50, 120] }), hex("04 00 04 00 63 00 05 00 01 02 3C 32 64"));
        assert_eq!(head(true), hex("04 00 04 00 17 00 00 00 10 00 10 00 08 A1 02 42 0B 08 0E 10 02 1A 05 01 40 9C 00 00"));
        let h = heart(true, 1);
        assert_eq!(h.len(), 7);
        assert_eq!(h[4].0, hex("04 00 04 00 09 00 30 01 00 00 00"));
        assert_eq!(h[5].0, hex("04 00 04 00 17 00 00 00 10 00 11 00 08 01 10 02 42 0B 08 54 10 02 1A 05 01 40 42 0F 00"));
        assert_eq!(heart(false, 1).len(), 2);
    }

    #[test]
    fn modes() {
        for m in Mode::ALL {
            assert_eq!(Mode::from(m.value()), Some(m));
        }
        assert_eq!(Mode::from(0), None);
        assert_eq!(Mode::ALL.iter().map(|m| m.bit()).sum::<u8>(), 15);
        assert_eq!((Mode::Cancel.bit(), Mode::Adaptive.bit()), (2, 8));
    }

    #[test]
    fn levels_of_every_part() {
        let p = hex("04 00 04 00 04 00 03 02 01 64 02 01 04 01 63 01 01 08 01 11 02 01");
        let l = |percent, charging| Some(Level { percent, charging });
        let want = vec![(Part::Right, l(100, false)), (Part::Left, l(99, true)), (Part::Case, l(17, false))];
        assert_eq!(read(&p), Some(Said::Levels(want)));
        // The case is not within reach.
        let p = hex("04 00 04 00 04 00 02 04 01 50 02 01 08 01 00 04 01");
        assert_eq!(read(&p), Some(Said::Levels(vec![(Part::Left, l(80, false)), (Part::Case, None)])));
        assert_eq!(read(&hex("04 00 04 00 04 00 01 01 01 48 02 01")), Some(Said::Levels(vec![(Part::Whole, l(72, false))])));
        // One that was cut off.
        assert_eq!(read(&hex("04 00 04 00 04 00 03 02 01 64")), Some(Said::Levels(vec![])));
    }

    #[test]
    fn where_they_are_and_what_is_set() {
        assert_eq!(read(&hex("04 00 04 00 06 00 00 02")), Some(Said::Places([Some(Place::Ear), Some(Place::Case)])));
        assert_eq!(read(&hex("04 00 04 00 06 00 04 01")), Some(Said::Places([None, Some(Place::Out)])));
        assert_eq!(read(&hex("04 00 04 00 08 00 02")), Some(Said::Leads(false)));
        assert_eq!(read(&hex("04 00 04 00 09 00 2C 01 02 00 00")), Some(Said::Set(set::HEARING_AID, [1, 2])));
        assert_eq!(read(&hex("04 00 04 00 4B 00 02 00 01 01")), Some(Said::Speaking(1)));
        assert_eq!(read(&hex("04 00 04 00 19 00 08 01")), Some(Said::Pressed(Press::Hold, true)));
        assert_eq!(read(&hex("04 00 04 00 0E 00 00 00 00 00 00 00 20")), Some(Said::Listens(false, true)));
        let e = Equalizer { on: true, bands: [70, 50, 40] };
        assert_eq!(read(&equalizer(&e)), Some(Said::Equalizer(e)));
        assert_eq!(read(&hex("01 00 04 00 00 00 01 00 03 00 00 00 00 00 00 00")), None, "only a greeting");
        assert_eq!(read(&[]), None);
    }

    #[test]
    fn who_it_is() {
        // As it is written down in the documentation.
        let p = hex("040004001d0002d5000400416972506f64732050726f004133303438004170706c6520496e632e0051584e524848595850360036312e313836\
             383034303030323030303030302e323731330036312e313836383034303030323030303030302e3237313300312e302e3000636f6d2e617070\
             6c652e6163636573736f72792e757064617465722e6170702e3731004859394c5432454632364a59004833504c5748444a32364b30003633353\
             7353300");
        let Some(Said::About(a)) = read(&p) else { panic!() };
        assert_eq!((a.name.as_str(), a.number.as_str()), ("AirPods Pro", "A3048"));
        assert_eq!(a.model().map(|m| m.name), Some("AirPods Pro 2"));
        assert_eq!(a.firmware, "61.1868040002000000.2713");
        assert_eq!(a.serials, ["QXNRHHYXP6", "HY9LT2EF26JY", "H3PLWHDJ26K0"]);
    }

    #[test]
    fn keys_to_its_broadcasts() {
        let p = hex("04000400310002 01001000 000102030405060708090a0b0c0d0e0f 04001000 101112131415161718191a1b1c1d1e1f");
        assert_eq!(read(&p), Some(Said::Keys(Some(super::super::beacon::tests::KEYS))));
        assert_eq!(read(&p[..30]), Some(Said::Keys(None)), "cut off");
        assert_eq!(read(&hex("04000400310001 01001000 000102030405060708090a0b0c0d0e0f")), Some(Said::Keys(None)), "only one");
    }

    #[test]
    fn media_assist_goes_back_as_it_came() {
        let mut p = hex("04000400530084000201 02 02");
        p.extend((0..32).flat_map(|i| (i as f32).to_le_bytes()));
        let Some(Said::Assist(r)) = read(&p) else { panic!() };
        let q = assist(r, true, false).unwrap();
        assert_eq!((q[10], q[11]), (1, 2));
        assert_eq!((&q[..10], &q[12..]), (&p[..10], &p[12..]));
        assert_eq!(read(&p[..100]), None);
    }

    #[test]
    fn sound_comes_in_pieces_with_their_times() {
        let mut p = hex("04 00 04 00 58 00 01 00");
        p.resize(22, 0);
        p.extend(hex("E8 03 00 00 03 01 02 03 9C 04 00 00 02 04 05"));
        assert_eq!(read(&p), Some(Said::Sound(vec![(1000, &[1, 2, 3][..]), (1180, &[4, 5][..])])));
        p.extend(hex("50 05 00 00 09 01"));
        assert_eq!(read(&p).map(|s| matches!(s, Said::Sound(v) if v.len() == 2)), Some(true), "the last one was cut off");
    }

    #[test]
    fn how_the_head_is_held() {
        let mut p = hex("04 00 04 00 17 00 00 00 10 00");
        p.resize(80, 0);
        p[45..47].copy_from_slice(&(3000i16 + 1000).to_le_bytes());
        p[47..49].copy_from_slice(&(3000i16 - 1000).to_le_bytes());
        let Some(Said::Head([side, up])) = read(&p) else { panic!() };
        assert!((side - 5.625).abs() < 0.01 && (up - 16.875).abs() < 0.01, "{side} {up}");
    }

    /// The heart rate as it is wrapped up on the way.
    pub fn beats(bpm: u8, sure: u8) -> Vec<u8> {
        let wrap = |n: u8, b: &[u8]| [&[n << 3 | 2, b.len() as u8][..], b].concat();
        let mut r = vec![1, bpm, sure];
        r.resize(18, 0);
        r[15..].copy_from_slice(&[0x20, 0, 0]);
        let inner = [&[8, 84][..], &wrap(3, &r)].concat();
        let m = [&[8, 5, 16, 1][..], &wrap(8, &inner)].concat();
        packet(0x17, &[&[0, 0, 0x10, 0, m.len() as u8, 0][..], &m].concat())
    }

    #[test]
    fn heart_rates() {
        assert_eq!(read(&beats(72, 0xC0)), Some(Said::Heart(72)));
        assert_eq!(read(&beats(72, 0x10)), None, "not sure of it");
        assert_eq!(read(&beats(250, 0xC0)), None, "nobody's");
        let b = beats(72, 0xC0);
        for n in 0..b.len() {
            let _ = read(&b[..n]);
        }
    }

    #[test]
    fn nonsense_does_no_harm() {
        let mut x = 7u32;
        for n in 0..4000 {
            let mut p = HEAD.to_vec();
            p.extend((0..n % 150).map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                (x >> 24) as u8
            }));
            if p.len() > 5 {
                p[4] = [4, 6, 8, 9, 0x0E, 0x17, 0x19, 0x1D, 0x31, 0x4B, 0x53, 0x58, 0x63][n % 13];
                p[5] = 0;
            }
            let _ = read(&p);
        }
    }
}
