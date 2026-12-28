//! Dynamic refresh rate (issues 6053, 3915, 4594): Windows raises the display from 60 to 120 or 240 Hz as soon as something moves,
//! but hides that from a program's swap chains, which go on seeing 60 Hz. The frame clock (`DwmFlush`) does follow the raised rate, so
//! a window drew 240 frames a second into a queue emptied 60 times a second, and what was on screen fell a second or more behind.

use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{HRESULT, s, w};

/// Lets this process's swap chains see the display's real refresh rate. Once, before the first swap chain is made; it holds until the
/// process ends. False on Windows 10, which has neither the call nor a dynamic refresh rate.
pub fn follow_real_rate() -> bool {
    type Disable = unsafe extern "system" fn() -> HRESULT;
    unsafe {
        // (never freed: the interface keeps dxgi.dll loaded anyway)
        let Ok(dxgi) = LoadLibraryExW(w!("dxgi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(f) = GetProcAddress(dxgi, s!("DXGIDisableVBlankVirtualization")) else { return false };
        // SAFETY: the export takes nothing and returns an HRESULT (dxgi1_6.h).
        let disable: Disable = std::mem::transmute(f);
        let done = disable();
        if done.is_err() {
            log::warn!("dxgi: the real refresh rate stays hidden: {done:?}");
        }
        done.is_ok()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_11_shows_its_real_refresh_rate() {
        // the call came with Windows 11 22H2 (22621); older ones answer false and must not fail
        let done = super::follow_real_rate();
        if crate::osver::build() >= 22621 {
            assert!(done);
        }
    }
}
