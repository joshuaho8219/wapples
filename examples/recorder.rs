//! What a screen recorder gets to see that works through desktop duplication, as many do: one picture of
//! the first display, for the tests. `recorder picture.bmp`
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    let to = std::env::args().nth(1).expect("where to?");
    match picture() {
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
            let tex: ID3D11Texture2D = res.ok_or(E_FAIL)?.cast()?;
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
            c.CopyResource(&st, &tex);
            let (mut px, mut m) = (vec![], D3D11_MAPPED_SUBRESOURCE::default());
            c.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..t.Height as usize {
                let row = (m.pData as *const u8).add(y * m.RowPitch as usize);
                px.extend_from_slice(std::slice::from_raw_parts(row, t.Width as usize * 4));
            }
            c.Unmap(&st, 0);
            return Ok((t.Width, t.Height, px));
        }
        Err(Error::new(E_FAIL, "nothing came"))
    }
}
