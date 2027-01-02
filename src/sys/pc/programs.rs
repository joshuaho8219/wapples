//! What is installed.

use crate::sys::reg::{self, Root};
use windows::core::HSTRING;
use windows::Management::Deployment::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub by: String,
    pub version: String,
    /// Bytes, or 0 if it does not say.
    pub size: u64,
    /// Year, month and day in one number.
    pub date: u32,
    /// A file with its icon.
    pub icon: String,
    how: How,
}

#[derive(Clone, Debug, PartialEq)]
enum How {
    /// A command of its own.
    Run(String),
    Package(String),
}

const LISTS: [(Root, &str); 3] = [
    (Root::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::Machine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::User, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

pub fn list() -> Vec<Program> {
    let mut out: Vec<Program> = vec![];
    for (root, key) in LISTS {
        for k in reg::subkeys(root, key) {
            let key = format!(r"{key}\{k}");
            let s = |n: &str| reg::read_string(root, &key, n).unwrap_or_default().trim().to_string();
            let d = |n: &str| reg::read_dword(root, &key, n).unwrap_or(0);
            let name = s("DisplayName");
            // Parts of Windows, and updates to other programs, are of no interest.
            if name.is_empty() || d("SystemComponent") == 1 || !s("ParentKeyName").is_empty() || s("ReleaseType").contains("Update") {
                continue;
            }
            let mut run = s("UninstallString");
            // The installer of Windows is mostly told to repair here, when removing is what is meant.
            if d("WindowsInstaller") == 1 && k.starts_with('{') {
                run = format!("msiexec.exe /x {k}");
            }
            if run.is_empty() || d("NoRemove") == 1 || out.iter().any(|o| o.name == name && o.version == s("DisplayVersion")) {
                continue;
            }
            let icon = s("DisplayIcon");
            out.push(Program {
                name,
                by: s("Publisher"),
                version: s("DisplayVersion"),
                size: d("EstimatedSize") as u64 * 1024,
                date: s("InstallDate").parse().unwrap_or(0),
                icon: super::login::program(icon.rsplit_once(',').filter(|i| i.1.trim().parse::<i32>().is_ok()).map_or(&icon, |i| i.0)),
                how: How::Run(run),
            });
        }
    }
    out.extend(packages().unwrap_or_default());
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

fn packages() -> windows::core::Result<Vec<Program>> {
    use windows::ApplicationModel::PackageSignatureKind;
    let mut out = vec![];
    for p in PackageManager::new()?.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)? {
        let kind = p.SignatureKind().unwrap_or(PackageSignatureKind::None);
        if kind == PackageSignatureKind::System || p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true) {
            continue;
        }
        let name = p.DisplayName().map(|s| s.to_string()).unwrap_or_default();
        let id = p.Id()?;
        if name.is_empty() || name.starts_with("ms-resource:") || p.GetAppListEntries().is_ok_and(|e| e.Size() == Ok(0)) {
            continue;
        }
        let v = id.Version()?;
        let logo = p.Logo().and_then(|u| u.RawUri()).map(|s| s.to_string()).unwrap_or_default();
        out.push(Program {
            name,
            by: p.PublisherDisplayName().map(|s| s.to_string()).unwrap_or_default(),
            version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
            size: 0,
            date: 0,
            icon: logo.strip_prefix("file:///").unwrap_or(&logo).replace('/', r"\").replace("%20", " "),
            how: How::Package(id.FullName()?.to_string()),
        });
    }
    Ok(out)
}

impl Program {
    /// Apps from the Store are gone at once. Others have a window of their own about it.
    pub fn is_package(&self) -> bool {
        matches!(self.how, How::Package(_))
    }

    pub fn uninstall(&self) -> Result<(), String> {
        match &self.how {
            How::Package(full) => {
                let run = || PackageManager::new()?.RemovePackageAsync(&HSTRING::from(full))?.join();
                let r = run().map_err(|e| e.message())?;
                match r.ErrorText() {
                    Ok(t) if !t.is_empty() => Err(t.to_string()),
                    _ => Ok(()),
                }
            }
            How::Run(cmd) => {
                let exe = super::login::program(cmd);
                let args = cmd.trim().trim_start_matches('"').get(exe.len()..).unwrap_or("").trim_start_matches('"').trim().to_string();
                crate::sys::shell::open(&exe, Some(&args).filter(|a| !a.is_empty()).map(|a| a.as_str()), None);
                Ok(())
            }
        }
    }
}
