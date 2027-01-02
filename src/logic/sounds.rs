//! The natural voice speaks sounds, not letters. How English sounds is known to its engine. For the other languages that
//! it speaks, that is worked out here and by another program, in the way that the voice has learned them.

use super::kana;
use super::tongues::Tongue;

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

/// Everybody who can speak with the natural voice: the language, what the engine calls them, their name, and who they
/// sound like. Those that sound best come first.
pub const VOICES: [(&str, &str, &str, &str); 54] = [
    ("en", "af_heart", "Heart", "female"),
    ("en", "af_bella", "Bella", "female"),
    ("en", "af_nicole", "Nicole", "female"),
    ("en", "af_aoede", "Aoede", "female"),
    ("en", "af_kore", "Kore", "female"),
    ("en", "af_sarah", "Sarah", "female"),
    ("en", "af_nova", "Nova", "female"),
    ("en", "af_alloy", "Alloy", "female"),
    ("en", "af_sky", "Sky", "female"),
    ("en", "af_jessica", "Jessica", "female"),
    ("en", "af_river", "River", "female"),
    ("en", "am_michael", "Michael", "male"),
    ("en", "am_fenrir", "Fenrir", "male"),
    ("en", "am_puck", "Puck", "male"),
    ("en", "am_echo", "Echo", "male"),
    ("en", "am_eric", "Eric", "male"),
    ("en", "am_liam", "Liam", "male"),
    ("en", "am_onyx", "Onyx", "male"),
    ("en", "am_adam", "Adam", "male"),
    ("en", "am_santa", "Santa", "male"),
    ("en", "bf_emma", "Emma", "female, British"),
    ("en", "bf_isabella", "Isabella", "female, British"),
    ("en", "bf_alice", "Alice", "female, British"),
    ("en", "bf_lily", "Lily", "female, British"),
    ("en", "bm_george", "George", "male, British"),
    ("en", "bm_fable", "Fable", "male, British"),
    ("en", "bm_lewis", "Lewis", "male, British"),
    ("en", "bm_daniel", "Daniel", "male, British"),
    ("es", "ef_dora", "Dora", "female"),
    ("es", "em_alex", "Alex", "male"),
    ("es", "em_santa", "Santa", "male"),
    ("fr", "ff_siwis", "Siwis", "female"),
    ("hi", "hf_alpha", "Alpha", "female"),
    ("hi", "hf_beta", "Beta", "female"),
    ("hi", "hm_omega", "Omega", "male"),
    ("hi", "hm_psi", "Psi", "male"),
    ("it", "if_sara", "Sara", "female"),
    ("it", "im_nicola", "Nicola", "male"),
    ("ja", "jf_alpha", "Alpha", "female"),
    ("ja", "jf_gongitsune", "Gongitsune", "female"),
    ("ja", "jf_tebukuro", "Tebukuro", "female"),
    ("ja", "jf_nezumi", "Nezumi", "female"),
    ("ja", "jm_kumo", "Kumo", "male"),
    ("pt", "pf_dora", "Dora", "female"),
    ("pt", "pm_alex", "Alex", "male"),
    ("pt", "pm_santa", "Santa", "male"),
    ("zh", "zf_xiaoxiao", "Xiaoxiao", "female"),
    ("zh", "zf_xiaobei", "Xiaobei", "female"),
    ("zh", "zf_xiaoyi", "Xiaoyi", "female"),
    ("zh", "zf_xiaoni", "Xiaoni", "female"),
    ("zh", "zm_yunyang", "Yunyang", "male"),
    ("zh", "zm_yunjian", "Yunjian", "male"),
    ("zh", "zm_yunxia", "Yunxia", "male"),
    ("zh", "zm_yunxi", "Yunxi", "male"),
];

/// A certain voice, if it speaks this language.
pub fn voice(lang: &str, id: &str) -> Option<(&'static str, From)> {
    let v = VOICES.iter().find(|v| v.0 == lang && v.1 == id)?;
    Some((v.1, ALL.iter().find(|a| a.0 == lang)?.2))
}

