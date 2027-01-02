//! The natural voice speaks sounds, not letters. How English sounds is known to its engine. For the other languages that
//! it speaks, that is worked out here and by another program, in the way that the voice has learned them.

use super::kana;
use super::tongues::Tongue;
use std::collections::HashMap;

/// Where the sounds of a language come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// The voice's own engine.
    Engine,
    /// The program espeak-ng, by its name for the language.
    Espeak(&'static str),
    /// Dictionaries that say how each sign is read.
    Pinyin,
    Kana,
}

/// A language that the natural voice speaks: as Windows begins its name, the voice for it, and where its sounds come from.
pub const ALL: [(&str, &str, From); 8] = [
    ("en", "af_heart", From::Engine),
    ("es", "ef_dora", From::Espeak("es")),
    ("fr", "ff_siwis", From::Espeak("fr-fr")),
    ("hi", "hf_alpha", From::Espeak("hi")),
    ("it", "if_sara", From::Espeak("it")),
    ("pt", "pf_dora", From::Espeak("pt-br")),
    ("ja", "jf_alpha", From::Kana),
    ("zh", "zf_xiaoxiao", From::Pinyin),
];

/// The voice for a language, if it speaks that one.
pub fn speaks(tongue: Tongue) -> Option<(&'static str, From)> {
    tongue.iter().find_map(|t| ALL.iter().find(|a| t.starts_with(a.0))).map(|a| (a.1, a.2))
}

// ---- Pauses ---------------------------------------------------------------------------------------

/// A part of a sentence: words that are spoken in one go, or what is between them.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Words(String),
    Marks(String),
}

/// What the voice knows for a mark. Nothing if it does not know it.
fn mark(c: char) -> Option<char> {
    Some(match c {
        ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '\u{201c}' | '\u{201d}' | '\u{2014}' | '\u{2026}' => c,
        '\u{ab}' | '\u{201e}' | '\u{300c}' | '\u{300e}' | '\u{300a}' => '\u{201c}',
        '\u{bb}' | '\u{300d}' | '\u{300f}' | '\u{300b}' => '\u{201d}',
        '"' => '"',
        '\u{2013}' => '\u{2014}',
        '\u{3001}' | '\u{ff0c}' => ',',
        '\u{3002}' | '\u{ff0e}' | '\u{964}' | '\u{965}' => '.',
        '\u{ff1b}' => ';',
        '\u{ff1a}' => ':',
        '\u{ff01}' => '!',
        '\u{ff1f}' => '?',
        '\u{ff08}' | '\u{3010}' => '(',
        '\u{ff09}' | '\u{3011}' => ')',
        _ => return None,
    })
}

/// Whether this is the kind of sign that is a mark wherever it stands. The others are a part of "3.5" and "9:30".
fn always(c: char) -> bool {
    !matches!(c, '.' | ',' | ':' | '\u{ff0e}')
}

/// Take a text apart where a voice would pause.
pub fn pieces(text: &str) -> Vec<Piece> {
    let all: Vec<char> = text.chars().collect();
    let (mut out, mut words, mut marks) = (vec![], String::new(), String::new());
    for (i, c) in all.iter().enumerate() {
        let next = all.get(i + 1).copied().unwrap_or(' ');
        let alone = next.is_whitespace() || mark(next).is_some();
        // They turn a sentence on its head in Spanish, and are not heard.
        let gone = matches!(c, '\u{bf}' | '\u{a1}');
        let dash = *c == '-' && alone && i > 0 && all[i - 1].is_whitespace();
        let m = mark(*c).filter(|_| always(*c) || alone).or(dash.then_some('\u{2014}'));
        if let Some(m) = m {
            if !words.trim().is_empty() {
                out.push(Piece::Words(std::mem::take(&mut words).trim().to_string()));
            }
            words.clear();
            marks.push(m);
        } else if c.is_whitespace() && words.is_empty() {
            if !marks.is_empty() {
                marks.push(' ');
            }
        } else if !gone {
            if !marks.is_empty() {
                out.push(Piece::Marks(std::mem::take(&mut marks)));
            }
            words.push(if c.is_whitespace() { ' ' } else { *c });
        }
    }
    if !words.trim().is_empty() {
        out.push(Piece::Words(words.trim().to_string()));
    }
    if !marks.is_empty() {
        out.push(Piece::Marks(marks));
    }
    out
}

