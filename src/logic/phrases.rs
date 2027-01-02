//! Understands what people ask for most often without any model: at once, and the same way every time.
//!
//! Only what is plain is dealt with here. Everything else, and every other language, is for the model.

use super::pods::aap::Mode;
use super::talk::{address, Bell, Deed, From, Play, Pod, Side};
use super::tongues::{self, Tongue};
use super::{calc, when};

/// A part of what was said, in small letters and as it was.
#[derive(Clone, Copy, Debug)]
struct Words<'a> {
    low: &'a str,
    raw: &'a str,
}

impl<'a> Words<'a> {
    fn cut(&self, from: usize, to: usize) -> Words<'a> {
        let (low, raw) = (&self.low[from..to], &self.raw[from..to]);
        let (a, b) = (low.len() - low.trim_start().len(), low.trim_end().len());
        if a >= b {
            return Words { low: "", raw: "" };
        }
        Words { low: &low[a..b], raw: &raw[a..b] }
    }

    /// What comes after one of these, if it begins with one.
    fn after(&self, starts: &[&str]) -> Option<Words<'a>> {
        let ends = |n: usize| self.low[n..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '\'');
        let n = starts.iter().filter(|s| self.low.starts_with(**s) && ends(s.len())).map(|s| s.len()).max()?;
        Some(self.cut(n, self.low.len()))
    }

    /// What comes before one of these, if it ends with one.
    fn before(&self, ends: &[&str]) -> Option<Words<'a>> {
        let starts = |n: usize| self.low[..n].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let n = ends.iter().filter(|e| self.low.ends_with(**e) && starts(self.low.len() - e.len())).map(|e| e.len()).max()?;
        Some(self.cut(0, self.low.len() - n))
    }

    /// What is around the first of these words in the middle.
    fn around(&self, mid: &str) -> Option<(Words<'a>, Words<'a>)> {
        let m = format!(" {mid} ");
        let i = self.low.find(&m)?;
        Some((self.cut(0, i), self.cut(i + m.len(), self.low.len())))
    }

    fn is(&self, any: &[&str]) -> bool {
        any.contains(&self.low)
    }

    fn empty(&self) -> bool {
        self.low.is_empty()
    }

    fn owned(&self) -> String {
        self.raw.trim_matches(|c: char| c == ':' || c == ',' || c == '"' || c.is_whitespace()).to_string()
    }

    /// Without articles and the like at the beginning.
    fn bare(&self) -> Words<'a> {
        self.after(&["the", "a", "an", "my", "this", "all my", "all the", "all"]).filter(|w| !w.empty()).unwrap_or(*self)
    }
}

/// Whether somebody says yes or no to a question, if this is an answer to one at all.
pub fn agrees(said: &str) -> Option<bool> {
    const YES: [&str; 26] = [
        "yes",
        "yeah",
        "yep",
        "yup",
        "sure",
        "ok",
        "okay",
        "go ahead",
        "do it",
        "please do",
        "of course",
        "right",
        "that's right",
        "correct",
        "delete it",
        "open it",
        "go on",
        "ja",
        "oui",
        "sí",
        "si",
        "sim",
        "是",
        "是的",
        "好",
        "好的",
    ];
    const NO: [&str; 22] = [
        "no",
        "nope",
        "nah",
        "don't",
        "do not",
        "don't do it",
        "stop",
        "cancel",
        "never mind",
        "leave it",
        "keep it",
        "not now",
        "nein",
        "non",
        "não",
        "nao",
        "不",
        "不要",
        "不用",
        "不是",
        "no way",
        "rather not",
    ];
    let t = said.to_lowercase().replace('\u{2019}', "'");
    let t = t.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '!' | ',' | '。' | '！' | '，'));
    let cut = |t: &str| {
        let t = t.trim_end_matches(" please").trim_end_matches(" thanks").trim_end_matches(" thank you");
        t.trim_end_matches([',', ' ']).to_string()
    };
    // "Yes, go ahead" says it twice.
    let of = |t: &str| {
        let t = cut(t);
        YES.contains(&t.as_str()).then_some(true).or(NO.contains(&t.as_str()).then_some(false))
    };
    of(t).or_else(|| {
        let (a, b) = t.split_once([',', ' '])?;
        of(a).filter(|x| of(b.trim_start_matches([',', ' '])) == Some(*x))
    })
}

/// What to do about it, if that is plain. `now` is how many minutes of the day have gone by.
pub fn plain(said: &str, now: u32) -> Option<Deed> {
    let raw = tidy(said);
    // Only these have to do with each other letter by letter.
    let low = raw.to_ascii_lowercase();
    if raw.len() > 160 || raw.is_empty() {
        return None;
    }
    let w = polite(Words { low: &low, raw: &raw });
    // Two things at once take somebody who can think, but names and notes may have that in them.
    timer(w)
        .or_else(|| reminder(w, now))
        .or_else(|| alarm(w, now))
        .or_else(|| unplan(w))
        .or_else(|| appointment(w))
        .or_else(|| pods(w))
        .or_else(|| sound(w))
        .or_else(|| keep(w))
        .or_else(|| look(w))
        .or_else(|| text(w).map(|t| Deed::Read(t.0)))
        .or_else(|| around_here(w))
        .or_else(|| diary(w))
        .or_else(|| sum(w))
        .or_else(|| web(w))
        .or_else(|| search(w))
        .or_else(|| apps(w))
}

/// Without what makes no difference, and with the words that were misheard.
fn tidy(said: &str) -> String {
    let raw: String = said.trim().trim_end_matches(['.', '!', '?', ' ']).replace('\u{2019}', "'").replace('\n', " ");
    heard(&raw).unwrap_or(raw)
}

/// Without the name and the polite words around what is wanted.
fn polite(mut w: Words) -> Words {
    const FIRST: [&str; 13] = [
        "hey qwen",
        "ok qwen",
        "okay qwen",
        "hi qwen",
        "qwen",
        "please",
        "can you",
        "could you",
        "would you",
        "will you",
        "i want you to",
        "i'd like you to",
        "go ahead and",
    ];
    const LAST: [&str; 6] = ["please", "for me", "right now", "now", "thanks", "thank you"];
    while let Some(r) = w.after(&FIRST).filter(|r| !r.empty()) {
        w = r.after(&[","]).unwrap_or(r);
        w = w.cut(w.low.len() - w.low.trim_start_matches([',', ' ']).len(), w.low.len());
    }
    while let Some(r) = w.before(&LAST).filter(|r| !r.empty()) {
        w = r.cut(0, r.low.trim_end_matches([',', ' ']).len());
    }
    w
}

/// "Set a timer" is often written down as "said a timer" or "sat a timer" by somebody who only heard it.
fn heard(said: &str) -> Option<String> {
    let (first, rest) = said.split_once(' ')?;
    let first = first.to_lowercase();
    let set = matches!(first.trim_end_matches(','), "said" | "sat" | "sets" | "sit" | "at" | "send" | "sent");
    let next = rest.split(' ').next()?.to_lowercase();
    (set && matches!(next.as_str(), "a" | "an" | "the" | "my")).then(|| format!("set {rest}"))
}

// ---- Numbers, lengths and times of day -----------------------------------------------------------

fn number(s: &str) -> Option<f64> {
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let s = s.trim();
    if let Ok(n) = s.parse::<f64>() {
        return (n.is_finite() && n >= 0.0).then_some(n);
    }
    if let Some(i) = ONES.iter().position(|o| *o == s) {
        return Some(i as f64);
    }
    let (a, b) = s.split_once([' ', '-']).unwrap_or((s, ""));
    let t = TENS.iter().position(|t| *t == a)? as f64 * 10.0 + 20.0;
    match b {
        "" => Some(t),
        b => ONES[1..10].iter().position(|o| *o == b).map(|i| t + i as f64 + 1.0),
    }
}

