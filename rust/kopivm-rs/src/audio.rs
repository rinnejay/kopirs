//! Native audio backend: OpenAL (desktop) plus the software voice table.
//!
//! Mirrors `vm/gfx_audio.inc`. The C build only enables the OpenSL ES path
//! when `<SLES/OpenSLES.h>` exists (Android); on desktop `Net.audioInit(1)`
//! returns `-1`, so this port reports the same.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::dl::{Lib, func};

const MAX_BUF: usize = 256;
const MAX_VOICE: usize = 128;

const AL_FORMAT_MONO16: i32 = 0x1101;
const AL_FORMAT_STEREO16: i32 = 0x1103;
const AL_LOOPING: i32 = 0x1007;
const AL_GAIN: i32 = 0x100A;
const AL_PITCH: i32 = 0x1003;
const AL_POSITION: i32 = 0x1004;
const AL_ORIENTATION: i32 = 0x100F;

type AlcOpenDevice = unsafe extern "C" fn(*const u8) -> *mut c_void;
type AlcCloseDevice = unsafe extern "C" fn(*mut c_void);
type AlcCreateContext = unsafe extern "C" fn(*mut c_void, *const i32) -> *mut c_void;
type AlcMakeContextCurrent = unsafe extern "C" fn(*mut c_void) -> i32;
type AlcDestroyContext = unsafe extern "C" fn(*mut c_void);
type AlGenBuffers = unsafe extern "C" fn(i32, *mut u32);
type AlDeleteBuffers = unsafe extern "C" fn(i32, *const u32);
type AlBufferData = unsafe extern "C" fn(u32, i32, *const c_void, i32, i32);
type AlGenSources = unsafe extern "C" fn(i32, *mut u32);
type AlDeleteSources = unsafe extern "C" fn(i32, *const u32);
type AlSourcei = unsafe extern "C" fn(u32, i32, i32);
type AlSourcef = unsafe extern "C" fn(u32, i32, f32);
type AlSource3f = unsafe extern "C" fn(u32, i32, f32, f32, f32);
type AlSourcePlay = unsafe extern "C" fn(u32);
type AlSourceStop = unsafe extern "C" fn(u32);
type AlListener3f = unsafe extern "C" fn(i32, f32, f32, f32);
type AlListenerfv = unsafe extern "C" fn(i32, *const f32);

struct Al {
    open_device: AlcOpenDevice,
    close_device: AlcCloseDevice,
    create_context: AlcCreateContext,
    make_current: AlcMakeContextCurrent,
    destroy_context: AlcDestroyContext,
    gen_buffers: AlGenBuffers,
    delete_buffers: AlDeleteBuffers,
    buffer_data: AlBufferData,
    gen_sources: AlGenSources,
    delete_sources: AlDeleteSources,
    sourcei: AlSourcei,
    sourcef: AlSourcef,
    source3f: AlSource3f,
    source_play: AlSourcePlay,
    source_stop: AlSourceStop,
    listener3f: AlListener3f,
    listenerfv: Option<AlListenerfv>,
}

// SAFETY: the table only holds C function pointers, which are thread-safe to
// call (OpenAL is used from the VM thread only, as in the C backend).
unsafe impl Send for Al {}
// SAFETY: see above.
unsafe impl Sync for Al {}

impl Al {
    fn load() -> Option<Self> {
        let lib = Lib::open(&["libopenal.so.1", "libopenal.so", "libOpenAL.so.1"])?;
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                // SAFETY: symbol name and signature come from the OpenAL API.
                unsafe { func::<$ty>(lib.sym($name)?) }
            }};
        }
        Some(Self {
            open_device: sym!("alcOpenDevice", AlcOpenDevice),
            close_device: sym!("alcCloseDevice", AlcCloseDevice),
            create_context: sym!("alcCreateContext", AlcCreateContext),
            make_current: sym!("alcMakeContextCurrent", AlcMakeContextCurrent),
            destroy_context: sym!("alcDestroyContext", AlcDestroyContext),
            gen_buffers: sym!("alGenBuffers", AlGenBuffers),
            delete_buffers: sym!("alDeleteBuffers", AlDeleteBuffers),
            buffer_data: sym!("alBufferData", AlBufferData),
            gen_sources: sym!("alGenSources", AlGenSources),
            delete_sources: sym!("alDeleteSources", AlDeleteSources),
            sourcei: sym!("alSourcei", AlSourcei),
            sourcef: sym!("alSourcef", AlSourcef),
            source3f: sym!("alSource3f", AlSource3f),
            source_play: sym!("alSourcePlay", AlSourcePlay),
            source_stop: sym!("alSourceStop", AlSourceStop),
            listener3f: sym!("alListener3f", AlListener3f),
            // SAFETY: optional symbol; signature from the OpenAL API.
            listenerfv: lib
                .sym("alListenerfv")
                .map(|p| unsafe { func::<AlListenerfv>(p) }),
        })
    }
}

