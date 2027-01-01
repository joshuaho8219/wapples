//! Days the way people speak of them: today, next Tuesday, in two weeks, January 5.
//!
//! A day is a number: how many there have been since 1970, by the clock on the wall.

use super::cal;

pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// From Monday on.
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Year, month and day.
pub fn parts(day: i64) -> (i32, u32, u32) {
    // Counted in years that begin in March.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let n = d - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    ((y + era * 400 + (month <= 2) as i64) as i32, month as u32, (n - (153 * m + 2) / 5 + 1) as u32)
}

/// 0 is Monday. The first of January 1970 was a Thursday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

fn valid(y: i32, m: u32, d: u32) -> Option<i64> {
    ((1900..2200).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= cal::days_in_month(y, m)).then(|| cal::days(y, m, d))
}

/// The day that somebody means, if it can be told.
pub fn date(said: &str, today: i64) -> Option<i64> {
    let s = said.trim().to_lowercase().replace(',', " ");
    let w: Vec<&str> = s.split_whitespace().filter(|w| !matches!(*w, "on" | "the" | "of" | "this" | "coming" | "at")).collect();
    let number = |w: &str| -> Option<i64> {
        const NAMES: [&str; 13] =
            ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
        let bare = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        NAMES
            .iter()
            .position(|n| *n == w)
            .map(|n| n as i64)
            .or(if w == "a" || w == "an" { Some(1) } else { None })
            .or_else(|| bare.parse().ok())
    };
    match w.as_slice() {
        ["today" | "tonight" | "now"] => return Some(today),
        ["tomorrow", ..] => return Some(today + 1),
        ["yesterday"] => return Some(today - 1),
        ["day", "after", "tomorrow"] => return Some(today + 2),
        ["in", n, unit] | [n, unit, "from", "now" | "today"] => {
            let n = number(n)?;
            return match unit.trim_end_matches('s') {
                "day" => Some(today + n),
                "week" => Some(today + n * 7),
                "month" => {
                    let (y, m, d) = parts(today);
                    let (y, m) = cal::add_months(y, m, n as i32);
                    valid(y, m, d.min(cal::days_in_month(y, m)))
                }
                "year" => {
                    let (y, m, d) = parts(today);
                    valid(y + n as i32, m, d).or_else(|| valid(y + n as i32, m, d - 1))
                }
                _ => None,
            };
        }
        ["next", "week"] => return Some(today + 7 - weekday(today) as i64),
        ["next", "month"] => {
            let (y, m, _) = parts(today);
            let (y, m) = cal::add_months(y, m, 1);
            return valid(y, m, 1);
        }
        ["weekend"] => return Some(today + (5 - weekday(today) as i64).rem_euclid(7)),
        _ => {}
    }
    // A day of the week, perhaps with the date after it, which says more.
    let named = |w: &str| (w.len() >= 3).then(|| DAYS.iter().position(|d| d.to_lowercase().starts_with(w))).flatten();
    let month =
        |w: &str| (w.len() >= 3).then(|| MONTHS.iter().position(|m| m.to_lowercase().starts_with(w.trim_end_matches('.')))).flatten();
    let rest: Vec<&str> = w.iter().copied().filter(|w| named(w).is_none() && *w != "next").collect();
    if rest.is_empty() {
        let d = w.iter().find_map(|w| named(w))? as i64;
        let ahead = (d - weekday(today) as i64).rem_euclid(7);
        return Some(today + if ahead == 0 { 7 } else { ahead });
    }
    let (ty, _, _) = parts(today);
    // Without a year it is the next time there is such a day.
    let soon = |m: u32, d: u32, y: Option<i32>| match y {
        Some(y) => valid(if y < 100 { y + 2000 } else { y }, m, d),
        None => (ty..ty + 5).filter_map(|y| valid(y, m, d)).find(|v| *v >= today),
    };
    if let Some(i) = rest.iter().position(|w| month(w).is_some()) {
        let m = month(rest[i])? as u32 + 1;
        let mut numbers = rest.iter().filter_map(|w| number(w.trim_end_matches('.')));
        let (a, b) = (numbers.next()?, numbers.next());
        let (d, y) = if a > 31 { (b?, Some(a as i32)) } else { (a, b.map(|b| b as i32)) };
        return soon(m, d as u32, y);
    }
    // In numbers only: as in 2027-01-05, in 1/5/2027, or in 5.1.2027.
    let one = rest.first()?.split('t').next()?;
    let sep = one.chars().find(|c| matches!(c, '-' | '/' | '.'))?;
    let n: Vec<i64> = one.split(sep).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    match (n.as_slice(), sep) {
        ([y, m, d], _) if *y > 31 => valid(*y as i32, *m as u32, *d as u32),
        ([d, m, y], '.') => soon(*m as u32, *d as u32, Some(*y as i32)),
        ([d, m], '.') => soon(*m as u32, *d as u32, None),
        ([a, b, y], _) if *a > 12 => soon(*b as u32, *a as u32, Some(*y as i32)),
        ([a, b, y], _) => soon(*a as u32, *b as u32, Some(*y as i32)),
        ([a, b], _) if *a > 12 => soon(*b as u32, *a as u32, None),
        ([a, b], _) => soon(*a as u32, *b as u32, None),
        _ => None,
    }
}

