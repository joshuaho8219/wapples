//! Pictures of everything but the glass, put together by Windows' compositor.
//!
//! The compositor can show all windows, in the order in which they lie, inside another one. Task View is
//! made of such views. They leave out every window that asks not to take part when somebody peeks at the
//! desktop, which is a request that any program may make for its windows, and that changes nothing else
//! about them (see `win::leave_out`). So a small window of ours, far off the screen, holds such a view of
//! each place with glass, and Windows' own screen capture sends a picture of that whenever something in
//! it has changed. The glass itself is an ordinary window to everybody else.
//!
//! The functions behind this have numbers in dwmapi.dll instead of names, the same ones since Windows 10
//! 2004. In case they mean something else one day, another process of ours tries them first, once for each
//! update of Windows (see `check`).

use super::*;
use crate::geom::irect;
use crate::sys::{late, reg};
use std::ffi::c_void;
use std::sync::atomic::AtomicU8;
use std::sync::OnceLock;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---- What Windows offers --------------------------------------------------------------------------

/// A view of one window: where it goes, what it shows, and out come a visual and a number for it.
type One =
    unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
/// A view of all windows.
type All = unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
/// What that one shows: only these windows, not those, which part of the screen, and how large.
type Show = unsafe extern "system" fn(isize, *const HWND, u32, *const HWND, u32, *const RECT, *const SIZE, u32) -> HRESULT;

#[derive(Clone, Copy)]
struct Calls {
    one: One,
    all: All,
    show: Show,
}

/// All windows that do not ask to be left out, as opposed to only those that are listed.
const EVERYTHING: u32 = 1;
/// The window's own picture is wanted, not one that somebody made for thumbnails.
const AS_ON_SCREEN: u32 = 0x400_0000;

impl Calls {
    fn find() -> Option<Calls> {
        static C: OnceLock<Option<Calls>> = OnceLock::new();
        *C.get_or_init(|| {
            if win::os_build() < 19041 || std::env::var_os("WAPPLES_NO_MIRROR").is_some() {
                return None;
            }
            let at = |n: usize| Some(late::find(w!("dwmapi.dll"), PCSTR(n as *const u8))).filter(|a| *a != 0);
            let (one, all, show) = (at(147)?, at(163)?, at(164)?);
            unsafe { Some(Calls { one: std::mem::transmute(one), all: std::mem::transmute(all), show: std::mem::transmute(show) }) }
        })
    }
}

const UNKNOWN: u8 = 0;
const GOOD: u8 = 1;
/// Not at the moment. Windows has to ask Explorer about every window before it lets anybody capture it, and
/// that may still be starting.
const AWAY: u8 = 2;
/// Not with this version of Windows, or not on this computer.
const BAD: u8 = 3;
static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Whether this is the way to go, as far as anybody knows.
pub fn usable() -> bool {
    STATE.load(Acquire) < AWAY && Calls::find().is_some()
}

/// Whether it may be the way to go again before long.
pub fn away() -> bool {
    STATE.load(Acquire) == AWAY
}

/// What is known may not be true any more.
pub fn forget() {
    STATE.store(UNKNOWN, Release);
}

/// From how many times that Wapples was started to conclude that it does not work.
const TRIES: u32 = 5;

/// What has been found out about this version of Windows, with these displays.
struct Notes {
    file: std::path::PathBuf,
    here: String,
}

impl Notes {
    fn open() -> Notes {
        let part = reg::read_dword(reg::Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "UBR").unwrap_or(0);
        // Colours may come out differently where the display has more range than ordinary pictures.
        let range = if bright() { " with HDR" } else { "" };
        // So may places, where a display lies to the left of the main one or above it.
        let origin = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)) };
        let from = if origin == (0, 0) { String::new() } else { format!(" from {},{}", origin.0, origin.1) };
        let here = format!("{} on {}.{part}{range}{from}: ", env!("CARGO_PKG_VERSION"), win::os_build());
        Notes { file: crate::settings::cache_dir().join("mirror.txt"), here }
    }

    fn read(&self) -> Option<u32> {
        known(&std::fs::read_to_string(&self.file).unwrap_or_default(), &self.here)
    }

    fn write(&self, fails: u32) {
        let said = if fails == 0 { "works".to_string() } else { format!("failed {fails}") };
        let _ = std::fs::write(&self.file, format!("{}{said}", self.here));
    }
}