/// So many seconds, such as in "an hour and a half".
fn length(s: &str) -> Option<u32> {
    if s.trim().starts_with('-') {
        return None;
    }
    let s = s.trim().replace('-', " ");
    let s = s.strip_prefix("about ").unwrap_or(&s);
    let unit = |u: &str| -> Option<f64> {
        Some(match u {
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            _ => return None,
        })
    };
    match s {
        "half an hour" | "a half hour" | "half hour" => return Some(1800),
        "a quarter of an hour" | "quarter of an hour" => return Some(900),
        "an hour and a half" | "one and a half hours" | "a minute and a half" => {
            return Some(if s.contains("minute") { 90 } else { 5400 });
        }
        _ => {}
    }
    // "1h30m" is one word to people, and four to this.
    let mut words: Vec<String> = vec![];
    for w in s.split_whitespace() {
        let mut part = String::new();
        for c in w.chars() {
            let digit = |c: char| c.is_ascii_digit() || c == '.';
            if part.chars().last().is_some_and(|l| digit(l) != digit(c)) {
                words.push(std::mem::take(&mut part));
            }
            part.push(c);
        }
        words.push(part);
    }
    let (mut all, mut n, mut any) = (0.0, String::new(), false);
    for w in &words {
        if let Some(u) = unit(w) {
            let v = match n.trim() {
                "a" | "an" => 1.0,
                t => number(t)?,
            };
            all += v * u;
            n.clear();
            any = true;
        } else if w != "and" || !any {
            n.push(' ');
            n.push_str(w);
        }
    }
    (any && n.is_empty() && (1.0..=86_400.0).contains(&all)).then_some(all as u32)
}

/// A time of day: minutes into it, and whether it is clear which half of the day is meant.
fn time(s: &str) -> Option<(u32, bool)> {
    let s = s.trim().replace("o'clock", "").replace("a.m.", "am").replace("p.m.", "pm").replace("a.m", "am").replace("p.m", "pm");
    let s = s.trim();
    match s {
        "noon" | "midday" => return Some((720, true)),
        "midnight" => return Some((0, true)),
        _ => {}
    }
    for (end, pm) in [
        ("in the morning", false),
        ("in the afternoon", true),
        ("in the evening", true),
        ("at night", true),
        ("tonight", true),
        ("am", false),
        ("pm", true),
    ] {
        if let Some(t) = s.strip_suffix(end).filter(|t| !t.is_empty()) {
            let (m, _) = time(t.trim())?;
            // Twelve at noon is the one that does not go up.
            let h = match (m / 60, pm) {
                (12, false) => 0,
                (h, true) if h < 12 => h + 12,
                (h, _) => h,
            };
            return Some((h * 60 + m % 60, true));
        }
    }
    for (begin, off) in
        [("half past ", 30i32), ("quarter past ", 15), ("a quarter past ", 15), ("quarter to ", -15), ("a quarter to ", -15)]
    {
        if let Some(h) = s.strip_prefix(begin) {
            let h = number(h).filter(|h| h.fract() == 0.0 && *h >= 1.0 && *h <= 23.0)? as i32;
            return Some(((h * 60 + off) as u32, h > 12));
        }
    }
    if let Some((h, m)) = s.split_once([':', '.']) {
        let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok().filter(|_| m.len() == 2)?);
        return (h < 24 && m < 60).then_some((h * 60 + m, h > 12 || h == 0));
    }
    if let Some(h) = number(s).filter(|h| h.fract() == 0.0 && *h < 24.0 && !s.contains('.')) {
        return Some((h as u32 * 60, h > 12.0 || h == 0.0));
    }
    // "Seven thirty".
    let (h, m) = s.split_once(' ')?;
    let (h, m) = (number(h)?, number(m)?);
    (h.fract() == 0.0 && (1.0..24.0).contains(&h) && (10.0..60.0).contains(&m)).then_some((h as u32 * 60 + m as u32, h > 12.0))
}

/// Without an "am" or a "pm", the next time it is that late, and in the morning for whoever wants to be woken up.
fn hour(t: (u32, bool), now: u32, morning: bool) -> (u32, u32) {
    let (m, clear) = t;
    let m = if clear || morning {
        m
    } else {
        let wait = |m: u32| (m + 1440 - now - 1) % 1440;
        let other = (m + 720) % 1440;
        if wait(other) < wait(m) {
            other
        } else {
            m
        }
    };
    (m / 60, m % 60)
}

// ---- What can be asked for -------------------------------------------------------------------------

fn timer(w: Words) -> Option<Deed> {
    let label = |w: Words| {
        let t = w.after(&["for", "called", "named", "to", "labelled", "labeled"]).unwrap_or(w).bare().owned();
        let mut c = t.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    if let Some(r) = w.after(&["remind me"]) {
        // Either way round.
        if let Some(r) = r.after(&["in"]) {
            for mid in ["to", "that", "about"] {
                if let Some((t, what)) = r.around(mid) {
                    return Some(Deed::Timer(length(t.low)?, label(what)));
                }
            }
            return None;
        }
        let (what, t) = r.after(&["to", "about"])?.around("in")?;
        return Some(Deed::Timer(length(t.low)?, label(what)));
    }
    if let Some(r) = w.after(&["wake me in", "wake me up in"]) {
        return Some(Deed::Timer(length(r.low)?, "Wake up".into()));
    }
    let r = w.after(&["set", "start", "create", "begin"]).unwrap_or(w).bare();
    if let Some(r) = r.after(&["timer", "countdown"]) {
        let r = r.after(&["for", "of"]).unwrap_or(r);
        if let Some(n) = length(r.low) {
            return Some(Deed::Timer(n, String::new()));
        }
        for mid in ["for", "called", "named", "to"] {
            if let Some((t, what)) = r.around(mid) {
                return Some(Deed::Timer(length(t.low)?, label(what)));
            }
        }
        return None;
    }
    for mid in ["timer", "countdown"] {
        if let Some(t) = r.before(&[mid]) {
            return Some(Deed::Timer(length(t.low)?, String::new()));
        }
        if let Some((t, what)) = r.around(mid) {
            return Some(Deed::Timer(length(t.low)?, label(what)));
        }
    }
    None
}

/// "Remind me tomorrow at nine to call the bank", or the other way round: something in the calendar that takes no
/// time itself.
fn reminder(w: Words, now: u32) -> Option<Deed> {
    let r = w.after(&["remind me"])?;
    // Any day will do here, as long as it can be told apart from what is to be done.
    let day = |s: &str| when::date(s, 20_000).is_some();
    let clear = |s: &str| {
        let s = s.trim_start_matches("on ").trim_start_matches("next ").trim_start_matches("this ");
        when::DAYS.iter().chain(&when::MONTHS).any(|n| s.split_whitespace().next().is_some_and(|f| n.eq_ignore_ascii_case(f)))
            || ["today", "tonight", "tomorrow", "the day after tomorrow", "next week", "week", "in "].iter().any(|b| s.starts_with(b))
    };
    // When: a day, a time, or both in any order.
    let when = |t: Words| -> Option<(String, Option<u32>)> {
        let (d, at) = match t.around("at").or_else(|| t.after(&["at"]).map(|r| (r.cut(0, 0), r))) {
            Some((d, r)) => match time(r.low) {
                Some(m) => (d, Some(m)),
                // "At nine tomorrow".
                None => {
                    let i = r.low.rfind([' ']).filter(|i| day(&r.low[*i..]))?;
                    (r.cut(i, r.low.len()), Some(time(&r.low[..i])?))
                }
            },
            None => (t, None),
        };
        if !(d.empty() || clear(d.low) && day(d.low)) {
            return None;
        }
        let at = at.map(|t| {
            let (h, m) = hour(t, if d.empty() { now } else { 419 }, false);
            h * 60 + m
        });
        // Without a day it is the next time it is that late.
        let day = match at {
            _ if !d.empty() => d.low.to_string(),
            Some(m) if m <= now => "tomorrow".into(),
            Some(_) => "today".into(),
            None => return None,
        };
        Some((day, at))
    };
    let make = |what: Words, (day, at): (String, Option<u32>)| {
        let t = what.owned();
        let mut c = t.chars();
        let title = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str())?;
        Some(Deed::Event(title, day, at, Some(0), String::new()))
    };
    if let Some(r) = r.after(&["to", "about", "that"]) {
        // The time comes last, and may be any of the last few words.
        let cuts = r.low.char_indices().filter(|c| c.1 == ' ').map(|c| c.0);
        return cuts.filter_map(|i| Some((r.cut(0, i), when(r.cut(i, r.low.len()))?))).next().and_then(|(what, t)| make(what, t));
    }
    let (t, what) = ["to", "about", "that"].iter().find_map(|m| r.around(m))?;
    make(what, when(t)?)
}

/// Whether this is a day and nothing else. What else there is would be lost.
fn day(s: &str) -> bool {
    let only = |w: &str| {
        let n = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let number = !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
        let named = when::DAYS.iter().chain(&when::MONTHS).any(|n| n.eq_ignore_ascii_case(w));
        number || named || matches!(w, "on" | "next" | "this" | "the" | "of" | "day" | "after" | "today" | "tonight" | "tomorrow")
    };
    !s.trim().is_empty() && s.split_whitespace().all(only) && when::date(s, 20_000).is_some()
}

