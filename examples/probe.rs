//! Temporary: asks a real Windows a few questions.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    probe::main();
}

#[cfg(windows)]
mod probe {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use std::time::{Duration, Instant};
    use wapples::geom::*;
    use wapples::gfx::frost::Frost;
    use wapples::gfx::{photo, staging, Gpu};
    use wapples::sys::{shoot, win::*};
    use wapples::ui::window::{self, instance, Kind, Window};
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::HiDpi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, to: HDC, flags: u32) -> BOOL);

    static COLOR: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn stripes(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == WM_PAINT {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let n = COLOR.load(Relaxed);
            for (i, c) in [0x3ca01eu32, 0x1e50d2, 0xd2a01e, 0xf0f0f0].iter().enumerate() {
                let b = CreateSolidBrush(COLORREF(c ^ n));
                let w = (r.right + 3) / 4;
                let s = RECT { left: i as i32 * w, top: 0, right: (i as i32 + 1) * w, bottom: r.bottom };
                FillRect(dc, &s, b);
                let _ = DeleteObject(b.into());
            }
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }

    fn pump(ms: u64) {
        let t = Instant::now();
        loop {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            if t.elapsed() > Duration::from_millis(ms) {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn gdi(x: i32, y: i32) -> String {
        shoot::screen(irect(x, y, x + 1, y + 1), false).map_or("-".into(), |p| format!("{},{},{}", p.data[2], p.data[1], p.data[0]))
    }

    fn shot(name: &str, r: IRect) {
        let Some(dir) = std::env::args().nth(2) else { return };
        if let Some(p) = shoot::screen(r, false) {
            let _ = photo::png(&p).map(|b| std::fs::write(format!("{dir}/{name}.png"), b));
        }
    }

    struct Dup {
        d3d: ID3D11Device,
        ctx: ID3D11DeviceContext,
        dup: IDXGIOutputDuplication,
        last: ID3D11Texture2D,
        held: bool,
        frames: u32,
        presents: u32,
        dirty: u32,
    }

    impl Dup {
        fn open() -> Result<Dup> {
            unsafe {
                let f: IDXGIFactory1 = CreateDXGIFactory1()?;
                let mut a = 0;
                loop {
                    let adapter = f.EnumAdapters1(a)?;
                    a += 1;
                    let Ok(o) = adapter.EnumOutputs(0) else { continue };
                    let (mut d, mut c) = (None, None);
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_FLAG(0),
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut d),
                        None,
                        Some(&mut c),
                    )?;
                    let (d3d, ctx) = (d.unwrap(), c.unwrap());
                    let dup = o.cast::<IDXGIOutput1>()?.DuplicateOutput(&d3d)?;
                    let desc = dup.GetDesc();
                    println!(
                        "duplication of {}x{} format {:?} rotation {:?}",
                        desc.ModeDesc.Width, desc.ModeDesc.Height, desc.ModeDesc.Format, desc.Rotation
                    );
                    let last = wapples::gfx::Tex::new(&d3d, desc.ModeDesc.Width, desc.ModeDesc.Height)?.tex;
                    return Ok(Dup { d3d, ctx, dup, last, held: false, frames: 0, presents: 0, dirty: 0 });
                }
            }
        }
        fn take(&mut self, ms: u32) -> bool {
            unsafe {
                if std::mem::take(&mut self.held) {
                    let _ = self.dup.ReleaseFrame();
                }
                let (mut i, mut r) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                if self.dup.AcquireNextFrame(ms, &mut i, &mut r).is_err() {
                    return false;
                }
                self.held = true;
                self.frames += 1;
                if i.LastPresentTime != 0 {
                    self.presents += 1;
                    let mut rects = vec![RECT::default(); 64];
                    let mut used = 0;
                    if self.dup.GetFrameDirtyRects(64 * 16, rects.as_mut_ptr(), &mut used).is_ok() {
                        self.dirty += used / 16;
                    }
                    if let Some(t) = r.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                        self.ctx.CopyResource(&self.last, &t);
                    }
                }
                true
            }
        }
        fn pixel(&mut self, x: i32, y: i32) -> String {
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(220) {
                self.take(20);
                pump(0);
            }
            unsafe {
                let st = staging(&self.d3d, 1, 1).unwrap();
                let b = D3D11_BOX { left: x as u32, top: y as u32, front: 0, right: x as u32 + 1, bottom: y as u32 + 1, back: 1 };
                self.ctx.CopySubresourceRegion(&st, 0, 0, 0, 0, &self.last, 0, Some(&b));
                let mut s = String::new();
                let _ = wapples::gfx::map_rows(&self.ctx, &st, 1, 1, |_, p| s = format!("{},{},{}", p[2], p[1], p[0]));
                s
            }
        }
    }

    pub fn tree(what: &str) {
        println!("-- desktop windows {what}");
        unsafe extern "system" fn child(h: HWND, l: LPARAM) -> BOOL {
            let depth = {
                let (mut n, mut p) = (0, h);
                while let Ok(q) = GetAncestor(p, GA_PARENT).ok_or_none() {
                    if q.0 as isize == l.0 {
                        break;
                    }
                    (n, p) = (n + 1, q);
                }
                n
            };
            print(h, depth + 1);
            true.into()
        }
        unsafe extern "system" fn top(h: HWND, _: LPARAM) -> BOOL {
            let c = class_name(h);
            let (pid, _) = window_pid(h);
            let skin = c.contains("Rainmeter") || c.contains("Wapples") || c.contains("WindowsForms");
            if matches!(c.as_str(), "Progman" | "WorkerW") || (skin && IsWindowVisible(h).as_bool()) {
                print(h, 0);
                if !skin {
                    let _ = EnumChildWindows(Some(h), Some(child), LPARAM(h.0 as isize));
                }
            }
            let _ = pid;
            true.into()
        }
        fn print(h: HWND, depth: usize) {
            let (pid, _) = window_pid(h);
            let r = window_rect(h);
            let seen = unsafe { IsWindowVisible(h).as_bool() };
            println!(
                "{}{} pid {pid} style {:08x} ex {:08x} {},{},{},{} {} cloaked {}",
                "  ".repeat(depth),
                class_name(h),
                style(h),
                ex_style(h),
                r.l,
                r.t,
                r.r,
                r.b,
                if seen { "visible" } else { "hidden" },
                is_cloaked(h)
            );
        }
        unsafe {
            let _ = EnumWindows(Some(top), LPARAM(0));
        }
    }

    trait OrNone {
        fn ok_or_none(self) -> std::result::Result<HWND, ()>;
    }
    impl OrNone for HWND {
        fn ok_or_none(self) -> std::result::Result<HWND, ()> {
            if self.is_invalid() {
                Err(())
            } else {
                Ok(self)
            }
        }
    }

    fn paint(gpu: &Gpu, w: &Window, c: Color) {
        if let Some(s) = &w.surface {
            s.clear(gpu);
            let d = s.canvas(gpu);
            let (x, y) = w.size();
            d.fill(rect(0.0, 0.0, x, y), c);
            let _ = d.end();
            let _ = s.present(gpu);
        }
    }

    fn glass() -> Result<()> {
        let gpu = Gpu::new(Default::default())?;
        println!("adapter {} software {} build {}", gpu.adapter, gpu.software, os_build());
        let class = w!("ProbeStripes");
        let back = unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(stripes), hInstance: instance(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("Stripes"),
                WS_POPUP | WS_VISIBLE,
                200,
                200,
                800,
                600,
                None,
                None,
                Some(instance()),
                None,
            )?;
            let _ = UpdateWindow(h);
            h
        };
        pump(200);
        let (x, y) = (500, 500);
        println!("stripes at {x},{y}: gdi {}", gdi(x, y));
        let mut dup = Dup::open().map_err(|e| println!("no duplication: {e}")).ok();
        for kind in [Kind::Overlay, Kind::Panel, Kind::Focus] {
            let mut w = Window::new(&gpu, kind, "Probe Glass", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, hex(0xff0000));
            w.show();
            w.raise();
            pump(150);
            let plain = (dup.as_mut().map(|d| d.pixel(x, y)), gdi(x, y));
            let ok = hide_from_duplication(w.hwnd);
            pump(100);
            let wca = (dup.as_mut().map(|d| d.pixel(x, y)), gdi(x, y));
            println!("{kind:?}: plain dup {:?} gdi {}; with 24 ({ok}) dup {:?} gdi {}", plain.0, plain.1, wca.0, wca.1);
            if let Some(d) = &mut dup {
                // How often does redrawing a hidden window wake the one who watches?
                while d.take(0) {}
                (d.frames, d.presents, d.dirty) = (0, 0, 0);
                for i in 0..60 {
                    paint(&gpu, &w, hex(0xff0000 + i * 4));
                    let t = Instant::now();
                    while t.elapsed() < Duration::from_millis(16) {
                        d.take(4);
                        pump(0);
                    }
                }
                println!("  60 redraws of it: {} frames, {} with a present, {} dirty rects", d.frames, d.presents, d.dirty);
                // And something changing underneath.
                (d.frames, d.presents, d.dirty) = (0, 0, 0);
                for i in 0..30 {
                    COLOR.store(i % 2 * 0x101010, Relaxed);
                    unsafe {
                        let _ = InvalidateRect(Some(back), None, false);
                    }
                    pump(0);
                    let t = Instant::now();
                    while t.elapsed() < Duration::from_millis(16) {
                        d.take(4);
                    }
                }
                COLOR.store(0, Relaxed);
                unsafe {
                    let _ = InvalidateRect(Some(back), None, false);
                }
                pump(50);
                println!("  30 changes under it: {} frames, {} with a present, {} dirty rects", d.frames, d.presents, d.dirty);
            }
            let aff = unsafe { SetWindowDisplayAffinity(w.hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() };
            pump(100);
            println!("  with the affinity ({aff}): dup {:?} gdi {}", dup.as_mut().map(|d| d.pixel(x, y)), gdi(x, y));
        }
        drop(dup);

        // The compositor's own view of what is behind.
        for (name, kind) in [("frost-focus", Kind::Focus), ("frost-frame", Kind::Frame)] {
            let mut w = Window::new(&gpu, kind, "Probe Frost", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, Color::WHITE.alpha(0.0));
            let f = Frost::new(w.hwnd).map_err(|e| println!("{name}: {e}")).ok();
            if let Some(f) = &f {
                f.fit(w.rect.w() as f32, w.rect.h() as f32, 18.0);
            }
            w.show();
            unsafe {
                let _ = SetWindowPos(w.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
            pump(500);
            println!(
                "{name}: made {} middle {} at a seam {} corner {}",
                f.is_some(),
                gdi(w.rect.l + 100, 500),
                gdi(600, 500),
                gdi(w.rect.l + 2, w.rect.t + 2)
            );
            shot(name, irect(180, 180, 1020, 820));
        }
        // Windows 11's ready-made material.
        {
            let mut w = Window::new(&gpu, Kind::Focus, "Probe Acrylic", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, Color::WHITE.alpha(0.0));
            let (kind, all) =
                (3i32, windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
            let (a, b) = unsafe {
                (
                    DwmExtendFrameIntoClientArea(w.hwnd, &all).is_ok(),
                    DwmSetWindowAttribute(w.hwnd, DWMWINDOWATTRIBUTE(38), &kind as *const _ as _, 4).is_ok(),
                )
            };
            w.show();
            pump(500);
            println!("system backdrop ({a} {b}): middle {} seam {}", gdi(400, 500), gdi(600, 500));
            shot("frost-system", irect(180, 180, 1020, 820));
        }
        for (name, accent) in [("accent-blur", 3u32), ("accent-acrylic", 4)] {
            let mut w = Window::new(&gpu, Kind::Focus, "Probe Accent", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, Color::WHITE.alpha(0.0));
            let ok = set_composition(w.hwnd, 19, &[accent, 0, 0x40ffffffu32, 0]);
            w.show();
            pump(500);
            println!("{name} ({ok}): middle {} seam {}", gdi(400, 500), gdi(600, 500));
            shot(name, irect(180, 180, 1020, 820));
        }
        unsafe {
            let _ = DestroyWindow(back);
        }
        Ok(())
    }

    fn transparency(on: u32) {
        let k = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        println!("transparency was {:?}", wapples::sys::reg::read_dword(wapples::sys::reg::Root::User, k, "EnableTransparency"));
        let ok = std::process::Command::new("reg")
            .args(["add", &format!(r"HKCU\{k}"), "/v", "EnableTransparency", "/t", "REG_DWORD", "/d", &on.to_string(), "/f"])
            .output()
            .is_ok_and(|o| o.status.success());
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }
        println!("  set to {on}: {ok}");
    }

    static SEEN: std::sync::Mutex<(u32, [u8; 4], i32, i32)> = std::sync::Mutex::new((0, [0; 4], 0, 0));
    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn magnified(
        _: HWND,
        src: *mut core::ffi::c_void,
        h: MAGIMAGEHEADER,
        _: *mut core::ffi::c_void,
        _: MAGIMAGEHEADER,
        _: RECT,
        _: RECT,
        _: HRGN,
    ) -> BOOL {
        let mut s = SEEN.lock().unwrap();
        s.0 += 1;
        let at = h.offset as usize + (h.height / 2 * h.stride) as usize + (h.width / 2 * 4) as usize;
        let p = (src as *const u8).add(at);
        s.1 = [*p, *p.add(1), *p.add(2), *p.add(3)];
        (s.2, s.3) = (h.width as i32, h.height as i32);
        true.into()
    }
    use windows::Win32::UI::Magnification::*;

    /// Again, more carefully: what keeps a window out of a picture of the screen?
    fn hide() -> Result<()> {
        let gpu = Gpu::new(Default::default())?;
        let class = w!("ProbeStripes");
        let back = unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(stripes), hInstance: instance(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("Stripes"),
                WS_POPUP | WS_VISIBLE,
                200,
                200,
                800,
                600,
                None,
                None,
                Some(instance()),
                None,
            )?
        };
        pump(200);
        let (x, y) = (500, 500);
        for kind in [Kind::Overlay, Kind::Panel] {
            for early in [true, false] {
                let mut w = Window::new(&gpu, kind, "Probe Glass", irect(300, 300, 800, 700), 1.0)?;
                let mut ok = None;
                if early {
                    ok = Some(hide_from_duplication(w.hwnd));
                }
                paint(&gpu, &w, hex(0xff0000));
                w.show();
                w.raise();
                pump(100);
                if !early {
                    ok = Some(hide_from_duplication(w.hwnd));
                }
                let mut d = Dup::open()?;
                let mut seen = vec![];
                for i in 0..4 {
                    paint(&gpu, &w, hex(0xff0000 + i));
                    COLOR.store(i % 2 * 0x010101, Relaxed);
                    unsafe {
                        let _ = InvalidateRect(Some(back), None, false);
                    }
                    pump(40);
                    seen.push(d.pixel(x, y));
                }
                println!("{kind:?} told {} ({ok:?}): duplication {seen:?}, gdi {}", if early { "first" } else { "later" }, gdi(x, y));
            }
        }
        // The magnifier can leave windows out as well.
        unsafe {
            println!("magnifier starts: {}", MagInitialize().as_bool());
            let host = CreateWindowExW(WS_EX_LAYERED, class, w!("Host"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance()), None)?;
            let mag = CreateWindowExW(
                Default::default(),
                w!("Magnifier"),
                w!("Mag"),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                0,
                0,
                Some(host),
                None,
                Some(instance()),
                None,
            )?;
            let _ = ShowWindow(host, SW_HIDE);
            #[allow(deprecated)]
            let cb = MagSetImageScalingCallback(mag, Some(magnified)).as_bool();
            let mut w = Window::new(&gpu, Kind::Overlay, "Probe Glass", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, hex(0xff0000));
            w.show();
            w.raise();
            pump(100);
            let mut list = [w.hwnd];
            let f = MagSetWindowFilterList(mag, MW_FILTERMODE_EXCLUDE, 1, list.as_mut_ptr()).as_bool();
            for (a, b) in [(200, 160), (900, 160)] {
                let r = RECT { left: 500 - a / 2, top: 500 - b / 2, right: 500 + a / 2, bottom: 500 + b / 2 };
                let _ = SetWindowPos(mag, None, r.left, r.top, a, b, SWP_NOZORDER);
                let (t, n) = (Instant::now(), 30);
                let mut ok = true;
                for _ in 0..n {
                    ok &= MagSetWindowSource(mag, r).as_bool();
                }
                let s = *SEEN.lock().unwrap();
                println!(
                    "magnifier callback {cb} filter {f} source {ok}: {} calls, middle {:?}, {}x{}, {:.2} ms each",
                    s.0,
                    s.1,
                    s.2,
                    s.3,
                    t.elapsed().as_secs_f64() * 1000.0 / n as f64
                );
            }
            let _ = DestroyWindow(host);
            let _ = MagUninitialize();
        }
        unsafe {
            let _ = DestroyWindow(back);
        }
        Ok(())
    }

    /// Ways to have the compositor show what is behind a window.
    fn behind() -> Result<()> {
        use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
        use windows::UI::Composition::*;
        let gpu = Gpu::new(Default::default())?;
        let class = w!("ProbeStripes");
        let back = unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(stripes), hInstance: instance(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("Stripes"),
                WS_POPUP | WS_VISIBLE,
                200,
                200,
                800,
                600,
                None,
                None,
                Some(instance()),
                None,
            )?
        };
        for on in [1, 0] {
            transparency(on);
            pump(600);
            // The effect brush as it will be used; this also readies the thread for a compositor.
            let mut w = Window::new(&gpu, Kind::Focus, "Probe Frost", irect(300, 300, 800, 700), 1.0)?;
            paint(&gpu, &w, Color::WHITE.alpha(0.0));
            let f = Frost::new(w.hwnd)?;
            f.fit(500.0, 400.0, 18.0);
            w.show();
            pump(500);
            println!("frost: middle {} seam {}", gdi(400, 500), gdi(600, 500));
            shot(&format!("frost-{on}"), irect(180, 180, 1020, 820));
            drop(f);
            drop(w);
            for (name, accent) in [("raw", 0u32), ("raw with accent 5", 5), ("raw with accent 3", 3), ("plain colour", 9)] {
                let mut w = Window::new(&gpu, Kind::Focus, "Probe Raw", irect(300, 300, 800, 700), 1.0)?;
                paint(&gpu, &w, Color::WHITE.alpha(0.0));
                if accent == 0 {
                    let yes = BOOL::from(true);
                    let r = unsafe { DwmSetWindowAttribute(w.hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &yes as *const _ as _, 4) };
                    println!("  attribute: {r:?}");
                } else if accent < 9 {
                    println!("  accent: {}", set_composition(w.hwnd, 19, &[accent, 0, 0, 0]));
                }
                let c = Compositor::new()?;
                let t = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(w.hwnd, false)? };
                let v = c.CreateSpriteVisual()?;
                v.SetSize(windows_numerics::Vector2 { X: 500.0, Y: 400.0 })?;
                if accent == 9 {
                    v.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 10, G: 200, B: 10 })?)?;
                } else {
                    v.SetBrush(&c.CreateHostBackdropBrush()?)?;
                }
                t.SetRoot(&v)?;
                w.show();
                pump(500);
                println!("{name}: middle {} seam {}", gdi(400, 500), gdi(600, 500));
                shot(&format!("{}-{on}", name.replace(' ', "-")), irect(180, 180, 1020, 820));
            }
            for (name, accent) in [("accent-3", 3u32), ("accent-4", 4)] {
                let mut w = Window::new(&gpu, Kind::Focus, "Probe Accent", irect(300, 300, 800, 700), 1.0)?;
                paint(&gpu, &w, Color::WHITE.alpha(0.0));
                let ok = set_composition(w.hwnd, 19, &[accent, 2, 0x10ffffffu32, 0]);
                w.show();
                pump(500);
                println!("{name} ({ok}): middle {} seam {}", gdi(400, 500), gdi(600, 500));
            }
            {
                let mut w = Window::new(&gpu, Kind::Focus, "Probe Acrylic", irect(300, 300, 800, 700), 1.0)?;
                paint(&gpu, &w, Color::WHITE.alpha(0.0));
                let (kind, all) = (
                    3i32,
                    windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 },
                );
                let r = unsafe {
                    (
                        DwmExtendFrameIntoClientArea(w.hwnd, &all).is_ok(),
                        DwmSetWindowAttribute(w.hwnd, DWMWINDOWATTRIBUTE(38), &kind as *const _ as _, 4).is_ok(),
                    )
                };
                w.show();
                pump(500);
                println!("system backdrop {r:?}: middle {} seam {}", gdi(400, 500), gdi(600, 500));
            }
        }
        unsafe {
            let _ = DestroyWindow(back);
        }
        Ok(())
    }

    /// Can the desktop as it really looks be had as a live picture?
    fn desk() -> Result<()> {
        let gpu = Gpu::new(Default::default())?;
        for (i, class) in [w!("Progman"), w!("WorkerW")].into_iter().enumerate() {
            let mut prev = None;
            let mut n = 0;
            while let Some(h) = unsafe { FindWindowExW(None, prev, class, None) }.ok().filter(|h| !h.is_invalid()) {
                prev = Some(h);
                let r = window_rect(h);
                if unsafe { !IsWindowVisible(h).as_bool() } || r.w() < 600 {
                    continue;
                }
                let Some(mut w) = Window::bare(&gpu, "Probe Thumb", irect(100, 100, 100 + r.w() / 3, 100 + r.h() / 3), 1.0) else {
                    continue;
                };
                w.show();
                w.raise();
                let t = unsafe { DwmRegisterThumbnail(w.hwnd, h) };
                if let Ok(t) = t {
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                        rcDestination: RECT { left: 0, top: 0, right: r.w() / 3, bottom: r.h() / 3 },
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let _ = unsafe { DwmUpdateThumbnailProperties(t, &p) };
                }
                pump(400);
                println!("thumbnail of {} {n}: {:?} pixel {}", class_name(h), t.is_ok(), gdi(100 + r.w() / 6, 100 + r.h() / 6));
                shot(&format!("thumb-{i}-{n}"), irect(80, 80, 120 + r.w() / 3, 120 + r.h() / 3));
                let d = wapples::gfx::surface::Dib::new(r.w(), r.h())?;
                let ok = unsafe { PrintWindow(h, d.dc, 2).as_bool() };
                let m = ((r.h() / 2 * r.w() + r.w() / 2) * 4) as usize;
                println!("  printed {ok}: middle {:?}", &d.pixels()[m..m + 3]);
                n += 1;
            }
        }
        Ok(())
    }

    pub fn main() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        window::register();
        let r = match std::env::args().nth(1).as_deref() {
            Some("glass") => glass(),
            Some("desk") => desk(),
            Some("hide") => hide(),
            Some("behind") => behind(),
            _ => {
                tree("now");
                Ok(())
            }
        };
        if let Err(e) = r {
            println!("failed: {e}");
        }
    }
}
