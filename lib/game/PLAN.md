# Rencana Implementasi Kopi Game Engine

## Overview

| Fase | Modul | Estimasi | Dependensi | Status |
|------|-------|----------|------------|--------|
| 0 | Android VM | 4 minggu | Compiler stable | ✅ Done (host parity + native GPU/audio; adb pending) |
| 1 | Math Library | 1 minggu | - | ✅ Done |
| 2 | ECS Core | 2 minggu | Math | ✅ Done |
| 3 | Engine Core (Time, Loop, Config) | 1 minggu | ECS | ✅ Done |
| 4 | Input System | 1 minggu | Engine Core, Android VM | ✅ Done |
| 5 | Render Backend + Vulkan/GLES | 2 minggu | Engine Core, Android VM native | ✅ Done (GLES/Vulkan nyata via dlopen) |
| 6 | Render 2D | 2 minggu | Render Backend | ✅ Done |
| 7 | Physics 2D | 3 minggu | Math, ECS | ✅ Done |
| 8 | UI System | 2 minggu | Render 2D, Input | ✅ Done |
| 9 | Animation System | 2 minggu | ECS, Math | ✅ Done |
| 10 | Audio Engine | 1 minggu | Engine Core, Android VM native | ✅ Done (OpenSL ES/OpenAL via dlopen) |
| 11 | Scene & Asset Management | 1 minggu | ECS, Serialization | ✅ Done |
| 12 | Physics 3D | 3 minggu | Physics 2D, Math | ⏳ Later |
| 13 | Render 3D | 4 minggu | Render Backend, Physics 3D | ⏳ Later |
| 14 | Networking | 2 minggu | Engine Core, Android VM native | ⏳ Later |
| 15 | Editor Tools | 1 minggu | All core | ⏳ Later |

**Total Core 2D Engine: ~20 minggu (5 bulan)**

---

## Fase 0: Android VM (Prerequisite)

> Dilakukan di `vm-android/` — terpisah dari engine library.

### Deliverables
- [x] `vm-android/CMakeLists.txt` — build `libkopivm.so`
- [x] `vm-android/kopivm_android.c` — JNI entry points (init, load, run, shutdown, inject input)
- [x] `vm-android/jni/kopivm_jni.c/.h` — lifecycle JNI + penyerahan `AAssetManager`
- [x] `vm-android/AndroidKopiVM.java` — wrapper Java (lifecycle/callback/input saja)
- [x] `vm-android/vm_ops_net_android.inc` — alias ke `vm/vm_ops_net_common.inc`
- [x] `vm/gfx.inc`, `gfx_gl.inc`, `gfx_vk.inc`, `gfx_audio.inc` — backend native bersama
- [x] Build Android: `vm-android/CMakeLists.txt` (NDK) + `vm-android/build_host.sh` (parity host)
- [x] Test parity: `test.sh` menjalankan `androidvmtest` lewat `kopivm-android-host`; suite engine identik VM/a64/Android-host

### Backend Native (tanpa Java)
GPU dan audio disambungkan **langsung ke VM** lewat `dlopen`, bukan
callback Java. File backend yang sama dipakai desktop dan Android:

| File | Isi |
|------|-----|
| `vm/gfx.inc` | loader `dlopen`, caps, antrean input, aset APK, socket |
| `vm/gfx_gl.inc` | EGL + OpenGL ES 2/3 (pbuffer offscreen / window surface) |
| `vm/gfx_vk.inc` | Vulkan instance/device/swapchain, SPIR-V bawaan, readback |
| `vm/gfx_audio.inc` | OpenSL ES + OpenAL (buffer, voice, 3D listener) |

JNI hanya dipakai untuk lifecycle (`nativeInit/Load/Run/Shutdown`),
callback stdout/stderr/error/exit, injeksi input, dan `AAssetManager`.
Program Kopi memeriksa `Net.caps()` (`Caps.has*()`) sebelum memakai
jalur native; di target a64/x64 builtin ini mengembalikan 0.

---

## Fase 1: Math Library (`lib/game/math/`)

### File Target
```
lib/game/math/
├── Vec2.kop
├── Vec3.kop
├── Vec4.kop
├── Mat3.kop
├── Mat4.kop
├── Quat.kop
├── Transform.kop
├── Rect.kop
├── Bounds.kop
├── Random.kop
├── Easing.kop
└── Math.kop (re-export)
```

### Spesifikasi per File

#### `Vec2.kop` — 2D Vector (float)
```kopi
class Vec2 {
    var x: float, y: float
    // Constructors
    static fn zero(): Vec2
    static fn one(): Vec2
    static fn fromAngle(rad: float): Vec2
    // Arithmetic
    fn add(v: Vec2): Vec2
    fn sub(v: Vec2): Vec2
    fn mul(s: float): Vec2
    fn div(s: float): Vec2
    fn neg(): Vec2
    // Properties
    fn length(): float
    fn lengthSq(): float
    fn normalize(): Vec2
    fn normalized(): Vec2
    fn dot(v: Vec2): float
    fn cross(v: Vec2): float  // scalar (2D cross)
    fn distance(v: Vec2): float
    fn angle(v: Vec2): float
    fn lerp(v: Vec2, t: float): Vec2
    fn clamp(min: Vec2, max: Vec2): Vec2
    // Utils
    fn toString(): String
    fn equals(v: Vec2): boolean
}
```

