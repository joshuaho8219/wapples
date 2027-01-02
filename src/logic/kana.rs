//! How Japanese sounds, from its kana: signs that each stand for a syllable. The tables are those of misaki, which the
//! natural voice has learned with, and of cutlet before it.

use super::words::Word;

/// Each sign, and how it sounds.
const ONE: &str = "\
ぁa あa ぃi いi ぅɯ うɯ ぇe えe ぉo おo かka がɡa きkʲi ぎɡʲi くkɯ ぐɡɯ けke げɡe こko ごɡo さsa ざʣa しɕi じʥi すsɨ ずzɨ せse ぜʣe そso \
ぞʣo たta だda ちʨi ぢʥi つʦɨ づzɨ てte でde とto どdo なna にɲi ぬnɯ ねne のno はha ばba ぱpa ひçi びbʲi ぴpʲi ふɸɯ ぶbɯ ぷpɯ へhe \
べbe ぺpe ほho ぼbo ぽpo まma みmʲi むmɯ めme もmo ゃja やja ゅjɯ ゆjɯ ょjo よjo らɾa りɾʲi るɾɯ れɾe ろɾo ゎβa わβa ゐi ゑe をo ゔvɯ \
ゕka ゖke ヷva ヸvʲi ヹve ヺvo";

/// Two that are spoken as one.
const TWO: &str = "\
いぇje うぃβi うぇβe うぉβo きぇkʲe きゃkʲa きゅkʲɨ きょkʲo ぎゃɡʲa ぎゅɡʲɨ ぎょɡʲo くぁkᵝa くぃkᵝi くぇkᵝe くぉkᵝo ぐぁɡᵝa ぐぃɡᵝi ぐぇɡᵝe \
ぐぉɡᵝo しぇɕe しゃɕa しゅɕɨ しょɕo じぇʥe じゃʥa じゅʥɨ じょʥo ちぇʨe ちゃʨa ちゅʨɨ ちょʨo ぢゃʥa ぢゅʥɨ ぢょʥo つぁʦa つぃʦʲi つぇʦe つぉʦo てぃtʲi \
てゅtʲɨ でぃdʲi でゅdʲɨ とぅtɯ どぅdɯ にぇɲe にゃɲa にゅɲɨ にょɲo ひぇçe ひゃça ひゅçɨ ひょço びゃbʲa びゅbʲɨ びょbʲo ぴゃpʲa ぴゅpʲɨ ぴょpʲo \
ふぁɸa ふぃɸʲi ふぇɸe ふぉɸo ふゅɸʲɨ ふょɸʲo みゃmʲa みゅmʲɨ みょmʲo りゃɾʲa りゅɾʲɨ りょɾʲo ゔぁva ゔぃvʲi ゔぇve ゔぉvo ゔゅbʲɨ ゔょbʲo";

/// What a word sounds like that is written in hiragana.
fn word(kana: &str) -> String {
    let all: Vec<char> = kana.chars().collect();
    let pair = |a: char, b: char| TWO.split(' ').find_map(|e| e.strip_prefix(a)?.strip_prefix(b));
    let one = |c: char| ONE.split(' ').find_map(|e| e.strip_prefix(c));
    let (mut out, mut i) = (String::new(), 0);
    while i < all.len() {
        let (c, next) = (all[i], all.get(i + 1).copied());
        if let Some(s) = next.and_then(|n| pair(c, n)) {
            out += s;
            i += 2;
            continue;
        }
        match c {
            'ー' | '‐' => out.push('ː'),
            // The same again only makes it longer.
            'い' if out.ends_with('i') => out.push('ː'),
            // A short stop before the next one.
            'っ' => out.push('ʔ'),
            // It sounds like what follows.
            'ん' => {
                let s = next.and_then(|n| all.get(i + 2).and_then(|m| pair(n, *m)).or_else(|| one(n))).unwrap_or("");
                out.push(match s.chars().next().unwrap_or(' ') {
                    'm' | 'p' | 'b' => 'm',
                    'k' | 'ɡ' => 'ŋ',
                    'ɲ' | 'ʨ' | 'ʥ' => 'ɲ',
                    'n' | 't' | 'd' | 'ɾ' | 'z' => 'n',
                    _ => 'ɴ',
                });
            }
            // A small vowel takes the place of the one before it.
            c if next.is_some_and(|n| "ぁぃぅぇぉゃゅょ".contains(n)) => {
                let mut s = one(c).unwrap_or("").to_string();
                s.pop();
                out += &s;
                out += next.and_then(one).unwrap_or("");
                i += 1;
            }
            c => out += one(c).unwrap_or(""),
        }
        i += 1;
    }
    out
}

