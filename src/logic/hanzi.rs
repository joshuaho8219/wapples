//! How Chinese sounds: its words are told apart first, then each sign is read, and that is put into the signs of the
//! natural voice, as misaki does, which it has learned with.

use super::sounds::{pieces, together, Piece};
use std::collections::HashMap;

fn hanzi(c: char) -> bool {
    matches!(c as u32, 0x4e00..=0x9fff | 0x3400..=0x4dbf | 0x3007)
}

// ---- Words ----------------------------------------------------------------------------------------

/// Which words there are and how often each is used, from the jieba project: one in each line, sorted.
struct Words {
    list: String,
    /// For names and other words that are in no list: how likely a sign is at the beginning, at the end or in the
    /// middle of a word, or to be one by itself, and what comes after which.
    first: [f64; 4],
    after: [[f64; 4]; 4],
    signs: [HashMap<char, f64>; 4],
}

/// How many words were counted for that list.
const COUNTED: f64 = 60_101_964.0;
const NEVER: f64 = -3.14e100;
/// Places in a word.
const BEGIN: usize = 0;
const END: usize = 1;
const MIDDLE: usize = 2;
const SINGLE: usize = 3;

impl Words {
    fn new(list: String, model: &str) -> Option<Words> {
        let mut lines = model.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
        let four = |l: &str| <[f64; 4]>::try_from(l.split_whitespace().map(|n| n.parse().ok()).collect::<Option<Vec<f64>>>()?).ok();
        let first = four(lines.next()?)?;
        let after = [four(lines.next()?)?, four(lines.next()?)?, four(lines.next()?)?, four(lines.next()?)?];
        let sign = |e: &str| Some((e.chars().next()?, e.split_once(':')?.1.parse().ok()?));
        let mut signs = || Some(lines.next()?.split(',').filter_map(sign).collect::<HashMap<char, f64>>());
        let signs = [signs()?, signs()?, signs()?, signs()?];
        Some(Words { list, first, after, signs })
    }

    /// The first line that does not come before this.
    fn from(&self, key: &str) -> &str {
        let all = self.list.as_bytes();
        let (mut low, mut high) = (0, all.len());
        while low < high {
            let mid = (low + high) / 2;
            let start = all[low..mid].iter().rposition(|b| *b == b'\n').map_or(low, |i| low + i + 1);
            let end = all[mid..].iter().position(|b| *b == b'\n').map_or(all.len(), |i| mid + i + 1);
            let word = all[start..end].split(|b| *b == b' ').next().unwrap_or_default();
            if word < key.as_bytes() {
                low = end;
            } else {
                high = start;
            }
        }
        self.list[low..].lines().next().unwrap_or("")
    }

    /// How often a word is used. Nothing if it is not in the list.
    fn often(line: &str, word: &str) -> Option<f64> {
        line.strip_prefix(word)?.strip_prefix(' ')?.split(' ').next()?.parse().ok()
    }

    /// The most likely words of some signs: how many of them each has.
    fn cut(&self, text: &[char]) -> Vec<usize> {
        // From the end: how likely the best way from here is, and where its first word ends.
        let mut best = vec![(0.0, 0); text.len() + 1];
        for i in (0..text.len()).rev() {
            let (mut key, mut ways) = (String::new(), vec![]);
            for n in i..text.len() {
                key.push(text[n]);
                let line = self.from(&key);
                if !line.starts_with(&key) {
                    break;
                }
                if let Some(f) = Words::often(line, &key).filter(|f| *f > 0.0) {
                    ways.push((f.ln() - COUNTED.ln() + best[n + 1].0, n + 1));
                }
            }
            best[i] = ways.into_iter().fold((f64::NEG_INFINITY, 0), |a, b| if b.0 >= a.0 { b } else { a });
            if best[i].1 == 0 {
                best[i] = (best[i + 1].0 - COUNTED.ln(), i + 1);
            }
        }
        let (mut out, mut i, mut alone) = (vec![], 0, 0);
        loop {
            let to = if i < text.len() { best[i].1 } else { i };
            if to == i + 1 {
                (alone, i) = (alone + 1, to);
                continue;
            }
            // Several that stand alone may be a name.
            let run = &text[i - alone..i];
            let key: String = run.iter().collect();
            if alone > 1 && Words::often(self.from(&key), &key).is_none() {
                out.extend(self.guess(run));
            } else {
                out.extend(run.iter().map(|_| 1));
            }
            alone = 0;
            if i == text.len() {
                return out;
            }
            out.push(to - i);
            i = to;
        }
    }