#### `Vec3.kop` — 3D Vector
```kopi
class Vec3 {
    var x: float, y: float, z: float
    // Cross product (3D)
    fn cross(v: Vec3): Vec3
    // Projection
    fn projectOn(v: Vec3): Vec3
    fn reflect(normal: Vec3): Vec3
    fn refract(normal: Vec3, eta: float): Vec3
    // Rotation
    fn rotate(q: Quat): Vec3
    fn rotateAxisAngle(axis: Vec3, angle: float): Vec3
}
```

#### `Mat4.kop` — 4x4 Matrix (column-major, OpenGL/Vulkan compatible)
```kopi
class Mat4 {
    var m: float[16]  // column-major
    // Constructors
    static fn identity(): Mat4
    static fn translation(v: Vec3): Mat4
    static fn rotation(q: Quat): Mat4
    static fn rotationX/Y/Z(angle: float): Mat4
    static fn scale(v: Vec3): Mat4
    static fn lookAt(eye, target, up: Vec3): Mat4
    static fn perspective(fov, aspect, near, far: float): Mat4
    static fn ortho(left, right, bottom, top, near, far: float): Mat4
    // Operations
    fn mul(other: Mat4): Mat4
    fn mulVec3(v: Vec3): Vec3
    fn mulVec4(v: Vec4): Vec4
    fn transpose(): Mat4
    fn inverse(): Mat4
    fn determinant(): float
    // Decompose
    fn getTranslation(): Vec3
    fn getRotation(): Quat
    fn getScale(): Vec3
}
```

#### `Quat.kop` — Quaternion
```kopi
class Quat {
    var x: float, y: float, z: float, w: float
    static fn identity(): Quat
    static fn fromAxisAngle(axis: Vec3, angle: float): Quat
    static fn fromEuler(x, y, z: float): Quat
    static fn lookRotation(forward, up: Vec3): Quat
    fn mul(q: Quat): Quat
    fn mulVec3(v: Vec3): Vec3
    fn conjugate(): Quat
    fn inverse(): Quat
    fn normalize(): Quat
    fn slerp(q: Quat, t: float): Quat
    fn toEuler(): Vec3
    fn toMat4(): Mat4
}
```

#### `Transform.kop` — Position + Rotation + Scale
```kopi
class Transform {
    var position: Vec3
    var rotation: Quat
    var scale: Vec3
    fn getLocalMatrix(): Mat4
    fn getWorldMatrix(parent: Transform?): Mat4
    fn setWorldMatrix(m: Mat4)
    fn translate(v: Vec3)
    fn rotate(q: Quat)
    fn rotateAround(point: Vec3, axis: Vec3, angle: float)
    fn lookAt(target: Vec3, up: Vec3)
    fn transformPoint(p: Vec3): Vec3
    fn transformVector(v: Vec3): Vec3
    fn inverseTransformPoint(p: Vec3): Vec3
}
```

#### `Random.kop` — Deterministic RNG (PCG32 / Xoshiro256**)
```kopi
class Random {
    var state: long[4]  // Xoshiro256** state
    fn init(seed: long)
    fn nextInt(): int
    fn nextIntRange(min, max: int): int
    fn nextFloat(): float
    fn nextFloatRange(min, max: float): float
    fn nextBool(): boolean
    fn nextVec2(): Vec2
    fn nextVec3(): Vec3
    fn nextQuat(): Quat
    fn shuffle(array: any[])
}
```

#### `Easing.kop` — Interpolation Functions
```kopi
class Easing {
    static fn linear(t: float): float
    static fn easeInQuad(t: float): float
    static fn easeOutQuad(t: float): float
    static fn easeInOutQuad(t: float): float
    static fn easeInCubic(t: float): float
    static fn easeOutCubic(t: float): float
    static fn easeInOutCubic(t: float): float
    static fn easeInQuart(t: float): float
    static fn easeOutQuart(t: float): float
    static fn easeInOutQuart(t: float): float
    static fn easeInQuint(t: float): float
    static fn easeOutQuint(t: float): float
    static fn easeInOutQuint(t: float): float
    static fn easeInSine(t: float): float
    static fn easeOutSine(t: float): float
    static fn easeInOutSine(t: float): float
    static fn easeInExpo(t: float): float
    static fn easeOutExpo(t: float): float
    static fn easeInOutExpo(t: float): float
    static fn easeInCirc(t: float): float
    static fn easeOutCirc(t: float): float
    static fn easeInOutCirc(t: float): float
    static fn easeInBack(t: float): float
    static fn easeOutBack(t: float): float
    static fn easeInOutBack(t: float): float
    static fn easeInElastic(t: float): float
    static fn easeOutElastic(t: float): float
    static fn easeInOutElastic(t: float): float
    static fn easeInBounce(t: float): float
    static fn easeOutBounce(t: float): float
    static fn easeInOutBounce(t: float): float
}
```

