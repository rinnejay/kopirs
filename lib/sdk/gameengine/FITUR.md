# Daftar Fitur Lengkap — Kopi Game Engine

> **Status**: 📋 Planned | 🚧 In Progress | ✅ Done | ⏳ Later | ❌ Dropped

---

## 1. Core Engine (`lib/game/core/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Game Loop** | 📋 | Fixed timestep (60 Hz default), variable render dengan interpolation |
| **EngineConfig** | 📋 | Struct konfigurasi: backend, resolusi, physics, audio, scene |
| **Module System** | 📋 | Register/enable/disable subsystems, dependency resolution |
| **Time Management** | 📋 | `deltaTime`, `fixedDeltaTime`, `time`, `frameCount`, `fps`, `accumulator` |
| **Lifecycle Hooks** | 📋 | `init()`, `fixedUpdate(dt)`, `update(dt)`, `render(alpha)`, `shutdown()` |
| **Profiler Integration** | 📋 | `Profiler.begin/end()`, GPU timers (backend-dependent) |
| **Console/REPL** | 📋 | Runtime command execution, variable watch, hot reload bytecode |
| **Config Serialization** | 📋 | Load/save `EngineConfig` dari JSON/MessagePack |
| **Platform Abstraction** | 📋 | Desktop (Termux/Linux) vs Android VM detection |

---

## 2. Math Library (`lib/game/math/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Vec2** | 📋 | 2D vector: arithmetic, length, normalize, dot, cross(2D), lerp, angle, distance |
| **Vec3** | 📋 | 3D vector: cross, project, reflect, refract, rotate(Quat), rotateAxisAngle |
| **Vec4** | 📋 | 4D vector: homogeneous coordinates, color RGBA |
| **Mat3** | 📋 | 3x3 matrix: rotation, scale, inverse, transpose, transform Vec2 |
| **Mat4** | 📋 | 4x4 column-major: TRS, lookAt, perspective, ortho, inverse, decompose |
| **Quat** | 📋 | Quaternion: identity, axisAngle, euler, lookRotation, slerp, mulVec3, toMat4 |
| **Transform** | 📋 | Position + Rotation + Scale: local/world matrix, hierarchy support |
| **Rect** | 📋 | Axis-aligned rectangle: contains, intersects, union, inflate, clamp |
| **Bounds** | 📋 | AABB (2D/3D): min/max, center, size, expand, contains, intersects |
| **Random** | 📋 | Xoshiro256**: deterministic, seedable, int/float/Vec2/Vec3/Quat, shuffle |
| **Easing** | 📋 | 30+ fungsi: linear, quad/cubic/quart/quint, sine, expo, circ, back, elastic, bounce |
| **Color** | 📋 | RGBA float (0-1), HSV, HEX, lerp, gamma/linear conversion, premultiply alpha |

---

## 3. ECS (Entity Component System) (`lib/game/ecs/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Archetype Storage** | 📋 | Memory layout per unique component set, cache-friendly iteration |
| **Entity Management** | 📋 | Create/destroy, alive check, generation-based IDs (anti-recycle bug) |
| **Component Operations** | 📋 | Add/remove/get/has, automatic archetype migration |
| **Query System** | 📋 | Include/Exclude filter, cached archetype matching, `forEach`/`forEachParallel` |
| **System Base Class** | 📋 | Priority, enabled, parallel flag, lifecycle hooks |
| **Parallel Scheduler** | 📋 | Dependency graph (read/write component sets), thread pool execution |
| **World** | 📋 | Container: entities, archetypes, systems, queries |
| **Event System** | 📋 | `onEntityAdded`, `onEntityRemoved`, `onComponentAdded`, `onComponentRemoved` |
| **Serialization** | 📋 | Save/load world state (entities + components) |
| **Debug Inspector** | 📋 | Entity list, component values, archetype stats |

---

## 4. Physics 2D (`lib/game/physics/2d/`)

