//! Reading folders, and everything that can be done to what is in them.
//!
//! Folders on a disk are read directly, which is many times faster than asking the shell. All the
//! rest (drives, the network, phones, archives, the recycle bin) comes from the shell, so that it
//! looks and works the same. Changes are made by the shell too, with its own progress and questions.

use super::reg::{self, Root};
use super::shell::{self, take};
use super::win::*;
pub use crate::logic::files::is_path;
use crate::logic::files::*;
use crate::logic::symbols::Sym;
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemServices::{SFGAO_FLAGS, SFGAO_FOLDER, SFGAO_HIDDEN, SFGAO_STREAM};
use windows::Win32::System::Time::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const APPS: &str = "shell:AppsFolder";
pub const RECENTS: &str = "wapples:recents";
/// Everything that belongs on the desktop, which is more than what is in its folder.
pub const DESKTOP: &str = "wapples:desktop";
pub const COMPUTER: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";

pub struct Listing {
    pub title: String,
    pub entries: Vec<Entry>,
}

/// Seconds since 1970 on this computer's clock, from a Windows timestamp.
fn local_seconds(t: u64) -> i64 {
    thread_local!(static BIAS: i64 = unsafe {
        let mut z = TIME_ZONE_INFORMATION::default();
        // 2 means summer time is in effect.
        let extra = if GetTimeZoneInformation(&mut z) == 2 { z.DaylightBias } else { z.StandardBias };
        (z.Bias + extra) as i64 * 60
    });
    (t / 10_000_000) as i64 - 11_644_473_600 - BIAS.with(|b| *b)
}

pub fn now_seconds() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    local_seconds((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64)
}

/// What kind of thing a file is, from its name alone.
pub fn class_of(path: &str) -> Class {
    match extension(path).as_str() {
        ".exe" | ".lnk" | ".url" | ".appref-ms" | ".msc" | ".cpl" | ".msi" | ".bat" | ".cmd" => Class::App,
        ".zip" => Class::Archive,
        ".png" | ".jpg" | ".jpeg" | ".jpe" | ".jfif" | ".gif" | ".bmp" | ".dib" | ".tif" | ".tiff" | ".webp" | ".heic" | ".heif"
        | ".avif" | ".ico" | ".svg" | ".jxr" | ".dng" | ".cr2" | ".nef" | ".arw" | ".psd" | ".pdf" | ".mp4" | ".m4v" | ".mov" | ".mkv"
        | ".avi" | ".wmv" | ".webm" | ".mpg" | ".mpeg" => Class::Visual,
        _ => Class::Document,
    }
}

/// The words Windows uses for a type of file, such as "Text Document".
fn type_name(ext: &str) -> String {
    thread_local!(static SEEN: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()));
    SEEN.with(|s| {
        s.borrow_mut()
            .entry(ext.to_string())
            .or_insert_with(|| unsafe {
                let mut i = SHFILEINFOW::default();
                let name = HSTRING::from(if ext.is_empty() { "x" } else { ext });
                let size = std::mem::size_of::<SHFILEINFOW>() as u32;
                SHGetFileInfoW(&name, FILE_ATTRIBUTE_NORMAL, Some(&mut i), size, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
                from_wide(&i.szTypeName)
            })
            .clone()
    })
}

pub fn display_name(path: &str) -> String {
    unsafe {
        let mut i = SHFILEINFOW::default();
        let size = std::mem::size_of::<SHFILEINFOW>() as u32;
        SHGetFileInfoW(&HSTRING::from(path), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut i), size, SHGFI_DISPLAYNAME);
        let n = from_wide(&i.szDisplayName);
        if n.is_empty() {
            file_name(path).to_string()
        } else {
            n
        }
    }
}

/// Whether the user lets Windows leave out familiar extensions.
fn hides_extensions() -> bool {
    reg::read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideFileExt").unwrap_or(1) != 0
}

/// A file's name as the user is used to seeing it.
fn shown_name(name: &str, hide: bool) -> String {
    let ext = extension(name);
    // These never show theirs, whatever the setting.
    let always = matches!(ext.as_str(), ".lnk" | ".url" | ".pif" | ".scf" | ".appref-ms");
    thread_local!(static KNOWN: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new()));
    let known = || KNOWN.with(|k| *k.borrow_mut().entry(ext.clone()).or_insert_with(|| reg::exists(Root::Classes, &ext)));
    if !ext.is_empty() && (always || hide && known()) {
        split_name(name).0.to_string()
    } else {
        name.to_string()
    }
}

