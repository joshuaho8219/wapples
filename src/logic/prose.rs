//! The answers of a language model, made ready to be shown and to be spoken.
//!
//! Models like to write with the marks of Markdown, which nobody wants to see, let alone hear.

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(String),
    Head(String),
    /// How deep it is, the mark in front of it, and what it says.
    Item(u32, String, String),
    Code(String),
}

/// Take an answer apart. It may not be complete yet.
pub fn blocks(md: &str) -> Vec<Block> {
    let mut all: Vec<Block> = vec![];
    let mut code: Option<String> = None;
    // Lines without anything in between belong together.
    let mut open = false;
    for line in md.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            match code.take() {
                Some(c) => all.push(Block::Code(c.trim_end().to_string())),
                None => code = Some(String::new()),
            }
            open = false;
            continue;
        }
        if let Some(c) = &mut code {
            c.push_str(line);
            c.push('\n');
            continue;
        }
        let rule = t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*') || t.chars().all(|c| c == '_'));
        let columns = t.starts_with('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
        if t.is_empty() || rule || columns {
            open = false;
            continue;
        }
        let deep = (line.len() - line.trim_start().len()) as u32 / 2;
        if let Some(h) = t.strip_prefix('#') {
            let h = h.trim_start_matches('#');
            if h.starts_with(' ') {
                all.push(Block::Head(plain(h.trim().trim_end_matches('#').trim_end())));
                open = false;
                continue;
            }
        }
        if let Some((mark, rest)) = item(t) {
            all.push(Block::Item(deep.min(4), mark, plain(rest)));
            open = true;
            continue;
        }
        let text = if t.starts_with('|') {
            open = false;
            let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).filter(|c| !c.is_empty()).collect();
            plain(&cells.join("   "))
        } else {
            plain(t.strip_prefix('>').map_or(t, str::trim_start))
        };
        match all.last_mut().filter(|_| open) {
            // The lines of a poem or an address are meant as such. Those of a list only run on.
            Some(Block::Text(s)) => {
                s.push('\n');
                s.push_str(&text);
            }
            Some(Block::Item(_, _, s)) => {
                s.push(' ');
                s.push_str(&text);
            }
            _ => all.push(Block::Text(text)),
        }
        open = !t.starts_with('|');
    }
    if let Some(c) = code.filter(|c| !c.trim().is_empty()) {
        all.push(Block::Code(c.trim_end().to_string()));
    }
    all
}

/// The mark of one thing in a list, and the rest of its line.
fn item(t: &str) -> Option<(String, &str)> {
    for m in ["- ", "* ", "+ ", "• "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some(("•".into(), r.trim_start()));
        }
    }
    let n = t.chars().take_while(char::is_ascii_digit).count();
    let rest = t[n..].strip_prefix(['.', ')'])?;
    ((1..=3).contains(&n) && rest.starts_with(' ')).then(|| (format!("{}.", &t[..n]), rest.trim_start()))
}

/// Without the marks inside a line.
pub fn plain(s: &str) -> String {
    let s = links(s);
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        let same = c[i..].iter().take_while(|x| **x == c[i]).count();
        match c[i] {
            '`' => i += same,
            '*' | '_' => {
                // With room on both sides it is a sign, and inside a word or a number too.
                let before = i.checked_sub(1).map(|b| c[b]);
                let after = c.get(i + same).copied();
                let wide = |x: Option<char>| x.is_none_or(char::is_whitespace);
                let word = |x: Option<char>| x.is_some_and(char::is_alphanumeric);
                let sign = wide(before) && wide(after) || word(before) && word(after) && (c[i] == '_' || same == 1);
                if sign {
                    out.extend(std::iter::repeat_n(c[i], same));
                }
                i += same;
            }
            '\\' if c.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) => {
                out.push(c[i + 1]);
                i += 2;
            }
            x => {
                out.push(x);
                i += 1;
            }
        }
    }
    out
}

