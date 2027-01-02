//! Tells the words of a Japanese text apart, which is written without spaces.
//!
//! Most signs can be read in several ways. A dictionary knows the words, how common they are and how well two of them go
//! together, and the cheapest way through a sentence is nearly always the right one. This is how MeCab does it, and these
//! are its files.

use std::path::Path;

/// A word, and what the dictionary says about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// How it is spoken, in katakana. Nothing for a word that is not in the dictionary.
    pub spoken: String,
    /// What kind of word it is, in the words of the dictionary.
    pub kind: String,
}

/// One of its files: a tree of all words, and what belongs to each.
struct Lexicon {
    data: Vec<u8>,
    /// Where the words begin, and what is said about them.
    tokens: usize,
    about: usize,
}

const HEAD: usize = 72;

impl Lexicon {
    fn new(data: Vec<u8>) -> Option<Lexicon> {
        let n = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
        // It says how long it is, and how it is written.
        let whole = n(0)? as u32 ^ 0xef71_8f77 == data.len() as u32 && n(4)? == 102;
        let letters = String::from_utf8_lossy(data.get(40..HEAD)?).to_lowercase();
        let (tree, words, about) = (n(24)?, n(28)?, n(32)?);
        let fits = HEAD + tree + words + about <= data.len();
        (whole && fits && letters.starts_with("utf")).then_some(Lexicon { tokens: HEAD + tree, about: HEAD + tree + words, data })
    }

    fn unit(&self, i: usize) -> Option<(i32, u32)> {
        let at = HEAD + i * 8;
        let b = self.data.get(at..at + 8).filter(|_| at + 8 <= self.tokens)?;
        Some((i32::from_le_bytes(b[..4].try_into().ok()?), u32::from_le_bytes(b[4..].try_into().ok()?)))
    }

    /// Every word that this begins with: how long it is, and which entries there are for it.
    fn begins(&self, key: &[u8]) -> Vec<(usize, i32)> {
        let mut out = vec![];
        let Some((mut base, _)) = self.unit(0) else { return out };
        for i in 0..=key.len() {
            // An entry ends here.
            if let Some((n, check)) = self.unit(base as usize) {
                if check == base as u32 && n < 0 {
                    out.push((i, -n - 1));
                }
            }
            let Some(c) = key.get(i) else { break };
            match self.unit(base as usize + *c as usize + 1) {
                Some((next, check)) if check == base as u32 => base = next,
                _ => break,
            }
        }
        out
    }

    /// The entries that one of those numbers stands for: what goes before and after it, its cost and where more is said.
    fn entries(&self, n: i32) -> impl Iterator<Item = (u16, u16, i16, usize)> + '_ {
        let (from, many) = ((n >> 8) as usize, (n & 0xff) as usize);
        (from..from + many).filter_map(move |i| {
            let b = self.data.get(self.tokens + i * 16..self.tokens + i * 16 + 16)?;
            let two = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
            Some((two(0), two(2), two(6) as i16, u32::from_le_bytes(b[8..12].try_into().ok()?) as usize))
        })
    }

    fn about(&self, at: usize) -> String {
        let b = self.data.get(self.about + at..).unwrap_or_default();
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).into_owned()
    }
}

/// What kind of sign something is.
#[derive(Clone, Copy)]
struct Sign(u32);

impl Sign {
    fn kinds(self) -> u32 {
        self.0 & 0x3ffff
    }
    fn usual(self) -> usize {
        (self.0 >> 18 & 0xff) as usize
    }
    fn length(self) -> usize {
        (self.0 >> 26 & 0xf) as usize
    }
    /// All that follow of the same kind may be one word.
    fn group(self) -> bool {
        self.0 >> 30 & 1 == 1
    }
    /// It may be a new word even where the dictionary has one.
    fn always(self) -> bool {
        self.0 >> 31 == 1
    }
}

pub struct Dictionary {
    words: Lexicon,
    /// What to make of words that it does not know, by kind of sign.
    others: Lexicon,
    joints: Vec<u8>,
    many: usize,
    signs: Vec<u8>,
    kinds: Vec<String>,
}

/// A word that may be in a sentence.
struct Node {
    from: usize,
    to: usize,
    after: u16,
    about: (bool, usize),
    cost: i64,
    before: usize,
}

