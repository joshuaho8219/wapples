//! Wi-Fi networks, through the part of Windows that its own list of them uses.

use crate::sys::win::{from_wide, wide};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

/// What is answered where Windows has no Wi-Fi at all.
const NONE: u32 = ERROR_NOT_SUPPORTED.0;
type Any = core::ffi::c_void;
const NIL: *const Any = std::ptr::null();

crate::late! { "wlanapi.dll"
    fn WlanOpenHandle(v: u32, r: *const Any, now: *mut u32, h: *mut HANDLE) -> u32 = NONE;
    fn WlanCloseHandle(h: HANDLE, r: *const Any) -> u32 = NONE;
    fn WlanFreeMemory(p: *const Any) -> () = ();
    fn WlanEnumInterfaces(h: HANDLE, r: *const Any, list: *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32 = NONE;
    fn WlanQueryInterface(h: HANDLE, i: *const GUID, op: WLAN_INTF_OPCODE, r: *const Any, n: *mut u32, p: *mut *mut Any, k: *mut i32) -> u32 = NONE;
    fn WlanGetAvailableNetworkList(h: HANDLE, i: *const GUID, f: u32, r: *const Any, p: *mut *mut WLAN_AVAILABLE_NETWORK_LIST) -> u32 = NONE;
    fn WlanScan(h: HANDLE, i: *const GUID, s: *const DOT11_SSID, d: *const Any, r: *const Any) -> u32 = NONE;
    fn WlanSetProfile(h: HANDLE, i: *const GUID, f: u32, xml: PCWSTR, sec: PCWSTR, over: BOOL, r: *const Any, why: *mut u32) -> u32 = NONE;
    fn WlanGetProfile(h: HANDLE, i: *const GUID, name: PCWSTR, r: *const Any, xml: *mut PWSTR, f: *mut u32, a: *mut u32) -> u32 = NONE;
    fn WlanDeleteProfile(h: HANDLE, i: *const GUID, name: PCWSTR, r: *const Any) -> u32 = NONE;
    fn WlanGetProfileList(h: HANDLE, i: *const GUID, r: *const Any, p: *mut *mut WLAN_PROFILE_INFO_LIST) -> u32 = NONE;
    fn WlanConnect(h: HANDLE, i: *const GUID, p: *const WLAN_CONNECTION_PARAMETERS, r: *const Any) -> u32 = NONE;
    fn WlanDisconnect(h: HANDLE, i: *const GUID, r: *const Any) -> u32 = NONE;
    fn WlanRegisterNotification(h: HANDLE, src: u32, once: BOOL, f: WLAN_NOTIFICATION_CALLBACK, c: *const Any, r: *const Any, p: *mut u32) -> u32 = NONE;
    fn WlanReasonCodeToString(code: u32, n: u32, b: *mut u16, r: *const Any) -> u32 = NONE;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Net {
    pub name: String,
    ssid: Vec<u8>,
    /// From 0 to 100.
    pub signal: u32,
    pub kind: Kind,
    /// Windows can join it without asking anything.
    pub known: bool,
    pub joined: bool,
}

/// What it takes to join one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    /// A password, for WPA2 or for WPA3.
    Password {
        new: bool,
    },
    /// More than a password, such as a name or a certificate.
    Work,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wifi {
    /// This PC has none.
    Missing,
    Off,
    /// Windows tells no program what is nearby while location is switched off.
    Hidden,
    On(Vec<Net>),
}

/// The network in use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joined {
    pub name: String,
    pub signal: u32,
    /// Megabits a second.
    pub down: u32,
    pub up: u32,
    pub security: String,
    pub kind: String,
}

struct Client(HANDLE, GUID);

impl Client {
    fn new() -> Option<Client> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            (WlanOpenHandle(2, NIL, &mut v, &mut h) == 0).then_some(())?;
            let mut c = Client(h, GUID::zeroed());
            let mut p = std::ptr::null_mut();
            (WlanEnumInterfaces(h, NIL, &mut p) == 0).then_some(())?;
            let n = (*p).dwNumberOfItems;
            if n > 0 {
                c.1 = (*p).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(p as _);
            (n > 0).then_some(c)
        }
    }

    fn query<T: Copy>(&self, what: WLAN_INTF_OPCODE) -> Result<T> {
        unsafe {
            let (mut n, mut p) = (0, std::ptr::null_mut());
            WIN32_ERROR(WlanQueryInterface(self.0, &self.1, what, NIL, &mut n, &mut p, std::ptr::null_mut())).ok()?;
            let v = ((n as usize) >= size_of::<T>()).then(|| std::ptr::read_unaligned(p as *const T));
            WlanFreeMemory(p);
            v.ok_or(Error::from_hresult(E_FAIL))
        }
    }

    fn radio(&self) -> bool {
        // Any part of it that is on will do.
        let Ok(s) = self.query::<WLAN_RADIO_STATE>(wlan_intf_opcode_radio_state) else { return true };
        let n = (s.dwNumberOfPhys as usize).min(s.PhyRadioState.len());
        let on = |p: &WLAN_PHY_RADIO_STATE| {
            p.dot11SoftwareRadioState != dot11_radio_state_off && p.dot11HardwareRadioState != dot11_radio_state_off
        };
        n == 0 || s.PhyRadioState[..n].iter().any(on)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, NIL) };
    }
}

