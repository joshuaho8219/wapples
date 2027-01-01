//! Displays: how sharp, how large, which way up, and where they stand.

use crate::sys::win::{from_wide, wide};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// How one of them is set up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub hz: u32,
    /// Quarter turns.
    pub turn: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub name: String,
    /// What Windows calls it, such as \\.\DISPLAY1.
    pub device: String,
    pub main: bool,
    pub at: (i32, i32),
    pub mode: Mode,
    /// Sizes it can do the way it is turned now, the largest first, and rates at the present size.
    pub sizes: Vec<(u32, u32)>,
    pub rates: Vec<u32>,
    /// In percent: what it can be, what it is, and what Windows suggests.
    pub scales: Option<(Vec<u32>, usize, usize)>,
    /// None where it has no wide range of colours and light.
    pub hdr: Option<bool>,
    pub built_in: bool,
    adapter: (u32, i32),
    source: u32,
    target: u32,
}

const SCALES: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

/// Not in any header, but what Windows' own Settings have asked with since Windows 10.
/// An answer that does not make sense counts as none.
#[repr(C)]
#[derive(Default)]
struct ScaleNow {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    least: i32,
    now: i32,
    most: i32,
}

#[repr(C)]
#[derive(Default)]
struct ScaleTo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    to: i32,
}

fn header(kind: i32, size: usize, adapter: (u32, i32), id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind),
        size: size as u32,
        adapterId: LUID { LowPart: adapter.0, HighPart: adapter.1 },
        id,
    }
}

/// Steps are counted from the one that Windows suggests.
fn scales(adapter: (u32, i32), source: u32) -> Option<(Vec<u32>, usize, usize)> {
    let mut g = ScaleNow { header: header(-3, size_of::<ScaleNow>(), adapter, source), ..Default::default() };
    if unsafe { DisplayConfigGetDeviceInfo(&mut g.header) } != 0 {
        return None;
    }
    steps(g.least, g.now, g.most)
}

fn steps(least: i32, now: i32, most: i32) -> Option<(Vec<u32>, usize, usize)> {
    if least > most {
        return None;
    }
    let now = now.clamp(least, most);
    let suggested = usize::try_from(-least).ok()?;
    let n = usize::try_from(most - least).ok()? + 1;
    (n <= SCALES.len() && suggested < n).then(|| (SCALES[..n].to_vec(), (now - least) as usize, suggested))
}

pub fn set_scale(d: &Display, step: usize) -> bool {
    let Some((_, _, suggested)) = d.scales else { return false };
    let s = ScaleTo { header: header(-4, size_of::<ScaleTo>(), d.adapter, d.source), to: step as i32 - suggested as i32 };
    unsafe { DisplayConfigSetDeviceInfo(&s.header) == 0 }
}

fn hdr(adapter: (u32, i32), target: u32) -> Option<bool> {
    let mut g = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: header(
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO.0,
            size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(),
            adapter,
            target,
        ),
        ..Default::default()
    };
    unsafe {
        (DisplayConfigGetDeviceInfo(&mut g.header) == 0).then_some(())?;
        let bits = g.Anonymous.value;
        // The first bit is whether it can, and the second whether it does.
        (bits & 1 != 0).then_some(bits & 2 != 0)
    }
}

pub fn set_hdr(d: &Display, on: bool) -> bool {
    let mut s = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
        header: header(
            DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE.0,
            size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(),
            d.adapter,
            d.target,
        ),
        ..Default::default()
    };
    s.Anonymous.value = on as u32;
    unsafe { DisplayConfigSetDeviceInfo(&s.header) == 0 }
}

fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).is_err() {
            return vec![];
        }
        let mut p = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut q = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, p.as_mut_ptr(), &mut m, q.as_mut_ptr(), None).is_err() {
            return vec![];
        }
        p.truncate(n as usize);
        p
    }
}

/// How bright ordinary white is shown, in units of 80 candela.
pub fn white(device: &str) -> Option<f32> {
    for p in paths() {
        let id = |a: LUID| (a.LowPart, a.HighPart);
        let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header(
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME.0,
                size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(),
                id(p.sourceInfo.adapterId),
                p.sourceInfo.id,
            ),
            ..Default::default()
        };
        let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL {
            header: header(
                DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL.0,
                size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(),
                id(p.targetInfo.adapterId),
                p.targetInfo.id,
            ),
            ..Default::default()
        };
        unsafe {
            if DisplayConfigGetDeviceInfo(&mut s.header) == 0 && from_wide(&s.viewGdiDeviceName) == device {
                return (DisplayConfigGetDeviceInfo(&mut w.header) == 0).then_some(w.SDRWhiteLevel as f32 / 1000.0);
            }
        }
    }
    None
}