/// How often it has failed here, as written down the last time. Not at all means that it works.
fn known(text: &str, here: &str) -> Option<u32> {
    let said = text.strip_prefix(here)?.trim();
    if said == "works" {
        return Some(0);
    }
    said.strip_prefix("failed ")?.parse().ok().filter(|n| *n > 0)
}

/// Whether it has been seen to work with this version of Windows.
fn proven() -> bool {
    if STATE.load(Acquire) == UNKNOWN {
        let notes = Notes::open();
        let state = match notes.read() {
            Some(0) => GOOD,
            Some(n) if n >= TRIES => BAD,
            before => {
                let good = tried();
                crate::log!("the compositor {} glass with views of what is behind it", if good { "provides" } else { "cannot provide" });
                notes.write(if good { 0 } else { before.unwrap_or(0) + 1 });
                if good {
                    GOOD
                } else {
                    AWAY
                }
            }
        };
        STATE.store(state, Release);
    }
    STATE.load(Acquire) == GOOD
}

/// See whether it works by now. This takes a moment, so it is not for a thread that anybody waits for.
pub fn again() -> bool {
    let good = away() && tried();
    if good {
        crate::log!("the compositor provides glass with views again");
        Notes::open().write(0);
        STATE.store(GOOD, Release);
    }
    good
}

/// Whether any display is set to HDR.
fn bright() -> bool {
    let look = || -> Result<bool> {
        unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1()?;
            let hdr = |o: IDXGIOutput| {
                o.cast::<IDXGIOutput6>()
                    .and_then(|o| o.GetDesc1())
                    .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
            };
            let all = (0..).map_while(|i| f.EnumAdapters1(i).ok()).flat_map(|a| (0..).map_while(move |i| a.EnumOutputs(i).ok()));
            Ok(all.into_iter().any(hdr))
        }
    };
    look().unwrap_or(false)
}

/// Have another process find out, and come to no harm if that one does.
fn tried() -> bool {
    use std::os::windows::process::CommandExt;
    let Ok(me) = std::env::current_exe() else { return false };
    let Ok(mut c) = std::process::Command::new(me).arg("--check-glass").creation_flags(CREATE_NO_WINDOW.0).spawn() else { return false };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if let Ok(Some(s)) = c.try_wait() {
            return s.success();
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let _ = c.kill();
    false
}

/// See whether it works: a window that changes its colour, with another one in front that is to be left
/// out, both of them a few pixels in a corner of the screen.
pub fn check() -> bool {
    let run = || -> Result<bool> {
        let studio = Studio::open(Calls::find().ok_or(E_NOTIMPL)?)?;
        // The main display begins where the coordinates do.
        let r = irect(0, 0, 8, 8);
        let (paper, cover) = (Pane::new(r, true)?, Pane::new(r, true)?);
        let _ = win::leave_out(cover.0);
        cover.fill(0);
        let bell = Arc::<Inbox>::default();
        let mut view = studio.view(&Place { region: r, halve: 1, have: None, every: Duration::ZERO }, &bell)?;
        for want in [[200, 40, 90u8], [20, 90, 220]] {
            // The other way round in memory.
            paper.fill(u32::from_be_bytes([0, want[2], want[1], want[0]]));
            let (t, mut seen) = (Instant::now(), vec![]);
            loop {
                if view.collect(&studio, Instant::now()).is_some() {
                    let px = view.read(&studio)?;
                    let p = &px[px.len() / 2 + view.still.w as usize * 2..][..4];
                    if p[..3].iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12) {
                        break;
                    }
                    seen = p.to_vec();
                }
                if t.elapsed() > Duration::from_secs(3) {
                    crate::log!("a view from the compositor shows {seen:?} instead of {want:?}");
                    return Ok(false);
                }
                rest(&bell.bell, Duration::from_millis(20));
            }
        }
        Ok(true)
    };
    run().unwrap_or_else(|e| {
        crate::log!("no views from the compositor: {e}");
        false
    })
}

