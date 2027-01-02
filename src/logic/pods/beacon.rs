//! What AirPods broadcast to everybody around while they are in use or their case is open: which model they are,
//! how full they are, whether the lid is open, and whether they are worn.
//!
//! Anybody can read how full they are to the nearest ten percent. To the percent it can only be read with a key
//! that the pair hands out over the control channel, and another key tells whose broadcast it is at all.

use super::{by_id, Model};
use serde::{Deserialize, Serialize};

/// How full one of the batteries is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub charging: bool,
}

/// Where one of the two is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Unknown,
    Ear,
    Out,
    Case,
}

/// All that a broadcast says.
#[derive(Clone, Debug, PartialEq)]
pub struct Beacon {
    pub model: Option<&'static Model>,
    pub id: u16,
    pub left: Option<Level>,
    pub right: Option<Level>,
    pub case: Option<Level>,
    /// For those that only have one battery.
    pub whole: Option<Level>,
    pub lid: bool,
    /// Left and right.
    pub worn: [bool; 2],
    /// At least one is in the case, and both are.
    pub inside: (bool, bool),
    /// They are connected to nobody.
    pub free: bool,
    /// The levels are to the percent, and it is certain who has sent this.
    pub exact: bool,
}

/// Keys of a pair: one to tell its addresses, and one to read its levels.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub own: [u8; 16],
    pub levels: [u8; 16],
}

const LONG: usize = 27;

/// Whether this could be one: what follows after Apple's number in a broadcast from an address that changes.
pub fn is_one(address: u64, random: bool, data: &[u8]) -> bool {
    random && address >> 46 == 1 && data.len() == LONG && data[..3] == [0x07, 0x19, 0x01]
}

/// Whether an address belongs to the pair with this key.
pub fn is_from(own: &[u8; 16], address: u64) -> bool {
    let mut key = *own;
    key.reverse();
    let b = address.to_be_bytes();
    let mut block = [0u8; 16];
    block[13..].copy_from_slice(&b[2..5]);
    Aes::new(&key).seal(&mut block);
    block[13..] == b[5..]
}

pub fn read(data: &[u8], keys: Option<&Keys>) -> Option<Beacon> {
    if data.len() != LONG {
        return None;
    }
    let id = u16::from_le_bytes([data[3], data[4]]);
    let model = by_id(id);
    let (status, pods, rest) = (data[5], data[6], data[7]);
    let left_first = status & 0x20 != 0;
    let tens = |n: u8, charging: bool| (n <= 10).then_some(Level { percent: n * 10, charging });
    let flags = rest >> 4;
    let (low, high) = (pods & 15, pods >> 4);
    let mut b = Beacon {
        model,
        id,
        left: None,
        right: None,
        case: None,
        whole: None,
        lid: data[8] & 0x08 == 0,
        worn: [false; 2],
        inside: (status & 0x54 != 0, status & 0x04 != 0),
        free: data[10] == 0,
        exact: false,
    };
    if model.is_some_and(|m| m.can & super::can::BUDS == 0) {
        b.whole = tens(low, flags & 1 != 0);
        b.worn = [status & 0x02 != 0; 2];
        // These have no lid that could be open.
        (b.lid, b.inside) = (false, (false, false));
    } else {
        let (l, r) = if left_first { ((low, 1), (high, 2)) } else { ((high, 2), (low, 1)) };
        b.left = tens(l.0, flags & l.1 != 0);
        b.right = tens(r.0, flags & r.1 != 0);
        b.case = tens(rest & 15, flags & 4 != 0);
        // The one that speaks says of itself first whether it is worn, unless it does so from the case.
        let (first, second) = (status & 0x02 != 0, status & 0x08 != 0);
        let turned = left_first == (status & 0x40 != 0);
        b.worn = if turned { [second, first] } else { [first, second] };
    }
    if let Some(k) = keys {
        sharpen(&mut b, data, &k.levels, left_first);
    }
    Some(b)
}

/// Put in the levels to the percent, if they agree with the rough ones. Those that do not are not from this pair.
fn sharpen(b: &mut Beacon, data: &[u8], key: &[u8; 16], left_first: bool) {
    let mut p: [u8; 16] = data[11..].try_into().expect("the length has been looked at");
    Aes::new(key).open(&mut p);
    let level = |v: u8| (v & 0x7f <= 100).then_some(Level { percent: v & 0x7f, charging: v & 0x80 != 0 });
    let (l, r) = if left_first { (p[1], p[2]) } else { (p[2], p[1]) };
    let fine = if b.whole.is_some() {
        [(b.whole, p[1..4].iter().find_map(|v| level(*v))), (None, None), (None, None)]
    } else {
        [(b.left, level(l)), (b.right, level(r)), (b.case, level(p[3]))]
    };
    let agree = |(rough, fine): &(Option<Level>, Option<Level>)| Some(rough.as_ref()?.percent.abs_diff(fine.as_ref()?.percent) <= 10);
    let all: Vec<bool> = fine.iter().filter_map(agree).collect();
    if all.is_empty() || all.contains(&false) {
        return;
    }
    b.exact = true;
    let take = |(rough, fine): (Option<Level>, Option<Level>)| rough.and(fine).or(rough);
    if b.whole.is_some() {
        b.whole = take(fine[0]);
    } else {
        (b.left, b.right, b.case) = (take(fine[0]), take(fine[1]), take(fine[2]));
    }
}