    /// The words of signs that are in no list together.
    fn guess(&self, text: &[char]) -> Vec<usize> {
        let sign = |place: usize, c: char| self.signs[place].get(&c).copied().unwrap_or(NEVER);
        let before = |place: usize| if matches!(place, BEGIN | SINGLE) { [END, SINGLE] } else { [BEGIN, MIDDLE] };
        let mut ways: Vec<[(f64, usize); 4]> = vec![std::array::from_fn(|p| (self.first[p] + sign(p, text[0]), 0))];
        for c in &text[1..] {
            let last = ways[ways.len() - 1];
            ways.push(std::array::from_fn(|p| {
                let way = |b: usize| (last[b].0 + self.after[b][p] + sign(p, *c), b);
                let [x, y] = before(p).map(way);
                if y.0 >= x.0 {
                    y
                } else {
                    x
                }
            }));
        }
        let end = ways[ways.len() - 1];
        let mut place = if end[SINGLE].0 >= end[END].0 { SINGLE } else { END };
        let (mut out, mut n) = (vec![], 0);
        for w in ways.iter().rev() {
            n += 1;
            if matches!(place, BEGIN | SINGLE) {
                out.push(std::mem::take(&mut n));
            }
            place = w[place].1;
        }
        out.extend((n > 0).then_some(n));
        out.reverse();
        out
    }
}

// ---- Reading --------------------------------------------------------------------------------------

/// How Chinese signs are read, each by itself and in words where that is different.
pub struct Hanzi {
    signs: HashMap<char, String>,
    phrases: HashMap<String, Vec<String>>,
    longest: usize,
    words: Words,
}

impl Hanzi {
    /// From two files of the pypinyin project, and two of the jieba project.
    pub fn new(signs: &str, phrases: &str, list: String, model: &str) -> Option<Hanzi> {
        let signs: HashMap<String, String> = serde_json::from_str(signs).ok()?;
        let signs = signs
            .into_iter()
            .filter_map(|(k, v)| Some((char::from_u32(k.parse().ok()?)?, v.split(',').next()?.to_string())))
            .collect::<HashMap<_, _>>();
        let phrases: HashMap<String, Vec<Vec<String>>> = serde_json::from_str(phrases).ok()?;
        let phrases: HashMap<String, Vec<String>> =
            phrases.into_iter().map(|(k, v)| (k, v.into_iter().filter_map(|s| s.into_iter().next()).collect())).collect();
        let longest = phrases.keys().map(|k| k.chars().count()).max().unwrap_or(1);
        Some(Hanzi { signs, phrases, longest, words: Words::new(list, model)? })
    }

    /// How the signs of a word are read.
    fn read(&self, word: &[char]) -> Vec<String> {
        let (mut out, mut i) = (vec![], 0);
        while i < word.len() {
            let known = (2..=self.longest.min(word.len() - i)).rev().find_map(|n| {
                let w: String = word[i..i + n].iter().collect();
                self.phrases.get(&w).filter(|r| r.len() == n)
            });
            match known {
                Some(r) => out.extend(r.iter().cloned()),
                None => out.push(self.signs.get(&word[i]).cloned().unwrap_or_default()),
            }
            i += known.map_or(1, Vec::len);
        }
        out
    }