### Test Target
- [ ] Unit test semua operasi math (deterministik, cross-platform)
- [ ] Benchmark vs manual calculation
- [ ] Property-based test: `serialize(deserialize(v)) == v`

---

## Fase 2: ECS Core (`lib/game/ecs/`)

### File Target
```
lib/game/ecs/
├── World.kop
├── Entity.kop
├── Component.kop
├── System.kop
├── Query.kop
├── Archetype.kop
├── Scheduler.kop
├── ComponentPool.kop
└── ECS.kop (re-export)
```

### Arsitektur: Archetype-based (seperti Flecs/EnTT)

#### `Archetype.kop` — Memory Layout per Component Combination
```kopi
class Archetype {
    var componentTypes: int[]      // Sorted component type IDs
    var pools: ComponentPool[]     // One pool per component type
    var entityCount: int
    var capacity: int
    // Entity management
    fn addEntity(entity: int): int  // Returns index in archetype
    fn removeEntity(index: int)
    fn getComponent(entity: int, typeId: int): any
    fn setComponent(entity: int, typeId: int, value: any)
    fn moveEntityTo(srcIndex: int, destArchetype: Archetype): int
}
```

#### `World.kop` — Main ECS Container
```kopi
class World {
    var archetypes: Map<Archetype>   // Key: hash of component type set
    var entityToArchetype: Map<int, Archetype>  // entityId -> archetype
    var entityToIndex: Map<int, int>            // entityId -> index in archetype
    var nextEntityId: int
    var systems: System[]
    // Entity lifecycle
    fn createEntity(): int
    fn destroyEntity(entity: int)
    fn isAlive(entity: int): boolean
    // Component operations
    fn addComponent(entity: int, component: Component)
    fn removeComponent(entity: int, typeId: int)
    fn getComponent(entity: int, typeId: int): any
    fn hasComponent(entity: int, typeId: int): boolean
    // Queries
    fn createQuery(include: int[], exclude: int[]): Query
    // Systems
    fn addSystem(system: System)
    fn removeSystem(system: System)
    fn update(dt: float)
}
```

#### `Query.kop` — Fast Entity Filtering
```kopi
class Query {
    var include: int[]      // Required component type IDs
    var exclude: int[]      // Forbidden component type IDs
    var world: World
    var matchedArchetypes: Archetype[]  // Cached
    fn getEntities(): int[]             // All matching entity IDs
    fn forEach(fn: (int) -> void)       // Iterate with callback
    fn forEachParallel(fn: (int) -> void) // Parallel iteration
}
```

#### `System.kop` — Base System Class
```kopi
abstract class System {
    var world: World
    var query: Query
    var priority: int = 0
    var enabled: boolean = true
    var parallel: boolean = false
    abstract fn update(dt: float)
    fn onEntityAdded(entity: int) { }
    fn onEntityRemoved(entity: int) { }
}
```

#### `Scheduler.kop` — Parallel System Execution
```kopi
class Scheduler {
    var world: World
    var threadPool: ThreadPool
    fn schedule(systems: System[], dt: float)
    // Dependency graph based on component read/write
    // Systems with no conflicts run in parallel
}
```

### Test Target
- [ ] 100k entities, 10 components → iteration < 2ms
- [ ] Add/remove component → archetype migration works
- [ ] Parallel system scheduler: no data races
- [ ] Deterministic entity iteration order

---

## Fase 3: Engine Core (`lib/game/core/`)

### File Target
```
lib/game/core/
├── Engine.kop
├── EngineConfig.kop
├── Time.kop
├── Config.kop
├── Module.kop
└── GameLoop.kop
```

### `EngineConfig.kop`
```kopi
class EngineConfig {
    var renderBackend: String = "vulkan"  // "vulkan" | "gles" | "null"
    var windowWidth: int = 1280
    var windowHeight: int = 720
    var windowTitle: String = "Kopi Game"
    var fullscreen: boolean = false
    var vsync: boolean = true
    var targetFPS: int = 60
    var fixedTimestep: float = 1.0 / 60.0
    var maxSubSteps: int = 5
    var gravity2D: Vec2 = new Vec2(0, -9.81)
    var gravity3D: Vec3 = new Vec3(0, -9.81, 0)
    var startScene: String = "main"
    var assetPath: String = "assets/"
    var audioBackend: String = "opensl"  // "opensl" | "openal" | "null"
    var physics2DEnabled: boolean = true
    var physics3DEnabled: boolean = false
    var debugDraw: boolean = false
    var profilerEnabled: boolean = false
}
```

### `Time.kop` — Fixed Timestep & Frame Timing
```kopi
class Time {
    static var deltaTime: float = 0
    static var fixedDeltaTime: float = 1.0/60.0
    static var time: float = 0          // Total time since start
    static var fixedTime: float = 0     // Total fixed time
    static var frameCount: int = 0
    static var fps: float = 0
    static var frameTimeMs: float = 0
    static var accumulator: float = 0
    // Called once per frame by Engine
    static fn tick(frameTime: float)
    // Called each fixed step
    static fn fixedTick()
}
```