fn kind(secure: bool, a: DOT11_AUTH_ALGORITHM) -> Kind {
    match a {
        _ if !secure => Kind::Open,
        DOT11_AUTH_ALGO_WPA3_SAE => Kind::Password { new: true },
        DOT11_AUTH_ALGO_RSNA_PSK | DOT11_AUTH_ALGO_WPA_PSK => Kind::Password { new: false },
        // Encrypted without a password.
        DOT11_AUTH_ALGO_OWE => Kind::Open,
        _ => Kind::Work,
    }
}

pub fn look() -> Wifi {
    let Some(c) = Client::new() else { return Wifi::Missing };
    if !c.radio() {
        return Wifi::Off;
    }
    unsafe {
        let mut p = std::ptr::null_mut();
        match WIN32_ERROR(WlanGetAvailableNetworkList(c.0, &c.1, 0, NIL, &mut p)) {
            ERROR_SUCCESS => {}
            ERROR_ACCESS_DENIED => return Wifi::Hidden,
            _ => return Wifi::On(vec![]),
        }
        let all = std::slice::from_raw_parts((*p).Network.as_ptr(), (*p).dwNumberOfItems as usize);
        let mut out: Vec<Net> = vec![];
        for q in all {
            let n = (q.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = q.dot11Ssid.ucSSID[..n].to_vec();
            if ssid.iter().all(|b| *b == 0) {
                continue;
            }
            let net = Net {
                name: String::from_utf8_lossy(&ssid).into_owned(),
                signal: q.wlanSignalQuality.min(100),
                kind: kind(q.bSecurityEnabled.as_bool(), q.dot11DefaultAuthAlgorithm),
                known: q.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                joined: q.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                ssid,
            };
            // The same one comes once with what is remembered about it and once without.
            match out.iter_mut().find(|o| o.ssid == net.ssid) {
                Some(o) => {
                    (o.known, o.joined, o.signal) = (o.known | net.known, o.joined | net.joined, o.signal.max(net.signal));
                }
                None => out.push(net),
            }
        }
        WlanFreeMemory(p as _);
        out.sort_by_key(|n| (!n.joined, !n.known, 100 - n.signal, n.name.to_lowercase()));
        Wifi::On(out)
    }
}

/// Look around anew. What turns up is in the list a few seconds later.
pub fn scan() {
    if let Some(c) = Client::new() {
        unsafe { WlanScan(c.0, &c.1, std::ptr::null(), NIL, NIL) };
    }
}

pub fn joined() -> Option<Joined> {
    let c = Client::new()?;
    let a: WLAN_CONNECTION_ATTRIBUTES = c.query(wlan_intf_opcode_current_connection).ok()?;
    let q = a.wlanAssociationAttributes;
    Some(Joined {
        name: from_wide(&a.strProfileName),
        signal: q.wlanSignalQuality,
        down: q.ulRxRate / 1000,
        up: q.ulTxRate / 1000,
        security: match a.wlanSecurityAttributes.dot11AuthAlgorithm {
            DOT11_AUTH_ALGO_80211_OPEN | DOT11_AUTH_ALGO_80211_SHARED_KEY => "None",
            DOT11_AUTH_ALGO_WPA | DOT11_AUTH_ALGO_WPA_PSK => "WPA",
            DOT11_AUTH_ALGO_RSNA => "WPA2 Enterprise",
            DOT11_AUTH_ALGO_RSNA_PSK => "WPA2 Personal",
            DOT11_AUTH_ALGO_WPA3_SAE => "WPA3 Personal",
            DOT11_AUTH_ALGO_OWE => "Enhanced Open",
            _ => "WPA3 Enterprise",
        }
        .into(),
        kind: [(dot11_phy_type_eht, 7), (dot11_phy_type_he, 6), (dot11_phy_type_vht, 5), (dot11_phy_type_ht, 4)]
            .iter()
            .find(|k| k.0 == q.dot11PhyType)
            .map_or("Wi-Fi".into(), |k| format!("Wi-Fi {}", k.1)),
    })
}

fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c => o.push(c),
        }
    }
    o
}