/// Put it together again, with `sounds` in place of the words.
pub fn together(all: &[Piece], sounds: &[String]) -> String {
    let (mut out, mut sounds) = (String::new(), sounds.iter());
    for p in all {
        match p {
            Piece::Words(_) => {
                if !out.is_empty() && !out.ends_with([' ', '(', '\u{201c}', '"']) {
                    out.push(' ');
                }
                out += sounds.next().map_or("", |s| s.trim());
            }
            Piece::Marks(m) => {
                for c in m.chars().filter(|c| *c != ' ') {
                    // An opening one belongs to what comes after it.
                    let opens = matches!(c, '(' | '\u{201c}' | '\u{2014}');
                    if opens && !out.is_empty() && !out.ends_with([' ', '(']) {
                        out.push(' ');
                    }
                    out.push(c);
                }
            }
        }
    }
    out
}

/// The sounds of a text, pause by pause. `say` tells how each of some words sounds.
pub fn with_pauses<E>(text: &str, say: impl FnOnce(&[String]) -> Result<Vec<String>, E>) -> Result<String, E> {
    let all = pieces(text);
    let words: Vec<String> = all.iter().filter_map(|p| if let Piece::Words(w) = p { Some(w.clone()) } else { None }).collect();
    Ok(together(&all, &if words.is_empty() { vec![] } else { say(&words)? }))
}

// ---- The program for sounds -----------------------------------------------------------------------

/// What espeak-ng has written for some words, in the signs that the voice has learned.
pub fn from_espeak(line: &str) -> String {
    // Where it changes the language for a word, it says so.
    let (mut s, mut rest) = (String::new(), line.trim());
    while let Some(i) = rest.find('(') {
        let end =
            rest[i..].find(')').filter(|n| rest[i + 1..i + n].chars().all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit()));
        s += &rest[..i];
        rest = end.map_or(&rest[i + 1..], |n| &rest[i + n + 1..]);
    }
    s += rest;
    for (a, b) in [
        ("a^\u{26a}", "I"),
        ("a^\u{28a}", "W"),
        ("d^z", "\u{2a3}"),
        ("d^\u{292}", "\u{2a4}"),
        ("e^\u{26a}", "A"),
        ("o^\u{28a}", "O"),
        ("s^s", "S"),
        ("t^s", "\u{2a6}"),
        ("t^\u{283}", "\u{2a7}"),
        ("\u{254}^\u{26a}", "Y"),
        ("\u{259}^\u{28a}", "Q"),
    ] {
        s = s.replace(a, b);
    }
    // A dot inside a word is not the end of a sentence.
    let s: String = s.chars().filter(|c| !matches!(c, '^' | '-' | '.' | '_' | '\u{361}')).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Chinese --------------------------------------------------------------------------------------

/// How Chinese signs are read, each by itself and in words where that is different.
pub struct Hanzi {
    signs: HashMap<char, String>,
    words: HashMap<String, Vec<String>>,
    longest: usize,
}

fn hanzi(c: char) -> bool {
    matches!(c as u32, 0x4e00..=0x9fff | 0x3400..=0x4dbf | 0x3007)
}

/// Little words that belong to the one before.
const AFTER: &str = "\u{7684}\u{4e86}\u{7740}\u{8fc7}\u{4eec}\u{5417}\u{5462}\u{5427}\u{554a}\u{5730}\u{5f97}";

impl Hanzi {
    /// From the two files of the pypinyin project.
    pub fn new(signs: &str, words: &str) -> Option<Hanzi> {
        let signs: HashMap<String, String> = serde_json::from_str(signs).ok()?;
        let signs = signs
            .into_iter()
            .filter_map(|(k, v)| Some((char::from_u32(k.parse().ok()?)?, v.split(',').next()?.to_string())))
            .collect::<HashMap<_, _>>();
        let words: HashMap<String, Vec<Vec<String>>> = serde_json::from_str(words).ok()?;
        let words: HashMap<String, Vec<String>> =
            words.into_iter().map(|(k, v)| (k, v.into_iter().filter_map(|s| s.into_iter().next()).collect())).collect();
        let longest = words.keys().map(|k| k.chars().count()).max().unwrap_or(1);
        Some(Hanzi { signs, words, longest })
    }

