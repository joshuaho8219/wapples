//! Which language a text is in, so that a voice for it can be found. Another one would only stumble over it.

/// A language as the beginnings of the names that Windows has for it, such as "de" for "de-AT".
pub type Tongue = &'static [&'static str];

pub const ENGLISH: Tongue = &["en"];

/// The little words that nearly every sentence has one of.
const WORDS: [(Tongue, &str); 16] = [
    (
        ENGLISH,
        "the and of to is that it for you with are this was have not be they at from which will can about your what there has been would \
were his her she he we but by as an or if when who how",
    ),
    (
        &["de"],
        "der die das und ist nicht ein eine einen den von mit sich des auf für im dem sie ich auch es werden aus er hat dass wir nach wird \
bei einer um am sind noch wie über zum haben nur oder aber vor zur bis mehr durch man sein kann wurde nichts ihre ihr uns",
    ),
    (
        &["fr"],
        "le la les des et est une un du que qui dans pour pas sur au avec ce il elle sont plus par je vous nous mais ou se ses son sa cette \
ces être aux leur à été était ont j'ai c'est d'un d'une l'on",
    ),
    (
        &["es"],
        "el la los las de que y en un una es por con para no se del al lo como más pero sus su le ha este esta está son entre cuando muy \
sin sobre también fue hasta hay donde nos ya todo",
    ),
    (
        &["it"],
        "il lo la gli le di che e è un una per non con sono del della dei delle nel nella al alla da si come più anche ma ha questo questa \
essere dal dalla ci suo sua molto quando alle",
    ),
    (
        &["pt"],
        "o os as de que e do da em um uma para com não é no na por mais dos das se foi ao são como mas ele ela seu sua está você ou \
também pela pelo até isso muito nos já",
    ),
    (
        &["nl"],
        "de het een en van is dat niet op te zijn voor met die aan er om ook als bij maar naar hij zij ze wordt door heeft uit nog over \
worden deze dan wel hebben kan je geen",
    ),
    (
        &["pl"],
        "i w na z nie się do jest to że o jak za ale po od przez dla są tak już był była było ma tylko oraz które który która może jego \
jej także bardzo ich czy",
    ),
    (
        &["sv"],
        "och i att det som en på är av för med den till inte om ett har de jag var vi kan från men så han hon ska när eller efter över \
också bara mycket",
    ),
    (
        &["da"],
        "og i at det er en på af for med den til ikke om et har de jeg var vi kan fra men så han hun skal når eller efter over også kun \
meget blev være",
    ),
    (
        &["nb", "no", "nn"],
        "og i at det er en på av for med den til ikke om et har de jeg var vi kan fra men så han hun skal når eller etter over også bare \
mye ble være",
    ),
    (
        &["fi"],
        "ja on ei se että oli ovat hän mutta kun tai myös kuin sen joka niin vain jos ole ne tämä minä sinä me te he mitä missä siellä \
hyvin paljon",
    ),
    (
        &["tr"],
        "ve bir bu için ile da de çok daha gibi olarak olan ne o var mi en kadar ama sonra değil ben sen biz her şey nasıl ya ki veya \
oldu",
    ),
    (
        &["cs"],
        "a je se na že v to s z do i o jako ale by si pro jsou který která které bylo byl byla nebo také jen už být tak jeho její ve \
jsem když po",
    ),
    (
        &["ro"],
        "și în de la cu pe nu că o un este din care pentru sunt mai se ce a au fost dar sau ca să după prin foarte acest această fi lui \
ei",
    ),
    (
        &["hu"],
        "a az és hogy nem is egy van meg de ez volt csak mint már még el ha vagy kell azt nagyon minden ki lesz voltak után ezt ön itt \
ott",
    ),
];