fn hiragana(s: &str) -> String {
    s.chars().map(|c| if matches!(c, 'ァ'..='ヶ') { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c }).collect()
}

/// How a word is spoken, which is not always how it is written.
fn spoken(w: &Word) -> String {
    let said = hiragana(if w.spoken.is_empty() { &w.text } else { &w.spoken });
    if w.text == "日本" {
        return "にほん".into();
    }
    // In words from Chinese, "ei" is a long e.
    if w.kind.starts_with("名詞") && !["毛糸", "姪"].contains(&w.text.as_str()) {
        let (mut out, mut last) = (String::new(), ' ');
        for c in said.chars() {
            let long = c == 'い' && "えけげせぜてでねへべぺめれ".contains(last);
            out.push(if long { 'ー' } else { c });
            last = c;
        }
        return out;
    }
    said
}

/// The sounds of some words, with a space wherever one could take a breath. `foreign` says how a word in our letters
/// sounds.
pub fn sounds(words: &[Word], foreign: &dyn Fn(&str) -> String) -> String {
    let mut out: Vec<String> = vec![];
    // The word so far, which the next one may belong to.
    let (mut kana, mut i) = (String::new(), 0);
    let (mut before, mut month) = ("", false);
    while let Some(w) = words.get(i) {
        let from = i;
        while words.get(i).is_some_and(number_word) {
            i += 1;
        }
        let digits: Vec<char> = words[from..i].iter().flat_map(|w| w.text.chars()).collect();
        let is = |k: &str| w.kind.starts_with(k);
        let (said, tied) = if let Some(n) = value(&digits).filter(|_| i > from) {
            let what = words.get(i).map_or("", |w| w.text.as_str());
            let counted = counted(n, what, month);
            i += counted.is_some() as usize;
            (counted.unwrap_or_else(|| number(n)), false)
        } else {
            i = from + 1;
            if w.text.chars().any(|c| c.is_ascii_alphabetic()) {
                out.push(word(&std::mem::take(&mut kana)));
                out.push(foreign(&w.text));
                (before, month) = ("", false);
                continue;
            }
            // What only changes the word before it is spoken in one go with it.
            let bends = ["動詞", "助動詞", "形容詞"].contains(&before);
            let ending = is("助動詞") && !["です", "でし", "でしょ", "だ", "だっ", "だろ", "な", "じゃ"].contains(&w.text.as_str());
            let tied = bends && (ending || is("助詞,接続助詞") && ["て", "で", "ば", "ちゃ"].contains(&w.text.as_str()))
                || w.text == "う" && is("助動詞")
                || is("名詞,接尾")
                || is("動詞,接尾")
                || before == "接頭詞";
            (spoken(w), tied)
        };
        // "To be" stands for itself, and its parts belong together.
        let tied = tied || before == "助動詞" && is("助動詞") && !kana.is_empty();
        if !tied && !kana.is_empty() {
            out.push(word(&std::mem::take(&mut kana)));
        }
        // "I will" is said with a long o.
        kana += if said == "う" && w.kind.starts_with("助動詞") { "ー" } else { &said };
        month = words[i - 1].text == "月" || words[i - 1].text.ends_with('月');
        before = words[i - 1].kind.split(',').next().unwrap_or("");
    }
    out.push(word(&kana));
    out.retain(|s| !s.is_empty());
    out.join(" ")
}

// ---- Numbers --------------------------------------------------------------------------------------

