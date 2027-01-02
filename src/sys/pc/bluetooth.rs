//! Bluetooth devices: those that this PC knows, and those around that it could be paired with.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows_collections::IIterable;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Keys,
    Mouse,
    Phone,
    Computer,
    Game,
    Other,
}

const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const CATEGORY: &str = "System.Devices.Aep.Category";

fn kind(words: &[String], name: &str) -> Kind {
    let all = format!("{} {name}", words.join(" ")).to_lowercase();
    let has = |v: &[&str]| v.iter().any(|s| all.contains(s));
    if has(&["audio", "headphone", "headset", "speaker", "earbud", "buds", "airpods"]) {
        Kind::Audio
    } else if has(&["keyboard"]) {
        Kind::Keys
    } else if has(&["mouse", "trackpad", "mice"]) {
        Kind::Mouse
    } else if has(&["gaming", "game", "controller"]) {
        Kind::Game
    } else if has(&["phone"]) {
        Kind::Phone
    } else if has(&["computer", "laptop", "desktop"]) {
        Kind::Computer
    } else {
        Kind::Other
    }
}

fn wanted() -> IIterable<HSTRING> {
    vec![HSTRING::from(CONNECTED), HSTRING::from(CATEGORY)].into()
}

fn describe(d: &DeviceInformation) -> Result<Device> {
    let (name, p) = (d.Name()?.to_string(), d.Properties()?);
    let connected = p.Lookup(&HSTRING::from(CONNECTED)).and_then(|v| v.cast::<IPropertyValue>()?.GetBoolean()).unwrap_or(false);
    let words = p.Lookup(&HSTRING::from(CATEGORY)).ok().and_then(words).unwrap_or_default();
    Ok(Device { id: d.Id()?.to_string(), kind: kind(&words, &name), name, connected })
}

pub fn paired() -> Vec<Device> {
    let run = || -> Result<Vec<Device>> {
        let mut out: Vec<Device> = vec![];
        for aqs in [BluetoothDevice::GetDeviceSelectorFromPairingState(true)?, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?]
        {
            let kind = DeviceInformationKind::AssociationEndpoint;
            for d in DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&aqs, &wanted(), kind)?.join()? {
                let d = describe(&d)?;
                // Many a device speaks both kinds of Bluetooth, and is there twice.
                match out.iter_mut().find(|o| o.name == d.name) {
                    Some(o) => o.connected |= d.connected,
                    None => out.push(d),
                }
            }
        }
        out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
        Ok(out)
    };
    run().unwrap_or_default()
}

fn words(v: IInspectable) -> Option<Vec<String>> {
    let mut a = Array::<HSTRING>::new();
    v.cast::<IPropertyValue>().ok()?.GetStringArray(&mut a).ok()?;
    Some(a.iter().map(|s| s.to_string()).collect())
}

// ---- Pairing -------------------------------------------------------------------------------------

/// Looks for devices that wait to be paired, as long as it exists.
pub struct Search {
    watchers: Vec<DeviceWatcher>,
    found: Arc<Mutex<Vec<DeviceInformation>>>,
    over: Arc<AtomicBool>,
}

impl Search {
    /// `tell` whenever there may be one more, or one less.
    pub fn start(tell: impl Fn() + Send + Sync + 'static) -> Option<Search> {
        let (found, tell, over) = (Arc::new(Mutex::new(vec![])), Arc::new(tell), Arc::new(AtomicBool::new(false)));
        let run = |aqs: HSTRING| -> Result<DeviceWatcher> {
            let w = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
                &aqs,
                &wanted(),
                DeviceInformationKind::AssociationEndpoint,
            )?;
            let (to, say) = (found.clone(), tell.clone());
            w.Added(&TypedEventHandler::new(move |_, d: Ref<DeviceInformation>| {
                let Some(d) = d.as_ref() else { return Ok(()) };
                let id = d.Id()?;
                let mut all: std::sync::MutexGuard<Vec<DeviceInformation>> = to.lock().unwrap();
                all.retain(|o| o.Id().as_ref() != Ok(&id));
                all.push(d.clone());
                drop(all);
                say();
                Ok(())
            }))?;
            // Much of what is known of one, such as its name, comes only a little later.
            let (to, say) = (found.clone(), tell.clone());
            w.Updated(&TypedEventHandler::new(move |_, d: Ref<DeviceInformationUpdate>| {
                let Some(d) = d.as_ref() else { return Ok(()) };
                let id = d.Id()?;
                let one = to.lock().unwrap().iter().find(|o| o.Id().as_ref() == Ok(&id)).cloned();
                if let Some(o) = one {
                    o.Update(d)?;
                    say();
                }
                Ok(())
            }))?;
            let (to, say) = (found.clone(), tell.clone());
            w.Removed(&TypedEventHandler::new(move |_, d: Ref<DeviceInformationUpdate>| {
                let Some(d) = d.as_ref() else { return Ok(()) };
                let id = d.Id()?;
                to.lock().unwrap().retain(|o| o.Id().as_ref() != Ok(&id));
                say();
                Ok(())
            }))?;
            // It looks around for half a minute, and then only when it is told to.
            w.EnumerationCompleted(&TypedEventHandler::new(|w: Ref<DeviceWatcher>, _| {
                if let Some(w) = w.as_ref() {
                    w.Stop()?;
                }
                Ok(())
            }))?;
            let over = over.clone();
            w.Stopped(&TypedEventHandler::new(move |w: Ref<DeviceWatcher>, _| {
                if let Some(w) = w.as_ref().filter(|_| !over.load(Relaxed)) {
                    w.Start()?;
                }
                Ok(())
            }))?;
            w.Start()?;
            Ok(w)
        };
        let all = [BluetoothDevice::GetDeviceSelectorFromPairingState(false), BluetoothLEDevice::GetDeviceSelectorFromPairingState(false)];
        let watchers: Vec<DeviceWatcher> =
            all.into_iter().flatten().filter_map(|a| run(a).inspect_err(|e| crate::log!("nobody looks for devices: {e}")).ok()).collect();
        (!watchers.is_empty()).then_some(Search { watchers, found, over })
    }

    pub fn found(&self) -> Vec<Device> {
        let all = self.found.lock().unwrap().clone();
        let mut out: Vec<Device> = vec![];
        for d in &all {
            let can = d.Pairing().and_then(|p| Ok((p.CanPair()?, p.IsPaired()?)));
            let Ok(one) = describe(d) else { continue };
            if crate::log::verbose() {
                crate::log!("found {one:?}, pairing {can:?}");
            }
            // Many only broadcast something, and have no name. Others speak both kinds of Bluetooth.
            let nameless = one.name.is_empty() || one.name.starts_with("Bluetooth ");
            if can.is_ok_and(|c| !c.1) && !nameless && !out.iter().any(|o| o.name == one.name) {
                out.push(one);
            }
        }
        out.sort_by_key(|d| d.name.to_lowercase());
        out
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        // They would begin again by themselves otherwise.
        self.over.store(true, Relaxed);
        for w in &self.watchers {
            let _ = w.Stop();
        }
    }
}

