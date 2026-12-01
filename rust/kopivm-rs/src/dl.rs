//! Minimal `dlopen`/`dlsym` wrapper used by the native backends.
//!
//! The C VM loads every driver (`libEGL`, `libGLESv2`, `libvulkan`,
//! `libopenal`, ...) at run time, so the Rust port has to do the same instead
//! of linking against them.

use std::ffi::{CString, c_char, c_int, c_void};

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// A loaded shared library. Handles are never closed, matching the C code
/// which keeps every driver mapped until the process exits.
pub struct Lib(*mut c_void);

// SAFETY: a `dlopen` handle is process-wide and the wrapper only reads it.
unsafe impl Send for Lib {}
// SAFETY: same as above; symbols are resolved through the C API.
unsafe impl Sync for Lib {}

impl Lib {
    /// Opens the first library that exists from `names`.
    #[must_use]
    pub fn open(names: &[&str]) -> Option<Self> {
        for name in names {
            let Ok(cname) = CString::new(*name) else {
                continue;
            };
            // SAFETY: `cname` is NUL-terminated and valid for the call.
            let handle = unsafe { dlopen(cname.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
            if !handle.is_null() {
                return Some(Self(handle));
            }
        }
        None
    }

    /// Resolves a symbol, returning `None` when it is missing.
    #[must_use]
    pub fn sym(&self, name: &str) -> Option<*mut c_void> {
        let cname = CString::new(name).ok()?;
        // SAFETY: the handle came from `dlopen` and is still open.
        let ptr = unsafe { dlsym(self.0, cname.as_ptr()) };
        (!ptr.is_null()).then_some(ptr)
    }
}

/// Reinterprets a `dlsym` result as a function pointer.
///
/// # Safety
///
/// `ptr` must point at a function with the exact signature `F`; the caller
/// promises the symbol name and signature match the C declaration.
pub unsafe fn func<F: Copy>(ptr: *mut c_void) -> F {
    // SAFETY: guaranteed by the caller.
    unsafe { std::mem::transmute_copy::<*mut c_void, F>(&ptr) }
}