/// "Cancel my dentist appointment", or "remove lunch with Sara on Friday from my calendar".
fn unplan(w: Words) -> Option<Deed> {
    const KINDS: [&str; 12] =
        ["appointment", "meeting", "event", "reminder", "lunch", "dinner", "breakfast", "party", "lesson", "class", "visit", "entry"];
    let r = w.after(&["cancel", "delete", "remove", "call off"])?;
    let there = r.before(&["from my calendar", "from the calendar", "in my calendar", "on my calendar", "off my calendar"]);
    let r = there.unwrap_or(r);
    if there.is_none() && !r.low.split_whitespace().any(|w| KINDS.contains(&w)) {
        return None;
    }
    // The day comes last.
    let cut = r.low.char_indices().filter(|c| c.1 == ' ').map(|c| c.0).find(|i| day(&r.low[*i..]));
    let (what, on) = cut.map_or((r, ""), |i| (r.cut(0, i), r.low[i..].trim()));
    let what = what.bare();
    (!what.empty()).then(|| Deed::Unplan(what.owned(), on.to_string()))
}

/// "Dentist appointment next Tuesday at 3 pm": something, a day and a time, and nothing else.
fn appointment(w: Words) -> Option<Deed> {
    const ADD: [&str; 12] =
        ["add", "schedule", "create", "put", "book", "plan", "enter", "new event", "add an event", "create an event", "i have", "set up"];
    let w = w.before(&["to my calendar", "in my calendar", "into my calendar", "on my calendar", "to the calendar"]).unwrap_or(w);
    let asked = w.after(&ADD);
    let w = asked.unwrap_or(w);
    // Questions, and what people say about themselves, are something else.
    const NOT: [&str; 49] = [
        "cancel", "delete", "remove", "call off", "to", "what", "what's", "when", "when's", "who", "who's", "where", "how", "why", "which",
        "is", "are", "am", "was", "were", "do", "does", "did", "can", "could", "will", "would", "should", "have", "has", "had", "i", "i'm",
        "i'll", "we", "we're", "he", "she", "it", "it's", "they", "you", "there", "if", "tell", "show", "search", "move", "find",
    ];
    if w.after(&NOT).is_some() || w.low.split_whitespace().count() > 14 || w.low.contains([',', ';']) {
        return None;
    }
    // The day and the time may stand in any order, but at the end.
    let words: Vec<usize> = w.low.char_indices().filter(|c| c.1 == ' ').map(|c| c.0).collect();
    let at = |t: Words| -> Option<(String, u32)> {
        let (d, r) = t.around("at").or_else(|| t.after(&["at"]).map(|r| (r.cut(0, 0), r)))?;
        // Nobody has an appointment in the middle of the night without saying so.
        let time = |s: &str| time(s).map(|t| if !t.1 && t.0 < 7 * 60 { t.0 + 720 } else { t.0 });
        if day(d.low) {
            return Some((d.low.to_string(), time(r.low)?));
        }
        let i = r.low.char_indices().filter(|c| c.1 == ' ').map(|c| c.0).find(|i| day(&r.low[*i..]) && time(&r.low[..*i]).is_some())?;
        d.empty().then(|| Some((r.low[i..].trim().to_string(), time(&r.low[..i])?))).flatten()
    };
    let (title, (day, start)) = words.iter().find_map(|i| Some((w.cut(0, *i), at(w.cut(*i, w.low.len()))?)))?;
    // Those are for the Clock, and not on any day.
    if title.low.split_whitespace().any(|w| matches!(w, "alarm" | "timer" | "countdown")) {
        return None;
    }
    let title = title.bare().owned();
    let mut c = title.chars();
    let title = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str())?;
    Some(Deed::Event(title, day, Some(start), None, String::new()))
}

fn alarm(w: Words, now: u32) -> Option<Deed> {
    if let Some(r) = w.after(&["stop", "cancel", "end", "delete", "remove", "turn off", "switch off", "clear"]) {
        let r = r.bare();
        return match r.low {
            "timer" | "timers" | "countdown" => Some(Deed::Cancel(Bell::Timer)),
            "alarm" | "alarms" => Some(Deed::Cancel(Bell::Alarm)),
            _ => None,
        };
    }
    let wake = w.after(&["wake me", "wake me up"]);
    let r = match wake {
        Some(r) => r,
        None => w.after(&["set", "create", "make", "add"]).unwrap_or(w).bare().after(&["alarm"])?,
    };
    // It rings the next time it is that late, which is today or tomorrow. Any other day is for the calendar.
    let r = r.before(&["tomorrow", "today", "tomorrow morning"]).unwrap_or(r);
    let r = r.after(&["tomorrow", "today"]).unwrap_or(r);
    let r = r.after(&["at", "for"]).unwrap_or(r);
    if let Some(t) = time(r.low) {
        let (h, m) = hour(t, now, wake.is_some());
        return Some(Deed::Alarm(h, m, String::new()));
    }
    let (t, what) = r.around("for").or_else(|| r.around("to"))?;
    let (h, m) = hour(time(t.before(&["tomorrow", "today"]).unwrap_or(t).low)?, now, wake.is_some());
    Some(Deed::Alarm(h, m, what.bare().owned()))
}

fn percent(s: &str) -> Option<u32> {
    let s = s.trim().trim_end_matches('%').trim_end_matches("percent").trim();
    let s = s.strip_prefix("to ").or(s.strip_prefix("at ")).unwrap_or(s);
    match s {
        "max" | "maximum" | "full" | "the maximum" => return Some(100),
        "half" => return Some(50),
        _ => {}
    }
    number(s).filter(|n| *n <= 100.0).map(|n| n as u32)
}

/// AirPods, and what they let through.
fn pods(w: Words) -> Option<Deed> {
    const NAMES: [&str; 5] = ["airpods", "airpod", "air pods", "airpods pro", "airpods max"];
    let mine = |r: Words| NAMES.contains(&r.bare().low);
    if w.after(&["connect", "connect to", "reconnect", "reconnect to", "pair", "switch to"]).is_some_and(mine) {
        return Some(Deed::Pods(Pod::Connect));
    }
    if w.after(&["disconnect", "disconnect from"]).is_some_and(mine) {
        return Some(Deed::Pods(Pod::Disconnect));
    }
    if NAMES.iter().any(|n| w.low.contains(n)) {
        let asks = ["battery", "charge", "charged", "full", "percent", "empty"].iter().any(|b| w.low.split(' ').any(|v| v == *b));
        let begins = ["how", "what", "what's", "is", "are", "check", "show", "tell", "battery", "airpods", "my"];
        if asks && begins.iter().any(|b| w.after(&[b]).is_some()) {
            return Some(Deed::Pods(Pod::Battery));
        }
    }
    // "Turn on noise cancellation", "transparency mode", "set my AirPods to adaptive".
    let to = w.after(&["set", "switch", "put"]).and_then(|r| {
        let (a, b) = r.around("to").or_else(|| r.around("on")).or_else(|| r.around("in"))?;
        mine(a).then_some(b)
    });
    let (mut r, mut on) = (to.unwrap_or(w), true);
    for (words, v) in [(["turn on", "switch on", "enable", "activate"], true), (["turn off", "switch off", "disable", "deactivate"], false)]
    {
        if let Some(x) = r.after(&words) {
            (r, on) = (x, v);
        }
    }
    r = r.after(&["switch to", "change to", "use", "go to"]).unwrap_or(r);
    for (end, v) in [("on", true), ("off", false)] {
        if let Some(x) = r.before(&[end]).map(|x| x.after(&["turn", "switch"]).unwrap_or(x)).filter(|x| !x.empty()) {
            (r, on) = (x, v);
        }
    }
    let r = r.before(&["on my airpods", "of my airpods", "on the airpods"]).unwrap_or(r).bare();
    let r = r.before(&["mode"]).unwrap_or(r);
    // A word by itself could be about anything.
    if r.low == w.low {
        return None;
    }
    let mode = match r.low {
        "noise cancellation" | "noise cancelling" | "noise canceling" | "noise-cancelling" | "active noise cancellation" | "anc" => {
            Mode::Cancel
        }
        "transparency" | "transparent" => Mode::Transparent,
        "adaptive" | "adaptive audio" => Mode::Adaptive,
        _ => return None,
    };
    Some(Deed::Pods(Pod::Mode(if on { mode } else { Mode::Off })))
}

