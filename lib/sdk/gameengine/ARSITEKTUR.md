# Arsitektur Kopi Game Engine

## 1. Prinsip Desain

| Prinsip | Implementasi |
|---------|--------------|
| **Pure Kopi** | Seluruh engine logic (physics, UI, animation, scene) ditulis di `lib/game/**/*.kop`. Tidak ada C++/Java di layer engine. |
| **Bytecode Portable** | `kopicc -t vm` menghasilkan `.kbc` yang sama, jalan di Desktop VM & Android VM tanpa recompile. |
| **JNI Minimal** | Java hanya untuk lifecycle, callback stdout/error, injeksi input, dan `AAssetManager`. GPU/audio/time/socket tidak lewat Java. |
| **Native Langsung** | `dlopen` `libEGL`/`libGLESv2`/`libvulkan`/`libOpenSLES`/`libopenal` dari VM. Backend sama dipakai desktop & Android. |
| **Deterministik** | Fixed-point option di physics, seeded RNG, replay system → cross-platform identik. |
| **Modular** | Subsystem enable/disable via `EngineConfig` (mis. `physics3DEnabled=false` → tidak ada overhead). |
| **Data-Oriented** | ECS archetype storage, cache-friendly iteration, parallel scheduler. |

## 2. Layer Diagram

```
┌─────────────────────────────────────────────────────────────────────┐
│                        GAME CODE (MyGame.kop)                       │
│  import Engine; import Physics2D; import UI; import Audio; ...      │
└──────────────────────────────┬──────────────────────────────────────┘
                               │
┌──────────────────────────────▼──────────────────────────────────────┐
│                    GAME ENGINE (lib/game/*.kop)                     │
│  ┌─────────┬──────────┬─────────┬─────────┬─────────┬───────────┐  │
│  │  Core   │   ECS    │ Physics │ Render  │    UI   │ Animation │  │
│  │  Time   │  World   │   2D    │  2D/3D  │ Flexbox │   State   │  │
│  │  Config │  Query   │  Solver │  Batch  │ Widgets │   Machine │  │
│  └────┬────┴────┬─────┴────┬────┴────┬────┴────┬────┴─────┬─────┘  │
│       │         │          │         │         │          │        │
│  ┌────▼────┬────▼─────┬────▼────┬────▼────┬────▼────┬─────▼─────┐  │
│  │  Math   │  Input   │  Audio  │  Scene  │   Net   │ Particles │  │
│  │ Vec/Mat │  Touch   │  Mixer  │  Asset  │  UDP    │   GPU     │  │
│  │ Quat/TM │  Gamepad │  OpenSL │  Prefab │  WS     │   CPU     │  │
│  └────┬────┴────┬─────┴────┬────┴────┬────┴────┬────┴─────┬─────┘  │
└───────┼─────────┼──────────┼─────────┼─────────┼──────────┼────────┘
        │         │          │         │         │          │
┌───────▼─────────▼──────────▼─────────▼─────────▼──────────▼────────┐
│                    RUNTIME ABSTRACTION (lib/*)                     │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────────────────┐  │
│  │   Net.*      │  │   File.*     │  │   System.* (Time, Chan)  │  │
│  │  (builtins)  │  │  (POSIX)     │  │   (POSIX)                │  │
│  └──────┬───────┘  └──────┬───────┘  └────────────┬─────────────┘  │
└─────────┼─────────────────┼───────────────────────┼────────────────┘
          │                 │                       │
┌─────────▼─────────────────▼───────────────────────▼────────────────┐
│                    KOPI VM (bytecode interpreter)                  │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │  vm_core.inc  +  vm_ops_base.inc  +  vm_ops_num.inc         │  │
│  └──────────────────────────────────────────────────────────────┘  │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │ vm_ops_net_common.inc → vm_ops_gfx.inc (bi 80-141)          │  │
│  └──────────────────────────────┬───────────────────────────────┘  │
│  ┌──────────────────────────────▼───────────────────────────────┐  │
│  │ gfx.inc  gfx_gl.inc  gfx_vk.inc  gfx_audio.inc              │  │
│  │ dlopen: libEGL / libGLESv2 / libvulkan / libOpenSLES /      │  │
│  │         libopenal                                            │  │
│  └──────────────────────────────┬───────────────────────────────┘  │
└─────────────────────────────────┼──────────────────────────────────┘
                                  │
        ┌─────────────────────────┴─────────────────────────┐
        │                                                   │
┌───────▼────────────────────┐                  ┌───────────▼────────────┐
│     DESKTOP (Termux)       │                  │     ANDROID (APK)      │
│  kopivm (C binary)         │                  │  libkopivm.so          │
│  POSIX syscall + dlopen    │                  │  dlopen driver sistem  │
│  libEGL/libGLESv2/libvulkan│                  │  (Mali/Adreno GPU,     │
│  libOpenSLES/libopenal     │                  │   OpenSL ES/OpenAL)    │
└────────────────────────────┘                  │                        │
                                                │  AndroidKopiVM.java    │
                                                │  hanya lifecycle +     │
                                                │  AssetManager + input  │
                                                └────────────────────────┘
```

