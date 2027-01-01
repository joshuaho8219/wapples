//! The hidden top-level window that receives system-wide notifications. (A message-only window
//! would miss broadcasts such as "TaskbarCreated" and display changes.)

use super::win::*;
use crate::event::{push, Ev};
use crate::geom::IRect;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("WapplesCore");
const FINDER_CLASS: PCWSTR = w!("WapplesFinderCore");
pub const WM_WAKE: u32 = WM_APP + 1;
const WM_GRAB: u32 = WM_APP + 2;

struct Msgs {
    taskbar_created: u32,
    shell_hook: u32,
    command: u32,
}

fn msgs() -> &'static Msgs {
    static M: OnceLock<Msgs> = OnceLock::new();
    M.get_or_init(|| unsafe {
        Msgs {
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            shell_hook: RegisterWindowMessageW(w!("SHELLHOOK")),
            command: RegisterWindowMessageW(w!("WapplesCommand")),
        }
    })
}

thread_local! {
    /// Where each window should appear to shrink to when it is minimised: its icon in the dock.
    static MIN_RECTS: RefCell<HashMap<isize, IRect>> = RefCell::new(HashMap::new());
}

pub fn set_min_rects(m: HashMap<isize, IRect>) {
    MIN_RECTS.with(|r| *r.borrow_mut() = m);
}

/// The Finder's own hidden window. It hears about themes and displays, but not about other programs.
pub fn create_finder() -> Result<HWND> {
    make(FINDER_CLASS)
}

/// The hidden window of one of our other apps.
pub fn create_app(id: &str) -> Result<HWND> {
    make(PCWSTR(app_class(id).as_ptr()))
}

fn app_class(id: &str) -> HSTRING {
    HSTRING::from(format!("{}{id}.Core", crate::ui::window::APP))
}

/// Hand a request to a running app of ours. Returns false if it is not running.
pub fn ask_app(id: &str, code: u32, text: &str, front: bool) -> bool {
    ask(PCWSTR(app_class(id).as_ptr()), code, text, front)
}

/// The processes that are apps of ours, all of which run from one file.
pub fn app_pids() -> Vec<(u32, &'static str, crate::logic::icons::Icon)> {
    use crate::logic::icons::Icon;
    let pid = |class: PCWSTR| unsafe { FindWindowW(class, None).ok().map(|h| window_pid(h).0) };
    let mut v: Vec<_> =
        crate::logic::ours::ALL.iter().filter_map(|o| Some((pid(PCWSTR(app_class(o.id).as_ptr()))?, o.name, o.icon))).collect();
    v.extend(pid(FINDER_CLASS).map(|p| (p, "Finder", Icon::Finder)));
    v
}

