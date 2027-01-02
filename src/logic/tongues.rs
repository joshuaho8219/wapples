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
const NAMES: [(&str, Tongue); 40] = [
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
    ("polish", &["pl"]),
    ("portuguese", &["pt"]),
    ("romanian", &["ro"]),
    ("russian", &["ru"]),
    ("slovak", &["sk"]),
    ("slovenian", &["sl"]),
    ("spanish", &["es"]),
    ("swedish", &["sv"]),
    ("thai", &["th"]),
    ("turkish", &["tr"]),
    ("vietnamese", &["vi"]),
];

/// The languages whose letters a text is written in, where that says anything.
pub fn script(text: &str) -> Option<Tongue> {
    let mut n = [0usize; 10];
    for c in text.chars() {
        let i = match c as u32 {
            0x3040..=0x30ff => 0,
            0xac00..=0xd7af | 0x1100..=0x11ff => 1,
            0x3400..=0x9fff => 2,
            0x0400..=0x04ff => 3,
            0x0600..=0x06ff => 4,
            0x0590..=0x05ff => 5,
            0x0900..=0x097f => 6,
            0x0e00..=0x0e7f => 7,
            0x0370..=0x03ff => 8,
            _ if c.is_alphabetic() => 9,
            _ => continue,
        };
        n[i] += 1;
    }
    let all: usize = n.iter().sum();
    // Japanese is mostly written with Chinese signs, and the others tell it apart.
    if n[0] * 10 > all {
        return Some(&["ja"]);
    }
    let most = (1..9).max_by_key(|i| n[*i]).filter(|i| n[*i] * 3 > all)?;
    Some(
        [&["ja"][..], &["ko"], &["zh"], &["ru", "uk", "bg", "sr"], &["ar", "fa", "ur"], &["he"], &["hi", "mr", "ne"], &["th"], &["el"]]
            [most],
    )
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