/// What is in a folder. Hidden files are left out unless asked for.
pub fn list(place: &str, hidden: bool) -> std::result::Result<Listing, String> {
    let sorry = |e: Error| e.message().trim().to_string();
    match place {
        RECENTS => return Ok(Listing { title: "Recents".into(), entries: recents() }),
        DESKTOP => {
            return Ok(Listing { title: "Desktop".into(), entries: super::explorer::desktop_items().unwrap_or_else(desktop_folders) })
        }
        APPS => {
            let app = |a: shell::InstalledApp| Entry {
                path: format!(r"{APPS}\{}", a.id),
                class: Class::App,
                kind: "Application".into(),
                name: a.name,
                ..Default::default()
            };
            return Ok(Listing { title: "Applications".into(), entries: shell::installed_apps().into_iter().map(app).collect() });
        }
        _ => {}
    }
    if is_path(place) && Path::new(place).is_dir() {
        return list_disk(place, hidden).map_err(|e| sorry(e.into()));
    }
    unsafe { list_shell(place) }.map_err(sorry)
}

fn list_disk(place: &str, hidden: bool) -> std::io::Result<Listing> {
    let hide = hides_extensions();
    let mut entries = vec![];
    for f in std::fs::read_dir(place)?.flatten() {
        let Ok(m) = f.metadata() else { continue };
        let (attr, name) = (m.file_attributes(), f.file_name().to_string_lossy().into_owned());
        let has = |a: FILE_FLAGS_AND_ATTRIBUTES| attr & a.0 != 0;
        // Hidden and system together marks the files Windows keeps for itself.
        if has(FILE_ATTRIBUTE_HIDDEN) && (!hidden || has(FILE_ATTRIBUTE_SYSTEM)) {
            continue;
        }
        let path = Path::new(place).join(&name).to_string_lossy().into_owned();
        let folder = m.is_dir();
        let class = if folder { Class::Folder } else { class_of(&name) };
        let kind = if folder { "Folder".into() } else { type_name(&extension(&name)) };
        entries.push(Entry {
            // Folders with a name of their own are marked this way; only they are worth asking about.
            name: if folder && (has(FILE_ATTRIBUTE_READONLY) || has(FILE_ATTRIBUTE_SYSTEM)) {
                display_name(&path)
            } else if folder {
                name
            } else {
                shown_name(&name, hide)
            },
            size: (!folder).then(|| m.file_size()),
            changed: Some(local_seconds(m.last_write_time())),
            hidden: has(FILE_ATTRIBUTE_HIDDEN),
            kind,
            class,
            path,
        });
    }
    Ok(Listing { title: display_name(place), entries })
}

unsafe fn list_shell(place: &str) -> Result<Listing> {
    let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(place), None)?;
    let title = it.GetDisplayName(SIGDN_NORMALDISPLAY).map(|s| take(s)).unwrap_or_default();
    let title = if place == BIN { "Trash".into() } else { title };
    let en: IEnumShellItems = it.BindToHandler(None, &BHID_EnumItems)?;
    let mut entries = vec![];
    loop {
        let mut batch = [const { None }; 32];
        let mut got = 0;
        if en.Next(&mut batch, Some(&mut got)).is_err() || got == 0 {
            break;
        }
        entries.extend(batch.into_iter().flatten().filter_map(|i: IShellItem| entry(&i)));
    }
    Ok(Listing { title, entries })
}

