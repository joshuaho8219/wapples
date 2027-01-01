//! The calendar: what is on which day, what comes again and again, and when to remind somebody of it.

use super::alarms::Moment;
use super::when;
use super::{cal, when::weekday};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Weekdays,
    Weekly,
    TwoWeeks,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [(Repeat, &'static str); 7] = [
        (Repeat::Never, "Never"),
        (Repeat::Daily, "Every Day"),
        (Repeat::Weekdays, "Every Weekday"),
        (Repeat::Weekly, "Every Week"),
        (Repeat::TwoWeeks, "Every 2 Weeks"),
        (Repeat::Monthly, "Every Month"),
        (Repeat::Yearly, "Every Year"),
    ];
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Event {
    pub id: u64,
    pub title: String,
    /// The day it is on, or begins on: how many there have been since 1970.
    pub day: i64,
    /// Minutes into that day. Nothing for what takes all of it.
    pub start: Option<u32>,
    /// How many minutes it takes, or days if it takes whole ones.
    pub long: u32,
    pub days: u32,
    pub place: String,
    pub notes: String,
    /// Which of the calendars it is in.
    pub of: usize,
    pub repeat: Repeat,
    /// The last day on which it may come again.
    pub until: Option<i64>,
    /// Days on which it does not take place, although it would come again.
    pub not: Vec<i64>,
    /// How many minutes before it begins to remind somebody.
    pub alert: Option<u32>,
}

impl Default for Event {
    fn default() -> Self {
        Event {
            id: 0,
            title: String::new(),
            day: 0,
            start: None,
            long: 60,
            days: 1,
            place: String::new(),
            notes: String::new(),
            of: 0,
            repeat: Repeat::Never,
            until: None,
            not: vec![],
            alert: None,
        }
    }
}

const MINUTE: i64 = 60_000;
const DAY: i64 = 1440;

impl Event {
    /// Whether it begins on a day.
    pub fn begins(&self, day: i64) -> bool {
        if day < self.day || self.until.is_some_and(|u| day > u) || self.not.contains(&day) {
            return false;
        }
        let ((_, m, d), (y2, m2, d2)) = (when::parts(self.day), when::parts(day));
        // What is on the 31st is on the last day of a shorter month.
        let same = || d2 == d.min(cal::days_in_month(y2, m2));
        match self.repeat {
            Repeat::Never => day == self.day,
            Repeat::Daily => true,
            Repeat::Weekdays => weekday(day) < 5,
            Repeat::Weekly => (day - self.day) % 7 == 0,
            Repeat::TwoWeeks => (day - self.day) % 14 == 0,
            Repeat::Monthly => same(),
            Repeat::Yearly => m2 == m && same(),
        }
    }

    /// How many days after the one on which it begins it still goes on.
    fn over(&self) -> i64 {
        match self.start {
            Some(s) => ((s as i64 + self.long.max(1) as i64 - 1) / DAY).min(60),
            None => (self.days.max(1) as i64 - 1).min(60),
        }
    }

    /// When to remind somebody, in minutes since 1970 by the clock on the wall, if it begins on this day.
    fn alert_at(&self, day: i64) -> Option<i64> {
        // For a whole day that is counted from nine in the morning.
        self.alert.map(|a| day * DAY + self.start.unwrap_or(540) as i64 - a as i64)
    }
}

/// An event on one day. What goes on for several is on each of them.
#[derive(Clone, Debug, PartialEq)]
pub struct On<'a> {
    pub event: &'a Event,
    /// The day it has begun on.
    pub began: i64,
    /// From when to when on this day, in minutes. Nothing for all of it.
    pub from: Option<(u32, u32)>,
}

pub const KINDS: [(&str, u32); 4] = [("Home", 0x2f9bf5), ("Work", 0xf59a2f), ("Family", 0x34c05a), ("Other", 0xb46cf0)];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Agenda {
    pub events: Vec<Event>,
    /// Until when everybody has been reminded, in milliseconds since 1970.
    pub told: i64,
}

