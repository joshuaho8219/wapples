//! What the assistant can do with a text: the ways of working on one, and how to ask a model for each of them.

/// A way to work on a text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Proofread,
    Rewrite,
    Friendly,
    Professional,
    Concise,
    Summary,
    Points,
    List,
    Table,
    /// Into this language.
    Translate(&'static str),
    /// Of several parts that were worked on one by one, or whatever the user would like.
    Explain,
}

/// The languages to translate into, the way they are written in English and in themselves.
pub const LANGUAGES: [(&str, &str); 16] = [
    ("English", "English"),
    ("Spanish", "Español"),
    ("French", "Français"),
    ("German", "Deutsch"),
    ("Italian", "Italiano"),
    ("Portuguese", "Português"),
    ("Dutch", "Nederlands"),
    ("Polish", "Polski"),
    ("Turkish", "Türkçe"),
    ("Russian", "Русский"),
    ("Arabic", "العربية"),
    ("Hindi", "हिन्दी"),
    ("Chinese (Simplified)", "简体中文"),
    ("Chinese (Traditional)", "繁體中文"),
    ("Japanese", "日本語"),
    ("Korean", "한국어"),
];

impl Way {
    pub const ALL: [Way; 10] = [
        Way::Proofread,
        Way::Rewrite,
        Way::Friendly,
        Way::Professional,
        Way::Concise,
        Way::Summary,
        Way::Points,
        Way::List,
        Way::Table,
        Way::Explain,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            Way::Proofread => "Proofread",
            Way::Rewrite => "Rewrite",
            Way::Friendly => "Friendly",
            Way::Professional => "Professional",
            Way::Concise => "Concise",
            Way::Summary => "Summary",
            Way::Points => "Key Points",
            Way::List => "List",
            Way::Table => "Table",
            Way::Translate(_) => "Translate",
            Way::Explain => "Explain",
        }
    }

    /// What to tell the model.
    pub fn rule(&self) -> String {
        match self {
            // Small models overlook the words that sound alike, unless they are told of them.
            Way::Proofread => "Correct every mistake in the text: spelling, grammar, punctuation, and words that were mixed up because \
they sound alike, such as their, there and they're. Change nothing else: keep the wording, the style and the line breaks."
                .into(),
            Way::Rewrite => "Rewrite the text so that it reads better, with the same meaning, tone and length.".into(),
            Way::Friendly => "Rewrite the text in a warm and friendly tone, with the same meaning.".into(),
            Way::Professional => "Rewrite the text in a professional tone, with the same meaning.".into(),
            Way::Concise => "Rewrite the text so that it is much shorter, without losing anything that matters.".into(),
            Way::Summary => "Summarize the text in one short paragraph.".into(),
            Way::Points => "List the key points of the text, as few as will do, each on a line of its own that begins with \"- \".".into(),
            Way::List => "Turn the text into a list, each thing on a line of its own that begins with \"- \".".into(),
            Way::Table => "Turn the text into a table in Markdown.".into(),
            Way::Translate(to) => {
                return format!("Translate the text into {to}. Keep its tone and its line breaks.");
            }
            Way::Explain => "Explain the text in simple words, briefly.".into(),
        }
    }

    /// Whether the result takes the place of the text, as opposed to being about it.
    pub fn replaces(&self) -> bool {
        !matches!(self, Way::Summary | Way::Points | Way::Explain)
    }

    /// Whether a long text can be worked on piece by piece, and the results put one after the other.
    pub fn by_pieces(&self) -> bool {
        matches!(self, Way::Proofread | Way::Rewrite | Way::Friendly | Way::Professional | Way::Translate(_) | Way::List)
    }
}

/// What to ask for about each piece of a text that is too long to be read at once. Small models go through it line by
/// line, unless they are told not to.
pub const PIECE: &str = "Summarize this part of a longer text in at most five sentences. Keep the names, numbers and dates that matter \
most. Do not go through it line by line: say in one sentence what many lines have in common.";

/// What to call a text that has no name: how it begins, in a few words.
pub fn title(text: &str) -> String {
    let marks = |c: char| c.is_whitespace() || "#*_>-`\"'\u{201c}\u{201d}\u{201e}".contains(c);
    let line = text.lines().map(|l| l.trim_matches(marks)).find(|l| l.chars().any(char::is_alphanumeric)).unwrap_or("");
    let line = ["Subject:", "Title:", "Betreff:"].iter().find_map(|p| line.strip_prefix(p)).unwrap_or(line);
    let line: String = line.chars().filter(|c| !"*_`".contains(*c)).collect();
    // The first sentence is enough, and of a long one its beginning.
    let first = line.split_inclusive(['.', '!', '?', ':', '\u{3002}']).next().unwrap_or("").trim();
    let mut short = String::new();
    for w in first.split_whitespace() {
        if short.chars().count() + w.chars().count() >= 48 {
            break;
        }
        short += w;
        short.push(' ');
    }
    let short = if short.is_empty() { first.chars().take(40).collect() } else { short };
    short.trim_matches(|c: char| marks(c) || ".,;:!?\u{3002}".contains(c)).to_string()
}

