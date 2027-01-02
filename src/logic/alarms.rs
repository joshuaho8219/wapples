//! Alarms, timers and the stopwatch: when they are due, kept apart from any clock so that it can be
//! tested.

use serde::{Deserialize, Serialize};

/// Milliseconds since 1970, and the same for what the clock on the wall says here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub utc: i64,
    pub local: i64,
}

const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;

impl Moment {
    /// Days since 1970, and milliseconds into the day, here.
    fn day(&self) -> (i64, i64) {
        (self.local.div_euclid(DAY), self.local.rem_euclid(DAY))
    }
}

/// 0 is Monday. The first of January 1970 was a Thursday.
fn weekday(day: i64) -> u32 {
    (day + 3).rem_euclid(7) as u32
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Alarm {
    pub id: u64,
    pub hour: u32,
    pub minute: u32,
    pub label: String,
    /// A bit for each day, beginning with Monday. None at all is once.
    pub days: u32,
    pub on: bool,
    /// Rings again at this moment.
    pub snoozed: Option<i64>,
    /// When it was set or rang last. Whatever lies before that does not count any more.
    pub since: i64,
}

impl Default for Alarm {
    fn default() -> Self {
        Alarm { id: 0, hour: 7, minute: 0, label: "Alarm".into(), days: 0, on: true, snoozed: None, since: 0 }
    }
}

impl Alarm {
    /// The next time it rings after `since`, as UTC.
    pub fn next(&self, now: Moment) -> Option<i64> {
        if !self.on {
            return None;
        }
        let offset = now.local - now.utc;
        let at = (self.hour * 60 + self.minute) as i64 * MINUTE;
        let first = Moment { utc: self.since, local: self.since + offset }.day().0;
        let ring = (0..9).map(|d| first + d).find_map(|d| {
            let t = d * DAY + at - offset;
            (t > self.since && (self.days == 0 || self.days & 1 << weekday(d) != 0)).then_some(t)
        });
        match (self.snoozed, ring) {
            (Some(s), Some(r)) => Some(s.min(r)),
            (s, r) => s.or(r),
        }
    }

    /// It has rung, and only does so again if it is for certain days.
    pub fn rang(&mut self, now: Moment) {
        (self.snoozed, self.since) = (None, now.utc);
        self.on &= self.days != 0;
    }

    pub fn snooze(&mut self, now: Moment, minutes: i64) {
        self.snoozed = Some(now.utc + minutes * MINUTE);
        self.on = true;
    }

    /// "Every day", "Weekdays", "Mon Wed" and so on.
    pub fn repeats(&self) -> String {
        const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        match self.days & 0x7f {
            0 => String::new(),
            0x7f => "Every day".into(),
            0x1f => "Weekdays".into(),
            0x60 => "Weekends".into(),
            d => NAMES.iter().enumerate().filter(|n| d & 1 << n.0 != 0).map(|n| *n.1).collect::<Vec<_>>().join(" "),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Timer {
    pub id: u64,
    pub label: String,
    /// Milliseconds, as set.
    pub length: i64,
    /// When it ends, while it runs.
    pub ends: Option<i64>,
    /// What is left, while it does not.
    pub left: i64,
}

impl Timer {
    pub fn left(&self, now: Moment) -> i64 {
        self.ends.map_or(self.left, |e| (e - now.utc).max(0))
    }
    pub fn pause(&mut self, now: Moment) {
        self.left = self.left(now);
        self.ends = None;
    }
    pub fn go(&mut self, now: Moment) {
        self.ends = Some(now.utc + self.left);
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Stopwatch {
    /// When it was started last, while it runs, and what it had by then.
    pub began: Option<i64>,
    pub before: i64,
    /// What it showed at the end of each lap.
    pub laps: Vec<i64>,
}

impl Stopwatch {
    pub fn shows(&self, now: Moment) -> i64 {
        self.before + self.began.map_or(0, |b| (now.utc - b).max(0))
    }
    pub fn toggle(&mut self, now: Moment) {
        self.before = self.shows(now);
        self.began = if self.began.is_some() { None } else { Some(now.utc) };
    }
    /// How long each lap took, with the one that is going on now at the end.
    pub fn each(&self, now: Moment) -> Vec<i64> {
        let mut last = 0;
        let ends = self.laps.iter().copied().chain([self.shows(now)]);
        ends.map(|e| e - std::mem::replace(&mut last, e)).collect()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Store {
    pub alarms: Vec<Alarm>,
    pub timers: Vec<Timer>,
    pub watch: Stopwatch,
    /// Names of cities in the list below.
    pub cities: Vec<String>,
}

impl Default for Store {
    fn default() -> Self {
        let cities = ["London", "New York", "Tokyo"].map(str::to_string).to_vec();
        Store { alarms: vec![], timers: vec![], watch: Stopwatch::default(), cities }
    }
}

/// Something that rings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Alarm(u64),
    Timer(u64),
}

impl Store {
    /// What rings next, and when.
    pub fn next(&self, now: Moment) -> Option<(i64, Due)> {
        let a = self.alarms.iter().filter_map(|a| Some((a.next(now)?, Due::Alarm(a.id))));
        let t = self.timers.iter().filter_map(|t| Some((t.ends?, Due::Timer(t.id))));
        a.chain(t).min_by_key(|d| d.0)
    }

    /// Take out everything that should ring by now. What should have long ago, such as while the PC
    /// slept, is passed over, but a timer is always told of.
    pub fn take_due(&mut self, now: Moment) -> Vec<Due> {
        let mut out = vec![];
        for a in &mut self.alarms {
            if let Some(t) = a.next(now).filter(|t| *t <= now.utc) {
                a.rang(now);
                if now.utc - t < 10 * MINUTE {
                    out.push(Due::Alarm(a.id));
                }
            }
        }
        for t in &mut self.timers {
            if t.ends.is_some_and(|e| e <= now.utc) {
                (t.ends, t.left) = (None, 0);
                out.push(Due::Timer(t.id));
            }
        }
        out
    }
}

/// Read a time of day the way people write one: 7, 730, 7:30, 7.30 pm, 19:30.
pub fn parse_time(s: &str) -> Option<(u32, u32)> {
    let low = s.trim().to_lowercase();
    let pm = low.contains('p');
    let am = low.contains('a');
    let parts: Vec<&str> = low.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).collect();
    let (h, m): (u32, u32) = match parts[..] {
        [h, m, ..] => (h.parse().ok()?, m.parse().ok()?),
        [one] if one.len() > 2 && one.len() < 5 => {
            let (h, m) = one.split_at(one.len() - 2);
            (h.parse().ok()?, m.parse().ok()?)
        }
        [one] => (one.parse().ok()?, 0),
        _ => return None,
    };
    let h = match h {
        12 if am => 0,
        h if pm && h < 12 => h + 12,
        h => h,
    };
    (h < 24 && m < 60).then_some((h, m))
}

/// "1:02:03", or "02:03" without hours.
pub fn digits(ms: i64, hours: bool) -> String {
    let s = ms.max(0) / 1000;
    if hours || s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Cities, where they are, and the zone Windows has for them.
pub const CITIES: &[(&str, &str, &str)] = &[
    ("Abu Dhabi", "United Arab Emirates", "Arabian Standard Time"),
    ("Accra", "Ghana", "Greenwich Standard Time"),
    ("Addis Ababa", "Ethiopia", "E. Africa Standard Time"),
    ("Adelaide", "Australia", "Cen. Australia Standard Time"),
    ("Algiers", "Algeria", "W. Central Africa Standard Time"),
    ("Amman", "Jordan", "Jordan Standard Time"),
    ("Amsterdam", "Netherlands", "W. Europe Standard Time"),
    ("Anchorage", "United States", "Alaskan Standard Time"),
    ("Ankara", "Turkey", "Turkey Standard Time"),
    ("Athens", "Greece", "GTB Standard Time"),
    ("Atlanta", "United States", "Eastern Standard Time"),
    ("Auckland", "New Zealand", "New Zealand Standard Time"),
    ("Baghdad", "Iraq", "Arabic Standard Time"),
    ("Baku", "Azerbaijan", "Azerbaijan Standard Time"),
    ("Bangkok", "Thailand", "SE Asia Standard Time"),
    ("Barcelona", "Spain", "Romance Standard Time"),
    ("Beijing", "China", "China Standard Time"),
    ("Beirut", "Lebanon", "Middle East Standard Time"),
    ("Belgrade", "Serbia", "Central Europe Standard Time"),
    ("Bengaluru", "India", "India Standard Time"),
    ("Berlin", "Germany", "W. Europe Standard Time"),
    ("Bogotá", "Colombia", "SA Pacific Standard Time"),
    ("Boston", "United States", "Eastern Standard Time"),
    ("Brisbane", "Australia", "E. Australia Standard Time"),
    ("Brussels", "Belgium", "Romance Standard Time"),
    ("Bucharest", "Romania", "GTB Standard Time"),
    ("Budapest", "Hungary", "Central Europe Standard Time"),
    ("Buenos Aires", "Argentina", "Argentina Standard Time"),
    ("Cairo", "Egypt", "Egypt Standard Time"),
    ("Cape Town", "South Africa", "South Africa Standard Time"),
    ("Caracas", "Venezuela", "Venezuela Standard Time"),
    ("Casablanca", "Morocco", "Morocco Standard Time"),
    ("Chicago", "United States", "Central Standard Time"),
    ("Colombo", "Sri Lanka", "Sri Lanka Standard Time"),
    ("Copenhagen", "Denmark", "Romance Standard Time"),
    ("Dakar", "Senegal", "Greenwich Standard Time"),
    ("Dallas", "United States", "Central Standard Time"),
    ("Delhi", "India", "India Standard Time"),
    ("Denver", "United States", "Mountain Standard Time"),
    ("Dhaka", "Bangladesh", "Bangladesh Standard Time"),
    ("Doha", "Qatar", "Arab Standard Time"),
    ("Dubai", "United Arab Emirates", "Arabian Standard Time"),
    ("Dublin", "Ireland", "GMT Standard Time"),
    ("Edinburgh", "United Kingdom", "GMT Standard Time"),
    ("Frankfurt", "Germany", "W. Europe Standard Time"),
    ("Geneva", "Switzerland", "W. Europe Standard Time"),
    ("Halifax", "Canada", "Atlantic Standard Time"),
    ("Hamburg", "Germany", "W. Europe Standard Time"),
    ("Hanoi", "Vietnam", "SE Asia Standard Time"),
    ("Havana", "Cuba", "Cuba Standard Time"),
    ("Helsinki", "Finland", "FLE Standard Time"),
    ("Ho Chi Minh City", "Vietnam", "SE Asia Standard Time"),
    ("Hong Kong", "China", "China Standard Time"),
    ("Honolulu", "United States", "Hawaiian Standard Time"),
    ("Houston", "United States", "Central Standard Time"),
    ("Islamabad", "Pakistan", "Pakistan Standard Time"),
    ("Istanbul", "Turkey", "Turkey Standard Time"),
    ("Jakarta", "Indonesia", "SE Asia Standard Time"),
    ("Jerusalem", "Israel", "Israel Standard Time"),
    ("Johannesburg", "South Africa", "South Africa Standard Time"),
    ("Kabul", "Afghanistan", "Afghanistan Standard Time"),
    ("Karachi", "Pakistan", "Pakistan Standard Time"),
    ("Kathmandu", "Nepal", "Nepal Standard Time"),
    ("Kinshasa", "DR Congo", "W. Central Africa Standard Time"),
    ("Kolkata", "India", "India Standard Time"),
    ("Kuala Lumpur", "Malaysia", "Singapore Standard Time"),
    ("Kuwait City", "Kuwait", "Arab Standard Time"),
    ("Kyiv", "Ukraine", "FLE Standard Time"),
    ("La Paz", "Bolivia", "SA Western Standard Time"),
    ("Lagos", "Nigeria", "W. Central Africa Standard Time"),
    ("Las Vegas", "United States", "Pacific Standard Time"),
    ("Lima", "Peru", "SA Pacific Standard Time"),
    ("Lisbon", "Portugal", "GMT Standard Time"),
    ("London", "United Kingdom", "GMT Standard Time"),
    ("Los Angeles", "United States", "Pacific Standard Time"),
    ("Luxembourg", "Luxembourg", "W. Europe Standard Time"),
    ("Madrid", "Spain", "Romance Standard Time"),
    ("Manila", "Philippines", "Singapore Standard Time"),
    ("Melbourne", "Australia", "AUS Eastern Standard Time"),
    ("Mexico City", "Mexico", "Central Standard Time (Mexico)"),
    ("Miami", "United States", "Eastern Standard Time"),
    ("Milan", "Italy", "W. Europe Standard Time"),
    ("Montevideo", "Uruguay", "Montevideo Standard Time"),
    ("Montreal", "Canada", "Eastern Standard Time"),
    ("Moscow", "Russia", "Russian Standard Time"),
    ("Mumbai", "India", "India Standard Time"),
    ("Munich", "Germany", "W. Europe Standard Time"),
    ("Nairobi", "Kenya", "E. Africa Standard Time"),
    ("New York", "United States", "Eastern Standard Time"),
    ("Osaka", "Japan", "Tokyo Standard Time"),
    ("Oslo", "Norway", "W. Europe Standard Time"),
    ("Ottawa", "Canada", "Eastern Standard Time"),
    ("Panama City", "Panama", "SA Pacific Standard Time"),
    ("Paris", "France", "Romance Standard Time"),
    ("Perth", "Australia", "W. Australia Standard Time"),
    ("Philadelphia", "United States", "Eastern Standard Time"),
    ("Phoenix", "United States", "US Mountain Standard Time"),
    ("Prague", "Czechia", "Central Europe Standard Time"),
    ("Reykjavík", "Iceland", "Greenwich Standard Time"),
    ("Riga", "Latvia", "FLE Standard Time"),
    ("Rio de Janeiro", "Brazil", "E. South America Standard Time"),
    ("Riyadh", "Saudi Arabia", "Arab Standard Time"),
    ("Rome", "Italy", "W. Europe Standard Time"),
    ("San Francisco", "United States", "Pacific Standard Time"),
    ("San José", "Costa Rica", "Central America Standard Time"),
    ("Santiago", "Chile", "Pacific SA Standard Time"),
    ("São Paulo", "Brazil", "E. South America Standard Time"),
    ("Seattle", "United States", "Pacific Standard Time"),
    ("Seoul", "South Korea", "Korea Standard Time"),
    ("Shanghai", "China", "China Standard Time"),
    ("Singapore", "Singapore", "Singapore Standard Time"),
    ("Sofia", "Bulgaria", "FLE Standard Time"),
    ("St. John’s", "Canada", "Newfoundland Standard Time"),
    ("Stockholm", "Sweden", "W. Europe Standard Time"),
    ("Sydney", "Australia", "AUS Eastern Standard Time"),
    ("Taipei", "Taiwan", "Taipei Standard Time"),
    ("Tallinn", "Estonia", "FLE Standard Time"),
    ("Tashkent", "Uzbekistan", "West Asia Standard Time"),
    ("Tehran", "Iran", "Iran Standard Time"),
    ("Tokyo", "Japan", "Tokyo Standard Time"),
    ("Toronto", "Canada", "Eastern Standard Time"),
    ("Tunis", "Tunisia", "W. Central Africa Standard Time"),
    ("Ulaanbaatar", "Mongolia", "Ulaanbaatar Standard Time"),
    ("Vancouver", "Canada", "Pacific Standard Time"),
    ("Vienna", "Austria", "W. Europe Standard Time"),
    ("Vilnius", "Lithuania", "FLE Standard Time"),
    ("Warsaw", "Poland", "Central European Standard Time"),
    ("Washington, D.C.", "United States", "Eastern Standard Time"),
    ("Wellington", "New Zealand", "New Zealand Standard Time"),
    ("Yangon", "Myanmar", "Myanmar Standard Time"),
    ("Yerevan", "Armenia", "Caucasus Standard Time"),
    ("Zagreb", "Croatia", "Central European Standard Time"),
    ("Zurich", "Switzerland", "W. Europe Standard Time"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A moment on a Friday, the first of January 2027, two hours east of Greenwich.
    fn at(h: i64, m: i64) -> Moment {
        let local = 20819 * DAY + (h * 60 + m) * MINUTE;
        Moment { utc: local - 120 * MINUTE, local }
    }

    #[test]
    fn days_of_the_week() {
        assert_eq!(weekday(0), 3, "1970 began on a Thursday");
        assert_eq!(weekday(at(0, 0).day().0), 4);
    }

    #[test]
    fn alarms_ring_when_they_should() {
        let mut a = Alarm { hour: 7, minute: 30, since: at(6, 0).utc, ..Default::default() };
        assert_eq!(a.next(at(6, 0)), Some(at(7, 30).utc));
        a.since = at(8, 0).utc;
        assert_eq!(a.next(at(8, 0)), Some(at(7, 30).utc + DAY), "tomorrow, if it is too late for today");
        // Only on Mondays.
        a.days = 1;
        assert_eq!(a.next(at(8, 0)), Some(at(7, 30).utc + 3 * DAY));
        a.on = false;
        assert_eq!(a.next(at(8, 0)), None);
    }

    #[test]
    fn what_rings_once_is_off_afterwards() {
        let mut s = Store::default();
        s.alarms.push(Alarm { id: 1, hour: 7, minute: 30, since: at(6, 0).utc, ..Default::default() });
        s.alarms.push(Alarm { id: 2, hour: 7, minute: 30, days: 0x7f, since: at(6, 0).utc, ..Default::default() });
        assert!(s.take_due(at(7, 29)).is_empty());
        assert_eq!(s.take_due(at(7, 30)), [Due::Alarm(1), Due::Alarm(2)]);
        assert!(s.take_due(at(7, 30)).is_empty(), "once only");
        assert!(!s.alarms[0].on && s.alarms[1].on);
        assert_eq!(s.next(at(7, 31)), Some((at(7, 30).utc + DAY, Due::Alarm(2))));
    }

    #[test]
    fn snoozing() {
        let mut s = Store::default();
        s.alarms.push(Alarm { id: 1, hour: 7, minute: 30, since: at(6, 0).utc, ..Default::default() });
        s.take_due(at(7, 30));
        s.alarms[0].snooze(at(7, 31), 9);
        assert_eq!(s.next(at(7, 32)), Some((at(7, 40).utc, Due::Alarm(1))));
        assert_eq!(s.take_due(at(7, 40)), [Due::Alarm(1)]);
        assert_eq!(s.next(at(7, 41)), None, "and then it is over");
    }

    #[test]
    fn what_was_slept_through_does_not_ring_hours_later() {
        let mut s = Store::default();
        s.alarms.push(Alarm { id: 1, hour: 7, minute: 30, days: 0x7f, since: at(6, 0).utc, ..Default::default() });
        s.timers.push(Timer { id: 5, length: 1000, ends: Some(at(7, 0).utc), ..Default::default() });
        assert_eq!(s.take_due(at(11, 0)), [Due::Timer(5)]);
        assert_eq!(s.next(at(11, 0)).unwrap().0, at(7, 30).utc + DAY);
    }

    #[test]
    fn timers_and_the_stopwatch_can_rest() {
        let mut t = Timer { length: 60_000, left: 60_000, ..Default::default() };
        t.go(at(9, 0));
        let later = Moment { utc: at(9, 0).utc + 20_000, ..at(9, 0) };
        assert_eq!(t.left(later), 40_000);
        t.pause(later);
        assert_eq!(t.left(at(15, 0)), 40_000);

        let mut w = Stopwatch::default();
        w.toggle(at(9, 0));
        w.laps.push(w.shows(at(9, 1)));
        assert_eq!(w.each(at(9, 3)), [60_000, 120_000]);
        w.toggle(at(9, 3));
        assert_eq!(w.shows(at(20, 0)), 180_000);
    }

    #[test]
    fn times_as_people_write_them() {
        let all = [
            ("7", 7, 0),
            ("730", 7, 30),
            ("7:30", 7, 30),
            ("7.30 pm", 19, 30),
            ("19:30", 19, 30),
            ("12 am", 0, 0),
            ("12:15 PM", 12, 15),
            ("0715", 7, 15),
        ];
        for (s, h, m) in all {
            assert_eq!(parse_time(s), Some((h, m)), "{s}");
        }
        for s in ["", "25:00", "7:77", "soon", "123456"] {
            assert_eq!(parse_time(s), None, "{s}");
        }
    }

    #[test]
    fn digits_and_days_in_words() {
        assert_eq!(digits(61_500, false), "01:01");
        assert_eq!(digits(3_723_000, false), "1:02:03");
        assert_eq!(Alarm { days: 0x1f, ..Default::default() }.repeats(), "Weekdays");
        assert_eq!(Alarm { days: 0b101, ..Default::default() }.repeats(), "Mon Wed");
    }

    #[test]
    fn cities_are_in_order_and_once_only() {
        let plain = |s: &str| s.to_lowercase().replace('ã', "a").replace('á', "a").replace('í', "i").replace('é', "e");
        assert!(
            CITIES.windows(2).all(|w| plain(w[0].0) < plain(w[1].0)),
            "{:?}",
            CITIES.windows(2).find(|w| plain(w[0].0) >= plain(w[1].0))
        );
        for c in Store::default().cities {
            assert!(CITIES.iter().any(|q| q.0 == c));
        }
    }
}
