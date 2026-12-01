//! Native `Net.*` extension backend: assets, sockets, input queue and
//! capability probe.
//!
//! Mirrors `vm/gfx.inc` (asset/socket/input) and the `gfx_*_available`
//! probes used by `Net.caps()` (builtin 124). The GPU and audio backends live
//! in [`crate::gpu`] and [`crate::audio`].

use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_int, c_void};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// `KOPI_CAP_*` bits returned by `Net.caps()`.
pub const CAP_AUDIO: i64 = 1;
/// Vulkan backend compiled/loaded.
pub const CAP_VK: i64 = 2;
/// OpenGL ES backend loaded.
pub const CAP_GL: i64 = 4;
/// Asset manager / plain-file reading.
pub const CAP_ASSET: i64 = 8;
/// Input event queue.
pub const CAP_INPUT: i64 = 16;
/// Monotonic clock.
pub const CAP_TIME: i64 = 32;
/// POSIX sockets.
pub const CAP_SOCKET: i64 = 64;

/// Input event kinds, matching `KOPI_INPUT_*`.
pub const INPUT_TOUCH: i64 = 0;
/// Key press/release.
pub const INPUT_KEY: i64 = 1;
/// Gamepad axis/button.
pub const INPUT_GAMEPAD: i64 = 2;

const QUEUE_CAPACITY: usize = 1024;

/// One queued input event; layout mirrors `KopiInputEvent`.
#[derive(Clone, Copy, Default)]
pub struct InputEvent {
    /// `INPUT_TOUCH`, `INPUT_KEY` or `INPUT_GAMEPAD`.
    pub kind: i64,
    /// Touch/key action code (down, up, move, ...).
    pub action: i64,
    /// Pointer id, key code or device id, depending on `kind`.
    pub a: i64,
    /// Meta state or button id.
    pub b: i64,
    /// Touch x in pixels.
    pub x: f32,
    /// Touch y in pixels.
    pub y: f32,
    /// Gamepad axis value.
    pub z: f32,
    /// Caller timestamp.
    pub ts: i64,
}

fn queue() -> MutexGuard<'static, VecDeque<InputEvent>> {
    static QUEUE: OnceLock<Mutex<VecDeque<InputEvent>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| Mutex::new(VecDeque::with_capacity(QUEUE_CAPACITY)))
        .lock()
        .unwrap()
}

/// Pushes an event, dropping it when the queue is full (same as C).
pub fn input_push(event: InputEvent) {
    let mut q = queue();
    if q.len() < QUEUE_CAPACITY - 1 {
        q.push_back(event);
    }
}

/// Pops the oldest event, if any.
pub fn input_pop() -> Option<InputEvent> {
    queue().pop_front()
}

// ── assets ────────────────────────────────────────────────────────────

enum AssetData {
    File(std::fs::File),
    Memory { data: Vec<u8>, pos: usize },
}

struct Asset {
    data: AssetData,
}

/// Assets packed inside a `.kapp`, available before touching the filesystem.
fn packed() -> MutexGuard<'static, Vec<(String, Vec<u8>)>> {
    static PACKED: OnceLock<Mutex<Vec<(String, Vec<u8>)>>> = OnceLock::new();
    PACKED
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap()
}

fn norm_asset(name: &str) -> &str {
    name.strip_prefix("./").unwrap_or(name)
}

/// Registers the assets of a loaded `.kapp`; later `Net.assetOpen` calls see
/// them before the filesystem.
pub fn install_assets(list: &[(String, Vec<u8>)]) {
    let mut table = packed();
    for (name, data) in list {
        let name = norm_asset(name).to_string();
        if !table.iter().any(|(n, _)| *n == name) {
            table.push((name, data.clone()));
        }
    }
}

fn memory_asset(name: &str) -> Option<Vec<u8>> {
    let name = norm_asset(name);
    packed()
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, data)| data.clone())
}

fn assets() -> MutexGuard<'static, Vec<Option<Asset>>> {
    static ASSETS: OnceLock<Mutex<Vec<Option<Asset>>>> = OnceLock::new();
    ASSETS
        .get_or_init(|| Mutex::new((0..256).map(|_| None).collect()))
        .lock()
        .unwrap()
}

