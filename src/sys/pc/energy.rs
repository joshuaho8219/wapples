//! Battery, and when the PC rests.

use crate::sys::status::{battery, Battery};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::*;

/// On the mains, and on battery.
pub type Both = (u32, u32);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Energy {
    pub battery: Battery,
    /// Seconds. 0 is never.
    pub screen: Option<Both>,
    pub sleep: Option<Both>,
    /// 0 nothing, 1 sleep, 2 hibernate, 3 shut down.
    pub lid: Option<Both>,
    pub button: Option<Both>,
    /// Begins to save when this much is left.
    pub saver_at: Option<u32>,
    /// How hard the PC works: 0 saves energy, 1 is in between, 2 is the fastest.
    pub effort: Option<usize>,
    pub has_lid: bool,
    /// What the battery holds when full, and held when it was new, in milliwatt hours.
    pub health: Option<(u32, u32)>,
}

const SAVER: GUID = GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da);
const SAVER_AT: GUID = GUID::from_u128(0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4);

/// The ways of working that the slider in Windows had, and its list has now.
const EFFORTS: [GUID; 3] =
    [GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a), GUID::from_u128(0), GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238)];

fn scheme() -> Option<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut p).ok().ok()?;
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as _)));
        Some(g)
    }
}

fn read(group: &GUID, what: &GUID) -> Option<Both> {
    let s = scheme()?;
    let (mut a, mut b) = (0, 0);
    unsafe {
        PowerReadACValueIndex(None, Some(&s), Some(group), Some(what), &mut a).ok().ok()?;
        WIN32_ERROR(PowerReadDCValueIndex(None, Some(&s), Some(group), Some(what), &mut b)).ok().ok()?;
    }
    Some((a, b))
}

fn write(group: &GUID, what: &GUID, plugged: bool, v: u32) -> bool {
    let Some(s) = scheme() else { return false };
    unsafe {
        let r = if plugged {
            PowerWriteACValueIndex(None, &s, Some(group), Some(what), v)
        } else {
            WIN32_ERROR(PowerWriteDCValueIndex(None, &s, Some(group), Some(what), v))
        };
        // The plan has to be chosen again for a change to it to count.
        r.is_ok() && PowerSetActiveScheme(None, Some(&s)).is_ok()
    }
}

/// These two are how Windows' own slider does it, though they are in no header.
fn overlay<T>(name: PCSTR) -> Option<T> {
    unsafe {
        let p = GetProcAddress(LoadLibraryW(w!("powrprof.dll")).ok()?, name)?;
        Some(std::mem::transmute_copy(&p))
    }
}

fn effort() -> Option<usize> {
    let get: unsafe extern "system" fn(*mut GUID) -> u32 = overlay(s!("PowerGetActualOverlayScheme"))?;
    let mut g = GUID::zeroed();
    (unsafe { get(&mut g) } == 0).then_some(())?;
    EFFORTS.iter().position(|e| *e == g)
}

pub fn set_effort(n: usize) -> bool {
    type Set = unsafe extern "system" fn(GUID) -> u32;
    overlay::<Set>(s!("PowerSetActiveOverlayScheme")).is_some_and(|f| unsafe { f(EFFORTS[n.min(2)]) } == 0)
}

fn health() -> Option<(u32, u32)> {
    let r = windows::Devices::Power::Battery::AggregateBattery().ok()?.GetReport().ok()?;
    let mwh = |v: Result<windows::Foundation::IReference<i32>>| v.ok()?.Value().ok().map(|n| n.max(0) as u32);
    let (full, new) = (mwh(r.FullChargeCapacityInMilliwattHours())?, mwh(r.DesignCapacityInMilliwattHours())?);
    (full > 0 && new > 0).then_some((full, new))
}

pub fn energy() -> Energy {
    let battery = battery();
    let mut c = SYSTEM_POWER_CAPABILITIES::default();
    unsafe {
        let _ = GetPwrCapabilities(&mut c);
    }
    Energy {
        screen: read(&GUID_VIDEO_SUBGROUP, &GUID_VIDEO_POWERDOWN_TIMEOUT),
        // Some PCs cannot sleep at all, virtual ones for the most part.
        sleep: if c.SystemS3 || c.AoAc { read(&GUID_SLEEP_SUBGROUP, &GUID_STANDBY_TIMEOUT) } else { None },
        lid: if c.LidPresent { read(&GUID_SYSTEM_BUTTON_SUBGROUP, &GUID_LIDCLOSE_ACTION) } else { None },
        button: read(&GUID_SYSTEM_BUTTON_SUBGROUP, &GUID_POWERBUTTON_ACTION),
        saver_at: read(&SAVER, &SAVER_AT).map(|b| b.1),
        effort: effort(),
        has_lid: c.LidPresent,
        health: if battery.present { health() } else { None },
        battery,
    }
}

pub fn set_screen(plugged: bool, secs: u32) -> bool {
    write(&GUID_VIDEO_SUBGROUP, &GUID_VIDEO_POWERDOWN_TIMEOUT, plugged, secs)
}

pub fn set_sleep(plugged: bool, secs: u32) -> bool {
    write(&GUID_SLEEP_SUBGROUP, &GUID_STANDBY_TIMEOUT, plugged, secs)
}

pub fn set_lid(plugged: bool, what: u32) -> bool {
    write(&GUID_SYSTEM_BUTTON_SUBGROUP, &GUID_LIDCLOSE_ACTION, plugged, what)
}

pub fn set_button(plugged: bool, what: u32) -> bool {
    write(&GUID_SYSTEM_BUTTON_SUBGROUP, &GUID_POWERBUTTON_ACTION, plugged, what)
}

pub fn set_saver_at(percent: u32) -> bool {
    write(&SAVER, &SAVER_AT, false, percent)
}