    /// The words of a text, each with how its signs are read: always the longest one that there is.
    fn read(&self, text: &[char]) -> Vec<(String, Vec<String>)> {
        let (mut out, mut i): (Vec<(String, Vec<String>)>, usize) = (vec![], 0);
        while i < text.len() {
            let most = self.longest.min(text.len() - i);
            let known = (2..=most).rev().find_map(|n| {
                let w: String = text[i..i + n].iter().collect();
                self.words.get(&w).filter(|r| r.len() == n).map(|r| (w, r.clone()))
            });
            let (w, r) = known.unwrap_or_else(|| (text[i].to_string(), vec![self.signs.get(&text[i]).cloned().unwrap_or_default()]));
            i += r.len();
            let one = r.len() == 1;
            match out.last_mut() {
                // Two that stand alone are mostly one word, such as a number and what is counted.
                Some(l) if one && (AFTER.contains(&w) || l.1.len() == 1 && !AFTER.contains(&l.0)) => {
                    l.0 += &w;
                    l.1.extend(r);
                }
                _ => out.push((w, r)),
            }
        }
        out
    }

    /// The sounds of a text. `foreign` says how a word in our letters sounds.
    pub fn sounds(&self, text: &str, foreign: &dyn Fn(&str) -> String) -> String {
        let text = count_in_chinese(text);
        let all = pieces(&text);
        let said: Vec<String> = all
            .iter()
            .filter_map(|p| match p {
                Piece::Words(w) => Some(w),
                _ => None,
            })
            .map(|w| {
                let signs: Vec<char> = w.chars().collect();
                let mut out = vec![];
                for run in signs.chunk_by(|a, b| hanzi(*a) == hanzi(*b)) {
                    if hanzi(run[0]) {
                        out.extend(self.read(run).into_iter().map(|(_, r)| r.iter().map(|p| pinyin(p)).collect::<String>()));
                    } else {
                        let w = run.iter().collect::<String>().trim().to_string();
                        out.push(if w.chars().any(|c| c.is_alphabetic()) { foreign(&w) } else { w });
                    }
                }
                out.retain(|s| !s.is_empty());
                out.join(" ")
            })
            .collect();
        together(&all, &said)
    }
}

