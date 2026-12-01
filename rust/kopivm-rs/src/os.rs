//! Minimal libc bindings, just the calls the VM builtins make.
//!
//! The C VM talks to the kernel directly; keeping the same calls (instead of
//! `std::fs` wrappers) preserves fd numbers, `-errno` results and socket
//! semantics exactly.

#![allow(non_camel_case_types)]

use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_uint, c_void};

/// `struct sockaddr_in`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SockaddrIn {
    /// `AF_INET`.
    pub sin_family: u16,
    /// Network byte order port.
    pub sin_port: u16,
    /// Network byte order address.
    pub sin_addr: u32,
    /// Padding.
    pub sin_zero: [u8; 8],
}

impl Default for SockaddrIn {
    fn default() -> Self {
        Self {
            sin_family: 2,
            sin_port: 0,
            sin_addr: 0,
            sin_zero: [0; 8],
        }
    }
}

impl SockaddrIn {
    /// Zeroed address with `AF_INET`.
    pub fn new() -> Self {
        Self::default()
    }
}

/// `struct pollfd`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollFd {
    /// File descriptor.
    pub fd: c_int,
    /// Requested events.
    pub events: i16,
    /// Returned events.
    pub revents: i16,
}

/// `struct timespec`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Timespec {
    /// Seconds.
    pub tv_sec: i64,
    /// Nanoseconds.
    pub tv_nsec: i64,
}

/// `CLOCK_REALTIME`.
pub const CLOCK_REALTIME: c_int = 0;
/// `CLOCK_MONOTONIC`.
pub const CLOCK_MONOTONIC: c_int = 1;
/// `POLLIN`.
pub const POLLIN: i16 = 1;
/// `POLLERR`.
pub const POLLERR: i16 = 8;
/// `POLLHUP`.
pub const POLLHUP: i16 = 16;
/// `POLLNVAL`.
pub const POLLNVAL: i16 = 32;
/// `EINTR`.
pub const ENOTSOCK: i32 = 88;

extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn lseek(fd: c_int, off: i64, whence: c_int) -> i64;
    fn mkdir(path: *const c_char, mode: c_uint) -> c_int;
    fn unlink(path: *const c_char) -> c_int;
    fn rename(old: *const c_char, new: *const c_char) -> c_int;
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn connect(fd: c_int, addr: *const SockaddrIn, len: u32) -> c_int;
    fn bind(fd: c_int, addr: *const SockaddrIn, len: u32) -> c_int;
    fn listen(fd: c_int, backlog: c_int) -> c_int;
    fn accept(fd: c_int, addr: *mut SockaddrIn, len: *mut u32) -> c_int;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
    fn getsockname(fd: c_int, addr: *mut SockaddrIn, len: *mut u32) -> c_int;
    fn shutdown(fd: c_int, how: c_int) -> c_int;
    fn sendto(
        fd: c_int,
        buf: *const c_void,
        n: usize,
        flags: c_int,
        addr: *const SockaddrIn,
        len: u32,
    ) -> isize;
    fn recvfrom(
        fd: c_int,
        buf: *mut c_void,
        n: usize,
        flags: c_int,
        addr: *mut SockaddrIn,
        len: *mut u32,
    ) -> isize;
    fn send(fd: c_int, buf: *const c_void, n: usize, flags: c_int) -> isize;
    fn poll(fds: *mut PollFd, n: u64, timeout: c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, arg: c_int) -> c_int;
    fn nanosleep(req: *const Timespec, rem: *mut Timespec) -> c_int;
    fn clock_gettime(clock: c_int, ts: *mut Timespec) -> c_int;
    fn getrusage(who: c_int, usage: *mut c_void) -> c_int;
    fn snprintf(buf: *mut c_char, n: usize, fmt: *const c_char, ...) -> c_int;
    fn __errno_location() -> *mut c_int;
}

/// Current `errno`.
pub fn errno() -> i32 {
    unsafe { *__errno_location() }
}

/// Host to network, 16-bit.
pub fn htons(v: u16) -> u16 {
    v.to_be()
}

/// Network to host, 16-bit.
pub fn ntohs(v: u16) -> u16 {
    u16::from_be(v)
}

/// Host to network, 32-bit.
pub fn htonl(v: u32) -> u32 {
    v.to_be()
}

/// Network to host, 32-bit.
pub fn ntohl(v: u32) -> u32 {
    u32::from_be(v)
}

/// `MSG_NOSIGNAL` on Linux.
pub const MSG_NOSIGNAL: c_int = 0x4000;

