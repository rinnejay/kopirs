# Kopi Game Engine

**Game Engine sepenuhnya ditulis dalam bahasa Kopi** — logic, UI, physics, rendering, animation, networking, audio, semuanya murni Kopi. Hanya butuh VM Kopi (desktop/Android) untuk jalan.

## Filosofi

- **Single Language**: Seluruh engine logic di Kopi, tidak ada C++/Java/Rust di layer engine.
- **Deterministic Cross-Platform**: Bytecode `.kbc` yang sama jalan di Desktop VM (Termux/Linux) dan Android VM → hasil identik.
- **Hot Reloadable**: Ganti bytecode tanpa rebuild native (development iterasi cepat).
- **Native langsung**: GPU (Vulkan/GLES) dan audio (OpenSL/OpenAL) disambung ke VM lewat `dlopen`; JNI hanya lifecycle + `AAssetManager`.
- **Modular**: Enable/disable subsystem via config (no 3D = smaller binary).

## Struktur Direktori

```
lib/game/
├── core/           # Engine core, game loop, config, module system
├── math/           # Vec2/3/4, Mat3/4, Quat, Transform, Random, Easing
├── ecs/            # Entity Component System (archetype-based)
├── physics/
│   ├── 2d/         # RigidBody2D, Colliders, GJK/SAT, Solver, Joints
│   └── 3d/         # RigidBody3D, Colliders, GJK/EPA, Solver, Joints
├── render/
│   ├── common/     # Color, Texture, Shader, Material, Mesh, Camera
│   ├── 2d/         # SpriteBatch, TileMap, Text, Particle2D, Canvas2D
│   ├── 3d/         # Model, PBR, Lights, Shadows, Skybox, FrustumCulling
│   └── backend/    # RenderBackend interface + Vulkan/GLES/Null impl
├── ui/             # Flexbox/Grid layout, Widgets, Theme, Focus, Navigation
├── input/          # Touch, Keyboard, Gamepad, Mouse, Gestures, ActionMap
├── animation/      # AnimationClip, StateMachine, BlendTree, Tween, Skeletal
├── audio/          # Engine, Sound, Music, 3D Audio, Mixer, Backends
├── scene/          # Scene, SceneManager, Prefab, Serialization, AssetManager
├── networking/     # NetManager, Packet, Replication, Lobby, Backends
├── particles/      # ParticleSystem, Emitters, Modules, Renderer
└── utils/          # Profiler, DebugDraw, Console, Benchmark
```

## Prasyarat

- **Kopi Compiler** (`kopicc`) v1.52+
- **Kopi VM** (`kopivm`) untuk desktop
- **Android VM** (`libkopivm.so`) untuk Android (lihat `../vm-android/`)

## Quick Start

```bash
# 1. Compile game ke bytecode
cd /data/data/com.termux/files/home/kopi
./kopicc -I lib game/MyGame.kop -t vm -o MyGame.kbc

# 2. Jalankan di Desktop VM
./kopivm MyGame.kbc

# 3. Deploy ke Android
cp MyGame.kbc android/app/src/main/assets/
cd android && ./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## Contoh Minimal (`game/MyGame.kop`)

```kopi
import Engine;
import Sprite;
import InputManager;
import Vec2;

class MyGame {
    var engine: Engine;
    var player: Sprite;

    fn init() {
        this.engine = Engine.create(EngineConfig {
            renderBackend: "vulkan",
            startScene: "main"
        });

        this.player = new Sprite("assets/player.png");
        this.player.position = new Vec2(400, 300);
        this.engine.scenes.current.addChild(this.player);
    }

    fn update(dt: float) {
        // Input handling
        let dir = InputManager.getAxis("move");
        this.player.position.x += dir.x * 200 * dt;
        this.player.position.y += dir.y * 200 * dt;
    }

    static fn main() {
        let game = new MyGame();
        game.init();
        game.engine.run(); // Blocking game loop
    }
}
```

## Dokumentasi

| File | Deskripsi |
|------|-----------|
| [PLAN.md](PLAN.md) | Rencana implementasi per fase, timeline, milestone |
| [FITUR.md](FITUR.md) | Daftar fitur lengkap per modul, status |
| [ARSITEKTUR.md](ARSITEKTUR.md) | Arsitektur sistem, data flow, design decisions |
| [API.md](API.md) | Referensi API public (auto-generated dari source) |

## Build & Test

```bash
# Unit test (jalan di Desktop VM)
./kopicc test/physics_2d_test.kop -t vm -o /tmp/test.kbc && ./kopivm /tmp/test.kbc

# Fuzz differential test (Desktop VM vs Android VM)
python3 tools/fuzz_diff.py -n 100 -s 42

# Benchmark
./kopicc bench/physics_bench.kop -t a64 -o /tmp/bench.s && cc /tmp/bench.s -o /tmp/bench && /tmp/bench
```

## Lisensi

MIT License — bebas digunakan, dimodifikasi, didistribusikan.