/// Sound, light, and whatever is playing.
fn sound(w: Words) -> Option<Deed> {
    let r = w.after(&["set", "turn", "change", "put", "make"]).unwrap_or(w).bare();
    for (names, what) in [(&["volume", "sound volume"][..], 0), (&["brightness", "screen brightness"][..], 1)] {
        if let Some(r) = r.after(names) {
            let n = percent(r.low)?;
            return Some(if what == 0 { Deed::Volume(n) } else { Deed::Brightness(n) });
        }
    }
    match w.low {
        "mute" | "mute the sound" | "mute the volume" | "mute my pc" | "mute everything" | "turn off the sound" | "turn the sound off"
        | "sound off" | "be quiet" | "silence" => return Some(Deed::Mute(true)),
        "unmute" | "unmute the sound" | "turn on the sound" | "turn the sound on" | "sound on" => return Some(Deed::Mute(false)),
        "louder" | "make it louder" | "turn it up" | "turn up the volume" | "turn the volume up" | "volume up" | "turn up the sound" => {
            return Some(Deed::Louder(true))
        }
        "quieter"
        | "make it quieter"
        | "turn it down"
        | "turn down the volume"
        | "turn the volume down"
        | "volume down"
        | "turn down the sound" => return Some(Deed::Louder(false)),
        "pause" | "pause it" | "pause the music" | "pause the song" | "pause the video" | "pause this" | "stop the music"
        | "stop the song" | "stop playing" => return Some(Deed::Media(Play::Pause)),
        "play" | "resume" | "continue playing" | "play the music" | "resume the music" | "keep playing" | "unpause" => {
            return Some(Deed::Media(Play::Play))
        }
        "skip"
        | "skip it"
        | "skip this"
        | "skip this song"
        | "skip this track"
        | "skip the song"
        | "next"
        | "next song"
        | "next track"
        | "play the next song"
        | "play the next track" => return Some(Deed::Media(Play::Next)),
        "previous song"
        | "previous track"
        | "last song"
        | "play the previous song"
        | "play the last song"
        | "go back a song"
        | "play the previous track" => return Some(Deed::Media(Play::Previous)),
        _ => {}
    }
    // "Dark mode on", "turn off dark mode", "switch to light mode", and the same for what is wireless.
    let (mut r, mut on) = (w, None);
    for (words, v) in
        [(&["turn on", "switch on", "enable", "activate"][..], true), (&["turn off", "switch off", "disable", "deactivate"][..], false)]
    {
        if let Some(x) = r.after(words) {
            (r, on) = (x, Some(v));
            break;
        }
    }
    if on.is_none() {
        for (end, v) in [("on", true), ("off", false)] {
            if let Some(x) = r.before(&[end]) {
                (r, on) = (x, Some(v));
                break;
            }
        }
        r = r.after(&["turn", "switch", "put", "set"]).unwrap_or(r);
    }
    let bare = r.after(&["to", "back to", "to the"]).unwrap_or(r).bare();
    match bare.low {
        "dark mode" | "dark theme" | "night mode" => Some(Deed::Dark(on.unwrap_or(true))),
        "light mode" | "light theme" | "day mode" => Some(Deed::Dark(!on.unwrap_or(true))),
        "wifi" | "wi-fi" | "wlan" => on.map(Deed::Wifi),
        "bluetooth" => on.map(Deed::Bluetooth),
        _ => None,
    }
}

/// What is to be read or looked at. The model says something about that afterwards.
fn look(w: Words) -> Option<Deed> {
    const SEE: [&str; 13] = [
        "what's on my screen",
        "what is on my screen",
        "what's on the screen",
        "what is on the screen",
        "look at my screen",
        "look at the screen",
        "look at this",
        "what am i looking at",
        "what do you see",
        "what can you see",
        "describe my screen",
        "describe the screen",
        "see my screen",
    ];
    if w.is(&SEE) {
        return Some(Deed::Look(true));
    }
    if w.is(&["look at this window", "describe this window", "what's in this window", "what is in this window", "what is this window"]) {
        return Some(Deed::Look(false));
    }
    if w.is(&[
        "take a screenshot",
        "take a picture of the screen",
        "take a screenshot of my screen",
        "screenshot",
        "capture the screen",
        "take a screen shot",
    ]) {
        return Some(Deed::Screenshot);
    }
    None
}

/// What somebody wants to have done with a text that is there already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    /// The mistakes are to go, and nothing else.
    Correct,
    /// They want another text in its place, such as a translation.
    Change,
    /// They want to send something back.
    Reply,
    /// They want to know what is in it.
    Tell,
}

/// Which text somebody is talking about, as long as that is clear, what they want from it, and what else they said.
fn text(w: Words) -> Option<(From, Task, Words)> {
    const TELL: [&str; 12] = [
        "summarize",
        "summarise",
        "sum up",
        "explain",
        "give me a summary of",
        "give me the gist of",
        "give me the key points of",
        "what are the key points of",
        "what is the point of",
        "what's the point of",
        "what's wrong with",
        "tl;dr",
    ];
    const CORRECT: [&str; 13] = [
        "proofread",
        "correct",
        "fix",
        "spellcheck",
        "spell check",
        "check the spelling of",
        "check the spelling in",
        "check the grammar of",
        "fix the spelling of",
        "fix the grammar of",
        "fix the mistakes in",
        "correct the mistakes in",
        "find the mistakes in",
    ];
    const CHANGE: [&str; 9] = ["translate", "rewrite", "rephrase", "paraphrase", "reword", "shorten", "simplify", "improve", "polish"];
    const REPLY: [&str; 8] = [
        "answer",
        "reply to",
        "respond to",
        "write a reply to",
        "write an answer to",
        "write a response to",
        "draft a reply to",
        "draft a response to",
    ];
    for (starts, t) in [(&TELL[..], Task::Tell), (&CORRECT, Task::Correct), (&CHANGE, Task::Change), (&REPLY, Task::Reply)] {
        if let Some(r) = w.after(starts) {
            return which(r).map(|(f, more)| (f, t, more));
        }
    }
    // "Make this sound nicer", "turn it into a poem"
    const HOW: [&str; 34] = [
        "sound",
        "read",
        "more",
        "less",
        "shorter",
        "longer",
        "simpler",
        "clearer",
        "nicer",
        "friendlier",
        "kinder",
        "politer",
        "better",
        "easier",
        "funnier",
        "warmer",
        "formal",
        "polite",
        "concise",
        "brief",
        "short",
        "long",
        "simple",
        "clear",
        "friendly",
        "professional",
        "official",
        "rhyme",
        "a bit",
        "a little",
        "a lot",
        "much",
        "even",
        "into",
    ];
    if let Some((f, more)) = w.after(&["make", "put", "turn", "change"]).and_then(which) {
        return more.after(&HOW).map(|_| (f, Task::Change, more));
    }
    const MISTAKES: [&str; 8] = ["spelled", "spelt", "spelling", "grammar", "mistake", "mistakes", "typo", "typos"];
    let f = w.low.split_whitespace().find_map(|p| match p {
        "this" | "these" => Some(From::This),
        "it" | "that" => Some(From::It),
        _ => None,
    })?;
    if w.after(&["is", "are", "does", "any", "check", "did"]).is_some() && w.low.split_whitespace().any(|p| MISTAKES.contains(&p)) {
        return Some((f, Task::Correct, w.cut(w.low.len(), w.low.len())));
    }
    if w.is(&[
        "what does this mean",
        "what does that mean",
        "what does it mean",
        "what does this say",
        "what is this about",
        "what's this about",
        "what language is this",
    ]) {
        return Some((f, Task::Tell, w.cut(w.low.len(), w.low.len())));
    }
    let asked = w
        .after(&["what is", "what's"])
        .and_then(|r| r.before(&["about"]))
        .or_else(|| w.after(&["what does"]).and_then(|r| r.before(&["say"])))?;
    which(asked).map(|(f, more)| (f, Task::Tell, more))
}

