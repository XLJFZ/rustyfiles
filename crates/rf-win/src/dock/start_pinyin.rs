//! Mandarin sort names for the Start index, not display names. Use Windows' ICU so Start can
//! put 小米互联服务 under X even when the system's display language is not Chinese.

use std::ffi::c_void;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{s, w};

type Open = unsafe extern "C" fn(*const u16, i32, i32, *const u16, i32, *mut c_void, *mut i32) -> *mut c_void;
type Convert = unsafe extern "C" fn(*const c_void, *mut u16, *mut i32, i32, i32, *mut i32, *mut i32);
type Close = unsafe extern "C" fn(*mut c_void);

struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

pub(super) struct Pinyin {
    handle: *mut c_void,
    convert: Convert,
    close: Close,
    _library: Library,
}

impl Pinyin {
    pub(super) fn new() -> Option<Self> {
        // The split ICU DLL was used on older Windows 10. Loading it dynamically keeps Start
        // available on Windows installations without these transliteration APIs.
        [w!("icu.dll"), w!("icuin.dll")].into_iter().find_map(|dll| unsafe {
            let library = Library(LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?);
            // SAFETY: these named exports have the ICU C signatures above. Keep the module
            // loaded until after the transliterator is closed.
            let open: Open = std::mem::transmute(GetProcAddress(library.0, s!("utrans_openU"))?);
            let convert: Convert = std::mem::transmute(GetProcAddress(library.0, s!("utrans_transUChars"))?);
            let close: Close = std::mem::transmute(GetProcAddress(library.0, s!("utrans_close"))?);
            let id: Vec<u16> = "Han-Latin; Latin-ASCII".encode_utf16().collect();
            let mut error = 0;
            let handle = open(id.as_ptr(), id.len() as i32, 0, std::ptr::null(), 0, std::ptr::null_mut(), &mut error);
            if handle.is_null() {
                return None;
            }
            let pinyin = Self { handle, convert, close, _library: library };
            (error <= 0).then_some(pinyin)
        })
    }

    pub(super) fn name(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if !name.chars().next().is_some_and(is_han) {
            return None;
        }
        let mut buf: Vec<u16> = name.encode_utf16().collect();
        let mut len = i32::try_from(buf.len()).ok()?;
        let cap = len.checked_mul(12)?.checked_add(1)?;
        buf.resize(cap as usize, 0);
        let (mut limit, mut error) = (len, 0);
        // SAFETY: ICU can read and write up to `cap` UTF-16 units in the buffer.
        unsafe { (self.convert)(self.handle, buf.as_mut_ptr(), &mut len, cap, 0, &mut limit, &mut error) };
        if error > 0 || !(0..cap).contains(&len) {
            return None;
        }
        let key = String::from_utf16(&buf[..len as usize]).ok()?;
        key.as_bytes().first().is_some_and(u8::is_ascii_alphabetic).then_some(key)
    }
}

impl Drop for Pinyin {
    fn drop(&mut self) {
        unsafe { (self.close)(self.handle) };
    }
}

fn is_han(c: char) -> bool {
    matches!(c as u32, 0x3007 | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fa1f | 0x30000..=0x323af)
}