// ---- The thread -----------------------------------------------------------------------------------

/// How often to see which windows lie where, and whether a program has put a wallpaper behind them. More
/// often while somebody is moving something.
const ROUND: Duration = Duration::from_millis(250);
const DRAG: Duration = Duration::from_millis(30);
/// How long the first picture may take, and one that has been asked for.
const PATIENCE: Duration = Duration::from_secs(2);

/// Watch places on any display until nobody has asked for that in a while.
pub fn run(inbox: &Arc<Inbox>, mouth: Mouth) {
    let mut it = Mirror { mouth, watched: vec![], fails: 0, pictures: 0, looks: 0, asked: 0, round: Instant::now() };
    let ended = match Calls::find().filter(|_| proven()) {
        Some(c) => it.run(inbox, c),
        None => Err(E_NOTIMPL.into()),
    };
    if let Err(e) = ended {
        // Everybody has to look for another way, at least for now.
        if STATE.compare_exchange(GOOD, AWAY, AcqRel, Acquire).is_ok() {
            crate::log!("no more views from the compositor: {e}");
        }
        inbox.dismiss(it.watched.iter().map(|w| &w.spot), &it.mouth);
    }
    it.watched.clear();
    if crate::log::verbose() {
        crate::log!("live glass: {} looks at the compositor's views, {} pictures, {} asked for", it.looks, it.pictures, it.asked);
    }
}

struct Mirror {
    mouth: Mouth,
    watched: Vec<Watched>,
    /// Setbacks since the last picture.
    fails: u32,
    looks: u32,
    pictures: u32,
    asked: u32,
    round: Instant,
}

struct Watched {
    spot: Spot,
    view: Option<View>,
}

impl Mirror {
    fn run(&mut self, inbox: &Arc<Inbox>, calls: Calls) -> Result<()> {
        let mut studio: Option<Studio> = None;
        loop {
            if !self.attend(inbox, &mut studio) {
                return Ok(());
            }
            if let Err(e) = self.turn(inbox, calls, &mut studio) {
                self.fails += 1;
                if self.fails > 5 {
                    return Err(e);
                }
                if crate::log::verbose() {
                    crate::log!("a view from the compositor failed: {e}");
                }
                // The graphics card may have been reset, or a display taken away.
                self.watched.iter_mut().for_each(|w| w.view = None);
                studio = None;
                inbox.pause(Duration::from_millis(200));
            }
        }
    }

    /// Take in new orders. Returns false once nobody has been watching for a while.
    fn attend(&mut self, inbox: &Inbox, studio: &mut Option<Studio>) -> bool {
        let mut lingered = false;
        loop {
            let mut o = lock(&inbox.orders);
            if o.end {
                drop(o);
                inbox.dismiss(self.watched.iter().map(|w| &w.spot), &self.mouth);
                return false;
            }
            let (come, go) = (std::mem::take(&mut o.come), std::mem::take(&mut o.go));
            self.watched.retain(|w| !go.contains(&w.spot.id));
            self.watched.extend(come.into_iter().filter(|c| !go.contains(&c.0)).map(|c| Watched { spot: Spot::new(c), view: None }));
            if !self.watched.is_empty() {
                return true;
            }
            if std::mem::replace(&mut lingered, true) {
                o.closed = true;
                return false;
            }
            drop(o);
            // Memory on the graphics card is not for keeping in case somebody comes back.
            if let Some(s) = studio {
                s.trim();
            }
            let t = Instant::now();
            while t.elapsed() < LINGER && lock(&inbox.orders).come.is_empty() {
                rest(&inbox.bell, LINGER.saturating_sub(t.elapsed()));
            }
        }
    }

