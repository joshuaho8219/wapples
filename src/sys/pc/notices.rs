//! Notifications, and which apps may show them.

use crate::sys::reg::{self, Root};

const ALL: &str = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications";
const EACH: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";

#[derive(Clone, Debug, PartialEq)]
pub struct Sender {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub sound: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notices {
    pub on: bool,
    pub sound: bool,
    /// Shown while the screen is locked.
    pub locked: bool,
    pub senders: Vec<Sender>,
}

fn is(key: &str, name: &str) -> bool {
    reg::read_dword(Root::User, key, name) != Some(0)
}

pub fn notices() -> Notices {
    let senders = reg::subkeys(Root::User, EACH).into_iter().filter_map(|id| {
        let key = format!(r"{EACH}\{id}");
        let name = name_of(&id)?;
        Some(Sender { on: is(&key, "Enabled"), sound: reg::read_string(Root::User, &key, "SoundFile").as_deref() != Some(""), name, id })
    });
    let mut senders: Vec<Sender> = senders.collect();
    senders.sort_by_key(|s| s.name.to_lowercase());
    senders.dedup_by(|a, b| a.name == b.name);
    Notices {
        on: is(ALL, "ToastEnabled"),
        sound: is(EACH, "NOC_GLOBAL_SETTING_ALLOW_NOTIFICATION_SOUND"),
        locked: is(EACH, "NOC_GLOBAL_SETTING_ALLOW_TOASTS_ABOVE_LOCK"),
        senders,
    }
}

/// What an app is called. Parts of Windows that are no apps go by names nobody knows, and are left out.
fn name_of(id: &str) -> Option<String> {
    let app = crate::sys::folder::item(&format!(r"shell:AppsFolder\{id}")).ok();
    let shown = app.and_then(|i| unsafe {
        use windows::Win32::UI::Shell::SIGDN_NORMALDISPLAY;
        i.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| crate::sys::shell::take(p))
    });
    let named = || {
        // Programs that are not in the Start menu can say what they are called here.
        let s = reg::read_string(Root::Classes, &format!(r"AppUserModelId\{id}"), "DisplayName")?;
        (!s.is_empty() && !s.starts_with("ms-resource") && !s.starts_with('@')).then_some(s)
    };
    shown.filter(|s| !s.is_empty() && !s.contains('!') && s != id).or_else(named)
}

pub fn set_all(on: bool) {
    reg::write_dword(ALL, "ToastEnabled", on as u32);
}

pub fn set_sound(on: bool) {
    reg::write_dword(EACH, "NOC_GLOBAL_SETTING_ALLOW_NOTIFICATION_SOUND", on as u32);
}

pub fn set_locked(on: bool) {
    reg::write_dword(EACH, "NOC_GLOBAL_SETTING_ALLOW_TOASTS_ABOVE_LOCK", on as u32);
}

pub fn set_sender(id: &str, on: bool) {
    let key = format!(r"{EACH}\{id}");
    if on {
        // Without a word about it, an app may.
        reg::delete_value(&key, "Enabled");
    } else {
        reg::write_dword(&key, "Enabled", 0);
    }
}
