//! Dates and times formatted the way the user's region settings ask for.

use super::win::from_wide;
use windows::core::*;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn local() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

pub fn date(st: &SYSTEMTIME, pattern: &str) -> String {
    let mut b = [0u16; 96];
    unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(st), &HSTRING::from(pattern), Some(&mut b), PCWSTR::null()) };
    from_wide(&b)
}

/// The date in words, such as "Friday, January 1, 2027".
pub fn long_date(st: &SYSTEMTIME) -> String {
    let mut b = [0u16; 128];
    unsafe { GetDateFormatEx(PCWSTR::null(), DATE_LONGDATE, Some(st), PCWSTR::null(), Some(&mut b), PCWSTR::null()) };
    from_wide(&b)
}

/// The date in figures, the way the user has it everywhere else.
pub fn short_date(st: &SYSTEMTIME) -> String {
    let mut b = [0u16; 96];
    unsafe { GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(st), PCWSTR::null(), Some(&mut b), PCWSTR::null()) };
    from_wide(&b)
}

pub fn time(st: &SYSTEMTIME, seconds: bool) -> String {
    let mut b = [0u16; 64];
    unsafe {
        GetTimeFormatEx(PCWSTR::null(), if seconds { TIME_FORMAT_FLAGS(0) } else { TIME_NOSECONDS }, Some(st), PCWSTR::null(), Some(&mut b))
    };
    from_wide(&b)
}

fn info(kind: u32) -> String {
    let mut b = [0u16; 80];
    unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut b)) };
    from_wide(&b)
}

/// The day a week starts on, 0 = Sunday.
pub fn first_weekday() -> u32 {
    // Windows counts from Monday = 0.
    info(LOCALE_IFIRSTDAYOFWEEK).parse::<u32>().map_or(0, |d| (d + 1) % 7)
}

/// Two-letter weekday headings, starting from Sunday.
pub fn weekday_initials() -> [String; 7] {
    std::array::from_fn(|i| {
        // LOCALE_SSHORTESTDAYNAME1 is Monday.
        info(LOCALE_SSHORTESTDAYNAME1 + ((i as u32 + 6) % 7))
    })
}

/// Seconds until the displayed time changes.
pub fn until_next(st: &SYSTEMTIME, seconds: bool) -> f64 {
    let ms = st.wMilliseconds as f64 / 1000.0;
    if seconds {
        1.0 - ms + 0.005
    } else {
        60.0 - st.wSecond as f64 - ms + 0.02
    }
}

/// Short name of the keyboard layout the active window is using, when there is a choice of layouts.
pub fn keyboard_layout() -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let lang = GetKeyboardLayout(tid).0 as usize as u32 & 0xffff;
        let mut name = [0u16; 85];
        if LCIDToLocaleName(lang, Some(&mut name), 0) == 0 {
            return None;
        }
        let mut b = [0u16; 16];
        GetLocaleInfoEx(PCWSTR(name.as_ptr()), LOCALE_SISO639LANGNAME, Some(&mut b));
        Some(from_wide(&b).to_uppercase()).filter(|s| !s.is_empty())
    }
}