impl Agenda {
    /// Everything on a day: first what takes all of it, then the rest in order.
    pub fn on(&self, day: i64) -> Vec<On<'_>> {
        let mut out = vec![];
        for e in &self.events {
            for back in 0..=e.over() {
                let began = day - back;
                if !e.begins(began) {
                    continue;
                }
                let from = e.start.and_then(|s| {
                    let (a, b) = (s as i64 - back * DAY, s as i64 + e.long as i64 - back * DAY);
                    // All of this day lies within it.
                    (a > 0 || b < DAY || back == 0).then(|| (a.max(0) as u32, b.min(DAY) as u32))
                });
                out.push(On { event: e, began, from });
            }
        }
        out.sort_by(|a, b| {
            a.from.map(|f| f.0 + 1).unwrap_or(0).cmp(&b.from.map(|f| f.0 + 1).unwrap_or(0)).then_with(|| a.event.title.cmp(&b.event.title))
        });
        out
    }

    /// The next event from some day on that goes by these words, or only on that day.
    pub fn called(&self, words: &str, from: i64, only: bool) -> Option<On<'_>> {
        // Some say what kind of thing it is rather than which.
        const KINDS: [&str; 14] =
            ["appointment", "meeting", "event", "reminder", "entry", "date", "my", "the", "a", "an", "our", "with", "about", "to"];
        let split = |s: &str| -> Vec<String> {
            s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
        };
        let which: Vec<String> = split(words).into_iter().filter(|w| !KINDS.contains(&w.as_str())).collect();
        if which.is_empty() {
            // Without any of them, it can only be what there is on that day, if that is one thing.
            let mut all = self.on(from);
            return (only && all.len() == 1).then(|| all.remove(0));
        }
        let days = if only { 1 } else { 400 };
        (from..from + days).flat_map(|d| self.on(d)).find(|o| {
            let title = split(&o.event.title);
            which.iter().all(|w| title.contains(w))
        })
    }

    /// Put an event in, or the changed one in the place of what it was. Returns its number.
    pub fn put(&mut self, mut e: Event) -> u64 {
        if let Some(o) = self.events.iter_mut().find(|o| o.id == e.id && e.id != 0) {
            *o = e.clone();
            return e.id;
        }
        e.id = self.events.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.events.push(e);
        self.events.last().map_or(0, |e| e.id)
    }

    /// Take an event out, or only what there is of it on one day.
    pub fn remove(&mut self, id: u64, only: Option<i64>) {
        match only {
            Some(day) => self.events.iter_mut().filter(|e| e.id == id).for_each(|e| e.not.push(day)),
            None => self.events.retain(|e| e.id != id),
        }
    }

    /// Everything to remind somebody of after one moment and up to another, in minutes by the clock on the wall.
    fn alerts(&self, after: i64, to: i64) -> Vec<(i64, u64, i64)> {
        let mut out = vec![];
        for e in self.events.iter().filter(|e| e.alert.is_some()) {
            // It may be told of days ahead.
            let (first, last) = (after.div_euclid(DAY) - 1, to.div_euclid(DAY) + 31);
            for day in first.max(e.day)..=last {
                if e.repeat == Repeat::Never && day > e.day {
                    break;
                }
                let Some(t) = e.alert_at(day).filter(|t| *t > after && *t <= to) else { continue };
                if e.begins(day) {
                    out.push((t, e.id, day));
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// When somebody has to be reminded of something next, within the next days, as UTC.
    pub fn next_alert(&self, now: Moment) -> Option<i64> {
        let offset = now.local - now.utc;
        let at = now.local.div_euclid(MINUTE).max((self.told + offset).div_euclid(MINUTE)) - 1;
        self.alerts(at, at + 8 * DAY).first().map(|a| a.0 * MINUTE - offset)
    }

    /// What somebody has to be reminded of by now: the number of the event, and its day. What should have been long
    /// ago is passed over.
    pub fn take_due(&mut self, now: Moment) -> Vec<(u64, i64)> {
        let offset = now.local - now.utc;
        let to = now.local.div_euclid(MINUTE);
        let after = (self.told + offset).div_euclid(MINUTE).max(to - 30);
        self.told = now.utc;
        self.alerts(after, to).into_iter().map(|a| (a.1, a.2)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: i64 = 20_819; // January 1, 2027, a Friday

    fn event(title: &str, day: i64, start: Option<u32>) -> Event {
        Event { title: title.into(), day, start, ..Default::default() }
    }
    fn titles(a: &Agenda, day: i64) -> Vec<String> {
        a.on(day).iter().map(|o| o.event.title.clone()).collect()
    }

    #[test]
    fn the_day_is_right() {
        assert_eq!(when::parts(TODAY), (2027, 1, 1));
    }

    #[test]
    fn events_go_by_their_names() {
        let mut a = Agenda::default();
        a.put(event("Dentist appointment", TODAY + 4, Some(900)));
        a.put(event("Lunch with Sara", TODAY + 1, Some(720)));
        a.put(event("Lunch with Ben", TODAY + 2, Some(720)));
        a.put(event("Dentist", TODAY - 3, Some(900)));
        let of = |w: &str, from, only| a.called(w, from, only).map(|o| (o.event.title.clone(), o.began - TODAY));
        let is = |t: &str, d| Some((t.to_string(), d));
        assert_eq!(of("dentist appointment", TODAY, false), is("Dentist appointment", 4));
        assert_eq!(of("the dentist", TODAY, false), is("Dentist appointment", 4));
        assert_eq!(of("lunch", TODAY, false), is("Lunch with Sara", 1));
        assert_eq!(of("lunch with Ben", TODAY, false), is("Lunch with Ben", 2));
        assert_eq!(of("meeting", TODAY + 2, true), is("Lunch with Ben", 2));
        assert_eq!(of("my appointment", TODAY, false), None);
        assert_eq!(of("yoga", TODAY, false), None);
    }

    #[test]
    fn a_day_in_order() {
        let mut a = Agenda::default();
        let id = a.put(event("Lunch", TODAY, Some(750)));
        a.put(event("Dentist", TODAY, Some(540)));
        a.put(event("Holiday", TODAY, None));
        a.put(Event { days: 3, ..event("Trip", TODAY - 1, None) });
        a.put(event("Later", TODAY + 1, Some(60)));
        assert_eq!(titles(&a, TODAY), ["Holiday", "Trip", "Dentist", "Lunch"]);
        assert_eq!(titles(&a, TODAY + 1), ["Trip", "Later"]);
        a.put(Event { id, title: "Late lunch".into(), day: TODAY, start: Some(840), ..Default::default() });
        assert_eq!(titles(&a, TODAY).last().unwrap(), "Late lunch");
        assert_eq!(a.events.len(), 5);
        a.remove(id, None);
        assert_eq!(titles(&a, TODAY), ["Holiday", "Trip", "Dentist"]);
    }

    #[test]
    fn what_goes_on_past_midnight() {
        let mut a = Agenda::default();
        a.put(Event { long: 180, ..event("Party", TODAY, Some(23 * 60)) });
        assert_eq!(a.on(TODAY)[0].from, Some((23 * 60, 1440)));
        assert_eq!(a.on(TODAY + 1)[0].from, Some((0, 120)));
        assert!(a.on(TODAY + 2).is_empty());
    }

    #[test]
    fn what_comes_again() {
        let on = |r: Repeat, day: i64| Event { repeat: r, ..event("x", TODAY, None) }.begins(day);
        assert!(on(Repeat::Daily, TODAY + 100) && !on(Repeat::Daily, TODAY - 1));
        assert!(!on(Repeat::Weekdays, TODAY + 1) && on(Repeat::Weekdays, TODAY + 3));
        assert!(on(Repeat::Weekly, TODAY + 14) && !on(Repeat::Weekly, TODAY + 13));
        assert!(!on(Repeat::TwoWeeks, TODAY + 7) && on(Repeat::TwoWeeks, TODAY + 14));
        assert!(on(Repeat::Monthly, cal::days(2027, 3, 1)) && !on(Repeat::Monthly, cal::days(2027, 3, 2)));
        assert!(on(Repeat::Yearly, cal::days(2030, 1, 1)) && !on(Repeat::Yearly, cal::days(2030, 2, 1)));
        let last = Event { repeat: Repeat::Monthly, ..event("rent", cal::days(2027, 1, 31), None) };
        assert!(last.begins(cal::days(2027, 2, 28)) && !last.begins(cal::days(2027, 3, 30)) && last.begins(cal::days(2027, 3, 31)));
        let mut a = Agenda::default();
        let id = a.put(Event { repeat: Repeat::Daily, until: Some(TODAY + 3), ..event("x", TODAY, None) });
        a.remove(id, Some(TODAY + 1));
        let days: Vec<i64> = (0..6).filter(|d| !a.on(TODAY + d).is_empty()).collect();
        assert_eq!(days, [0, 2, 3]);
    }

    #[test]
    fn reminders_come_once_and_in_time() {
        // Two hours ahead of UTC.
        let at = |day: i64, minutes: i64| {
            let local = (day * DAY + minutes) * MINUTE;
            Moment { utc: local - 120 * MINUTE, local }
        };
        let mut a = Agenda { told: at(TODAY, 480).utc, ..Default::default() };
        a.put(Event { alert: Some(15), ..event("Call", TODAY, Some(600)) });
        a.put(Event { alert: Some(0), repeat: Repeat::Daily, ..event("Water the plants", TODAY, None) });
        a.put(Event { alert: Some(1440), ..event("Birthday", TODAY + 2, None) });
        assert_eq!(a.next_alert(at(TODAY, 480)), Some(at(TODAY, 540).utc));
        assert!(a.take_due(at(TODAY, 539)).is_empty());
        assert_eq!(a.take_due(at(TODAY, 540)), [(2, TODAY)]);
        assert!(a.take_due(at(TODAY, 541)).is_empty(), "only once");
        assert_eq!(a.next_alert(at(TODAY, 541)), Some(at(TODAY, 585).utc));
        assert_eq!(a.take_due(at(TODAY, 590)), [(1, TODAY)], "a little late");
        assert_eq!(a.take_due(at(TODAY + 1, 540)), [(2, TODAY + 1), (3, TODAY + 2)], "a day before");
        assert!(a.take_due(at(TODAY + 9, 1000)).is_empty(), "the computer was off all week");
    }
}
