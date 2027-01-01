//! Shell items: installed apps, icons, shortcuts, launching, and the Recycle Bin.
//! Everything here may block on disk or on shell extensions, so it runs on worker threads.

use super::win::*;
use crate::gfx::image;
use crate::logic::pixels::Pixels;
use crate::settings::Pin;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// An installed app, as listed in the Start menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstalledApp {
    pub name: String,
    /// Parsing name under `shell:AppsFolder`; works for desktop and Store apps alike.
    pub id: String,
    /// Target executable, for desktop apps.
    pub exe: String,
    /// What Windows calls it, where Wapples uses another name.
    pub also: String,
}

pub(crate) unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

pub(super) fn prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let v = store.GetValue(key).ok()?;
        let s = PropVariantToStringAlloc(&v).ok()?;
        let s = take(s);
        (!s.is_empty()).then_some(s)
    }
}

pub fn installed_apps() -> Vec<InstalledApp> {
    let mut out = vec![];
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut batch = [const { None }; 16];
            let mut got = 0;
            if en.Next(&mut batch, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            for it in batch.into_iter().flatten() {
                let Ok(name) = it.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                let Ok(pid) = it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
                let mut a = InstalledApp { name: take(name), id: take(pid), ..Default::default() };
                if let Ok(st) = it.BindToHandler::<_, IPropertyStore>(None, &BHID_PropertyStore) {
                    a.exe = prop_string(&st, &PKEY_Link_TargetParsingPath).unwrap_or_default();
                }
                if a.id.eq_ignore_ascii_case(EXPLORER_ID) {
                    a.exe = explorer_path();
                }
                if let Some(n) = crate::logic::icons::nickname(&super::apps::id_key(&a.id)) {
                    a.also = std::mem::replace(&mut a.name, n.into());
                }
                // The folder also lists documentation and web links.
                let e = a.exe.to_lowercase();
                let junk = [".url", ".html", ".htm", ".chm", ".txt", ".pdf", ".rtf", ".md"].iter().any(|x| e.ends_with(x))
                    || a.id.starts_with("http");
                if !a.name.is_empty() && !junk {
                    out.push(a);
                }
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconSource {
    /// Any path or shell parsing name.
    Item(String),
    /// Fall back to the icon a window shows.
    Window(isize),
}

pub fn icon_pixels(src: &IconSource, size: i32) -> Option<Pixels> {
    unsafe {
        match src {
            IconSource::Item(name) => {
                let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(name.as_str()), None).ok()?;
                let px = item_image(&it, size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK);
                px.or_else(|| file_icon(name))
            }
            IconSource::Window(h) => window_icon(hw(*h)),
        }
    }
}

unsafe fn item_image(it: &IShellItem, size: i32, flags: SIIGBF) -> Option<Pixels> {
    let f: IShellItemImageFactory = it.cast().ok()?;
    let b = f.GetImage(SIZE { cx: size, cy: size }, flags).ok()?;
    let px = image::from_hbitmap(b);
    let _ = DeleteObject(b.into());
    let mut px = px?;
    if !px.has_alpha() {
        return None;
    }
    image::premultiply(&mut px.data);
    Some(px)
}

/// A picture of what is in a file, when its type has such a thing.
pub fn thumbnail_only(path: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let f: IShellItemImageFactory = it.cast().ok()?;
        let b = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let px = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        let mut px = px?;
        if !px.has_alpha() {
            px.data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        image::premultiply(&mut px.data);
        Some(px)
    }
}

/// A preview picture of a file, or its icon when it has none.
pub fn thumbnail(path: &str, size: i32) -> Option<Pixels> {
    thumbnail_only(path, size).or_else(|| unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        item_image(&it, size.min(256), SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
    })
}

unsafe fn file_icon(path: &str) -> Option<Pixels> {
    let mut fi = SHFILEINFOW::default();
    let n = SHGetFileInfoW(
        &HSTRING::from(path),
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Some(&mut fi),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if n == 0 || fi.hIcon.is_invalid() {
        return None;
    }
    let px = image::from_hicon(fi.hIcon);
    let _ = DestroyIcon(fi.hIcon);
    px
}

fn window_icon(h: HWND) -> Option<Pixels> {
    for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
        if let Some(i) = send_timeout(h, WM_GETICON, kind as usize, 0, 100).filter(|i| *i != 0) {
            if let Some(p) = image::from_hicon(HICON(i as *mut _)) {
                return Some(p);
            }
        }
    }
    unsafe {
        for idx in [GCLP_HICON, GCLP_HICONSM] {
            let i = GetClassLongPtrW(h, idx);
            if i != 0 {
                if let Some(p) = image::from_hicon(HICON(i as *mut _)) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// The product name an executable gives itself, e.g. "Notepad".
pub fn file_description(path: &str) -> Option<String> {
    unsafe {
        let p = HSTRING::from(path);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, buf.as_mut_ptr() as _).ok()?;
        let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
        let mut langs = vec![];
        if VerQueryValueW(buf.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() && len >= 4 {
            let t = std::slice::from_raw_parts(ptr as *const u16, 2);
            langs.push(format!("{:04x}{:04x}", t[0], t[1]));
        }
        langs.push("040904b0".into());
        langs.push("040904e4".into());
        for l in langs {
            let q = HSTRING::from(format!("\\StringFileInfo\\{l}\\FileDescription"));
            if VerQueryValueW(buf.as_ptr() as _, &q, &mut ptr, &mut len).as_bool() && len > 1 {
                let s = from_wide(std::slice::from_raw_parts(ptr as *const u16, len as usize)).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

/// The ID under which File Explorer appears in the Start menu and on the taskbar. Its shortcut has
/// no target path, so it needs matching up with the program by hand.
pub const EXPLORER_ID: &str = "Microsoft.Windows.Explorer";

pub fn explorer_path() -> String {
    format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
}

#[derive(Default)]
pub struct Shortcut {
    pub target: String,
    pub args: String,
    pub aumid: String,
}

/// Where a shortcut points, how it starts it, and the app identity it carries.
pub fn read_shortcut(path: &str) -> Option<Shortcut> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        let _ = l.GetPath(&mut b, std::ptr::null_mut(), 0);
        let mut a = [0u16; 1024];
        let _ = l.GetArguments(&mut a);
        let aumid = l.cast::<IPropertyStore>().ok().and_then(|s| prop_string(&s, &PKEY_AppUserModel_ID)).unwrap_or_default();
        let target = if aumid.eq_ignore_ascii_case(EXPLORER_ID) { explorer_path() } else { from_wide(&b) };
        Some(Shortcut { target, args: from_wide(&a), aumid })
    }
}

/// Put a shortcut to something in a folder.
pub fn make_shortcut(target: &str, dir: &str) -> bool {
    let name = Path::new(target).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let run = || -> Result<()> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(target))?;
            if let Some(d) = Path::new(target).parent() {
                l.SetWorkingDirectory(&HSTRING::from(d))?;
            }
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(Path::new(dir).join(format!("{name}.lnk")).as_path()), true)
        }
    };
    run().is_ok()
}

/// The user's existing taskbar pins, as the starting point for the dock.
pub fn taskbar_pins() -> Vec<Pin> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let dir = Path::new(&dir).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(std::time::SystemTime, Pin)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|e| {
            let p = e.path();
            let lnk = p.to_string_lossy().into_owned();
            let s = read_shortcut(&lnk).unwrap_or_default();
            let when = e.metadata().and_then(|m| m.created()).unwrap_or(std::time::UNIX_EPOCH);
            // Point at the program, not the pin: Windows deletes the pin's shortcut when it is unpinned.
            let (path, args) =
                if s.target.is_empty() || !Path::new(&s.target).exists() { (lnk, String::new()) } else { (s.target, s.args) };
            (when, Pin { name: p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path, args, aumid: s.aumid })
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// A window's explicit app identity, if it declares one.
pub fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let st: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        prop_string(&st, &PKEY_AppUserModel_ID)
    }
}

/// Some of the words that a file carries, by what Windows calls them.
pub fn texts<const N: usize>(path: &str, keys: [&str; N]) -> [Option<String>; N] {
    let st = unsafe { SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(path), None, GPS_BESTEFFORT) }.ok();
    keys.map(|k| unsafe {
        let mut key = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(&HSTRING::from(k), &mut key).ok()?;
        PSFormatForDisplayAlloc(&key, &st.as_ref()?.GetValue(&key).ok()?, PDFF_DEFAULT).ok().map(|p| take(p))
    })
}

/// What a file says about itself, in the words that Windows uses for it.
pub fn facts(path: &str) -> Vec<(String, String)> {
    const KEYS: [&str; 18] = [
        "System.ItemTypeText",
        "System.Size",
        "System.Image.Dimensions",
        "System.Video.FrameWidth",
        "System.Video.FrameHeight",
        "System.Media.Duration",
        "System.Document.PageCount",
        "System.Title",
        "System.Author",
        "System.Photo.DateTaken",
        "System.Photo.CameraManufacturer",
        "System.Photo.CameraModel",
        "System.Photo.LensModel",
        "System.Photo.FocalLength",
        "System.Photo.FNumber",
        "System.Photo.ExposureTime",
        "System.Photo.ISOSpeed",
        "System.DateModified",
    ];
    let mut out = vec![];
    unsafe {
        let Ok(st) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(path), None, GPS_BESTEFFORT) else {
            return out;
        };
        for k in KEYS {
            let mut key = PROPERTYKEY::default();
            if PSGetPropertyKeyFromName(&HSTRING::from(k), &mut key).is_err() {
                continue;
            }
            let Ok(v) = st.GetValue(&key) else { continue };
            let Ok(s) = PSFormatForDisplayAlloc(&key, &v, PDFF_DEFAULT).map(|p| take(p)) else { continue };
            // Dates are wrapped in signs for which way they are to be read.
            let s: String = s.chars().filter(|c| !matches!(c, '\u{200e}' | '\u{200f}')).collect();
            if s.trim().is_empty() {
                continue;
            }
            let mut d = std::ptr::null_mut();
            let _ = PSGetPropertyDescription(&key, &IPropertyDescription::IID, &mut d);
            let d = (!d.is_null()).then(|| IPropertyDescription::from_raw(d));
            let name = d.and_then(|d| d.GetDisplayName().ok()).map(|p| take(p));
            out.push((name.unwrap_or_else(|| k.rsplit('.').next().unwrap_or(k).into()), s));
        }
    }
    out
}

/// Put a file among the recent ones.
pub fn note_recent(path: &str) {
    let w = HSTRING::from(path);
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(w.as_ptr() as *const _)) };
}