/// A day in figures, which cannot be mistaken for another.
pub fn plain(day: i64) -> String {
    let (y, m, d) = parts(day);
    format!("{y}-{m:02}-{d:02}")
}

/// The day that is spoken of somewhere in a text, if there is one and no other.
pub fn spoken_of(text: &str, today: i64) -> Option<i64> {
    let low = text.to_lowercase().replace(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '/' | '.'), " ");
    let w: Vec<&str> = low.split_whitespace().map(|w| w.trim_end_matches('.')).collect();
    let clear = |w: &str| {
        let whole = DAYS.iter().chain(&MONTHS).any(|n| n.eq_ignore_ascii_case(w));
        whole || matches!(w, "today" | "tonight" | "tomorrow" | "week" | "weeks" | "days" | "months" | "weekend")
    };
    let (mut found, mut i) = (vec![], 0);
    while i < w.len() {
        // The longest way to say it counts: "the day after tomorrow" is not tomorrow.
        let here = (1..=4usize.min(w.len() - i)).rev().find_map(|n| {
            let some = &w[i..i + n];
            let d = some.iter().any(|w| clear(w)).then(|| date(&some.join(" "), today)).flatten()?;
            // "May" is a month only if there is a day with it, and "week" says nothing by itself.
            let month = some.iter().any(|w| MONTHS.iter().any(|m| m.eq_ignore_ascii_case(w)));
            (!month || some.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()))).then_some((n, d))
        });
        match here {
            Some((n, d)) => {
                found.push(d);
                i += n;
            }
            None => i += 1,
        }
    }
    found.dedup();
    (found.len() == 1).then(|| found[0])
}

/// The day for one of several things in a sentence: the one that is spoken of in the same part of it.
pub fn spoken_of_with(text: &str, what: &str, today: i64) -> Option<i64> {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect()
    };
    let what = words(what);
    let parts = text.split([',', ';', '.', '\n']).flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" then "));
    let fits = |p: &str| words(p).iter().filter(|w| what.contains(w)).count();
    let best = parts.map(|p| (fits(p), p)).filter(|p| p.0 > 0).max_by_key(|p| p.0);
    best.and_then(|p| spoken_of(p.1, today)).or_else(|| spoken_of(text, today))
}

/// A day in full, for somebody who cannot look it up.
pub fn full(day: i64) -> String {
    let (y, m, d) = parts(day);
    format!("{}, {} {d}, {y}", DAYS[weekday(day)], MONTHS[m as usize - 1])
}

/// What to call a day, seen from today.
pub fn name(day: i64, today: i64) -> String {
    let (y, m, d) = parts(day);
    let long = format!("{}, {} {d}", DAYS[weekday(day)], MONTHS[m as usize - 1]);
    match day - today {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ if y != parts(today).0 => format!("{long}, {y}"),
        _ => long,
    }
}