    /// Wait for something to happen, and deal with it.
    fn turn(&mut self, inbox: &Arc<Inbox>, calls: Calls, studio: &mut Option<Studio>) -> Result<()> {
        if studio.is_none() {
            *studio = Some(Studio::open(calls)?);
        }
        let Some(s) = studio else { return Ok(()) };
        for w in self.watched.iter_mut().filter(|w| w.view.is_none()) {
            w.view = Some(s.view(&w.spot.place, inbox)?);
        }
        // Until a place may be looked at again, nobody needs to hear of its pictures. Older versions of Windows
        // send them all the time, whether anything has changed or not.
        let held = button_down();
        let now = Instant::now();
        let round = self.round + if held { DRAG } else { ROUND };
        let mut next = round;
        for (w, v) in self.watched.iter().filter_map(|w| Some((w, w.view.as_ref()?))) {
            let due = w.spot.due(held).filter(|t| *t > now);
            v.asleep.store(due.is_some(), Release);
            next = due.or(v.owed).map_or(next, |t| t.min(next));
        }
        rest(&inbox.bell, next.saturating_duration_since(now));
        let now = Instant::now();
        let mut news = false;
        for w in &mut self.watched {
            let Some(v) = &mut w.view else { continue };
            if w.spot.due(held).is_some_and(|t| t > now) {
                continue;
            }
            v.asleep.store(false, Release);
            let come = v.collect(s, now);
            let late = come.is_none() && v.owed.is_some_and(|t| t <= now);
            if late {
                // Nothing newer came by itself. Asking for the same windows again brings a picture.
                (v.owed, v.without) = (None, None);
                s.sort(v)?;
                self.asked += 1;
            }
            if come == Some(Age::New) || late && v.unread {
                v.unread = false;
                self.looks += 1;
                let px = v.read(s)?;
                if w.spot.offer(v.still.w, v.still.h, px, now) {
                    self.pictures += 1;
                    self.fails = 0;
                    news = true;
                }
            } else if !v.seen && now.duration_since(v.since) > PATIENCE {
                // While the display sleeps there is nothing to be had.
                if somebody_there() {
                    return Err(Error::new(E_FAIL, "nothing came"));
                }
                v.since = now;
            } else if come.is_none() && v.changed.is_some_and(|t| now.duration_since(t) > PATIENCE) {
                // Having other windows to show always brings a picture, unless the service that sends them has
                // ended in the meantime. Nobody says so.
                v.changed = None;
                if somebody_there() {
                    return Err(Error::new(E_FAIL, "no more pictures come"));
                }
            }
        }
        if news {
            self.mouth.tell();
        }
        if now >= round {
            self.round = now;
            let desks = desks();
            for w in &mut self.watched {
                match &mut w.view {
                    Some(v) if v.desks == desks => s.sort(v)?,
                    _ => w.view = None,
                }
            }
        }
        Ok(())
    }
}

/// Whether anybody has touched the keyboard or the mouse in the last minute.
fn somebody_there() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        GetLastInputInfo(&mut i).as_bool() && windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) < 60_000
    }
}