## 3. Data Flow: Game Loop

```
Android App (Java)
    │
    ├─ onCreate() → AndroidKopiVM.init(assetManager, callbacks)
    │                  └─ JNI tipis: serahkan AAssetManager + callback stdout
    │
    ├─ onResume() → vm.load(bytecode) → vm.run()
    │                  │
    │                  ▼
    │            ┌─────────────────────────────────────────────┐
    │            │  Kopi VM Interpreter (vm_core.inc)          │
    │            │                                             │
    │            │  Engine.run()  [Kopi bytecode]              │
    │            │    └─ while(running):                       │
    │            │         1. InputManager.pollEvents()        │
    │            │            └─ Net.pollEvent() [antrean native]│
    │            │         2. Time.tick(frameTime)             │
    │            │            └─ Net.mono() [clock_gettime]    │
    │            │         3. accumulator += frameTime         │
    │            │         4. while acc >= fixedDt:            │
    │            │              scenes.fixedUpdate(fixedDt)    │
    │            │              physics2D.step(fixedDt)        │
    │            │              animation.update(fixedDt)      │
    │            │         5. alpha = acc / fixedDt            │
    │            │         6. renderer.beginFrame()            │
    │            │         7. scenes.render(renderer, alpha)   │
    │            │            └─ RenderBackend.drawIndexed()   │
    │            │               └─ Net.vkDrawIndexed()        │
    │            │                  [gfx_vk.inc → libvulkan]   │
    │            │         8. ui.render()                      │
    │            │         9. renderer.present()               │
    │            │            └─ Net.vkPresent() [libvulkan]   │
    │            │        10. audio.update()                   │
    │            │            └─ Net.audio*() [OpenSL/OpenAL]  │
    │            └─────────────────────────────────────────────┘
    │
    ├─ onPause() → vm.pause()  (simpan state, hentikan loop)
    └─ onDestroy() → vm.shutdown()
```

## 4. Builtin Index Allocation (Net.*)

> Indeks builtin sudah fixed di compiler (`src/parse_type.inc`). Android VM menambah index baru **setelah** index desktop terakhir.

| Range | Owner | Contoh |
|-------|-------|--------|
| 0–79 | Desktop Net.* (existing) | `time`, `mono`, `sleep`, `openr`, `recvb`, `sendb`, `channew`, ... |
| 80–89 | **Vulkan** | `vkInit`, `vkCreatePipeline`, `vkDrawIndexed`, `vkCreateBuffer`, `vkUpdateBuffer`, `vkCreateTexture`, `vkSetViewport`, `vkPresent`, `vkCreateIndexBuffer`, `vkClear` |
| 90–96 | **Audio** | `audioCreateBuffer`, `audioPlay`, `audioStop`, `audioSetListener`, `audioSetSourcePos`, `audioInit`, `audioShutdown` |
| 100–102 | **Input** | `injectTouch`, `injectKey`, `injectGamepad` |
| 110–113 | **Asset** | `assetOpen`, `assetRead`, `assetClose`, `assetSize` |
| 120–124 | **Socket + caps** | `socketOpen/Read/Write/Close`, `caps` |
| 125–137 | **OpenGL ES** | `glInit`, `glClear`, `glCreateProgram`, `glCreateBuffer`, `glCreateIndexBuffer`, `glCreateTexture`, `glDrawIndexed`, `glPresent`, `glReadPixels`, `glSetViewport`, `glUpdateBuffer`, `glBindTexture`, `glCheckShader` |
| 138–141 | **Readback/shutdown** | `vkReadPixels`, `vkSetProjection`, `vkShutdown`, `glShutdown` |

