//! Printers.

use windows::core::*;
use windows::Win32::Graphics::Printing::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Printer {
    pub name: String,
    pub driver: String,
    pub main: bool,
    pub waiting: u32,
    pub state: &'static str,
}

fn state(s: u32, offline: bool) -> &'static str {
    let has = |f: u32| s & f != 0;
    if offline || has(PRINTER_STATUS_OFFLINE) {
        "Offline"
    } else if has(PRINTER_STATUS_PAUSED) {
        "Paused"
    } else if has(PRINTER_STATUS_PAPER_OUT) {
        "Out of paper"
    } else if has(PRINTER_STATUS_PAPER_JAM) {
        "Paper jam"
    } else if has(PRINTER_STATUS_NO_TONER) {
        "Out of toner"
    } else if has(PRINTER_STATUS_ERROR) {
        "Needs attention"
    } else if has(PRINTER_STATUS_PRINTING) {
        "Printing"
    } else {
        "Ready"
    }
}

pub fn list() -> Vec<Printer> {
    unsafe {
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let main = GetDefaultPrinterW(Some(PWSTR(b.as_mut_ptr())), &mut n).as_bool().then(|| crate::sys::win::from_wide(&b));
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut need, mut count) = (0, 0);
        let _ = EnumPrintersW(flags, None, 2, None, &mut need, &mut count);
        // In 8 byte pieces, because that is how what comes back is lined up.
        let mut v = vec![0u64; need as usize / 8 + 1];
        let bytes = std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, v.len() * 8);
        if EnumPrintersW(flags, None, 2, Some(bytes), &mut need, &mut count).is_err() {
            return vec![];
        }
        let all = std::slice::from_raw_parts(v.as_ptr() as *const PRINTER_INFO_2W, count as usize);
        let mut out: Vec<Printer> = all
            .iter()
            .map(|p| {
                let name = p.pPrinterName.to_string().unwrap_or_default();
                Printer {
                    main: main.as_ref() == Some(&name),
                    driver: p.pDriverName.to_string().unwrap_or_default(),
                    waiting: p.cJobs,
                    state: state(p.Status, p.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0),
                    name,
                }
            })
            .collect();
        out.sort_by_key(|p| (!p.main, p.name.to_lowercase()));
        out
    }
}

pub fn set_main(name: &str) -> bool {
    // Or else Windows changes it again to whichever was used last.
    crate::sys::reg::write_dword(r"Software\Microsoft\Windows NT\CurrentVersion\Windows", "LegacyDefaultPrinterMode", 1);
    unsafe { SetDefaultPrinterW(&HSTRING::from(name)).as_bool() }
}

/// Windows' own window with what is waiting to be printed.
pub fn queue(name: &str) {
    crate::sys::shell::open("rundll32.exe", Some(&format!("printui.dll,PrintUIEntry /o /n \"{name}\"")), None);
}