/// Sleep until the bell rings, and do what every thread with windows has to.
fn rest(bell: &Bell, time: Duration) {
    unsafe {
        MsgWaitForMultipleObjectsEx(Some(&[bell.handle()]), time.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

// ---- Views ----------------------------------------------------------------------------------------

/// How many pictures Windows may have under way.
const BUFFERS: i32 = 2;

/// Where nobody will ever look.
const FAR: i32 = -12_000;

/// A window that nobody sees.
struct Pane(HWND);

impl Pane {
    /// `paper` for one that can be given a colour, as opposed to one that the compositor fills.
    fn new(r: IRect, paper: bool) -> Result<Pane> {
        unsafe {
            let me: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = w!("WapplesMirror");
            static KNOWN: OnceLock<u16> = OnceLock::new();
            KNOWN.get_or_init(|| {
                unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                    DefWindowProcW(h, m, w, l)
                }
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: class, ..Default::default() })
            });
            // Windows does not take pictures of a tool's windows, so what keeps the others out of the list of
            // windows to switch to, and off every taskbar, is that they are cloaked before they are shown.
            let ex = if paper { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST } else { WS_EX_NOREDIRECTIONBITMAP };
            let h = CreateWindowExW(ex, class, None, WS_POPUP, r.l, r.t, r.w(), r.h(), None, None, Some(me), None)?;
            let p = Pane(h);
            let on = BOOL::from(true);
            let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, 4);
            if !paper {
                DwmSetWindowAttribute(h, DWMWA_CLOAK, &on as *const _ as _, 4)?;
            }
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            Ok(p)
        }
    }

    /// `color` as 0xRRGGBB.
    fn fill(&self, color: u32) {
        unsafe {
            let dc = GetDC(Some(self.0));
            let b = CreateSolidBrush(COLORREF(color.swap_bytes() >> 8));
            FillRect(dc, &RECT { left: 0, top: 0, right: 9999, bottom: 9999 }, b);
            let _ = DeleteObject(b.into());
            ReleaseDC(Some(self.0), dc);
            let _ = GdiFlush();
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// The windows that make up the desktop, from the lowest up. Programs with wallpapers that move put
/// theirs into one of them, and older versions of Windows have another for that.
fn desks() -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let all = &mut *(l.0 as *mut Vec<isize>);
        if IsWindowVisible(h).as_bool() && matches!(win::class_name(h).as_str(), "WorkerW" | "Progman") {
            all.push(h.0 as isize);
        }
        true.into()
    }
    let mut all = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all.reverse();
    all
}

/// The windows that lie elsewhere. Without these the compositor has nothing to do when one of them
/// changes. It goes by the window that others belong to, so those count as well, but a window only lies
/// elsewhere if everything that belongs to it does. The second list is of those that are here, from the
/// highest down.
fn elsewhere(place: &IRect) -> (Vec<isize>, Vec<isize>) {
    struct Sort<'a> {
        place: &'a IRect,
        here: Vec<isize>,
        there: Vec<isize>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let s = &mut *(l.0 as *mut Sort);
        if IsWindowVisible(h).as_bool() {
            let to = if win::window_rect(h).intersects(s.place) { &mut s.here } else { &mut s.there };
            let mut w = h;
            for _ in 0..8 {
                to.push(w.0 as isize);
                match GetWindow(w, GW_OWNER) {
                    Ok(o) if IsWindowVisible(o).as_bool() => w = o,
                    _ => break,
                }
            }
        }
        true.into()
    }
    let mut s = Sort { place, here: vec![], there: vec![] };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
    }
    s.there.retain(|w| !s.here.contains(w));
    s.there.sort_unstable();
    s.there.dedup();
    (s.there, s.here)
}

/// What it takes to have views, and pictures of them.
struct Studio {
    calls: Calls,
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    device: IDirect3DDevice,
    dcomp: IDCompositionDesktopDevice,
    items: IGraphicsCaptureItemInterop,
}

/// One place on the screen without the glass in front of it.
struct View {
    still: Still,
    whole: IRect,
    pool: Direct3D11CaptureFramePool,
    token: i64,
    session: GraphicsCaptureSession,
    parts: Vec<isize>,
    /// The number of the part with all windows, and which ones it goes without.
    windows: isize,
    without: Option<Vec<isize>>,
    /// The windows that were there then.
    with: Vec<isize>,
    place: IRect,
    _target: IDCompositionTarget,
    _pane: Pane,
    desks: Vec<isize>,
    since: Instant,
    seen: bool,
    /// Nobody needs to hear of new pictures at the moment.
    asleep: Arc<AtomicBool>,
    /// When to ask for a picture, if none has come until then.
    owed: Option<Instant>,
    /// Since when it has had other windows to show without sending a picture.
    changed: Option<Instant>,
    /// When pictures were last collected, and whether the newest of them had been waiting for too long.
    collected: Instant,
    unread: bool,
}

