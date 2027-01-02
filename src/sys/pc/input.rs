//! Mouse, keyboard and trackpad.

use super::{param, set_number, set_param};
use crate::sys::reg::{self, Root};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Mouse {
    /// From 1 to 20.
    pub speed: u32,
    /// The right button is the first one.
    pub swapped: bool,
    pub double_ms: u32,
    /// Lines for each step of the wheel. More than a hundred stand for a page.
    pub lines: u32,
    pub precise: bool,
    /// The wheel scrolls what the pointer is over, rather than what is in use.
    pub hover: bool,
}

pub fn mouse() -> Mouse {
    Mouse {
        speed: param(SPI_GETMOUSESPEED, 0, 10u32).unwrap_or(10),
        swapped: unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0,
        double_ms: unsafe { GetDoubleClickTime() },
        lines: param(SPI_GETWHEELSCROLLLINES, 0, 3u32).unwrap_or(3),
        precise: param(SPI_GETMOUSE, 0, [0i32; 3]).is_some_and(|m| m[2] != 0),
        hover: param(SPI_GETMOUSEWHEELROUTING, 0, 2u32).unwrap_or(2) != 0,
    }
}

pub fn set_speed(n: u32) {
    set_number(SPI_SETMOUSESPEED, 0, n.clamp(1, 20) as usize);
}

pub fn set_swapped(on: bool) {
    set_number(SPI_SETMOUSEBUTTONSWAP, on as u32, 0);
}

pub fn set_double(ms: u32) {
    set_number(SPI_SETDOUBLECLICKTIME, ms.clamp(200, 900), 0);
}

pub fn set_lines(n: u32) {
    set_number(SPI_SETWHEELSCROLLLINES, n, 0);
}

pub fn set_precise(on: bool) {
    set_param(SPI_SETMOUSE, 0, if on { [6i32, 10, 1] } else { [0; 3] });
}

pub fn set_hover(on: bool) {
    set_number(SPI_SETMOUSEWHEELROUTING, 0, if on { 2 } else { 0 });
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// How long a key is held before it repeats: from 0, a quarter of a second, to 3, a whole one.
    pub delay: u32,
    /// From 0 to 31.
    pub rate: u32,
    /// Milliseconds for each half of a blink, or 0 for not at all.
    pub blink: u32,
    pub underline: bool,
    pub layouts: Vec<String>,
}

pub fn keys() -> Keys {
    let blink = unsafe { GetCaretBlinkTime() };
    Keys {
        delay: param(SPI_GETKEYBOARDDELAY, 0, 1u32).unwrap_or(1).min(3),
        rate: param(SPI_GETKEYBOARDSPEED, 0, 31u32).unwrap_or(31).min(31),
        blink: if blink == u32::MAX { 0 } else { blink },
        underline: param(SPI_GETKEYBOARDCUES, 0, 0i32).unwrap_or(0) != 0,
        layouts: layouts(),
    }
}

pub fn set_delay(n: u32) {
    set_number(SPI_SETKEYBOARDDELAY, n.min(3), 0);
}

pub fn set_rate(n: u32) {
    set_number(SPI_SETKEYBOARDSPEED, n.min(31), 0);
}

pub fn set_blink(ms: u32) {
    let v = if ms == 0 { u32::MAX } else { ms };
    unsafe {
        let _ = SetCaretBlinkTime(v);
    }
    reg::write_string(r"Control Panel\Desktop", "CursorBlinkRate", &(v as i32).to_string());
}

pub fn set_underline(on: bool) {
    set_number(SPI_SETKEYBOARDCUES, 0, on as usize);
}

/// The languages and keyboards to type with, as Windows lists them.
fn layouts() -> Vec<String> {
    let path = r"Control Panel\International\User Profile";
    let langs = reg::read_strings(Root::User, path, "Languages").unwrap_or_default();
    let mut out = vec![];
    for l in langs {
        let name = super::time::language_name(&l);
        // Each keyboard is there as a number of its own, such as 0407:00000407.
        for id in reg::value_names(Root::User, &format!(r"{path}\{l}")) {
            let Some((_, layout)) = id.split_once(':').filter(|k| k.1.len() == 8) else { continue };
            let text =
                reg::read_string(Root::Machine, &format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{layout}"), "Layout Text");
            out.push(match text {
                Some(t) if !name.starts_with(&t) => format!("{name}: {t}"),
                _ => name.clone(),
            });
        }
        if !out.iter().any(|o| o.starts_with(&name)) {
            out.push(name);
        }
    }
    out
}

// ---- Trackpad ----------------------------------------------------------------------------------

/// As Windows has it since 11 24H2, called TOUCHPAD_PARAMETERS_V1 in its headers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    version: u32,
    fingers: u32,
    old: u32,
    state: u32,
    bits: u32,
    /// From 0, very sensitive, to 4, the least.
    pub dull: u32,
    /// From 1 to 20.
    pub speed: u32,
    /// From 0 to 100.
    pub feedback: u32,
    pub force: u32,
    zone: (u32, u32),
}

const GET_PAD: SYSTEM_PARAMETERS_INFO_ACTION = SYSTEM_PARAMETERS_INFO_ACTION(0xAE);
const SET_PAD: SYSTEM_PARAMETERS_INFO_ACTION = SYSTEM_PARAMETERS_INFO_ACTION(0xAF);

/// The choices that are a yes or a no, by their place in `bits`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tap {
    WithMouse = 0,
    Feedback = 1,
    Tap = 2,
    TapDrag = 3,
    TwoFinger = 4,
    Corner = 5,
    Scroll = 7,
    Zoom = 8,
    /// Scrolls the way a wheel does, against the fingers.
    Reversed = 9,
}

impl Pad {
    pub fn has_feedback(&self) -> bool {
        self.state & 1 << 5 != 0
    }
    pub fn on(&self, t: Tap) -> bool {
        self.bits & 1 << t as u32 != 0
    }
    pub fn put(&mut self, t: Tap, on: bool) {
        self.bits = self.bits & !(1 << t as u32) | (on as u32) << t as u32;
    }
    pub fn save(&self) -> bool {
        let n = size_of::<Pad>() as u32;
        set_param(SET_PAD, n, *self)
    }
}

/// The trackpad, if there is one and this version of Windows lets it be set up.
pub fn pad() -> Option<Pad> {
    let p = param(GET_PAD, size_of::<Pad>() as u32, Pad { version: 1, ..Default::default() })?;
    (p.state & 1 != 0).then_some(p)
}

/// Whether there is a trackpad at all that Windows knows the gestures of.
pub fn has_pad() -> bool {
    pad().is_some()
        || reg::read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status", "Enabled").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trackpad_is_laid_out_as_windows_has_it() {
        assert_eq!(size_of::<Pad>(), 44);
        let mut p = Pad::default();
        p.put(Tap::Zoom, true);
        p.put(Tap::Tap, true);
        assert_eq!(p.bits, 0x104);
        p.put(Tap::Zoom, false);
        assert!(!p.on(Tap::Zoom) && p.on(Tap::Tap));
    }
}