### Rigid Body
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Body Types** | 📋 | Static, Kinematic, Dynamic |
| **Mass Properties** | 📋 | Mass, inertia, center of mass, auto-compute from colliders |
| **Forces & Impulses** | 📋 | Force, torque, linear/angular impulse, point application |
| **Damping** | 📋 | Linear/angular damping per body |
| **Gravity Scale** | 📋 | Per-body gravity multiplier |
| **Bullet (CCD)** | 📋 | Continuous collision detection untuk fast-moving bodies |
| **Sleeping** | 📋 | Automatic sleep/wake, threshold configurable |
| **Transform Sync** | 📋 | Interpolated render position (physics → render) |

### Colliders
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Circle** | 📋 | Radius, offset, rotation |
| **Box** | 📋 | Half-extents, offset, rotation |
| **Capsule** | 📋 | Radius, height, offset, rotation |
| **Convex Polygon** | 📋 | Vertices (auto-compute normals), offset, rotation |
| **Compound** | 📋 | Multiple colliders per body, relative transforms |
| **Sensor** | 📋 | Trigger-only, no collision response |
| **Collision Layers** | 📋 | 32-bit category/mask bits, collision matrix |

### Collision Detection
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Broad Phase** | 📋 | Sweep and Prune (SAP) primary, Grid fallback untuk banyak static |
| **Narrow Phase** | 📋 | SAT (polygon-polygon), Circle-Circle, Circle-Polygon, Capsule-Capsule |
| **GJK** | 📋 | Generic convex-convex distance, fallback untuk complex shapes |
| **Contact Manifold** | 📋 | Up to 4 contact points per pair, persistent contacts |
| **Continuous Collision** | 📋 | Conservative advancement untuk bullet bodies |

### Solver
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Sequential Impulse** | 📋 | Velocity + Position constraints, warm starting |
| **Iterations** | 📋 | Configurable velocity (8) / position (3) iterations |
| **Baumgarte Stabilization** | 📋 | Position correction factor (0.2 default) |
| **Friction** | 📋 | Coulomb friction, static/dynamic, per-contact |
| **Restitution** | 📋 | Bounciness, velocity threshold, mixing rule |
| **Slop** | 📋 | Linear (0.005) & angular slop untuk stability |
| **Split Impulse** | 📋 | Separate penetration resolution dari velocity |

### Joints
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Distance** | 📋 | Fixed distance between two anchor points |
| **Revolute** | 📋 | Hinge joint, angle limits, motor |
| **Prismatic** | 📋 | Slider joint, translation limits, motor |
| **Motor** | 📋 | Angular/linear velocity motor, max force |
| **Weld** | 📋 | Fixed relative transform (ragdoll) |
| **Rope** | 📋 | Max distance only (no compression) |
| **Pulley** | 📋 | Ratio-based length constraint |
| **Gear** | 📋 | Ratio between two revolute/prismatic joints |
| **Mouse** | 📋 | Point-to-body constraint (drag & drop) |

### Queries
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Ray Cast** | 📋 | Closest / all hits, filter by layer, return normal/fraction |
| **AABB Query** | 📋 | All bodies overlapping rectangle, callback filter |
| **Point Query** | 📋 | Bodies containing point |
| **Shape Cast** | 📋 | Sweep shape along direction (CCD query) |

### Determinism
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Fixed-Point Option** | 📋 | `i32` fixed-point (16.16) untuk cross-platform determinism |
| **Seedable Broad Phase** | 📋 | Deterministic SAP tie-breaking |
| **Replay System** | 📋 | Record inputs → replay simulation identik |

---

## 5. Physics 3D (`lib/game/physics/3d/`) — ⏳ Later

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **RigidBody3D** | ⏳ | 6 DOF, inertia tensor, mass properties |
| **Colliders** | ⏳ | Sphere, Box, Capsule, ConvexHull, TriangleMesh, HeightField |
| **Broad Phase** | ⏳ | BVH (dynamic) + SAP (static) |
| **Narrow Phase** | ⏳ | GJK + EPA (penetration depth) |
| **Solver** | ⏳ | Sequential impulse, 6 DOF constraints |
| **Joints** | ⏳ | Ball-Socket, Hinge, Slider, ConeTwist, Generic6DOF |
| **Vehicle** | ⏳ | Raycast vehicle, suspension, tire friction |
| **Character Controller** | ⏳ | Kinematic capsule, step offset, slope limit |