const SIGNS: &str = "〇一二三四五六七八九";
const DIGITS: [&str; 10] = ["ゼロ", "イチ", "ニ", "サン", "ヨン", "ゴ", "ロク", "ナナ", "ハチ", "キュー"];

fn number_word(w: &Word) -> bool {
    w.kind.starts_with("名詞,数") && w.text.chars().all(|c| SIGNS.contains(c) || "十百千万億兆".contains(c))
}

/// How a number is spoken.
fn number(n: u64) -> String {
    if n == 0 {
        return "ぜろ".into();
    }
    let group = |n: u64| {
        let d = |u: u64| (n / u % 10) as usize;
        let many = |d: usize, name: &str, changed: &[(usize, &str)]| match changed.iter().find(|c| c.0 == d) {
            _ if d == 0 => String::new(),
            Some(c) => c.1.to_string(),
            None if d == 1 => name.to_string(),
            None => hiragana(DIGITS[d]) + name,
        };
        let mut s = many(d(1000), "せん", &[(3, "さんぜん"), (8, "はっせん")]);
        s += &many(d(100), "ひゃく", &[(3, "さんびゃく"), (6, "ろっぴゃく"), (8, "はっぴゃく")]);
        s += &many(d(10), "じゅー", &[]);
        if d(1) > 0 {
            s += &hiragana(DIGITS[d(1)]);
        }
        s
    };
    let mut out = String::new();
    for (u, name) in [(1_000_000_000_000, "ちょー"), (100_000_000, "おく"), (10_000, "まん"), (1, "")] {
        let g = n / u % 10_000;
        if g > 0 {
            out += &group(g);
            out += name;
        }
    }
    out
}

/// A number with what is counted, where that changes how either is spoken. `month` is whether a month comes before it.
fn counted(n: u64, what: &str, month: bool) -> Option<String> {
    let (ten, one) = (n / 10 * 10, n % 10);
    let rest = |s: &str| if ten > 0 { number(ten) + s } else { s.to_string() };
    // Words that do not take the usual numbers.
    let own = match (what, n) {
        ("人", 1) => "ひとり",
        ("人", 2) => "ふたり",
        ("日", 1) if month => "ついたち",
        ("日" | "日間", 2) => "ふつか",
        ("日" | "日間", 3) => "みっか",
        ("日" | "日間", 4) => "よっか",
        ("日" | "日間", 5) => "いつか",
        ("日" | "日間", 6) => "むいか",
        ("日" | "日間", 7) => "なのか",
        ("日" | "日間", 8) => "よーか",
        ("日" | "日間", 9) => "ここのか",
        ("日" | "日間", 10) => "とーか",
        ("日" | "日間", 14) => "じゅーよっか",
        ("日" | "日間", 20) => "はつか",
        ("日" | "日間", 24) => "にじゅーよっか",
        ("歳" | "才", 20) => "はたち",
        ("つ", 1..=9) => ["ひとつ", "ふたつ", "みっつ", "よっつ", "いつつ", "むっつ", "ななつ", "やっつ", "ここのつ"][n as usize - 1],
        _ => "",
    };
    if !own.is_empty() {
        return Some(format!("{own}{}", if what == "日間" { "かん" } else { "" }));
    }
    let (read, kind) = match what {
        "人" => ("にん", 'y'),
        "年" => ("ねん", 'y'),
        "年間" => ("ねんかん", 'y'),
        "円" => ("えん", 'y'),
        "時" => ("じ", 'j'),
        "時間" => ("じかん", 'j'),
        "月" => ("がつ", 'g'),
        "日" => ("にち", ' '),
        "日間" => ("にちかん", ' '),
        "分" => ("ふん", 'h'),
        "分間" => ("ふんかん", 'h'),
        "本" => ("ほん", 'h'),
        "匹" => ("ひき", 'h'),
        "杯" => ("はい", 'h'),
        "回" => ("かい", 'k'),
        "回目" => ("かいめ", 'k'),
        "階" => ("かい", 'k'),
        "個" => ("こ", 'k'),
        "か月" | "カ月" | "ヶ月" | "ヵ月" | "ケ月" | "箇月" => ("かげつ", 'k'),
        "歳" | "才" => ("さい", 's'),
        "冊" => ("さつ", 's'),
        "週間" => ("しゅーかん", 's'),
        "世紀" => ("せーき", 's'),
        "点" => ("てん", 't'),
        "頭" => ("とー", 't'),
        _ => return None,
    };
    // What begins with an h gets harder after some numbers.
    let changed = |to: [&str; 3]| ["ほ", "ひ", "は"].iter().zip(to).find_map(|(a, b)| Some(format!("{b}{}", read.strip_prefix(*a)?)));
    let p = || changed(["ぽ", "ぴ", "ぱ"]).unwrap_or_else(|| read.replacen('ふ', "ぷ", 1));
    Some(match (kind, one) {
        ('y' | 'j', 4) => rest("よ") + read,
        ('j' | 'g', 7) => rest("しち") + read,
        ('j' | 'g', 9) => rest("く") + read,
        ('g', 4) => rest("し") + read,
        ('h', 3) if read.starts_with('ふ') => number(n) + &p(),
        ('h', 3) => number(n) + &changed(["ぼ", "び", "ば"]).unwrap_or_default(),
        ('h', 4) if read.starts_with('ふ') => number(n) + &p(),
        ('h' | 'k' | 's' | 't', 1) => rest("いっ") + &if kind == 'h' { p() } else { read.into() },
        ('h' | 'k', 6) => rest("ろっ") + &if kind == 'h' { p() } else { read.into() },
        ('h' | 'k' | 's' | 't', 8) => rest("はっ") + &if kind == 'h' { p() } else { read.into() },
        ('h' | 'k' | 's' | 't', 0) if n % 100 > 0 => {
            number(n).trim_end_matches('ー').to_string() + "っ" + &if kind == 'h' { p() } else { read.into() }
        }
        ('h' | 'k', 0) if n % 1000 > 0 => {
            number(n).trim_end_matches('く').to_string() + "っ" + &if kind == 'h' { p() } else { read.into() }
        }
        ('k', 3) if what == "階" => number(n) + "がい",
        _ => number(n) + read,
    })
}