#[derive(PartialEq)]
enum Age {
    New,
    /// It has been waiting for a while, so there may be a newer one.
    Old,
}

impl Studio {
    fn open(calls: Calls) -> Result<Studio> {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let (d3d, ctx, _) = create_device()?;
            if let Ok(m) = d3d.cast::<ID3D11Multithread>() {
                let _ = m.SetMultithreadProtected(true);
            }
            let dxgi: IDXGIDevice = d3d.cast()?;
            Ok(Studio {
                calls,
                device: CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?,
                dcomp: DCompositionCreateDevice3(&dxgi)?,
                items: windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?,
                d3d,
                ctx,
            })
        }
    }

    fn trim(&self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.d3d.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    /// Open a view of a place. Its bell rings whenever something there has changed.
    fn view(&self, p: &Place, inbox: &Arc<Inbox>) -> Result<View> {
        // The compositor does the first halving, which leaves it less to draw.
        let first = p.halve.min(1);
        let (w, h) = ((p.region.w() >> first).max(1), (p.region.h() >> first).max(1));
        let still = Still::new(&self.d3d, w as u32, h as u32, p.halve - first, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        let src = RECT { left: p.region.l, top: p.region.t, right: p.region.r, bottom: p.region.b };
        unsafe {
            let pane = Pane::new(irect(FAR, FAR, FAR + w, FAR + h), false)?;
            // Without this the compositor refuses. It also keeps one view out of another.
            if !win::leave_out(pane.0) {
                return Err(E_FAIL.into());
            }
            let target = self.dcomp.CreateTargetForHwnd(pane.0, true)?;
            let root = self.dcomp.CreateVisual()?;
            let mut parts = vec![];
            // "Not above" nothing in particular means on top of all there is.
            let mut add = |raw: *mut c_void, id: isize| {
                parts.push(id);
                root.AddVisual(&IDCompositionVisual2::from_raw(raw), false, None)
            };
            let desks = desks();
            for d in desks.iter().filter(|d| win::window_rect(HWND(**d as _)).covers(&p.region)) {
                let (mut raw, mut id) = (std::ptr::null_mut(), 0);
                let to = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | AS_ON_SCREEN,
                    rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
                    rcSource: within(&src, HWND(*d as _)),
                    opacity: 255,
                    fVisible: true.into(),
                    fSourceClientAreaOnly: false.into(),
                };
                if (self.calls.one)(pane.0, HWND(*d as _), 2, &to, self.dcomp.as_raw(), &mut raw, &mut id).is_ok() && !raw.is_null() {
                    add(raw, id)?;
                }
            }
            let (mut raw, mut id) = (std::ptr::null_mut(), 0);
            (self.calls.all)(pane.0, self.dcomp.as_raw(), &mut raw, &mut id).ok()?;
            if raw.is_null() {
                return Err(E_POINTER.into());
            }
            add(raw, id)?;
            target.SetRoot(&root)?;
            self.dcomp.Commit()?;

            let item: GraphicsCaptureItem = self.items.CreateForWindow(pane.0)?;
            let size = SizeInt32 { Width: w, Height: h };
            let pool =
                Direct3D11CaptureFramePool::CreateFreeThreaded(&self.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, BUFFERS, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            let asleep = Arc::new(AtomicBool::new(false));
            let (theirs, quiet) = (inbox.clone(), asleep.clone());
            let token = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                if !quiet.load(Acquire) {
                    theirs.bell.ring();
                }
                Ok(())
            }))?;
            session.StartCapture()?;
            let mut v = View {
                still,
                whole: irect(0, 0, w, h),
                pool,
                token,
                session,
                parts,
                windows: id,
                without: None,
                with: vec![],
                place: p.region,
                _target: target,
                _pane: pane,
                desks,
                since: Instant::now(),
                seen: false,
                asleep,
                owed: None,
                changed: None,
                collected: Instant::now(),
                unread: false,
            };
            self.sort(&mut v)?;
            Ok(v)
        }
    }

    /// Have a view show the windows that lie there, and the ones that are yet to come. The desktop is not one
    /// of them, for it has a part of its own.
    fn sort(&self, v: &mut View) -> Result<()> {
        let (mut out, here) = elsewhere(&v.place);
        out.extend(&v.desks);
        // Windows 10 shows the windows that there were when it was asked, and has to be asked again for any other.
        let other = win::os_build() < 22000 && v.with != here;
        let same = v.without.as_ref() == Some(&out);
        if same && !other {
            return Ok(());
        }
        v.with = here;
        let p = &v.place;
        let src = RECT { left: p.l, top: p.t, right: p.r, bottom: p.b };
        let size = SIZE { cx: v.whole.r, cy: v.whole.b };
        unsafe {
            // A window's handle is as wide as a number.
            (self.calls.show)(v.windows, std::ptr::null(), 0, out.as_ptr() as _, out.len() as u32, &src, &size, EVERYTHING).ok()?;
            self.dcomp.Commit()?;
        }
        v.without = Some(out);
        if !same {
            v.changed.get_or_insert_with(Instant::now);
        }
        Ok(())
    }
}