/// Open anything the shell understands: programs, documents, folders, URLs, `shell:` names.
/// Runs on its own thread because the shell may show prompts or wait on the target.
pub fn open(target: &str, args: Option<&str>, verb: Option<&str>) {
    open_in(target, args, verb, None);
}

/// The same, starting in a given folder rather than the one the target is in.
pub fn open_in(target: &str, args: Option<&str>, verb: Option<&str>, dir: Option<&str>) {
    let (t, a, v) = (target.to_string(), args.map(str::to_string), verb.map(str::to_string));
    let dir = dir.filter(|d| Path::new(d).is_dir()).map(HSTRING::from);
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let (t, a, v) = (HSTRING::from(t), a.map(HSTRING::from), v.map(HSTRING::from));
        let dir = dir.or_else(|| Path::new(&t.to_string_lossy()).parent().filter(|d| d.is_dir()).map(HSTRING::from));
        let mut e = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_LOG_USAGE,
            lpFile: PCWSTR(t.as_ptr()),
            lpParameters: a.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
            lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            lpVerb: v.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(err) = ShellExecuteExW(&mut e) {
            // The user closing a permission prompt is not worth recording.
            if err.code() != ERROR_CANCELLED.to_hresult() {
                crate::log!("open failed: {err}");
            }
        }
        CoUninitialize();
    });
}