/// Have one of them end, and wait until it has.
pub fn end_app(id: &str) {
    for _ in 0..60 {
        let Ok(h) = (unsafe { FindWindowW(&app_class(id), None) }) else { return };
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Ask all of them to close their windows, as far as nothing would be lost.
pub fn close_apps() {
    for o in &crate::logic::ours::ALL {
        unsafe {
            if let Ok(h) = FindWindowW(&app_class(o.id), None) {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn make(class: PCWSTR) -> Result<HWND> {
    unsafe {
        let inst = crate::ui::window::instance();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Wapples"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)
    }
}

/// Hand a request to a running Finder. Returns false if there is none. `front` lets it bring windows
/// to the front, which would otherwise be refused.
pub fn ask_finder(code: u32, text: &str, front: bool) -> bool {
    ask(FINDER_CLASS, code, text, front)
}

/// The same, from the Finder to the dock and menu bar.
pub fn ask_main(code: u32, text: &str) -> bool {
    ask(CLASS, code, text, false)
}

/// Tell a running Finder to close its windows.
pub fn close_finder() {
    unsafe {
        if let Ok(h) = FindWindowW(FINDER_CLASS, None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn ask(class: PCWSTR, code: u32, text: &str, front: bool) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(class, None) else { return false };
        if front {
            let _ = AllowSetForegroundWindow(window_pid(h).0);
        }
        let w = wide(text);
        let d = COPYDATASTRUCT { dwData: code as usize, cbData: (w.len() * 2) as u32, lpData: w.as_ptr() as *mut _ };
        send_timeout(h, WM_COPYDATA, 0, &d as *const _ as isize, 3000).is_some()
    }
}

pub fn create() -> Result<HWND> {
    unsafe {
        let h = make(CLASS)?;
        // Let a second, non-elevated instance reach us even if this one runs as administrator.
        let _ = ChangeWindowMessageFilterEx(h, msgs().command, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(h, msgs().taskbar_created, MSGFLT_ALLOW, None);
        if !RegisterShellHookWindow(h).as_bool() {
            crate::log!("shell hook unavailable");
        }
        for g in [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS] {
            let _ = RegisterPowerSettingNotification(h.into(), &g, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        Ok(h)
    }
}

static LOCK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Be the one instance there may be. Returns false if there is another.
pub fn claim() -> bool {
    unsafe {
        let m = windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\Wapples.Running"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return false;
        }
        LOCK.store(m.map_or(0, |m| m.0 as isize), std::sync::atomic::Ordering::Relaxed);
        true
    }
}

/// Make way for another instance, while this process has yet to finish some work of its own.
pub fn retire(h: HWND) {
    unsafe {
        let _ = DestroyWindow(h);
        let m = LOCK.swap(0, std::sync::atomic::Ordering::Relaxed);
        if m != 0 {
            let _ = CloseHandle(HANDLE(m as *mut _));
        }
    }
}

pub fn running() -> bool {
    unsafe { FindWindowW(CLASS, None) }.is_ok()
}

/// Post a command to a running instance. Returns false if there is none.
pub fn command(code: u32) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(Some(h), msgs().command, WPARAM(code as usize), LPARAM(0)).is_ok()
    }
}

/// Say that one of the shortcuts in `hotkeys` was pressed.
pub fn pressed(core: isize, which: u32) {
    unsafe {
        let _ = PostMessageW(Some(hw(core)), msgs().command, WPARAM((crate::app::ipc::PRESSED + which) as usize), LPARAM(0));
    }
}

/// What the hooks in `window::grab` see.
pub enum Grab {
    Key(u32),
    /// Some other key was let go, which went to where it was meant for.
    Passed,
    /// A click on something that is not ours.
    Outside(i32, i32),
}

/// Hand one of these to the main loop, from the thread that the hooks are on.
pub fn grabbed(core: isize, g: Grab) {
    let (kind, v) = match g {
        Grab::Key(vk) => (0, vk as u64),
        Grab::Passed => (1, 0),
        Grab::Outside(x, y) => (2, x as u32 as u64 | (y as u32 as u64) << 32),
    };
    unsafe {
        let _ = PostMessageW(Some(hw(core)), WM_GRAB, WPARAM(kind), LPARAM(v as isize));
    }
}

/// Ask the main loop to collect worker replies. Callable from any thread.
pub fn wake(core: isize) {
    unsafe {
        let _ = PostMessageW(Some(hw(core)), WM_WAKE, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let me = id(h);
    let m = msgs();
    match msg {
        WM_WAKE => push(me, Ev::Wake),
        WM_HOTKEY => push(me, Ev::Hotkey(wp.0 as i32)),
        WM_DISPLAYCHANGE => push(me, Ev::DisplayChange),
        WM_SETTINGCHANGE => {
            let what = if lp.0 != 0 { PCWSTR(lp.0 as *const u16).to_string().unwrap_or_default() } else { String::new() };
            push(me, Ev::SettingChange(if what.is_empty() { format!("#{}", wp.0) } else { what }));
        }
        WM_COPYDATA => {
            let d = &*(lp.0 as *const COPYDATASTRUCT);
            if !d.lpData.is_null() && d.cbData < 1 << 20 {
                let w = std::slice::from_raw_parts(d.lpData as *const u16, d.cbData as usize / 2);
                push(me, Ev::Request(d.dwData as u32, from_wide(w)));
                // Posted, so the main loop wakes up for it.
                let _ = PostMessageW(Some(h), WM_WAKE, WPARAM(0), LPARAM(0));
            }
            return LRESULT(1);
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => push(me, Ev::SettingChange("Accent".into())),
        WM_POWERBROADCAST => {
            push(me, Ev::Power(wp.0 as u32));
            return LRESULT(1);
        }
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => push(me, Ev::SessionLock(true)),
            WTS_SESSION_UNLOCK => push(me, Ev::SessionLock(false)),
            _ => {}
        },
        WM_GRAB => push(
            me,
            match (wp.0, lp.0 as u64) {
                (0, vk) => Ev::GrabbedKey(vk as u32),
                (1, _) => Ev::PassedKey,
                (_, p) => Ev::OutsideClick(p as u32 as i32, (p >> 32) as u32 as i32),
            },
        ),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if wp.0 != 0 => {
            // Windows may end the process as soon as this returns, so everything is done here and now.
            if class_name(h) == "WapplesCore" {
                crate::sys::taskbar::restore_if_needed(None);
            }
            push(me, Ev::EndSession);
            crate::ui::window::pump_now();
            return LRESULT(0);
        }
        WM_CLOSE => {
            push(me, Ev::Close);
            return LRESULT(0);
        }
        _ if msg == m.taskbar_created => push(me, Ev::TaskbarCreated),
        _ if msg == m.command => push(me, Ev::Ipc(wp.0 as u32)),
        _ if msg == m.shell_hook => {
            const GETMINRECT: usize = 5;
            if wp.0 == GETMINRECT && lp.0 != 0 {
                #[repr(C)]
                struct Info {
                    hwnd: HWND,
                    rc: RECT,
                }
                let info = &mut *(lp.0 as *mut Info);
                if let Some(r) = MIN_RECTS.with(|m| m.borrow().get(&id(info.hwnd)).copied()) {
                    info.rc = r.into();
                    return LRESULT(1);
                }
                return LRESULT(0);
            }
            push(me, Ev::Shell { code: wp.0 as u32, hwnd: lp.0 });
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

// ---- WinEvents -------------------------------------------------------------------------------

static CORE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub struct EventHooks {
    fixed: Vec<HWINEVENTHOOK>,
    /// Position changes, by the threads that show something. A hook for all there are would wake us for
    /// every mouse movement on the system.
    follow: HashMap<u32, HWINEVENTHOOK>,
    /// Keyboard focus inside File Explorer, while it is the active window.
    files: Option<(u32, HWINEVENTHOOK)>,
    shell: Option<HWINEVENTHOOK>,
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    // Focus is reported for items inside a window, and a new order of windows for what they lie on. Everything
    // else is for the window itself.
    let inner = matches!(event, EVENT_OBJECT_FOCUS | EVENT_OBJECT_REORDER);
    if (inner || obj == OBJID_WINDOW.0 && child == 0) && !h.is_invalid() {
        push(CORE.load(std::sync::atomic::Ordering::Relaxed), Ev::WinEvent { event, hwnd: id(h) });
    }
}

fn hook(lo: u32, hi: u32, pid: u32, tid: u32) -> HWINEVENTHOOK {
    unsafe { SetWinEventHook(lo, hi, None, Some(on_event), pid, tid, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) }
}

fn unhook(k: HWINEVENTHOOK) {
    unsafe {
        let _ = UnhookWinEvent(k);
    }
}

impl EventHooks {
    pub fn new(core: HWND) -> EventHooks {
        CORE.store(id(core), std::sync::atomic::Ordering::Relaxed);
        let fixed = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_OBJECT_PARENTCHANGE, EVENT_OBJECT_PARENTCHANGE),
        ];
        EventHooks { fixed: fixed.iter().map(|&(a, b)| hook(a, b, 0, 0)).collect(), follow: HashMap::new(), files: None, shell: None }
    }

    /// Hear of it when one of these windows moves, the first of which is the one being used.
    pub fn follow(&mut self, front: HWND, rest: impl Iterator<Item = isize>) {
        let mut threads: HashSet<u32> = rest.map(|h| window_pid(hw(h)).1).collect();
        let (pid, tid) = window_pid(front);
        threads.insert(tid);
        threads.remove(&0);
        self.follow.retain(|t, k| {
            let keep = threads.contains(t);
            if !keep {
                unhook(*k);
            }
            keep
        });
        for t in threads {
            self.follow.entry(t).or_insert_with(|| hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, 0, t));
        }
        let files = Some(pid).filter(|p| *p != 0 && crate::sys::explorer::is_explorer(front));
        if self.files.as_ref().map(|f| f.0) != files {
            self.files.take().into_iter().for_each(|f| unhook(f.1));
            // Each Explorer tab runs on a thread of its own, so listen to the whole process.
            self.files = files.map(|p| (p, hook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, p, 0)));
        }
    }

    /// Watch for Explorer showing its taskbar again, or bringing it forward.
    pub fn watch_taskbar(&mut self, on: bool) {
        self.shell.take().into_iter().for_each(unhook);
        if let Some(t) = crate::sys::taskbar::explorer_tray().filter(|_| on) {
            self.shell = Some(hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, 0, window_pid(t).1));
        }
    }
}

impl Drop for EventHooks {
    fn drop(&mut self) {
        let follow = self.follow.drain().map(|f| f.1).chain(self.files.take().map(|f| f.1));
        self.fixed.drain(..).chain(self.shell.take()).chain(follow).for_each(unhook);
    }
}