**Aturan**: Indeks baru **harus** di-document di `docs/05-developer.md` dan di-test parity desktop vs Android.

## 5. Memory Management

### VM Heap
- Default: 8 MB (configurable via `EngineConfig.vmHeapSize`)
- Growth: dynamic via `realloc` (C-level)
- GC: reference counting + cycle collector (existing Kopi semantics)

### Native Buffers (GPU)
- Vertex/Index buffers: dialokasi di Vulkan device memory
- Kopi side hanya menyimpan **handle int** (`bufferId`)
- Lifetime: explicit `destroyBuffer(id)` atau auto-release saat `Engine.shutdown()`

### Asset Memory
- Textures: GPU memory (Vulkan) + staging buffer (RAM) saat upload
- Audio: PCM buffer di RAM (streaming untuk music)
- Meshes: vertex/index data di GPU, CPU copy untuk physics

## 6. Threading Model

```
┌─────────────────────────────────────────────────────┐
│                 Main Thread (UI)                    │
│  Android UI thread → JNI → VM interpreter           │
│  (game loop jalan di sini)                          │
└──────────────────────┬──────────────────────────────┘
                       │
        ┌──────────────┼──────────────┐
        │              │              │
┌───────▼───────┐ ┌────▼──────┐ ┌─────▼──────┐
│ Physics Thread│ │ Audio Th. │ │ IO Thread  │
│ (fixed step)  │ │ (mixer)   │ │ (asset     │
│               │ │           │ │  loading)  │
└───────────────┘ └───────────┘ └────────────┘
```

- **Main thread**: game loop, render, input polling
- **Physics thread** (opsional): fixed step via `Chan` + `System` worker
- **Audio thread**: mixer + buffer queue (OpenSL ES native)
- **IO thread**: async asset loading via `Chan.sendFn`

> **Catatan**: Physics default jalan di main thread (determinismik lebih mudah). Thread optional untuk optimization.

## 7. Determinism Strategy

| Sumber Non-Determinisme | Solusi |
|-------------------------|--------|
| Floating point assoc. | Fixed-point option (`i32` 16.16) di physics |
| HashMap iteration order | Sorted iteration di ECS query |
| Thread scheduling | Single-threaded default; parallel hanya untuk read-only |
| Time source | `Net.mono()` (monotonic, bukan wall clock) |
| RNG | Xoshiro256** seeded, di-reset per frame |
| Broad phase tie-breaking | Seeded comparison, stable sort |

**Verifikasi**: `test/determinism_test.kop` — run 1000 steps di desktop & Android, bandingkan position array byte-for-byte.

## 8. Error Handling

| Layer | Mekanisme |
|-------|-----------|
| Kopi code | `try/catch/throw` (existing), return code (-1) |
| VM runtime | `dievm()` → kode error + pesan ke callback Java |
| Native GPU/audio | return `-1`; program memakai `Caps.has*()` untuk fallback |
| Vulkan | `VK_SUCCESS` dicek; resource yang gagal tidak dipakai |
| Physics | NaN detection → reset body + warning |

## 9. Build Pipeline

```
Developer Machine:
  game/MyGame.kop
       │
       ▼ kopicc -t vm -I lib
  MyGame.kbc  (bytecode, portable)
       │
       ├──► Desktop: kopivm MyGame.kbc
       │
       └──► Android: adb push → assets/
                      Gradle build → APK
                      → libkopivm.so + MyGame.kbc + assets/
                            │
                            ▼
                      AndroidKopiVM.load(kbc)
                      AndroidKopiVM.run()
```

## 10. ABI / API Contract

### Kopi → VM native (via Net.* builtins)
```c
// Signature: Net.<name>(args...) → return
// Semua argumen int/long/float/String/int[]/long[]/float[]
// Return: int/long/float/String/int[]/long[]

Net.vkInit(surface: long, w: int, h: int) -> int      // instance handle
Net.vkCreatePipeline(vert: String, frag: String, layout: int) -> int
Net.vkDrawIndexed(pipeline: int, vb: int, ib: int, count: int,
                  instances: int, firstIndex: int, vertexOffset: int,
                  firstInstance: int)
Net.vkCreateBuffer(kind: int, floats: int, data: float[]) -> int
Net.audioInit(backend: int) -> int                    // 0/1/2
Net.audioPlay(bufferId: int, volume: float, pitch: float, loop: boolean) -> int
Net.glInit(surface: long, w: int, h: int) -> int
Net.glDrawIndexed(program: int, vb: int, ib: int, count: int, instances: int)
```

