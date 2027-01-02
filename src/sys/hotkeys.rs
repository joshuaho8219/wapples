//! Shortcuts of Windows' own that lead to our apps instead of those that they replace.
//!
//! Windows keeps these for itself, so the only way to have them is to see keys before it does. That
//! happens on a thread which does nothing else, so that nobody has to wait for a letter to appear.
//! It looks for these few combinations, and lets everything else pass at once, unseen and unrecorded.

use super::core;
use crate::ui::window::instance;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Win and I, Ctrl, Shift and Esc, and Win, Shift and S.
pub const SETTINGS: u32 = 1;
pub const ACTIVITY: u32 = 2;
pub const PICTURE: u32 = 4;
/// Win and H, and the key with Copilot's sign on it, which is Win, Shift and F23 to Windows.
pub const DICTATE: u32 = 8;
pub const ASSISTANT: u32 = 16;

/// Which of them are wanted, and whom to tell.
static WANTED: AtomicU32 = AtomicU32::new(0);
static TO: AtomicIsize = AtomicIsize::new(0);
/// The key that was of use and has not been let go since. It repeats for as long as it is held.
static HELD: AtomicU32 = AtomicU32::new(0);

pub struct Keys(u32);

impl Keys {
    /// Watch for the ones in `wanted`. Nothing at all is watched while there are none.
    pub fn start(window: isize, wanted: u32) -> Option<Keys> {
        WANTED.store(wanted, Relaxed);
        TO.store(window, Relaxed);
        if wanted == 0 {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(seen), Some(instance()), 0);
            let _ = tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        });
        rx.recv().ok().flatten().map(Keys)
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn seen(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
    let down = wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN;
    if code == HC_ACTION as i32 && !down && HELD.load(Relaxed) == k.vkCode {
        HELD.store(0, Relaxed);
    }
    if code == HC_ACTION as i32 && down && matches!(VIRTUAL_KEY(k.vkCode as u16), VK_I | VK_S | VK_H | VK_F23 | VK_ESCAPE) {
        let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
        let (win, ctrl, shift, alt) = (held(VK_LWIN) || held(VK_RWIN), held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU));
        let which = match VIRTUAL_KEY(k.vkCode as u16) {
            VK_I if win && !ctrl && !shift && !alt => SETTINGS,
            VK_S if win && shift && !ctrl && !alt => PICTURE,
            VK_H if win && !ctrl && !shift && !alt => DICTATE,
            VK_F23 if win && shift && !ctrl && !alt => ASSISTANT,
            VK_ESCAPE if ctrl && shift && !win && !alt => ACTIVITY,
            _ => 0,
        };
        // Should the dock ever hang, these are Windows' again. They may be what is needed then.
        let to = HWND(TO.load(Relaxed) as *mut _);
        if which & WANTED.load(Relaxed) != 0 && !IsHungAppWindow(to).as_bool() {
            if HELD.swap(k.vkCode, Relaxed) == k.vkCode {
                return LRESULT(1);
            }
            if win {
                // Or else Windows would take it that the Windows key was pressed by itself.
                let key = |flags| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xFF), dwFlags: flags, ..Default::default() } },
                };
                SendInput(&[key(Default::default()), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
            }
            core::pressed(TO.load(Relaxed), which);
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