/// Everything about one shell item that a list shows.
pub unsafe fn entry(it: &IShellItem) -> Option<Entry> {
    let name = take(it.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?);
    let path = take(it.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?);
    let has = it.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM | SFGAO_HIDDEN).unwrap_or_default();
    let on = |a: SFGAO_FLAGS| has.0 & a.0 != 0;
    let drive = path.len() == 3 && path.ends_with(r":\");
    let class = match (on(SFGAO_FOLDER), on(SFGAO_STREAM)) {
        _ if drive => Class::Drive,
        _ if path.eq_ignore_ascii_case(BIN) => Class::Trash,
        _ if path.eq_ignore_ascii_case(COMPUTER) => Class::Computer,
        (true, true) => Class::Archive,
        (true, false) => Class::Folder,
        // Something of the shell's own that opens like a program does.
        _ if path.starts_with("::") => Class::App,
        // In the recycle bin the path is only a number; the name says what it was.
        _ if extension(&path).is_empty() => class_of(&name),
        _ => class_of(&path),
    };
    let i2 = it.cast::<IShellItem2>().ok();
    let get = |f: &dyn Fn(&IShellItem2) -> Option<u64>| i2.as_ref().and_then(f);
    Some(Entry {
        kind: i2.as_ref().and_then(|i| i.GetString(&PKEY_ItemTypeText).ok()).map(|s| take(s)).unwrap_or_default(),
        size: get(&|i| i.GetUInt64(&PKEY_Size).ok()).filter(|_| class != Class::Folder),
        changed: get(&|i| i.GetFileTime(&PKEY_DateModified).ok().map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64))
            .map(local_seconds),
        hidden: on(SFGAO_HIDDEN),
        name,
        path,
        class,
    })
}

/// The next best thing when Explorer cannot say what is on the desktop.
fn desktop_folders() -> Vec<Entry> {
    let dirs = [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(known);
    let mut v: Vec<Entry> = dirs.filter_map(|d| list_disk(&d, false).ok()).flat_map(|l| l.entries).collect();
    const SHOWN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
    if reg::read_dword(Root::User, SHOWN, BIN.trim_start_matches(':')).unwrap_or(0) == 0 {
        v.push(Entry { name: "Trash".into(), path: BIN.into(), class: Class::Trash, ..Default::default() });
    }
    v
}

/// Files opened lately, newest first, from the shortcuts Windows keeps of them.
fn recents() -> Vec<Entry> {
    let Some(dir) = known(&FOLDERID_Recent) else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut links: Vec<(std::time::SystemTime, String)> = rd
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path().to_string_lossy().into_owned())))
        .collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.0));
    let hide = hides_extensions();
    let mut out: Vec<Entry> = vec![];
    for (_, l) in links.into_iter().take(160) {
        let Some(t) = shell::read_shortcut(&l).map(|s| s.target).filter(|t| is_path(t) && !t.starts_with(r"\\")) else { continue };
        let Some(m) = std::fs::metadata(&t).ok().filter(|m| m.is_file()) else { continue };
        if !out.iter().any(|e| e.path.eq_ignore_ascii_case(&t)) {
            out.push(Entry {
                name: shown_name(file_name(&t), hide),
                class: class_of(&t),
                kind: type_name(&extension(&t)),
                size: Some(m.file_size()),
                changed: Some(local_seconds(m.last_write_time())),
                hidden: false,
                path: t,
            });
        }
        if out.len() == 80 {
            break;
        }
    }
    out
}

// ---- Places to go ------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub path: String,
    pub sym: Sym,
    /// Can be taken out of the computer.
    pub eject: bool,
}

fn place(name: &str, path: String, sym: Sym) -> Place {
    Place { name: name.into(), path, sym, eject: false }
}

pub fn known(id: &GUID) -> Option<String> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|p| take(p)) }.filter(|p| Path::new(p).is_dir())
}

/// The symbol for one of the user's own folders.
pub fn mark(path: &str) -> Option<Sym> {
    thread_local!(static OWN: Vec<(String, Sym)> = [
        (&FOLDERID_Desktop, Sym::Window),
        (&FOLDERID_PublicDesktop, Sym::Window),
        (&FOLDERID_Documents, Sym::File),
        (&FOLDERID_Downloads, Sym::Download),
        (&FOLDERID_Pictures, Sym::Picture),
        (&FOLDERID_Music, Sym::Music),
        (&FOLDERID_Videos, Sym::Film),
        (&FOLDERID_Profile, Sym::Home),
        (&FOLDERID_UserProfiles, Sym::User),
        (&FOLDERID_Windows, Sym::Gear),
        (&FOLDERID_ProgramFiles, Sym::Launch),
        (&FOLDERID_ProgramFilesX86, Sym::Launch),
    ]
    .into_iter()
    .filter_map(|(id, s)| known(id).map(|p| (p.to_lowercase(), s)))
    .chain(std::env::var("OneDrive").ok().map(|p| (p.to_lowercase(), Sym::Cloud)))
    .collect());
    let p = path.trim_end_matches('\\').to_lowercase();
    match path {
        APPS => return Some(Sym::Launch),
        NETWORK => return Some(Sym::Globe),
        // Control Panel, by category and as one long list.
        "::{26EE0668-A00A-44D7-9371-BEB064C98683}" | "::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}" => return Some(Sym::Gear),
        _ => {}
    }
    OWN.with(|o| o.iter().find(|x| x.0 == p).map(|x| x.1))
}