/// The value of a number in Chinese signs.
fn value(signs: &[char]) -> Option<u64> {
    let digit = |c: char| SIGNS.chars().position(|d| d == c).map(|d| d as u64);
    // One after the other, as in a year.
    if signs.len() > 1 && signs.iter().all(|c| digit(*c).is_some()) {
        return signs.iter().try_fold(0u64, |n, c| n.checked_mul(10)?.checked_add(digit(*c)?));
    }
    let (mut all, mut group, mut last) = (0u64, 0u64, None);
    for c in signs {
        if let Some(d) = digit(*c) {
            last = Some(d);
            continue;
        }
        let small = [('十', 10), ('百', 100), ('千', 1000)].iter().find(|u| u.0 == *c);
        if let Some((_, u)) = small {
            group += last.take().unwrap_or(1) * u;
            continue;
        }
        let u = [('万', 10_000u64), ('億', 100_000_000), ('兆', 1_000_000_000_000)].iter().find(|u| u.0 == *c)?.1;
        all = all.checked_add((group + last.take().unwrap_or(0)).max(1).checked_mul(u)?)?;
        group = 0;
    }
    Some(all + group + last.unwrap_or(0))
}

/// A number in Chinese signs, which is how the dictionary knows them.
fn in_signs(n: u64) -> String {
    let sign = |d: u64| SIGNS.chars().nth(d as usize).unwrap_or('〇');
    if n == 0 {
        return "〇".into();
    }
    let group = |n: u64| {
        let mut s = String::new();
        for (u, name) in [(1000, "千"), (100, "百"), (10, "十"), (1, "")] {
            match n / u % 10 {
                0 => {}
                1 if u > 1 => s += name,
                d => {
                    s.push(sign(d));
                    s += name;
                }
            }
        }
        s
    };
    [(1_000_000_000_000, "兆"), (100_000_000, "億"), (10_000, "万"), (1, "")]
        .iter()
        .filter(|(u, _)| n / u % 10_000 > 0)
        .map(|(u, name)| group(n / u % 10_000) + name)
        .collect()
}