---

## 6. Render Backend (`lib/game/render/backend/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Interface (RenderBackend)** | 📋 | Abstract: init, frame, pipeline, buffers, textures, draw, descriptors, sync |
| **Vulkan Backend** | ✅ | Vulkan 1.0+ offscreen/window, SPIR-V bawaan/kustom, buffer, tekstur, draw, readback |
| **OpenGL ES Backend** | ✅ | EGL pbuffer/window, GLES 2/3, program/buffer/tekstur, draw, readback |
| **Null Backend** | 📋 | Headless testing, CI, server-side simulation |
| **Shader Compiler** | 📋 | GLSL → SPIR-V (via shaderc) di build time, hot reload runtime |
| **Pipeline Cache** | 📋 | Cache `VkPipelineCache` / GLES program binary |
| **Resource Pooling** | 📋 | Buffer/texture pool, reuse handles, avoid allocation spikes |
| **Frame Graph** | 📋 | Render pass dependency graph, automatic sync, transient resources |
| **Multi-View** | 📋 | Stereo/VR support (single-pass instanced) |

### Vulkan Specific
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Dynamic Rendering** | 📋 | `VK_KHR_dynamic_rendering` (no render pass objects) |
| **Descriptor Indexing** | 📋 | `VK_EXT_descriptor_indexing`, bindless textures |
| **Timeline Semaphores** | 📋 | `VK_KHR_timeline_semaphore` untuk GPU-GPU sync |
| **Memory Budget** | 📋 | `VK_EXT_memory_budget` untuk heap management |
| **Validation Layers** | 📋 | Debug builds: validation, GPU crash dump |

---

## 7. Render 2D (`lib/game/render/2d/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **SpriteBatch** | 📋 | Dynamic vertex buffer, texture atlas sorting, 10k+ sprites/batch |
| **Texture Atlas** | 📋 | Pack multiple textures, UV mapping, mipmap support |
| **Sprite** | 📋 | Position, size, rotation, origin, color, UV rect, flip X/Y |
| **Nine-Slice** | 📋 | Scale-9 untuk UI panels, buttons |
| **TileMap** | 📋 | Chunked (32x32), multi-layer, animated tiles, collision layer |
| **Tile Animations** | 📋 | Frame-based, per-tile frame rate, ping-pong |
| **TextRenderer** | 📋 | Bitmap font + SDF, UTF-8, word wrap, alignment, color tags |
| **SDF Fonts** | 📋 | Scalable crisp text, outline, glow, shadow |
| **Particle2D** | 📋 | GPU-driven (compute shader optional), 100k particles |
| **Canvas2D** | 📋 | Immediate mode: rect, circle, line, path, text, image |
| **Camera2D** | 📋 | Position, zoom, rotation, bounds, shake, follow target |
| **Parallax** | 📋 | Multi-layer background dengan scroll factor |
| **Post-Process** | 📋 | Bloom, CRT, pixelate, color grading (fullscreen quad) |
| **Debug Draw** | 📋 | Physics shapes, AABB, rays, grid, text labels |

---

## 8. Render 3D (`lib/game/render/3d/`) — ⏳ Later

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Model Loader** | ⏳ | glTF 2.0 (meshes, materials, animations, skins, morph targets) |
| **Mesh** | ⏳ | Vertex attributes: pos, normal, tangent, uv, color, joints, weights |
| **Skinned Mesh** | ⏳ | GPU skinning (vertex shader), joint matrices via uniform buffer |
| **PBR Material** | ⏳ | Metallic/Roughness, normal/occlusion/emissive maps, IBL |
| **Lighting** | ⏳ | Directional (cascaded shadows), Point, Spot, Area, IBL probe |
| **Shadows** | ⏳ | CSM (4 cascades), PCF/PCSS, contact hardening, cascade blend |
| **Skybox** | ⏳ | Cubemap, procedural (Preetham), irradiance/prefilter maps |
| **Frustum Culling** | ⏳ | CPU culling (AABB vs frustum), GPU culling (compute) |
| **LOD System** | ⏳ | Distance-based mesh swap, crossfade |
| **Decals** | ⏳ | Deferred/projective decals, clustering |
| **Volumetric** | ⏳ | Light shafts, fog volumes |
| **Post-Process Stack** | ⏳ | TAA, FXAA, DOF, Motion Blur, Bloom, Tonemap, Color Grade |