/// What the languages are called in English, by the last word of that.
const NAMES: [(&str, Tongue); 44] = [
    ("arabic", &["ar"]),
    ("bulgarian", &["bg"]),
    ("cantonese", &["zh-hk", "yue", "zh"]),
    ("catalan", &["ca"]),
    ("chinese", &["zh"]),
    ("croatian", &["hr"]),
    ("czech", &["cs"]),
    ("danish", &["da"]),
    ("dutch", &["nl"]),
    ("english", ENGLISH),
    ("estonian", &["et"]),
    ("finnish", &["fi"]),
    ("french", &["fr"]),
    ("german", &["de"]),
    ("greek", &["el"]),
    ("hebrew", &["he"]),
    ("hindi", &["hi"]),
    ("hungarian", &["hu"]),
    ("icelandic", &["is"]),
    ("indonesian", &["id"]),
    ("irish", &["ga"]),
    ("italian", &["it"]),
    ("japanese", &["ja"]),
    ("korean", &["ko"]),
    ("latvian", &["lv"]),
    ("lithuanian", &["lt"]),
    ("malay", &["ms"]),
    ("mandarin", &["zh-cn", "zh"]),
    ("norwegian", &["nb", "no", "nn"]),
    ("persian", &["fa"]),
    ("polish", &["pl"]),
    ("portuguese", &["pt"]),
    ("romanian", &["ro"]),
    ("russian", &["ru"]),
    ("serbian", &["sr"]),
    ("slovak", &["sk"]),
    ("slovenian", &["sl"]),
    ("spanish", &["es"]),
    ("swedish", &["sv"]),
    ("thai", &["th"]),
    ("turkish", &["tr"]),
    ("ukrainian", &["uk"]),
    ("urdu", &["ur"]),
    ("vietnamese", &["vi"]),
];

/// Languages with letters of their own. Japanese comes first, and the last one stands for ours.
const LETTERS: [Tongue; 10] =
    [&["ja"], &["ko"], &["zh"], &["ru", "uk", "bg", "sr"], &["ar", "fa", "ur"], &["he"], &["hi", "mr", "ne"], &["th"], &["el"], &[]];
const OURS: usize = 9;

/// Which of these a sign belongs to. Nothing if it is no letter.
fn letter(c: char) -> Option<usize> {
    Some(match c as u32 {
        // A long vowel, and the signs that repeat another one.
        0x3040..=0x30ff => 0,
        0xac00..=0xd7af | 0x1100..=0x11ff => 1,
        0x3400..=0x9fff | 0x3005 => 2,
        0x0400..=0x04ff => 3,
        0x0600..=0x06ff => 4,
        0x0590..=0x05ff => 5,
        0x0900..=0x097f => 6,
        0x0e00..=0x0e7f => 7,
        0x0370..=0x03ff => 8,
        _ if c.is_alphabetic() => OURS,
        _ => return None,
    })
}

/// The languages whose letters a text is written in, where that says anything.
pub fn script(text: &str) -> Option<Tongue> {
    let mut n = [0usize; 10];
    text.chars().filter_map(letter).for_each(|i| n[i] += 1);
    let all: usize = n.iter().sum();
    // Japanese is mostly written with Chinese signs, and the others tell it apart.
    if n[0] * 10 > all {
        return Some(&["ja"]);
    }
    (1..OURS).max_by_key(|i| n[*i]).filter(|i| n[*i] * 3 > all).map(|i| LETTERS[i])
}

/// Whether a language is written in letters like ours.
pub fn ours(t: Tongue) -> bool {
    !t.iter().any(|t| LETTERS.iter().any(|l| l.contains(t)))
}

/// The parts of a text in different letters, by their place in `LETTERS`. Chinese signs are at home in Japanese too, so
/// those two stay together. Nothing if there are no letters in it.
fn runs(text: &str) -> Vec<(usize, String)> {
    let mut runs: Vec<(usize, String)> = vec![];
    // What is no letter belongs to what is before it, unless it opens something.
    let mut open = String::new();
    for c in text.chars() {
        match letter(c).map(|l| if l == 2 { 0 } else { l }) {
            Some(k) if runs.last().is_none_or(|r| r.0 != k) => runs.push((k, std::mem::take(&mut open) + &c.to_string())),
            Some(_) => {
                let last = &mut runs.last_mut().expect("there is one").1;
                last.push_str(&std::mem::take(&mut open));
                last.push(c);
            }
            None if !open.is_empty()
                || matches!(c, '(' | '\u{201c}' | '\u{201e}' | '\u{ab}' | '「' | '『' | '《' | '（')
                || c.is_ascii_digit() =>
            {
                open.push(c)
            }
            None => match runs.last_mut() {
                Some(r) => r.1.push(c),
                None => open.push(c),
            },
        }
    }
    if let Some(r) = runs.last_mut() {
        r.1.push_str(&open);
    }
    // A Greek letter or two are a sign, and no Greek.
    for r in runs.iter_mut().filter(|r| matches!(r.0, 3 | 8) && r.1.chars().filter(|c| letter(*c).is_some()).count() < 3) {
        r.0 = OURS;
    }
    runs
}