/// Which text these words begin with, and what comes after it.
fn which(w: Words) -> Option<(From, Words)> {
    const PAGES: [&str; 12] =
        ["article", "page", "website", "web page", "webpage", "site", "email", "mail", "document", "thread", "post", "story"];
    const SELECTED: [&str; 14] = [
        "the selected text",
        "this selected text",
        "my selected text",
        "the highlighted text",
        "the marked text",
        "the selection",
        "my selection",
        "this selection",
        "what i have selected",
        "what i've selected",
        "what i selected",
        "the text i have selected",
        "the text i've selected",
        "the text i selected",
    ];
    const COPIED: [&str; 9] = [
        "what i copied",
        "what i have copied",
        "what i've copied",
        "the text i copied",
        "the text i have copied",
        "the text i've copied",
        "the copied text",
        "my clipboard",
        "the clipboard",
    ];
    // Something may follow about how it is to be done, but not the text itself.
    if w.low.contains([':', '"']) || w.low.split_whitespace().count() > 16 {
        return None;
    }
    if let Some(r) = w.after(&SELECTED) {
        return Some((From::Selection, r));
    }
    if let Some(r) = w.after(&COPIED) {
        return Some((From::Clipboard, r));
    }
    let r = w.after(&["this", "the", "that", "these", "my"]);
    if let Some(r) = r.and_then(|r| r.after(&PAGES)) {
        return Some((From::Page, r));
    }
    if let Some(r) = r.and_then(|r| r.after(&["text", "paragraph", "sentence", "message"])) {
        return Some((From::This, r));
    }
    if let Some(r) = w.after(&["this", "these"]) {
        return Some((From::This, r));
    }
    w.after(&["it", "that"]).map(|r| (From::It, r))
}

/// Something that somebody wants to have in another language, and which one that is.
pub fn translation(said: &str) -> Option<(String, String)> {
    const LANGUAGES: [&str; 48] = [
        "arabic",
        "bengali",
        "bulgarian",
        "cantonese",
        "catalan",
        "chinese",
        "croatian",
        "czech",
        "danish",
        "dutch",
        "english",
        "estonian",
        "filipino",
        "finnish",
        "french",
        "german",
        "greek",
        "hebrew",
        "hindi",
        "hungarian",
        "icelandic",
        "indonesian",
        "irish",
        "italian",
        "japanese",
        "korean",
        "latin",
        "latvian",
        "lithuanian",
        "malay",
        "mandarin",
        "norwegian",
        "persian",
        "polish",
        "portuguese",
        "romanian",
        "russian",
        "serbian",
        "slovak",
        "slovenian",
        "spanish",
        "swahili",
        "swedish",
        "thai",
        "turkish",
        "ukrainian",
        "vietnamese",
        "welsh",
    ];
    let (raw, low) = (tidy(said), tidy(said).to_ascii_lowercase());
    let w = polite(Words { low: &low, raw: &raw });
    let (r, mids) = match w.after(&["translate"]) {
        Some(r) => (r, &[" into ", " to "][..]),
        None => (w.after(&["how do you say", "how do i say", "how would you say", "how to say", "what is", "what's"])?, &[" in "][..]),
    };
    let (i, mid) = mids.iter().filter_map(|m| Some((r.low.rfind(m)?, m))).max()?;
    let (text, to) = (r.cut(0, i), r.cut(i + mid.len(), r.low.len()));
    let known = to.low.split_whitespace().last().is_some_and(|l| LANGUAGES.contains(&l)) && to.low.split_whitespace().count() <= 2;
    let text = text.raw.trim_matches(|c: char| c.is_whitespace() || "'\"\u{201c}\u{201d}\u{2018}\u{2019}:,".contains(c));
    // "This" has to be read first.
    let small = text.to_ascii_lowercase();
    let there = which(Words { low: &small, raw: text }).is_some();
    (known && !text.is_empty() && !there).then(|| (text.to_string(), to.owned()))
}

/// Whether more than words is wanted, such as a reminder or a file.
fn more_than_words(w: Words) -> bool {
    const TOOLS: [&str; 41] = [
        "remind",
        "reminder",
        "reminders",
        "alarm",
        "timer",
        "calendar",
        "event",
        "appointment",
        "meeting",
        "schedule",
        "note",
        "notes",
        "sticky",
        "stickies",
        "document",
        "file",
        "files",
        "folder",
        "pdf",
        "save",
        "send",
        "email",
        "mail",
        "open",
        "close",
        "search",
        "google",
        "look",
        "play",
        "screenshot",
        "copy",
        "paste",
        "print",
        "delete",
        "remove",
        "move",
        "window",
        "wallpaper",
        "background",
        "volume",
        "download",
    ];
    w.low.split(|c: char| !c.is_alphanumeric()).any(|p| TOOLS.contains(&p))
}

/// What is to be done with a text, if that takes the text and nothing else. `marked` is whether something is selected
/// in the window in front.
pub fn task(said: &str, marked: bool) -> Option<Task> {
    let (raw, low) = (tidy(said), tidy(said).to_ascii_lowercase());
    let w = polite(Words { low: &low, raw: &raw });
    match text(w) {
        Some((_, t, more)) => (!more_than_words(more)).then_some(t),
        // Something about what is selected. What exactly is for the model to find out.
        None => {
            let this = low.split(|c: char| !c.is_alphanumeric()).any(|p| matches!(p, "this" | "these"));
            (marked && this && points(said) && !more_than_words(w)).then_some(Task::Tell)
        }
    }
}

/// The window in use, and how this computer is doing.
fn around_here(w: Words) -> Option<Deed> {
    const BATTERY: [&str; 9] = [
        "how much battery do i have left",
        "how much battery is left",
        "how much battery do i have",
        "battery level",
        "what's my battery level",
        "what is my battery level",
        "how's my battery",
        "battery status",
        "what's my battery at",
    ];
    if w.is(&BATTERY) {
        return Some(Deed::Status);
    }
    let slow = w.after(&["why is"]).and_then(|r| r.after(&["my pc", "my computer", "my laptop", "this pc", "this computer"]));
    if slow.is_some_and(|r| r.is(&["slow", "so slow", "running slow", "running so slow", "so laggy", "lagging"])) {
        return Some(Deed::Status);
    }
    let r = w.after(&["put", "move", "snap", "make", "send"]);
    fn there<'a>(r: Words<'a>) -> Option<Words<'a>> {
        r.after(&["this window", "the window", "it"])
    }
    if let Some(r) = r.and_then(there) {
        let r = r.after(&["to", "on", "onto", "in"]).unwrap_or(r).bare();
        let r = r.before(&["half", "side", "half of the screen", "side of the screen", "of the screen"]).unwrap_or(r);
        return Some(Deed::Window(match r.low {
            "left" => Side::Left,
            "right" => Side::Right,
            "full screen" | "fullscreen" | "maximized" => Side::Full,
            "center" | "middle" | "centre" => Side::Center,
            _ => return None,
        }));
    }
    for (verbs, side) in [
        (&["maximize", "maximise"][..], Side::Full),
        (&["minimize", "minimise"][..], Side::Minimize),
        (&["center", "centre"][..], Side::Center),
    ] {
        if w.after(verbs).is_some_and(|r| r.empty() || r.is(&["this window", "the window", "it", "this"])) {
            return Some(Deed::Window(side));
        }
    }
    None
}

/// Something that is there already, and is to be kept as a note or a file. What is meant by it is for others to find out.
fn keep(w: Words) -> Option<Deed> {
    // "Make a note of this", "add that to my notes".
    let meant = w.after(&["make a note of", "take a note of", "note", "note down", "write down", "jot down", "remember"]).or_else(|| {
        let r = w.after(&["save", "add", "put", "turn", "keep", "write", "jot"])?;
        r.before(&[
            "as a note",
            "to my notes",
            "in my notes",
            "to the notes",
            "into a note",
            "in a note",
            "down",
            "to stickies",
            "in stickies",
        ])
    });
    if let Some(what) = meant.map(|r| r.before(&["down"]).unwrap_or(r)).and_then(|r| pronoun(r.low)) {
        return Some(Deed::Note(what.into()));
    }
    // "Save that as a document", "make a file out of it".
    let file = w.after(&["save", "keep", "put", "turn", "make", "export", "write"]).and_then(|r| {
        let ways = [
            "as a document",
            "as a text document",
            "as a new document",
            "as a file",
            "as a text file",
            "in a document",
            "in a new document",
            "in a file",
            "into a document",
            "into a new document",
            "into a file",
            "into a text file",
            "to a document",
            "to a file",
            "a document",
            "a file",
            "as document",
            "as file",
        ];
        let out = ["a document of", "a document out of", "a document from", "a file of", "a file out of", "a file from"];
        r.before(&ways).or_else(|| r.after(&out))
    });
    file.and_then(|r| pronoun(r.low)).map(|what| Deed::Document(String::new(), what.into()))
}