/// `gfx_asset_open`: returns a slot in `1..256`, or `-1`.
pub fn asset_open(path: &[u8]) -> i32 {
    let text = match std::str::from_utf8(path) {
        Ok(text) => text,
        Err(_) => return -1,
    };
    let data = if let Some(bytes) = memory_asset(text) {
        AssetData::Memory { data: bytes, pos: 0 }
    } else {
        match std::fs::File::open(text) {
            Ok(file) => AssetData::File(file),
            Err(_) => return -1,
        }
    };
    let mut table = assets();
    for (i, slot) in table.iter_mut().enumerate().skip(1) {
        if slot.is_none() {
            *slot = Some(Asset { data });
            return i as i32;
        }
    }
    -1
}

/// `gfx_asset_read`: reads up to `len` bytes into `buf` (one byte per slot),
/// returning the byte count or `-1`.
pub fn asset_read(slot: i32, buf: &mut [i64], len: i32) -> i32 {
    let mut table = assets();
    let Some(slot) = usize::try_from(slot).ok().filter(|&s| s > 0 && s < 256) else {
        return -1;
    };
    let Some(asset) = table[slot].as_mut() else {
        return -1;
    };
    let len = len.min(buf.len() as i32);
    if len <= 0 {
        return 0;
    }
    let mut tmp = vec![0u8; len as usize];
    match &mut asset.data {
        AssetData::File(file) => match file.read(&mut tmp) {
            Ok(n) => {
                for (i, byte) in tmp.iter().take(n).enumerate() {
                    buf[i] = i64::from(*byte);
                }
                n as i32
            }
            Err(_) => -1,
        },
        AssetData::Memory { data, pos } => {
            let n = data.len().saturating_sub(*pos).min(len as usize);
            buf[..n].copy_from_slice(
                &data[*pos..*pos + n].iter().map(|b| i64::from(*b)).collect::<Vec<_>>(),
            );
            *pos += n;
            n as i32
        }
    }
}

/// `gfx_asset_read_packed`: like [`asset_read`] but writes raw bytes.
pub fn asset_read_packed(slot: i32, buf: &mut [u8], len: i32) -> i32 {
    let mut table = assets();
    let Some(slot) = usize::try_from(slot).ok().filter(|&s| s > 0 && s < 256) else {
        return -1;
    };
    let Some(asset) = table[slot].as_mut() else {
        return -1;
    };
    let len = len.min(buf.len() as i32);
    if len <= 0 {
        return 0;
    }
    match &mut asset.data {
        AssetData::File(file) => match file.read(&mut buf[..len as usize]) {
            Ok(n) => n as i32,
            Err(_) => -1,
        },
        AssetData::Memory { data, pos } => {
            let n = data.len().saturating_sub(*pos).min(len as usize);
            buf[..n].copy_from_slice(&data[*pos..*pos + n]);
            *pos += n;
            n as i32
        }
    }
}

/// `gfx_asset_close`.
pub fn asset_close(slot: i32) {
    let Ok(slot) = usize::try_from(slot) else {
        return;
    };
    if !(1..256).contains(&slot) {
        return;
    }
    assets()[slot] = None;
}

/// `gfx_asset_size`: file length, or `-1`.
pub fn asset_size(path: &[u8]) -> i64 {
    let Ok(text) = std::str::from_utf8(path) else {
        return -1;
    };
    if let Some(bytes) = memory_asset(text) {
        return bytes.len() as i64;
    }
    match std::fs::metadata(text) {
        Ok(meta) => meta.len() as i64,
        Err(_) => -1,
    }
}

// ── sockets ───────────────────────────────────────────────────────────

fn sockets() -> MutexGuard<'static, Vec<Option<TcpStream>>> {
    static SOCKETS: OnceLock<Mutex<Vec<Option<TcpStream>>>> = OnceLock::new();
    SOCKETS
        .get_or_init(|| Mutex::new((0..256).map(|_| None).collect()))
        .lock()
        .unwrap()
}