### Input native
```c
// kopivm_android.c → vm/gfx.inc (tanpa method Java)
kopi_input_push_touch(action, pointerId, x, y, timestamp);
kopi_input_push_key(keyCode, action, metaState);
kopi_input_push_gamepad(deviceId, button, value);
```

## 11. Security & Sandboxing

- **File access**: terbatas ke `assets/` (read) + app-private directory (read/write)
- **Network**: syscall POSIX langsung dari VM (`Net.socket*`)
- **dlopen**: hanya library sistem (`libEGL`, `libGLESv2`, `libvulkan`, `libOpenSLES`, `libopenal`, `libandroid`); path absolut tidak diterima dari bytecode
- **Bytecode verifier**: existing di kopicc (array bounds, type check)

## 12. Performance Budget (per frame, 60 FPS target)

| Subsystem | Budget (ms) | Catatan |
|-----------|-------------|---------|
| Input polling | < 0.5 | antrean native, tanpa crossing Java |
| Fixed update (physics) | < 4.0 | 1000 bodies, 60 Hz |
| Animation update | < 1.0 | 50 bones, 10 characters |
| UI layout | < 2.0 | 500 widgets flexbox |
| Render prep (culling, sorting) | < 1.5 | CPU side |
| GPU draw (Vulkan/GLES) | < 5.0 | 10k sprites, 1 draw call |
| Audio mix | < 1.0 | 32 voices |
| **Total** | **< 15ms** | Margin 1.6ms untuk overhead |

## 13. Testing Pyramid

```
        ┌─────────────────┐
        │   E2E Game      │  5 scenarios (platformer, RPG, puzzle, UI stress, physics stress)
        │   (manual)      │
        ├─────────────────┤
        │ Integration     │  30 tests (subsystem combos)
        ├─────────────────┤
        │ Unit Tests      │  200+ tests (math, physics, UI layout, animation)
        ├─────────────────┤
        │ Property-Based  │  50 properties (determinism, roundtrip, invariants)
        └─────────────────┘
```

**CI Pipeline**:
1. `test.sh` desktop (existing suite + game engine tests)
2. Fuzz differential (desktop VM vs Android VM via emulator)
3. Benchmark regression (physics 1k bodies, render 10k sprites)
4. APK build + smoke test (Firebase Test Lab)

## 14. Backward Compatibility

- **Bytecode**: `.kbc` dari compiler v1.52+ jalan di Android VM (opcode set sama)
- **API**: `Net.*` index desktop tetap; Android tambah index baru (tidak overwrite)
- **Library**: `lib/game/**/*.kop` boleh di-import ke project desktop tanpa Android (NullBackend fallback)

## 15. Roadmap Keputusan

| Kapan | Keputusan | Alasan |
|-------|-----------|--------|
| Fase 0 | Android VM interpreter only (no JIT) | Keamanan + ukuran `.so`; JIT bisa later |
| Fase 5 | Vulkan utama, GLES fallback | Device fragmentation Android |
| Fase 7 | Physics 2D fixed-point option | Determinisme cross-platform |
| Fase 12 | Physics 3D pakai GJK/EPA | Standard, robust, well-documented |
| Fase 13 | Deferred rendering | Mobile GPU tile-based friendly |
| Fase 14 | UDP + snapshot interpolation | Standard untuk real-time multiplayer |

## 16. Referensi Implementasi

| Sistem | Referensi | Alasan |
|--------|-----------|--------|
| ECS | Flecs, EnTT | Archetype model, query cache |
| Physics 2D | Box2D v3 | Stable solver, joints lengkap |
| Physics 3D | Bullet, PhysX | GJK/EPA, CCD |
| UI | Flutter, Compose | Flexbox, declarative-ish |
| Animation | Unity Animator | State machine, blend tree |
| Render | bgfx, Filament | Backend abstraction, PBR |
| Math | glm, JOML | API design, semantics |

---

**Dokumen ini living document** — update setiap fase selesai. PR wajib update diagram jika arsitektur berubah.