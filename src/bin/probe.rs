//! Temporary: can the compositor itself hand over a live picture of what is behind a window of ours?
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
    use windows::Win32::Graphics::Dxgi::Common::*;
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
    type Size1 = unsafe extern "system" fn(HWND, BOOL, *mut SIZE) -> HRESULT;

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
        while t.elapsed() < Duration::from_millis(ms) {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    unsafe fn screen(x: i32, y: i32) -> String {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        format!("{},{},{}", c & 255, c >> 8 & 255, c >> 16 & 255)
    }

    const GREEN: u32 = 0x3cbe28;
    const BLUE: u32 = 0xdc3c28;
    const WHITE: u32 = 0xffffff;

    struct Eye {
        pool: Direct3D11CaptureFramePool,
        _session: GraphicsCaptureSession,
        d3d: ID3D11Device,
        ctx: ID3D11DeviceContext,
    }

    impl Eye {
        unsafe fn open(d3d: &ID3D11Device, ctx: &ID3D11DeviceContext, h: HWND) -> Result<Eye> {
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(h)?;
            let s = item.Size()?;
            println!("  an item of {} x {}", s.Width, s.Height);
            let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, s)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            println!("  without a border: {:?}", session.SetIsBorderRequired(false).map_err(|e| e.code()));
            session.StartCapture()?;
            Ok(Eye { pool, _session: session, d3d: d3d.clone(), ctx: ctx.clone() })
        }

        /// The newest picture within a time, and how many there were.
        unsafe fn look(&self, ms: u64, at: &[(i32, i32)]) -> (u32, String, u128) {
            let (t, mut n, mut last, mut when) = (Instant::now(), 0, None, 0);
            while t.elapsed() < Duration::from_millis(ms) {
                pump(1);
                while let Ok(f) = self.pool.TryGetNextFrame() {
                    n += 1;
                    if n == 1 {
                        when = t.elapsed().as_millis();
                    }
                    last = Some(f);
                }
            }
            let Some(f) = last else { return (0, "nothing".into(), 0) };
            let read = || -> Result<String> {
                let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                let mut d = D3D11_TEXTURE2D_DESC::default();
                t.GetDesc(&mut d);
                let sd = D3D11_TEXTURE2D_DESC {
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    MiscFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..d
                };
                let mut st = None;
                self.d3d.CreateTexture2D(&sd, None, Some(&mut st))?;
                let st = st.unwrap();
                self.ctx.CopyResource(&st, &t);
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                let mut out = format!("{}x{}:", d.Width, d.Height);
                for (x, y) in at {
                    if (*x as u32) < d.Width && (*y as u32) < d.Height {
                        let p = (m.pData as *const u8).add(*y as usize * m.RowPitch as usize + *x as usize * 4);
                        out += &format!(" {},{},{}/{}", *p.add(2), *p.add(1), *p, *p.add(3));
                    }
                }
                self.ctx.Unmap(&st, 0);
                Ok(out)
            };
            (n, read().unwrap_or_else(|e| format!("{e:?}")), when)
        }
    }

    unsafe fn cpu() -> u64 {
        let (mut a, mut b, mut k, mut u) = Default::default();
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        (n(k) + n(u)) / 10_000
    }

    pub fn run() -> Result<()> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            println!("build {}", wapples::sys::win::os_build());
            let mut found = None;
            for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                let (mut d, mut c) = (None, None);
                let r = D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c));
                println!("device {kind:?}: {r:?}");
                if let (Ok(()), Some(d), Some(c)) = (r, d, c) {
                    found = Some((d, c));
                    break;
                }
            }
            let (d3d, ctx) = found.ok_or(E_FAIL)?;
            let dcomp: IDCompositionDesktopDevice = DCompositionCreateDevice3(&d3d.cast::<IDXGIDevice>()?)?;
            let lib = LoadLibraryW(w!("dwmapi.dll"))?;
            let at = |n: usize| {
                let f = GetProcAddress(lib, PCSTR(n as *const u8));
                println!("dwmapi #{n}: {}", if f.is_some() { "there" } else { "missing" });
                f
            };
            let thumb: Option<Thumb> = std::mem::transmute(at(147));
            let size1: Option<Size1> = std::mem::transmute(at(162));
            let many: Option<Many> = std::mem::transmute(at(163));
            let update: Option<Update> = std::mem::transmute(at(164));
            let (Some(thumb), Some(size1), Some(many), Some(update)) = (thumb, size1, many, update) else { return Err(E_NOTIMPL.into()) };

            // All within 1024 x 768, which is all the screen there is at first.
            let plain = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let behind = make(plain | WS_EX_TOPMOST, w!("Behind"), 100, 200, 600, 300, GREEN)?;
            let dock = make(plain | WS_EX_TOPMOST, w!("Dock"), 200, 420, 300, 50, WHITE)?;
            let pane = make(plain | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, w!("Pane"), 710, 20, 300, 150, 0)?;
            pump(400);
            println!("on screen: behind {}, dock {}, wallpaper {}", screen(350, 300), screen(350, 445), screen(350, 520));
            let target = dcomp.CreateTargetForHwnd(pane, true)?;
            let root = dcomp.CreateVisual()?;
            let desk = FindWindowW(w!("Progman"), None)?;
            let mut s = SIZE::default();
            println!("size of the desktop: {:?} {s:?}", size1(desk, false.into(), &mut s));
            let (mut raw, mut id1) = (std::ptr::null_mut(), 0isize);
            // The part of the screen from 200,380 to 500,530: the dock on green down to 500, and the wallpaper below.
            let (src, dst) = (RECT { left: 200, top: 380, right: 500, bottom: 530 }, SIZE { cx: 300, cy: 150 });
            let pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | 0x400_0000,
                rcDestination: RECT { left: 0, top: 0, right: 300, bottom: 150 },
                rcSource: src,
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            let r = thumb(pane, desk, 2, &pr, dcomp.as_raw(), &mut raw, &mut id1);
            println!("a visual of the desktop: {r:?} {}", !raw.is_null());
            if r.is_ok() && !raw.is_null() {
                root.AddVisual(&IDCompositionVisual2::from_raw(raw), false, None)?;
            }
            target.SetRoot(&root)?;
            dcomp.Commit()?;
            let see = || format!("where the dock is {}, beside it {}, below {}", screen(860, 85), screen(720, 40), screen(860, 160));
            pump(400);
            println!("1. only the desktop: {}", see());
            let (mut raw, mut id2) = (std::ptr::null_mut(), 0isize);
            let r = many(pane, dcomp.as_raw(), &mut raw, &mut id2);
            println!("a visual of all windows: {r:?} {}", !raw.is_null());
            if raw.is_null() {
                return Err(E_FAIL.into());
            }
            root.AddVisual(&IDCompositionVisual2::from_raw(raw), true, None)?;
            dcomp.Commit()?;
            let none = HWND::default();
            let lists: [(&str, &[HWND], &[HWND], u32); 12] = [
                ("without nobody", &[], &[none], 1),
                ("no lists", &[], &[], 1),
                ("without the dock", &[], &[dock], 1),
                ("without the dock and the pane", &[], &[dock, pane], 1),
                ("without the pane", &[], &[pane], 1),
                ("only the one behind", &[behind], &[], 1),
                ("only it, without nobody", &[behind], &[none], 1),
                ("only it and the dock, without the dock", &[behind, dock], &[dock], 1),
                ("without the dock, 0", &[], &[dock], 0),
                ("without the dock, 2", &[], &[dock], 2),
                ("without the dock, 3", &[], &[dock], 3),
                ("only the one behind, 0", &[behind], &[], 0),
            ];
            let ptr = |l: &[HWND]| if l.is_empty() { std::ptr::null() } else { l.as_ptr() };
            let mut best = None;
            for (name, yes, no, flags) in &lists {
                let r = update(id2, ptr(yes), yes.len() as u32, ptr(no), no.len() as u32, &src, &dst, *flags);
                let _ = dcomp.Commit();
                pump(300);
                println!("2. {name}: {r:?}: {}", see());
                if r.is_ok() && best.is_none() && !no.is_empty() && no.contains(&dock) && screen(860, 85).starts_with("40,190") {
                    best = Some((yes.to_vec(), no.to_vec(), *flags));
                }
            }
            if let Some((yes, no, flags)) = &best {
                let r = update(id2, ptr(yes), yes.len() as u32, ptr(no), no.len() as u32, &src, &dst, *flags);
                println!("3. the best: {r:?} with flags {flags}");
            } else {
                println!("3. the best: {:?}", update(id2, [behind].as_ptr(), 1, std::ptr::null(), 0, &src, &dst, 1));
            }
            let _ = dcomp.Commit();
            pump(300);
            println!("   {}", see());
            paint(behind, BLUE);
            pump(300);
            println!("   turned blue: {}", see());
            let _ = SetWindowPos(behind, None, 300, 200, 600, 300, SWP_NOZORDER | SWP_NOACTIVATE);
            pump(300);
            println!("   moved right by 200: {}", see());
            let _ = SetWindowPos(behind, None, 100, 200, 600, 300, SWP_NOZORDER | SWP_NOACTIVATE);
            paint(behind, GREEN);
            let late = make(plain | WS_EX_TOPMOST, w!("Late"), 180, 390, 60, 60, 0x0080ff)?;
            pump(300);
            println!("   another window opened: {}", see());
            let _ = DestroyWindow(late);
            let half = SIZE { cx: 150, cy: 75 };
            if let Some((yes, no, flags)) = &best {
                println!("   at half size: {:?}", update(id2, ptr(yes), yes.len() as u32, ptr(no), no.len() as u32, &src, &half, *flags));
                let _ = dcomp.Commit();
                pump(300);
                println!("   {}, {}", screen(710 + 75, 20 + 32), screen(710 + 200, 20 + 32));
                let _ = update(id2, ptr(yes), yes.len() as u32, ptr(no), no.len() as u32, &src, &dst, *flags);
                let _ = dcomp.Commit();
            }

            // Which windows may be captured at all?
            println!("capture supported: {:?}", GraphicsCaptureSession::IsSupported());
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let owner = make(WS_EX_TOOLWINDOW, w!("Owner"), 0, 0, 1, 1, 0)?;
            let _ = ShowWindow(owner, SW_HIDE);
            let zero = WINDOW_EX_STYLE(0);
            for (name, ex, x, y) in [
                ("plain", zero, 20, 560),
                ("tool", WS_EX_TOOLWINDOW, 20, 560),
                ("not active", WS_EX_NOACTIVATE, 20, 560),
                ("topmost", WS_EX_TOPMOST, 20, 560),
                ("no bitmap", WS_EX_NOREDIRECTIONBITMAP, 20, 560),
                ("layered", WS_EX_LAYERED, 20, 560),
                ("see-through", WS_EX_TRANSPARENT, 20, 560),
                ("off screen", zero, -4000, 560),
                ("tool, off screen", WS_EX_TOOLWINDOW, -4000, 560),
            ] {
                let t = make(ex, w!("Test"), x, y, 80, 60, GREEN)?;
                pump(60);
                let r: Result<GraphicsCaptureItem> = interop.CreateForWindow(t);
                SetWindowLongPtrW(t, GWLP_HWNDPARENT, owner.0 as isize);
                let o: Result<GraphicsCaptureItem> = interop.CreateForWindow(t);
                println!("   {name}: {:?}, with an owner: {:?}", r.map(|_| ()).map_err(|e| e.code()), o.map(|_| ()).map_err(|e| e.code()));
                let _ = DestroyWindow(t);
            }

            // Now as pictures, with the pane where nobody sees it.
            let spots = [(150, 65), (10, 20), (150, 140)];
            for (style, ex) in [("tool", plain | WS_EX_NOREDIRECTIONBITMAP), ("owned", WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP)] {
                let _ = SetWindowPos(pane, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                SetWindowLongPtrW(pane, GWL_EXSTYLE, ex.0 as isize);
                if style == "owned" {
                    SetWindowLongPtrW(pane, GWLP_HWNDPARENT, owner.0 as isize);
                }
                for (name, x, y, after) in [("on screen", 710, 20, HWND_TOP), ("behind the desktop", 710, 20, HWND_BOTTOM), ("far off screen", -5000, -5000, HWND_TOP)] {
                    println!("4. {style}, captured {name}");
                    let _ = SetWindowPos(pane, Some(after), x, y, 300, 150, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
                    pump(200);
                    match Eye::open(&d3d, &ctx, pane) {
                        Ok(e) => {
                            let a = e.look(500, &spots);
                            println!("  first: {} pictures, {} after {} ms", a.0, a.1, a.2);
                            paint(behind, BLUE);
                            let a = e.look(500, &spots);
                            println!("  turned blue: {} pictures, {} after {} ms", a.0, a.1, a.2);
                            println!("  nothing happens: {} pictures in 1 s", e.look(1000, &spots).0);
                            let c0 = cpu();
                            let t = Instant::now();
                            let (mut n, mut i) = (0, 0);
                            while t.elapsed() < Duration::from_millis(1500) {
                                paint(behind, if i % 2 == 0 { BLUE } else { GREEN });
                                i += 1;
                                n += e.look(33, &[]).0;
                            }
                            println!("  changing {i} times in 1.5 s: {n} pictures, {} ms of CPU", cpu() - c0);
                            paint(behind, GREEN);
                            pump(100);
                        }
                        Err(e) => println!("  no: {e:?}"),
                    }
                }
            }
            // The old way to get at a window's picture
            #[link(name = "user32")]
            extern "system" {
                fn PrintWindow(h: HWND, dc: HDC, f: u32) -> BOOL;
            }
            for (name, x, y, after) in [("on screen", 710, 20, HWND_TOP), ("behind the desktop", 710, 20, HWND_BOTTOM), ("far off screen", -5000, -5000, HWND_TOP)] {
                let _ = SetWindowPos(pane, Some(after), x, y, 300, 150, SWP_NOACTIVATE);
                pump(200);
                let sdc = GetDC(None);
                let (dc, bmp) = (CreateCompatibleDC(Some(sdc)), CreateCompatibleBitmap(sdc, 300, 150));
                let old = SelectObject(dc, bmp.into());
                let px = |x, y| {
                    let c = GetPixel(dc, x, y).0;
                    format!("{},{},{}", c & 255, c >> 8 & 255, c >> 16 & 255)
                };
                let t = Instant::now();
                let ok = PrintWindow(pane, dc, 2);
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                print!("5. printed {name}: {ok:?} {} {} {} in {ms:.1} ms", px(150, 65), px(10, 20), px(150, 140));
                paint(behind, BLUE);
                pump(100);
                let c0 = cpu();
                let t = Instant::now();
                for _ in 0..20 {
                    let _ = PrintWindow(pane, dc, 2);
                }
                println!("; blue: {}; 20 more in {} ms, {} ms of CPU", px(150, 65), t.elapsed().as_millis(), cpu() - c0);
                paint(behind, GREEN);
                pump(100);
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(dc);
                ReleaseDC(None, sdc);
            }
            let _ = (DXGI_FORMAT_B8G8R8A8_UNORM, id1);
            println!("done");
            Ok(())
        }
    }
}