/// Write the numbers in a text the way the dictionary knows them, and our letters and digits the way we do.
pub fn written_out(text: &str) -> String {
    let all: Vec<char> =
        text.chars().map(|c| if matches!(c, '！'..='～') { char::from_u32(c as u32 - 0xfee0).unwrap_or(c) } else { c }).collect();
    let digit = |i: usize| all.get(i).is_some_and(char::is_ascii_digit);
    let each = |s: &[char]| s.iter().map(|c| DIGITS[c.to_digit(10).unwrap_or(0) as usize]).collect::<String>();
    let (mut out, mut i) = (String::new(), 0);
    while i < all.len() {
        let money = [('¥', "円"), ('$', "ドル"), ('€', "ユーロ")].iter().find(|m| m.0 == all[i] && digit(i + 1));
        i += money.is_some() as usize;
        if !digit(i) {
            // The signs of a sum, in front of a number.
            let sum = [('=', "イコール"), ('×', "かける"), ('÷', "わる"), ('+', "たす"), ('−', "ひく")].iter().find(|s| s.0 == all[i]);
            match sum.filter(|_| !out.is_empty() && (digit(i + 1) || all.get(i + 1) == Some(&' ') && digit(i + 2))) {
                Some((_, name)) => out += name,
                None => out.push(all[i]),
            }
            i += 1;
            continue;
        }
        let from = i;
        let mut whole: Vec<char> = vec![];
        while digit(i) || all.get(i) == Some(&',') && (1..=3).all(|k| digit(i + k)) && !digit(i + 4) {
            whole.extend((all[i] != ',').then_some(all[i]));
            i += 1;
        }
        let dash = |i: usize| matches!(all.get(i), Some('-' | '–' | '~' | '〜')) && digit(i + 1);
        // A telephone number, or one that is not for counting.
        if whole.len() > 1 && whole[0] == '0' || whole.len() > 15 {
            out += &each(&all[from..i]);
            while dash(i) {
                let start = i + 1;
                i = start;
                while digit(i) {
                    i += 1;
                }
                out += "ノ";
                out += &each(&all[start..i]);
            }
            continue;
        }
        let Ok(n) = whole.iter().collect::<String>().parse::<u64>() else { continue };
        out += &in_signs(n);
        if all.get(i) == Some(&'.') && digit(i + 1) {
            let start = i + 1;
            i = start;
            while digit(i) {
                i += 1;
            }
            out += "テン";
            out += &each(&all[start..i]);
        } else if all.get(i) == Some(&':') && digit(i + 1) && digit(i + 2) && !digit(i + 3) {
            out.push('時');
            let m = all[i + 1..i + 3].iter().collect::<String>().parse().unwrap_or(0);
            if m > 0 {
                out += &in_signs(m);
                out.push('分');
            }
            i += 3;
        } else if dash(i) {
            out += "から";
            i += 1;
        }
        if let Some((_, name)) = money {
            out += name;
        }
        // Measures in our letters.
        let units = [
            ("%", "パーセント"),
            ("km", "キロメートル"),
            ("cm", "センチメートル"),
            ("mm", "ミリメートル"),
            ("kg", "キログラム"),
            ("GB", "ギガバイト"),
            ("MB", "メガバイト"),
            ("°C", "度"),
            ("℃", "度"),
            ("m", "メートル"),
            ("g", "グラム"),
        ];
        let unit = units.iter().find(|u| {
            let n = u.0.chars().count();
            all[i..].iter().take(n).collect::<String>() == u.0 && !all.get(i + n).is_some_and(char::is_ascii_alphabetic)
        });
        if let Some((u, name)) = unit {
            out += name;
            i += u.chars().count();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, spoken: &str, kind: &str) -> Word {
        Word { text: text.into(), spoken: spoken.into(), kind: kind.into() }
    }

    #[test]
    fn kana_sound_as_they_should() {
        for (k, want) in [
            ("こんにちわ", "koɲɲiʨiβa"),
            ("とーきょー", "toːkʲoː"),
            ("がっこー", "ɡaʔkoː"),
            ("しんぶん", "ɕimbɯɴ"),
            ("てんき", "teŋkʲi"),
            ("ちゃ", "ʨa"),
            ("ふぁん", "ɸaɴ"),
            ("さんじ", "saɲʥi"),
            ("いい", "iː"),
            ("", ""),
        ] {
            assert_eq!(word(k), want, "{k}");
        }
        assert_eq!(hiragana("トーキョー"), "とーきょー");
    }

    #[test]
    fn endings_belong_to_their_word() {
        let hiraki = [
            w("開き", "ヒラキ", "動詞,自立"),
            w("まし", "マシ", "助動詞,*"),
            w("た", "タ", "助動詞,*"),
            w("PDF", "", "名詞,一般"),
            w("は", "ワ", "助詞,係助詞"),
        ];
        assert_eq!(sounds(&hiraki, &|w| format!("[{w}]")), "çiɾakʲimaɕita [PDF] βa");
        // What something is stands by itself.
        let sensei = [w("先生", "センセイ", "名詞,一般"), w("でしょ", "デショ", "助動詞,*"), w("う", "ウ", "助動詞,*")];
        assert_eq!(sounds(&sensei, &|_| String::new()), "seɴseː deɕoː");
        let asking = [w("閉め", "シメ", "動詞,自立"), w("て", "テ", "助詞,接続助詞"), w("ください", "クダサイ", "動詞,非自立")];
        assert_eq!(sounds(&asking, &|_| String::new()), "ɕimete kɯdasai");
    }

    #[test]
    fn numbers_as_they_are_spoken() {
        let n = |s: &str| w(s, "", "名詞,数");
        let what = |s: &str| w(s, "", "名詞,接尾");
        for (words, want) in [
            (vec![n("百"), n("五"), n("十")], "ひゃくごじゅー"),
            (vec![n("九"), what("時")], "くじ"),
            (vec![n("十"), what("分")], "じゅっぷん"),
            (vec![n("二"), what("人")], "ふたり"),
            (vec![n("三"), what("本")], "さんぼん"),
            (vec![n("八"), n("百"), what("回")], "はっぴゃっかい"),
            (vec![n("五"), what("月"), n("一"), what("日")], "ごがつ ついたち"),
            (vec![n("二"), n("〇"), n("二"), n("四"), what("年")], "にせんにじゅーよねん"),
            (vec![n("二"), n("万"), n("三"), n("千"), what("円")], "にまんさんぜんえん"),
            (vec![n("二"), n("十"), what("歳")], "はたち"),
            (vec![n("六"), what("匹")], "ろっぴき"),
        ] {
            let want = want.split(' ').map(word).collect::<Vec<_>>().join(" ");
            assert_eq!(sounds(&words, &|_| String::new()), want);
        }
    }

    #[test]
    fn numbers_as_the_dictionary_knows_them() {
        for (t, want) in [
            ("150", "百五十"),
            ("3,800円", "三千八百円"),
            ("14:07", "十四時七分"),
            ("9:00", "九時"),
            ("２０２６年", "二千二十六年"),
            ("3.14", "三テンイチヨン"),
            ("50%", "五十パーセント"),
            ("20000人", "二万人"),
            ("03-1234", "ゼロサンノイチニサンヨン"),
            ("3-5日", "三から五日"),
            ("¥500", "五百円"),
            ("10 km", "十 km"),
            ("10km", "十キロメートル"),
            ("5 × 3 = 15", "五 かける 三 イコール 十五"),
            ("ＯＫです", "OKです"),
            ("一番", "一番"),
        ] {
            assert_eq!(written_out(t), want, "{t}");
        }
        for n in [1, 10, 11, 105, 1000, 2026, 10_000, 120_305, 100_000_000] {
            assert_eq!(value(&in_signs(n).chars().collect::<Vec<_>>()), Some(n));
        }
    }
}
