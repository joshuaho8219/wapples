//! What a screen recorder gets to see that works through desktop duplication, as many do: one picture of
//! the first display, for the tests. `recorder picture.bmp`, or `recorder picture.bmp capture` for what those
//! see that have Windows capture the screen for them.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    let to = std::env::args().nth(1).expect("where to?");
    let capture = std::env::args().nth(2).is_some_and(|a| a == "capture");
    match if capture { captured() } else { picture() } {
        Ok((w, h, px)) => {
            // A bitmap's header, with the rows from the top down.
            let mut f = b"BM".to_vec();
            for v in [54 + px.len() as u32, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
                f.extend_from_slice(&v.to_le_bytes());
            }
            f.extend_from_slice(&px);
            std::fs::write(&to, f).expect("cannot write");
            println!("recorded {w} x {h}");
        }
        Err(e) => {
            println!("cannot record: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn picture() -> windows::core::Result<(u32, u32, Vec<u8>)> {
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::*;
    unsafe {
        let (mut d, mut c) = (None, None);
        let flags = D3D11_CREATE_DEVICE_FLAG(0);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )?;
        let (d, c): (ID3D11Device, ID3D11DeviceContext) = (d.ok_or(E_FAIL)?, c.ok_or(E_FAIL)?);
        let output: IDXGIOutput1 = d.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)?.cast()?;
        let dup = output.DuplicateOutput(&d)?;
        for _ in 0..50 {
            let (mut info, mut res) = (Default::default(), None);
            match dup.AcquireNextFrame(100, &mut info, &mut res) {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                r => r?,
            }
            // Otherwise only the pointer moved, and there may be no picture yet.
            if info.LastPresentTime == 0 {
                drop(res);
                dup.ReleaseFrame()?;
                continue;
            }
            return read(&d, &c, &res.ok_or(E_FAIL)?.cast()?);
        }
        Err(Error::new(E_FAIL, "nothing came"))
    }
}

/// Bring a picture from the graphics card into memory.
#[cfg(windows)]
unsafe fn read(
    d: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    c: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
    tex: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D11::*;
    let mut t = D3D11_TEXTURE2D_DESC::default();
    tex.GetDesc(&mut t);
    let t = D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        MiscFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..t
    };
    let mut st = None;
    d.CreateTexture2D(&t, None, Some(&mut st))?;
    let st = st.ok_or(E_FAIL)?;
    c.CopyResource(&st, tex);
    let (mut px, mut m) = (vec![], D3D11_MAPPED_SUBRESOURCE::default());
    c.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
    for y in 0..t.Height as usize {
        let row = (m.pData as *const u8).add(y * m.RowPitch as usize);
        px.extend_from_slice(std::slice::from_raw_parts(row, t.Width as usize * 4));
    }
    c.Unmap(&st, 0);
    Ok((t.Width, t.Height, px))
}

/// The same as Windows' own screen capture has it.
#[cfg(windows)]
fn captured() -> windows::core::Result<(u32, u32, Vec<u8>)> {
    use windows::core::*;
    use windows::Graphics::Capture::*;
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::WinRT::Direct3D11::*;
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::*;
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        let (mut d, mut c) = (None, None);
        let (flags, sdk) = (D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION);
        let make = |kind, d: &mut _, c: &mut _| D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, sdk, Some(d), None, Some(c));
        make(D3D_DRIVER_TYPE_HARDWARE, &mut d, &mut c).or_else(|_| make(D3D_DRIVER_TYPE_WARP, &mut d, &mut c))?;
        let (d, c): (ID3D11Device, ID3D11DeviceContext) = (d.ok_or(E_FAIL)?, c.ok_or(E_FAIL)?);
        let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d.cast::<IDXGIDevice>()?)?.cast()?;
        let all = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = all.CreateForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        session.StartCapture()?;
        for _ in 0..250 {
            if let Ok(f) = pool.TryGetNextFrame() {
                return read(&d, &c, &f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(Error::new(E_FAIL, "nothing came"))
    }
}