/// A part of the screen, as seen from a window's upper left corner.
fn within(r: &RECT, h: HWND) -> RECT {
    let w = win::window_rect(h);
    RECT { left: r.left - w.l, top: r.top - w.t, right: r.right - w.l, bottom: r.bottom - w.t }
}

impl View {
    /// Keep the newest picture, if any have come since the last time.
    fn collect(&mut self, s: &Studio, now: Instant) -> Option<Age> {
        let before = std::mem::replace(&mut self.collected, now);
        let (mut last, mut n) = (None, 0);
        while let Ok(f) = self.pool.TryGetNextFrame() {
            n += 1;
            if let Some(old) = last.replace(f) {
                let _ = old.Close();
            }
        }
        let f = last?;
        self.changed = None;
        let tex = || -> Result<ID3D11Texture2D> { unsafe { f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface() } };
        let good = tex().map(|t| self.still.keep(&s.ctx, &t, &self.whole)).is_ok();
        let _ = f.Close();
        self.seen |= good;
        // With all of them waiting here, there was none to put a newer picture in. That one comes now, if more
        // are coming anyway, or else it has to be asked for.
        let full = n >= BUFFERS;
        self.owed = full.then(|| now + Duration::from_millis(100));
        self.unread = full && now.duration_since(before) > Duration::from_millis(60);
        good.then_some(if self.unread { Age::Old } else { Age::New })
    }

    fn read(&self, s: &Studio) -> Result<Vec<u8>> {
        let mut px = Vec::with_capacity((self.still.w * self.still.h * 4) as usize);
        self.still.read(&s.ctx, |_, row| px.extend_from_slice(row))?;
        Ok(px)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
        for p in &self.parts {
            unsafe {
                let _ = DwmUnregisterThumbnail(*p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_found_out_holds_for_the_same_windows_only() {
        let here = "0.5.1 on 26100.1: ";
        assert_eq!(known("0.5.1 on 26100.1: works", here), Some(0));
        assert_eq!(known("0.5.1 on 26100.1: failed 3\r\n", here), Some(3));
        // After an update, or with anything else in there, it is found out anew.
        assert_eq!(known("0.5.1 on 26100.2: works", here), None);
        assert_eq!(known("0.5.1 on 26100.1: failed 0", here), None);
        assert_eq!(known("0.5.1 on 26100.1: ", here), None);
        assert_eq!(known("", here), None);
    }
}