struct Sound {
    pcm: Vec<u8>,
    channels: i32,
    rate: i32,
}

struct Voice {
    buffer: i32,
    al_source: u32,
    al_buffer: u32,
}

struct State {
    backend: i32,
    ready: bool,
    master: f32,
    /// Listener position and forward vector, kept for the software mixer.
    listener: [f32; 6],
    bufs: Vec<Option<Sound>>,
    voices: Vec<Option<Voice>>,
    al: Option<Al>,
    al_device: *mut c_void,
    al_ctx: *mut c_void,
}

// SAFETY: all OpenAL state is only touched through `state()`, which serialises
// access behind one mutex, exactly like the single-threaded C backend.
unsafe impl Send for State {}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            Mutex::new(State {
                backend: 0,
                ready: false,
                master: 1.0,
                listener: [0.0, 0.0, 0.0, 0.0, 0.0, -1.0],
                bufs: (0..MAX_BUF).map(|_| None).collect(),
                voices: (0..MAX_VOICE).map(|_| None).collect(),
                al: None,
                al_device: std::ptr::null_mut(),
                al_ctx: std::ptr::null_mut(),
            })
        })
        .lock()
        .unwrap()
}

fn al_init(st: &mut State) -> i32 {
    let Some(al) = Al::load() else {
        return -1;
    };
    // SAFETY: every call goes through a resolved OpenAL entry point.
    unsafe {
        let device = (al.open_device)(std::ptr::null());
        if device.is_null() {
            return -1;
        }
        let ctx = (al.create_context)(device, std::ptr::null());
        if ctx.is_null() {
            (al.close_device)(device);
            return -1;
        }
        if (al.make_current)(ctx) == 0 {
            (al.destroy_context)(ctx);
            (al.close_device)(device);
            return -1;
        }
        st.al_device = device;
        st.al_ctx = ctx;
    }
    st.al = Some(al);
    0
}

fn al_shutdown(st: &mut State) {
    let Some(al) = st.al.take() else {
        return;
    };
    for i in 1..MAX_VOICE {
        al_stop_voice(st, &al, i);
    }
    // SAFETY: the pointers came from this OpenAL instance.
    unsafe {
        if !st.al_ctx.is_null() {
            (al.make_current)(std::ptr::null_mut());
            (al.destroy_context)(st.al_ctx);
            st.al_ctx = std::ptr::null_mut();
        }
        if !st.al_device.is_null() {
            (al.close_device)(st.al_device);
            st.al_device = std::ptr::null_mut();
        }
    }
}

fn al_stop_voice(st: &mut State, al: &Al, id: usize) {
    let Some(voice) = st.voices[id].take() else {
        return;
    };
    // SAFETY: the source/buffer ids belong to this OpenAL context.
    unsafe {
        (al.source_stop)(voice.al_source);
        (al.delete_sources)(1, &voice.al_source);
        if voice.al_buffer != 0 {
            (al.delete_buffers)(1, &voice.al_buffer);
        }
    }
}

/// `gfx_audio_init`.
pub fn init(backend: i32) -> i32 {
    let mut st = state();
    if st.ready {
        if st.backend == backend {
            return 0;
        }
        shutdown_locked(&mut st);
    }
    st.backend = backend;
    st.master = 1.0;
    st.listener = [0.0, 0.0, 0.0, 0.0, 0.0, -1.0];
    match backend {
        1 => {
            // OpenSL ES is Android-only; the desktop C build returns -1.
            st.backend = 0;
            return -1;
        }
        2 => {
            if al_init(&mut st) != 0 {
                st.backend = 0;
                return -1;
            }
        }
        0 => {
            st.ready = true;
            return 0;
        }
        _ => {
            st.backend = 0;
            return -1;
        }
    }
    st.ready = true;
    0
}

fn shutdown_locked(st: &mut State) {
    if !st.ready {
        return;
    }
    if st.backend == 2 {
        al_shutdown(st);
    }
    st.ready = false;
    st.backend = 0;
}

/// `gfx_audio_shutdown`.
pub fn shutdown() {
    shutdown_locked(&mut state());
}

/// `gfx_audio_create_buffer`: copies `pcm` bytes into a new slot.
pub fn create_buffer(channels: i32, rate: i32, pcm: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready {
        return -1;
    }
    let Some(slot) = (1..MAX_BUF).find(|&i| st.bufs[i].is_none()) else {
        return -1;
    };
    let n = pcm.len().max(1);
    let mut bytes = vec![0u8; n];
    for (i, value) in pcm.iter().take(n).enumerate() {
        bytes[i] = (value & 0xff) as u8;
    }
    st.bufs[slot] = Some(Sound {
        pcm: bytes,
        channels,
        rate,
    });
    slot as i32
}

