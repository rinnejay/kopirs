//! C-compatible numeric formatting for the assembly back ends.
//!
//! The C emitters print float literals with `printf("%.9g")` / `%.15g`, whose
//! rounding differs from Rust's own float formatting. Going through libc keeps
//! the generated data section byte-identical.

use std::ffi::{c_char, c_int};

unsafe extern "C" {
    fn snprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ...) -> c_int;
}

fn snprintf_f64(value: f64, fmt: &'static [u8]) -> String {
    let mut buf = [0u8; 64];
    let n = unsafe {
        snprintf(
            buf.as_mut_ptr().cast(),
            buf.len(),
            fmt.as_ptr().cast(),
            value,
        )
    };
    if n <= 0 {
        return String::new();
    }
    let n = (n as usize).min(buf.len() - 1);
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// `printf("%.9g", value)`.
#[must_use]
pub fn g9(value: f64) -> String {
    snprintf_f64(value, b"%.9g\0")
}

/// `printf("%.15g", value)`.
#[must_use]
pub fn g15(value: f64) -> String {
    snprintf_f64(value, b"%.15g\0")
}