---

## 9. UI System (`lib/game/ui/`)

### Layout
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Flexbox** | 📋 | Row/Column, wrap, justify-content, align-items, align-content, gap |
| **Grid** | 📋 | Rows/columns, auto-fit, minmax, fr units, gap, areas |
| **Absolute** | 📋 | Pixel/percent positioning, anchors, docking |
| **Constraint** | 📋 | Relative constraints (centerX = parent.centerX + 10) |

### Widgets
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Container** | 📋 | Layout children, clipping, scroll |
| **Button** | 📋 | States: normal, hover, pressed, disabled, toggle; icon + text |
| **Text** | 📋 | Rich text (bold, italic, color, size), auto-size, ellipsis |
| **Image** | 📋 | Sprite, nine-slice, fill modes (stretch, fit, cover, tile) |
| **InputField** | 📋 | Single/multi-line, placeholder, validation, mask, virtual keyboard |
| **ScrollView** | 📋 | Vertical/horizontal/both, momentum, bounce, scrollbars |
| **ListView** | 📋 | Virtualized, item template, selection, pull-to-refresh |
| **Slider** | 📋 | Horizontal/vertical, min/max, step, handle, fill |
| **Toggle** | 📋 | Checkbox, switch, radio button, group |
| **Dropdown** | 📋 | Searchable, multi-select, custom item renderer |
| **Tooltip** | 📋 | Auto-position, delay, rich content |
| **Popup/Modal** | 📋 | Overlay, focus trap, backdrop, animations |
| **ProgressBar** | 📋 | Determinate/indeterminate, radial, segmented |
| **TabView** | 📋 | Tabs + content, swipe, lazy load |

### Styling & Theming
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Theme** | 📋 | Colors (primary, surface, error, etc.), typography, shapes, spacing |
| **Dark/Light** | 📋 | Auto-switch, manual override, custom palettes |
| **CSS-like Selectors** | 📋 | `.class`, `#id`, `:hover`, `:focus`, `:disabled`, descendant |
| **Style Inheritance** | 📋 | Base → variant → instance overrides |
| **Animation** | 📋 | Transition on state change (hover, focus, enable) |

### Input & Navigation
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Focus Manager** | 📋 | Tab/arrow navigation, focus rings, focus trap (modal) |
| **Gamepad Navigation** | 📋 | D-pad/stick → focus move, button → activate |
| **Touch Support** | 📋 | Tap, long press, drag, scroll, pinch zoom |
| **Accessibility** | 📋 | Screen reader labels, high contrast, large text scale |
| **Localization** | 📋 | RTL support, font fallback, text direction |

### Rendering
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **UI Renderer** | 📋 | Batched quads, atlas, scissor rect, stencil for masks |
| **Vector Shapes** | 📋 | Rounded rect, circle, path (via tessellation or SDF) |
| **Clipping/Masking** | 📋 | Rect clip, rounded clip, arbitrary path mask |
| **Effects** | 📋 | Drop shadow, blur, glow (via render pass) |

---