/// Take off what models like to put around a result: a fence, or quotation marks that the text did not have.
pub fn bare<'a>(result: &'a str, text: &str) -> &'a str {
    let mut r = result.trim();
    if let Some(inner) = r.strip_prefix("```").and_then(|s| s.strip_suffix("```")) {
        // The first line may say what language it is in.
        r = inner.split_once('\n').map_or(inner, |s| s.1).trim();
    }
    for (a, b) in [('"', '"'), ('“', '”'), ('„', '“'), ('«', '»'), ('「', '」')] {
        if let Some(inner) = r.strip_prefix(a).and_then(|s| s.strip_suffix(b)) {
            if !text.trim().starts_with(a) && !inner.contains(a) && !inner.contains(b) {
                r = inner.trim();
            }
        }
    }
    r
}

/// Small models that find no end say the same thing again and again. Where that begins, if a text ends like that: what
/// is before it has been said once, and is worth keeping. The numbers of a list do not count, because those go on.
pub fn rounds(text: &str) -> Option<usize> {
    // Nobody has to look further back than this to see it.
    const LOOK: usize = 6000;
    let (mut all, mut at) = (vec![], 0);
    for line in text.split_inclusive('\n') {
        let rest = line.trim_start().trim_start_matches(|c: char| c.is_ascii_digit());
        // One may have arrived without the rest of its line.
        let skip = if rest.starts_with(['.', ')']) || rest.is_empty() { line.len() - rest.len() } else { 0 };
        all.extend(line[skip..].char_indices().map(|(i, c)| (c, at + skip + i)));
        at += line.len();
    }
    let all = &all[all.len().saturating_sub(LOOK)..];
    let back: Vec<char> = all.iter().rev().map(|c| c.0).collect();
    // For every length from the end: how much of its beginning is its end as well. What is left is one round.
    let (mut same, mut found) = (vec![0usize; back.len()], None);
    for i in 1..back.len() {
        let mut k = same[i - 1];
        while k > 0 && back[i] != back[k] {
            k = same[k - 1];
        }
        k += (back[i] == back[k]) as usize;
        same[i] = k;
        let (long, round) = (i + 1, i + 1 - k);
        if long >= 120 && (long >= 3 * round || long >= 2 * round && round >= 150) {
            found = Some((long, round));
        }
    }
    let (long, round) = found?;
    let from = all.len() - long + round;
    // Up to the end of a sentence or a line, or of a word if there is none.
    let ends = |i: &usize| matches!(all[*i].0, '.' | '!' | '?' | '\n' | '\u{3002}');
    let to = (from.saturating_sub(1)..(from + round).min(all.len())).find(ends).map(|i| i + 1);
    let to = to.or_else(|| (from..all.len()).find(|i| all[*i].0.is_whitespace())).unwrap_or(from);
    let cut = all.get(to).map_or(text.len(), |c| c.1);
    let kept = text[..cut].trim_end();
    // The number of what would have come next.
    let last = kept.rsplit('\n').next().unwrap_or("").trim();
    let number = last.len() > 1 && last.trim_end_matches(['.', ')']).chars().all(|c| c.is_ascii_digit());
    Some(if number { kept[..kept.len() - last.len()].trim_end().len() } else { kept.len() })
}