/// `gfx_audio_play`.
pub fn play(buffer: i32, volume: f32, pitch: f32, r#loop: bool) -> i32 {
    let mut st = state();
    if !st.ready {
        return -1;
    }
    if st.backend == 2 {
        let Some(al) = st.al.take() else {
            return -1;
        };
        let r = al_play(&mut st, &al, buffer, volume, pitch, r#loop);
        st.al = Some(al);
        return r;
    }
    if st.backend == 1 {
        return -1;
    }
    // Software backend: keep a pseudo voice id so programs keep working.
    let Some(slot) = (1..MAX_VOICE).find(|&i| st.voices[i].is_none()) else {
        return -1;
    };
    st.voices[slot] = Some(Voice {
        buffer,
        al_source: 0,
        al_buffer: 0,
    });
    let _ = (volume, pitch, r#loop);
    slot as i32
}

fn al_play(st: &mut State, al: &Al, buffer: i32, volume: f32, pitch: f32, r#loop: bool) -> i32 {
    match buffer {
        1..=255 => {}
        _ => return -1,
    }
    let Some(sound) = st.bufs[buffer as usize].as_ref() else {
        return -1;
    };
    let Some(slot) = (1..MAX_VOICE).find(|&i| st.voices[i].is_none()) else {
        return -1;
    };
    let mut buf_id = 0u32;
    let mut src_id = 0u32;
    // SAFETY: OpenAL calls with local storage and this context's ids.
    unsafe {
        (al.gen_buffers)(1, &mut buf_id);
        if buf_id == 0 {
            return -1;
        }
        let fmt = if sound.channels == 1 {
            AL_FORMAT_MONO16
        } else {
            AL_FORMAT_STEREO16
        };
        (al.buffer_data)(
            buf_id,
            fmt,
            sound.pcm.as_ptr().cast::<c_void>(),
            sound.pcm.len() as i32,
            sound.rate,
        );
        (al.gen_sources)(1, &mut src_id);
        if src_id == 0 {
            (al.delete_buffers)(1, &buf_id);
            return -1;
        }
        (al.sourcei)(src_id, 0x1009, buf_id as i32);
        (al.sourcef)(src_id, AL_GAIN, volume);
        (al.sourcef)(src_id, AL_PITCH, pitch);
        (al.sourcei)(src_id, AL_LOOPING, i32::from(r#loop));
        (al.source3f)(src_id, AL_POSITION, 0.0, 0.0, 0.0);
        (al.source_play)(src_id);
    }
    st.voices[slot] = Some(Voice {
        buffer,
        al_source: src_id,
        al_buffer: buf_id,
    });
    slot as i32
}

/// `gfx_audio_stop`.
pub fn stop(id: i32) {
    let mut st = state();
    if !st.ready || !(1..MAX_VOICE as i32).contains(&id) {
        return;
    }
    let id = id as usize;
    match st.backend {
        2 => {
            let Some(al) = st.al.take() else {
                return;
            };
            al_stop_voice(&mut st, &al, id);
            st.al = Some(al);
        }
        1 => {}
        _ => {
            st.voices[id] = None;
        }
    }
}

/// `gfx_audio_set_listener`.
pub fn set_listener(x: f32, y: f32, z: f32, fx: f32, fy: f32, fz: f32) {
    let mut st = state();
    st.listener = [x, y, z, fx, fy, fz];
    if !st.ready || st.backend != 2 {
        return;
    }
    if let Some(al) = st.al.as_ref() {
        // SAFETY: OpenAL listener calls, same order as the C backend.
        unsafe {
            (al.listener3f)(AL_POSITION, x, y, z);
            let ori = [fx, fy, fz, 0.0, 1.0, 0.0];
            match al.listenerfv {
                Some(listenerfv) => listenerfv(AL_ORIENTATION, ori.as_ptr()),
                None => (al.listener3f)(AL_ORIENTATION, fx, fy, fz),
            }
        }
    }
}

/// `gfx_audio_set_source_pos`.
pub fn set_source_pos(id: i32, x: f32, y: f32, z: f32) {
    let mut st = state();
    if !st.ready || !(1..MAX_VOICE as i32).contains(&id) {
        return;
    }
    let idx = id as usize;
    let Some(voice) = st.voices[idx].as_mut() else {
        return;
    };
    let source = voice.al_source;
    if st.backend == 2 && source != 0 {
        if let Some(al) = st.al.as_ref() {
            // SAFETY: OpenAL call on this context's source id.
            unsafe {
                (al.source3f)(source, AL_POSITION, x, y, z);
            }
        }
    }
}