## 10. Input System (`lib/game/input/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Touch** | 📋 | Multi-touch (10 pointers), position, pressure, radius, timestamp |
| **Gestures** | 📋 | Tap, DoubleTap, LongPress, Drag, Pan, Pinch, Rotate, Swipe, Fling |
| **Gesture Recognizer** | 📋 | Simultaneous/sequence recognition, priority, delegate pattern |
| **Keyboard** | 📋 | Key down/up/pressed, modifiers, character input, IME composition |
| **Gamepad** | 📋 | Axis (stick, trigger), buttons, vibration, mapping presets (Xbox/PS4/Switch) |
| **Mouse** | 📋 | Position, wheel, buttons, cursor lock/hide, relative mode |
| **Input Mapper** | 📋 | Action → multiple bindings (key, button, axis, touch), deadzone, sensitivity |
| **Action System** | 📋 | `isPressed`, `wasPressed`, `wasReleased`, `getValue`, `getAxis` |
| **Input Contexts** | 📋 | Push/pop contexts (gameplay, menu, dialog), priority stack |
| **Replay/Record** | 📋 | Record input stream → deterministic playback |
| **Virtual Keyboard** | 📋 | On-screen keyboard integration (Android) |

---

## 11. Animation System (`lib/game/animation/`)

### Core
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **AnimationClip** | 📋 | Tracks: position, rotation, scale, float, color, custom; events |
| **Animator (State Machine)** | 📋 | States, transitions (conditions, exit time, duration), layers, masks |
| **Blend Tree** | 📋 | 1D (speed), 2D (directional), Direct (manual weights) |
| **Parameters** | 📋 | Float, Int, Bool, Trigger; drive transitions & blend trees |
| **Avatar** | 📋 | Humanoid mapping, IK targets, muscle limits |

### Skeletal
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Skeleton** | 📋 | Bone hierarchy, bind poses, root motion |
| **Skinning** | 📋 | GPU vertex shader (4 weights), CPU fallback |
| **Root Motion** | 📋 | Extract root transform dari animation, apply to character |
| **IK** | 📋 | CCD, FABRIK, 2-bone analytic; hands, feet, look-at |
| **Animation Events** | 📋 | Time-based callbacks (footstep, sound, effect) |
| **Animation Layers** | 📋 | Additive, override, mask per layer |

### Timeline & Sequencing
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Timeline** | 📋 | Multi-track: animation, audio, activation, control, signal |
| **Clips** | 📋 | Trim, loop, speed, blend in/out, extrapolation |
| **Markers** | 📋 | Named time markers, callbacks |
| **Signals** | 📋 | Broadcast to receivers (like Unity Signals) |

### Tween
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Property Tween** | 📋 | Any numeric property, custom getter/setter |
| **Easing** | 📋 | All 30+ easing functions |
| **Chaining** | 📋 | Sequence, parallel, delay, callbacks |
| **Loop Modes** | 📋 | Once, Loop, PingPong, Yoyo |
| **Path Tween** | 📋 | Follow spline/bezier path, orient to path |

### Morph Targets
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Blend Shapes** | 📋 | Per-vertex offsets, weighted blend |
| **Facial Animation** | 📋 | Viseme + expression blending |

---

## 12. Audio Engine (`lib/game/audio/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **AudioEngine** | 📋 | Backend abstraction, device management, sample rate |
| **AudioClip** | 📋 | Load: Ogg Vorbis, WAV, MP3 (via minimp3); streaming vs static |
| **Sound (SFX)** | 📋 | Play at position (3D), volume, pitch, priority, spatial blend |
| **Music (BGM)** | 📋 | Streaming, crossfade, loop points, sync to game time |
| **AudioListener** | 📋 | Position, orientation, velocity (Doppler) |
| **AudioSource** | 📋 | 3D: distance model (linear, inverse, exponential), rolloff, cone |
| **Mixer** | 📋 | Groups (Master, SFX, Music, Voice), volume, pitch, effects |
| **Effects** | 📋 | Low-pass, high-pass, reverb (preset), delay, chorus, distortion |
| **DSP Graph** | 📋 | Custom effect chains per group |
| **Occlusion** | 📋 | Raycast-based low-pass filter |
| **HRTF** | 📋 | Binaural spatialization (optional, platform-specific) |

### Backends
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **OpenSL ES** | ✅ | Android native via dlopen, buffer queue, volume/pitch |
| **OpenAL Soft** | ✅ | Desktop/Linux via dlopen, buffer + source 3D |
| **Null** | ✅ | Headless testing / fallback deterministik |