/// Opens `path` with the C `open` flags; returns `-errno` on failure.
pub fn sys_open(path: &[u8], flags: i32, mode: i32) -> i64 {
    let Ok(c) = CString::new(path) else {
        return -22;
    };
    let r = unsafe { open(c.as_ptr(), flags, mode as c_uint) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `close`.
pub fn sys_close(fd: i32) -> i64 {
    i64::from(unsafe { close(fd) })
}

/// `read`, returning `-errno` on failure.
pub fn sys_read(fd: i32, buf: &mut [u8]) -> i64 {
    let r = unsafe { read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        r as i64
    }
}

/// `write` of a whole buffer, retrying short writes.
pub fn write_all(fd: i32, bytes: &[u8]) -> i64 {
    let mut done = 0usize;
    while done < bytes.len() {
        let r = unsafe { write(fd, bytes[done..].as_ptr().cast(), bytes.len() - done) };
        if r < 0 {
            if errno() == 4 {
                continue;
            }
            return i64::from(-errno());
        }
        if r == 0 {
            break;
        }
        done += r as usize;
    }
    done as i64
}

/// `lseek`, returning `-errno` on failure.
pub fn sys_lseek(fd: i32, off: i64, whence: i32) -> i64 {
    let r = unsafe { lseek(fd, off, whence) };
    if r < 0 {
        i64::from(-errno())
    } else {
        r
    }
}

/// `mkdir` with mode 0755, returning `-errno` on failure.
pub fn sys_mkdir(path: &[u8]) -> i64 {
    let Ok(c) = CString::new(path) else {
        return -22;
    };
    let r = unsafe { mkdir(c.as_ptr(), 0o755) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `unlink`, returning `-errno` on failure.
pub fn sys_unlink(path: &[u8]) -> i64 {
    let Ok(c) = CString::new(path) else {
        return -22;
    };
    let r = unsafe { unlink(c.as_ptr()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `rename`, returning `-errno` on failure.
pub fn sys_rename(old: &[u8], new: &[u8]) -> i64 {
    let (Ok(o), Ok(n)) = (CString::new(old), CString::new(new)) else {
        return -22;
    };
    let r = unsafe { rename(o.as_ptr(), n.as_ptr()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `socket`.
pub fn sys_socket(domain: i32, kind: i32) -> i64 {
    i64::from(unsafe { socket(domain, kind, 0) })
}

fn address(ip: i64, port: i64) -> SockaddrIn {
    SockaddrIn {
        sin_family: 2,
        sin_port: htons((port & 0xffff) as u16),
        sin_addr: htonl((ip & 0xffff_ffff) as u32),
        sin_zero: [0; 8],
    }
}

/// `connect`, returning `-errno` on failure.
pub fn sys_connect(fd: i32, ip: i64, port: i64) -> i64 {
    let sa = address(ip, port);
    let r = unsafe { connect(fd, &sa, std::mem::size_of::<SockaddrIn>() as u32) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `bind`, returning `-errno` on failure.
pub fn sys_bind(fd: i32, ip: i64, port: i64) -> i64 {
    let sa = address(ip, port);
    let r = unsafe { bind(fd, &sa, std::mem::size_of::<SockaddrIn>() as u32) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `listen`, returning `-errno` on failure.
pub fn sys_listen(fd: i32, backlog: i32) -> i64 {
    let r = unsafe { listen(fd, backlog) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `accept`, returning `-errno` on failure.
pub fn sys_accept(fd: i32) -> i64 {
    let r = unsafe { accept(fd, std::ptr::null_mut(), std::ptr::null_mut()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `setsockopt(int)`, returning `-errno` on failure.
pub fn sys_setsockopt(fd: i32, level: i32, name: i32, value: i32) -> i64 {
    let r = unsafe {
        setsockopt(
            fd,
            level,
            name,
            (&value as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// Sets both socket timeouts with `struct timeval`.
pub fn sys_timeout(fd: i32, ms: i64) -> i64 {
    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    let tv = Timeval {
        tv_sec: ms / 1000,
        tv_usec: (ms % 1000) * 1000,
    };
    // SOL_SOCKET=1, SO_RCVTIMEO=20, SO_SNDTIMEO=21
    let mut r = unsafe {
        setsockopt(
            fd,
            1,
            20,
            (&tv as *const Timeval).cast(),
            std::mem::size_of::<Timeval>() as u32,
        )
    };
    if r == 0 {
        r = unsafe {
            setsockopt(
                fd,
                1,
                21,
                (&tv as *const Timeval).cast(),
                std::mem::size_of::<Timeval>() as u32,
            )
        };
    }
    if r < 0 {
        i64::from(-errno())
    } else {
        0
    }
}

/// `getsockname` port, returning `-errno` on failure.
pub fn sys_localport(fd: i32) -> i64 {
    let mut sa = SockaddrIn::new();
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    let r = unsafe { getsockname(fd, &mut sa, &mut len) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(ntohs(sa.sin_port))
    }
}

/// `shutdown`, returning `-errno` on failure.
pub fn sys_shutdown(fd: i32, how: i32) -> i64 {
    let r = unsafe { shutdown(fd, how) };
    if r < 0 {
        i64::from(-errno())
    } else {
        i64::from(r)
    }
}

/// `send` with `MSG_NOSIGNAL`, falling back to `write` for non-sockets.
pub fn sys_send(fd: i32, buf: &[u8]) -> i64 {
    let r = unsafe { send(fd, buf.as_ptr().cast(), buf.len(), MSG_NOSIGNAL) };
    if r < 0 && errno() == ENOTSOCK {
        return sys_read_write(fd, buf);
    }
    if r < 0 {
        i64::from(-errno())
    } else {
        r as i64
    }
}

fn sys_read_write(fd: i32, buf: &[u8]) -> i64 {
    let r = unsafe { write(fd, buf.as_ptr().cast(), buf.len()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        r as i64
    }
}

/// `sendto`, returning `-errno` on failure.
pub fn sys_sendto(fd: i32, ip: i64, port: i64, buf: &[u8]) -> i64 {
    let sa = address(ip, port);
    let r = unsafe {
        sendto(
            fd,
            buf.as_ptr().cast(),
            buf.len(),
            0,
            &sa,
            std::mem::size_of::<SockaddrIn>() as u32,
        )
    };
    if r < 0 {
        i64::from(-errno())
    } else {
        r as i64
    }
}

/// `recvfrom`; returns `(n, ip, port)` or `(-errno, 0, 0)`.
pub fn sys_recvfrom(fd: i32, buf: &mut [u8]) -> (i64, i64, i64) {
    let mut sa = SockaddrIn::new();
    let mut len = std::mem::size_of::<SockaddrIn>() as u32;
    let n = unsafe { recvfrom(fd, buf.as_mut_ptr().cast(), buf.len(), 0, &mut sa, &mut len) };
    if n < 0 {
        (i64::from(-errno()), 0, 0)
    } else {
        (
            n as i64,
            i64::from(ntohl(sa.sin_addr)),
            i64::from(ntohs(sa.sin_port)),
        )
    }
}

/// `poll` over `fds`, writing `revents` flags; returns `(count, -errno)`.
pub fn sys_poll(fds: &[i32], revents: &mut [i64], timeout: i32) -> i64 {
    let n = fds.len().min(64);
    let mut pf = vec![
        PollFd {
            fd: -1,
            events: 0,
            revents: 0
        };
        n
    ];
    for (i, slot) in pf.iter_mut().enumerate() {
        slot.fd = fds[i];
        slot.events = POLLIN;
    }
    let r = unsafe { poll(pf.as_mut_ptr(), n as u64, timeout) };
    if r < 0 {
        return i64::from(-errno());
    }
    let mut count = 0i64;
    for i in 0..n {
        let mut v = 0i64;
        if pf[i].revents & POLLIN != 0 {
            v |= 1;
        }
        if pf[i].revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
            v |= 2;
        }
        revents[i] = v;
        if pf[i].revents != 0 {
            count += 1;
        }
    }
    count
}

/// `fcntl(fd, F_GETFL)` then `F_SETFL | O_NONBLOCK`; `-errno` on failure.
pub fn sys_setnonblock(fd: i32) -> i64 {
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;
    let fl = unsafe { fcntl(fd, F_GETFL, 0) };
    if fl < 0 {
        return i64::from(-errno());
    }
    let r = unsafe { fcntl(fd, F_SETFL, fl | O_NONBLOCK) };
    if r < 0 {
        i64::from(-errno())
    } else {
        0
    }
}

/// Reads one byte from stdin after making it non-blocking.
pub fn sys_key() -> i64 {
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;
    unsafe {
        let fl = fcntl(0, F_GETFL, 0);
        fcntl(0, F_SETFL, fl | O_NONBLOCK);
    }
    let mut byte = [0u8; 1];
    let r = sys_read(0, &mut byte);
    if r == 1 {
        i64::from(byte[0])
    } else {
        -1
    }
}

/// `nanosleep`, returning `-errno` on failure.
pub fn sys_sleep(ms: i64) -> i64 {
    let ts = Timespec {
        tv_sec: ms / 1000,
        tv_nsec: (ms % 1000) * 1_000_000,
    };
    let r = unsafe { nanosleep(&ts, std::ptr::null_mut()) };
    if r < 0 {
        i64::from(-errno())
    } else {
        0
    }
}

/// `time()` (seconds since the epoch).
pub fn sys_time() -> i64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { clock_gettime(CLOCK_REALTIME, &mut ts) };
    ts.tv_sec
}

/// `mono()` (milliseconds since boot).
pub fn sys_mono() -> i64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1000 + ts.tv_nsec / 1_000_000
}

/// `clock_gettime(CLOCK_MONOTONIC)` in nanoseconds.
pub fn monotonic_ns() -> i64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1_000_000_000 + ts.tv_nsec
}

/// Peak resident set size in kilobytes, like `getrusage(RUSAGE_SELF).ru_maxrss`.
pub fn max_rss_kb() -> i64 {
    // glibc `struct rusage`: two `timeval`s (32 bytes) then `long ru_maxrss`.
    let mut usage = [0i64; 18];
    unsafe { getrusage(0, usage.as_mut_ptr().cast()) };
    usage[4]
}

/// `snprintf` with a caller-supplied format.
pub fn format_g(value: f64, precision: usize) -> String {
    let mut buf = [0u8; 64];
    let fmt = if precision == 9 {
        b"%.9g\0".as_slice()
    } else {
        b"%.15g\0".as_slice()
    };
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
    String::from_utf8_lossy(&buf[..n as usize]).into_owned()
}