/// What a device wants to know before it lets itself be paired.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Whether it shows the same number.
    Same(String),
    /// Nothing, but this has to be typed on it.
    Type(String),
    /// The number that it shows, or that is printed on it.
    Number,
}

/// Pair with a device. `ask` has to answer its question, if it has any: with nothing for no.
pub fn pair(id: &str, ask: impl Fn(Question) -> Option<String> + Send + Sync + 'static) -> std::result::Result<(), String> {
    let run = || -> Result<DevicePairingResultStatus> {
        let d = DeviceInformation::CreateFromIdAsync(&HSTRING::from(id))?.join()?;
        let c = d.Pairing()?.Custom()?;
        let token = c.PairingRequested(&TypedEventHandler::new(move |_, e: Ref<DevicePairingRequestedEventArgs>| {
            let Some(e) = e.as_ref() else { return Ok(()) };
            let pin = || e.Pin().map(|p| p.to_string()).unwrap_or_default();
            match e.PairingKind()? {
                DevicePairingKinds::ConfirmOnly => e.Accept()?,
                DevicePairingKinds::DisplayPin => {
                    ask(Question::Type(pin()));
                    e.Accept()?;
                }
                DevicePairingKinds::ConfirmPinMatch if ask(Question::Same(pin())).is_some() => e.Accept()?,
                DevicePairingKinds::ProvidePin => {
                    if let Some(p) = ask(Question::Number) {
                        e.AcceptWithPin(&HSTRING::from(p))?;
                    }
                }
                _ => {}
            }
            Ok(())
        }))?;
        let kinds = DevicePairingKinds::ConfirmOnly
            | DevicePairingKinds::DisplayPin
            | DevicePairingKinds::ConfirmPinMatch
            | DevicePairingKinds::ProvidePin;
        let r = c.PairAsync(kinds)?.join()?.Status();
        let _ = c.RemovePairingRequested(token);
        r
    };
    use DevicePairingResultStatus as S;
    Err(match run().map_err(|e| e.message())? {
        S::Paired | S::AlreadyPaired => return Ok(()),
        S::NotReadyToPair | S::NotPaired | S::ConnectionRejected => "It is not ready. Put it in pairing mode, and try again.",
        S::AuthenticationTimeout | S::AuthenticationFailure | S::InvalidCeremonyData => "The numbers did not match, or it took too long.",
        S::AuthenticationNotAllowed | S::AccessDenied => "This PC does not allow it.",
        S::PairingCanceled | S::RejectedByHandler => "",
        _ => "It did not work. Put it in pairing mode close to this PC, and try again.",
    }
    .into())
}

/// Forget a device. It has to be paired again to be used.
pub fn remove(id: &str) -> bool {
    let run = || -> Result<bool> {
        let d = DeviceInformation::CreateFromIdAsync(&HSTRING::from(id))?.join()?;
        Ok(d.Pairing()?.UnpairAsync()?.join()?.Status()? == DeviceUnpairingResultStatus::Unpaired)
    };
    run().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_told_from_words_or_from_the_name() {
        assert_eq!(kind(&["Audio.Headphone".into()], "WH-1000XM4"), Kind::Audio);
        assert_eq!(kind(&[], "Magic Mouse"), Kind::Mouse);
        assert_eq!(kind(&["Communication.Phone.Smart".into()], "Pixel"), Kind::Phone);
        assert_eq!(kind(&["Input.Gaming".into()], "Xbox Wireless Controller"), Kind::Game);
        assert_eq!(kind(&[], "Thing"), Kind::Other);
    }
}