### `Engine.kop` — Main Entry Point (sudah di README, detail di ARSITEKTUR)

### Test Target
- [ ] Game loop maintains 60 FPS fixed timestep
- [ ] Frame time interpolation (alpha) works for smooth rendering
- [ ] Config loading from file (JSON)
- [ ] Module registration & dependency resolution

---

## Fase 4: Input System (`lib/game/input/`)

### File Target
```
lib/game/input/
├── InputManager.kop
├── Touch.kop
├── Keyboard.kop
├── Gamepad.kop
├── Mouse.kop
├── GestureRecognizer.kop
├── InputMapper.kop
└── InputAction.kop
```

### `InputManager.kop`
```kopi
class InputManager {
    var touch: TouchInput
    var keyboard: KeyboardInput
    var gamepad: GamepadInput
    var mouse: MouseInput
    var gesture: GestureRecognizer
    var mapper: InputMapper
    fn init()
    fn pollEvents()           // Called once per frame (variable timestep)
    fn fixedUpdate(dt: float) // Called each fixed step (consume actions)
    fn endFrame()             // Clear pressed/released states
    fn isActionPressed(action: String): boolean
    fn isActionJustPressed(action: String): boolean
    fn isActionJustReleased(action: String): boolean
    fn getActionValue(action: String): float  // 0..1 for analog
    fn getAxis(action: String): Vec2          // 2D axis (-1..1)
}
```

### `GestureRecognizer.kop`
```kopi
class GestureRecognizer {
    var taps: TapGesture[]
    var drags: DragGesture[]
    var pinches: PinchGesture[]
    var swipes: SwipeGesture[]
    var longPresses: LongPressGesture[]
    fn update(touches: Touch[], dt: float)
    fn onTouchStart(id: int, x: float, y: float, time: long)
    fn onTouchMove(id: int, x: float, y: float, time: long)
    fn onTouchEnd(id: int, x: float, y: float, time: long)
}
```

### `InputMapper.kop` — Action Mapping
```kopi
class InputMapper {
    var mappings: Map<String, InputBinding[]>
    fn bindAction(action: String, binding: InputBinding)
    fn unbindAction(action: String)
    // Presets
    fn loadGamepadPreset(preset: String)  // "xbox", "ps4", "switch"
    fn loadKeyboardPreset(preset: String) // "wasd", "arrows"
}
```

### Input Native (Android VM)
```c
/* kopivm_android.c → vm/gfx.inc, tanpa callback Java */
kopi_input_push_touch(action, pointerId, x, y, timestamp);
kopi_input_push_key(keyCode, action, metaState);
kopi_input_push_gamepad(deviceId, button, value);
```
Antrean yang sama dibaca `Net.pollEvent()` / `Net.inject*` di VM.

### Test Target
- [x] Multi-touch tracking (max 10 pointers)
- [x] Gesture recognition: tap, double-tap, drag, pinch, swipe, long-press
- [x] Gamepad mapping: Xbox/PS4/Switch presets
- [x] Action mapping: keyboard + touch + gamepad unified
- [x] Input latency < 1 frame

---

## Fase 5: Render Backend + Vulkan/GLES (`lib/game/render/backend/`)

### File Target
```
lib/game/render/backend/
├── RenderBackend.kop       // Interface
├── VulkanBackend.kop       // Vulkan implementation
├── GLESBackend.kop         // OpenGL ES implementation
├── NullBackend.kop         // Headless/testing
└── BackendFactory.kop      // Create backend by name
```

### `RenderBackend.kop` — Interface
```kopi
interface RenderBackend {
    fn init(surface: Object)          // Android Surface / GLFW window
    fn shutdown()
    fn beginFrame()
    fn endFrame()
    fn present()
    fn setViewport(x, y, width, height: int)
    fn setScissor(x, y, width, height: int)
    fn clear(color: Color, depth: float, stencil: int)
    // Pipeline
    fn createPipeline(desc: PipelineDesc): int
    fn destroyPipeline(pipeline: int)
    fn bindPipeline(pipeline: int)
    // Buffers
    fn createBuffer(desc: BufferDesc): int
    fn destroyBuffer(buffer: int)
    fn updateBuffer(buffer: int, offset: int, data: int[])
    // Textures
    fn createTexture(desc: TextureDesc): int
    fn destroyTexture(texture: int)
    fn updateTexture(texture: int, data: int[], width: int, height: int)
    // Draw
    fn drawIndexed(pipeline: int, vertexBuffer: int, indexBuffer: int,
                   indexCount: int, instanceCount: int, firstIndex: int,
                   vertexOffset: int, firstInstance: int)
    fn draw(pipeline: int, vertexCount: int, instanceCount: int,
            firstVertex: int, firstInstance: int)
    // Uniforms / Descriptor Sets
    fn createDescriptorSetLayout(desc: DescriptorSetLayoutDesc): int
    fn createDescriptorPool(desc: DescriptorPoolDesc): int
    fn allocateDescriptorSet(pool: int, layout: int): int
    fn updateDescriptorSet(set: int, writes: DescriptorWrite[])
    // Sync
    fn waitIdle()
}
```