---

## 13. Scene & Asset Management (`lib/game/scene/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Scene** | 📋 | Entity hierarchy, physics worlds, UI root, lighting settings |
| **SceneManager** | 📋 | Load/unload, additive, async, transitions (fade, custom) |
| **Prefab** | 📋 | Template entity + components, overrides, nested prefabs |
| **AssetManager** | 📋 | Reference counting, async load, hot reload, bundles |
| **Asset Types** | 📋 | Texture (KTX2, ASTC), Model (glTF), Audio, Font, Shader, Script |
| **Serialization** | 📋 | JSON (editor), MessagePack (runtime), binary custom (fast) |
| **Addressables** | 📋 | Label-based loading, dependency tracking, download (future) |
| **Scene Validation** | 📋 | Missing refs, duplicate IDs, cycle detection |

---

## 14. Networking (`lib/game/networking/`) — ⏳ Later

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Transport** | ⏳ | UDP (reliable/unordered), WebSocket, TCP fallback |
| **Connection** | ⏳ | Handshake, encryption (DTLS/Noise), NAT punchthrough |
| **Replication** | ⏳ | State sync, snapshot interpolation, client prediction |
| **Entity Authority** | ⏳ | Server-authoritative, client-owned, shared |
| **RPC** | ⏳ | Server→Client, Client→Server, Server↔All, reliable/unordered |
| **Lobby** | ⏳ | Create/join, matchmaking, relay, player metadata |
| **Voice Chat** | ⏳ | Opus codec, VAD, echo cancellation |
| **Anti-Cheat** | ⏳ | Deterministic replay verification, server-side validation |

---

## 15. Particles (`lib/game/particles/`)

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **ParticleSystem** | 📋 | Emitter + modules, GPU/CPU sim, 100k particles |
| **Emitter Shapes** | 📋 | Point, Line, Box, Sphere, Cone, Mesh, SkinnedMesh |
| **Modules** | 📋 | Velocity, Color, Size, Rotation, Noise, SubEmitter, Collision |
| **Trails** | 📋 | Ribbon trails, ribbon width curve, texture mode |
| **GPU Simulation** | 📋 | Compute shader (Vulkan), transform feedback (GLES) |
| **Render Modes** | 📋 | Billboard (camera/velocity), Stretched, Mesh, Ribbon |

---

## 16. Editor Tools (`lib/game/utils/`) — ⏳ Later

| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Profiler** | 📋 | CPU/GPU timers, frame graph, memory, allocation tracker |
| **DebugDraw** | 📋 | Lines, shapes, text, persistent/frame-only, depth test |
| **Console** | 📋 | REPL, command registration, autocomplete, history |
| **Inspector** | 📋 | Entity picker, component editor, drag-drop refs |
| **Scene View** | 📋 | Gizmos (translate/rotate/scale), grid, camera controls |
| **Asset Browser** | 📋 | Search, filter, preview, import settings |
| **Animation Preview** | 📋 | Timeline scrub, curve editor, event markers |
| **Physics Debug** | 📋 | Collider outlines, contacts, joints, AABB, broad phase |
| **Network Debug** | 📋 | Packet log, bandwidth, latency, entity sync state |
| **Build Pipeline** | 📋 | Asset processing, shader compile, bytecode strip, APK build |

---

## 17. Platform Specific

### Android
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Lifecycle** | 📋 | onCreate/Start/Resume/Pause/Stop/Destroy → Engine pause/resume |
| **Asset Manager** | ✅ | `AAssetManager` diserahkan ke VM (`Net.asset*`) |
| **Input** | ✅ | Touch/key/gamepad masuk antrean native VM (`Net.inject*`) |
| **Vulkan** | ✅ | Offscreen teruji; surface window siap lewat `vkInit(surface,w,h)` |
| **OpenSL ES** | ✅ | Low-latency audio, buffer queue, tanpa Java |
| **Permissions** | 📋 | Runtime request: storage, microphone, location |
| **Back Button** | 📋 | Handle navigation back, pause menu |
| **Screen Density** | 📋 | dp/sp scaling, asset density buckets |
| **Notch/Cutout** | 📋 | `DisplayCutout`, safe area insets |