/// `[words](address)` becomes the words, with the address after them if it says anything new.
fn links(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(a) = rest.find('[') {
        let found = rest[a..].find("](").and_then(|m| rest[a + m..].find(')').map(|e| (a + m, a + m + e)));
        let Some((m, e)) = found.filter(|(m, _)| !rest[a + 1..*m].contains('[')) else {
            out.push_str(&rest[..=a]);
            rest = &rest[a + 1..];
            continue;
        };
        let (words, to) = (&rest[a + 1..m], &rest[m + 2..e]);
        out.push_str(rest[..a].trim_end_matches('!'));
        out.push_str(words);
        if to.starts_with("http") && !words.contains(to) {
            out.push_str(&format!(" ({to})"));
        }
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    out
}

/// What an answer is outside of the panel: without the marks, unless it is a table or a program.
pub fn outside(s: &str) -> String {
    if s.contains("```") || s.lines().any(|l| l.trim_start().starts_with('|')) {
        return s.trim().to_string();
    }
    let one = |l: &str| {
        let indent = &l[..l.len() - l.trim_start().len()];
        format!("{indent}{}", plain(l.trim_start().trim_start_matches('#').trim_start()))
    };
    s.trim().lines().map(one).collect::<Vec<_>>().join("\n")
}

/// What can be read aloud of it.
pub fn spoken(md: &str) -> String {
    let mut out = String::new();
    for b in blocks(md) {
        let t = match b {
            Block::Text(t) | Block::Head(t) | Block::Item(_, _, t) => t,
            // Nobody wants to hear that.
            Block::Code(_) => continue,
        };
        let words = t.split_whitespace().map(|w| {
            let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
            if bare.starts_with("http://") || bare.starts_with("https://") {
                let host = bare.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
                host.trim_start_matches("www.").to_string()
            } else {
                w.chars().filter(|c| !picture(*c)).collect()
            }
        });
        let t = words.filter(|w: &String| !w.is_empty()).collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&t);
        if !t.ends_with(['.', '!', '?', ':', ';', ',', '…', '。', '！', '？', '：', '।', '॥', '؟', '۔']) {
            out.push('.');
        }
    }
    out
}

/// Little pictures and arrows, which voices either skip or describe at length.
fn picture(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2190..=0x21FF | 0x2B00..=0x2BFF | 0xFE0E..=0xFE0F | 0x200D | 0x20E3)
}

/// Signs of sums, and measures after a number, in English words: the natural voice leaves them out.
pub fn in_words(text: &str) -> String {
    const UNITS: [(&str, &str); 16] = [
        ("°C", "degrees Celsius"),
        ("°F", "degrees Fahrenheit"),
        ("°", "degrees"),
        ("km/h", "kilometers per hour"),
        ("mph", "miles per hour"),
        ("km", "kilometers"),
        ("cm", "centimeters"),
        ("mm", "millimeters"),
        ("kg", "kilograms"),
        ("TB", "terabytes"),
        ("GB", "gigabytes"),
        ("MB", "megabytes"),
        ("KB", "kilobytes"),
        ("ml", "milliliters"),
        ("m", "meters"),
        ("g", "grams"),
    ];
    const GREEK: [(char, &str); 18] = [
        ('α', "alpha"),
        ('β', "beta"),
        ('γ', "gamma"),
        ('δ', "delta"),
        ('Δ', "delta"),
        ('ε', "epsilon"),
        ('η', "eta"),
        ('θ', "theta"),
        ('λ', "lambda"),
        ('μ', "mu"),
        ('π', "pi"),
        ('ρ', "rho"),
        ('σ', "sigma"),
        ('Σ', "sigma"),
        ('τ', "tau"),
        ('φ', "phi"),
        ('ω', "omega"),
        ('Ω', "omega"),
    ];
    let words: Vec<&str> = text.split(' ').collect();
    let number = |w: &str| {
        let w = w.trim_start_matches('(');
        w.ends_with(|c: char| c.is_ascii_digit()) && w.starts_with(|c: char| c.is_ascii_digit() || "-−$€£".contains(c))
    };
    // One of them: "kilometer", and "degree Celsius".
    let single = |name: &str| {
        let (first, rest) = name.split_once(' ').unwrap_or((name, ""));
        format!("{} {rest}", first.trim_end_matches('s')).trim_end().to_string()
    };
    let mut out: Vec<String> = vec![];
    for (i, w) in words.iter().enumerate() {
        let (before, after) =
            (i > 0, words.get(i + 1).is_some_and(|w| w.starts_with(|c: char| c.is_ascii_digit() || "-−$€£(".contains(c))));
        let sign = match *w {
            "=" if before => "equals",
            "≈" if before => "is about",
            "×" | "*" if before && after => "times",
            "÷" | "/" if before && after => "divided by",
            "−" | "-" if before && after => "minus",
            _ => "",
        };
        if !sign.is_empty() {
            out.push(sign.into());
            continue;
        }
        // The measure can stand by itself after the number, or right at it. Marks may follow.
        let end = w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let unit = UNITS.iter().find_map(|(u, name)| {
            let n = end.strip_suffix(u)?;
            let fits = if n.is_empty() { before && number(words[i - 1]) } else { number(n) };
            let one = n == "1" || n.is_empty() && before && words[i - 1] == "1";
            let name = if one { single(name) } else { name.to_string() };
            fits.then(|| if n.is_empty() { name } else { format!("{n} {}", name) })
        });
        // A letter that stands for something, as in "the angle α".
        let greek = || GREEK.iter().find(|g| end.chars().eq([g.0])).map(|g| g.1.to_string());
        out.push(unit.or_else(greek).map_or(w.to_string(), |u| u + &w[end.len()..]));
    }
    out.join(" ")
}

