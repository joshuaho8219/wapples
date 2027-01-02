//! Lets the keys for play and pause, and everything else that controls music, reach our player.

use super::{core, win::hw};
use std::sync::mpsc::{channel, Receiver};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::*;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Play,
    Pause,
    Next,
    Previous,
}

pub struct Keys {
    c: SystemMediaTransportControls,
    pub rx: Receiver<Press>,
}

impl Keys {
    pub fn new(window: isize, wake: isize) -> Result<Keys> {
        unsafe {
            let all: ISystemMediaTransportControlsInterop = windows::core::factory::<SystemMediaTransportControls, _>()?;
            let c: SystemMediaTransportControls = all.GetForWindow(hw(window))?;
            c.SetIsEnabled(true)?;
            c.SetIsPlayEnabled(true)?;
            c.SetIsPauseEnabled(true)?;
            let (tx, rx) = channel();
            c.ButtonPressed(&TypedEventHandler::new(move |_, e: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let p = match e.ok()?.Button()? {
                    SystemMediaTransportControlsButton::Play => Press::Play,
                    SystemMediaTransportControlsButton::Pause => Press::Pause,
                    SystemMediaTransportControlsButton::Next => Press::Next,
                    SystemMediaTransportControlsButton::Previous => Press::Previous,
                    _ => return Ok(()),
                };
                let _ = tx.send(p);
                core::wake(wake);
                Ok(())
            }))?;
            Ok(Keys { c, rx })
        }
    }

    /// Say what is playing.
    pub fn show(&self, title: &str, artist: &str, film: bool, more: bool) {
        let run = || -> Result<()> {
            self.c.SetIsNextEnabled(more)?;
            self.c.SetIsPreviousEnabled(more)?;
            let u = self.c.DisplayUpdater()?;
            u.SetType(if film { MediaPlaybackType::Video } else { MediaPlaybackType::Music })?;
            if film {
                u.VideoProperties()?.SetTitle(&HSTRING::from(title))?;
            } else {
                u.MusicProperties()?.SetTitle(&HSTRING::from(title))?;
                u.MusicProperties()?.SetArtist(&HSTRING::from(artist))?;
            }
            u.Update()
        };
        if let Err(e) = run() {
            crate::log!("media keys: {e}");
        }
    }

    pub fn playing(&self, on: bool) {
        let _ = self.c.SetPlaybackStatus(if on { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused });
    }
}