### Desktop (Termux/Linux)
| Fitur | Status | Deskripsi |
|-------|--------|-----------|
| **Windowing** | 📋 | Raw Wayland/X11 atau via `libgame` abstraction |
| **File System** | 📋 | Full POSIX access, watch for hot reload |
| **Gamepad** | 📋 | `evdev` / `SDL_GameControllerDB` mapping |
| **Vulkan/OpenGL** | ✅ | Offscreen teruji; window surface lewat parameter `surface` |

---

## 18. Performance Targets (Mobile Android)

| Metrik | Target | Catatan |
|--------|--------|---------|
| **Cold Start** | < 2s | Bytecode load + VM init + first frame |
| **Frame Time (60 FPS)** | < 16.67ms | 95th percentile |
| **Physics (1000 bodies)** | < 4ms | Fixed timestep 60 Hz |
| **Render (10k sprites)** | < 3ms | Single draw call batched |
| **UI (500 widgets)** | < 2ms | Layout + render |
| **Memory (Runtime)** | < 150MB | Heap + native (Vulkan) |
| **APK Size (Engine)** | < 10MB | `libkopivm.so` + bytecode |
| **Battery (Idle)** | < 1%/hr | Proper sleep, no busy loop |

---

## 19. Testing Requirements

| Test Type | Coverage Target | Tools |
|-----------|-----------------|-------|
| **Unit Tests** | 90% core modules | `test/*.kop` + `kopivm` |
| **Integration** | All subsystem combos | `test/integration/*.kop` |
| **Determinism** | Physics, Animation, Network | Record/replay, cross-platform diff |
| **Fuzz** | Input, serialization, alloc | `tools/fuzz_diff.py` |
| **Benchmark** | Perf regression detection | `bench/*.kop` + CI tracking |
| **Device Farm** | 10+ Android versions | Firebase Test Lab / local devices |
| **Memory Leak** | 1hr soak test | `valgrind` / `heaptrack` / Android Profiler |

---

## 20. Versioning & Release Plan

| Version | Target Date | Scope |
|---------|-------------|-------|
| **v0.1.0** | Minggu 20 | Core 2D: Math, ECS, Physics2D, Render2D, UI, Input, Audio, Scene |
| **v0.2.0** | +8 minggu | Animation, Particles, Networking basic, Editor tools |
| **v0.3.0** | +12 minggu | Physics3D, Render3D (PBR, Shadows), glTF full |
| **v1.0.0** | +20 minggu | Production ready, docs complete, example games, stability |

---

## 21. Dependencies (External)

| Library | License | Purpose | Status |
|---------|---------|---------|--------|
| **shaderc** | Apache 2.0 | GLSL → SPIR-V | Build-time |
| **minimp3** | CC0 | MP3 decoding | Runtime (optional) |
| **stb_vorbis** | Public Domain | Ogg Vorbis decoding | Runtime |
| **cglm** | MIT | Math reference (C) | Dev only |
| **box2d** | MIT | Physics reference (C) | Dev only |
| **flecs** | MIT | ECS reference (C) | Dev only |
| **Dear ImGui** | MIT | Editor UI (C++) | Dev only |

> **Catatan**: Semua runtime logic ditulis ulang di Kopi. Library C hanya untuk referensi algoritma & build-time tools.

---

## 22. File Inventory (Target)

```
lib/game/
├── core/           6 files
├── math/           12 files
├── ecs/            8 files
├── physics/2d/     18 files
├── physics/3d/     15 files (later)
├── render/backend/ 5 files
├── render/common/  8 files
├── render/2d/      10 files
├── render/3d/      18 files (later)
├── ui/             20 files
├── input/          8 files
├── animation/      10 files
├── audio/          10 files
├── scene/          6 files
├── networking/     12 files (later)
├── particles/      6 files
└── utils/          10 files (later)
```
**Total: ~150 files Kopi (core 2D), ~300 files (full 3D)**