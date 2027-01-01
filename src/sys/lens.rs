//! Pictures of what is behind a window of ours, taken with Windows' magnifier, which can leave windows
//! out of what it shows. This is for computers on which the compositor cannot show it by itself (see
//! `gfx::frost`), such as those without a graphics card.
//!
//! Nothing says when something behind a window changes, so a thread looks again and again: many times a
//! second while something moves there, and hardly ever while nothing does.

use super::win::*;
use crate::geom::*;
use crate::logic::pixels::Pixels;
use std::cell::RefCell;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Magnification::MAGIMAGEHEADER;
use windows::Win32::UI::WindowsAndMessaging::*;

type Scaled = unsafe extern "system" fn(HWND, *mut u8, MAGIMAGEHEADER, *mut u8, MAGIMAGEHEADER, RECT, RECT, *mut u8) -> BOOL;

crate::late! { "magnification.dll"
    fn MagInitialize() -> BOOL = BOOL(0);
    fn MagUninitialize() -> BOOL = BOOL(0);
    fn MagSetWindowSource(h: HWND, r: RECT) -> BOOL = BOOL(0);
    fn MagSetWindowFilterList(h: HWND, mode: u32, n: i32, list: *mut HWND) -> BOOL = BOOL(0);
    fn MagSetImageScalingCallback(h: HWND, f: Scaled) -> BOOL = BOOL(0);
}

/// Every picture is made smaller by this much each way. It is going to be blurred anyway.
const SHRINK: i32 = 4;

#[derive(Default)]
struct Shared {
    /// Where to look. Nothing while there is no need to.
    at: Option<IRect>,
    got: Option<(IRect, Pixels)>,
    /// Look at once, and not only when it is time.
    hurry: bool,
    /// It cannot be done here.
    blind: bool,
    quit: bool,
}

/// Watches what is behind one window.
pub struct Lens(Arc<(Mutex<Shared>, Condvar)>);

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Lens {
    pub fn new(window: HWND, core: HWND) -> Option<Lens> {
        let shared = Arc::<(Mutex<Shared>, Condvar)>::default();
        let (s, w, c) = (shared.clone(), id(window), id(core));
        std::thread::Builder::new().name("wapples-lens".into()).stack_size(512 * 1024).spawn(move || watch(&s, hw(w), c)).ok()?;
        Some(Lens(shared))
    }

    /// Look at this part of the screen from now on.
    pub fn aim(&self, r: Option<IRect>) {
        let mut s = lock(&self.0 .0);
        if s.at != r {
            s.at = r;
            s.hurry = true;
            self.0 .1.notify_one();
        }
    }

    /// The newest picture and what it shows, if it has not been handed over yet.
    pub fn take(&self) -> Option<(IRect, Pixels)> {
        lock(&self.0 .0).got.take()
    }

    pub fn blind(&self) -> bool {
        lock(&self.0 .0).blind
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        lock(&self.0 .0).quit = true;
        self.0 .1.notify_one();
    }
}

thread_local! {
    static SHOT: RefCell<Option<Pixels>> = const { RefCell::new(None) };
}

/// Called with the picture. Makes it smaller by averaging.
unsafe extern "system" fn scaled(
    _: HWND,
    src: *mut u8,
    h: MAGIMAGEHEADER,
    _: *mut u8,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: *mut u8,
) -> BOOL {
    let (w, t, n) = (h.width as usize, h.height as usize, SHRINK as usize);
    let (sw, sh) = (w / n, t / n);
    if src.is_null() || sw == 0 || sh == 0 || (h.stride as usize) < w * 4 || h.cbSize < h.stride as usize * t {
        return false.into();
    }
    let mut out = Pixels::new(sw as u32, sh as u32);
    for y in 0..sh {
        let mut sums = vec![0u32; sw * 3];
        for dy in 0..n {
            let row = std::slice::from_raw_parts(src.add(h.offset as usize + (y * n + dy) * h.stride as usize), sw * n * 4);
            for (x, px) in row.chunks_exact(n * 4).enumerate() {
                for p in px.chunks_exact(4) {
                    (0..3).for_each(|c| sums[x * 3 + c] += p[c] as u32);
                }
            }
        }
        for (p, s) in out.data[y * sw * 4..][..sw * 4].chunks_exact_mut(4).zip(sums.chunks_exact(3)) {
            let all = (n * n) as u32;
            p.copy_from_slice(&[(s[0] / all) as u8, (s[1] / all) as u8, (s[2] / all) as u8, 255]);
        }
    }
    SHOT.with(|s| *s.borrow_mut() = Some(out));
    true.into()
}