/// A sentence in parts that take a few seconds each to say. Nobody hears anything of a long one until all of it is
/// made, but the second part can be made while the first one is heard.
pub fn breaths(s: &str) -> Vec<&str> {
    let (mut out, mut rest) = (vec![], s);
    while let Some(n) = breath(rest) {
        out.push(rest[..n].trim());
        rest = &rest[n..];
    }
    out.push(rest.trim());
    out.retain(|s| !s.is_empty());
    out
}

/// Where somebody would breathe for the first time who reads this.
fn breath(s: &str) -> Option<usize> {
    // A Chinese or Japanese sign takes as long as a few letters.
    let wide = |c: char| matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af);
    let long = |s: &str| s.chars().map(|c| if wide(c) { 4 } else { 1 }).sum::<usize>();
    s.char_indices().map(|(i, c)| (i + c.len_utf8(), c)).find_map(|(end, c)| {
        let pause = matches!(c, '，' | '、' | '；' | '：') || matches!(c, ',' | ';' | ':' | ')' | '—') && s[end..].starts_with(' ');
        // Neither part is to be a word or two, which would sound torn off.
        (pause && long(&s[..end]) >= 60 && long(&s[end..]) >= 40).then_some(end)
    })
}

/// Cuts an answer into pieces to read aloud while it is still being written.
#[derive(Debug, Default)]
pub struct Reader {
    done: usize,
}

impl Reader {
    /// What can be read next, as far as the answer has come. `all` of it is there once nothing follows.
    pub fn next(&mut self, text: &str, all: bool) -> Option<String> {
        loop {
            let rest = text.get(self.done..)?;
            // Of a long sentence, the first part can be said while the rest is still being written.
            let end = ending(rest).or_else(|| if all { Some(rest.len()).filter(|n| *n > 0) } else { started(rest) })?;
            self.done += end;
            // The start of a list may leave nothing to say.
            let s = spoken(&rest[..end]);
            if s.chars().any(char::is_alphanumeric) {
                return Some(s);
            }
        }
    }
}

/// Where the first part of a sentence ends that is not complete yet.
fn started(s: &str) -> Option<usize> {
    // Nothing of that kind is a sentence.
    let other = s.trim_start().starts_with(['`', '|', '#']) || s.contains("```");
    breath(s).filter(|_| !other)
}

