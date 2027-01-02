//! What Windows knows of AirPods, and can do with them by itself: which are paired and connected, where sound goes,
//! and what is broadcast around here.

use super::News;
use crate::logic::pods::beacon;
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Devices::Bluetooth::*;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_CLSID;

/// What Windows calls the control channel of a pair. It keeps one of these for each, with no driver for it.
const CHANNEL: &str = r"BTHENUM\{74EC2172-0BAD-4D01-8F77-997B2BE0722A}";
const HANDS_FREE: GUID = GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb);

/// A pair that has been paired with this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub address: u64,
    /// The model, by the number it has on the air. 0 if Windows did not read it.
    pub id: u16,
    pub name: String,
    pub up: bool,
}

/// The names of all devices of Windows' Bluetooth that begin like this.
fn devices(begin: &str) -> Vec<String> {
    let filter = HSTRING::from("BTHENUM");
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut n = 0;
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut n, &filter, flags) != CR_SUCCESS || n < 2 {
            return vec![];
        }
        // A few more, in case that something arrives in between.
        let mut b = vec![0u16; n as usize + 1024];
        if CM_Get_Device_ID_ListW(&filter, &mut b, flags) != CR_SUCCESS {
            return vec![];
        }
        let begin = begin.to_ascii_uppercase();
        b.split(|c| *c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .filter(|s| s.to_ascii_uppercase().starts_with(&begin))
            .collect()
    }
}

/// The address and the model in the name of such a device.
fn parts(id: &str) -> Option<(u64, u16)> {
    let id = id.to_ascii_uppercase();
    let address = id.rsplit(['\\', '&']).find_map(|p| {
        let (a, rest) = p.split_at_checked(12)?;
        (rest.starts_with("_C") || rest.is_empty()).then(|| u64::from_str_radix(a, 16).ok()).flatten()
    })?;
    let model = id.split("_VID&0001004C_PID&").nth(1).and_then(|m| u16::from_str_radix(m.get(..4)?, 16).ok());
    Some((address, model.unwrap_or(0)))
}

/// All pairs that this computer knows.
pub fn known() -> Vec<Known> {
    let mut out: Vec<Known> = vec![];
    for (address, id) in devices(CHANNEL).iter().filter_map(|d| parts(d)) {
        if out.iter().any(|k| k.address == address) {
            continue;
        }
        let (name, up) = look(address).map_or_else(Default::default, |d| (d.name.clone(), d.up));
        out.push(Known { address, id, name, up });
    }
    out.sort_by_key(|k| k.address);
    out
}

struct Looked {
    radio: HANDLE,
    info: BLUETOOTH_DEVICE_INFO,
    name: String,
    up: bool,
}

impl Drop for Looked {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.radio);
        }
    }
}

/// What the Bluetooth of this computer says of a device. With several adapters, the one that is connected counts.
fn look(address: u64) -> Option<Looked> {
    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
        let mut radio = HANDLE::default();
        let find = BluetoothFindFirstRadio(&params, &mut radio).ok()?;
        let mut best: Option<Looked> = None;
        loop {
            let mut info = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
            info.Address.Anonymous.ullLong = address;
            if BluetoothGetDeviceInfo(Some(radio), &mut info) == ERROR_SUCCESS.0 {
                let l = Looked { radio, name: crate::sys::win::from_wide(&info.szName), up: info.fConnected.as_bool(), info };
                if best.as_ref().is_none_or(|b| l.up && !b.up) {
                    best = Some(l);
                }
            } else {
                let _ = CloseHandle(radio);
            }
            if BluetoothFindNextRadio(find, &mut radio).is_err() {
                break;
            }
        }
        let _ = BluetoothFindRadioClose(find);
        best
    }
}

/// Which device its endpoints for sound belong to.
fn container(address: u64) -> Option<GUID> {
    devices(&format!(r"BTHENUM\DEV_{address:012X}\")).iter().find_map(|d| unsafe {
        let (id, mut node) = (HSTRING::from(d), 0);
        if CM_Locate_DevNodeW(&mut node, &id, CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
        let (mut g, mut kind, mut n) = (GUID::zeroed(), DEVPROPTYPE(0), size_of::<GUID>() as u32);
        let r = CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_ContainerId, &mut kind, Some(&mut g as *mut _ as *mut u8), &mut n, 0);
        (r == CR_SUCCESS && kind == DEVPROP_TYPE_GUID && g != GUID::zeroed()).then_some(g)
    })
}

// ---- Sound -------------------------------------------------------------------------------------------