/// Minutes into a day, by the 12-hour clock or the 24-hour one.
pub fn time(minutes: u32, half: bool) -> String {
    let (h, m) = (minutes / 60 % 24, minutes % 60);
    if half {
        format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h}:{m:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_dates() {
        for (y, m, d) in [(1970, 1, 1), (2027, 1, 1), (2024, 2, 29), (1999, 12, 31), (2100, 3, 1)] {
            assert_eq!(parts(cal::days(y, m, d)), (y, m, d));
        }
        assert_eq!(DAYS[weekday(cal::days(2027, 1, 1))], "Friday");
    }

    #[test]
    fn days_that_are_spoken_of() {
        let today = cal::days(2027, 1, 1);
        for (said, want) in [
            ("dentist appointment next Tuesday at 3 pm", Some((2027, 1, 5))),
            ("add lunch with Sara tomorrow at noon to my calendar", Some((2027, 1, 2))),
            ("am I free the day after tomorrow?", Some((2027, 1, 3))),
            ("the party is on March 14, at Ben's", Some((2027, 3, 14))),
            ("haircut in 3 days", Some((2027, 1, 4))),
            ("may I have a word", None),
            ("move it from Monday to Tuesday", None),
            ("call Ben", None),
            ("every week", None),
        ] {
            assert_eq!(spoken_of(said, today).map(parts), want, "{said}");
        }
    }

    #[test]
    fn days_for_several_things() {
        let today = cal::days(2027, 1, 1);
        let said = "add a haircut next Tuesday at 4 pm and lunch with Sara tomorrow at noon";
        for (what, want) in [("Haircut", Some((2027, 1, 5))), ("Lunch with Sara", Some((2027, 1, 2))), ("Meeting", None)] {
            assert_eq!(spoken_of_with(said, what, today).map(parts), want, "{what}");
        }
        assert_eq!(spoken_of_with("dentist tomorrow", "Appointment", today).map(parts), Some((2027, 1, 2)));
        assert_eq!(full(today), "Friday, January 1, 2027");
    }

    #[test]
    fn days_as_people_say_them() {
        let today = cal::days(2027, 1, 1);
        for (said, want) in [
            ("today", (2027, 1, 1)),
            ("Tomorrow", (2027, 1, 2)),
            ("the day after tomorrow", (2027, 1, 3)),
            ("Tuesday", (2027, 1, 5)),
            ("next tuesday", (2027, 1, 5)),
            ("on Friday", (2027, 1, 8)),
            ("in 3 days", (2027, 1, 4)),
            ("in two weeks", (2027, 1, 15)),
            ("a month from now", (2027, 2, 1)),
            ("next week", (2027, 1, 4)),
            ("this weekend", (2027, 1, 2)),
            ("2027-02-14", (2027, 2, 14)),
            ("2027-02-14T10:00", (2027, 2, 14)),
            ("February 14", (2027, 2, 14)),
            ("14 Feb", (2027, 2, 14)),
            ("Feb 14th, 2028", (2028, 2, 14)),
            ("Sunday, February 14", (2027, 2, 14)),
            ("december 31", (2027, 12, 31)),
            ("3/15/2027", (2027, 3, 15)),
            ("15/3/2027", (2027, 3, 15)),
            ("15.3.2027", (2027, 3, 15)),
            ("15.3.", (2027, 3, 15)),
        ] {
            assert_eq!(date(said, today).map(parts), Some(want), "{said}");
        }
        for no in ["", "someday", "2027-02-30", "32/1/2027", "in a while", "blue moon"] {
            assert_eq!(date(no, today), None, "{no}");
        }
    }

    #[test]
    fn days_and_times_have_names() {
        let today = cal::days(2027, 1, 1);
        assert_eq!(name(today, today), "Today");
        assert_eq!(name(today + 1, today), "Tomorrow");
        assert_eq!(name(today + 4, today), "Tuesday, January 5");
        assert_eq!(name(today + 400, today), "Saturday, February 5, 2028");
        assert_eq!(
            (time(0, true), time(13 * 60 + 5, true), time(13 * 60 + 5, false)),
            ("12:00 AM".into(), "1:05 PM".into(), "13:05".into())
        );
    }
}
