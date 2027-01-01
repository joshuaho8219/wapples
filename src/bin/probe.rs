//! Temporary: what the compositor can hand over of the windows behind one of ours, third round.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--check-glass") {
        std::process::exit(!wapples::gfx::live::check() as i32);
    }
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
                let _ = p.root.AddVisual(&IDCompositionVisual2::from_raw(raw), true, None);
                p.ids.push(id);
            }
            r
        }

        unsafe fn add_all(&self, p: &mut Pane) -> Result<isize> {
            let (mut raw, mut id) = (std::ptr::null_mut(), 0isize);
            (self.many)(p.h, self.dcomp.as_raw(), &mut raw, &mut id).ok()?;
            p.root.AddVisual(&IDCompositionVisual2::from_raw(raw), false, None)?;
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

            // The real thing, in this process.
            for _ in 0..2 {
                let t = Instant::now();
                println!("0. the program's own check: {} in {} ms", wapples::gfx::live::check(), t.elapsed().as_millis());
            }
            let held = |p: HANDLE| {
                use windows::Win32::System::ProcessStatus::*;
                let mut m = PROCESS_MEMORY_COUNTERS::default();
                let _ = GetProcessMemoryInfo(p, &mut m, size_of_val(&m) as u32);
                let mut n = 0;
                let _ = GetProcessHandleCount(p, &mut n);
                (m.PagefileUsage / 1024, n)
            };
            let (a, b) = (held(GetCurrentProcess()), held(dwm));
            let t = Instant::now();
            let good = (0..20).filter(|_| wapples::gfx::live::check()).count();
            let (c, d) = (held(GetCurrentProcess()), held(dwm));
            println!("   20 more: {good} good, {} ms each; we hold {} KB and {} handles more, the compositor {} KB and {}", t.elapsed().as_millis() / 20,
                c.0 as i64 - a.0 as i64, c.1 as i64 - a.1 as i64, d.0 as i64 - b.0 as i64, d.1 as i64 - b.1 as i64);

            // Nothing in front of the wallpaper.
            unsafe extern "system" fn away(h: HWND, _: LPARAM) -> BOOL {
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                let mut c = [0u16; 64];
                let n = GetClassNameW(h, &mut c) as usize;
                let name = String::from_utf16_lossy(&c[..n]);
                if IsWindowVisible(h).as_bool() && r.right - r.left > 300 && r.bottom - r.top > 200 && name != "Progman" && name != "WorkerW" {
                    println!("   put away: {name}");
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                true.into()
            }
            let _ = EnumWindows(Some(away), LPARAM(0));
            pump(500);
            // All within 1024 x 768.
            let plain = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let behind = make(plain | WS_EX_TOPMOST, w!("Behind"), 100, 200, 600, 300, GREEN)?;
            let dock = make(plain | WS_EX_TOPMOST, w!("Dock"), 200, 420, 300, 50, WHITE)?;
            unpeek(dock, true);
            let other = make(plain | WS_EX_TOPMOST, w!("Other"), 20, 560, 120, 100, RED)?;
            pump(400);
            println!("on screen: behind {}, dock {}, wallpaper {}", screen(350, 300), screen(350, 445), screen(350, 520));
            let (src, dst) = (RECT { left: 200, top: 380, right: 500, bottom: 530 }, SIZE { cx: 300, cy: 150 });
            let desk = FindWindowW(w!("Progman"), None)?;
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let spots = [(150, 65), (10, 20), (150, 140)];

            // In which order may it be made a window that nobody can switch to?
            let quiet = (plain | WS_EX_NOREDIRECTIONBITMAP).0 as isize;
            for way in ["changed after the start", "changed before the session", "never shown while ordinary", "a tool from the start", "cloaked after the start", "left ordinary"] {
                let go = || -> Result<String> {
                    let tool = way.starts_with("a tool");
                    let ex = if tool { plain | WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_NOREDIRECTIONBITMAP };
                    let w = make(ex, w!(""), -9000, 20, dst.cx, dst.cy, 0)?;
                    if way.starts_with("never") {
                        let _ = ShowWindow(w, SW_HIDE);
                    }
                    let mut p = kit.pane(w)?;
                    let _ = kit.add_one(&mut p, desk, src, dst);
                    let id = kit.add_all(&mut p)?;
                    (kit.update)(id, std::ptr::null(), 0, std::ptr::null(), 0, &src, &dst, 1).ok()?;
                    kit.dcomp.Commit()?;
                    let item: GraphicsCaptureItem = interop.CreateForWindow(w).inspect_err(|_| print!("   (no item) "))?;
                    if way.contains("before") {
                        SetWindowLongPtrW(w, GWL_EXSTYLE, quiet);
                    }
                    let e = Eye::open(&kit, &item).inspect_err(|_| print!("   (no session) "))?;
                    e.session.StartCapture().inspect_err(|_| print!("   (no start) "))?;
                    if way.contains("after the start") && !way.contains("cloaked") || way.starts_with("never") {
                        SetWindowLongPtrW(w, GWL_EXSTYLE, quiet);
                    }
                    if way.contains("cloaked") {
                        let on = BOOL::from(true);
                        DwmSetWindowAttribute(w, DWMWA_CLOAK, &on as *const _ as _, 4)?;
                    }
                    let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
                    let a = e.look(400, &spots);
                    pump(300);
                    paint(behind, BLUE);
                    let b = e.look(400, &spots);
                    paint(behind, GREEN);
                    pump(100);
                    drop(e);
                    p.ids.iter().for_each(|i| {
                        let _ = DwmUnregisterThumbnail(*i);
                    });
                    let _ = DestroyWindow(w);
                    Ok(format!("{} pictures, {}; blue: {}, {} after {} ms", a.0, a.1, b.0, b.1, b.2))
                };
                println!("1. {way}: {:?}", go());
                pump(100);
            }

            // A recorder that works by duplication: does it see the dock?
            let a: IDXGIAdapter = kit.d3d.cast::<IDXGIDevice>()?.GetAdapter()?;
            let dup = a.EnumOutputs(0).and_then(|o| o.cast::<IDXGIOutput1>()).and_then(|o| o.DuplicateOutput(&kit.d3d));
            if let Ok(d) = &dup {
                let (mut info, mut res) = (Default::default(), None);
                for _ in 0..20 {
                    paint(other, GREEN);
                    pump(30);
                    if d.AcquireNextFrame(200, &mut info, &mut res).is_ok() {
                        if let Some(t) = res.take().filter(|_| info.LastPresentTime != 0).and_then(|r: IDXGIResource| r.cast::<ID3D11Texture2D>().ok()) {
                            let mut ds = D3D11_TEXTURE2D_DESC::default();
                            t.GetDesc(&mut ds);
                            let sd = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, MiscFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..ds };
                            let mut st = None;
                            kit.d3d.CreateTexture2D(&sd, None, Some(&mut st))?;
                            let st = st.unwrap();
                            kit.ctx.CopyResource(&st, &t);
                            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                            kit.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                            let at = |x: usize, y: usize| {
                                let p = (m.pData as *const u8).add(y * m.RowPitch as usize + x * 4);
                                format!("{},{},{}", *p.add(2), *p.add(1), *p)
                            };
                            println!("2. a recorder sees: the dock {}, beside it {}", at(350, 445), at(150, 445));
                            kit.ctx.Unmap(&st, 0);
                            let _ = d.ReleaseFrame();
                            break;
                        }
                        let _ = d.ReleaseFrame();
                    }
                }
            }
            drop(dup);

            // What it costs, and what wakes it up.
            let half = SIZE { cx: 150, cy: 75 };
            for (name, size, desktop, listed) in [("all windows alone", dst, false, false), ("with the desktop", dst, true, false), ("half the size", half, true, false), ("only windows that lie there", half, true, true)] {
                let w = make(WS_EX_NOREDIRECTIONBITMAP, w!(""), -9000, 20, size.cx, size.cy, 0)?;
                let mut p = kit.pane(w)?;
                if desktop {
                    let _ = kit.add_one(&mut p, desk, src, size);
                }
                let id = kit.add_all(&mut p)?;
                let only = [behind];
                let r = if listed { (kit.update)(id, only.as_ptr(), 1, std::ptr::null(), 0, &src, &size, 0) } else { (kit.update)(id, std::ptr::null(), 0, std::ptr::null(), 0, &src, &size, 1) };
                kit.dcomp.Commit()?;
                println!("3. {name}: {r:?}");
                let go = || -> Result<()> {
                    let item: GraphicsCaptureItem = interop.CreateForWindow(w)?;
                    let e = Eye::open(&kit, &item)?;
                    println!("   telling what has changed: {:?}", e.session.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly).map_err(|e| e.code()));
                    e.session.StartCapture()?;
                    SetWindowLongPtrW(w, GWL_EXSTYLE, quiet);
                    let spots = if size == half { spots.map(|(x, y)| (x / 2, y / 2)) } else { spots };
                    let a = e.look(400, &spots);
                    println!("   first: {} pictures, {} after {} ms", a.0, a.1, a.2);
                    let mut lag = vec![];
                    for i in 0..10 {
                        paint(behind, if i % 2 == 0 { BLUE } else { GREEN });
                        lag.push(e.until(spots[0], if i % 2 == 0 { "40,60,220" } else { "40,190,60" }).map_or(-1, |m| m as i64));
                        pump(37);
                    }
                    println!("   delays in ms: {lag:?}");
                    println!("   nothing happens: {} pictures in 1 s", e.look(1000, &spots).0);
                    let (mut n, mut dirty) = (0, vec![]);
                    for i in 0..15 {
                        paint(other, if i % 2 == 0 { GREEN } else { RED });
                        pump(33);
                        while let Ok(f) = e.pool.TryGetNextFrame() {
                            n += 1;
                            dirty.push(f.DirtyRegions().map_or(-1, |v| v.into_iter().map(|r| r.Width * r.Height).sum::<i32>()));
                        }
                    }
                    println!("   something happens elsewhere 15 times: {n} pictures, changed areas {dirty:?}");
                    for (what, h) in [("behind", behind), ("elsewhere", other)] {
                        let (ours, its) = (busy(GetCurrentProcess()), busy(dwm));
                        let (mut n, mut i, t) = (0, 0, Instant::now());
                        while t.elapsed() < Duration::from_millis(2500) {
                            paint(h, if i % 2 == 0 { GREEN } else { BLUE });
                            i += 1;
                            n += e.look(32, &[]).0;
                        }
                        println!("   changing {i} times {what} in 2.5 s: {n} pictures; we took {} ms, the compositor {} ms", busy(GetCurrentProcess()) - ours, busy(dwm) - its);
                    }
                    paint(behind, GREEN);
                    Ok(())
                };
                if let Err(e) = go() {
                    println!("   no: {e:?}");
                }
                p.ids.iter().for_each(|i| {
                    let _ = DwmUnregisterThumbnail(*i);
                });
                let _ = DestroyWindow(w);
                pump(200);
            }
            for (what, h) in [("behind", behind), ("elsewhere", other)] {
                let (ours, its) = (busy(GetCurrentProcess()), busy(dwm));
                let (mut i, t) = (0, Instant::now());
                while t.elapsed() < Duration::from_millis(2500) {
                    paint(h, if i % 2 == 0 { GREEN } else { BLUE });
                    i += 1;
                    pump(32);
                }
                println!("4. nobody watches, changing {i} times {what} in 2.5 s: we took {} ms, the compositor {} ms", busy(GetCurrentProcess()) - ours, busy(dwm) - its);
            }
            println!("done");
            Ok(())
        }
    }
}