/// What Windows is to remember about a network.
fn profile(n: &Net, password: &str) -> String {
    let (auth, cipher) = match n.kind {
        Kind::Open => ("open", "none"),
        Kind::Password { new: true } => ("WPA3SAE", "AES"),
        _ => ("WPA2PSK", "AES"),
    };
    let key = if n.kind == Kind::Open {
        String::new()
    } else {
        format!(
            "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escape(password)
        )
    };
    let hex: String = n.ssid.iter().map(|b| format!("{b:02X}")).collect();
    let name = escape(&n.name);
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name>\
         <SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType>\
         <connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication>\
         <encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
    )
}

unsafe extern "system" fn told(d: *mut L2_NOTIFICATION_DATA, tx: *mut core::ffi::c_void) {
    let (d, tx) = (&*d, &*(tx as *const Sender<std::result::Result<(), u32>>));
    let complete = d.NotificationCode == wlan_notification_acm_connection_complete.0 as u32;
    let failed = d.NotificationCode == wlan_notification_acm_connection_attempt_fail.0 as u32;
    if d.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM && (complete || failed) && !d.pData.is_null() {
        let why = (*(d.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA)).wlanReasonCode;
        let _ = tx.send(if complete && why == 0 { Ok(()) } else { Err(why) });
    }
}

/// Join a network, and wait to see whether that worked. Takes up to a quarter of a minute.
pub fn join(n: &Net, password: Option<&str>) -> std::result::Result<(), String> {
    let c = Client::new().ok_or("There is no Wi-Fi.")?;
    let (tx, rx) = channel::<std::result::Result<(), u32>>();
    let tx = Box::new(tx);
    let name = HSTRING::from(n.name.as_str());
    let fresh = !n.known;
    unsafe {
        if let Some(p) = password.or(fresh.then_some("")) {
            let (xml, mut why) = (HSTRING::from(profile(n, p)), 0);
            let r = WlanSetProfile(c.0, &c.1, 0, PCWSTR(xml.as_ptr()), PCWSTR::null(), true.into(), NIL, &mut why);
            if r != 0 {
                return Err(if why != 0 { reason(why) } else { format!("Windows did not take it ({r}).") });
            }
        }
        WlanRegisterNotification(
            c.0,
            WLAN_NOTIFICATION_SOURCE_ACM.0,
            true.into(),
            Some(told),
            &*tx as *const _ as _,
            NIL,
            std::ptr::null_mut(),
        );
        let p = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        let r = WlanConnect(c.0, &c.1, &p, NIL);
        let end = Instant::now() + Duration::from_secs(15);
        let out = if r != 0 {
            Err(format!("Windows could not begin ({r})."))
        } else {
            rx.recv_timeout(end - Instant::now()).map_or(Err("It took too long.".into()), |r| r.map_err(reason))
        };
        // Nothing may be told any more once the channel is gone.
        WlanRegisterNotification(c.0, WLAN_NOTIFICATION_SOURCE_NONE.0, true.into(), None, NIL, NIL, std::ptr::null_mut());
        if out.is_err() && fresh {
            WlanDeleteProfile(c.0, &c.1, PCWSTR(name.as_ptr()), NIL);
        }
        out
    }
}