### `VulkanBackend.kop` — Pure Kopi, calls builtin native VM
```kopi
import Net;

class VulkanBackend {
    static int init(int surface) {
        return Net.vkInit(surface, 0, 0);   // dlopen libvulkan.so
    }

    static int createPipeline(String vert, String frag, int layout) {
        return Net.vkCreatePipeline(vert, frag, layout);
    }

    static int drawIndexed(int pipeline, int vb, int ib, int count, int instances) {
        return Net.vkDrawIndexed(pipeline, vb, ib, count, instances, 0, 0, 0);
    }
    // ...
}
```

### Builtin Native (bukan JNI)
| Builtin | Backend | Deskripsi |
|---------|---------|-----------|
| `bi==80` `vkInit(surface,w,h)` | `gfx_vk.inc` | Instance + device + target offscreen/window |
| `bi==81` `vkCreatePipeline(vs,fs,layout)` | `gfx_vk.inc` | SPIR-V bawaan atau sumber magic SPIR-V |
| `bi==82` `vkDrawIndexed(...)` | `gfx_vk.inc` | `vkCmdDrawIndexed` |
| `bi==83/84` `vkCreate/UpdateBuffer` | `gfx_vk.inc` | Buffer + memory + upload |
| `bi==85` `vkCreateTexture` | `gfx_vk.inc` | Image + view + sampler |
| `bi==86/87` `vkSetViewport/Present` | `gfx_vk.inc` | Viewport + submit |
| `bi==88/89` `vkCreateIndexBuffer/Clear` | `gfx_vk.inc` | Buffer indeks + clear color |
| `bi==125-141` | `gfx_gl.inc` / `gfx_vk.inc` | GLES program/buffer/tekstur/draw, readback, projection, shutdown |

### Test Target
- [x] Segitiga nyata di Vulkan offscreen + readback piksel (Mali-G52)
- [x] Clear + readback OpenGL ES offscreen
- [x] Shader hot reload (reload pipeline tanpa restart)
- [ ] 10k draw calls @ 60 FPS mobile
- [x] Memory leak test: create/destroy 1000 resources

---

## Fase 6: Render 2D (`lib/game/render/2d/`)

### File Target
```
lib/game/render/2d/
├── Sprite.kop
├── SpriteBatch.kop
├── TextureAtlas.kop
├── TileMap.kop
├── TextRenderer.kop
├── Particle2D.kop
├── Canvas2D.kop
├── Camera2D.kop
└── Renderer2D.kop
```

### `SpriteBatch.kop` — Batching untuk performa
```kopi
class SpriteBatch {
    var backend: RenderBackend
    var maxSprites: int = 10000
    var vertices: float[]     // x, y, u, v, color (packed)
    var indices: int[]
    var texture: int
    var drawCalls: int = 0
    fn begin(camera: Camera2D)
    fn draw(texture: int, x, y, w, h, u, v, uw, vh, color: Color, rotation: float, origin: Vec2)
    fn drawRect(texture: int, dest: Rect, src: Rect, color: Color, rotation: float, origin: Vec2)
    fn end()  // Flush ke GPU
    fn flush()
}
```

### `TextRenderer.kop` — Bitmap Font + SDF
```kopi
class TextRenderer {
    var font: BitmapFont
    var batch: SpriteBatch
    fn draw(text: String, x, y: float, color: Color, scale: float, alignment: int)
    fn measure(text: String, scale: float): Vec2
    fn drawWrapped(text: String, x, y, maxWidth: float, ...): float  // Returns height
}
```

### `TileMap.kop` — Chunked rendering
```kopi
class TileMap {
    var tileWidth: int, tileHeight: int
    var chunks: Map<String, TileChunk>  // "cx,cy" -> chunk
    var atlas: TextureAtlas
    fn setTile(layer: int, x, y: int, tileId: int)
    fn getTile(layer: int, x, y: int): int
    fn render(camera: Camera2D, batch: SpriteBatch)
}
```

### Test Target
- [x] 10k sprites @ 60 FPS (batching works)
- [x] Texture atlas switching minimal
- [ ] Text rendering: Latin + emoji fallback
- [x] TileMap: 100x100 map, chunk culling

---

## Fase 7: Physics 2D (`lib/game/physics/2d/`)

### File Target
```
lib/game/physics/2d/
├── Body2D.kop
├── Collider2D.kop
├── CircleCollider2D.kop
├── BoxCollider2D.kop
├── PolygonCollider2D.kop
├── CapsuleCollider2D.kop
├── Contact2D.kop
├── BroadPhase.kop
├── NarrowPhase.kop
├── Solver2D.kop
├── Joint2D.kop
├── DistanceJoint2D.kop
├── RevoluteJoint2D.kop
├── PrismaticJoint2D.kop
├── MotorJoint2D.kop
├── PhysicsWorld2D.kop
└── Physics2D.kop (re-export)
```

