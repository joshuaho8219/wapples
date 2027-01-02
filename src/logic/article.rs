//! What matters of the text of a web page or a window: without the menus, the buttons and the small print around
//! it, and in pieces that a model can take in.

/// Without the marks that stand for pictures, and with only one space or empty line at a time.
fn clean(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in raw.split(['\n', '\r', '\u{2028}', '\u{2029}', '\u{c}', '\u{b}']) {
        let bad = |c: char| matches!(c, '\u{fffc}' | '\u{200b}'..='\u{200f}' | '\u{feff}' | '\u{e000}'..='\u{f8ff}' | '\u{ad}');
        let l = l.chars().filter(|c| !bad(*c)).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        // The same line twice in a row is a link and its label.
        if !l.is_empty() && out.last() != Some(&l) {
            out.push(l);
        }
    }
    out
}

/// A line that somebody has written to be read, as opposed to one that is there to be clicked on.
fn prose(l: &str) -> bool {
    let n = l.chars().count();
    // Scripts without spaces say as much in fewer letters.
    let dense = l.chars().filter(|c| *c as u32 >= 0x2e80).count() * 2 > n;
    let ends = l.ends_with(['.', '!', '?', '…', ':', '"', '”', '“', '»', ')', '。', '！', '？', '”', '」']);
    let many = l.split_whitespace().count();
    if dense {
        n >= 40 || n >= 16 && ends
    } else {
        n >= 120 && many >= 12 || n >= 45 && many >= 7 && ends
    }
}

/// The article in the text of a page, or all of the text if there is none in particular.
pub fn article(raw: &str) -> String {
    let lines = clean(raw);
    // The stretch in which there is the most to read, compared to what is not.
    let worth = |l: &String| {
        let n = l.chars().count() as i64;
        if prose(l) {
            // A letter of Chinese says more than one of English.
            let dense = l.chars().filter(|c| *c as u32 >= 0x2e80).count() as i64;
            (n + dense * 2).min(600)
        } else {
            -18 - n.min(20)
        }
    };
    let (mut best, mut at, mut sum, mut from) = (0i64, 0..0, 0i64, 0);
    for (i, l) in lines.iter().enumerate() {
        if sum <= 0 {
            (sum, from) = (0, i);
        }
        sum += worth(l);
        if sum > best {
            (best, at) = (sum, from..i + 1);
        }
    }
    if best < 300 {
        return lines.join("\n");
    }
    // The longest line shortly before it is its title. In between there may be who wrote it, and when.
    let title = (at.start.saturating_sub(6)..at.start).max_by_key(|i| lines[*i].chars().count()).filter(|i| {
        let n = lines[*i].split_whitespace().count();
        (4..=30).contains(&n) || lines[*i].chars().filter(|c| *c as u32 >= 0x2e80).count() >= 6
    });
    let mut out: Vec<&str> = title.map(|i| lines[i].as_str()).into_iter().collect();
    for i in at.clone() {
        let l = &lines[i];
        // Between paragraphs there are headings, which are followed by something to read, and there is the rest.
        let heading = l.chars().count() <= 90 && lines[i + 1..at.end].first().is_some_and(|n| prose(n));
        if prose(l) || heading && !noise(l) {
            out.push(l);
        }
    }
    out.join("\n\n")
}

fn noise(l: &str) -> bool {
    const WORDS: [&str; 22] = [
        "advertisement",
        "anzeige",
        "publicité",
        "share",
        "teilen",
        "subscribe",
        "sign in",
        "log in",
        "read more",
        "related",
        "comments",
        "cookie",
        "newsletter",
        "follow us",
        "print",
        "listen",
        "save",
        "copy link",
        "facebook",
        "whatsapp",
        "skip to",
        "menu",
    ];
    let low = l.to_lowercase();
    low.split_whitespace().count() <= 4 && WORDS.iter().any(|w| low.contains(w))
}

/// A text in which every sentence is only there once, such as the line at the top of each page. What comes again and
/// again takes its time to read, and hides what does not. Short ones stay, because a table or a list may need them.
pub fn once(text: &str) -> String {
    let (mut seen, mut out) = (std::collections::HashSet::new(), String::with_capacity(text.len()));
    for line in text.split_inclusive('\n') {
        let mut rest = line;
        while !rest.is_empty() {
            let ends = rest.char_indices().zip(rest.chars().skip(1).chain([' ']));
            let end = ends.filter(|((_, c), next)| {
                matches!(c, '.' | '!' | '?') && next.is_whitespace() || matches!(c, '\u{3002}' | '\u{ff01}' | '\u{ff1f}')
            });
            let end = end.map(|((i, c), _)| i + c.len_utf8()).next().unwrap_or(rest.len());
            // What is between two sentences belongs to the first.
            let end = end + rest[end..].len() - rest[end..].trim_start().len();
            let (sentence, more) = rest.split_at(end);
            let s = sentence.trim();
            if s.chars().count() < 24 || seen.insert(s) {
                out.push_str(sentence);
            } else if sentence.ends_with('\n') {
                out.push('\n');
            }
            rest = more;
        }
    }
    out
}