/// `gfx_socket_open`: numeric IPv4 connect, returns fd-like slot or `-1`.
pub fn socket_open(host: &[u8], port: i32) -> i32 {
    let Ok(text) = std::str::from_utf8(host) else {
        return -1;
    };
    let Ok(addr) = text.parse::<Ipv4Addr>() else {
        return -1;
    };
    let Ok(port) = u16::try_from(port) else {
        return -1;
    };
    let stream = match TcpStream::connect((addr, port)) {
        Ok(stream) => stream,
        Err(_) => return -1,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut table = sockets();
    for (i, slot) in table.iter_mut().enumerate().skip(1) {
        if slot.is_none() {
            *slot = Some(stream);
            return i as i32;
        }
    }
    -1
}

/// `gfx_socket_read`: reads up to `len` bytes, one byte per `buf` slot.
pub fn socket_read(fd: i32, buf: &mut [i64], len: i32) -> i32 {
    let min = len.min(buf.len() as i32);
    if min <= 0 {
        return 0;
    }
    let mut table = sockets();
    let Some(slot) = usize::try_from(fd).ok().filter(|&s| s > 0 && s < 256) else {
        return -1;
    };
    let Some(stream) = table[slot].as_mut() else {
        return -1;
    };
    let mut tmp = vec![0u8; min as usize];
    match stream.read(&mut tmp) {
        Ok(n) => {
            for (i, byte) in tmp.iter().take(n).enumerate() {
                buf[i] = i64::from(*byte);
            }
            n as i32
        }
        Err(_) => -1,
    }
}

/// `gfx_socket_write`: writes the low byte of each slot.
pub fn socket_write(fd: i32, buf: &[i64], len: i32) -> i32 {
    let min = len.min(buf.len() as i32);
    if min <= 0 {
        return 0;
    }
    let mut table = sockets();
    let Some(slot) = usize::try_from(fd).ok().filter(|&s| s > 0 && s < 256) else {
        return -1;
    };
    let Some(stream) = table[slot].as_mut() else {
        return -1;
    };
    let bytes: Vec<u8> = buf[..min as usize]
        .iter()
        .map(|v| (v & 0xff) as u8)
        .collect();
    match stream.write(&bytes) {
        Ok(n) => n as i32,
        Err(_) => -1,
    }
}

/// `gfx_socket_close`.
pub fn socket_close(fd: i32) {
    let Ok(slot) = usize::try_from(fd) else {
        return;
    };
    if !(1..256).contains(&slot) {
        return;
    }
    sockets()[slot] = None;
}

// ── capability probe (dlopen, like the C backends) ────────────────────

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
}

fn open_lib(name: &str) -> bool {
    let Ok(cname) = CString::new(name) else {
        return false;
    };
    // SAFETY: `cname` is a valid NUL-terminated string; the handle is leaked
    // on purpose, matching the C backends which keep libraries loaded.
    !unsafe { dlopen(cname.as_ptr(), RTLD_NOW | RTLD_LOCAL) }.is_null()
}

fn probe(cell: &'static OnceLock<bool>, candidates: &[&str]) -> bool {
    *cell.get_or_init(|| candidates.iter().any(|name| open_lib(name)))
}

/// `gfx_gl_available`: both EGL and GLESv2 must load.
#[must_use]
pub fn gl_available() -> bool {
    static EGL: OnceLock<bool> = OnceLock::new();
    static GLES: OnceLock<bool> = OnceLock::new();
    let egl = probe(&EGL, &["libEGL.so", "libEGL.so.1"]);
    let gles = probe(&GLES, &["libGLESv2.so", "libGLESv2.so.2"]);
    egl && gles
}

/// `gfx_vk_available`.
#[must_use]
pub fn vk_available() -> bool {
    static CELL: OnceLock<bool> = OnceLock::new();
    probe(&CELL, &["libvulkan.so.1", "libvulkan.so"])
}

/// `gfx_audio_opensl_available`.
#[must_use]
pub fn audio_opensl_available() -> bool {
    static CELL: OnceLock<bool> = OnceLock::new();
    probe(&CELL, &["libOpenSLES.so"])
}

/// `gfx_audio_openal_available`.
#[must_use]
pub fn audio_openal_available() -> bool {
    static CELL: OnceLock<bool> = OnceLock::new();
    probe(
        &CELL,
        &[
            "libopenal.so.1",
            "libopenal.so",
            "libOpenAL.so.1",
        ],
    )
}

/// `gfx_audio_available`.
#[must_use]
pub fn audio_available() -> bool {
    audio_opensl_available() || audio_openal_available()
}

/// `Net.caps()` bitmask.
#[must_use]
pub fn caps() -> i64 {
    let mut bits = CAP_ASSET | CAP_INPUT | CAP_TIME | CAP_SOCKET;
    if audio_available() {
        bits |= CAP_AUDIO;
    }
    if vk_available() {
        bits |= CAP_VK;
    }
    if gl_available() {
        bits |= CAP_GL;
    }
    bits
}