### `Body2D.kop`
```kopi
enum BodyType { STATIC, KINEMATIC, DYNAMIC }

class Body2D {
    var type: BodyType
    var position: Vec2
    var rotation: float
    var velocity: Vec2
    var angularVelocity: float
    var force: Vec2
    var torque: float
    var mass: float
    var invMass: float
    var inertia: float
    var invInertia: float
    var linearDamping: float
    var angularDamping: float
    var gravityScale: float = 1.0
    var colliders: Collider2D[]
    var isBullet: boolean = false  // CCD
    var isSleeping: boolean = false
    var sleepThreshold: float = 0.01
    // Methods
    fn applyForce(force: Vec2, point: Vec2)
    fn applyLinearImpulse(impulse: Vec2, point: Vec2)
    fn applyAngularImpulse(impulse: float)
    fn getWorldPoint(local: Vec2): Vec2
    fn getWorldVector(local: Vec2): Vec2
    fn getLocalPoint(world: Vec2): Vec2
    fn getLocalVector(world: Vec2): Vec2
}
```

### `PhysicsWorld2D.kop`
```kopi
class PhysicsWorld2D {
    var gravity: Vec2
    var bodies: Body2D[]
    var contacts: Contact2D[]
    var joints: Joint2D[]
    var broadPhase: BroadPhase
    var solver: Solver2D
    var velocityIterations: int = 8
    var positionIterations: int = 3
    var subStepping: boolean = false
    var seed: long = 0  // For deterministic broad phase
    fn addBody(body: Body2D)
    fn removeBody(body: Body2D)
    fn addJoint(joint: Joint2D)
    fn removeJoint(joint: Joint2D)
    fn step(dt: float)
    fn queryAABB(aabb: Rect, callback: (Body2D) -> boolean)
    fn rayCast(origin: Vec2, direction: Vec2, maxDist: float, callback: (Body2D, Vec2, Vec2, float) -> float)
    fn setSeed(seed: long)  // Deterministic broad phase
}
```

### Broad Phase: Sweep and Prune (SAP) + Grid fallback
### Narrow Phase: SAT untuk polygon, GJK untuk circle/capsule
### Solver: Sequential Impulse (Position + Velocity constraints)

### Test Target
- [x] Stack 100 boxes stable (no jitter)
- [x] Pyramid 50 boxes stable
- [x] Restitution & friction accuracy
- [x] Joint constraints: distance, revolute, prismatic, motor
- [x] Determinism: same seed → same positions after 1000 steps
- [ ] Performance: 1000 dynamic bodies @ 60 FPS mobile

---

## Fase 8: UI System (`lib/game/ui/`)

### File Target
```
lib/game/ui/
├── Widget.kop
├── Container.kop
├── Layout.kop
├── FlexLayout.kop
├── GridLayout.kop
├── AbsoluteLayout.kop
├── Button.kop
├── Text.kop
├── Image.kop
├── InputField.kop
├── ScrollView.kop
├── ListView.kop
├── Slider.kop
├── Toggle.kop
├── Tooltip.kop
├── Theme.kop
├── UIManager.kop
├── UIRenderer.kop
├── FocusManager.kop
└── Navigation.kop
```

### `Widget.kop` — Base Class
```kopi
class Widget {
    var x, y, width, height: float
    var minWidth, minHeight: float
    var maxWidth, maxHeight: float
    var margin: Rect
    var padding: Rect
    var flexGrow: float = 0
    var flexShrink: float = 1
    var flexBasis: float = -1
    var alignSelf: int = -1
    var visible: boolean = true
    var enabled: boolean = true
    var parent: Container?
    var children: Widget[] = []
    // Layout result
    var layoutX, layoutY, layoutWidth, layoutHeight: float
    // Virtual
    fn measure(availW, availH: float): Vec2
    fn layout(x, y, w, h: float)
    fn onLayout()
    fn draw(renderer: UIRenderer)
    fn onEvent(event: UIEvent): boolean
}
```

### `FlexLayout.kop` — Flexbox Implementation
```kopi
class FlexLayout implements Layout {
    var direction: int = 0      // 0=row, 1=col, 2=row-rev, 3=col-rev
    var justifyContent: int = 0 // 0=start, 1=center, 2=end, 3=space-between, 4=space-around, 5=space-evenly
    var alignItems: int = 0     // 0=stretch, 1=start, 2=center, 3=end, 4=baseline
    var alignContent: int = 0
    var gap: float = 0
    var wrap: boolean = false
    fn layout(children: Widget[], containerW, containerH: float)
}
```

### `UIManager.kop` — Root & Input Handling
```kopi
class UIManager {
    var root: Container
    var focusManager: FocusManager
    var navigation: Navigation
    var renderer: UIRenderer
    fn init(renderer: RenderBackend)
    fn update(dt: float)
    fn render()
    fn onTouch(event: TouchEvent): boolean
    fn onKey(event: KeyEvent): boolean
    fn setRoot(widget: Widget)
}
```