/// Everything that is not behind a window: itself, whatever else is ours, and what lies in front of it.
fn others(window: HWND, r: &IRect) -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        let (me, v) = &mut *(to.0 as *mut (u32, Vec<HWND>));
        if IsWindowVisible(h).as_bool() && window_pid(h).0 == *me {
            v.push(h);
        }
        true.into()
    }
    let mut v = (std::process::id(), vec![]);
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
        let mut p = window;
        while let Some(h) = GetWindow(p, GW_HWNDPREV).ok().filter(|h| !h.is_invalid()) {
            if v.1.len() >= 60 {
                break;
            }
            if IsWindowVisible(h).as_bool() && !v.1.contains(&h) && window_rect(h).intersects(r) {
                v.1.push(h);
            }
            p = h;
        }
    }
    v.1
}

fn watch(shared: &(Mutex<Shared>, Condvar), window: HWND, core: isize) {
    let made = unsafe {
        MagInitialize().as_bool().then(|| {
            let host =
                CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok()?;
            let glass =
                CreateWindowExW(Default::default(), w!("Magnifier"), None, WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, Some(host), None, None, None);
            let _ = ShowWindow(host, SW_HIDE);
            let glass = glass.ok().filter(|g| MagSetImageScalingCallback(*g, scaled).as_bool());
            if glass.is_none() {
                let _ = DestroyWindow(host);
            }
            glass.map(|g| (host, g))
        })
    }
    .flatten();
    let Some((host, glass)) = made else {
        lock(&shared.0).blind = true;
        crate::sys::core::wake(core);
        return;
    };
    let mut last: Option<(IRect, Pixels)> = None;
    let mut moved = Instant::now();
    let mut fails = 0;
    loop {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        // While something moves there, it is followed. Otherwise a glance now and then has to do, and even
        // fewer while nobody touches the computer.
        let rest = match moved.elapsed().as_secs() {
            _ if fails > 0 => Duration::from_millis(if fails > 5 { 5000 } else { 300 }),
            0..=2 => Duration::from_millis(70),
            _ if idle() < 20_000 => Duration::from_millis(1000),
            _ => Duration::from_millis(5000),
        };
        let mut s = lock(&shared.0);
        if s.at.is_none() {
            s = shared.1.wait_while(s, |s| s.at.is_none() && !s.quit).unwrap_or_else(|e| e.into_inner());
        } else {
            s = shared.1.wait_timeout_while(s, rest, |s| !s.hurry && !s.quit).unwrap_or_else(|e| e.into_inner()).0;
        }
        if s.quit {
            break;
        }
        s.hurry = false;
        let Some(r) = s.at else { continue };
        drop(s);
        if unsafe { !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() } || is_cloaked(window) {
            continue;
        }
        let shot = unsafe {
            let mut list = others(window, &r);
            const EXCLUDE: u32 = 0;
            let _ = MagSetWindowFilterList(glass, EXCLUDE, list.len() as i32, list.as_mut_ptr());
            let _ = SetWindowPos(glass, None, 0, 0, r.w(), r.h(), SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = MagSetWindowSource(glass, RECT { left: r.l, top: r.t, right: r.r, bottom: r.b });
            SHOT.with(|s| s.borrow_mut().take())
        };
        let Some(px) = shot else {
            // Nobody can look while a password is being asked for. Otherwise it does not work here.
            fails += 1;
            if fails == 6 {
                lock(&shared.0).blind = true;
                crate::sys::core::wake(core);
            }
            continue;
        };
        if std::mem::take(&mut fails) > 5 {
            (lock(&shared.0).blind, last) = (false, None);
        }
        if last.as_ref().is_none_or(|l| l.0 != r || l.1.data != px.data) {
            moved = Instant::now();
            lock(&shared.0).got = Some((r, px.clone()));
            last = Some((r, px));
            crate::sys::core::wake(core);
        }
    }
    unsafe {
        let _ = DestroyWindow(host);
        let _ = MagUninitialize();
    }
}

/// How long nobody has touched the computer, in milliseconds.
fn idle() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime)
    }
}