/// Cut a text into pieces of at most so many bytes, where paragraphs or sentences end.
pub fn pieces(text: &str, most: usize) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = text.trim();
    while rest.len() > most {
        let mut end = most;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let head = &rest[..end];
        // Not so early that the piece would be tiny.
        let fits = |i: Option<usize>| i.filter(|i| *i > most / 3);
        let cut = fits(head.rfind("\n\n"))
            .or(fits(head.rfind('\n')))
            .or(fits(head.rfind(". ").map(|i| i + 1)))
            .or(fits(head.rfind('。').map(|i| i + '。'.len_utf8())))
            .or(fits(head.rfind(' ')))
            .unwrap_or(end);
        out.push(rest[..cut].trim());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// Words that were read from a picture, as lines of text: each with its place from the left and its line.
pub fn lines<'a>(words: impl Iterator<Item = (&'a str, usize)>) -> String {
    let (mut out, mut last) = (String::new(), None);
    for (w, line) in words {
        if let Some(l) = last {
            out.push(if l == line { ' ' } else { '\n' });
        }
        out.push_str(w);
        last = Some(line);
    }
    out
}

/// What a page is called, out of the title of a browser's window, which has the browser's name and more at its end.
pub fn page_title(window: &str) -> String {
    const BROWSERS: [&str; 9] = [
        "Microsoft Edge",
        "Google Chrome",
        "Mozilla Firefox",
        "Brave",
        "Opera",
        "Vivaldi",
        "Chromium",
        "Mozilla Firefox Private Browsing",
        "Arc",
    ];
    let clean: String = window.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}')).collect();
    let mut t = clean.trim();
    let end = |t: &str| t.rfind(" - ").or_else(|| t.rfind(" \u{2014} ")).or_else(|| t.rfind(" \u{2013} "));
    let last = |t: &str, i: usize| t[i..].trim_start_matches([' ', '-', '\u{2014}', '\u{2013}']).to_string();
    let Some(i) = end(t).filter(|i| BROWSERS.contains(&last(t, *i).as_str())) else { return t.to_string() };
    t = t[..i].trim_end();
    // Whose window it is, and how many more pages there are in it.
    if let Some(i) = end(t) {
        let l = last(t, i);
        if l.starts_with("Profile ") || matches!(l.as_str(), "Personal" | "Work" | "[InPrivate]" | "Incognito") {
            t = t[..i].trim_end();
        }
    }
    if let Some(i) = t.rfind(" and ").filter(|i| t[*i + 5..].trim_start_matches(|c: char| c.is_ascii_digit()).starts_with(" more page")) {
        t = t[..i].trim_end();
    }
    t.to_string()
}