### Test Target
- [x] Flexbox: all justify/align/gap/wrap combinations
- [x] Nested layouts performant
- [x] Focus navigation: Tab, Arrow keys, Gamepad D-pad
- [x] Touch scroll, pinch zoom on ScrollView
- [x] Theme: light/dark, custom colors, fonts

---

## Fase 9: Animation System (`lib/game/animation/`)

### File Target
```
lib/game/animation/
├── AnimationClip.kop
├── Animator.kop
├── AnimationState.kop
├── AnimationTransition.kop
├── BlendTree.kop
├── Timeline.kop
├── Tween.kop
├── SkeletalAnimation.kop
├── MorphTarget.kop
└── AnimationSystem.kop
```

### `AnimationClip.kop`
```kopi
class AnimationClip {
    var name: String
    var duration: float
    var frameRate: float = 60
    var tracks: AnimationTrack[]  // Position, Rotation, Scale, Float, Color
    var events: AnimationEvent[]  // Time, callback name, params
    fn sample(time: float, target: any)  // Apply to target object
}
```

### `Animator.kop` — State Machine
```kopi
class Animator {
    var clips: Map<String, AnimationClip>
    var currentState: String
    var parameters: Map<String, float>  // Float params
    var triggers: Set<String>           // One-shot triggers
    var transitions: AnimationTransition[]
    var layerWeight: float = 1.0
    fn play(stateName: String)
    fn crossFade(stateName: String, duration: float)
    fn setFloat(name: String, value: float)
    fn setTrigger(name: String)
    fn update(dt: float)
}
```

### `Tween.kop` — Property Animation
```kopi
class Tween {
    var target: any
    var property: String
    var from: float
    var to: float
    var duration: float
    var easing: EasingFunction
    var delay: float = 0
    var loop: boolean = false
    var pingPong: boolean = false
    var onComplete: fn()
    var onUpdate: fn(float)
    static fn to(target: any, property: String, to: float, duration: float): Tween
    static fn fromTo(target: any, property: String, from, to: float, duration: float): Tween
}
```

### Test Target
- [x] State machine: transitions, blend trees
- [x] Skeletal animation: 50 bones @ 60 FPS
- [x] Tween: all easing functions, chaining
- [x] Timeline: multi-track, events, markers

---

## Fase 10: Audio Engine (`lib/game/audio/`)

### File Target
```
lib/game/audio/
├── AudioEngine.kop
├── Sound.kop
├── Music.kop
├── AudioListener.kop
├── AudioSource.kop
├── Mixer.kop
├── AudioClip.kop
├── backend/
│   ├── AudioBackend.kop
│   ├── OpenSLBackend.kop
│   ├── OpenALBackend.kop
│   └── NullBackend.kop
└── Audio.kop (re-export)
```

### `AudioEngine.kop`
```kopi
class AudioEngine {
    var backend: AudioBackend
    var masterVolume: float = 1.0
    var mixerGroups: Map<String, MixerGroup>
    fn init(backendName: String)
    fn playSound(clip: AudioClip, volume: float, pitch: float, loop: boolean): int
    fn playMusic(clip: AudioClip, volume: float, loop: boolean)
    fn stopMusic(fadeTime: float)
    fn setListenerPosition(pos: Vec3, forward: Vec3, up: Vec3)
    fn update()
    fn shutdown()
}
```

### Builtin Native (bukan JNI)
| Builtin | Backend |
|---------|---------|
| `bi==90` `audioCreateBuffer(channels, rate, pcm)` | `gfx_audio.inc` |
| `bi==91` `audioPlay(bufferId, volume, pitch, loop)` | `gfx_audio.inc` |
| `bi==92` `audioStop(sourceId)` | `gfx_audio.inc` |
| `bi==93` `audioSetListener(x,y,z, fx,fy,fz)` | `gfx_audio.inc` |
| `bi==94` `audioSetSourcePos(sourceId, x,y,z)` | `gfx_audio.inc` |
| `bi==95/96` `audioInit(backend)/audioShutdown()` | `gfx_audio.inc` |

### Test Target
- [x] 32 concurrent voices @ 48kHz
- [x] 3D positional audio (listener + source position)
- [x] Music crossfade
- [x] Mixer groups: master, sfx, music, voice

---

## Fase 11: Scene & Asset Management (`lib/game/scene/`)

### File Target
```
lib/game/scene/
├── Scene.kop
├── SceneManager.kop
├── Prefab.kop
├── Serialization.kop
├── AssetManager.kop
├── AssetRef.kop
└── SceneLoader.kop
```

### `Scene.kop`
```kopi
class Scene {
    var name: String
    var world: World
    var rootEntities: int[]  // Entities without parent
    var physics2D: PhysicsWorld2D?
    var physics3D: PhysicsWorld3D?
    var uiRoot: Widget?
    fn addEntity(entity: int)
    fn removeEntity(entity: int)
    fn findEntity(name: String): int
    fn getEntitiesWithTag(tag: String): int[]
    fn onLoad()
    fn onUnload()
}
```

