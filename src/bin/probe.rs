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

            // Something behind, something like the dock in front of it, and the window that is to show the first without the second.
            let plain = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let behind = make(plain | WS_EX_TOPMOST, w!("Behind"), 300, 300, 600, 400, GREEN)?;
            let dock = make(plain | WS_EX_TOPMOST, w!("Dock"), 400, 600, 400, 60, WHITE)?;
            let pane = make(plain | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, w!("Pane"), 1200, 200, 400, 200, 0)?;
            pump(400);
            println!("on screen: behind {}, dock {}, wallpaper {}", screen(350, 400), screen(500, 630), screen(600, 740));

            let target = dcomp.CreateTargetForHwnd(pane, true)?;
            let root = dcomp.CreateVisual()?;
            let desk = FindWindowW(w!("Progman"), None)?;
            let mut s = SIZE::default();
            println!("size of the desktop: {:?} {s:?}", size1(desk, false.into(), &mut s));
            let (mut raw, mut id1) = (std::ptr::null_mut(), 0isize);
            // The part of the screen from 400,560 to 800,760
            let pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | 0x400_0000,
                rcDestination: RECT { left: 0, top: 0, right: 400, bottom: 200 },
                rcSource: RECT { left: 400, top: 560, right: 800, bottom: 760 },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            let r = thumb(pane, desk, 2, &pr, dcomp.as_raw(), &mut raw, &mut id1);
            println!("a visual of the desktop: {r:?} {}", !raw.is_null());
            if r.is_ok() && !raw.is_null() {
                let v = IDCompositionVisual2::from_raw(raw);
                root.AddVisual(&v, false, None)?;
            }
            let (mut raw, mut id2) = (std::ptr::null_mut(), 0isize);
            let r = many(pane, dcomp.as_raw(), &mut raw, &mut id2);
            println!("a visual of all windows: {r:?} {}", !raw.is_null());
            if r.is_ok() && !raw.is_null() {
                let v = IDCompositionVisual2::from_raw(raw);
                root.AddVisual(&v, true, None)?;
                let out = [dock, pane];
                let (src, dst) = (RECT { left: 400, top: 560, right: 800, bottom: 760 }, SIZE { cx: 400, cy: 200 });
                println!("its contents: {:?}", update(id2, std::ptr::null(), 0, out.as_ptr(), 2, &src, &dst, 1));
            }
            target.SetRoot(&root)?;
            dcomp.Commit()?;
            pump(600);
            // Under the dock there is green down to 700, and the wallpaper below that.
            let see = || format!("where the dock is {}, left of it {}, below everything {}", screen(1300, 270), screen(1210, 220), screen(1400, 380));
            println!("1. the pane on screen: {}", see());
            paint(behind, BLUE);
            pump(400);
            println!("2. after the one behind turned blue: {}", see());
            let _ = SetWindowPos(behind, None, 450, 300, 600, 400, SWP_NOZORDER | SWP_NOACTIVATE);
            pump(400);
            println!("3. after it moved right by 150: {}", see());
            let _ = SetWindowPos(behind, None, 300, 300, 600, 400, SWP_NOZORDER | SWP_NOACTIVATE);
            paint(behind, GREEN);
            pump(300);

            // Now as pictures, with the pane where nobody sees it.
            println!("capture supported: {:?}", GraphicsCaptureSession::IsSupported());
            let spots = [(100, 70), (10, 20), (200, 180)];
            let places: [(&str, i32, i32, Option<HWND>); 4] =
                [("on screen", 1200, 200, None), ("far off screen", -5000, -5000, None), ("behind the desktop", 1200, 200, Some(HWND_BOTTOM)), ("one row on screen", 1200, -199, None)];
            for (name, x, y, after) in places {
                println!("4. captured {name}");
                if let Some(a) = after {
                    let _ = SetWindowPos(pane, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    let _ = SetWindowPos(pane, Some(a), x, y, 400, 200, SWP_NOACTIVATE);
                } else {
                    let _ = SetWindowPos(pane, None, x, y, 400, 200, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                pump(300);
                match Eye::open(&d3d, &ctx, pane) {
                    Ok(e) => {
                        let a = e.look(700, &spots);
                        println!("  first: {} pictures, {} after {} ms", a.0, a.1, a.2);
                        paint(behind, BLUE);
                        let a = e.look(700, &spots);
                        println!("  turned blue: {} pictures, {} after {} ms", a.0, a.1, a.2);
                        let a = e.look(1000, &spots);
                        println!("  nothing happens: {} pictures", a.0);
                        paint(behind, GREEN);
                        let c0 = cpu();
                        let t = Instant::now();
                        let mut n = 0;
                        while t.elapsed() < Duration::from_millis(2000) {
                            paint(behind, if n % 2 == 0 { BLUE } else { GREEN });
                            n += e.look(33, &[]).0;
                        }
                        println!("  changing all the time: {n} pictures in 2 s, {} ms of CPU", cpu() - c0);
                        paint(behind, GREEN);
                        pump(100);
                    }
                    Err(e) => println!("  no: {e:?}"),
                }
            }
            // The old way to get at a window's picture
            let _ = SetWindowPos(pane, Some(HWND_TOPMOST), 1200, 200, 400, 200, SWP_NOACTIVATE);
            pump(300);
            let sdc = GetDC(None);
            let (dc, bmp) = (CreateCompatibleDC(Some(sdc)), CreateCompatibleBitmap(sdc, 400, 200));
            let old = SelectObject(dc, bmp.into());
            #[link(name = "user32")]
            extern "system" {
                fn PrintWindow(h: HWND, dc: HDC, f: u32) -> BOOL;
            }
            let ok = PrintWindow(pane, dc, 2);
            let c = GetPixel(dc, 100, 70).0;
            println!("5. printed: {ok:?} {},{},{}", c & 255, c >> 8 & 255, c >> 16 & 255);
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, sdc);
            let _ = (DXGI_FORMAT_B8G8R8A8_UNORM, id1);
            println!("done");
            Ok(())
        }
    }
}