    /// The sounds of a text. `foreign` says how a word in our letters sounds.
    pub fn sounds(&self, text: &str, foreign: &dyn Fn(&str) -> String) -> String {
        let text = written_out(text);
        let all = pieces(&text);
        let words = all.iter().filter_map(|p| if let Piece::Words(w) = p { Some(w) } else { None });
        let say = |w: &String| {
            let signs: Vec<char> = w.chars().collect();
            let mut out = vec![];
            for run in signs.chunk_by(|a, b| hanzi(*a) == hanzi(*b)) {
                if !hanzi(run[0]) {
                    let w = run.iter().collect::<String>().trim().to_string();
                    out.push(if w.chars().any(char::is_alphabetic) { foreign(&w) } else { w });
                    continue;
                }
                let mut from = 0;
                for n in self.words.cut(run) {
                    out.push(self.read(&run[from..from + n]).iter().map(|p| pinyin(p)).collect::<String>());
                    from += n;
                }
            }
            out.retain(|s| !s.is_empty());
            out.join(" ")
        };
        together(&all, &words.map(say).collect::<Vec<_>>())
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
fn written_out(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let digit = |i: usize| all.get(i).is_some_and(char::is_ascii_digit);
    let each = |s: &[char]| s.iter().map(|c| in_chinese(c.to_digit(10).unwrap_or(0) as u64)).collect::<String>();
    let (mut out, mut i) = (String::new(), 0);
    while i < all.len() {
        let money = [('¥', "元"), ('￥', "元"), ('$', "美元"), ('€', "欧元")].iter().find(|m| m.0 == all[i] && digit(i + 1));
        i += money.is_some() as usize;
        if !digit(i) {
            // The signs of a sum, in front of a number.
            let sum = [('=', "等于"), ('×', "乘以"), ('÷', "除以"), ('+', "加"), ('−', "减")].iter().find(|s| s.0 == all[i]);
            match sum.filter(|_| !out.is_empty() && (digit(i + 1) || all.get(i + 1) == Some(&' ') && digit(i + 2))) {
                Some((_, name)) => out += name,
                None => out.push(all[i]),
            }
            i += 1;
            continue;
        }
        let mut whole = vec![];
        while digit(i) || all.get(i) == Some(&',') && (1..=3).all(|n| digit(i + n)) && !digit(i + 4) {
            whole.extend((all[i] != ',').then_some(all[i]));
            i += 1;
        }
        let dash = |i: usize| matches!(all.get(i), Some('-' | '–' | '~')) && digit(i + 1);
        // A telephone number, or another that is not for counting.
        if whole.len() > 1 && whole[0] == '0' || whole.len() > 10 {
            out += &each(&whole);
            while dash(i) {
                let start = i + 1;
                i = start;
                while digit(i) {
                    i += 1;
                }
                out.push(',');
                out += &each(&all[start..i]);
            }
            continue;
        }
        let n: u64 = whole.iter().collect::<String>().parse().unwrap_or(0);
        let mut said = if whole.len() == 4 && all.get(i) == Some(&'年') { each(&whole) } else { in_chinese(n) };
        if all.get(i) == Some(&'.') && digit(i + 1) {
            let start = i + 1;
            i = start;
            while digit(i) {
                i += 1;
            }
            said.push('点');
            said += &each(&all[start..i]);
        } else if all.get(i) == Some(&':') && digit(i + 1) && digit(i + 2) && !digit(i + 3) {
            // A time of day.
            let m: u64 = all[i + 1..i + 3].iter().collect::<String>().parse().unwrap_or(0);
            said.push('点');
            if m > 0 {
                said += &format!("{}{}分", if m < 10 { "零" } else { "" }, in_chinese(m));
            }
            i += 3;
        } else if dash(i) {
            said.push('到');
            i += 1;
        }
        let units =
            [("km", "公里"), ("kg", "公斤"), ("cm", "厘米"), ("mm", "毫米"), ("°C", "摄氏度"), ("℃", "摄氏度"), ("m", "米"), ("g", "克")];
        let unit = units.iter().find(|u| {
            let n = u.0.chars().count();
            all[i..].iter().take(n).collect::<String>() == u.0 && !all.get(i + n).is_some_and(char::is_ascii_alphabetic)
        });
        if matches!(all.get(i), Some('%' | '％')) {
            said = format!("百分之{said}");
            i += 1;
        } else if let Some((u, name)) = unit {
            said += name;
            i += u.chars().count();
        }
        out += &said;
        out += money.map_or("", |m| m.1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
            ("电话010-1234", "电话零一零,一二三四"),
            ("25℃，10km", "二十五摄氏度，十公里"),
            ("$5", "五美元"),
            ("5 × 3 = 15", "五 乘以 三 等于 十五"),
            ("没有", "没有"),
        ] {
            assert_eq!(written_out(t), want, "{t}");
        }
    }

    /// A few words, and what the model says about the signs of a name.
    fn small() -> (String, &'static str) {
        let mut list = [
            "你好 100 l",
            "我 5000 r",
            "的 9000 uj",
            "银行 300 n",
            "银 40 n",
            "行 60 v",
            "好 700 a",
            "你 900 r",
            "叫 200 v",
            "图书 90 n",
            "图书馆 120 n",
        ];
        list.sort_unstable();
        let model = "#x\n-0.26 -3.14e+100 -3.14e+100 -1.46\n-3.14e+100 -0.51 -0.91 -3.14e+100\n-0.58 -3.14e+100 -3.14e+100 -0.80\n\
            -3.14e+100 -0.33 -1.26 -3.14e+100\n-0.72 -3.14e+100 -3.14e+100 -0.66\n小:-5.0\n明:-5.0\n大:-5.0\n我:-4.0,叫:-4.0\n";
        (list.join("\n") + "\n", model)
    }

    #[test]
    fn words_are_told_apart() {
        let (list, model) = small();
        let w = Words::new(list, model).unwrap();
        for (t, want) in [
            ("我的银行", vec![1, 1, 2]),
            ("图书馆", vec![3]),
            ("我叫小明", vec![1, 1, 2]),
            ("你好", vec![2]),
            ("好", vec![1]),
            ("", vec![]),
        ] {
            assert_eq!(w.cut(&t.chars().collect::<Vec<_>>()), want, "{t}");
        }
        assert!(Words::new(String::new(), "broken").is_none());
    }

    #[test]
    fn chinese_from_a_small_dictionary() {
        let signs = r#"{"20320": "nǐ", "22909": "hǎo,hào", "25105": "wǒ", "38134": "yín", "34892": "xíng,háng", "30340": "de,dí,dì"}"#;
        let phrases = r#"{"银行": [["yín"], ["háng"]], "你好": [["nǐ"], ["hǎo"]]}"#;
        let (list, model) = small();
        let h = Hanzi::new(signs, phrases, list, model).unwrap();
        assert_eq!(h.sounds("你好，我的银行。", &|w| w.into()), "ni↓xau↓, wo↓ tɤ i↗nxa↗ŋ.");
        assert_eq!(h.sounds("好 OK！", &|w| format!("<{w}>")), "xau↓ <OK>!");
    }
}