### `AssetManager.kop`
```kopi
class AssetManager {
    var cache: Map<String, any>
    var loaders: Map<String, AssetLoader>
    fn load(path: String): any
    fn loadAsync(path: String, callback: fn(any))
    fn unload(path: String)
    fn unloadUnused()
    fn registerLoader(ext: String, loader: AssetLoader)
}
```

### Serialization Format: JSON + MessagePack
```json
{
  "scene": "main",
  "entities": [
    {"id": 1, "components": {"Transform": {"pos": [0,0,0]}, "Sprite": {"texture": "player.png"}}}
  ],
  "prefabs": {}
}
```

### Test Target
- [x] Scene save/load roundtrip
- [x] Prefab instantiation with overrides
- [x] Async asset loading (progress callback)
- [x] Memory: unload unused assets

---

## Fase 12-14: 3D & Networking (Later)

### Physics 3D
- GJK/EPA collision detection
- BVH broad phase
- Sequential impulse solver
- Joints: ball-and-socket, hinge, slider, cone twist

### Render 3D
- PBR metallic/roughness
- Clustered forward / deferred
- Shadow mapping (CSM/PCF)
- Skybox, IBL, SSR
- Frustum culling, LOD

### Networking
- UDP reliable + ordered channels
- State replication (snapshot interpolation)
- Client-side prediction + server reconciliation
- Lobby, matchmaking, NAT traversal

---

## Milestone Checklist

### M1: Foundation (Minggu 1-4)
- [x] Android VM jalan, parity test pass (`androidvmtest`, host parity)
- [x] Math library complete + tested
- [x] ECS core complete + benchmarked
- [x] Engine core (game loop, config) jalan

### M2: 2D Core (Minggu 5-10)
- [x] Input system jalan di Android & Desktop
- [ ] Render backend (Vulkan/GLES) triangle test
- [x] Render 2D: SpriteBatch, Text, TileMap
- [x] Physics 2D: stable stack, joints, determinism

### M3: Gameplay Systems (Minggu 11-16)
- [x] UI System: Flexbox, widgets, focus, theme
- [x] Animation: state machine, skeletal, tween
- [ ] Audio: streaming (3D + mixer sudah jalan)
- [x] Scene & Asset management

### M4: Polish & Ship (Minggu 17-20)
- [ ] Profiler, DebugDraw, Console
- [x] Documentation (API.md auto-generated)
- [ ] Example games: platformer, top-down, UI demo
- [ ] CI: test.sh + Android VM test di emulator (host parity sudah di test.sh)
- [ ] Release v0.1.0

---

## Resource Estimation

| Resource | Core 2D Engine | Full 3D Engine |
|----------|----------------|----------------|
| **Kopi Source Files** | ~120 | ~250 |
| **Lines of Kopi Code** | ~25,000 | ~60,000 |
| **Builtin native** | ~45 | ~55 |
| **Native .so Size** | ~800 KB | ~1.5 MB |
| **Bytecode .kbc (engine)** | ~500 KB | ~1.2 MB |
| **Dev Time** | 5 bulan | 12+ bulan |

---

## Benchmark

Baseline performa engine ada di [`BENCH.md`](BENCH.md), sumber
`test/bench.kop`:

```sh
./kopicc test/bench.kop -t vm  -o /tmp/bench.kbc && ./kopivm /tmp/bench.kbc
./kopicc test/bench.kop -t a64 -o /tmp/bench.s   && cc /tmp/bench.s -o /tmp/bench.bin && /tmp/bench.bin
```

Benchmark tidak masuk `test.sh` karena waktu bersifat mesin-dependent;
yang dipantau adalah regresi relatif. Hasil acuan terakhir (VM):
math 82 ms, physics 454 ms, ui 2064 ms, render 425 ms, anim 5 ms,
audio 172 ms, ecs 71 ms.

---

## Risk Mitigation

| Risiko | Mitigasi |
|--------|----------|
| VM Android tidak stabil | Fase 0 wajib lulus `test.sh` sebelum lanjut |
| Performa physics 2D mobile | Fixed-point optional, job system parallel |
| Vulkan driver fragmentation | Fallback ke GLES backend, test di 5+ device |
| Overhead builtin per frame | Batch draw, cache handle native, hindari crossing per vertex |
| Determinism gagal cross-platform | Property-based test di CI (desktop + Android) |
| Scope creep | Hard cutoff: 3D/networking di fase terpisah |

---

## Next Actions

1. **Android device test**: build `libkopivm.so` dengan NDK lalu jalankan
   `androidvmtest` di emulator/device (permukaan window + input sentuh).
2. **Shader pipeline**: dokumentasikan format vertex 8-float dan SPIR-V
   bawaan agar game bisa memberi shader kustom.
3. **Regresi**: `test.sh` harus tetap 0 fail sebelum setiap commit.
4. **Dokumentasi**: regenerasi `API.md` bila signature `lib/game` berubah.