/// The upper half of the sidebar: the usual folders, then whatever the user pinned in Windows.
pub fn favorites() -> Vec<Place> {
    let mut v = vec![place("Recents", RECENTS.into(), Sym::Clock), place("Applications", APPS.into(), Sym::Launch)];
    for (n, id, s) in [
        ("Desktop", &FOLDERID_Desktop, Sym::Window),
        ("Documents", &FOLDERID_Documents, Sym::File),
        ("Downloads", &FOLDERID_Downloads, Sym::Download),
        ("Pictures", &FOLDERID_Pictures, Sym::Picture),
        ("Music", &FOLDERID_Music, Sym::Music),
        ("Movies", &FOLDERID_Videos, Sym::Film),
        ("Home", &FOLDERID_Profile, Sym::Home),
    ] {
        v.extend(known(id).map(|p| place(n, p, s)));
    }
    for (name, path) in unsafe { pinned() }.unwrap_or_default() {
        if !v.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) {
            v.push(place(&name, path, Sym::Folder));
        }
    }
    v
}

/// Folders pinned to Quick Access.
unsafe fn pinned() -> Result<Vec<(String, String)>> {
    const IS_PINNED: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x30c8eef4_a832_41e2_ab32_e3c3ca28fd29), pid: 2 };
    let it: IShellItem = SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None)?;
    let en: IEnumShellItems = it.BindToHandler(None, &BHID_EnumItems)?;
    let mut v = vec![];
    for _ in 0..40 {
        let mut one = [None];
        if en.Next(&mut one, None).is_err() {
            break;
        }
        let Some(i) = one[0].take() else { break };
        let i: IShellItem = i;
        let folder = i.GetAttributes(SFGAO_FOLDER).is_ok_and(|a| a.0 & SFGAO_FOLDER.0 != 0);
        if folder && i.cast::<IShellItem2>().and_then(|i| i.GetBool(&IS_PINNED)).is_ok_and(|b| b.as_bool()) {
            let name = |k| i.GetDisplayName(k).map(|s| take(s));
            if let (Ok(n), Ok(p)) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_DESKTOPABSOLUTEPARSING)) {
                v.push((n, p));
            }
        }
    }
    Ok(v)
}

/// The lower half: drives, cloud storage and the network. Slow while a network drive is away.
pub fn locations() -> Vec<Place> {
    let mut v = vec![place("This PC", COMPUTER.into(), Sym::Display)];
    if let Some(p) = std::env::var("OneDrive").ok().filter(|p| Path::new(p).is_dir()) {
        v.push(place(file_name(&p).to_string().as_str(), p.clone(), Sym::Cloud));
    }
    let bits = unsafe { GetLogicalDrives() };
    for i in (0..26).filter(|i| bits >> i & 1 != 0) {
        let root = format!(r"{}:\", (b'A' + i as u8) as char);
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) };
        const REMOVABLE: u32 = 2;
        const REMOTE: u32 = 4;
        const CDROM: u32 = 5;
        // An empty card reader or disc drive is not somewhere to go.
        if matches!(kind, REMOVABLE | CDROM)
            && unsafe { GetVolumeInformationW(&HSTRING::from(root.as_str()), None, None, None, None, None) }.is_err()
        {
            continue;
        }
        let sym = if kind == REMOTE { Sym::Globe } else { Sym::Drive };
        v.push(Place { name: display_name(&root), path: root, sym, eject: matches!(kind, REMOVABLE | CDROM) });
    }
    v.push(place("Network", NETWORK.into(), Sym::Globe));
    v
}

/// Free space where a folder is, in bytes.
pub fn free_space(path: &str) -> Option<u64> {
    let mut n = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path), Some(&mut n), None, None).ok()? };
    Some(n)
}

