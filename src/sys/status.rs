//! System status for the menu bar and Control Center. Everything here is pushed to us by
//! Windows; nothing polls.

use super::win::*;
use super::work::Reply;
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Win32::Devices::FunctionDiscovery::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub seconds_left: Option<u32>,
}

pub fn battery() -> Battery {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return Battery::default();
    }
    Battery {
        present: s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 && s.BatteryLifePercent <= 100,
        percent: s.BatteryLifePercent.min(100),
        charging: s.BatteryFlag != 255 && s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        saver: s.SystemStatusFlag == 1,
        seconds_left: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub online: bool,
    pub wifi: bool,
    /// 0..=5 for wireless connections.
    pub bars: u8,
    pub name: String,
}

/// Uses the connectivity API, which does not need the location permission that the lower-level
/// Wi-Fi API asks for.
pub fn network() -> Network {
    use windows::Networking::Connectivity::*;
    let read = || -> Result<Network> {
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        let wifi = p.IsWlanConnectionProfile().unwrap_or(false);
        Ok(Network {
            online: true,
            wifi,
            bars: if wifi { p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4) } else { 0 },
            name: p.ProfileName().map(|n| n.to_string()).unwrap_or_default(),
        })
    };
    read().unwrap_or_default()
}

pub fn watch_network(tx: Sender<Reply>, core: isize) {
    use windows::Networking::Connectivity::*;
    let h = NetworkStatusChangedEventHandler::new(move |_| {
        let _ = tx.send(Reply::NetworkChanged);
        super::core::wake(core);
        Ok(())
    });
    if let Err(e) = NetworkInformation::NetworkStatusChanged(&h) {
        crate::log!("network events unavailable: {e}");
    }
}

// ---- Audio ------------------------------------------------------------------------------------

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeSink(Sender<Reply>, isize);

impl IAudioEndpointVolumeCallback_Impl for VolumeSink_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Reply::AudioChanged);
        super::core::wake(self.1);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceSink(Sender<Reply>, isize);

impl IMMNotificationClient_Impl for DeviceSink_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Reply::AudioDeviceChanged);
            super::core::wake(self.1);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &windows::Win32::Foundation::PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct Audio {
    en: IMMDeviceEnumerator,
    vol: Option<IAudioEndpointVolume>,
    vol_sink: IAudioEndpointVolumeCallback,
    dev_sink: IMMNotificationClient,
    pub device: String,
}

impl Audio {
    pub fn new(tx: Sender<Reply>, core: isize) -> Result<Audio> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev_sink: IMMNotificationClient = DeviceSink(tx.clone(), core).into();
            let _ = en.RegisterEndpointNotificationCallback(&dev_sink);
            let mut a = Audio { en, vol: None, vol_sink: VolumeSink(tx, core).into(), dev_sink, device: String::new() };
            a.rebind();
            Ok(a)
        }
    }

    /// Follow the default output device.
    pub fn rebind(&mut self) {
        unsafe {
            if let Some(v) = self.vol.take() {
                let _ = v.UnregisterControlChangeNotify(&self.vol_sink);
            }
            self.device.clear();
            let Ok(d) = self.en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return };
            if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                let _ = v.RegisterControlChangeNotify(&self.vol_sink);
                self.vol = Some(v);
            }
            if let Ok(st) = d.OpenPropertyStore(STGM_READ) {
                if let Ok(v) = st.GetValue(&PKEY_Device_DeviceDesc) {
                    self.device = v.to_string();
                }
            }
        }
    }

    /// (level 0..1, muted), or `None` without an output device.
    pub fn get(&self) -> Option<(f32, bool)> {
        unsafe {
            let v = self.vol.as_ref()?;
            Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool()))
        }
    }

    pub fn set(&self, level: f32) {
        if let Some(v) = &self.vol {
            unsafe {
                let _ = v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
                if level > 0.0 {
                    let _ = v.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let (Some(v), Some((_, m))) = (&self.vol, self.get()) {
            unsafe {
                let _ = v.SetMute(!m, std::ptr::null());
            }
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            if let Some(v) = &self.vol {
                let _ = v.UnregisterControlChangeNotify(&self.vol_sink);
            }
            let _ = self.en.UnregisterEndpointNotificationCallback(&self.dev_sink);
        }
    }
}

// ---- Theme ------------------------------------------------------------------------------------

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub fn system_dark() -> bool {
    super::reg::read_dword(super::reg::Root::User, PERSONALIZE, "AppsUseLightTheme") == Some(0)
}

/// Switch Windows and its apps between light and dark, exactly as Settings does.
pub fn set_system_dark(dark: bool) {
    let v = !dark as u32;
    super::reg::write_dword(PERSONALIZE, "AppsUseLightTheme", v);
    super::reg::write_dword(PERSONALIZE, "SystemUsesLightTheme", v);
    use windows::Win32::UI::WindowsAndMessaging::*;
    std::thread::spawn(|| unsafe {
        let s = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(s.0 as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    });
}

/// The Windows accent colour as 0xRRGGBB.
pub fn system_accent() -> Option<u32> {
    let v = super::reg::read_dword(super::reg::Root::User, r"Software\Microsoft\Windows\DWM", "AccentColor")?;
    Some((v & 0xff) << 16 | (v & 0xff00) | (v >> 16) & 0xff)
}

/// Whether the user asked Windows to avoid animation or transparency.
pub fn wants_less_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    !on.as_bool()
}

/// A program is reading the screen aloud, or making it larger, and needs windows it can look into.
pub fn screen_reader() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut on = BOOL(0);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

pub fn os_name() -> String {
    let b = os_build();
    let ver = super::reg::read_string(super::reg::Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "DisplayVersion")
        .unwrap_or_default();
    format!("{} {ver}", if b >= 22000 { "Windows 11" } else { "Windows 10" }).trim().to_string()
}
