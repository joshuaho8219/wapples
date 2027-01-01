//! Temporary: what the compositor can hand over of the windows behind one of ours, third round.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    std::process::exit(match p::run() {
        Ok(()) => 0,
        Err(e) => {
            println!("gave up: {e:?}");
            1
        }
    });
}

#[cfg(windows)]
mod p {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use windows::core::*;
    use windows::Graphics::Capture::*;
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::DirectComposition::*;
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::System::WinRT::Direct3D11::*;
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::*;
    use windows::Win32::UI::HiDpi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    type Thumb = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
    type Many = unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
    type Update = unsafe extern "system" fn(isize, *const HWND, u32, *const HWND, u32, *const RECT, *const SIZE, u32) -> HRESULT;

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_PAINT {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let b = CreateSolidBrush(COLORREF(GetWindowLongPtrW(h, GWLP_USERDATA) as u32));
            FillRect(dc, &r, b);
            let _ = DeleteObject(b.into());
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }

    unsafe fn make(ex: WINDOW_EX_STYLE, name: PCWSTR, x: i32, y: i32, w: i32, h: i32, color: u32) -> Result<HWND> {
        let i: HINSTANCE = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: i, lpszClassName: w!("WapplesProbe"), ..Default::default() };
        RegisterClassW(&c);
        let hwnd = CreateWindowExW(ex, w!("WapplesProbe"), name, WS_POPUP, x, y, w, h, None, None, Some(i), None)?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, color as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(hwnd)
    }

    unsafe fn paint(h: HWND, color: u32) {
        SetWindowLongPtrW(h, GWLP_USERDATA, color as isize);
        let _ = InvalidateRect(Some(h), None, true);
        let _ = UpdateWindow(h);
    }

    fn pump(ms: u64) {
        let t = Instant::now();
        loop {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            if t.elapsed() >= Duration::from_millis(ms) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    unsafe fn screen(x: i32, y: i32) -> String {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        format!("{},{},{}", c & 255, c >> 8 & 255, c >> 16 & 255)
    }

    unsafe fn unpeek(h: HWND, on: bool) {
        let v = BOOL::from(on);
        if let Err(e) = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &v as *const _ as _, 4) {
            println!("   excluded from peek: {e:?}");
        }
    }

    const GREEN: u32 = 0x3cbe28;
    const BLUE: u32 = 0xdc3c28;
    const WHITE: u32 = 0xffffff;
    const RED: u32 = 0x2828dc;

    struct Kit {
        d3d: ID3D11Device,
        ctx: ID3D11DeviceContext,
        dcomp: IDCompositionDesktopDevice,
        thumb: Thumb,
        many: Many,
        update: Update,
    }

    struct Eye<'a> {
        kit: &'a Kit,
        pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
    }

    impl Drop for Eye<'_> {
        fn drop(&mut self) {
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }

    impl<'a> Eye<'a> {
        fn open(kit: &'a Kit, item: &GraphicsCaptureItem) -> Result<Eye<'a>> {
            unsafe {
                let s = item.Size()?;
                let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&kit.d3d.cast::<IDXGIDevice>()?)?.cast()?;
                let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, s)?;
                let session = pool.CreateCaptureSession(item)?;
                let _ = session.SetIsCursorCaptureEnabled(false);
                println!("   an item of {} x {}, without a border: {:?}", s.Width, s.Height, session.SetIsBorderRequired(false).map_err(|e| e.code()));
                Ok(Eye { kit, pool, session })
            }
        }

        /// The newest picture within a time, how many there were, and when the first came.
        unsafe fn look(&self, ms: u64, at: &[(i32, i32)]) -> (u32, String, u128) {
            let (t, mut n, mut last, mut when) = (Instant::now(), 0, None, 0);
            while t.elapsed() < Duration::from_millis(ms) {
                pump(0);
                while let Ok(f) = self.pool.TryGetNextFrame() {
                    n += 1;
                    if n == 1 {
                        when = t.elapsed().as_millis();
                    }
                    last = Some(f);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let Some(f) = last else { return (0, "nothing".into(), 0) };
            (n, self.read(&f, at).unwrap_or_else(|e| format!("{e:?}")), when)
        }

        unsafe fn read(&self, f: &Direct3D11CaptureFrame, at: &[(i32, i32)]) -> Result<String> {
            let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            t.GetDesc(&mut d);
            let sd = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, MiscFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..d };
            let mut st = None;
            self.kit.d3d.CreateTexture2D(&sd, None, Some(&mut st))?;
            let st = st.unwrap();
            self.kit.ctx.CopyResource(&st, &t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.kit.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut out = format!("{}x{}:", d.Width, d.Height);
            for (x, y) in at {
                if (*x as u32) < d.Width && (*y as u32) < d.Height {
                    let p = (m.pData as *const u8).add(*y as usize * m.RowPitch as usize + *x as usize * 4);
                    out += &format!(" {},{},{}/{}", *p.add(2), *p.add(1), *p, *p.add(3));
                }
            }
            self.kit.ctx.Unmap(&st, 0);
            Ok(out)
        }

        /// How long until a picture shows this colour at a place.
        unsafe fn until(&self, at: (i32, i32), rgb: &str) -> Option<u128> {
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(800) {
                pump(0);
                while let Ok(f) = self.pool.TryGetNextFrame() {
                    let when = t.elapsed().as_millis();
                    if self.read(&f, &[at]).is_ok_and(|s| s.contains(rgb)) {
                        return Some(when);
                    }
                }
                std::thread::sleep(Duration::from_micros(500));
            }
            None
        }
    }

    unsafe fn busy(p: HANDLE) -> u64 {
        let (mut a, mut b, mut k, mut u) = Default::default();
        let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        (n(k) + n(u)) / 10_000
    }

    /// The compositor's process.
    unsafe fn compositor() -> HANDLE {
        use windows::Win32::System::ProcessStatus::*;
        let mut ids = [0u32; 2048];
        let mut used = 0;
        let _ = EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut used);
        let mut all = vec![];
        for id in &ids[..used as usize / 4] {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *id) else { continue };
            let mut name = [0u16; 260];
            let mut n = 260;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n).is_ok()
                && String::from_utf16_lossy(&name[..n as usize]).to_lowercase().ends_with("\\dwm.exe")
            {
                all.push(h);
            } else {
                let _ = CloseHandle(h);
            }
        }
        // There may be one for each session: the one that has worked the most is ours.
        all.into_iter().max_by_key(|h| busy(*h)).unwrap_or_default()
    }

    struct Pane {
        h: HWND,
        _target: IDCompositionTarget,
        root: IDCompositionVisual2,
        ids: Vec<isize>,
    }

    impl Kit {
        unsafe fn pane(&self, h: HWND) -> Result<Pane> {
            unpeek(h, true);
            let target = self.dcomp.CreateTargetForHwnd(h, true)?;
            let root = self.dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            self.dcomp.Commit()?;
            Ok(Pane { h, _target: target, root, ids: vec![] })
        }

        /// One window's picture, here the desktop's.
        unsafe fn add_one(&self, p: &mut Pane, of: HWND, src: RECT, dst: SIZE) -> HRESULT {
            let (mut raw, mut id) = (std::ptr::null_mut(), 0isize);
            let pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | 0x400_0000,
                rcDestination: RECT { left: 0, top: 0, right: dst.cx, bottom: dst.cy },
                rcSource: src,
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            let r = (self.thumb)(p.h, of, 2, &pr, self.dcomp.as_raw(), &mut raw, &mut id);
            if r.is_ok() && !raw.is_null() {
                let _ = p.root.AddVisual(&IDCompositionVisual2::from_raw(raw), false, None);
                p.ids.push(id);
            }
            r
        }

        unsafe fn add_all(&self, p: &mut Pane) -> Result<isize> {
            let (mut raw, mut id) = (std::ptr::null_mut(), 0isize);
            (self.many)(p.h, self.dcomp.as_raw(), &mut raw, &mut id).ok()?;
            p.root.AddVisual(&IDCompositionVisual2::from_raw(raw), true, None)?;
            self.dcomp.Commit()?;
            p.ids.push(id);
            Ok(id)
        }
    }

    pub fn run() -> Result<()> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            println!("build {}", wapples::sys::win::os_build());
            let (mut d, mut c) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
            let (d3d, ctx) = (d.ok_or(E_FAIL)?, c.ok_or(E_FAIL)?);
            let dcomp: IDCompositionDesktopDevice = DCompositionCreateDevice3(&d3d.cast::<IDXGIDevice>()?)?;
            let lib = LoadLibraryW(w!("dwmapi.dll"))?;
            let at = |n: usize| GetProcAddress(lib, PCSTR(n as *const u8));
            let (thumb, many, update): (Option<Thumb>, Option<Many>, Option<Update>) =
                (std::mem::transmute(at(147)), std::mem::transmute(at(163)), std::mem::transmute(at(164)));
            let kit = Kit { d3d, ctx, dcomp, thumb: thumb.ok_or(E_NOTIMPL)?, many: many.ok_or(E_NOTIMPL)?, update: update.ok_or(E_NOTIMPL)? };
            let dwm = compositor();
            println!("the compositor has used {} ms so far", busy(dwm));

            // All within 1024 x 768.
            let plain = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let behind = make(plain | WS_EX_TOPMOST, w!("Behind"), 100, 200, 600, 300, GREEN)?;
            let dock = make(plain | WS_EX_TOPMOST, w!("Dock"), 200, 420, 300, 50, WHITE)?;
            let away = make(plain | WS_EX_TOPMOST, w!("Away"), 20, 560, 120, 100, RED)?;
            let h = make(plain | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, w!("Pane"), 710, 20, 300, 150, 0)?;
            pump(400);
            println!("on screen: behind {}, dock {}, wallpaper {}", screen(350, 300), screen(350, 445), screen(350, 520));
            // The part of the screen from 200,380 to 500,530: the dock on green down to 500, and the wallpaper below.
            let (src, dst) = (RECT { left: 200, top: 380, right: 500, bottom: 530 }, SIZE { cx: 300, cy: 150 });
            let see = || format!("where the dock is {}, beside it {}, below {}", screen(860, 85), screen(720, 40), screen(860, 160));
            let mut pane = kit.pane(h)?;
            let id = kit.add_all(&mut pane)?;
            let set = |id: isize, yes: &[HWND], no: &[HWND], src: &RECT, dst: &SIZE, flags: u32| {
                let p = |l: &[HWND]| if l.is_empty() { std::ptr::null() } else { l.as_ptr() };
                let r = (kit.update)(id, p(yes), yes.len() as u32, p(no), no.len() as u32, src, dst, flags);
                let _ = kit.dcomp.Commit();
                r
            };
            for (name, yes, no, flags) in [
                ("everything", &[][..], &[][..], 1),
                ("without the dock", &[], &[dock], 1),
                ("without the dock, 3", &[], &[dock], 3),
                ("without the dock, 0", &[], &[dock], 0),
                ("only the one behind, 0", &[behind], &[], 0),
            ] {
                let r = set(id, yes, no, &src, &dst, flags);
                pump(200);
                println!("1. {name}: {r:?}: {}", see());
            }
            unpeek(dock, true);
            let r = set(id, &[], &[], &src, &dst, 1);
            pump(200);
            println!("2. the dock marked, no lists: {r:?}: {}", see());
            let desk = FindWindowW(w!("Progman"), None)?;
            let r = kit.add_one(&mut pane, desk, src, dst);
            let _ = kit.dcomp.Commit();
            pump(200);
            println!("   with the desktop below it: {r:?}: {}", see());
            paint(behind, BLUE);
            pump(200);
            println!("   turned blue: {}", see());
            let _ = SetWindowPos(behind, None, 300, 200, 600, 300, SWP_NOZORDER | SWP_NOACTIVATE);
            pump(200);
            println!("   moved right by 200: {}", see());
            let _ = SetWindowPos(behind, None, 100, 200, 600, 300, SWP_NOZORDER | SWP_NOACTIVATE);
            paint(behind, GREEN);
            let late = make(plain | WS_EX_TOPMOST, w!("Late"), 180, 390, 60, 60, 0x0080ff)?;
            pump(200);
            println!("   another window opened: {}", see());
            let _ = DestroyWindow(late);
            pump(200);
            println!("   and closed: {}", see());

            // A wallpaper that is alive, where such programs put theirs.
            let mut out = 0usize;
            SendMessageTimeoutW(desk, 0x052c, WPARAM(0xd), LPARAM(1), SMTO_NORMAL, 1000, Some(&mut out));
            let inside = GetWindowLongPtrW(desk, GWL_EXSTYLE) & 0x200000 != 0;
            let mut host = desk;
            let mut icons = FindWindowExW(Some(desk), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
            if !inside {
                let mut w = HWND::default();
                while let Ok(n) = FindWindowExW(None, Some(w), w!("WorkerW"), None) {
                    w = n;
                    if let Ok(v) = FindWindowExW(Some(w), None, w!("SHELLDLL_DefView"), None) {
                        icons = v;
                        host = FindWindowExW(None, Some(w), w!("WorkerW"), None).unwrap_or(desk);
                    }
                }
            }
            println!("3. the desktop is one window: {inside}, the host is {host:?}, Progman is {desk:?}, the icons are in {icons:?}");
            let wall = make(WS_EX_TOOLWINDOW, w!("Wall"), 0, 0, 1024, 768, RED)?;
            SetWindowLongPtrW(wall, GWL_STYLE, 0x5400_0000);
            let _ = SetParent(wall, Some(host));
            if inside {
                SetWindowLongPtrW(wall, GWL_EXSTYLE, 0x80000);
                let _ = SetLayeredWindowAttributes(wall, COLORREF(0), 255, LWA_ALPHA);
            }
            let _ = SetWindowPos(wall, if inside { Some(icons) } else { None }, 0, 0, 1024, 768, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            paint(wall, RED);
            pump(400);
            println!("   on screen below: {}; the pane: {}", screen(350, 520), see());
            if host != desk {
                let r = kit.add_one(&mut pane, host, src, dst);
                let _ = kit.dcomp.Commit();
                pump(200);
                println!("   with its host as well: {r:?}: {}", see());
            }
            paint(wall, 0x00c8c8);
            pump(300);
            println!("   turned yellow: on screen {}; the pane: {}", screen(350, 520), see());

            // As pictures.
            println!("capture supported: {:?}", GraphicsCaptureSession::IsSupported());
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let spots = [(150, 65), (10, 20), (150, 140)];
            let half = SIZE { cx: 150, cy: 75 };
            for (name, x, size, small) in [("on screen", 710, dst, false), ("off screen", -9000, dst, false), ("off screen, half the size", -9000, half, true)] {
                println!("4. {name}");
                // It may only be chosen while it is an ordinary window.
                let w = make(WS_EX_NOREDIRECTIONBITMAP, w!("View"), x, 20, size.cx, size.cy, 0)?;
                let t0 = Instant::now();
                let item: Result<GraphicsCaptureItem> = interop.CreateForWindow(w);
                let Ok(item) = item.inspect_err(|e| println!("   no: {e:?}")) else { continue };
                SetWindowLongPtrW(w, GWL_EXSTYLE, (plain | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT).0 as isize);
                let _ = SetWindowPos(w, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                let mut p = kit.pane(w)?;
                let _ = kit.add_one(&mut p, desk, src, size);
                if host != desk {
                    let _ = kit.add_one(&mut p, host, src, size);
                }
                let id = kit.add_all(&mut p)?;
                println!("   all windows: {:?}", set(id, &[], &[], &src, &size, 1));
                let e = match Eye::open(&kit, &item) {
                    Ok(e) => e,
                    Err(e) => {
                        println!("   no: {e:?}");
                        continue;
                    }
                };
                if let Err(e) = e.session.StartCapture() {
                    println!("   will not start: {e:?}");
                    continue;
                }
                let spots = spots.map(|(x, y)| if small { (x / 2, y / 2) } else { (x, y) });
                let a = e.look(500, &spots);
                println!("   first: {} pictures, {} after {} ms, {} ms since the beginning", a.0, a.1, a.2, t0.elapsed().as_millis() - 500 + a.2);
                paint(behind, BLUE);
                let a = e.look(300, &spots);
                println!("   turned blue: {} pictures, {} after {} ms", a.0, a.1, a.2);
                let mut lag = vec![];
                for i in 0..10 {
                    paint(behind, if i % 2 == 0 { GREEN } else { BLUE });
                    lag.push(e.until(spots[0], if i % 2 == 0 { "40,190,60" } else { "40,60,220" }).map_or(-1, |m| m as i64));
                    pump(37);
                }
                println!("   delays in ms: {lag:?}");
                println!("   nothing happens: {} pictures in 1 s", e.look(1000, &spots).0);
                let mut n = 0;
                for i in 0..20 {
                    paint(away, if i % 2 == 0 { GREEN } else { RED });
                    n += e.look(33, &[]).0;
                }
                println!("   something happens elsewhere 20 times: {n} pictures");
                let (ours, its) = (busy(GetCurrentProcess()), busy(dwm));
                let (mut n, mut i, t) = (0, 0, Instant::now());
                while t.elapsed() < Duration::from_millis(2500) {
                    paint(behind, if i % 2 == 0 { GREEN } else { BLUE });
                    i += 1;
                    n += e.look(32, &[]).0;
                }
                println!("   changing {i} times in 2.5 s: {n} pictures; we took {} ms, the compositor {} ms", busy(GetCurrentProcess()) - ours, busy(dwm) - its);
                paint(behind, GREEN);
                drop(e);
                p.ids.iter().for_each(|i| {
                    let _ = DwmUnregisterThumbnail(*i);
                });
                let _ = DestroyWindow(w);
                pump(150);
            }
            // The same changes with nobody watching, and with the way it has been done so far.
            let _ = DestroyWindow(h);
            pump(200);
            for (name, dda) in [("nobody watches", false), ("desktop duplication", true)] {
                let dup = if dda {
                    let a: IDXGIAdapter = kit.d3d.cast::<IDXGIDevice>()?.GetAdapter()?;
                    let found = a.EnumOutputs(0).and_then(|o| o.cast::<IDXGIOutput1>()).and_then(|o| o.DuplicateOutput(&kit.d3d));
                    println!("   duplication: {:?}", found.as_ref().map(|_| ()).map_err(|e| e.code()));
                    found.ok()
                } else {
                    None
                };
                let (ours, its) = (busy(GetCurrentProcess()), busy(dwm));
                let (mut n, mut i, t) = (0, 0, Instant::now());
                while t.elapsed() < Duration::from_millis(2500) {
                    paint(behind, if i % 2 == 0 { GREEN } else { BLUE });
                    i += 1;
                    let w = Instant::now();
                    while w.elapsed() < Duration::from_millis(32) {
                        pump(0);
                        if let Some(d) = &dup {
                            let (mut info, mut res) = (Default::default(), None);
                            if d.AcquireNextFrame(8, &mut info, &mut res).is_ok() {
                                n += (info.LastPresentTime != 0) as u32;
                                drop(res);
                                let _ = d.ReleaseFrame();
                            }
                        } else {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                }
                println!("5. {name}, changing {i} times in 2.5 s: {n} pictures; we took {} ms, the compositor {} ms", busy(GetCurrentProcess()) - ours, busy(dwm) - its);
            }

            // Without any window: a visual of the newer kind, captured by itself.
            let r = (|| -> Result<String> {
                use windows::UI::Composition::*;
                let o = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
                let _queue = CreateDispatcherQueueController(o)?;
                let compositor = Compositor::new()?;
                let w = make(plain | WS_EX_NOREDIRECTIONBITMAP, w!("Nobody"), -9000, 20, 300, 150, 0)?;
                unpeek(w, true);
                let (mut raw, mut id) = (std::ptr::null_mut(), 0isize);
                let r = (kit.many)(w, compositor.as_raw(), &mut raw, &mut id);
                println!("6. a visual from the newer compositor: {r:?} {}", !raw.is_null());
                r.ok()?;
                let v: Visual = IUnknown::from_raw(raw).cast()?;
                let src = RECT { left: 200, top: 380, right: 500, bottom: 530 };
                println!("   its contents: {:?}", (kit.update)(id, std::ptr::null(), 0, std::ptr::null(), 0, &src, &dst, 1));
                v.SetSize(windows_numerics::Vector2 { X: 300.0, Y: 150.0 })?;
                let item = GraphicsCaptureItem::CreateFromVisual(&v)?;
                let e = Eye::open(&kit, &item)?;
                e.session.StartCapture()?;
                let a = e.look(500, &spots);
                paint(behind, BLUE);
                let b = e.look(300, &spots);
                Ok(format!("first {} pictures, {}; turned blue: {}, {}", a.0, a.1, b.0, b.1))
            })();
            println!("   {r:?}");
            let _ = DestroyWindow(wall);
            println!("done");
            Ok(())
        }
    }
}