// ---- Doing things ------------------------------------------------------------------------------

/// A path the way Windows itself writes it, whoever wrote this one: in full, with its own slashes.
/// Change notices and comparisons depend on it.
pub fn tidy(path: &str) -> String {
    let p = path.trim().trim_matches('"');
    let drive = |p: &str| p.len() == 2 && p.ends_with(':');
    if p.is_empty() || drive(p) || p.starts_with("::") || p.starts_with("shell:") {
        return if drive(p) { format!("{p}\\") } else { p.to_string() };
    }
    let full = std::path::absolute(p).map_or_else(|_| p.to_string(), |a| a.to_string_lossy().into_owned());
    match full.trim_end_matches('\\') {
        t if drive(t) => format!("{t}\\"),
        t => t.to_string(),
    }
}

pub fn item(path: &str) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }
}

/// Several items at once, as the shell likes to be given them.
pub fn items(paths: &[String]) -> Result<IShellItemArray> {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = vec![];
        for p in paths {
            let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(p.as_str()), None, &mut id, 0, None).is_ok() && !id.is_null() {
                ids.push(id);
            }
        }
        let r = if ids.is_empty() { Err(E_INVALIDARG.into()) } else { SHCreateShellItemArrayFromIDLists(&ids) };
        ids.iter().for_each(|i| ILFree(Some(*i)));
        r
    }
}

/// Something the shell will do in the background, showing its own progress and questions.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Change {
    Rename(String, String),
    NewFolder(String, String),
    Trash(Vec<String>),
    Copy(Vec<String>, String),
    Move(Vec<String>, String),
    /// Copies beside the originals, with the names given.
    Duplicate(Vec<(String, String)>),
}

/// Make a change on a thread of its own, then report whether all of it was done.
pub fn change(owner: isize, c: Change, done: impl FnOnce(bool) + Send + 'static) {
    let work = super::busy::Work::start();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        }
        let r = unsafe { make(owner, &c) };
        match &r {
            Err(e) => crate::log!("could not change files: {e}"),
            // Usually because the user said so, in a dialog of the shell's.
            Ok(false) => crate::log!("a change to files was not made, or only in part"),
            Ok(true) => {}
        }
        done(r.unwrap_or(false));
        unsafe { CoUninitialize() };
        drop(work);
    });
}

unsafe fn make(owner: isize, c: &Change) -> Result<bool> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    let mut flags = FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOF_NOCONFIRMMKDIR;
    if matches!(c, Change::Trash(_)) {
        flags |= FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING;
    }
    op.SetOperationFlags(flags)?;
    if owner != 0 {
        op.SetOwnerWindow(hw(owner))?;
    }
    match c {
        Change::Rename(p, n) => op.RenameItem(&item(p)?, &HSTRING::from(n.as_str()), None)?,
        Change::NewFolder(d, n) => {
            op.NewItem(&item(d)?, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(n.as_str()), PCWSTR::null(), None)?;
        }
        Change::Trash(v) => op.DeleteItems(&items(v)?)?,
        Change::Copy(v, d) => op.CopyItems(&items(v)?, &item(d)?)?,
        Change::Move(v, d) => op.MoveItems(&items(v)?, &item(d)?)?,
        Change::Duplicate(v) => {
            for (p, n) in v {
                let dir = parent(p).ok_or_else(|| Error::from(E_INVALIDARG))?;
                op.CopyItem(&item(p)?, &item(dir)?, &HSTRING::from(n.as_str()), None)?;
            }
        }
    }
    op.PerformOperations()?;
    Ok(!op.GetAnyOperationsAborted()?.as_bool())
}

/// What a menu is about: some items, or the folder they are in.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum About {
    Items(Vec<String>),
    Folder(String),
}

unsafe fn shell_menu(a: &About) -> Result<IContextMenu> {
    match a {
        About::Items(v) => items(v)?.BindToHandler(None, &BHID_SFUIObject),
        About::Folder(p) => item(p)?.BindToHandler(None, &BHID_SFViewObject),
    }
}