/// The sounds of one syllable, written like "ji\u{1d4}".
fn pinyin(p: &str) -> String {
    const TONES: [(&str, char); 7] = [
        ("\u{101}\u{e1}\u{1ce}\u{e0}", 'a'),
        ("\u{113}\u{e9}\u{11b}\u{e8}", 'e'),
        ("\u{12b}\u{ed}\u{1d0}\u{ec}", 'i'),
        ("\u{14d}\u{f3}\u{1d2}\u{f2}", 'o'),
        ("\u{16b}\u{fa}\u{1d4}\u{f9}", 'u'),
        ("\u{1d6}\u{1d8}\u{1da}\u{1dc}", '\u{fc}'),
        ("\u{304}\u{144}\u{148}\u{1f9}", 'n'),
    ];
    let (mut s, mut tone) = (String::new(), 0);
    for c in p.chars() {
        match TONES.iter().find_map(|(t, l)| Some((t.chars().position(|t| t == c)? + 1, *l))) {
            Some((n, l)) => {
                tone = n;
                s.push(l);
            }
            None => s.push(c),
        }
    }
    let tone = ["", "\u{2192}", "\u{2197}", "\u{2193}", "\u{2198}"][tone];
    let whole = match s.as_str() {
        "er" => Some("\u{25a}0"),
        "o" => Some("\u{254}0"),
        "io" | "yo" => Some("j\u{254}0"),
        "n" => Some("n0"),
        "m" => Some("m0"),
        "ng" => Some("\u{14b}0"),
        "hm" => Some("hm0"),
        "hng" => Some("h\u{14b}0"),
        _ => None,
    };
    if let Some(w) = whole {
        return w.replace('0', tone);
    }
    let starts = [
        ("zh", "\u{ab67}"),
        ("ch", "\u{ab67}\u{2b0}"),
        ("sh", "\u{282}"),
        ("b", "p"),
        ("c", "\u{2a6}\u{2b0}"),
        ("d", "t"),
        ("f", "f"),
        ("g", "k"),
        ("h", "x"),
        ("j", "\u{2a8}"),
        ("k", "k\u{2b0}"),
        ("l", "l"),
        ("m", "m"),
        ("n", "n"),
        ("p", "p\u{2b0}"),
        ("q", "\u{2a8}\u{2b0}"),
        ("r", "\u{27b}"),
        ("s", "s"),
        ("t", "t\u{2b0}"),
        ("x", "\u{255}"),
        ("z", "\u{2a6}"),
    ];
    let (start, first) = starts.iter().find(|a| s.starts_with(a.0)).copied().unwrap_or(("", ""));
    let end = &s[start.len()..];
    // What is written in a shorter way than it is spoken.
    let end = match (start, end) {
        ("j" | "q" | "x", e) if e.starts_with('u') => e.replacen('u', "\u{fc}", 1),
        ("", e) if e.starts_with("yu") => e.replacen("yu", "\u{fc}", 1),
        ("", e) if e.starts_with("yi") => e[1..].to_string(),
        ("", e) if e.starts_with('y') => e.replacen('y', "i", 1),
        ("", e) if e.starts_with("wu") => e[1..].to_string(),
        ("", e) if e.starts_with('w') => e.replacen('w', "u", 1),
        (_, e) => e.to_string(),
    };
    let end = match end.as_str() {
        "iu" => "iou",
        "ui" => "uei",
        "un" => "uen",
        "\u{fc}ong" => "iong",
        e => e,
    };
    let sound = match (start, end) {
        ("zh" | "ch" | "sh" | "r" | "z" | "c" | "s", "i") => "\u{268}0",
        (_, "a") => "a0",
        (_, "ai") => "ai0",
        (_, "an") => "a0n",
        (_, "ang") => "a0\u{14b}",
        (_, "ao") => "au0",
        (_, "e") => "\u{264}0",
        (_, "ei") => "ei0",
        (_, "en") => "\u{259}0n",
        (_, "eng") => "\u{259}0\u{14b}",
        (_, "i") => "i0",
        (_, "ia") => "ja0",
        (_, "ian") => "j\u{25b}0n",
        (_, "iang") => "ja0\u{14b}",
        (_, "iao") => "jau0",
        (_, "ie") => "je0",
        (_, "in") => "i0n",
        (_, "iou") => "jou0",
        (_, "ing") => "i0\u{14b}",
        (_, "iong") => "j\u{28a}0\u{14b}",
        (_, "ong") => "\u{28a}0\u{14b}",
        (_, "ou") => "ou0",
        (_, "u") => "u0",
        (_, "uei") => "wei0",
        (_, "ua") => "wa0",
        (_, "uai") => "wai0",
        (_, "uan") => "wa0n",
        (_, "uen") => "w\u{259}0n",
        (_, "uang") => "wa0\u{14b}",
        (_, "ueng") => "w\u{259}0\u{14b}",
        (_, "uo" | "o") => "wo0",
        (_, "\u{fc}") => "y0",
        (_, "\u{fc}e") => "\u{265}e0",
        (_, "\u{fc}an") => "\u{265}\u{25b}0n",
        (_, "\u{fc}n") => "y0n",
        _ => "",
    };
    format!("{first}{}", sound.replace('0', tone))
}

/// A number in Chinese signs.
fn in_chinese(n: u64) -> String {
    const SIGNS: [char; 10] =
        ['\u{96f6}', '\u{4e00}', '\u{4e8c}', '\u{4e09}', '\u{56db}', '\u{4e94}', '\u{516d}', '\u{4e03}', '\u{516b}', '\u{4e5d}'];
    if n == 0 {
        return SIGNS[0].to_string();
    }
    // Four digits at a time, which have a name of their own.
    let group = |n: u64| {
        let (mut s, mut gap) = (String::new(), false);
        for (u, name) in [(1000, "\u{5343}"), (100, "\u{767e}"), (10, "\u{5341}"), (1, "")] {
            let d = (n / u % 10) as usize;
            if d == 0 {
                gap = !s.is_empty();
                continue;
            }
            if std::mem::take(&mut gap) {
                s.push(SIGNS[0]);
            }
            s.push(SIGNS[d]);
            s += name;
        }
        s
    };
    let mut out = String::new();
    for (u, name) in [(1_000_000_000_000, "\u{4e07}\u{4ebf}"), (100_000_000, "\u{4ebf}"), (10_000, "\u{4e07}"), (1, "")] {
        let g = n / u % 10_000;
        if g > 0 {
            if !out.is_empty() && g < 1000 {
                out.push(SIGNS[0]);
            }
            out += &group(g);
            out += name;
        }
    }
    // Ten is not "one ten" at the beginning.
    out.strip_prefix("\u{4e00}\u{5341}").map(|r| format!("\u{5341}{r}")).unwrap_or(out)
}

