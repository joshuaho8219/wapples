//! Writes down where the program was when it got stuck or crashed. Addresses are of no use to most people,
//! but they are to whoever has to find out what went wrong.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;

windows::core::link!("kernel32.dll" "system" fn SetUnhandledExceptionFilter(f: unsafe extern "system" fn(*const Crash) -> i32) -> *mut u8);
windows::core::link!("kernel32.dll" "system" fn GetThreadContext(t: HANDLE, c: *mut CONTEXT) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, table: *mut u8) -> *mut u8);
windows::core::link!("kernel32.dll" "system" fn RtlVirtualUnwind(kind: u32, base: u64, pc: u64, f: *mut u8, c: *mut CONTEXT, data: *mut *mut u8, frame: *mut u64, p: *mut u8) -> *mut u8);

/// What Windows knows about a crash. The record begins with what kind it was.
#[repr(C)]
struct Crash {
    record: *const u32,
    context: *const CONTEXT,
}

const DEEPEST: usize = 40;

#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// The calls that led to a point, the innermost first. Asks for no memory, because the thread that is
/// being looked at may have been stopped while it did so itself.
unsafe fn calls(mut c: Aligned) -> [u64; DEEPEST] {
    let mut at = [0u64; DEEPEST];
    for a in &mut at {
        *a = c.0.Rip;
        let mut base = 0;
        let f = RtlLookupFunctionEntry(c.0.Rip, &mut base, std::ptr::null_mut());
        if f.is_null() {
            c.0.Rip = *(c.0.Rsp as *const u64);
            c.0.Rsp += 8;
        } else {
            let (mut data, mut frame) = (std::ptr::null_mut(), 0);
            RtlVirtualUnwind(0, base, c.0.Rip, f, &mut c.0, &mut data, &mut frame, std::ptr::null_mut());
        }
        if c.0.Rip == 0 {
            break;
        }
    }
    at
}

/// Those calls as places within programs and libraries.
fn places(at: &[u64]) -> String {
    let name = |a: u64| unsafe {
        let mut m = HMODULE::default();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let _ = GetModuleHandleExW(flags, PCWSTR(a as *const u16), &mut m);
        let mut b = [0u16; 260];
        let n = GetModuleFileNameW(Some(m), &mut b) as usize;
        let path = String::from_utf16_lossy(&b[..n]);
        format!("{}+{:x}", path.rsplit('\\').next().unwrap_or("?"), a.wrapping_sub(m.0 as u64))
    };
    at.iter().take_while(|a| **a != 0).map(|a| name(*a)).collect::<Vec<_>>().join(" ")
}

// ---- Windows' own message boxes ---------------------------------------------------------------------

/// Programs such as desktop gadgets have Windows load parts of theirs into every other program. Should that
/// fail, Windows by default says so in a box, and whatever they were loaded into waits for an answer. This
/// has it fail without a word, as it does in Explorer. Programs that are opened from here are not affected.
pub fn no_boxes() {
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS);
    }
}

/// For starting a program in some other way than through the shell, which sees to this by itself.
pub const ITS_OWN_BOXES: u32 = CREATE_DEFAULT_ERROR_MODE.0;

// ---- Crashes ----------------------------------------------------------------------------------------

/// Have the log say where, should this process crash.
pub fn note_crashes() {
    unsafe {
        SetUnhandledExceptionFilter(crashed);
    }
}

unsafe extern "system" fn crashed(p: *const Crash) -> i32 {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !ONCE.swap(true, Relaxed) {
        // Left to another thread, as there may be no stack left here. It is not given long, because this
        // thread may hold something that the other one needs, and somebody waits for the process to end.
        if let Ok(t) = CreateThread(None, 0, Some(tell), Some(p as *const _), THREAD_CREATION_FLAGS(0), None) {
            WaitForSingleObject(t, 1500);
        }
    }
    const CONTINUE_SEARCH: i32 = 0;
    CONTINUE_SEARCH
}

unsafe extern "system" fn tell(p: *mut core::ffi::c_void) -> u32 {
    let p = &*(p as *const Crash);
    crate::log!("crashed with {:x} at {}", *p.record, places(&calls(Aligned(*p.context))));
    0
}

// ---- Getting stuck ----------------------------------------------------------------------------------

static TURNS: AtomicU32 = AtomicU32::new(0);
static RESTING: AtomicBool = AtomicBool::new(false);

/// The main loop has come round once more, and is about to wait for something to do, or to do something.
pub fn turn(resting: bool) {
    RESTING.store(resting, Relaxed);
    TURNS.fetch_add(1, Relaxed);
}

/// Have the log say where, should the thread that calls this get stuck. Only for the tests, which would
/// otherwise just find that nothing happens: it takes a thread that looks every second.
pub fn watch() {
    if !crate::log::verbose() {
        return;
    }
    let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
    let Ok(main) = (unsafe { OpenThread(access, false, GetCurrentThreadId()) }) else { return };
    let main = main.0 as isize;
    std::thread::spawn(move || {
        let (mut last, mut still, mut said) = (0, 0, 0);
        while said < 4 {
            std::thread::sleep(Duration::from_secs(1));
            let n = TURNS.load(Relaxed);
            still = if n != last || RESTING.load(Relaxed) { 0 } else { still + 1 };
            last = n;
            if still >= 3 {
                said += 1;
                crate::log!("the main loop is stuck at {}", places(&held(HANDLE(main as *mut _))));
            }
        }
    });
}

/// Hold a thread for a moment to see where it is.
fn held(t: HANDLE) -> [u64; DEEPEST] {
    const ALL: CONTEXT_FLAGS = CONTEXT_FLAGS(0x0010_000b);
    let mut c = Aligned(CONTEXT { ContextFlags: ALL, ..Default::default() });
    unsafe {
        if SuspendThread(t) == u32::MAX {
            return [0; DEEPEST];
        }
        let at = if GetThreadContext(t, &mut c.0).as_bool() { calls(c) } else { [0; DEEPEST] };
        ResumeThread(t);
        at
    }
}
