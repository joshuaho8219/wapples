//! Bluetooth devices that this PC knows.

use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::IPropertyValue;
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

pub fn paired() -> Vec<Device> {
    let run = || -> Result<Vec<Device>> {
        let mut out: Vec<Device> = vec![];
        let wanted = || IIterable::<HSTRING>::from(vec![HSTRING::from(CONNECTED), HSTRING::from(CATEGORY)]);
        for aqs in [BluetoothDevice::GetDeviceSelectorFromPairingState(true)?, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?]
        {
            for d in DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&aqs, &wanted())?.join()? {
                let name = d.Name()?.to_string();
                let p = d.Properties()?;
                let on = p.Lookup(&HSTRING::from(CONNECTED)).and_then(|v| v.cast::<IPropertyValue>()?.GetBoolean()).unwrap_or(false);
                let words = p.Lookup(&HSTRING::from(CATEGORY)).ok().and_then(words).unwrap_or_default();
                // Many a device speaks both kinds of Bluetooth, and is there twice.
                match out.iter_mut().find(|o| o.name == name) {
                    Some(o) => o.connected |= on,
                    None => out.push(Device { id: d.Id()?.to_string(), kind: kind(&words, &name), name, connected: on }),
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
