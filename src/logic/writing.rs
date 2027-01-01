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

/// What to ask for about each piece of a text that is too long to be read at once.
pub const PIECE: &str = "Write down everything that matters in this part of a longer text, with names, numbers and dates, in a few \
short sentences.";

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

#[cfg(test)]
mod tests {
    use super::*;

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