/// Whether somebody wants to have something said again and again, or has a text that does so by itself.
pub fn repeats(said: &str, text: &str) -> bool {
    let asked = said
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with("repeat") || ["times", "fois", "veces"].contains(&w));
    let parts = || (0..text.len()).step_by(80).filter(|i| text.is_char_boundary(*i)).map(|i| &text[..i]).chain([text]);
    asked || parts().any(|t| rounds(t).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_round_is_kept_once() {
        // As the models really did it.
        let mut list =
            "To find out why it is slow, please check the following:\n\n1. **Check the task list:** See what is busy.\n".to_string();
        for i in (2..40).step_by(2) {
            list += &format!("{i}. **Check the screen:** Look at the screen to see if there are any visual issues.\n");
            list += &format!("{}. **Check the window:** Look at the window to see if it's taking up too much space.\n", i + 1);
        }
        let n = rounds(&list).unwrap();
        assert!(
            list[..n].ends_with("3. **Check the window:** Look at the window to see if it's taking up too much space."),
            "{}",
            &list[..n]
        );
        let plants = "Photosynthesis is how plants turn sunlight, water and carbon dioxide into glucose. It takes place in the \
chloroplasts, where chlorophyll captures the light that drives all of this.";
        let again = format!("{plants}\n</think>\n\n").repeat(3);
        assert_eq!(again[..rounds(&again).unwrap()].replace("\n</think>", ""), plants);
        // It is noticed while it is still going on, wherever that is.
        for n in (list.len() * 2 / 3..list.len()).filter(|n| list.is_char_boundary(*n)) {
            let kept = rounds(&list[..n]).unwrap();
            assert!(kept > 150 && kept < 520 && list[..kept].ends_with('.'), "{n}: {}", &list[..kept]);
        }
        let very = format!("This is {}", "very ".repeat(60));
        assert!(rounds(&very).unwrap() < 30);
    }

    #[test]
    fn a_text_is_called_by_how_it_begins() {
        for (t, want) in [
            ("Dear Ms Lind,\n\nthe heating has been broken since Monday.", "Dear Ms Lind"),
            ("**Subject:** Broken heating\n\nDear Ms Lind,", "Broken heating"),
            ("# The roof\n\nIt leaks.", "The roof"),
            ("The library opens at nine, and children pay nothing. Bring a card.", "The library opens at nine, and children pay"),
            ("\u{201c}Die Bibliothek \u{f6}ffnet um neun.\u{201d}", "Die Bibliothek \u{f6}ffnet um neun"),
            ("\n\n---\n", ""),
            ("", ""),
        ] {
            assert_eq!(title(t), want, "{t}");
        }
    }

    #[test]
    fn some_things_are_meant_to_go_round() {
        let lines = "I will not talk in class.\n".repeat(9);
        for (said, text, want) in [
            ("write I will not talk in class 50 times", "", true),
            ("Repeat after me", "", true),
            ("translate this", &lines, true),
            ("translate this", &format!("{lines}\nThat is what the board said, and nobody knew why it was there."), true),
            ("translate this", "I will not talk in class.", false),
            ("what time is it", "", false),
        ] {
            assert_eq!(repeats(said, text), want, "{said}");
        }
    }

    #[test]
    fn what_only_looks_alike_is_left_alone() {
        let years: String = (0..36).map(|i| format!("{}: {} people.\n", 1705 + 5 * i, 237 + 37 * i)).collect();
        let said: String = (0..36).map(|i| format!("In {} there were {} people. ", 1705 + 5 * i, 237 + 37 * i)).collect();
        let seven: String = (1..21).map(|i| format!("7 \u{d7} {i} = {}\n", 7 * i)).collect();
        let table = "| Day | Morning | Noon | Evening |\n|---|---|---|---|\n| Mon | | | |\n| Tue | | | |\n| Wed | | | |\n| Thu | | | |\n";
        let song = "Row, row, row your boat,\nGently down the stream.\nMerrily, merrily, merrily, merrily,\nLife is but a dream.\n";
        let steps = "1. Open the door.\n2. Close the door.\n3. Open the window.\n4. Close the window.\n5. Go home.\n";
        for t in [years.as_str(), &said, &seven, table, song, steps, "", "Yes.", "Ja, ja, ja, ja, ja!"] {
            assert_eq!(rounds(t), None, "{t}");
        }
    }

    #[test]
    fn every_way_has_a_name_and_a_rule() {
        for w in Way::ALL.into_iter().chain([Way::Translate("French")]) {
            assert!(!w.name().is_empty() && w.rule().len() > 20, "{w:?}");
            // What is only about a text cannot be put together from what is about its pieces.
            assert!(w.replaces() || !w.by_pieces(), "{w:?}");
        }
        assert!(Way::Translate("French").rule().contains("French"));
    }

    #[test]
    fn nothing_is_left_around_a_result() {
        for (got, text, want) in [
            ("  Hello there. \n", "hello ther", "Hello there."),
            ("\"Hello there.\"", "hello ther", "Hello there."),
            ("\"Hello\" and \"bye\"", "hello and by", "\"Hello\" and \"bye\""),
            ("\"Hello there.\"", "\"hello ther\"", "\"Hello there.\""),
            ("```\nHello there.\n```", "hello ther", "Hello there."),
            ("```markdown\n| a | b |\n```", "a b", "| a | b |"),
            ("“Guten Tag.”", "good day", "Guten Tag."),
            ("", "x", ""),
        ] {
            assert_eq!(bare(got, text), want, "{got}");
        }
    }
}
