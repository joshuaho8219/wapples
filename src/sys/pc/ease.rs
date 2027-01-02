//! Making the PC easier to see, hear and use.

use super::{param, set_number, set_param, tell};
use crate::sys::reg::{self, Root};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[derive(Clone, Debug, PartialEq)]
pub struct Ease {
    pub motion: bool,
    pub clear: bool,
    /// Scroll bars that hide themselves.
    pub hiding_bars: bool,
    pub contrast: bool,
    pub sticky: bool,
    pub slow: bool,
    pub beep: bool,
    pub mouse_keys: bool,
    pub flash: bool,
    /// Seconds that a notification stays.
    pub linger: u32,
    /// Percent.
    pub text: u32,
}

fn sticky() -> STICKYKEYS {
    let s = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() };
    param(SPI_GETSTICKYKEYS, s.cbSize, s).unwrap_or(s)
}

fn filter() -> FILTERKEYS {
    let s = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, ..Default::default() };
    param(SPI_GETFILTERKEYS, s.cbSize, s).unwrap_or(s)
}

fn toggle() -> TOGGLEKEYS {
    let s = TOGGLEKEYS { cbSize: size_of::<TOGGLEKEYS>() as u32, ..Default::default() };
    param(SPI_GETTOGGLEKEYS, s.cbSize, s).unwrap_or(s)
}

fn mouse() -> MOUSEKEYS {
    let s = MOUSEKEYS { cbSize: size_of::<MOUSEKEYS>() as u32, ..Default::default() };
    param(SPI_GETMOUSEKEYS, s.cbSize, s).unwrap_or(s)
}

fn sentry() -> SOUNDSENTRYW {
    let s = SOUNDSENTRYW { cbSize: size_of::<SOUNDSENTRYW>() as u32, ..Default::default() };
    param(SPI_GETSOUNDSENTRY, s.cbSize, s).unwrap_or(s)
}

pub fn ease() -> Ease {
    let hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    Ease {
        motion: param(SPI_GETCLIENTAREAANIMATION, 0, 1i32).unwrap_or(1) != 0,
        clear: reg::read_dword(Root::User, PERSONALIZE, "EnableTransparency").unwrap_or(1) != 0,
        hiding_bars: reg::read_dword(Root::User, r"Control Panel\Accessibility", "DynamicScrollbars").unwrap_or(1) != 0,
        contrast: param(SPI_GETHIGHCONTRAST, hc.cbSize, hc).is_some_and(|h| h.dwFlags.contains(HCF_HIGHCONTRASTON)),
        sticky: sticky().dwFlags.contains(SKF_STICKYKEYSON),
        slow: filter().dwFlags & FKF_FILTERKEYSON != 0,
        beep: toggle().dwFlags & TKF_TOGGLEKEYSON != 0,
        mouse_keys: mouse().dwFlags & MKF_MOUSEKEYSON != 0,
        flash: sentry().dwFlags.contains(SSF_SOUNDSENTRYON),
        linger: param(SPI_GETMESSAGEDURATION, 0, 5u32).unwrap_or(5),
        text: reg::read_dword(Root::User, r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100),
    }
}

pub fn set_motion(on: bool) {
    set_number(SPI_SETCLIENTAREAANIMATION, 0, on as usize);
    // Windows that open and close with a flourish are a matter of their own.
    let n = size_of::<ANIMATIONINFO>() as u32;
    set_param(SPI_SETANIMATION, n, ANIMATIONINFO { cbSize: n, iMinAnimate: on as i32 });
}

pub fn set_clear(on: bool) {
    reg::write_dword(PERSONALIZE, "EnableTransparency", on as u32);
    tell("ImmersiveColorSet");
}

pub fn set_hiding_bars(on: bool) {
    reg::write_dword(r"Control Panel\Accessibility", "DynamicScrollbars", on as u32);
    tell("WindowMetrics");
}

pub fn set_sticky(on: bool) {
    let mut s = sticky();
    s.dwFlags = if on { s.dwFlags | SKF_STICKYKEYSON } else { s.dwFlags & !SKF_STICKYKEYSON };
    set_param(SPI_SETSTICKYKEYS, s.cbSize, s);
}

pub fn set_slow(on: bool) {
    let mut s = filter();
    s.dwFlags = s.dwFlags & !FKF_FILTERKEYSON | if on { FKF_FILTERKEYSON } else { 0 };
    // Without a time to wait, or to ignore repeats for, there would be nothing to notice.
    if on && s.iWaitMSec == 0 && s.iBounceMSec == 0 {
        s.iWaitMSec = 500;
    }
    set_param(SPI_SETFILTERKEYS, s.cbSize, s);
}

pub fn set_beep(on: bool) {
    let mut s = toggle();
    s.dwFlags = s.dwFlags & !TKF_TOGGLEKEYSON | if on { TKF_TOGGLEKEYSON } else { 0 };
    set_param(SPI_SETTOGGLEKEYS, s.cbSize, s);
}

pub fn set_mouse_keys(on: bool) {
    let mut s = mouse();
    s.dwFlags = s.dwFlags & !MKF_MOUSEKEYSON | if on { MKF_MOUSEKEYSON } else { 0 };
    set_param(SPI_SETMOUSEKEYS, s.cbSize, s);
}

pub fn set_flash(on: bool) {
    let mut s = sentry();
    s.dwFlags = if on { s.dwFlags | SSF_SOUNDSENTRYON } else { s.dwFlags & !SSF_SOUNDSENTRYON };
    if on && s.iWindowsEffect == SSWF_NONE {
        s.iWindowsEffect = SSWF_TITLE;
    }
    set_param(SPI_SETSOUNDSENTRY, s.cbSize, s);
}

pub fn set_linger(secs: u32) {
    set_number(SPI_SETMESSAGEDURATION, 0, secs as usize);
}