/// Run one of the shell's own commands, by its fixed name: copy, cut, paste, properties and so on.
pub fn verb(owner: HWND, a: &About, verb: &str) -> Result<()> {
    unsafe {
        let m = shell_menu(a)?;
        let h = CreatePopupMenu()?;
        let r = m.QueryContextMenu(h, 0, 1, 0x7fff, CMF_NORMAL).ok().and_then(|_| {
            let (v, w) = (std::ffi::CString::new(verb).unwrap_or_default(), HSTRING::from(verb));
            invoke(&m, owner, PCSTR(v.as_ptr() as _), PCWSTR(w.as_ptr()), cursor())
        });
        let _ = DestroyMenu(h);
        r
    }
}

unsafe fn invoke(m: &IContextMenu, owner: HWND, v: PCSTR, w: PCWSTR, at: (i32, i32)) -> Result<()> {
    const UNICODE: u32 = 0x4000;
    const PTINVOKE: u32 = 0x2000_0000;
    let i = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: UNICODE | PTINVOKE,
        hwnd: owner,
        lpVerb: v,
        lpVerbW: w,
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: POINT { x: at.0, y: at.1 },
        ..Default::default()
    };
    m.InvokeCommand(&i as *const _ as *const _)
}

/// Take back the last change this process made to any file. The shell keeps track of them, but only its
/// own folder views have a command for that, so borrow one that nobody sees.
pub fn undo() -> Result<()> {
    const EDIT_UNDO: usize = 0x701b;
    unsafe {
        let r = RECT { left: 0, top: 0, right: 400, bottom: 300 };
        let (class, inst) = (w!("STATIC"), crate::ui::window::instance());
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, class, None, WS_POPUP, 0, 0, r.right, r.bottom, None, None, Some(inst), None)?;
        let done = (|| {
            let b: IExplorerBrowser = CoCreateInstance(&ExplorerBrowser, None, CLSCTX_ALL)?;
            b.Initialize(host, &r, Some(&FOLDERSETTINGS { ViewMode: FVM_DETAILS.0 as u32, fFlags: 0 }))?;
            let _ = b.SetOptions(EBO_NOTRAVELLOG | EBO_NOWRAPPERWINDOW);
            let home = known(&FOLDERID_Public).ok_or_else(|| Error::from(E_FAIL))?;
            let view = b.BrowseToObject(&item(&home)?, SBSP_ABSOLUTE).and_then(|_| {
                // The view is made in its own time.
                for _ in 0..100 {
                    if let Some(h) = b.GetCurrentView::<IShellView>().ok().and_then(|v| v.GetWindow().ok()).filter(|h| !h.is_invalid()) {
                        return Ok(h);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    super::busy::attend();
                }
                Err(E_FAIL.into())
            });
            if let Ok(h) = &view {
                SendMessageW(*h, WM_COMMAND, Some(WPARAM(EDIT_UNDO)), Some(LPARAM(0)));
                super::busy::attend();
            }
            let _ = b.Destroy();
            view.map(|_| ())
        })();
        let _ = DestroyWindow(host);
        done
    }
}

thread_local! {
    /// The menu on screen, which draws some of its own items.
    static OPEN: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

unsafe extern "system" fn menu_host(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        if let Some(m) = OPEN.with(|o| o.borrow().clone()) {
            let mut r = LRESULT(0);
            if let Ok(m3) = m.cast::<IContextMenu3>() {
                if m3.HandleMenuMsg2(msg, wp, lp, Some(&mut r)).is_ok() {
                    return if msg == WM_MENUCHAR { r } else { LRESULT((msg != WM_INITMENUPOPUP) as isize) };
                }
            } else if let Ok(m2) = m.cast::<IContextMenu2>() {
                if m2.HandleMenuMsg(msg, wp, lp).is_ok() {
                    return LRESULT((msg != WM_INITMENUPOPUP) as isize);
                }
            }
        }
    }
    DefWindowProcW(h, msg, wp, lp)
}