// ---- The cipher -------------------------------------------------------------------------------------

/// AES with a key of 128 bits, one block at a time. That is all a broadcast takes, and it is so little that
/// nothing else is worth asking for it.
struct Aes([[u8; 16]; 11]);

fn double(v: u8) -> u8 {
    v << 1 ^ if v & 0x80 != 0 { 0x1b } else { 0 }
}

fn times(a: u8, b: u8) -> u8 {
    let (mut a, mut out) = (a, 0);
    for i in 0..8 {
        if b >> i & 1 != 0 {
            out ^= a;
        }
        a = double(a);
    }
    out
}

/// The substitution and its reverse, which are worked out rather than written down.
fn boxes() -> &'static ([u8; 256], [u8; 256]) {
    static B: std::sync::OnceLock<([u8; 256], [u8; 256])> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let (mut s, mut back) = ([0u8; 256], [0u8; 256]);
        // `p` goes through every number but 0, and `q` is always what gives 1 together with it.
        let (mut p, mut q) = (1u8, 1u8);
        loop {
            p ^= double(p);
            q = times(q, 0xf6);
            s[p as usize] = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
            if p == 1 {
                break;
            }
        }
        s[0] = 0x63;
        for (i, v) in s.iter().enumerate() {
            back[*v as usize] = i as u8;
        }
        (s, back)
    })
}

impl Aes {
    fn new(key: &[u8; 16]) -> Aes {
        let s = &boxes().0;
        let mut k = [[0u8; 16]; 11];
        k[0] = *key;
        let mut round = 1u8;
        for i in 1..11 {
            let p = k[i - 1];
            for c in 0..4 {
                for r in 0..4 {
                    let before =
                        if c == 0 { s[p[12 + (r + 1) % 4] as usize] ^ if r == 0 { round } else { 0 } } else { k[i][c * 4 - 4 + r] };
                    k[i][c * 4 + r] = p[c * 4 + r] ^ before;
                }
            }
            round = double(round);
        }
        Aes(k)
    }

    fn mix(b: &mut [u8; 16], by: [u8; 4]) {
        for c in b.chunks_exact_mut(4) {
            let v = [c[0], c[1], c[2], c[3]];
            for (r, out) in c.iter_mut().enumerate() {
                *out = (0..4).fold(0, |t, i| t ^ times(v[i], by[(i + 4 - r) % 4]));
            }
        }
    }

    fn add(b: &mut [u8; 16], k: &[u8; 16]) {
        b.iter_mut().zip(k).for_each(|(b, k)| *b ^= k);
    }

    fn seal(&self, b: &mut [u8; 16]) {
        let s = &boxes().0;
        Aes::add(b, &self.0[0]);
        for i in 1..11 {
            let v = *b;
            (0..16).for_each(|n| b[n] = s[v[(n + 4 * (n % 4)) % 16] as usize]);
            if i < 10 {
                Aes::mix(b, [2, 3, 1, 1]);
            }
            Aes::add(b, &self.0[i]);
        }
    }

    fn open(&self, b: &mut [u8; 16]) {
        let s = &boxes().1;
        for i in (1..11).rev() {
            Aes::add(b, &self.0[i]);
            if i < 10 {
                Aes::mix(b, [14, 11, 13, 9]);
            }
            let v = *b;
            (0..16).for_each(|n| b[(n + 4 * (n % 4)) % 16] = s[v[n] as usize]);
        }
        Aes::add(b, &self.0[0]);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }

    fn block(s: &str) -> [u8; 16] {
        hex(s).try_into().unwrap()
    }

    pub const KEYS: Keys = Keys {
        own: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        levels: [16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31],
    };

    /// A broadcast with these levels, as a pair with those keys sends it.
    pub fn sent(id: u16, status: u8, pods: u8, rest: u8, lid: u8, fine: [u8; 3]) -> Vec<u8> {
        let mut d = vec![7, 0x19, 1, id as u8, (id >> 8) as u8, status, pods, rest, lid, 0, 4];
        let mut p = [0x5a; 16];
        p[..4].copy_from_slice(&[1, fine[0], fine[1], fine[2]]);
        Aes::new(&KEYS.levels).seal(&mut p);
        d.extend(p);
        d
    }