/// What espeak-ng calls a language, where it does not go by the usual letters.
pub fn plain_name(lang: &str) -> &str {
    match lang {
        "zh" => "cmn",
        "pt" => "pt-br",
        "fr" => "fr-fr",
        "en" => "en-us",
        l => l,
    }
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

/// The sounds of a language that none of the natural voices has learned, in those of English, which all of them can
/// make: the way that somebody speaks it who has only heard of it.
pub fn with_accent(s: &str) -> String {
    const LONG: [(&str, &str); 23] = [
        ("t\u{255}", "\u{2a7}"),
        ("d\u{291}", "\u{2a4}"),
        ("t\u{282}", "\u{2a7}"),
        ("d\u{290}", "\u{2a4}"),
        ("\u{254}\u{f8}", "Y"),
        ("\u{254}\u{28f}", "Y"),
        ("\u{153}y", "W"),
        ("\u{25b}i", "A"),
        ("\u{28c}u", "O"),
        ("e\u{2d0}", "A"),
        ("o\u{2d0}", "O"),
        ("\u{f8}\u{2d0}", "\u{25c}\u{279}"),
        ("j\u{2b2}", "j"),
        ("\u{272}\u{2b2}", "\u{272}"),
        // What comes after a soft consonant is soft enough.
        ("\u{2b2}i", "i"),
        ("\u{2b2}\u{2c8}i", "\u{2c8}i"),
        ("\u{2b2}\u{2cc}i", "\u{2cc}i"),
        ("\u{2b2}j", "j"),
        ("\u{2b2} ", " "),
        ("\u{25c} ", "\u{259}\u{279} "),
        ("\u{250} ", "\u{259}\u{279} "),
        ("y\u{2d0}", "u"),
        ("\u{26b}\u{2b2}", "l"),
    ];
    let mut s = format!("{s} ");
    for (a, b) in LONG {
        s = s.replace(a, b);
    }
    let mut out = String::new();
    for c in s.trim_end().chars() {
        out += match c {
            'a' | '\u{251}' | '\u{252}' => "\u{251}",
            'e' | '\u{e6}' => "\u{25b}",
            'o' => "\u{254}",
            'y' => "u",
            '\u{28f}' | '\u{26f}' | '\u{275}' => "\u{28a}",
            '\u{f8}' | '\u{153}' | '\u{276}' => "\u{25c}",
            '\u{268}' => "\u{26a}",
            '\u{264}' => "\u{28c}",
            '\u{250}' => "\u{259}",
            '\u{e7}' | '\u{255}' | '\u{282}' => "\u{283}",
            '\u{291}' | '\u{290}' => "\u{292}",
            'x' | '\u{3c7}' | 'c' | 'q' => "k",
            'r' | '\u{27e}' | '\u{280}' | '\u{281}' | '\u{27b}' | '\u{27d}' => "\u{279}",
            '\u{263}' | '\u{25f}' | '\u{262}' | 'g' => "\u{261}",
            '\u{3b2}' | '\u{28b}' => "v",
            '\u{278}' => "f",
            '\u{272}' => "nj",
            '\u{28e}' => "lj",
            '\u{266}' | '\u{127}' => "h",
            '\u{26b}' | '\u{26d}' | '\u{26c}' | '\u{29f}' => "l",
            '\u{2a6}' => "ts",
            '\u{2a3}' => "dz",
            '\u{288}' => "t",
            '\u{256}' => "d",
            '\u{273}' => "n",
            '\u{271}' => "m",
            '\u{2b2}' => "j",
            '\u{303}' => "n",
            // Everything that only says how long, how breathy or how high, and the stops in the throat.
            '\u{2d0}' | '\u{2d1}' | '\u{2b0}' | '\u{2b7}' | '\u{2e4}' | '\u{2e0}' | '\u{294}' | '\u{295}' | '0'..='9' => "",
            _ => {
                out.push(c);
                continue;
            }
        };
    }
    out
}

// ---- Japanese -------------------------------------------------------------------------------------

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
    use super::super::hanzi::Hanzi;
    use super::*;

    #[test]
    fn a_voice_for_each_language_that_it_speaks() {
        assert_eq!(speaks(&["fr"]), Some(("ff_siwis", From::Espeak("fr-fr"))));
        assert_eq!(speaks(&["zh-cn", "zh"]).map(|s| s.1), Some(From::Pinyin));
        assert_eq!(speaks(&["en"]).map(|s| s.1), Some(From::Engine));
        assert_eq!(speaks(&["de"]), None);
        // The usual one is the first of them, and a woman.
        assert!(ALL.iter().all(|a| VOICES.iter().find(|v| v.1 == a.1).is_some_and(|v| v.3 == "female")));
        for (lang, id, from) in ALL {
            assert_eq!(VOICES.iter().find(|v| v.0 == lang).map(|v| v.1), Some(id));
            assert_eq!(voice(lang, id), Some((id, from)));
        }
        assert_eq!(voice("fr", "af_heart"), None);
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
    fn other_languages_get_an_accent() {
        // Die Bibliothek öffnet um neun Uhr. Kinder zahlen nichts.
        assert_eq!(with_accent("diː bˌɪblɪoːtˈeːk ˈœfnət ʊm nˈɔøn ˈuːɾ"), "di bˌɪblɪOtˈAk ˈɜfnət ʊm nˈYn ˈuɹ");
        assert_eq!(with_accent("kˈɪndɜ ʦˈɑːlən nˈɪçts"), "kˈɪndəɹ tsˈɑlən nˈɪʃts");
        assert_eq!(with_accent(""), "");
        // Nothing is left that the voices have not learned: Russian, Polish, Turkish, Vietnamese.
        let odd = "çxʁɾryøœɯɨɲʎʲʦː\u{303}0123456789";
        for e in ["bʲibɭʲiʌtʲˈeka ʌtkryvˈɑjiʦʌ", "dʑˈɛtɕi ɲʲɛ pwˈaʦɔ\u{303}", "kytøphanˈɛ aʧɯɫˈɯjɔr", "vˈiɛ6n mˈəː4"]
        {
            let s = with_accent(e);
            assert!(!s.is_empty() && !s.chars().any(|c| odd.contains(c)) && !s.contains("jj"), "{s}");
        }
    }

    /// Whatever somebody writes, a voice has to get over it.
    #[test]
    fn nothing_brings_it_down() {
        let signs: Vec<char> = "aZé ß 0123456789 .,:;!?-–—~%/=×÷+−$€¥￥°℃()「」『』《》“”«»„¿¡…·\n\t\u{0}\u{200d}\u{fe0f}😀👍 在九点图书馆的一二三十百千万亿零〇年月日 \
            図書館はひらがなカタカナーッンャュョァヴ々ゝ時分人本匹 ９０：Ａ％ हिन्दी। Привет مرحبا 한국어 ไทย αΩ km kg GB °C ^(en)(fr) ʒɑ̃"
            .chars()
            .collect();
        let model = "0 0 0 0\n".repeat(5) + &"一:-1,九:-2\n".repeat(4);
        let hanzi =
            Hanzi::new("{}", r#"{"图书": [["tú"], ["shū"]], "九点": [["jiǔ"]]}"#, "九点 5 t\n图书 3 n\n图书馆 9 n\n".into(), &model)
                .unwrap();
        let dir = std::env::var("WAPPLES_SOUNDS").ok();
        let words = dir.and_then(|d| super::super::words::Dictionary::open(std::path::Path::new(&d)));
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n
        };
        for i in 0..10_000 {
            let long = next(if i % 50 == 0 { 400 } else { 24 });
            let t: String = (0..long).map(|_| signs[next(signs.len())]).collect();
            hanzi.sounds(&t, &|w| w.to_uppercase());
            let all = pieces(&t);
            together(&all, &[]);
            from_espeak(&t);
            kana::written_out(&t);
            let word = |s: &str, kind: &str| super::super::words::Word { text: s.into(), spoken: s.into(), kind: kind.into() };
            kana::sounds(&[word(&t, "名詞,一般"), word("四", "名詞,数"), word(&t, "名詞,接尾"), word(&t, "助動詞,*")], &|w| w.into());
            if let Some(w) = words.as_ref().filter(|_| i < 2000) {
                japanese(&t, w, &|w| w.into());
            }
            let prose = super::super::prose::in_words(&t);
            super::super::prose::breaths(&prose);
            let parts = super::super::tongues::parts(&t, [None, Some(&["ja"][..]), Some(&["fr"][..])][i % 3]);
            // None of it is lost.
            assert_eq!(parts.into_iter().map(|p| p.0).collect::<String>(), t);
        }
    }

    /// Against what the original makes of whole sentences: `WAPPLES_SOUNDS` is a folder with `zh.txt` and `ja.txt`, each
    /// line a sentence and its sounds with a tab in between, and with the dictionaries.
    #[test]
    fn as_the_original() {
        let Ok(dir) = std::env::var("WAPPLES_SOUNDS") else { return };
        let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
        let hanzi = Hanzi::new(&read("pinyin_dict.json"), &read("phrases_dict.json"), read("dict.txt"), &read("hmm.model")).unwrap();
        let begun = std::time::Instant::now();
        let words = super::super::words::Dictionary::open(std::path::Path::new(&dir)).unwrap();
        println!("the dictionary is open after {:?}", begun.elapsed());
        // The words of each sentence, as MeCab has them.
        for l in read("ja.words").lines() {
            let (t, want) = l.split_once('\t').unwrap();
            let got = words.read(t).into_iter().map(|w| w.text).collect::<Vec<_>>().join("|");
            if got != want {
                println!("{t}\n  MeCab {want}\n  ours  {got}");
            }
        }
        for (f, sounds) in [
            ("zh.txt", &(|t: &str| hanzi.sounds(t, &|w| w.into())) as &dyn Fn(&str) -> String),
            ("ja.txt", &|t: &str| japanese(t, &words, &|w| w.into())),
        ] {
            // Spaces say less than all the rest.
            let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            let (mut same, mut near, mut all) = (0, 0, 0);
            for l in read(f).lines() {
                let (t, want) = l.split_once('\t').unwrap();
                let got = sounds(t);
                (all, same) = (all + 1, same + (got == want) as i32);
                near += (bare(&got) == bare(want)) as i32;
                if got != want {
                    println!("{t}\n  theirs {want}\n  ours   {got}");
                }
            }
            println!("{f}: {same} of {all} sentences are the same, and {near} but for spaces");
        }
    }
}
