//! What keeps the PC safe, and what programs may get at.

use crate::sys::reg::{self, Root};
use windows::core::HRESULT;
use windows::Win32::Foundation::*;
use windows::Win32::System::SecurityCenter::*;

crate::late! { "wscapi.dll"
    fn WscGetSecurityProviderHealth(what: u32, health: *mut WSC_SECURITY_PROVIDER_HEALTH) -> HRESULT = E_NOTIMPL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    Poor,
    /// Windows does not say.
    Unknown,
}

fn state(what: WSC_SECURITY_PROVIDER) -> State {
    let mut h = WSC_SECURITY_PROVIDER_HEALTH::default();
    match unsafe { WscGetSecurityProviderHealth(what.0 as u32, &mut h) } {
        // Also when the part of Windows that would know is not running.
        r if r != S_OK => State::Unknown,
        _ if h == WSC_SECURITY_PROVIDER_HEALTH_GOOD => State::Good,
        _ if h == WSC_SECURITY_PROVIDER_HEALTH_NOTMONITORED => State::Unknown,
        _ => State::Poor,
    }
}

/// Something that programs have to be let into.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub name: &'static str,
    /// The page about it in Windows' Settings.
    pub page: &'static str,
    pub open: bool,
    /// Who was let in last, and whether that is so right now.
    pub last: Option<(String, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Safety {
    pub virus: State,
    pub firewall: State,
    pub control: State,
    pub updates: State,
    pub gates: Vec<Gate>,
}

const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

const GATES: [(&str, &str, &str); 9] = [
    ("Location", "location", "privacy-location"),
    ("Camera", "webcam", "privacy-webcam"),
    ("Microphone", "microphone", "privacy-microphone"),
    ("Contacts", "contacts", "privacy-contacts"),
    ("Calendar", "appointments", "privacy-calendar"),
    ("Documents", "documentsLibrary", "privacy-documents"),
    ("Pictures", "picturesLibrary", "privacy-pictures"),
    ("All files", "broadFileSystemAccess", "privacy-broadfilesystemaccess"),
    ("Screen recording", "graphicsCaptureProgrammatic", "privacy-graphicscaptureprogrammatic"),
];

fn allowed(root: Root, key: &str) -> bool {
    reg::read_string(root, key, "Value").is_none_or(|v| v != "Deny")
}

fn read_qword(key: &str, name: &str) -> Option<u64> {
    reg::read_qword(Root::User, key, name)
}

/// The latest to use something, out of apps from the Store and all others.
fn last(key: &str) -> Option<(String, bool)> {
    let mut best: Option<(u64, String, bool)> = None;
    let mut see = |sub: String, name: String| {
        let (from, to) = (read_qword(&sub, "LastUsedTimeStart").unwrap_or(0), read_qword(&sub, "LastUsedTimeStop").unwrap_or(1));
        if from > best.as_ref().map_or(0, |b| b.0) {
            best = Some((from, name, to == 0));
        }
    };
    for k in reg::subkeys(Root::User, key) {
        if k == "NonPackaged" {
            for p in reg::subkeys(Root::User, &format!(r"{key}\NonPackaged")) {
                // Its path, with other signs between the folders.
                let path = p.replace('#', "\\");
                let name = crate::sys::shell::file_description(&path);
                let name = name.unwrap_or_else(|| path.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string());
                see(format!(r"{key}\NonPackaged\{p}"), name);
            }
        } else {
            let name = k.split('_').next().unwrap_or(&k).rsplit('.').next().unwrap_or(&k).to_string();
            see(format!(r"{key}\{k}"), name);
        }
    }
    best.map(|b| (b.1, b.2))
}

pub fn safety() -> Safety {
    Safety {
        virus: state(WSC_SECURITY_PROVIDER_ANTIVIRUS),
        firewall: state(WSC_SECURITY_PROVIDER_FIREWALL),
        control: state(WSC_SECURITY_PROVIDER_USER_ACCOUNT_CONTROL),
        updates: state(WSC_SECURITY_PROVIDER_AUTOUPDATE_SETTINGS),
        gates: GATES
            .iter()
            .map(|(name, id, page)| {
                let key = format!(r"{STORE}\{id}");
                Gate { name, page, open: allowed(Root::Machine, &key) && allowed(Root::User, &key), last: last(&key) }
            })
            .collect(),
    }
}
