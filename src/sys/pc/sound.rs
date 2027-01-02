//! Where sound goes and comes from, and how loud each program is.

use crate::sys::reg::{self, Root};
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub id: String,
    pub name: String,
    /// What it is a part of, such as the sound card.
    pub of: String,
    pub main: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
    /// From -1, all left, to 1. None for anything but two channels.
    pub balance: Option<f32>,
}

/// A program that has played something.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub volume: f32,
    pub muted: bool,
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn flow(input: bool) -> EDataFlow {
    if input {
        eCapture
    } else {
        eRender
    }
}

unsafe fn id_of(d: &IMMDevice) -> Option<String> {
    let p = d.GetId().ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s
}

pub fn ports(input: bool) -> Vec<Port> {
    let run = || -> Result<Vec<Port>> {
        unsafe {
            let en = devices()?;
            let main = en.GetDefaultAudioEndpoint(flow(input), eMultimedia).ok().and_then(|d| id_of(&d));
            let all = en.EnumAudioEndpoints(flow(input), DEVICE_STATE_ACTIVE)?;
            let mut out = vec![];
            for i in 0..all.GetCount()? {
                let d = all.Item(i)?;
                let Some(id) = id_of(&d) else { continue };
                let st = d.OpenPropertyStore(STGM_READ)?;
                let text = |k: &PROPERTYKEY| st.GetValue(k).map(|v| v.to_string()).unwrap_or_default();
                let of = PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };
                out.push(Port { main: Some(&id) == main.as_ref(), id, name: text(&PKEY_Device_DeviceDesc), of: text(&of) });
            }
            Ok(out)
        }
    };
    run().unwrap_or_default()
}

/// How every program that switches between speakers does it: what Windows' own list calls. Only the
/// place of a function counts here, not its name.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

pub fn choose(id: &str) -> bool {
    const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    unsafe {
        let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) else { return false };
        let id = HSTRING::from(id);
        [eConsole, eMultimedia, eCommunications].into_iter().all(|r| p.set_default(PCWSTR(id.as_ptr()), r).is_ok())
    }
}

fn endpoint(input: bool) -> Result<IAudioEndpointVolume> {
    unsafe { devices()?.GetDefaultAudioEndpoint(flow(input), eMultimedia)?.Activate(CLSCTX_ALL, None) }
}

pub fn level(input: bool) -> Option<Level> {
    unsafe {
        let v = endpoint(input).ok()?;
        let volume = v.GetMasterVolumeLevelScalar().ok()?;
        let balance = (v.GetChannelCount() == Ok(2)).then(|| {
            let (l, r) = (v.GetChannelVolumeLevelScalar(0).unwrap_or(0.0), v.GetChannelVolumeLevelScalar(1).unwrap_or(0.0));
            balance(l, r)
        });
        Some(Level { volume, muted: v.GetMute().is_ok_and(|m| m.as_bool()), balance })
    }
}

fn balance(l: f32, r: f32) -> f32 {
    let top = l.max(r);
    if top < 0.001 {
        0.0
    } else {
        (r - l) / top
    }
}

pub fn set_level(input: bool, to: f32) {
    unsafe {
        if let Ok(v) = endpoint(input) {
            let _ = v.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null());
            if to > 0.0 {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
    }
}

pub fn set_muted(input: bool, on: bool) {
    unsafe {
        if let Ok(v) = endpoint(input) {
            let _ = v.SetMute(on, std::ptr::null());
        }
    }
}

pub fn set_balance(b: f32) {
    unsafe {
        if let Ok(v) = endpoint(false) {
            let top = v.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let _ = v.SetChannelVolumeLevelScalar(0, top * (1.0 - b.max(0.0)), std::ptr::null());
            let _ = v.SetChannelVolumeLevelScalar(1, top * (1.0 + b.min(0.0)), std::ptr::null());
        }
    }
}

// ---- Programs ----------------------------------------------------------------------------------

/// Go through everything that has a volume of its own.
fn each(mut f: impl FnMut(&IAudioSessionControl2, &ISimpleAudioVolume)) -> Result<()> {
    unsafe {
        let m: IAudioSessionManager2 = devices()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let all = m.GetSessionEnumerator()?;
        for i in 0..all.GetCount()? {
            let s: IAudioSessionControl2 = all.GetSession(i)?.cast()?;
            f(&s, &s.cast()?);
        }
    }
    Ok(())
}

pub fn voices() -> Vec<Voice> {
    let mut out: Vec<Voice> = vec![];
    let _ = each(|s, v| unsafe {
        let pid = s.GetProcessId().unwrap_or(0);
        if s.GetState() == Ok(AudioSessionStateExpired) || pid == 0 || s.IsSystemSoundsSession() == S_OK {
            return;
        }
        let path = crate::sys::win::process_path(pid).unwrap_or_default();
        if path.is_empty() || out.iter().any(|o| o.path == path) {
            return;
        }
        let name = crate::sys::shell::file_description(&path).unwrap_or_else(|| crate::logic::files::file_name(&path).to_string());
        out.push(Voice { pid, name, path, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().is_ok_and(|m| m.as_bool()) });
    });
    out
}

/// Every stream of a program together.
pub fn set_voice(path: &str, to: f32) {
    let _ = each(|s, v| unsafe {
        let pid = s.GetProcessId().unwrap_or(0);
        if crate::sys::win::process_path(pid).as_deref() == Some(path) {
            let _ = v.SetMasterVolume(to.clamp(0.0, 1.0), std::ptr::null());
            let _ = v.SetMute(to <= 0.0, std::ptr::null());
        }
    });
}

// ---- Alerts ------------------------------------------------------------------------------------

const SCHEMES: &str = r"AppEvents\Schemes";

/// Whether Windows makes sounds of its own.
pub fn alerts() -> bool {
    reg::read_string(Root::User, SCHEMES, "").as_deref() != Some(".None")
}

/// Switch between the sounds of the scheme in use and none at all. Each event has the sound it plays
/// now beside the one from the scheme, and both have to change.
pub fn set_alerts(on: bool) {
    const MINE: &str = r"Software\Wapples\Sounds";
    let now = reg::read_string(Root::User, SCHEMES, "").unwrap_or_default();
    let to = match (on, now.as_str()) {
        (false, ".None") => return,
        (false, _) => {
            reg::write_string(MINE, "Scheme", &now);
            ".None".to_string()
        }
        (true, ".None") => reg::read_string(Root::User, MINE, "Scheme").filter(|s| !s.is_empty()).unwrap_or(".Default".into()),
        (true, _) => return,
    };
    for app in reg::subkeys(Root::User, r"AppEvents\Schemes\Apps") {
        for event in reg::subkeys(Root::User, &format!(r"AppEvents\Schemes\Apps\{app}")) {
            let key = format!(r"AppEvents\Schemes\Apps\{app}\{event}");
            let sound = if on { reg::read_raw_string(&format!(r"{key}\{to}"), "").unwrap_or_default() } else { String::new() };
            reg::write_expandable(&format!(r"{key}\.Current"), "", &sound);
        }
    }
    reg::write_string(SCHEMES, "", &to);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_is_told_from_the_two_sides() {
        assert_eq!(balance(0.5, 0.5), 0.0);
        assert_eq!(balance(0.5, 0.0), -1.0);
        assert_eq!(balance(0.25, 0.5), 0.5);
        assert_eq!(balance(0.0, 0.0), 0.0);
    }
}