/// Notes, and what is in the calendar.
fn diary(w: Words) -> Option<Deed> {
    let notes = [
        "note",
        "make a note",
        "take a note",
        "write a note",
        "new note",
        "make a note that",
        "take a note that",
        "write down",
        "write down that",
        "note down",
        "note that",
        "make a note to",
    ];
    if let Some(r) = w.after(&notes) {
        let t = r.owned();
        return (t.chars().count() > 1).then(|| {
            let mut c = t.chars();
            Deed::Note(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default())
        });
    }
    let ask = [
        "what do i have on my calendar",
        "what do i have",
        "what's on my calendar",
        "what is on my calendar",
        "what's on my schedule",
        "what's planned",
        "what do i have planned",
        "show my calendar for",
        "show me my calendar for",
        "am i free",
        "do i have anything",
        "do i have any plans",
        "do i have any appointments",
        "do i have any events",
        "what are my appointments",
        "what are my plans",
    ];
    let r = w.after(&ask)?;
    let r = r.after(&["for", "on"]).unwrap_or(r);
    let day = if r.empty() { "today" } else { r.low };
    when::date(day, 20_000).map(|_| Deed::Events(day.to_string(), if day.ends_with("week") { 7 } else { 1 }))
}

/// What there is to work out, and what time it is somewhere.
fn sum(w: Words) -> Option<Deed> {
    if let Some(r) = w.after(&["what time is it in", "what's the time in", "what is the time in", "time in", "current time in"]) {
        return (!r.empty()).then(|| Deed::Time(r.owned()));
    }
    let r = w.after(&["what is", "what's", "how much is", "calculate", "work out", "compute", "convert"]).unwrap_or(w);
    let mut t = format!(" {} ", r.low);
    for (a, b) in [
        (" times ", " * "),
        (" multiplied by ", " * "),
        (" x ", " * "),
        (" plus ", " + "),
        (" minus ", " - "),
        (" divided by ", " / "),
        (" over ", " / "),
        (" percent ", "% "),
    ] {
        t = t.replace(a, b);
    }
    let t = t.trim();
    // "Two cats" is no calculation, and neither is "the 3rd of May".
    (t.chars().any(|c| c.is_ascii_digit()) && calc::evaluate(t).is_some()).then(|| Deed::Sum(t.to_string()))
}

fn web(w: Words) -> Option<Deed> {
    if let Some(r) = w.after(&["go to", "open", "visit", "show me", "take me to"]) {
        let site = r.low.replace(" dot ", ".");
        if address(&site).is_some() {
            return Some(Deed::Web(site));
        }
    }
    if let Some(r) = w.after(&["what's the weather", "what is the weather", "how's the weather", "how is the weather", "weather"]) {
        let r = r.after(&["like", "forecast"]).unwrap_or(r);
        return (r.low.split_whitespace().count() <= 6).then(|| Deed::Web(format!("weather {}", r.raw).trim().to_string()));
    }
    let all = [
        "google",
        "search the web for",
        "search the internet for",
        "search online for",
        "search google for",
        "look up online",
        "web search for",
        "search the web",
    ];
    if let Some(r) = w.after(&all) {
        return (!r.empty()).then(|| Deed::Web(r.owned()));
    }
    let r = w.after(&["search for", "look up", "look for", "find"])?.before(&[
        "online",
        "on the web",
        "on google",
        "on the internet",
        "on the web",
    ])?;
    (!r.empty()).then(|| Deed::Web(r.owned()))
}

/// "Find my biology notes", "where is the document about the roof": files that go by these words.
fn search(w: Words) -> Option<Deed> {
    const LOOK: [&str; 7] = ["find", "look for", "search for", "where is", "where's", "where are", "locate"];
    let r = w.after(&LOOK)?;
    let some = [
        "my",
        "the file",
        "the files",
        "the document",
        "the documents",
        "the pdf",
        "the folder",
        "the spreadsheet",
        "the presentation",
        "a file called",
        "a file named",
        "files about",
        "files called",
        "files named",
        "files with",
        "documents about",
    ];
    let r = r.after(&some)?;
    let r = r.after(&["about", "called", "named", "with"]).unwrap_or(r);
    // Not everything that people look for is a file.
    let odd = ["phone", "keys", "way", "location", "ip", "mouse", "cursor", "car"];
    let n = r.low.split_whitespace().count();
    ((1..=6).contains(&n) && !r.low.split_whitespace().any(|w| odd.contains(&w))).then(|| Deed::Files(r.owned(), false))
}

/// "This" for what is in the window in front, and "it" for what the talk was about, if that is all that is said.
pub fn pronoun(said: &str) -> Option<&'static str> {
    match said.trim().to_ascii_lowercase().as_str() {
        "this" | "these" | "this page" | "this article" | "this website" | "this text" | "the selected text" | "the selection" => {
            Some("this")
        }
        "it" | "that" => Some("it"),
        // "The translation", "that letter"
        s => {
            const TEXTS: [&str; 15] = [
                "answer",
                "translation",
                "summary",
                "letter",
                "text",
                "poem",
                "story",
                "essay",
                "speech",
                "recipe",
                "list",
                "reply",
                "response",
                "version",
                "article",
            ];
            let (first, rest) = s.split_once(' ')?;
            let it = matches!(first, "the" | "that" | "your") && TEXTS.contains(&rest.strip_prefix("new ").unwrap_or(rest));
            it.then_some("it")
        }
    }
}

/// The language that somebody wants to have something in, as in "translate this into German".
pub fn language(said: &str) -> Option<Tongue> {
    if let Some((_, to)) = translation(said) {
        return tongues::named(&to);
    }
    let (raw, low) = (tidy(said), tidy(said).to_ascii_lowercase());
    let w = polite(Words { low: &low, raw: &raw });
    let r = w.after(&["translate", "put", "say", "turn", "write"])?;
    let at = [" into ", " to ", " in "].iter().filter_map(|m| Some(r.low.rfind(m)? + m.len())).max()?;
    tongues::named(&r.low[at..])
}

/// What "this" is called, put in where somebody speaks of it in something that is to be kept: "Read this article" becomes
/// "Read \u{201c}The Norbury lighthouse\u{201d}". Nothing if nobody does.
pub fn named(words: &str, name: &str) -> Option<String> {
    const THINGS: [&str; 15] = [
        "article", "page", "web page", "webpage", "website", "site", "email", "mail", "document", "thread", "post", "text", "message",
        "file", "story",
    ];
    if pronoun(words).is_some() {
        return Some(name.to_string());
    }
    let low = words.to_ascii_lowercase();
    let w = Words { low: &low, raw: words };
    let (before, r) = w.around("this").or_else(|| w.before(&["this"]).map(|b| (b, w.cut(low.len(), low.len()))))?;
    let rest = if r.empty() { r } else { r.after(&THINGS)? };
    Some(format!("{} \u{201c}{name}\u{201d} {}", before.raw, rest.raw).trim().to_string())
}

/// Whether somebody points at something, as in "can you make this sound nicer". "This week" is not pointing.
pub fn points(said: &str) -> bool {
    const THIS: [&str; 13] =
        ["these", "dies", "diese", "diesen", "dieses", "das", "ceci", "cela", "\u{e7}a", "esto", "questo", "isto", "isso"];
    const TIMES: [&str; 23] = [
        "morning",
        "noon",
        "afternoon",
        "evening",
        "night",
        "day",
        "week",
        "weekend",
        "month",
        "quarter",
        "year",
        "time",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "pc",
        "computer",
        "laptop",
        "one",
    ];
    let low = said.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let this = |i: usize| words[i] == "this" && !words.get(i + 1).is_some_and(|n| TIMES.contains(n));
    (0..words.len()).any(|i| this(i) || THIS.contains(&words[i])) || low.contains('\u{8fd9}') || low.contains('\u{9019}')
}

/// "Find the chronicle" may be about a file as well: these words, if there is one that goes by them.
pub fn perhaps_file(said: &str) -> Option<String> {
    let raw = said.trim().trim_end_matches(['.', '!', '?', ' ']).to_string();
    let low = raw.to_ascii_lowercase();
    let w = Words { low: &low, raw: &raw };
    let r = w.after(&["find the", "look for the", "search for the", "where is the", "where's the", "open the"])?;
    (1..=5).contains(&r.low.split_whitespace().count()).then(|| r.owned())
}