/// The full menu that File Explorer would show, with everything other programs have added to it.
/// Returns when it has closed.
pub fn native_menu(owner: HWND, a: &About, at: (i32, i32)) -> Result<()> {
    unsafe {
        let m = shell_menu(a)?;
        let inst = crate::ui::window::instance();
        let class = w!("WapplesMenuHost");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(menu_host), hInstance: inst, lpszClassName: class, ..Default::default() });
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, class, None, WS_POPUP, at.0, at.1, 0, 0, Some(owner), None, Some(inst), None)?;
        let h = CreatePopupMenu()?;
        const FIRST: u32 = 1;
        let extended = if key_down(windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT) { CMF_EXTENDEDVERBS } else { 0 };
        m.QueryContextMenu(h, 0, FIRST, 0x7fff, CMF_NORMAL | CMF_EXPLORE | extended).ok()?;
        OPEN.with(|o| *o.borrow_mut() = Some(m.clone()));
        let _ = SetForegroundWindow(host);
        let pick = TrackPopupMenuEx(h, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.0, at.1, host, None).0 as u32;
        OPEN.with(|o| *o.borrow_mut() = None);
        let r = if pick >= FIRST {
            let id = (pick - FIRST) as usize;
            invoke(&m, owner, PCSTR(id as *const u8), PCWSTR(id as *const u16), at)
        } else {
            Ok(())
        };
        let _ = DestroyMenu(h);
        let _ = DestroyWindow(host);
        r
    }
}

/// Programs registered to open a file: the name of each, and where it is.
pub fn openers(path: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    unsafe {
        let Ok(en) = SHAssocEnumHandlers(&HSTRING::from(extension(path)), ASSOC_FILTER_RECOMMENDED) else { return v };
        for _ in 0..12 {
            let mut one = [None];
            if en.Next(&mut one, None).is_err() {
                break;
            }
            let Some(h) = one[0].take() else { break };
            let h: IAssocHandler = h;
            if let (Ok(n), Ok(p)) = (h.GetUIName(), h.GetName()) {
                v.push((take(n), take(p)));
            }
        }
    }
    v
}

/// Open a file with one of those.
pub fn open_with(path: &str, program: &str) -> Result<()> {
    if let Some(o) = crate::logic::ours::by_key(program) {
        crate::apps::show(o.id, path);
        return Ok(());
    }
    unsafe {
        let en = SHAssocEnumHandlers(&HSTRING::from(extension(path)), ASSOC_FILTER_RECOMMENDED)?;
        loop {
            let mut one = [None];
            en.Next(&mut one, None)?;
            let h: IAssocHandler = one[0].take().ok_or_else(|| Error::from(E_FAIL))?;
            if h.GetName().map(|p| take(p)).is_ok_and(|p| p == program) {
                let data: IDataObject = item(path)?.BindToHandler(None, &BHID_DataObject)?;
                return h.Invoke(&data);
            }
        }
    }
}

// ---- Keeping up with changes -------------------------------------------------------------------

/// Sends a message to a window whenever something in a folder changes.
pub struct Watch(u32);

impl Watch {
    pub fn new(to: HWND, msg: u32, place: &str) -> Option<Watch> {
        unsafe {
            let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(place), None, &mut id, 0, None).ok()?;
            let e = SHChangeNotifyEntry { pidl: id, fRecursive: false.into() };
            let what = SHCNE_DISKEVENTS.0 | SHCNE_DRIVEADD.0 | SHCNE_DRIVEREMOVED.0 | SHCNE_MEDIAINSERTED.0 | SHCNE_MEDIAREMOVED.0;
            let n = SHChangeNotifyRegister(to, SHCNRF_ShellLevel | SHCNRF_InterruptLevel, what as i32, msg, 1, &e);
            ILFree(Some(id));
            (n != 0).then_some(Watch(n))
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SHChangeNotifyDeregister(self.0);
        }
    }
}

/// The program that opens a type of file, if it is an ordinary one.
pub fn opener_of(ext: &str) -> Option<String> {
    unsafe {
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let flags = ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE;
        AssocQueryStringW(flags, ASSOCSTR_EXECUTABLE, &HSTRING::from(ext), w!("open"), Some(PWSTR(b.as_mut_ptr())), &mut n).ok().ok()?;
        Some(from_wide(&b)).filter(|s| is_path(s))
    }
}

/// The identity of the packaged app that opens a type of file.
pub fn opener_id(ext: &str) -> Option<String> {
    unsafe {
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_APPID, &HSTRING::from(ext), w!("open"), Some(PWSTR(b.as_mut_ptr())), &mut n)
            .ok()
            .ok()?;
        Some(from_wide(&b)).filter(|s| !s.is_empty())
    }
}