/// Write out the numbers in a text the way they are read.
fn count_in_chinese(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let digits = |s: &[char]| s.iter().map(|c| in_chinese(c.to_digit(10).unwrap_or(0) as u64)).collect::<String>();
    while i < all.len() {
        if !all[i].is_ascii_digit() {
            out.push(all[i]);
            i += 1;
            continue;
        }
        let digit = |j: usize| all.get(j).is_some_and(char::is_ascii_digit);
        let (from, mut whole) = (i, vec![]);
        while digit(i) || all.get(i) == Some(&',') && (1..=3).all(|n| digit(i + n)) && !digit(i + 4) {
            if all[i] != ',' {
                whole.push(all[i]);
            }
            i += 1;
        }
        let n: Option<u64> = whole.iter().collect::<String>().parse().ok();
        let year = whole.len() == 4 && all.get(i) == Some(&'\u{5e74}');
        let mut said = match n.filter(|n| *n < 10_000_000_000_000_000) {
            Some(n) if !year && !(whole.len() > 1 && whole[0] == '0') => in_chinese(n),
            _ => digits(&whole),
        };
        if all.get(i) == Some(&'.') && digit(i + 1) {
            let start = i + 1;
            i = start;
            while digit(i) {
                i += 1;
            }
            said += "\u{70b9}";
            said += &digits(&all[start..i]);
        } else if all.get(i) == Some(&':') && digit(i + 1) && digit(i + 2) && !digit(i + 3) {
            // A time of day.
            let m: u64 = all[i + 1..i + 3].iter().collect::<String>().parse().unwrap_or(0);
            said += "\u{70b9}";
            if m > 0 {
                said += &format!("{}{}\u{5206}", if m < 10 { "\u{96f6}" } else { "" }, in_chinese(m));
            }
            i += 3;
        } else if matches!(all.get(i), Some('-' | '\u{2013}' | '~')) && digit(i + 1) && from + 4 > i {
            said.push('\u{5230}');
            i += 1;
        }
        if matches!(all.get(i), Some('%' | '\u{ff05}')) {
            said = format!("\u{767e}\u{5206}\u{4e4b}{said}");
            i += 1;
        }
        out += &said;
    }
    out
}

// ---- All of them ----------------------------------------------------------------------------------

