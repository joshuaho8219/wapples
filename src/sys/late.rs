//! Functions from libraries that not every Windows has, such as those for Wi-Fi on a server or for
//! films on the editions without a player. Named the usual way, they would keep the whole program
//! from starting where they are missing. These are looked up when they are first needed.

use windows::core::*;
use windows::Win32::System::LibraryLoader::*;

pub fn find(lib: PCWSTR, name: PCSTR) -> usize {
    unsafe { LoadLibraryExW(lib, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|m| GetProcAddress(m, name)).map_or(0, |p| p as usize) }
}

/// Declares functions like the ones in a header, with what each returns where there is no such thing.
#[macro_export]
macro_rules! late {
    ($lib:literal $(fn $name:ident($($a:ident: $t:ty),* $(,)?) -> $r:ty = $none:expr;)*) => {$(
        #[allow(non_snake_case, clippy::too_many_arguments)]
        unsafe fn $name($($a: $t),*) -> $r {
            static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            let at = *AT.get_or_init(|| {
                $crate::sys::late::find(windows::core::w!($lib), windows::core::PCSTR(concat!(stringify!($name), "\0").as_ptr()))
            });
            if at == 0 {
                return $none;
            }
            let f: unsafe extern "system" fn($($t),*) -> $r = std::mem::transmute(at);
            f($($a),*)
        }
    )*};
}