fn sounds() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn owner(d: &IMMDevice) -> Option<GUID> {
    unsafe {
        let mut v = d.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_Device_ContainerId).ok()?;
        let a = &v.Anonymous.Anonymous;
        let g = (a.vt == VT_CLSID && !a.Anonymous.puuid.is_null()).then(|| *a.Anonymous.puuid);
        let _ = PropVariantClear(&mut v);
        g
    }
}

/// Its endpoints for sound that are in one of these states, and the driver behind each.
fn endpoints(address: u64, flow: EDataFlow, state: DEVICE_STATE) -> Vec<(IMMDevice, String)> {
    let run = || -> Result<Vec<(IMMDevice, String)>> {
        let Some(mine) = container(address) else { return Ok(vec![]) };
        let mut out = vec![];
        unsafe {
            let all = sounds()?.EnumAudioEndpoints(flow, state)?;
            for i in 0..all.GetCount()? {
                let d = all.Item(i)?;
                if owner(&d) != Some(mine) {
                    continue;
                }
                let behind = || -> Result<String> {
                    let p = d.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetDeviceIdConnectedTo()?;
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as _));
                    Ok(s)
                };
                let driver = behind().unwrap_or_default();
                out.push((d, driver));
            }
        }
        Ok(out)
    };
    run().unwrap_or_default()
}

const HERE: DEVICE_STATE = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0);

/// Have Windows connect its sound, or let go of it. It answers at once, and does it afterwards.
pub fn connect(address: u64, on: bool) -> std::result::Result<(), String> {
    let mut drivers: Vec<String> = endpoints(address, eAll, HERE).into_iter().map(|e| e.1).filter(|d| !d.is_empty()).collect();
    drivers.sort();
    drivers.dedup();
    let what = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
    let ask = |d: &String| -> Result<()> {
        unsafe {
            let c: IKsControl = sounds()?.GetDevice(&HSTRING::from(d))?.Activate(CLSCTX_ALL, None)?;
            let mut k = KSIDENTIFIER::default();
            k.Anonymous.Anonymous = KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: what.0 as u32, Flags: KSPROPERTY_TYPE_GET };
            let mut n = 0;
            c.KsProperty(&k, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)
        }
    };
    let all: Vec<Result<()>> = drivers.iter().map(ask).collect();
    if all.is_empty() {
        return Err("Windows has no sound device for them".into());
    }
    if all.iter().any(|r| r.is_ok()) {
        return Ok(());
    }
    Err(all.into_iter().find_map(|r| r.err()).map_or_else(String::new, |e| e.message()))
}