fn mode_of(device: &str, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsExW(&HSTRING::from(device), which, &mut m, Default::default()) }.as_bool().then_some(m)
}

fn mode(m: &DEVMODEW) -> Mode {
    let turn = unsafe { m.Anonymous1.Anonymous2.dmDisplayOrientation.0 };
    Mode { w: m.dmPelsWidth, h: m.dmPelsHeight, hz: m.dmDisplayFrequency, turn }
}

pub fn list() -> Vec<Display> {
    let mut out: Vec<Display> = vec![];
    for p in paths() {
        let a = (p.sourceInfo.adapterId.LowPart, p.sourceInfo.adapterId.HighPart);
        let ta = (p.targetInfo.adapterId.LowPart, p.targetInfo.adapterId.HighPart);
        let (source, target) = (p.sourceInfo.id, p.targetInfo.id);
        let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME.0, size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(), a, source),
            ..Default::default()
        };
        let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: header(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME.0, size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(), ta, target),
            ..Default::default()
        };
        unsafe {
            if DisplayConfigGetDeviceInfo(&mut s.header) != 0 {
                continue;
            }
            let _ = DisplayConfigGetDeviceInfo(&mut t.header);
        }
        let device = from_wide(&s.viewGdiDeviceName);
        let Some(now) = mode_of(&device, ENUM_CURRENT_SETTINGS) else { continue };
        let at = unsafe { now.Anonymous1.Anonymous2.dmPosition };
        let m = mode(&now);
        let mut all = vec![];
        for i in 0.. {
            let Some(q) = mode_of(&device, ENUM_DISPLAY_SETTINGS_MODE(i)) else { break };
            if q.dmBitsPerPel >= 32 {
                // Listed the way the panel stands, whichever way it is turned.
                all.push((
                    if m.turn % 2 == 1 { (q.dmPelsHeight, q.dmPelsWidth) } else { (q.dmPelsWidth, q.dmPelsHeight) },
                    q.dmDisplayFrequency,
                ));
            }
        }
        let (sizes, rates) = tidy(all, m);
        use windows::Win32::Devices::Display as d;
        let built_in = [
            d::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
            d::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
            d::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
            d::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
        ]
        .contains(&t.outputTechnology);
        let name = from_wide(&t.monitorFriendlyDeviceName);
        out.push(Display {
            name: match name.is_empty() {
                false => name,
                _ if built_in => "Built-in Display".into(),
                _ => format!("Display {}", out.len() + 1),
            },
            device,
            main: (at.x, at.y) == (0, 0),
            at: (at.x, at.y),
            mode: m,
            sizes,
            rates,
            scales: scales(a, source),
            hdr: hdr(ta, target),
            built_in,
            adapter: a,
            source,
            target,
        });
    }
    out.sort_by_key(|d| (!d.main, d.at));
    out
}

/// Sizes without repeats, and the rates at the present one.
fn tidy(all: Vec<((u32, u32), u32)>, now: Mode) -> (Vec<(u32, u32)>, Vec<u32>) {
    let mut sizes: Vec<(u32, u32)> = all.iter().map(|a| a.0).filter(|s| s.0.max(s.1) >= 1024 && s.0.min(s.1) >= 600).collect();
    sizes.push((now.w, now.h));
    sizes.sort_by(|a, b| b.cmp(a));
    sizes.dedup();
    let mut rates: Vec<u32> = all.iter().filter(|a| a.0 == (now.w, now.h) && a.1 > 1).map(|a| a.1).collect();
    rates.push(now.hz);
    rates.sort_by(|a, b| b.cmp(a));
    rates.dedup();
    (sizes, rates)
}

/// Change size, rate and turn. Windows checks first whether the display can do it.
pub fn set_mode(device: &str, to: Mode) -> Result<()> {
    let mut m = mode_of(device, ENUM_CURRENT_SETTINGS).ok_or(Error::from_hresult(E_FAIL))?;
    (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) = (to.w, to.h, to.hz);
    m.Anonymous1.Anonymous2.dmDisplayOrientation = DEVMODE_DISPLAY_ORIENTATION(to.turn);
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYORIENTATION | if to.hz > 1 { DM_DISPLAYFREQUENCY } else { Default::default() };
    let name = HSTRING::from(device);
    unsafe {
        check(ChangeDisplaySettingsExW(&name, Some(&m), None, CDS_TEST, None))?;
        check(ChangeDisplaySettingsExW(&name, Some(&m), None, CDS_UPDATEREGISTRY, None))
    }
}