impl Dictionary {
    /// From the folder with its four files.
    pub fn open(dir: &Path) -> Option<Dictionary> {
        let read = |f: &str| std::fs::read(dir.join(f)).ok();
        let (joints, signs) = (read("matrix.bin")?, read("char.bin")?);
        let many = u16::from_le_bytes(joints.get(..2)?.try_into().ok()?) as usize;
        let n = u32::from_le_bytes(signs.get(..4)?.try_into().ok()?) as usize;
        let name = |i: usize| {
            let b = signs.get(4 + i * 32..4 + i * 32 + 32)?;
            Some(String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0)?]).into_owned())
        };
        let kinds = (0..n.min(64)).map(name).collect::<Option<Vec<_>>>()?;
        let (words, others) = (Lexicon::new(read("sys.dic")?)?, Lexicon::new(read("unk.dic")?)?);
        Some(Dictionary { words, others, joints, many, signs, kinds })
    }

    fn sign(&self, c: char) -> Sign {
        let at = 4 + self.kinds.len() * 32 + (c as usize).min(0xfffe) * 4;
        Sign(self.signs.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap())))
    }

    /// How well two words go together: what one is followed by, and the other begins with.
    fn joint(&self, left: u16, right: u16) -> i64 {
        let at = 4 + (left as usize + self.many * right as usize) * 2;
        self.joints.get(at..at + 2).map_or(0, |b| i16::from_le_bytes([b[0], b[1]]) as i64)
    }

    /// The words of a text.
    pub fn read(&self, text: &str) -> Vec<Word> {
        let signs: Vec<(usize, Sign)> = text.char_indices().map(|(i, c)| (i, self.sign(c))).collect();
        let at = |n: usize| signs.get(n).map_or(text.len(), |s| s.0);
        // The first stands for the beginning.
        let mut all = vec![Node { from: 0, to: 0, after: 0, about: (false, 0), cost: 0, before: 0 }];
        let mut ends: Vec<Vec<usize>> = vec![vec![]; text.len() + 1];
        ends[0].push(0);
        for (n, (i, sign)) in signs.iter().enumerate() {
            let here = std::mem::take(&mut ends[*i]);
            if here.is_empty() {
                continue;
            }
            let mut add = |to: usize, (left, right, cost, about): (u16, u16, i16, usize), known: bool| {
                let way = |b: &usize| all[*b].cost + self.joint(all[*b].after, left);
                let Some(before) = here.iter().copied().min_by_key(way) else { return };
                let cost = way(&before) + cost as i64;
                ends[to].push(all.len());
                all.push(Node { from: *i, to, after: right, about: (known, about), cost, before });
            };
            let mut any = false;
            for (long, which) in self.words.begins(&text.as_bytes()[*i..]).into_iter().filter(|w| w.0 > 0) {
                for e in self.words.entries(which) {
                    add(i + long, e, true);
                    any = true;
                }
            }
            if any && !sign.always() {
                continue;
            }
            // New words: as many signs of the same kind as there are, and the first few of those.
            let same = signs[n..].iter().take(24).take_while(|s| s.1.kinds() & sign.kinds() != 0).count().max(1);
            let mut lengths: Vec<usize> = (1..=sign.length().min(same)).collect();
            if sign.group() && !lengths.contains(&same) {
                lengths.push(same);
            }
            if lengths.is_empty() {
                lengths.push(1);
            }
            let kind = self.kinds.get(sign.usual()).map_or("DEFAULT", |k| k.as_str());
            let which = self.others.begins(kind.as_bytes()).into_iter().find(|w| w.0 == kind.len()).map(|w| w.1);
            for e in which.into_iter().flat_map(|w| self.others.entries(w)) {
                lengths.iter().for_each(|l| add(at(n + l), e, false));
            }
        }
        // Back from the end.
        let Some(mut i) = ends[text.len()].iter().copied().min_by_key(|i| all[*i].cost + self.joint(all[*i].after, 0)) else {
            return vec![];
        };
        let mut out = vec![];
        while i != 0 {
            let w = &all[i];
            let about = if w.about.0 { self.words.about(w.about.1) } else { self.others.about(w.about.1) };
            let parts: Vec<&str> = about.split(',').collect();
            let spoken = [8, 7].iter().find_map(|n| parts.get(*n).filter(|p| **p != "*")).unwrap_or(&"");
            out.push(Word {
                text: text[w.from..w.to].into(),
                spoken: spoken.to_string(),
                kind: parts.iter().take(2).copied().collect::<Vec<_>>().join(","),
            });
            i = w.before;
        }
        out.reverse();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_file_is_no_dictionary() {
        for d in [vec![], vec![0; 10], vec![0; 200], vec![0xff; 200]] {
            assert!(Lexicon::new(d).is_none());
        }
        assert!(Dictionary::open(Path::new("/nowhere")).is_none());
    }

    #[test]
    fn words_in_a_small_tree() {
        // "a" and "ab", the way a double array has them: each step goes from a base to base + sign + 1.
        let mut units = vec![(0i32, 0u32); 400];
        let (a, b) = (b'a' as usize, b'b' as usize);
        units[0] = (1, 0);
        units[1 + a + 1] = (150, 1);
        units[150] = (-(1 << 8 | 1) - 1, 150);
        units[150 + b + 1] = (300, 150);
        units[300] = (-(2 << 8 | 1) - 1, 300);
        let mut data = vec![0u8; HEAD];
        units.iter().for_each(|u| data.extend(u.0.to_le_bytes().into_iter().chain(u.1.to_le_bytes())));
        let tree = units.len() * 8;
        data.extend(vec![0u8; 16 * 3]);
        for (at, v) in [(4, 102), (24, tree as u32), (28, 48), (32, 0), (0, 0xef71_8f77 ^ data.len() as u32)] {
            data[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        data[40..45].copy_from_slice(b"utf-8");
        let l = Lexicon::new(data).unwrap();
        assert_eq!(l.begins(b"abc"), [(1, 1 << 8 | 1), (2, 2 << 8 | 1)]);
        assert_eq!(l.begins(b"b"), []);
        assert_eq!(l.entries(1 << 8 | 1).count(), 1);
    }
}
