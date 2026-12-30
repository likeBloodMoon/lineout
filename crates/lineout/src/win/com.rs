//! Small helpers shared by everything that talks to COM and Win32.

use std::ffi::c_void;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;

/// UTF-16 with a terminating zero, for `PCWSTR` parameters.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn pcwstr(buffer: &[u16]) -> PCWSTR {
    PCWSTR(buffer.as_ptr())
}

/// Copy a COM-allocated string and free the original.
///
/// # Safety
/// `p` must be null or a zero-terminated string allocated with `CoTaskMemAlloc`.
pub unsafe fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = String::from_utf16_lossy(unsafe { p.as_wide() });
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

/// Text up to the first zero in a fixed buffer.
pub fn from_wide_buffer(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Read slot `index` of a COM object's vtable as a function pointer of type `F`.
///
/// # Safety
/// `object` must be a live COM interface pointer whose vtable has at least `index + 1`
/// entries, and `F` must be the `extern "system"` signature of that entry.
pub unsafe fn vtable_slot<F: Copy>(object: *mut c_void, index: usize) -> F {
    debug_assert_eq!(
        std::mem::size_of::<F>(),
        std::mem::size_of::<*const c_void>()
    );
    unsafe {
        let vtable = *(object as *const *const *const c_void);
        std::mem::transmute_copy(&*vtable.add(index))
    }
}
