//! X11 host window, mirroring `vm/linux_host.c`.
//!
//! The C VM opens a 1280x720 window when `$DISPLAY` is set and
//! `$KOPI_WINDOW != "0"`, hands the window handle to EGL, and prints
//! `KOPI: window X11 1280x720 (id 0x...)` on stderr. Programs read input
//! through `Net.inputEvent()`; injected events come from `Net.inject*`.
//!
//! Xlib is loaded with `dlopen` like every other driver, so no build-time
//! dependency is added.

use std::ffi::{CString, c_int, c_ulong, c_void};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::dl::{Lib, func};

type Display = *mut c_void;
type XOpenDisplay = unsafe extern "C" fn(*const u8) -> Display;
type XDefaultScreen = unsafe extern "C" fn(Display) -> c_int;
type XRootWindow = unsafe extern "C" fn(Display, c_int) -> c_ulong;
type XCreateSimpleWindow =
    unsafe extern "C" fn(Display, c_ulong, c_int, c_int, u32, u32, u32, c_ulong, c_ulong) -> c_ulong;
type XStoreName = unsafe extern "C" fn(Display, c_ulong, *const u8) -> c_int;
type XMapWindow = unsafe extern "C" fn(Display, c_ulong) -> c_int;
type XFlush = unsafe extern "C" fn(Display) -> c_int;
type XPending = unsafe extern "C" fn(Display) -> c_int;
type XNextEvent = unsafe extern "C" fn(Display, *mut c_void) -> c_int;
type XDestroyWindow = unsafe extern "C" fn(Display, c_ulong) -> c_int;
type XCloseDisplay = unsafe extern "C" fn(Display) -> c_int;

struct X11 {
    display: Display,
    window: c_ulong,
}

// SAFETY: the Xlib display pointer is only used through the host mutex.
unsafe impl Send for X11 {}

struct Host {
    ready: bool,
    x: Option<X11>,
    /// `XEvent` is a 24-word union; an oversized opaque buffer is enough for
    /// `XNextEvent`, whose contents are ignored until event translation lands.
    event: Box<[u64; 32]>,
}

fn host() -> MutexGuard<'static, Host> {
    static HOST: OnceLock<Mutex<Host>> = OnceLock::new();
    HOST.get_or_init(|| {
        Mutex::new(Host {
            ready: false,
            x: None,
            event: Box::new([0; 32]),
        })
    })
    .lock()
    .unwrap()
}

fn env_is_zero(name: &str) -> bool {
    matches!(std::env::var(name), Ok(v) if v.starts_with('0'))
}

/// Creates the window once, exactly like `kopivm_host_prepare_gl`.
pub fn prepare_gl() {
    let mut h = host();
    if h.ready || env_is_zero("KOPI_WINDOW") || std::env::var_os("DISPLAY").is_none() {
        return;
    }
    let Some(lib) = Lib::open(&["libX11.so.6", "libX11.so"]) else {
        return;
    };
    macro_rules! sym {
        ($name:literal, $ty:ty) => {
            // SAFETY: Xlib API signature.
            lib.sym($name).map(|p| unsafe { func::<$ty>(p) })
        };
    }
    let (
        Some(open_display),
        Some(default_screen),
        Some(root_window),
        Some(create_window),
        Some(map_window),
    ) = (
        sym!("XOpenDisplay", XOpenDisplay),
        sym!("XDefaultScreen", XDefaultScreen),
        sym!("XRootWindow", XRootWindow),
        sym!("XCreateSimpleWindow", XCreateSimpleWindow),
        sym!("XMapWindow", XMapWindow),
    )
    else {
        return;
    };

    // SAFETY: all calls use handles returned by this Xlib connection.
    unsafe {
        let display = open_display(std::ptr::null());
        if display.is_null() {
            return;
        }
        let screen = default_screen(display);
        let root = root_window(display, screen);
        // 1280x720, no border, black background (0 = BlackPixel on the
        // default visual), same geometry as `linux_host.c`.
        let window = create_window(display, root, 0, 0, 1280, 720, 0, 0, 0);
        if window == 0 {
            return;
        }
        if let Some(store_name) = sym!("XStoreName", XStoreName) {
            if let Ok(title) = CString::new("Kopi Guys 3D") {
                store_name(display, window, title.as_ptr().cast::<u8>());
            }
        }
        map_window(display, window);
        if let Some(flush) = sym!("XFlush", XFlush) {
            flush(display);
        }
        h.ready = true;
        h.x = Some(X11 { display, window });
        eprintln!("KOPI: window X11 1280x720 (id 0x{window:x})");
    }
}

/// Pumps pending X11 events once per frame (`kopivm_host_frame`).
///
/// Events are drained so the window stays responsive; translation into
/// `Net.inputEvent()` entries is fed by `Net.inject*` exactly as before.
pub fn frame() {
    let mut h = host();
    let Some(display) = h.x.as_ref().map(|x| x.display) else {
        return;
    };
    if !h.ready {
        return;
    }
    let Some(lib) = Lib::open(&["libX11.so.6", "libX11.so"]) else {
        return;
    };
    let Some(pending) = lib
        .sym("XPending")
        // SAFETY: Xlib API signature.
        .map(|p| unsafe { func::<XPending>(p) })
    else {
        return;
    };
    let Some(next_event) = lib
        .sym("XNextEvent")
        // SAFETY: Xlib API signature.
        .map(|p| unsafe { func::<XNextEvent>(p) })
    else {
        return;
    };
    // SAFETY: `x.display` is a live Xlib connection and `h.event` is large
    // enough for any `XEvent`.
    unsafe {
        while pending(display) > 0 {
            let _ = next_event(display, h.event.as_mut_ptr().cast::<c_void>());
        }
    }
}

/// `kopivm_host_platform`: `op == 0` reports whether a window exists.
pub fn platform(op: i32, _a: i32, _b: i32) -> i32 {
    match op {
        0 => {
            prepare_gl();
            if host().ready { 0 } else { -1 }
        }
        _ => {
            if host().ready { 0 } else { -1 }
        }
    }
}

/// Returns true when a window exists.
#[must_use]
pub fn available() -> bool {
    host().ready
}

/// Destroys the window (`kopivm_host_shutdown`).
pub fn shutdown() {
    let mut h = host();
    let Some(x) = h.x.take() else {
        h.ready = false;
        return;
    };
    let Some(lib) = Lib::open(&["libX11.so.6", "libX11.so"]) else {
        h.ready = false;
        return;
    };
    // SAFETY: handles came from `XOpenDisplay`.
    unsafe {
        if let Some(destroy_window) = lib
            .sym("XDestroyWindow")
            .map(|p| func::<XDestroyWindow>(p))
        {
            destroy_window(x.display, x.window);
        }
        if let Some(close_display) = lib
            .sym("XCloseDisplay")
            .map(|p| func::<XCloseDisplay>(p))
        {
            close_display(x.display);
        }
    }
    h.ready = false;
}

/// The window handle passed to EGL, or 0.
#[must_use]
pub fn window() -> c_ulong {
    let h = host();
    if h.ready {
        h.x.as_ref().map_or(0, |x| x.window)
    } else {
        0
    }
}
