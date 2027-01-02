//! What kind of PC this is.

use crate::sys::reg::{self, Root};
use windows::core::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::SystemInformation::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub name: String,
    pub maker: String,
    pub model: String,
    pub chip: String,
    pub cores: usize,
    /// Bytes.
    pub memory: u64,
    pub graphics: Vec<String>,
    /// "Windows 11 Pro", "24H2" and "26100.1742".
    pub windows: String,
    pub version: String,
    pub build: String,
    pub laptop: bool,
    /// Seconds since it was started.
    pub up: u64,
}

const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const BIOS: &str = r"HARDWARE\DESCRIPTION\System\BIOS";

/// Makers that fill in nothing put words like these there instead.
fn real(s: Option<String>) -> String {
    let s = s.unwrap_or_default().trim().to_string();
    let empty =
        ["to be filled by o.e.m.", "system product name", "system manufacturer", "default string", "o.e.m.", "none", "not applicable"];
    if empty.contains(&s.to_lowercase().as_str()) {
        String::new()
    } else {
        s
    }
}

/// Without all the marks that lawyers put in.
fn plain(s: &str) -> String {
    let s = s.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace(" CPU", "").replace(" Processor", "");
    let s = s.split(" @ ").next().unwrap_or("").to_string();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn about() -> About {
    let mut kb = 0;
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let name = unsafe {
        let mut b = [0u16; 64];
        let mut n = b.len() as u32;
        let _ = GetComputerNameExW(ComputerNamePhysicalDnsHostname, Some(PWSTR(b.as_mut_ptr())), &mut n);
        let _ = GetPhysicallyInstalledSystemMemory(&mut kb);
        let _ = GlobalMemoryStatusEx(&mut status);
        String::from_utf16_lossy(&b[..n as usize])
    };
    let nt = |n: &str| reg::read_string(Root::Machine, NT, n).unwrap_or_default();
    let build = nt("CurrentBuildNumber");
    // It still says 10 there in 11.
    let windows =
        nt("ProductName").replace("Windows 10", if build.parse::<u32>().unwrap_or(0) >= 22000 { "Windows 11" } else { "Windows 10" });
    let chip =
        reg::read_string(Root::Machine, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default();
    About {
        name,
        maker: real(reg::read_string(Root::Machine, BIOS, "SystemManufacturer")),
        model: real(reg::read_string(Root::Machine, BIOS, "SystemProductName")),
        chip: plain(&chip),
        cores: std::thread::available_parallelism().map_or(0, |n| n.get()),
        memory: if kb > 0 { kb * 1024 } else { status.ullTotalPhys },
        graphics: graphics().unwrap_or_default(),
        windows,
        version: nt("DisplayVersion"),
        build: match reg::read_dword(Root::Machine, NT, "UBR") {
            Some(u) => format!("{build}.{u}"),
            None => build,
        },
        laptop: crate::sys::status::battery().present,
        up: unsafe { GetTickCount64() } / 1000,
    }
}

fn graphics() -> Result<Vec<String>> {
    let mut out = vec![];
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1()?;
        for i in 0.. {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let d = a.GetDesc1()?;
            let name = plain(&crate::sys::win::from_wide(&d.Description));
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_go_by_their_plain_names() {
        assert_eq!(plain("Intel(R) Core(TM) i7-8650U CPU @ 1.90GHz"), "Intel Core i7-8650U");
        assert_eq!(plain("AMD Ryzen 7 5800X 8-Core Processor"), "AMD Ryzen 7 5800X 8-Core");
        assert_eq!(real(Some("To Be Filled By O.E.M.".into())), "");
        assert_eq!(real(Some(" Surface Laptop ".into())), "Surface Laptop");
    }
}