pub fn open_app(id: &str) {
    open(&format!(r"shell:AppsFolder\{id}"), None, None);
}

/// A command line in a folder: Windows Terminal, or plain PowerShell where there is none.
pub fn terminal(dir: &str) {
    use std::os::windows::process::CommandExt;
    let dir = dir.trim_end_matches('\\').to_string() + "\\";
    std::thread::spawn(move || {
        let started =
            std::process::Command::new("wt.exe").args(["-d", &format!("{dir}.")]).creation_flags(super::trouble::ITS_OWN_BOXES).spawn();
        if started.is_err() {
            open_in("powershell.exe", None, None, Some(&dir));
        }
    });
}

/// Pack files into a zip archive beside them, with the tool that comes with Windows.
pub fn compress(dir: &str, paths: &[String], name: &str, done: impl FnOnce(bool) + Send + 'static) {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let tar = format!(r"{}\System32\tar.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    let mut c = std::process::Command::new(tar);
    c.creation_flags(NO_WINDOW).args(["-a", "-c", "-f"]).arg(Path::new(dir).join(name)).arg("-C").arg(dir).arg("--");
    c.args(paths.iter().map(|p| crate::logic::files::file_name(p)));
    std::thread::spawn(move || {
        let r = c.status();
        if !r.as_ref().is_ok_and(|s| s.success()) {
            crate::log!("could not make an archive: {r:?}");
        }
        done(r.is_ok_and(|s| s.success()));
    });
}

/// Show a file in its folder.
pub fn reveal(path: &str) {
    open("explorer.exe", Some(&format!("/select,\"{path}\"")), None);
}

/// Item count and total size of the Recycle Bin.
pub fn trash_info() -> (i64, i64) {
    let mut i = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = SHQueryRecycleBinW(None, &mut i);
    }
    (i.i64NumItems, i.i64Size)
}

/// Windows shows its own confirmation, progress and undo for both of these.
pub fn empty_trash() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SHEmptyRecycleBinW(None, None, 0);
        CoUninitialize();
    });
}

pub fn move_to_trash(paths: Vec<String>) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> Result<()> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE)?;
            for p in &paths {
                let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_str()), None)?;
                op.DeleteItem(&it, None)?;
            }
            op.PerformOperations()
        })();
        if let Err(e) = r {
            crate::log!("recycle failed: {e}");
        }
        CoUninitialize();
    });
}