/// The language of a part that is in these letters, which do not always say which one of several it is.
fn told(kind: usize, t: &str, hint: Option<Tongue>, named: Option<Tongue>) -> Option<Tongue> {
    if kind == OURS {
        return of(t).or(hint.filter(|h| ours(h)));
    }
    let by = script(t).unwrap_or(LETTERS[kind]);
    let fits = |l: &Tongue| l.iter().any(|l| by.contains(l)) || by == LETTERS[2] && l.contains(&"ja");
    hint.filter(fits).or(named.filter(fits)).or(Some(by))
}

/// The parts of a text that are to be read in different languages, each with its own as far as that can be told: an
/// English sentence may have a Chinese word in it. `hint` is the language that the text should be in.
pub fn parts(text: &str, hint: Option<Tongue>) -> Vec<(String, Option<Tongue>)> {
    let runs = runs(text);
    if runs.is_empty() {
        return vec![(text.to_string(), hint)];
    }
    let many = |own: bool| {
        runs.iter().filter(|r| (r.0 == OURS) == own).map(|r| r.1.chars().filter(|c| letter(*c).is_some()).count()).sum::<usize>()
    };
    let (foreign, home) = (many(false), many(true));
    // A word or two in our letters, such as a name, can be spoken by the voice for everything around it.
    let few = |r: &(usize, String)| {
        r.0 == OURS && foreign * 3 > home && r.1.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count() < 3
    };
    let mut out: Vec<(usize, String)> = vec![];
    for r in &runs {
        match out.last_mut() {
            Some(l) if l.0 == r.0 || few(r) || l.0 == OURS && few(l) => {
                l.0 = if r.0 == OURS { l.0 } else { r.0 };
                l.1.push_str(&r.1);
            }
            _ => out.push(r.clone()),
        }
    }
    let named = named(text);
    out.into_iter().map(|(k, t)| (t.clone(), told(k, &t, hint, named))).collect()
}

/// The same for a voice that reads everything in its own way. Only letters that it does not have are left to another.
pub fn all_in(text: &str, tongue: Tongue) -> Vec<(String, Option<Tongue>)> {
    let own = LETTERS.iter().position(|l| tongue.iter().any(|t| l.contains(t))).map(|i| if i == 2 { 0 } else { i });
    // No Chinese voice can read what is written in kana.
    let odd = |t: &str| tongue.contains(&"zh") && t.chars().any(|c| letter(c) == Some(0));
    let mut out: Vec<(String, Option<Tongue>)> = vec![];
    for (k, t) in runs(text) {
        let able = k == OURS || own == Some(k) && !odd(&t);
        let to = if able { Some(tongue) } else { told(k, &t, None, named(text)) };
        match out.last_mut().filter(|l| l.1 == to) {
            Some(l) => l.0.push_str(&t),
            None => out.push((t, to)),
        }
    }
    if out.is_empty() {
        out.push((text.to_string(), Some(tongue)));
    }
    out
}