/// Japanese, with the words as a dictionary tells them apart.
pub fn japanese(text: &str, words: &super::words::Dictionary, foreign: &dyn Fn(&str) -> String) -> String {
    let text = kana::written_out(text);
    let all = pieces(&text);
    let said: Vec<String> = all
        .iter()
        .filter_map(|p| match p {
            Piece::Words(w) => Some(kana::sounds(&words.read(w), foreign)),
            _ => None,
        })
        .collect();
    together(&all, &said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_for_each_language_that_it_speaks() {
        assert_eq!(speaks(&["fr"]), Some(("ff_siwis", From::Espeak("fr-fr"))));
        assert_eq!(speaks(&["zh-cn", "zh"]).map(|s| s.1), Some(From::Pinyin));
        assert_eq!(speaks(&["en"]).map(|s| s.1), Some(From::Engine));
        assert_eq!(speaks(&["de"]), None);
    }

    #[test]
    fn pauses_are_kept() {
        let w = |s: &str| Piece::Words(s.into());
        let m = |s: &str| Piece::Marks(s.into());
        assert_eq!(pieces("Bonjour, je suis là."), [w("Bonjour"), m(", "), w("je suis là"), m(".")]);
        // Only where there is one.
        assert_eq!(pieces("Il est 9:30, et 3.5 km"), [w("Il est 9:30"), m(", "), w("et 3.5 km")]);
        assert_eq!(pieces("¿Puede ayudarme?"), [w("Puede ayudarme"), m("?")]);
        for (t, want) in [
            ("Bonjour, je suis là.", "X, X."),
            ("Il dit : « Bonjour », puis part.", "X: “X”, X."),
            ("你好，世界。", "X, X."),
            ("Uno - due (tre) quattro!", "X — X (X) X!"),
            ("¿Qué? ¡Sí!", "X? X!"),
            ("...", "..."),
            ("", ""),
        ] {
            let p = pieces(t);
            let n = p.iter().filter(|p| matches!(p, Piece::Words(_))).count();
            assert_eq!(together(&p, &vec!["X".to_string(); n]), want, "{t}");
        }
    }

    #[test]
    fn sounds_as_the_voice_has_learned_them() {
        for (e, want) in [
            (" bˌiblioteˈka t^ʃˈao ", "bˌiblioteˈka ʧˈao"),
            ("lə (en)wiːkˈɛnd(fr)", "lə wiːkˈɛnd"),
            ("pˈʌr.tˌaː", "pˈʌrtˌaː"),
            ("d^ʒˈorno a^ɪ", "ʤˈorno I"),
            ("", ""),
        ] {
            assert_eq!(from_espeak(e), want);
        }
    }

    #[test]
    fn syllables() {
        // As the original has them.
        for (p, want) in [
            ("nǐ", "ni↓"),
            ("hǎo", "xau↓"),
            ("jiǔ", "ʨjou↓"),
            ("diǎn", "tjɛ↓n"),
            ("tú", "tʰu↗"),
            ("shū", "ʂu→"),
            ("guǎn", "kwa↓n"),
            ("zi", "ʦɨ"),
            ("yòng", "jʊ↘ŋ"),
            ("qián", "ʨʰjɛ↗n"),
            ("yǔ", "y↓"),
            ("xué", "ɕɥe↗"),
            ("yuán", "ɥɛ↗n"),
            ("wǒ", "wo↓"),
            ("shì", "ʂɨ↘"),
            ("zhōng", "ꭧʊ→ŋ"),
            ("èr", "ɚ↘"),
            ("lǜ", "ly↘"),
            ("qún", "ʨʰy↗n"),
            ("shuǐ", "ʂwei↓"),
            ("de", "tɤ"),
            ("bō", "pwo→"),
        ] {
            assert_eq!(pinyin(p), want, "{p}");
        }
    }

    #[test]
    fn numbers_in_chinese() {
        for (t, want) in [
            ("150", "一百五十"),
            ("12", "十二"),
            ("1005", "一千零五"),
            ("20000", "二万"),
            ("10203", "一万零二百零三"),
            ("1,200人", "一千二百人"),
            ("2026年5月3日", "二零二六年五月三日"),
            ("9:30开门", "九点三十分开门"),
            ("3.5公里", "三点五公里"),
            ("50%的人", "百分之五十的人"),
            ("3-5天", "三到五天"),
            ("电话007", "电话零零七"),
            ("没有", "没有"),
        ] {
            assert_eq!(count_in_chinese(t), want, "{t}");
        }
    }

    #[test]
    fn chinese_from_a_small_dictionary() {
        let signs = r#"{"20320": "nǐ", "22909": "hǎo,hào", "25105": "wǒ", "38134": "yín", "34892": "xíng,háng", "30340": "de,dí,dì"}"#;
        let words = r#"{"银行": [["yín"], ["háng"]], "你好": [["nǐ"], ["hǎo"]]}"#;
        let h = Hanzi::new(signs, words).unwrap();
        assert_eq!(h.sounds("你好，我的银行。", &|w| w.into()), "ni↓xau↓, wo↓tɤ i↗nxa↗ŋ.");
        assert_eq!(h.sounds("好 OK！", &|w| format!("<{w}>")), "xau↓ <OK>!");
    }

    /// Against what the original makes of whole sentences: `WAPPLES_SOUNDS` is a folder with `zh.txt` and `ja.txt`, each
    /// line a sentence and its sounds with a tab in between, and with the dictionaries.
    #[test]
    fn as_the_original() {
        let Ok(dir) = std::env::var("WAPPLES_SOUNDS") else { return };
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
        let hanzi = Hanzi::new(&read("pinyin_dict.json"), &read("phrases_dict.json")).unwrap();
        let begun = std::time::Instant::now();
        let words = super::super::words::Dictionary::open(std::path::Path::new(&dir)).unwrap();
        println!("the dictionary is open after {:?}", begun.elapsed());
        for (f, sounds) in [
            ("zh.txt", &(|t: &str| hanzi.sounds(t, &|w| w.into())) as &dyn Fn(&str) -> String),
            ("ja.txt", &|t: &str| japanese(t, &words, &|w| w.into())),
        ] {
            // Spaces say little, and words can be told apart in more than one way.
            let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            let (mut same, mut all) = (0, 0);
            for l in read(f).lines() {
                let (t, want) = l.split_once('\t').unwrap();
                let got = sounds(t);
                all += 1;
                if bare(&got) == bare(want) {
                    same += 1;
                } else {
                    println!("{t}\n  theirs {want}\n  ours   {got}");
                }
            }
            println!("{f}: {same} of {all} sentences sound the same");
        }
    }
}
