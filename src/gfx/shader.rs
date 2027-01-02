//! Shader compilation with an on-disk cache, so the compiler runs once per version and is
//! unloaded afterwards instead of sitting in memory.

use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::System::LibraryLoader::*;

fn fnv(parts: &[&str]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for p in parts {
        for b in p.bytes().chain([0]) {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    h
}

type D3DCompileFn = unsafe extern "system" fn(
    *const core::ffi::c_void,
    usize,
    PCSTR,
    *const D3D_SHADER_MACRO,
    *mut core::ffi::c_void,
    PCSTR,
    PCSTR,
    u32,
    u32,
    *mut *mut core::ffi::c_void,
    *mut *mut core::ffi::c_void,
) -> HRESULT;

pub fn compile(src: &str, entry: &str, target: &str) -> Result<Vec<u8>> {
    let path: PathBuf = crate::settings::cache_dir().join("shaders").join(format!("{:016x}.cso", fnv(&[src, entry, target])));
    if let Ok(b) = std::fs::read(&path) {
        // Direct3D checks the container's own checksum when the shader is created.
        if b.starts_with(b"DXBC") {
            return Ok(b);
        }
    }
    let code = unsafe { compile_now(src, entry, target)? };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
        let _ = std::fs::write(&path, &code);
    }
    Ok(code)
}

unsafe fn compile_now(src: &str, entry: &str, target: &str) -> Result<Vec<u8>> {
    let lib = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
    let run = || -> Result<Vec<u8>> {
        let f = GetProcAddress(lib, s!("D3DCompile")).ok_or_else(|| Error::from(ERROR_PROC_NOT_FOUND))?;
        let f: D3DCompileFn = std::mem::transmute(f);
        let entry = std::ffi::CString::new(entry).unwrap();
        let target = std::ffi::CString::new(target).unwrap();
        let (mut code, mut msgs) = (std::ptr::null_mut(), std::ptr::null_mut());
        const OPTIMIZATION_LEVEL3: u32 = 1 << 15;
        let hr = f(
            src.as_ptr() as _,
            src.len(),
            PCSTR::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            PCSTR(entry.as_ptr() as _),
            PCSTR(target.as_ptr() as _),
            OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            &mut msgs,
        );
        let msgs = (!msgs.is_null()).then(|| ID3DBlob::from_raw(msgs));
        let code = (!code.is_null()).then(|| ID3DBlob::from_raw(code));
        let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
        match (hr.ok(), code) {
            (Ok(()), Some(c)) => Ok(bytes(&c)),
            (r, _) => {
                let m = msgs.as_ref().map(|m| String::from_utf8_lossy(&bytes(m)).into_owned()).unwrap_or_default();
                crate::log!("shader {}: {m}", entry.to_string_lossy());
                Err(r.err().unwrap_or_else(|| E_FAIL.into()))
            }
        }
    };
    let r = run();
    let _ = FreeLibrary(lib);
    r
}
