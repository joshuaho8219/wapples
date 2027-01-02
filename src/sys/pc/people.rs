//! Who uses this PC.

use crate::sys::reg::{self, Root};
use windows::core::*;
use windows::Win32::NetworkManagement::NetManagement::*;
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::Security::*;
use windows::Win32::System::WindowsProgramming::GetUserNameW;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    /// What the account is called, and the person.
    pub login: String,
    pub name: String,
    pub admin: bool,
    /// The address of the Microsoft account, if it is one.
    pub online: Option<String>,
    /// A file, which may not be there.
    pub picture: Option<String>,
    pub me: bool,
}

/// What the account is called.
pub fn login() -> String {
    unsafe {
        let mut b = [0u16; 257];
        let mut n = b.len() as u32;
        let _ = GetUserNameW(Some(PWSTR(b.as_mut_ptr())), &mut n);
        String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1).min(256)])
    }
}

pub fn me() -> Person {
    let login = login();
    let shown = unsafe {
        let mut b = [0u16; 257];
        let mut n = b.len() as u32;
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) {
            String::from_utf16_lossy(&b[..n as usize])
        } else {
            String::new()
        }
    };
    let account = info(&login);
    let name = [shown, account.as_ref().map(|a| a.0.clone()).unwrap_or_default()].into_iter().find(|s| !s.is_empty());
    let online = reg::subkeys(Root::User, r"Software\Microsoft\IdentityCRL\UserExtendedProperties").into_iter().next();
    Person {
        name: name.unwrap_or_else(|| login.clone()),
        admin: account.is_some_and(|a| a.1) || in_admins(),
        // There is one there too when only the Store is signed in to.
        online: online.filter(|_| {
            reg::read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\CloudExperienceHost\Intent\PersonalDataExport", "x")
                .is_none()
        }),
        picture: picture(&sid().unwrap_or_default()),
        login,
        me: true,
    }
}

/// Full name, and whether it is an administrator.
fn info(login: &str) -> Option<(String, bool)> {
    unsafe {
        let mut p = std::ptr::null_mut();
        if NetUserGetInfo(None, &HSTRING::from(login), 2, &mut p) != 0 {
            return None;
        }
        let u = &*(p as *const USER_INFO_2);
        let r = (u.usri2_full_name.to_string().unwrap_or_default(), u.usri2_priv == USER_PRIV_ADMIN);
        let _ = NetApiBufferFree(Some(p as _));
        Some(r)
    }
}

/// Whether the account is in the administrators' group, used at the moment or not.
fn in_admins() -> bool {
    unsafe {
        use windows::Win32::Foundation::*;
        use windows::Win32::System::Threading::*;
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut kind = TOKEN_ELEVATION_TYPE::default();
        let mut n = 0;
        let r =
            GetTokenInformation(tok, TokenElevationType, Some(&mut kind as *mut _ as _), size_of::<TOKEN_ELEVATION_TYPE>() as u32, &mut n);
        let _ = CloseHandle(tok);
        // Limited is what an administrator is until asked to confirm something.
        r.is_ok() && (kind == TokenElevationTypeLimited || kind == TokenElevationTypeFull)
    }
}

fn sid() -> Option<String> {
    unsafe {
        use windows::Win32::Foundation::*;
        use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
        use windows::Win32::System::Threading::*;
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut b = vec![0u64; 64];
        let mut n = 0;
        let r = GetTokenInformation(tok, TokenUser, Some(b.as_mut_ptr() as _), 512, &mut n);
        let _ = CloseHandle(tok);
        r.ok()?;
        let u = &*(b.as_ptr() as *const TOKEN_USER);
        let mut p = PWSTR::null();
        ConvertSidToStringSidW(u.User.Sid, &mut p).ok()?;
        let s = p.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(p.0 as _)));
        s
    }
}

fn picture(sid: &str) -> Option<String> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{sid}");
    ["Image448", "Image240", "Image208", "Image192", "Image96"]
        .iter()
        .find_map(|n| reg::read_string(Root::Machine, &key, n).filter(|p| std::path::Path::new(p).is_file()))
}

/// Everybody who has an account on this PC and can use it.
pub fn everybody() -> Vec<Person> {
    let mine = me();
    let mut out = vec![];
    unsafe {
        let (mut p, mut n, mut all) = (std::ptr::null_mut(), 0, 0);
        let r = NetUserEnum(None, 2, FILTER_NORMAL_ACCOUNT, &mut p, MAX_PREFERRED_LENGTH, &mut n, &mut all, None);
        if r == 0 && !p.is_null() {
            for u in std::slice::from_raw_parts(p as *const USER_INFO_2, n as usize) {
                let login = u.usri2_name.to_string().unwrap_or_default();
                if u.usri2_flags.contains(UF_ACCOUNTDISABLE) || login.eq_ignore_ascii_case(&mine.login) {
                    continue;
                }
                let name = u.usri2_full_name.to_string().unwrap_or_default();
                out.push(Person {
                    name: if name.is_empty() { login.clone() } else { name },
                    login,
                    admin: u.usri2_priv == USER_PRIV_ADMIN,
                    ..Default::default()
                });
            }
            let _ = NetApiBufferFree(Some(p as _));
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out.insert(0, mine);
    out
}