    #[test]
    fn the_cipher_does_what_its_standard_says() {
        let a = Aes::new(&block("000102030405060708090a0b0c0d0e0f"));
        let mut b = block("00112233445566778899aabbccddeeff");
        a.seal(&mut b);
        assert_eq!(b, block("69c4e0d86a7b0430d8cdb78070b4c55a"));
        a.open(&mut b);
        assert_eq!(b, block("00112233445566778899aabbccddeeff"));
        let a = Aes::new(&block("2b7e151628aed2a6abf7158809cf4f3c"));
        let mut b = block("3243f6a8885a308d313198a2e0370734");
        a.seal(&mut b);
        assert_eq!(b, block("3925841d02dc09fbdc118597196a0b32"));
    }

    #[test]
    fn addresses_are_told_by_their_key() {
        // From the Bluetooth specification: a hash of 0x0dfbaa for 0x708194 with this key.
        let own = {
            let mut k = block("ec0234a357c8ad05341010a60a397d9b");
            k.reverse();
            k
        };
        assert!(is_from(&own, 0x7081_940d_fbaa));
        assert!(!is_from(&own, 0x7081_940d_fbab));
        assert!(!is_from(&KEYS.own, 0x7081_940d_fbaa));
        // And one that the simulated pair of the tests makes.
        assert!(is_from(&KEYS.own, 0x4000_0365_e8b8));
    }

    #[test]
    fn only_those_of_a_pair_in_use_count() {
        let d = sent(0x2024, 0x65, 0x98, 0x06, 0x31, [83, 91, 64]);
        assert!(is_one(0x4000_0365_e8b8, true, &d));
        assert!(!is_one(0x4000_0365_e8b8, false, &d), "not an address that changes");
        assert!(!is_one(0xc000_0365_e8b8, true, &d), "one that never does");
        assert!(!is_one(0x4000_0365_e8b8, true, &d[..26]));
        assert!(!is_one(0x4000_0365_e8b8, true, &[&[0x10][..], &d[1..]].concat()), "something else of Apple's");
    }

    #[test]
    fn a_case_that_was_just_opened() {
        let d = hex("0719012420659806310004edc36046889ad3ca3212fc15dfcaf950");
        let b = read(&d, None).unwrap();
        assert_eq!(b.model.map(|m| m.name), Some("AirPods Pro 2"));
        let l = |percent, charging| Some(Level { percent, charging });
        assert_eq!((b.left, b.right, b.case, b.whole), (l(80, false), l(90, false), l(60, false), None));
        assert!(b.lid && b.inside == (true, true) && b.worn == [false, false] && !b.exact);
        let b = read(&d, Some(&KEYS)).unwrap();
        assert_eq!((b.left, b.right, b.case, b.exact), (l(83, false), l(91, false), l(64, false), true));
    }

    #[test]
    fn which_is_which_depends_on_who_speaks() {
        let l = |percent, charging| Some(Level { percent, charging });
        // The left one speaks, and the right one is charging in the case.
        let b = read(&sent(0x2024, 0x33, 0x98, 0x26, 0x31, [83, 0x80 | 91, 64]), Some(&KEYS)).unwrap();
        assert_eq!((b.left, b.right), (l(83, false), l(91, true)));
        assert_eq!((b.worn, b.inside), ([true, false], (true, false)));
        // The right one speaks: everything is the other way around.
        let b = read(&sent(0x2024, 0x13, 0x89, 0x26, 0x31, [91, 0x80 | 83, 64]), Some(&KEYS)).unwrap();
        assert_eq!((b.left, b.right), (l(83, true), l(91, false)));
        assert_eq!(b.worn, [false, true]);
        // The left one speaks from the case, while the right one is worn.
        let b = read(&sent(0x2024, 0x73, 0x98, 0x16, 0x31, [0x80 | 83, 91, 64]), Some(&KEYS)).unwrap();
        assert_eq!(b.worn, [false, true]);
    }

    #[test]
    fn levels_that_contradict_each_other_are_somebody_elses() {
        let d = sent(0x2024, 0x65, 0x98, 0x06, 0x31, [40, 91, 64]);
        let b = read(&d, Some(&KEYS)).unwrap();
        assert!(!b.exact && b.left == Some(Level { percent: 80, charging: false }));
        let other = Keys { levels: [9; 16], ..KEYS };
        assert!(!read(&sent(0x2024, 0x65, 0x98, 0x06, 0x31, [83, 91, 64]), Some(&other)).unwrap().exact);
        // What is not known is left out, and does not speak against the rest.
        let b = read(&sent(0x2024, 0x21, 0xf8, 0x0f, 0x39, [83, 0xff, 0xff]), Some(&KEYS)).unwrap();
        assert_eq!((b.left.map(|l| l.percent), b.right, b.case, b.exact), (Some(83), None, None, true));
    }

    #[test]
    fn headphones_have_one_battery_and_no_lid() {
        let b = read(&sent(0x201f, 0x23, 0xf7, 0x1f, 0x31, [0xff, 0x80 | 72, 0xff]), Some(&KEYS)).unwrap();
        assert_eq!(b.whole, Some(Level { percent: 72, charging: true }));
        assert!(!b.lid && b.left.is_none() && b.worn == [true, true]);
    }
}