fn reason(code: u32) -> String {
    let mut b = [0u16; 512];
    unsafe { WlanReasonCodeToString(code, b.len() as u32, b.as_mut_ptr(), NIL) };
    let s = from_wide(&b);
    // What goes wrong far more often than anything else deserves plain words.
    match code {
        WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED
        | WLAN_REASON_CODE_MSMSEC_KEY_START_TIMEOUT
        | WLAN_REASON_CODE_MSMSEC_KEY_SUCCESS_TIMEOUT
        | WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_LENGTH
        | WLAN_REASON_CODE_MSMSEC_PROFILE_PASSPHRASE_CHAR
        | WLAN_REASON_CODE_MSMSEC_PROFILE_KEYMATERIAL_CHAR => "The password is not right.".into(),
        _ if s.is_empty() => format!("It did not work ({code})."),
        _ => s,
    }
}

pub fn leave() {
    if let Some(c) = Client::new() {
        unsafe { WlanDisconnect(c.0, &c.1, NIL) };
    }
}

pub fn forget(name: &str) -> bool {
    Client::new().is_some_and(|c| unsafe { WlanDeleteProfile(c.0, &c.1, PCWSTR(HSTRING::from(name).as_ptr()), NIL) == 0 })
}

/// A network that Windows remembers, and whether it joins it by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub name: String,
    pub auto: bool,
}

pub fn saved() -> Vec<Saved> {
    let Some(c) = Client::new() else { return vec![] };
    let mut out = vec![];
    unsafe {
        let mut p = std::ptr::null_mut();
        if WlanGetProfileList(c.0, &c.1, NIL, &mut p) != 0 {
            return out;
        }
        for q in std::slice::from_raw_parts((*p).ProfileInfo.as_ptr(), (*p).dwNumberOfItems as usize) {
            let name = from_wide(&q.strProfileName);
            let auto = xml_of(&c, &name).is_none_or(|x| !x.contains("<connectionMode>manual"));
            out.push(Saved { name, auto });
        }
        WlanFreeMemory(p as _);
    }
    out
}

fn xml_of(c: &Client, name: &str) -> Option<String> {
    unsafe {
        let mut p = PWSTR::null();
        (WlanGetProfile(c.0, &c.1, PCWSTR(HSTRING::from(name).as_ptr()), NIL, &mut p, std::ptr::null_mut(), std::ptr::null_mut()) == 0)
            .then_some(())?;
        let s = p.to_string().ok();
        WlanFreeMemory(p.0 as _);
        s
    }
}

pub fn set_auto(name: &str, on: bool) -> bool {
    let Some(c) = Client::new() else { return false };
    let Some(x) = xml_of(&c, name) else { return false };
    let (from, to) = if on { ("manual", "auto") } else { ("auto", "manual") };
    let w = wide(&x.replace(&format!("<connectionMode>{from}"), &format!("<connectionMode>{to}")));
    let mut why = 0;
    unsafe { WlanSetProfile(c.0, &c.1, 0, PCWSTR(w.as_ptr()), PCWSTR::null(), true.into(), NIL, &mut why) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_remembered_is_proper_xml() {
        let n = Net {
            name: "Tom & Jo <5G>".into(),
            ssid: b"Tom & Jo <5G>".to_vec(),
            signal: 50,
            kind: Kind::Password { new: false },
            known: false,
            joined: false,
        };
        let x = profile(&n, "a\"b<c>&d");
        assert!(x.contains("<name>Tom &amp; Jo &lt;5G&gt;</name>"));
        assert!(x.contains("<keyMaterial>a&quot;b&lt;c&gt;&amp;d</keyMaterial>"));
        assert!(x.contains("<hex>546F6D2026"));
        assert!(!profile(&Net { kind: Kind::Open, ..n }, "").contains("sharedKey"));
    }
}