/// The sound of this computer goes there.
pub fn is_output(address: u64) -> bool {
    let run = || -> Result<bool> {
        let d = unsafe { sounds()?.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
        Ok(owner(&d).is_some_and(|o| container(address) == Some(o)))
    };
    run().unwrap_or(false)
}

/// Where music goes that is meant for them, if they are connected.
pub fn music(address: u64) -> Option<IMMDevice> {
    let all = endpoints(address, eRender, DEVICE_STATE_ACTIVE);
    // There can be another one, for calls.
    let best = all.iter().position(|e| !for_calls(&e.1)).unwrap_or(0);
    all.into_iter().nth(best).map(|e| e.0)
}

fn for_calls(driver: &str) -> bool {
    driver.to_ascii_lowercase().contains("bthhfenum")
}

/// A program uses them in the way that Windows has for calls.
pub fn calling(address: u64) -> bool {
    let used = |d: &IMMDevice| -> Result<bool> {
        unsafe {
            let all = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
            for i in 0..all.GetCount()? {
                if all.GetSession(i)?.GetState()? == AudioSessionStateActive {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    };
    let all = endpoints(address, eAll, DEVICE_STATE_ACTIVE);
    all.iter().filter(|e| for_calls(&e.1)).any(|e| used(&e.0).unwrap_or(false))
}

/// Send the sound of this computer there, if it is connected.
pub fn make_output(address: u64) -> bool {
    let id = music(address).and_then(|d| unsafe {
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    });
    id.is_some_and(|i| crate::sys::pc::sound::choose(&i))
}

/// The volume of this computer, and a way to change it.
pub fn volume(set: Option<f32>) -> Option<f32> {
    unsafe {
        let d = sounds().ok()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None).ok()?;
        if let Some(s) = set {
            v.SetMasterVolumeLevelScalar(s.clamp(0.0, 1.0), std::ptr::null()).ok()?;
        }
        v.GetMasterVolumeLevelScalar().ok()
    }
}

/// Whether Windows uses them for calls in its own way, for which the sound has to get worse.
pub fn hands_free(address: u64) -> Option<bool> {
    let d = look(address)?;
    let mut all = [GUID::zeroed(); 64];
    let mut n = all.len() as u32;
    match unsafe { BluetoothEnumerateInstalledServices(Some(d.radio), &d.info, &mut n, Some(all.as_mut_ptr())) } {
        0 => Some(all[..n as usize].contains(&HANDS_FREE)),
        e if e == ERROR_NOT_FOUND.0 => Some(false),
        _ => None,
    }
}

/// Let Windows use them for calls or not. It takes a few seconds.
pub fn set_hands_free(address: u64, on: bool) -> bool {
    if hands_free(address) == Some(on) {
        return true;
    }
    let Some(d) = look(address) else { return false };
    let r = unsafe {
        BluetoothSetServiceState(Some(d.radio), &d.info, &HANDS_FREE, if on { BLUETOOTH_SERVICE_ENABLE } else { BLUETOOTH_SERVICE_DISABLE })
    };
    // It complains if somebody else was faster.
    let done = r == 0 || hands_free(address) == Some(on);
    if !done {
        crate::log!("pods: calls through Windows could not be switched {}: {r:#x}", if on { "on" } else { "off" });
    }
    done
}

/// Have Windows forget a pair. It has to be paired again to be used.
pub fn forget(address: u64) -> bool {
    let b = BLUETOOTH_ADDRESS { Anonymous: BLUETOOTH_ADDRESS_0 { ullLong: address } };
    unsafe { BluetoothRemoveDevice(&b) == 0 }
}

// ---- Changes ------------------------------------------------------------------------------------------

/// Tells when a pair is paired or removed.
pub struct Watch {
    handle: HCMNOTIFICATION,
    tx: *mut Sender<News>,
}

// It is only a number to Windows, and only used to give it back.
unsafe impl Send for Watch {}

unsafe extern "system" fn changed(
    _: HCMNOTIFICATION,
    context: *const std::ffi::c_void,
    _: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    size: u32,
) -> u32 {
    // The name of the device follows after the kind of this message.
    const AT: usize = 8;
    if size as usize > AT {
        let name = std::slice::from_raw_parts((data as *const u8).add(AT) as *const u16, (size as usize - AT) / 2);
        let begin: Vec<u16> = CHANNEL.encode_utf16().collect();
        let same = |(a, b): (&u16, &u16)| a | 0x20 == b | 0x20;
        if name.len() >= begin.len() && name.iter().zip(&begin).all(same) {
            let _ = (*(context as *const Sender<News>)).send(News::Devices);
        }
    }
    0
}

impl Watch {
    pub fn new(tx: Sender<News>) -> Option<Watch> {
        let tx = Box::into_raw(Box::new(tx));
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE,
            ..Default::default()
        };
        let mut handle = HCMNOTIFICATION::default();
        let r = unsafe { CM_Register_Notification(&filter, Some(tx as _), Some(changed), &mut handle) };
        let w = Watch { handle, tx };
        if r != CR_SUCCESS {
            crate::log!("pods: Windows does not tell of new devices ({})", r.0);
            return None;
        }
        Some(w)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_invalid() {
                // Afterwards nobody is in there any more.
                CM_Unregister_Notification(self.handle);
            }
            drop(Box::from_raw(self.tx));
        }
    }
}

/// Tells when a pair is connected and when not.
pub struct Line {
    device: BluetoothDevice,
    token: i64,
}

impl Line {
    pub fn new(address: u64, tx: Sender<News>) -> Result<Line> {
        let device = BluetoothDevice::FromBluetoothAddressAsync(address)?.join()?;
        let told = TypedEventHandler::new(move |d: Ref<BluetoothDevice>, _| {
            if let Some(d) = d.as_ref() {
                let _ = tx.send(News::Up(address, d.ConnectionStatus()? == BluetoothConnectionStatus::Connected));
            }
            Ok(())
        });
        let token = device.ConnectionStatusChanged(&told)?;
        Ok(Line { device, token })
    }

    pub fn up(&self) -> bool {
        self.device.ConnectionStatus() == Ok(BluetoothConnectionStatus::Connected)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.device.RemoveConnectionStatusChanged(self.token);
        let _ = self.device.Close();
    }
}

/// Listens to what AirPods around here broadcast.
pub struct Ear {
    watcher: BluetoothLEAdvertisementWatcher,
}

const APPLE: u16 = 0x004C;

impl Ear {
    pub fn new(tx: Sender<News>) -> Result<Ear> {
        let watcher = BluetoothLEAdvertisementWatcher::new()?;
        // Only listening, without asking anybody for more.
        watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
        let w = DataWriter::new()?;
        w.WriteBytes(&[0x4C, 0, 0x07, 0x19])?;
        let pattern = BluetoothLEAdvertisementBytePattern::Create(0xFF, 0, &w.DetachBuffer()?)?;
        watcher.AdvertisementFilter()?.BytePatterns()?.Append(&pattern)?;
        let out = tx.clone();
        watcher.Received(&TypedEventHandler::new(move |_, e: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            let Some(e) = e.as_ref() else { return Ok(()) };
            let (address, strength) = (e.BluetoothAddress()?, e.RawSignalStrengthInDBm()?);
            let random = e.BluetoothAddressType().is_ok_and(|t| t == BluetoothAddressType::Random);
            for m in e.Advertisement()?.ManufacturerData()? {
                if m.CompanyId()? != APPLE {
                    continue;
                }
                let b = m.Data()?;
                let mut data = vec![0; b.Length()? as usize];
                DataReader::FromBuffer(&b)?.ReadBytes(&mut data)?;
                // This is how it says that somebody has not been heard for a while.
                if strength > -127 && beacon::is_one(address, random, &data) {
                    let _ = out.send(News::Heard { address, strength, data });
                }
            }
            Ok(())
        }))?;
        watcher.Stopped(&TypedEventHandler::new(move |_, e: Ref<BluetoothLEAdvertisementWatcherStoppedEventArgs>| {
            if let Some(e) = e.as_ref() {
                let _ = tx.send(News::Deaf(format!("{:?}", e.Error()?)));
            }
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Ear { watcher })
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

// ---- Music ---------------------------------------------------------------------------------------------

use windows::Media::Control::GlobalSystemMediaTransportControlsSession as Player;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Players;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playing;

fn players() -> Vec<Player> {
    let run = || -> Result<Vec<Player>> { Ok(Players::RequestAsync()?.join()?.GetSessions()?.into_iter().collect()) };
    run().unwrap_or_default()
}

fn state(p: &Player) -> Option<Playing> {
    p.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}

/// Pause everything that plays. Returns what that was.
pub fn pause() -> Vec<Player> {
    let plays = |p: &Player| state(p) == Some(Playing::Playing);
    let stop = |p: &Player| p.TryPauseAsync().and_then(|a| a.join()).unwrap_or(false);
    players().into_iter().filter(plays).filter(stop).collect()
}

/// Have these go on, unless something else plays by now.
pub fn resume(v: &[Player]) {
    if players().iter().any(|p| state(p) == Some(Playing::Playing)) {
        return;
    }
    for p in v.iter().filter(|p| state(p) == Some(Playing::Paused)) {
        let _ = p.TryPlayAsync().and_then(|a| a.join());
    }
}

/// The name that Windows shows for a pair, which it read when they were paired.
pub fn name(address: u64) -> Option<String> {
    look(address).map(|d| d.name.clone()).filter(|n| !n.is_empty())
}

/// Tells when Bluetooth is switched on and off.
pub struct Radio {
    radio: windows::Devices::Radios::Radio,
    token: i64,
}

impl Radio {
    pub fn new(tx: Sender<News>) -> Option<Radio> {
        use windows::Devices::Radios::{Radio as One, RadioKind};
        let run = || -> Result<Option<Radio>> {
            let all = One::GetRadiosAsync()?.join()?;
            let Some(radio) = all.into_iter().find(|r| r.Kind() == Ok(RadioKind::Bluetooth)) else { return Ok(None) };
            let token = radio.StateChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.send(News::Radio);
                Ok(())
            }))?;
            Ok(Some(Radio { radio, token }))
        };
        run().ok().flatten()
    }

    pub fn on(&self) -> bool {
        self.radio.State() == Ok(windows::Devices::Radios::RadioState::On)
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.radio.RemoveStateChanged(self.token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_devices() {
        let id = r"BTHENUM\{74ec2172-0bad-4d01-8f77-997b2be0722a}_VID&0001004c_PID&2024\7&1a2b3c4d&0&A0B1C2D3E4F5_C00000000";
        assert_eq!(parts(id), Some((0xA0B1_C2D3_E4F5, 0x2024)));
        let id = r"BTHENUM\{74EC2172-0BAD-4D01-8F77-997B2BE0722A}_LOCALMFG&0002\7&1&0&A0B1C2D3E4F5_C00000000";
        assert_eq!(parts(id), Some((0xA0B1_C2D3_E4F5, 0)));
        assert_eq!(parts(r"BTHENUM\{74EC2172-0BAD-4D01-8F77-997B2BE0722A}_LOCALMFG&0002\7&1&0&xyz"), None);
    }
}