/// Where the first sentence ends, if that is certain by now.
fn ending(s: &str) -> Option<usize> {
    // What is in there belongs together, whatever it contains.
    if let Some(a) = s.find("```").filter(|a| s[..*a].trim().is_empty()) {
        return s[a + 3..].find("```").map(|b| a + 3 + b + 3);
    }
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let next = it.peek().copied();
        let so_far = &s[..i];
        match c {
            '。' | '！' | '？' | '।' | '॥' | '؟' | '۔' => return Some(i + c.len_utf8()),
            '\n' if so_far.chars().any(char::is_alphanumeric) && item(so_far.trim()).is_none_or(|r| !r.1.is_empty()) => return Some(i + 1),
            '.' | '!' | '?' | '…' => {
                let Some((_, n)) = next else { return None };
                // Marks may follow that belong to the sentence.
                if !n.is_whitespace() {
                    continue;
                }
                let word = so_far.rsplit(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("");
                let short = c == '.' && (word.chars().count() == 1 || SHORT.contains(&word.to_lowercase().as_str()));
                let number = c == '.' && !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) && word.len() < 3;
                if !short && !number && so_far.trim().chars().count() >= 3 {
                    return Some(i + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

/// What ends in a dot without ending a sentence.
const SHORT: [&str; 31] = [
    "mr", "mrs", "ms", "dr", "prof", "st", "vs", "e.g", "i.e", "etc", "approx", "no", "z.b", "bzw", "ca", "usw", "nr", "d.h", "u.a", "sr",
    "sra", "p.ej", "a.m", "p.m", "mme", "env", "av", "sig", "dott", "ecc", "ex",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_sentences_in_parts() {
        let one = |t: &str| breaths(t).len();
        assert_eq!(one("The library opens at nine, and children pay nothing."), 1);
        assert_eq!(one(""), 0);
        let long = "The old lighthouse of Norbury opens its doors again this Saturday, this time as a museum, after eleven years \
            of repairs, and children get in free of charge.";
        let want = [
            "The old lighthouse of Norbury opens its doors again this Saturday,",
            "this time as a museum, after eleven years of repairs, and children get in free of charge.",
        ];
        assert_eq!(breaths(long), want);
        // A number is no place to breathe, and the end is not torn off.
        assert_eq!(one("The town has raised 1,900,000 pounds for the work on the old lighthouse above the cliffs, so far."), 1);
        assert_eq!(breaths("这座灯塔经过十一年的修缮，这个星期六重新开放，这一次是作为博物馆，孩子们可以免费参观。").len(), 2);
    }

    #[test]
    fn sums_and_measures_in_words() {
        for (t, want) in [
            ("17% of 300 = 51", "17% of 300 equals 51"),
            ("12 × 4 = 48", "12 times 4 equals 48"),
            ("10 - 3 ≈ 7", "10 minus 3 is about 7"),
            ("It is 25°C, or 77 °F.", "It is 25 degrees Celsius, or 77 degrees Fahrenheit."),
            ("It is 3.5 km away (5 kg).", "It is 3.5 kilometers away (5 kilograms)."),
            ("1 km", "1 kilometer"),
            ("The angle α, and π.", "The angle alpha, and pi."),
            ("The well-known I/O - see page m", "The well-known I/O - see page m"),
            ("", ""),
        ] {
            assert_eq!(in_words(t), want);
        }
    }

    #[test]
    fn marks_are_taken_out() {
        for (md, want) in [
            ("**Bold** and *soft* and `code`", "Bold and soft and code"),
            ("2 * 3 * 4 = 24", "2 * 3 * 4 = 24"),
            ("2*3 is 6, and snake_case_name stays", "2*3 is 6, and snake_case_name stays"),
            ("__init__ and _this_", "init and this"),
            ("See [the site](https://a.org/x) or [https://b.org](https://b.org).", "See the site (https://a.org/x) or https://b.org."),
            ("![A cat](cat.png) [1] and [x](y", "A cat [1] and [x](y"),
            (r"5 \* 3 in C:\Users\me", r"5 * 3 in C:\Users\me"),
            ("Grüße an **Jörg**: 你好**世界**!", "Grüße an Jörg: 你好世界!"),
        ] {
            assert_eq!(plain(md), want);
        }
    }

    #[test]
    fn an_answer_falls_into_blocks() {
        let md = "# Pancakes\nYou need\nthree things:\n\n- **Flour**\n- Milk,\n  cold\n  - or not\n1. Mix\n2) Fry\n\n---\n```py\nx = 1\n\nprint(x)\n```\n| a | b |\n|---|:-:|\n| 1 | 2 |\n> Enjoy\n#hashtag";
        let t = |s: &str| Block::Text(s.into());
        let i = |d, m: &str, s: &str| Block::Item(d, m.into(), s.into());
        assert_eq!(
            blocks(md),
            [
                Block::Head("Pancakes".into()),
                t("You need\nthree things:"),
                i(0, "•", "Flour"),
                i(0, "•", "Milk, cold"),
                i(1, "•", "or not"),
                i(0, "1.", "Mix"),
                i(0, "2.", "Fry"),
                Block::Code("x = 1\n\nprint(x)".into()),
                t("a   b"),
                t("1   2"),
                t("Enjoy\n#hashtag"),
            ]
        );
        assert_eq!(blocks("Look:\n```\nhalf of i"), [t("Look:"), Block::Code("half of i".into())]);
        assert!(blocks("\n\n").is_empty());
    }

    #[test]
    fn only_words_are_spoken() {
        assert_eq!(spoken("Done! ✅ Dark mode is **on** 🎉"), "Done! Dark mode is on.");
        assert_eq!(spoken("- One\n- Two:\n```\nlet x;\n```\nSee https://www.example.org/a?b"), "One. Two: See example.org.");
        assert_eq!(spoken("🎉"), "");
    }

    #[test]
    fn sentences_are_read_as_they_come() {
        let whole = "Dr. Smith paid 3.5 dollars, e.g. for tea. Then she left!\n\n1. Boil water\n2. Add tea (approx. 2 g). Wait? Yes";
        let want =
            ["Dr. Smith paid 3.5 dollars, e.g. for tea.", "Then she left!", "Boil water.", "Add tea (approx. 2 g).", "Wait?", "Yes."];
        let read = |step: usize| {
            let (mut r, mut all) = (Reader::default(), vec![]);
            for n in (0..whole.len()).step_by(step) {
                while let Some(s) = r.next(&whole[..n], false) {
                    all.push(s);
                }
            }
            while let Some(s) = r.next(whole, true) {
                all.push(s);
            }
            all
        };
        for step in [1, 3, 10, 1000] {
            assert_eq!(read(step), want, "{step} at a time");
        }
    }

    #[test]
    fn a_long_sentence_begins_before_it_ends() {
        let first = "The old lighthouse of Norbury opens its doors again this Saturday,";
        let whole = format!("{first} this time as a museum, after eleven years of repairs that took far too long. Children pay nothing.");
        let mut r = Reader::default();
        // It may still end right after the comma.
        assert_eq!(r.next(&whole[..first.len() + 20], false), None);
        assert_eq!(r.next(&whole[..first.len() + 60], false).as_deref(), Some(first));
        assert_eq!(r.next(&whole[..first.len() + 60], false), None);
        assert_eq!(r.next(&whole, true).as_deref(), Some("this time as a museum, after eleven years of repairs that took far too long."));
        assert_eq!(r.next(&whole, true).as_deref(), Some("Children pay nothing."));
        assert_eq!(r.next(&whole, true), None);
    }

    #[test]
    fn sentences_in_chinese_and_none_at_all() {
        let mut r = Reader::default();
        assert_eq!(r.next("你好。今天", false).as_deref(), Some("你好。"));
        assert_eq!(r.next("你好。今天", false), None);
        assert_eq!(r.next("你好。今天", true).as_deref(), Some("今天."));
        assert_eq!(r.next("你好。今天", true), None);
        assert_eq!(Reader::default().next("", true), None);
        assert_eq!(Reader::default().next("यह घर है। वह", false).as_deref(), Some("यह घर है।"));
        // Code is left out, and what comes after it is not.
        let mut r = Reader::default();
        assert_eq!(r.next("```\na. b. c\n``` Done. ", false).as_deref(), Some("Done."));
    }
}
