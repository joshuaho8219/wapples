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
            Some(Block::Text(s) | Block::Item(_, _, s)) => {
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
        if !t.ends_with(['.', '!', '?', ':', ';', ',', '…', '。', '！', '？', '：']) {
            out.push('.');
        }
    }
    out
}

/// Little pictures and arrows, which voices either skip or describe at length.
fn picture(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2190..=0x21FF | 0x2B00..=0x2BFF | 0xFE0E..=0xFE0F | 0x200D | 0x20E3)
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
            let end = if all { ending(rest).or(Some(rest.len()).filter(|n| *n > 0)) } else { ending(rest) }?;
            self.done += end;
            // The start of a list may leave nothing to say.
            let s = spoken(&rest[..end]);
            if s.chars().any(char::is_alphanumeric) {
                return Some(s);
            }
        }
    }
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
            '。' | '！' | '？' => return Some(i + c.len_utf8()),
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
const SHORT: [&str; 24] = [
    "mr", "mrs", "ms", "dr", "prof", "st", "vs", "e.g", "i.e", "etc", "approx", "no", "z.b", "bzw", "ca", "usw", "nr", "d.h", "u.a", "sr",
    "sra", "p.ej", "a.m", "p.m",
];

/// The languages whose letters a text is written in, where that says anything, as the beginnings of their names:
/// a voice for another one would only stumble over them.
pub fn script(text: &str) -> Option<&'static [&'static str]> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_letters_they_are() {
        for (t, want) in [
            ("It is noon.", None),
            ("Es ist Mittag, schöne Grüße.", None),
            ("现在是中午。", Some("zh")),
            ("いま正午です。", Some("ja")),
            ("지금은 정오입니다.", Some("ko")),
            ("Сейчас полдень.", Some("ru")),
            ("The word 你好 means hello in Chinese.", None),
            ("42", None),
        ] {
            assert_eq!(script(t).map(|l| l[0]), want, "{t}");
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
                t("You need three things:"),
                i(0, "•", "Flour"),
                i(0, "•", "Milk, cold"),
                i(1, "•", "or not"),
                i(0, "1.", "Mix"),
                i(0, "2.", "Fry"),
                Block::Code("x = 1\n\nprint(x)".into()),
                t("a   b"),
                t("1   2"),
                t("Enjoy #hashtag"),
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
    fn sentences_in_chinese_and_none_at_all() {
        let mut r = Reader::default();
        assert_eq!(r.next("你好。今天", false).as_deref(), Some("你好。"));
        assert_eq!(r.next("你好。今天", false), None);
        assert_eq!(r.next("你好。今天", true).as_deref(), Some("今天."));
        assert_eq!(r.next("你好。今天", true), None);
        assert_eq!(Reader::default().next("", true), None);
        // Code is left out, and what comes after it is not.
        let mut r = Reader::default();
        assert_eq!(r.next("```\na. b. c\n``` Done. ", false).as_deref(), Some("Done."));
    }
}
