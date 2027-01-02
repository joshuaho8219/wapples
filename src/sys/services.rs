//! Slower system services, run on the background worker: screen brightness, radios, media
//! sessions and indexed file search.

use crate::logic::pixels::Pixels;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Variant::*;

// ---- Late-bound COM, for the scripting interfaces of WMI and ADO ----------------------------------

struct Obj(IDispatch);

impl Obj {
    fn create(progid: &str) -> Result<Obj> {
        unsafe {
            let c = CLSIDFromProgID(&HSTRING::from(progid))?;
            Ok(Obj(CoCreateInstance(&c, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)?))
        }
    }

    fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT> {
        unsafe {
            let n = HSTRING::from(name);
            let mut id = 0;
            self.0.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(n.as_ptr()), 1, 0x0409, &mut id)?;
            // Arguments travel in reverse order.
            let mut rev: Vec<VARIANT> = args.iter().rev().cloned().collect();
            let p = DISPPARAMS { rgvarg: rev.as_mut_ptr(), cArgs: rev.len() as u32, ..Default::default() };
            let mut out = VARIANT::default();
            self.0.Invoke(id, &GUID::zeroed(), 0x0409, flags, &p, Some(&mut out), None, None)?;
            Ok(out)
        }
    }

    fn call(&self, name: &str, args: &[VARIANT]) -> Result<VARIANT> {
        self.invoke(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, args)
    }
    fn get(&self, name: &str) -> Result<VARIANT> {
        self.invoke(name, DISPATCH_PROPERTYGET, &[])
    }
    fn obj(&self, name: &str, args: &[VARIANT]) -> Result<Obj> {
        Ok(Obj(IDispatch::try_from(&self.call(name, args)?)?))
    }

    /// Visit each object in an automation collection.
    fn each(&self, mut f: impl FnMut(Obj) -> Result<bool>) -> Result<()> {
        unsafe {
            let v = self.get("_NewEnum")?;
            let en: IEnumVARIANT = IUnknown::try_from(&v)?.cast()?;
            loop {
                let mut item = [VARIANT::default()];
                let mut got = 0;
                if en.Next(&mut item, &mut got).is_err() || got == 0 {
                    return Ok(());
                }
                if !f(Obj(IDispatch::try_from(&item[0])?))? {
                    return Ok(());
                }
            }
        }
    }
}

fn s(v: &str) -> VARIANT {
    VARIANT::from(BSTR::from(v))
}

// ---- Brightness -----------------------------------------------------------------------------------

fn wmi() -> Result<Obj> {
    Obj::create("WbemScripting.SWbemLocator")?.obj("ConnectServer", &[s("."), s(r"root\wmi")])
}

fn panel_brightness(set: Option<f32>) -> Result<f32> {
    let w = wmi()?;
    if let Some(v) = set {
        // Without a built-in panel there is simply nothing to visit, which is not reported as an error.
        let mut done = false;
        w.obj("ExecQuery", &[s("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")])?.each(|m| {
            m.call("WmiSetBrightness", &[VARIANT::from(0i32), VARIANT::from((v * 100.0).round() as i32)])?;
            done = true;
            Ok(false)
        })?;
        return if done { Ok(v) } else { Err(ERROR_NOT_SUPPORTED.into()) };
    }
    let mut out = None;
    w.obj("ExecQuery", &[s("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")])?.each(|m| {
        let v = m.get("CurrentBrightness")?;
        out = i32::try_from(&unsafe { change(&v, VT_I4) }?).ok();
        Ok(false)
    })?;
    out.map(|v| v as f32 / 100.0).ok_or_else(|| ERROR_NOT_SUPPORTED.into())
}

unsafe fn change(v: &VARIANT, t: VARENUM) -> Result<VARIANT> {
    let mut o = VARIANT::default();
    VariantChangeType(&mut o, v, VAR_CHANGE_FLAGS(0), t)?;
    Ok(o)
}

/// External monitors, over the display cable (DDC/CI).
fn external_brightness(set: Option<f32>) -> Option<f32> {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Graphics::Gdi::HMONITOR;
    let mut out = None;
    for m in super::win::monitors() {
        unsafe {
            let hm = HMONITOR(m.handle as *mut _);
            let mut n = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hm, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut pm = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(hm, &mut pm).is_err() {
                continue;
            }
            for p in &pm {
                let h = p.hPhysicalMonitor;
                let (mut lo, mut cur, mut hi) = (0, 0, 0);
                if GetMonitorBrightness(h, &mut lo, &mut cur, &mut hi) != 0 && hi > lo {
                    if let Some(v) = set {
                        SetMonitorBrightness(h, lo + ((hi - lo) as f32 * v).round() as u32);
                        out = Some(v);
                    } else if out.is_none() {
                        out = Some((cur - lo) as f32 / (hi - lo) as f32);
                    }
                }
            }
            let _ = DestroyPhysicalMonitors(&pm);
        }
    }
    out
}

/// Read, or set and return, the brightness. `None` when no display supports it.
pub fn brightness(set: Option<f32>) -> Option<f32> {
    let set = set.map(|v| v.clamp(0.0, 1.0));
    panel_brightness(set).ok().or_else(|| external_brightness(set))
}

