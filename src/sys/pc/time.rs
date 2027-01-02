//! Clock, calendar and region.

use crate::sys::win::from_wide;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Security::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    /// What Windows calls it, the same in every language.
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    pub zones: Vec<Zone>,
    pub zone: usize,
    pub day: bool,
    /// Kept right by asking a server.
    pub synced: bool,
    pub server: String,
}

pub fn zone_key() -> String {
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    unsafe { GetDynamicTimeZoneInformation(&mut z) };
    from_wide(&z.TimeZoneKeyName)
}

fn all() -> Vec<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut out = vec![];
    unsafe {
        for i in 0.. {
            let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if EnumDynamicTimeZoneInformation(i, &mut z) != 0 {
                break;
            }
            out.push(z);
        }
    }
    out.sort_by_key(|z| (-z.Bias, from_wide(&z.StandardName)));
    out
}

pub fn clock() -> Clock {
    use crate::sys::reg::{self, Root};
    let zones: Vec<Zone> = all()
        .iter()
        .map(|z| {
            let key = from_wide(&z.TimeZoneKeyName);
            // With the cities in it, which is how people find theirs.
            let name =
                reg::read_string(Root::Machine, &format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{key}"), "Display");
            Zone { name: name.unwrap_or_else(|| from_wide(&z.StandardName)), key }
        })
        .collect();
    let now = zone_key();
    let time = r"SYSTEM\CurrentControlSet\Services\W32Time\Parameters";
    Clock {
        zone: zones.iter().position(|z| z.key == now).unwrap_or(0),
        zones,
        day: day_clock(),
        synced: reg::read_string(Root::Machine, time, "Type").is_none_or(|t| t != "NoSync"),
        server: reg::read_string(Root::Machine, time, "NtpServer").unwrap_or_default().split(',').next().unwrap_or("").to_string(),
    }
}

pub fn set_zone(key: &str) -> bool {
    let Some(z) = all().into_iter().find(|z| from_wide(&z.TimeZoneKeyName) == key) else { return false };
    unsafe {
        // Everyone may change it, but has to say that they mean to.
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok).is_ok() {
            let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            if LookupPrivilegeValueW(None, SE_TIME_ZONE_NAME, &mut tp.Privileges[0].Luid).is_ok() {
                tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                let _ = AdjustTokenPrivileges(tok, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(tok);
        }
        let ok = SetDynamicTimeZoneInformation(&z).is_ok();
        super::tell("intl");
        ok
    }
}

fn locale(what: u32) -> String {
    let mut b = [0u16; 200];
    unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut b)) };
    from_wide(&b)
}

/// The language of Windows' dates and numbers, "fr" for example.
pub fn language() -> String {
    locale(LOCALE_SISO639LANGNAME)
}

/// Whether the clock goes up to 24 rather than twice to 12.
pub fn day_clock() -> bool {
    locale(LOCALE_STIMEFORMAT).contains('H')
}

/// The same way of writing the time, with the other clock.
fn turned(format: &str, day: bool) -> String {
    if day {
        let s = format.replace("tt", "").replace('t', "");
        let s = if s.contains('H') { s } else { s.replace("hh", "h").replace('h', "HH") };
        s.trim().to_string()
    } else {
        let s = format.replace("HH", "h").replace('H', "h");
        if s.contains('t') {
            s
        } else {
            format!("{s} tt")
        }
    }
}

pub fn set_day_clock(day: bool) {
    for (what, name) in [(LOCALE_STIMEFORMAT, "sTimeFormat"), (LOCALE_SSHORTTIME, "sShortTime")] {
        let to = turned(&locale(what), day);
        unsafe {
            let _ = SetLocaleInfoW(GetUserDefaultLCID(), what, &HSTRING::from(to.as_str()));
        }
        // That sees to it for programs that run already. This is where new ones look.
        crate::sys::reg::write_string(r"Control Panel\International", name, &to);
    }
    super::tell("intl");
}

#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub language: String,
    pub languages: Vec<String>,
    pub region: String,
    /// Today and now, and a number, written the way they are here.
    pub date: String,
    pub time: String,
    pub number: String,
    pub first_day: String,
    pub metric: bool,
}

/// "English (United States)" for "en-US".
pub fn language_name(tag: &str) -> String {
    let mut b = [0u16; 200];
    unsafe { GetLocaleInfoEx(&HSTRING::from(tag), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut b)) };
    let s = from_wide(&b);
    if s.is_empty() {
        tag.into()
    } else {
        s
    }
}

pub fn region() -> Region {
    use crate::sys::{clock, reg};
    let t = clock::local();
    let langs = reg::read_strings(reg::Root::User, r"Control Panel\International\User Profile", "Languages").unwrap_or_default();
    let day = locale(LOCALE_IFIRSTDAYOFWEEK).parse::<u32>().unwrap_or(6).min(6);
    let show = langs.first().cloned().unwrap_or_else(|| locale(LOCALE_SNAME));
    Region {
        language: language_name(&show),
        languages: langs.iter().map(|l| language_name(l)).collect(),
        region: locale(LOCALE_SLOCALIZEDCOUNTRYNAME),
        date: clock::long_date(&t),
        time: clock::time(&t, true),
        number: format!("1{}234{}56", locale(LOCALE_STHOUSAND), locale(LOCALE_SDECIMAL)),
        first_day: locale(LOCALE_SDAYNAME1 + day),
        metric: locale(LOCALE_IMEASURE) == "0",
    }
}

pub fn set_first_day(n: u32) {
    // Counted from Monday.
    unsafe {
        let _ = SetLocaleInfoW(GetUserDefaultLCID(), LOCALE_IFIRSTDAYOFWEEK, &HSTRING::from(n.to_string()));
    }
    crate::sys::reg::write_string(r"Control Panel\International", "iFirstDayOfWeek", &n.to_string());
    super::tell("intl");
}

pub fn set_metric(on: bool) {
    let v = if on { "0" } else { "1" };
    unsafe {
        let _ = SetLocaleInfoW(GetUserDefaultLCID(), LOCALE_IMEASURE, &HSTRING::from(v));
    }
    crate::sys::reg::write_string(r"Control Panel\International", "iMeasure", v);
    super::tell("intl");
}

pub fn days() -> Vec<String> {
    (0..7).map(|i| locale(LOCALE_SDAYNAME1 + i)).collect()
}

pub fn first_day() -> usize {
    locale(LOCALE_IFIRSTDAYOFWEEK).parse().unwrap_or(6).min(6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_turn_from_one_kind_to_the_other() {
        assert_eq!(turned("h:mm:ss tt", true), "HH:mm:ss");
        assert_eq!(turned("h:mm tt", true), "HH:mm");
        assert_eq!(turned("hh:mm tt", true), "HH:mm");
        assert_eq!(turned("HH:mm:ss", true), "HH:mm:ss");
        assert_eq!(turned("HH:mm:ss", false), "h:mm:ss tt");
        assert_eq!(turned("H:mm", false), "h:mm tt");
        assert_eq!(turned("h:mm tt", false), "h:mm tt");
    }
}