/// The best rate for a size.
pub fn rate_for(device: &str, w: u32, h: u32, turn: u32, near: u32) -> u32 {
    let want = if turn % 2 == 1 { (h, w) } else { (w, h) };
    let all = (0..).map_while(|i| mode_of(device, ENUM_DISPLAY_SETTINGS_MODE(i)));
    let rates: Vec<u32> =
        all.filter(|m| (m.dmPelsWidth, m.dmPelsHeight) == want && m.dmBitsPerPel >= 32).map(|m| m.dmDisplayFrequency).collect();
    if rates.contains(&near) {
        near
    } else {
        rates.iter().max().copied().unwrap_or(near)
    }
}

fn check(r: DISP_CHANGE) -> Result<()> {
    match r {
        DISP_CHANGE_SUCCESSFUL => Ok(()),
        r => Err(Error::new(E_FAIL, format!("the display says {}", r.0))),
    }
}

/// Put displays in new places. The one at the corner of it all becomes the main one.
pub fn place(at: &[(String, (i32, i32))]) -> Result<()> {
    unsafe {
        for (device, p) in at {
            let mut m = mode_of(device, ENUM_CURRENT_SETTINGS).ok_or(Error::from_hresult(E_FAIL))?;
            m.Anonymous1.Anonymous2.dmPosition = POINTL { x: p.0, y: p.1 };
            m.dmFields = DM_POSITION;
            let main = if *p == (0, 0) { CDS_SET_PRIMARY } else { Default::default() };
            check(ChangeDisplaySettingsExW(
                &HSTRING::from(device.as_str()),
                Some(&m),
                None,
                CDS_UPDATEREGISTRY | CDS_NORESET | main,
                None,
            ))?;
        }
        check(ChangeDisplaySettingsExW(None, None, None, Default::default(), None))
    }
}

/// Make one the main display, with the others keeping their places around it.
pub fn make_main(all: &[Display], device: &str) -> Result<()> {
    let Some(o) = all.iter().find(|d| d.device == device).map(|d| d.at) else { return Ok(()) };
    place(&all.iter().map(|d| (d.device.clone(), (d.at.0 - o.0, d.at.1 - o.1))).collect::<Vec<_>>())
}

/// What is shown where, when there is more than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    Extend,
    Mirror,
    First,
    Second,
}

pub fn sharing() -> Option<Share> {
    let p = paths();
    if p.len() < 2 {
        // With only one in use there may still be another.
        return (attached() > 1).then_some(Share::First);
    }
    let same = p.iter().all(|q| q.sourceInfo.id == p[0].sourceInfo.id);
    Some(if same { Share::Mirror } else { Share::Extend })
}

/// How many displays are connected, used or not.
fn attached() -> usize {
    let mut n = 0;
    unsafe {
        for i in 0.. {
            let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !EnumDisplayDevicesW(None, i, &mut d, 0).as_bool() {
                break;
            }
            let mut m = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            n += EnumDisplayDevicesW(PCWSTR(d.DeviceName.as_ptr()), 0, &mut m, 0).as_bool() as usize;
        }
    }
    n
}

pub fn set_sharing(s: Share) -> bool {
    let how = match s {
        Share::Extend => SDC_TOPOLOGY_EXTEND,
        Share::Mirror => SDC_TOPOLOGY_CLONE,
        Share::First => SDC_TOPOLOGY_INTERNAL,
        Share::Second => SDC_TOPOLOGY_EXTERNAL,
    };
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | how) == 0 }
}

/// Let Windows show a number on each of them for a moment.
pub fn names(all: &[Display]) -> Vec<(String, Vec<u16>)> {
    all.iter().map(|d| (d.name.clone(), wide(&d.device))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_counted_from_the_suggested_one() {
        assert_eq!(steps(-2, 0, 3), Some((vec![100, 125, 150, 175, 200, 225], 2, 2)));
        assert_eq!(steps(0, 1, 2), Some((vec![100, 125, 150], 1, 0)));
        assert_eq!(steps(0, 0, 0), Some((vec![100], 0, 0)));
        assert_eq!(steps(-2, 9, 1).unwrap().1, 3, "pulled back into the list");
        assert_eq!(steps(3, 0, -3), None, "nonsense");
        assert_eq!(steps(-20, 0, 20), None);
        assert_eq!(size_of::<ScaleNow>(), 32);
        assert_eq!(size_of::<ScaleTo>(), 24);
    }

    #[test]
    fn sizes_once_each_and_largest_first() {
        let now = Mode { w: 1920, h: 1080, hz: 60, turn: 0 };
        let all = vec![((800, 600), 60), ((1920, 1080), 59), ((1920, 1080), 60), ((2560, 1440), 60), ((1920, 1080), 60), ((1280, 720), 60)];
        let (s, r) = tidy(all, now);
        assert_eq!(s, [(2560, 1440), (1920, 1080), (1280, 720)]);
        assert_eq!(r, [60, 59]);
    }
}