// ---- Radios ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioWhich {
    Wifi,
    Bluetooth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

pub fn radios(set: Option<(RadioWhich, bool)>) -> Radios {
    use windows::Devices::Radios::*;
    let mut out = Radios::default();
    let mut run = || -> Result<()> {
        if set.is_some() {
            let _ = Radio::RequestAccessAsync()?.join()?;
        }
        for r in Radio::GetRadiosAsync()?.join()? {
            let which = match r.Kind()? {
                RadioKind::WiFi => RadioWhich::Wifi,
                RadioKind::Bluetooth => RadioWhich::Bluetooth,
                _ => continue,
            };
            if let Some((_, on)) = set.filter(|(w, _)| *w == which) {
                let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
            }
            let on = Some(r.State()? == RadioState::On);
            match which {
                RadioWhich::Wifi => out.wifi = on,
                RadioWhich::Bluetooth => out.bluetooth = on,
            }
        }
        Ok(())
    };
    let _ = run();
    out
}

// ---- Media ----------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub art: Option<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCmd {
    Query,
    PlayPause,
    Next,
    Previous,
}

pub fn media(cmd: MediaCmd) -> Option<Media> {
    use windows::Media::Control::*;
    let run = || -> Result<Media> {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
        let ses = mgr.GetCurrentSession()?;
        match cmd {
            MediaCmd::Query => {}
            MediaCmd::PlayPause => drop(ses.TryTogglePlayPauseAsync()?.join()?),
            MediaCmd::Next => drop(ses.TrySkipNextAsync()?.join()?),
            MediaCmd::Previous => drop(ses.TrySkipPreviousAsync()?.join()?),
        }
        if cmd != MediaCmd::Query {
            // Players update their state a moment after accepting a command.
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        let p = ses.TryGetMediaPropertiesAsync()?.join()?;
        let playing = ses.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let art = p.Thumbnail().ok().and_then(|t| read_art(&t).ok());
        Ok(Media { title: p.Title()?.to_string(), artist: p.Artist()?.to_string(), playing, art })
    };
    run().ok().filter(|m| !m.title.is_empty())
}

fn read_art(t: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Pixels> {
    use windows::Storage::Streams::*;
    let st = t.OpenReadAsync()?.join()?;
    let size = st.Size()?.min(8 * 1024 * 1024) as u32;
    let rd = DataReader::CreateDataReader(&st.GetInputStreamAt(0)?)?;
    let n = rd.LoadAsync(size)?.join()?;
    let mut buf = vec![0u8; n as usize];
    rd.ReadBytes(&mut buf)?;
    crate::gfx::image::load_memory(&buf, 128, 128)
}

// ---- Files ----------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct FileHit {
    pub name: String,
    pub path: String,
}

/// Search by name in the Windows index. When the index is off, look through the usual folders
/// for a moment instead.
pub fn find_files(query: &str) -> Vec<FileHit> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|w| w.chars().filter(|c| !matches!(c, '"' | '\'' | '*' | '%' | ';')).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return vec![];
    }
    match indexed(&words) {
        Ok(v) if !v.is_empty() => v,
        // What has just been saved is not in there yet, and on some computers nothing ever is.
        Ok(_) if words.iter().map(|w| w.chars().count()).sum::<usize>() < 3 => vec![],
        _ => scan(&words),
    }
}

fn indexed(words: &[String]) -> Result<Vec<FileHit>> {
    let cond = words.iter().map(|w| format!("\"{w}*\"")).collect::<Vec<_>>().join(" AND ");
    let sql = format!("SELECT TOP 12 System.ItemNameDisplay, System.ItemPathDisplay FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.FileName, '{cond}') ORDER BY System.Search.Rank DESC, System.DateModified DESC");
    let c = Obj::create("ADODB.Connection")?;
    c.call("Open", &[s("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")])?;
    let rs = c.obj("Execute", &[s(&sql)])?;
    let mut out = vec![];
    while !bool::try_from(&rs.get("EOF")?)? && out.len() < 12 {
        let f = |i: i32| -> Result<String> { Ok(rs.obj("Fields", &[VARIANT::from(i)])?.get("Value")?.to_string()) };
        let hit = FileHit { name: f(0)?, path: f(1)? };
        if !hit.path.is_empty() {
            out.push(hit);
        }
        rs.call("MoveNext", &[])?;
    }
    let _ = c.call("Close", &[]);
    Ok(out)
}

fn scan(words: &[String]) -> Vec<FileHit> {
    let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else { return vec![] };
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let end = std::time::Instant::now() + std::time::Duration::from_millis(350);
    let mut queue: std::collections::VecDeque<(std::path::PathBuf, u8)> =
        ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].iter().map(|d| (home.join(d), 0)).collect();
    let mut out = vec![];
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if std::time::Instant::now() > end || out.len() >= 12 {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let low = name.to_lowercase();
            if words.iter().all(|w| low.contains(w)) {
                out.push(FileHit { name: name.clone(), path: e.path().to_string_lossy().into_owned() });
            }
            if depth < 4 && e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && name != "node_modules" {
                queue.push_back((e.path(), depth + 1));
            }
        }
    }
    out
}