/// The language that a text is in, as long as there is enough of it to be sure.
pub fn of(text: &str) -> Option<Tongue> {
    if let Some(s) = script(text) {
        return Some(s);
    }
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let mut points = [0f32; WORDS.len()];
    for w in low.split(|c: char| !c.is_alphabetic() && c != '\'').filter(|w| !w.is_empty()).take(300) {
        let of: Vec<usize> = (0..WORDS.len()).filter(|i| WORDS[*i].1.split_whitespace().any(|k| k == w)).collect();
        // A word that is in many of them says little.
        of.iter().for_each(|i| points[*i] += 1.0 / of.len() as f32);
    }
    let best = (0..WORDS.len()).max_by(|a, b| points[*a].total_cmp(&points[*b]))?;
    let next = (0..WORDS.len()).filter(|i| *i != best).map(|i| points[i]).fold(0.0, f32::max);
    (points[best] >= 1.5 && points[best] >= next * 1.4).then_some(WORDS[best].0)
}

/// Languages to choose from: how each is kept in the settings, its name, and something to say in it.
pub const SPOKEN: [(&str, &str, &str); 42] = [
    ("ar", "Arabic", "مرحبًا، هذا هو صوتي."),
    ("bg", "Bulgarian", "Здравейте, това е моят глас."),
    ("ca", "Catalan", "Hola, aquesta és la meva veu."),
    ("zh", "Chinese", "你好，这就是我的声音。"),
    ("hr", "Croatian", "Pozdrav, ovo je moj glas."),
    ("cs", "Czech", "Dobrý den, toto je můj hlas."),
    ("da", "Danish", "Hej, det er min stemme."),
    ("nl", "Dutch", "Hallo, zo klinkt mijn stem."),
    ("en", "English", "Hello, this is what I sound like."),
    ("et", "Estonian", "Tere, see on minu hääl."),
    ("fi", "Finnish", "Hei, tältä ääneni kuulostaa."),
    ("fr", "French", "Bonjour, voici ma voix."),
    ("de", "German", "Hallo, so klingt meine Stimme."),
    ("el", "Greek", "Γεια σας, αυτή είναι η φωνή μου."),
    ("he", "Hebrew", "שלום, זה הקול שלי."),
    ("hi", "Hindi", "नमस्ते, यह मेरी आवाज़ है।"),
    ("hu", "Hungarian", "Üdvözlöm, ez az én hangom."),
    ("is", "Icelandic", "Halló, þetta er röddin mín."),
    ("id", "Indonesian", "Halo, inilah suara saya."),
    ("ga", "Irish", "Dia duit, seo é mo ghuth."),
    ("it", "Italian", "Ciao, questa è la mia voce."),
    ("ja", "Japanese", "こんにちは、これが私の声です。"),
    ("ko", "Korean", "안녕하세요, 이것이 제 목소리입니다."),
    ("lv", "Latvian", "Sveiki, šī ir mana balss."),
    ("lt", "Lithuanian", "Sveiki, tai mano balsas."),
    ("ms", "Malay", "Helo, inilah suara saya."),
    ("nb", "Norwegian", "Hei, dette er stemmen min."),
    ("fa", "Persian", "سلام، این صدای من است."),
    ("pl", "Polish", "Cześć, tak brzmi mój głos."),
    ("pt", "Portuguese", "Olá, esta é a minha voz."),
    ("ro", "Romanian", "Bună, aceasta este vocea mea."),
    ("ru", "Russian", "Здравствуйте, это мой голос."),
    ("sr", "Serbian", "Здраво, ово је мој глас."),
    ("sk", "Slovak", "Dobrý deň, toto je môj hlas."),
    ("sl", "Slovenian", "Pozdravljeni, to je moj glas."),
    ("es", "Spanish", "Hola, así suena mi voz."),
    ("sv", "Swedish", "Hej, så här låter min röst."),
    ("th", "Thai", "สวัสดีค่ะ นี่คือเสียงของฉัน"),
    ("tr", "Turkish", "Merhaba, sesim böyle."),
    ("uk", "Ukrainian", "Вітаю, це мій голос."),
    ("ur", "Urdu", "ہیلو، یہ میری آواز ہے۔"),
    ("vi", "Vietnamese", "Xin chào, đây là giọng nói của tôi."),
];

/// A language by how it is kept in the settings.
pub fn by_code(code: &str) -> Option<Tongue> {
    NAMES.iter().map(|n| n.1).find(|t| t[0] == code)
}

/// How a language is kept there: "zh" for "zh-hk" too.
pub fn code(t: Tongue) -> &'static str {
    t[0].split('-').next().unwrap_or(t[0])
}