/// Apps and settings. Whoever asks for something that there is not will be heard by the model.
fn apps(w: Words) -> Option<Deed> {
    // Words that mean something other than an app.
    const ELSE: [&str; 24] = [
        "file",
        "files",
        "document",
        "documents",
        "pdf",
        "folder",
        "page",
        "website",
        "window",
        "tab",
        "photo",
        "picture",
        "image",
        "email",
        "mail",
        "link",
        "song",
        "video",
        "presentation",
        "spreadsheet",
        "letter",
        "note",
        "article",
        "it",
    ];
    let name = |r: Words| {
        let r = r.bare();
        let r = r.before(&["app", "application", "program"]).unwrap_or(r);
        let n = r.low.split_whitespace().count();
        let odd = r
            .low
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| ELSE.contains(&w) || matches!(w, "and" | "then" | "with" | "called" | "named" | "this" | "that" | "these" | "them"));
        ((1..=4).contains(&n) && !odd).then(|| r.owned())
    };
    if let Some(r) = w.after(&["open", "show", "show me", "go to", "launch", "take me to"]) {
        let r = r.bare();
        if r.is(&["settings", "system settings"]) {
            return Some(Deed::App("System Settings".into()));
        }
        if let Some(p) = r.before(&["settings", "preferences", "options"]).filter(|p| p.low.split_whitespace().count() <= 3) {
            return Some(Deed::Settings(p.owned()));
        }
    }
    if let Some(r) = w.after(&["open", "launch", "start", "open up", "run", "switch to"]) {
        return name(r).map(Deed::App);
    }
    let r = w.after(&["close", "quit", "exit"])?;
    name(r).map(Deed::Quit)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five past one in the afternoon.
    const NOW: u32 = 785;

    #[test]
    fn what_people_say_most() {
        let s = String::from;
        let none = String::new;
        for (said, want) in [
            ("Set a timer for 10 minutes", Deed::Timer(600, none())),
            ("set a 10 minute timer for the pasta", Deed::Timer(600, s("Pasta"))),
            ("hey Qwen, start a 25-minute timer please", Deed::Timer(1500, none())),
            ("timer 90 seconds", Deed::Timer(90, none())),
            ("set a timer for an hour and a half", Deed::Timer(5400, none())),
            ("set a timer for 1h30m", Deed::Timer(5400, none())),
            ("set a timer for ten minutes called Eggs", Deed::Timer(600, s("Eggs"))),
            ("remind me in 45 minutes to call mom", Deed::Timer(2700, s("Call mom"))),
            ("remind me to check the oven in half an hour", Deed::Timer(1800, s("Check the oven"))),
            ("dentist appointment next Tuesday at 3 pm", Deed::Event(s("Dentist appointment"), s("next tuesday"), Some(900), None, none())),
            (
                "Add lunch with Sara tomorrow at noon to my calendar",
                Deed::Event(s("Lunch with Sara"), s("tomorrow"), Some(720), None, none()),
            ),
            ("meeting with Ben at 10 on Thursday", Deed::Event(s("Meeting with Ben"), s("on thursday"), Some(600), None, none())),
            ("schedule a call with Anna on March 3 at 4", Deed::Event(s("Call with Anna"), s("on march 3"), Some(960), None, none())),
            ("find my biology notes", Deed::Files(s("biology notes"), false)),
            ("Where is the document about the roof?", Deed::Files(s("the roof"), false)),
            ("look for files called budget", Deed::Files(s("budget"), false)),
            ("cancel my dentist appointment", Deed::Unplan(s("dentist appointment"), none())),
            ("Delete the meeting with Ben on Tuesday", Deed::Unplan(s("meeting with Ben"), s("on tuesday"))),
            ("remove yoga from my calendar", Deed::Unplan(s("yoga"), none())),
            ("cancel my dentist appointment next Tuesday", Deed::Unplan(s("dentist appointment"), s("next tuesday"))),
            ("said a timer for five minutes.", Deed::Timer(300, none())),
            ("Sat an alarm for 7 am", Deed::Alarm(7, 0, none())),
            ("said the volume to 30", Deed::Volume(30)),
            ("remind me tomorrow at 9 to call the bank", Deed::Event(s("Call the bank"), s("tomorrow"), Some(540), Some(0), none())),
            ("remind me to call the bank tomorrow at 9 am", Deed::Event(s("Call the bank"), s("tomorrow"), Some(540), Some(0), none())),
            ("Remind me at 5 pm to pick up Ben", Deed::Event(s("Pick up Ben"), s("today"), Some(1020), Some(0), none())),
            ("remind me at 8 am to take my pills", Deed::Event(s("Take my pills"), s("tomorrow"), Some(480), Some(0), none())),
            ("remind me to water the plants on Friday", Deed::Event(s("Water the plants"), s("on friday"), None, Some(0), none())),
            ("Can you wake me up at half past seven tomorrow?", Deed::Alarm(7, 30, none())),
            ("set an alarm for 6 pm", Deed::Alarm(18, 0, none())),
            ("set an alarm for 6", Deed::Alarm(18, 0, none())),
            ("set an alarm for 7", Deed::Alarm(19, 0, none())),
            ("set an alarm for 7 in the morning", Deed::Alarm(7, 0, none())),
            ("wake me at 7", Deed::Alarm(7, 0, none())),
            ("set an alarm for 12:30 am", Deed::Alarm(0, 30, none())),
            ("set an alarm for 2:15 p.m. for the meeting", Deed::Alarm(14, 15, s("meeting"))),
            ("alarm at seven thirty tomorrow morning", Deed::Alarm(19, 30, none())),
            ("stop the timer", Deed::Cancel(Bell::Timer)),
            ("turn off all my alarms", Deed::Cancel(Bell::Alarm)),
            ("volume 20", Deed::Volume(20)),
            ("Set the volume to 35%", Deed::Volume(35)),
            ("turn the volume to fifty percent", Deed::Volume(50)),
            ("brightness to 70", Deed::Brightness(70)),
            ("turn it down", Deed::Louder(false)),
            ("mute the sound", Deed::Mute(true)),
            ("turn on dark mode", Deed::Dark(true)),
            ("dark mode off", Deed::Dark(false)),
            ("switch back to light mode", Deed::Dark(false)),
            ("turn off the wi-fi", Deed::Wifi(false)),
            ("connect my airpods", Deed::Pods(Pod::Connect)),
            ("disconnect the airpods", Deed::Pods(Pod::Disconnect)),
            ("turn on noise cancellation", Deed::Pods(Pod::Mode(Mode::Cancel))),
            ("turn noise cancelling off", Deed::Pods(Pod::Mode(Mode::Off))),
            ("transparency mode", Deed::Pods(Pod::Mode(Mode::Transparent))),
            ("set my airpods to adaptive", Deed::Pods(Pod::Mode(Mode::Adaptive))),
            ("switch to transparency on my airpods", Deed::Pods(Pod::Mode(Mode::Transparent))),
            ("how full are my airpods", Deed::Pods(Pod::Battery)),
            ("airpods battery", Deed::Pods(Pod::Battery)),
            ("what's the battery of my airpods", Deed::Pods(Pod::Battery)),
            ("switch bluetooth on", Deed::Bluetooth(true)),
            ("skip this song", Deed::Media(Play::Next)),
            ("pause the music", Deed::Media(Play::Pause)),
            ("what\u{2019}s on my screen right now?", Deed::Look(true)),
            ("take a screenshot", Deed::Screenshot),
            ("summarize this article", Deed::Read(From::Page)),
            ("Explain the text I have selected to me", Deed::Read(From::Selection)),
            ("translate what I copied into English", Deed::Read(From::Clipboard)),
            ("what is this page about?", Deed::Read(From::Page)),
            ("translate this into German", Deed::Read(From::This)),
            ("Summarize this in one sentence", Deed::Read(From::This)),
            ("summarize this article in three sentences", Deed::Read(From::Page)),
            ("explain this to me", Deed::Read(From::This)),
            ("What does this mean?", Deed::Read(From::This)),
            ("rewrite it", Deed::Read(From::It)),
            ("how much battery do I have left?", Deed::Status),
            ("why is my computer so slow?", Deed::Status),
            ("put this window on the left half", Deed::Window(Side::Left)),
            ("maximize this window", Deed::Window(Side::Full)),
            ("note: buy milk and eggs", Deed::Note(s("Buy milk and eggs"))),
            ("make a note that Anna called", Deed::Note(s("Anna called"))),
            ("what do I have on my calendar tomorrow?", Deed::Events(s("tomorrow"), 1)),
            ("What's on my calendar?", Deed::Events(s("today"), 1)),
            ("am I free on Monday?", Deed::Events(s("monday"), 1)),
            ("what is 17.5% of 1280?", Deed::Sum(s("17.5% of 1280"))),
            ("what's 12 times 37", Deed::Sum(s("12 * 37"))),
            ("what time is it in Tokyo?", Deed::Time(s("Tokyo"))),
            ("go to youtube.com", Deed::Web(s("youtube.com"))),
            ("what's the weather tomorrow?", Deed::Web(s("weather tomorrow"))),
            ("search the web for the best pizza in Chicago", Deed::Web(s("the best pizza in Chicago"))),
            ("open spotify", Deed::App(s("spotify"))),
            ("Open the Calculator app", Deed::App(s("Calculator"))),
            ("close Spotify", Deed::Quit(s("Spotify"))),
            ("show me the wifi settings", Deed::Settings(s("wifi"))),
        ] {
            assert_eq!(plain(said, NOW), Some(want), "{said}");
        }
    }

    #[test]
    fn what_to_do_with_a_text() {
        use Task::*;
        // Whether something is selected only matters for what is not one of the usual ways to say it.
        for (t, want) in [
            ("translate this into German", Some(Change)),
            ("Can you make this sound more official?", Some(Change)),
            ("make it shorter", Some(Change)),
            ("turn this into a poem", Some(Change)),
            ("translate this page into German and make it shorter", Some(Change)),
            ("Is this spelled right?", Some(Correct)),
            ("are there any mistakes in this", Some(Correct)),
            ("fix the grammar of this text", Some(Correct)),
            ("reply to this email, Friday is fine", Some(Reply)),
            ("what does this mean?", Some(Tell)),
            ("summarize this page", Some(Tell)),
            ("summarize this document in one sentence", Some(Tell)),
            // Here something has to be done as well, which takes the tools.
            ("summarize this page and save it as a note", None),
            ("turn this into a reminder", None),
            ("make this window bigger", None),
            ("fix my wifi", None),
            ("translate good morning into French", None),
            ("explain how a fridge works", None),
            ("answer the phone", None),
            ("what time is it", None),
        ] {
            assert_eq!(task(t, false), want, "{t}");
        }
        for (t, want) in [
            ("is this a good deal?", Some(Tell)),
            ("who wrote this", Some(Tell)),
            ("remind me about this tomorrow", None),
            ("put this in my calendar", None),
            ("do I have anything on this week?", None),
            ("who wrote Romeo and Juliet?", None),
        ] {
            assert_eq!(task(t, true), want, "{t}");
        }
    }

    #[test]
    fn a_file_only_for_somebody_who_says_so() {
        let file = |what: &str| Some(Deed::Document(String::new(), what.into()));
        for (t, want) in [
            ("save that as a document", file("it")),
            ("Save it as a file please", file("it")),
            ("put this into a new document", file("this")),
            ("make a document out of it", file("it")),
            ("save the translation as a text file", file("it")),
            ("turn that letter into a document", file("it")),
            ("make this shorter", Some(Deed::Read(From::This))),
            ("save the file", None),
        ] {
            assert_eq!(plain(t, 800), want, "{t}");
        }
    }

    #[test]
    fn what_language_it_is_to_be_in() {
        for (t, want) in [
            ("translate this into German", Some("de")),
            ("Translate it to Brazilian Portuguese, please", Some("pt")),
            ("how do you say good morning in French?", Some("fr")),
            ("say that in Spanish", Some("es")),
            ("translate this into German and make it shorter", Some("de")),
            ("put this in my calendar", None),
            ("what is on my screen", None),
        ] {
            assert_eq!(language(t).map(|l| l[0]), want, "{t}");
        }
    }

    #[test]
    fn what_is_to_be_translated() {
        for (t, want) in [
            ("translate 'good morning' into French", Some(("good morning", "French"))),
            ("Translate I want to go to the station to Japanese, please", Some(("I want to go to the station", "Japanese"))),
            ("how do you say thank you in Brazilian Portuguese?", Some(("thank you", "Brazilian Portuguese"))),
            ("What's the German for cheese", None),
            ("what is cheese in German", Some(("cheese", "German"))),
            ("translate this into German", None),
            ("translate this page to Spanish", None),
            ("translate it to French", None),
            ("what is 5 miles in kilometers", None),
            ("what is the time in Tokyo", None),
        ] {
            assert_eq!(translation(t), want.map(|w| (w.0.to_string(), w.1.to_string())), "{t}");
        }
    }

    #[test]
    fn this_is_never_taken_at_its_word() {
        let note = |t: &str| Some(Deed::Note(t.into()));
        for (t, want) in [
            ("make a note of this", note("this")),
            ("note this down", note("this")),
            ("add this to my notes", note("this")),
            ("save that as a note", note("it")),
            ("write that down please", note("it")),
            ("make a note of the milk", note("Of the milk")),
            ("note that Anna called", note("Anna called")),
            ("open this", None),
            ("close this", None),
        ] {
            assert_eq!(plain(t, 800), want, "{t}");
        }
        let name = |t: &str| named(t, "The roof");
        assert_eq!(name("This").as_deref(), Some("The roof"));
        assert_eq!(name("Read this article").as_deref(), Some("Read “The roof”"));
        assert_eq!(name("Call Anna about this").as_deref(), Some("Call Anna about “The roof”"));
        assert_eq!(name("Send this page to Tom").as_deref(), Some("Send “The roof” to Tom"));
        assert_eq!(name("Finish this week's report"), None);
        assert_eq!(name("Call the bank"), None);
    }

    #[test]
    fn pointing_at_something() {
        for (t, want) in [
            ("can you make this sound nicer", true),
            ("Is this spelled right?", true),
            ("Mach das freundlicher", true),
            ("把这个翻译成英文", true),
            ("who wrote Romeo and Juliet?", false),
            ("is it going to rain", false),
            ("do I have anything on this week?", false),
            ("am I free this Friday evening", false),
            ("does this week's plan say this?", true),
        ] {
            assert_eq!(points(t), want, "{t}");
        }
    }

    #[test]
    fn what_may_be_a_file() {
        for (t, want) in [
            ("find the chronicle", Some("chronicle")),
            ("Where's the Rental Contract?", Some("Rental Contract")),
            ("open the minutes", Some("minutes")),
            ("find the best pizza in the whole city of Chicago", None),
            ("find out what this is", None),
        ] {
            assert_eq!(perhaps_file(t).as_deref(), want, "{t}");
        }
        assert_eq!(plain("where is my phone", NOW), None);
    }

    #[test]
    fn yes_and_no() {
        for (t, want) in [
            ("yes", Some(true)),
            ("Yes, please.", Some(true)),
            ("Yes, go ahead.", Some(true)),
            ("OK do it", Some(true)),
            ("Sure!", Some(true)),
            ("好的。", Some(true)),
            ("no", Some(false)),
            ("No, thanks.", Some(false)),
            ("No, don\u{2019}t.", Some(false)),
            ("never mind", Some(false)),
            ("yes, but on Friday", None),
            ("no idea what you mean", None),
            ("what is that?", None),
            ("", None),
        ] {
            assert_eq!(agrees(t), want, "{t}");
        }
    }

    #[test]
    fn the_rest_is_for_the_model() {
        for said in [
            "",
            "hello",
            "who wrote Romeo and Juliet?",
            "open the PDF about the rental contract",
            "open my tax return file",
            "turn on dark mode and open Spotify",
            "set an alarm for Monday at 8",
            "remind me to look at the report",
            "remind me to call Ben",
            "what did I do on Friday at 3 pm",
            "haircut on Friday at 4 pm, and lunch with Sara tomorrow at noon",
            "I have to be at work on Monday at 8",
            "lunch with Sara",
            "the flight lands at the airport tomorrow",
            "play some jazz",
            "write a letter to my landlord",
            "translate 'good morning' into French",
            "close this window",
            "what is the capital of France?",
            "what is love",
            "how long is a timer",
            "what does this word mean",
            "summarize the history of Rome",
            "what is two",
            "set a timer",
            "set the volume",
            "open the page with the recipe and summarize it",
            "stelle einen Timer auf 10 Minuten",
            "打开计算器",
        ] {
            assert_eq!(plain(said, NOW), None, "{said}");
        }
    }

    #[test]
    fn lengths_and_times() {
        for (s, want) in [("1 hour 30 minutes", 5400), ("2.5 minutes", 150), ("an hour", 3600), ("twenty five minutes", 1500), ("90s", 90)]
        {
            assert_eq!(length(s), Some(want), "{s}");
        }
        for s in ["", "ten", "minutes", "3 days", "a few minutes", "0 minutes", "-5 minutes"] {
            assert_eq!(length(s), None, "{s}");
        }
        for (s, want) in [
            ("noon", (720, true)),
            ("12 pm", (720, true)),
            ("12am", (0, true)),
            ("quarter to eight", (465, false)),
            ("18:45", (1125, true)),
            ("7.30", (450, false)),
            ("nine o'clock", (540, false)),
        ] {
            assert_eq!(time(s), Some(want), "{s}");
        }
        for s in ["", "25:00", "7:5", "7:75", "soon", "1.5"] {
            assert_eq!(time(s), None, "{s}");
        }
    }
}
