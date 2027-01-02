//! Updates to Windows.

use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::UpdateAgent::*;
use windows::Win32::System::Variant::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updates {
    /// What is waiting to be installed.
    pub waiting: Vec<String>,
    /// When Windows last looked for some, and last installed any, as days in words.
    pub looked: Option<String>,
    pub installed: Option<String>,
    /// What was installed lately, and when.
    pub past: Vec<(String, String)>,
    pub restart: bool,
    /// Windows has answered what is waiting.
    pub known: bool,
}

fn day(v: f64) -> Option<String> {
    use crate::sys::clock;
    let mut s = Default::default();
    // Years ago is what it says for never.
    (v > 40000.0 && unsafe { VariantTimeToSystemTime(v, &mut s) } != 0).then_some(())?;
    // Kept the same everywhere, and shown the way it is here.
    let mut local = Default::default();
    unsafe { windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &s, &mut local).ok()? };
    Some(format!("{}, {}", clock::long_date(&local), clock::time(&local, false)))
}

/// `ask` is to look at what Microsoft has to offer now, rather than what was known last. That takes a while.
pub fn look(ask: bool) -> Updates {
    let mut u = Updates::default();
    let run = |u: &mut Updates| -> Result<()> {
        unsafe {
            let auto: IAutomaticUpdates2 = CoCreateInstance(&AutomaticUpdates, None, CLSCTX_INPROC_SERVER)?;
            let r = auto.Results()?;
            u.looked = r.LastSearchSuccessDate().ok().and_then(|v| day(date_in(&v)?));
            u.installed = r.LastInstallationSuccessDate().ok().and_then(|v| day(date_in(&v)?));
            let s: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)?;
            let q = s.CreateUpdateSearcher()?;
            let n = q.GetTotalHistoryCount()?.min(30);
            if n > 0 {
                let h = q.QueryHistory(0, n)?;
                for i in 0..h.Count()? {
                    let e = h.get_Item(i)?;
                    let name = e.Title()?.to_string();
                    if e.ResultCode() == Ok(orcSucceeded) && !u.past.iter().any(|p| p.0 == name) {
                        u.past.push((name, day(e.Date()?).unwrap_or_default()));
                    }
                }
            }
            q.SetOnline(windows::Win32::Foundation::VARIANT_BOOL(if ask { -1 } else { 0 }))?;
            let found = q.Search(&BSTR::from("IsInstalled=0 and IsHidden=0"))?.Updates()?;
            for i in 0..found.Count()? {
                u.waiting.push(found.get_Item(i)?.Title()?.to_string());
            }
            u.known = true;
            let info: ISystemInformation = CoCreateInstance(&SystemInformation, None, CLSCTX_INPROC_SERVER)?;
            u.restart = info.RebootRequired()?.as_bool();
        }
        Ok(())
    };
    if let Err(e) = run(&mut u) {
        crate::log!("updates: {e}");
    }
    u
}

fn date_in(v: &VARIANT) -> Option<f64> {
    unsafe { (v.vt() == VT_DATE).then(|| v.Anonymous.Anonymous.Anonymous.date) }
}