/// How well one of Windows' voices suits a language, the less the better, given the name that Windows has for the voice's
/// own, and for the one used here. Nothing if it does not speak it.
pub fn rank(t: Tongue, voice: &str, woman: bool, home: &str) -> Option<(usize, bool, bool)> {
    let low = voice.to_lowercase();
    // Of the names for a language, those that come first fit best.
    let place = t.iter().position(|l| low.strip_prefix(l).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')))?;
    Some((place, !woman, voice != home))
}

/// The language that goes by this name in English, such as "Brazilian Portuguese".
pub fn named(name: &str) -> Option<Tongue> {
    let low = name.to_lowercase();
    let mut words = low.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty());
    words.find_map(|w| NAMES.iter().find(|n| n.0 == w).map(|n| n.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_woman_from_here_reads_it_first() {
        let all = [("de-DE", false), ("de-AT", true), ("de-DE", true), ("en-US", true), ("den-XX", true)];
        let best = |t: Tongue, home: &str| {
            let ranked = all.iter().enumerate().filter_map(|(i, v)| Some((rank(t, v.0, v.1, home)?, i)));
            ranked.min().map(|r| r.1)
        };
        assert_eq!(best(&["de"], "de-DE"), Some(2));
        assert_eq!(best(&["de"], "de-AT"), Some(1));
        assert_eq!(best(&["de"], "en-US"), Some(1), "any woman");
        assert_eq!((best(ENGLISH, "de-DE"), best(&["fr"], "de-DE")), (Some(3), None));
        // Of several names, the first one fits best, whoever it is.
        assert!(rank(&["zh-hk", "zh"], "zh-HK", false, "") < rank(&["zh-hk", "zh"], "zh-CN", true, "zh-CN"));
    }

    #[test]
    fn letters_say_which_language() {
        for (t, want) in [
            ("Это погода на завтра.", Some("ru")),
            ("明日は雨です。", Some("ja")),
            ("明天会下雨。", Some("zh")),
            ("내일은 비가 옵니다.", Some("ko")),
            ("Tomorrow it will rain.", None),
            ("42 + 7 = 49", None),
            ("Es ist Mittag, sch\u{f6}ne Gr\u{fc}\u{df}e.", None),
            ("いま正午です。", Some("ja")),
            ("The word 你好 means hello in Chinese.", None),
        ] {
            assert_eq!(script(t).map(|l| l[0]), want, "{t}");
        }
    }

    #[test]
    fn each_part_in_its_own_language() {
        let all = |t: &str, hint: Option<Tongue>| {
            parts(t, hint).into_iter().map(|(t, l)| format!("{}: {t}", l.map_or("?", |l| l[0]))).collect::<Vec<_>>()
        };
        for (t, want) in [
            ("The library is open.", &["?: The library is open."][..]),
            ("In Chinese, this is “早上好”.", &["?: In Chinese, this is ", "zh: “早上好”."]),
            ("“Library” is 図書館 in Japanese.", &["?: “Library” is ", "ja: 図書館 ", "?: in Japanese."]),
            ("In Japanese, good morning is おはようございます。", &["?: In Japanese, good morning is ", "ja: おはようございます。"]),
            ("我用 Windows 工作。", &["zh: 我用 Windows 工作。"]),
            ("PDFを送ってください。", &["ja: PDFを送ってください。"]),
            ("The Russian word is привет, and it is short.", &["?: The Russian word is ", "ru: привет, ", "en: and it is short."]),
            ("The angle α is small.", &["?: The angle α is small."]),
            ("42", &["?: 42"]),
        ] {
            assert_eq!(all(t, None), want);
        }
        // What it should be in only counts where the letters fit.
        assert_eq!(all("東京", Some(&["ja"])), ["ja: 東京"]);
        assert_eq!(all("Done:", Some(&["ja"])), ["?: Done:"]);
        assert_eq!(all("Guten Tag!", Some(&["de"])), ["de: Guten Tag!"]);
    }

    #[test]
    fn one_language_for_everything() {
        let all =
            |t: &str, l: Tongue| all_in(t, l).into_iter().map(|(t, l)| format!("{}: {t}", l.map_or("?", |l| l[0]))).collect::<Vec<_>>();
        let (fr, ja, zh): (Tongue, Tongue, Tongue) = (&["fr"], &["ja"], &["zh"]);
        for (t, l, want) in [
            ("The library is open.", fr, &["fr: The library is open."][..]),
            ("In Chinese, this is “早上好”, I think.", fr, &["fr: In Chinese, this is ", "zh: “早上好”, ", "fr: I think."]),
            ("PDFを送ってください。", ja, &["ja: PDFを送ってください。"]),
            ("图书馆九点开门。", ja, &["ja: 图书馆九点开门。"]),
            ("图书馆 Library おはよう", zh, &["zh: 图书馆 Library ", "ja: おはよう"]),
            ("42", fr, &["fr: 42"]),
        ] {
            assert_eq!(all(t, l), want);
        }
    }

    #[test]
    fn every_language_to_choose_has_something_to_say() {
        for (code, name, text) in SPOKEN {
            let t = by_code(code).unwrap_or_else(|| panic!("{code}"));
            assert_eq!(super::code(t), code);
            assert_eq!(named(name).map(super::code), Some(code), "{name}");
            // In its own letters.
            let own = parts(text, Some(t));
            assert_eq!(own.len(), 1, "{text}");
            assert_eq!(own[0].1.map(super::code), Some(code), "{text}");
        }
        assert!(SPOKEN.windows(2).all(|w| w[0].1 < w[1].1));
        assert_eq!((by_code("zh").map(super::code), by_code("nonsense")), (Some("zh"), None));
        assert_eq!(named("Cantonese").map(super::code), Some("zh"));
    }

    #[test]
    fn little_words_say_it_too() {
        for (t, want) in [
            ("The library opens at nine, and children pay nothing.", "en"),
            ("Die Bibliothek öffnet sich um neun Uhr, und Kinder zahlen nichts.", "de"),
            ("La bibliothèque ouvre à neuf heures et les enfants ne paient pas.", "fr"),
            ("La biblioteca abre a las nueve y los niños no pagan nada.", "es"),
            ("La biblioteca apre alle nove e i bambini non pagano nulla.", "it"),
            ("A biblioteca abre às nove e as crianças não pagam nada, mas é preciso um cartão.", "pt"),
            ("De bibliotheek gaat om negen uur open en kinderen hoeven niet te betalen.", "nl"),
            ("Biblioteka jest otwarta od dziewiątej, a dzieci nie płacą, ale to tylko dla nich.", "pl"),
            ("Biblioteket öppnar klockan nio, och barn behöver inte betala om de har ett kort.", "sv"),
            ("Kirjasto aukeaa yhdeksältä, ja lapset eivät maksa mitään, mutta se on vain heille.", "fi"),
            ("Kütüphane saat dokuzda açılıyor ve çocuklar için ücretsiz, ama bu daha çok bir deneme.", "tr"),
            ("Shakespeare wrote Romeo and Juliet. It is one of his most famous plays.", "en"),
            ("Es ist 9:51 Uhr.", "de"),
            ("明天会下雨。", "zh"),
        ] {
            assert_eq!(of(t).map(|l| l[0]), Some(want), "{t}");
        }
        // Too little to go by.
        for t in ["Bonjour", "Paris.", "42", "", "OK", "Anna Krol"] {
            assert_eq!(of(t), None, "{t}");
        }
    }

    #[test]
    fn languages_go_by_their_names() {
        for (n, want) in [
            ("German", Some("de")),
            ("Brazilian Portuguese", Some("pt")),
            ("Chinese (Simplified)", Some("zh")),
            ("simplified chinese", Some("zh")),
            ("Norwegian", Some("nb")),
            ("Klingon", None),
        ] {
            assert_eq!(named(n).map(|l| l[0]), want, "{n}");
        }
        // Each of those that can be picked for a translation.
        for (n, _) in super::super::writing::LANGUAGES {
            assert!(named(n).is_some(), "{n}");
        }
    }
}