/// The words in a document of Word, PowerPoint or LibreOffice, which are XML inside.
pub fn markup(xml: &str) -> String {
    let (mut out, mut rest) = (String::new(), xml);
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('>') else { break };
        let tag = &rest[i + 1..i + end];
        let name = tag.trim_start_matches('/').split([' ', '/', '\n', '\t']).next().unwrap_or("");
        match (name, tag.starts_with('/')) {
            // The end of a paragraph, of a heading, or of a row in a table.
            ("w:p" | "a:p" | "text:p" | "text:h" | "w:tr", true) | ("w:br" | "a:br" | "text:line-break", _) => out.push('\n'),
            ("w:tab" | "text:tab" | "text:s", _) | ("w:tc" | "table:table-cell", true) => out.push(' '),
            _ => {}
        }
        rest = &rest[i + end + 1..];
    }
    if !rest.contains('<') {
        out.push_str(rest);
    }
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&#xa0;", " "), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_again_and_again_is_left_out() {
        let page = |n: u32| {
            format!("Norbury Garden Club, minutes, for members only\nPage {n}\nThe club met on day {n}. Nobody had anything to say about it.\n\n")
        };
        let all: String = (1..40).map(page).collect();
        let t = once(&all);
        assert!(
            t.starts_with(
                "Norbury Garden Club, minutes, for members only\nPage 1\nThe club met on day 1. Nobody had anything to say about it.\n\n"
            ),
            "{t}"
        );
        assert!(t.contains("\nPage 39\nThe club met on day 39."), "{t}");
        assert_eq!((t.matches("members only").count(), t.matches("Nobody had").count()), (1, 1));
        assert!(t.len() < all.len() / 2);
        // Nothing is lost of what is only there once, wherever it is.
        for t in [
            "One sentence after another. Is it? It is!\n\n  And a new line, with 3.5 percent.\r\nThe end",
            "| a | b |\n|---|---|\n| 1 | 1 |\n| 1 | 1 |\n",
            "他们靠捕鱼和磨坊为生。那些年没有发生什么事情。一场大火烧毁了教堂。",
            "",
        ] {
            assert_eq!(once(t), t);
        }
    }

    #[test]
    fn pages_are_called_what_they_are() {
        for (w, want) in [
            ("The Norbury lighthouse - Profile 1 - Microsoft\u{200b} Edge", "The Norbury lighthouse"),
            ("News - Today and 3 more pages - Personal - Microsoft Edge", "News - Today"),
            ("Rust - Google Chrome", "Rust"),
            ("Rust \u{2014} Mozilla Firefox", "Rust"),
            ("letter.docx - Word", "letter.docx - Word"),
            ("Untitled", "Untitled"),
            ("", ""),
        ] {
            assert_eq!(page_title(w), want, "{w}");
        }
    }

    #[test]
    fn documents_are_words_in_between_marks() {
        let word = "<?xml version=\"1.0\"?><w:document><w:body><w:p w:rsid=\"1\"><w:r><w:t>Dear </w:t></w:r><w:r><w:t xml:space=\"preserve\">Ms. Lee,</w:t></w:r></w:p>\
<w:p><w:r><w:t>profit &amp;amp; loss &lt; 5</w:t><w:br/><w:t>next</w:t></w:r></w:p><w:p/></w:body></w:document>";
        assert_eq!(markup(word), "Dear Ms. Lee,\nprofit &amp; loss < 5\nnext");
        assert_eq!(markup("<text:h>Title</text:h><text:p>One<text:tab/>two</text:p>"), "Title\nOne two");
        assert_eq!(markup("plain"), "plain");
        assert_eq!(markup("cut <off"), "cut");
        assert_eq!(markup(""), "");
    }

    const PAGE: &str = "Skip to content\nHome\nWorld\nScience\nSign in\nSubscribe\n\u{fffc}\nScience\nOrange trees can grow much older than most people think\nBy A. Writer\n4 min read\nShare\n\
Some orange trees in the south of Europe are more than three hundred years old, and they still bear fruit every winter.\n\
For a long time nobody knew why. Now a group of researchers has found that the oldest trees renew their roots all the time.\n\
Advertisement\nHow the roots do it\n\
The roots of a tree grow for about a year and are then given up, which takes a lot of strength. Old orange trees only give up half of them.\n\
\"We had not expected that at all,\" says the head of the group.\n\
That may help gardeners: trees that are watered deeply, but seldom, seem to grow more of the roots that last.\n\
Related\nHow to peel an orange\nTen juicers compared\nPrivacy\nTerms\n© 2026 The Paper";

    #[test]
    fn the_article_is_found_on_a_page() {
        let a = article(PAGE);
        assert!(a.starts_with("Orange trees can grow much older than most people think\n\nSome orange trees"), "{a}");
        assert!(a.ends_with("more of the roots that last."), "{a}");
        assert!(a.contains("\n\nHow the roots do it\n\n") && a.contains("says the head of the group"));
        for no in ["Sign in", "Advertisement", "Privacy", "juicers", "Share", "\u{fffc}"] {
            assert!(!a.contains(no), "{no}");
        }
    }

    #[test]
    fn what_has_no_article_stays_as_it_is() {
        assert_eq!(article("Name\n\nAda\r\nAge\n36\n36\n"), "Name\nAda\nAge\n36");
        assert_eq!(article(""), "");
        let zh = "首页\n新闻\n科学家发现橙树比人们想象的要长寿得多\n欧洲南部的一些橙树已经有三百多年的历史，它们每年冬天仍然结出果实，这让许多研究人员感到惊讶。\n很长一段时间没有人知道原因。现在一组研究人员发现，最古老的树木会不断更新它们的根系，从而保持活力。\n这可能对园丁有所帮助：深浇水但不经常浇水的树木似乎会长出更多持久的根，而且结出的果实也更甜更多。\n这项研究历时十年，涉及欧洲南部五个国家的两百多棵古树，研究结果将于今年春天发表在一本科学杂志上。\n登录\n隐私";
        let a = article(zh);
        assert!(a.starts_with("科学家") && a.ends_with("科学杂志上。"), "{a}");
    }

    #[test]
    fn long_texts_are_cut_where_something_ends() {
        let t = format!("{}\n\n{}\n\n{}", "One. ".repeat(30).trim(), "Two. ".repeat(30).trim(), "ü".repeat(300));
        let p = pieces(&t, 200);
        assert!(p.iter().all(|p| p.len() <= 200 && !p.is_empty()), "{:?}", p.iter().map(|p| p.len()).collect::<Vec<_>>());
        assert!(p[0].ends_with("One.") && p[1].ends_with("Two."), "{p:?}");
        assert_eq!(p.concat().matches('ü').count(), 300);
        assert_eq!(pieces("short", 100), ["short"]);
        assert!(pieces("  ", 100).is_empty());
    }

    #[test]
    fn words_become_lines() {
        assert_eq!(lines([("File", 0), ("Edit", 0), ("Hello", 1)].into_iter()), "File Edit\nHello");
    }
}
