# API Reference — Kopi Game Engine
> **Auto-generated** dari source `lib/game/**/*.kop` via `tools/gen_game_api.py`.
> Version: 0.1.0-dev

---

## Modul
| Modul | Folder | Isi |
|-------|--------|-----|
| Core | `lib/game/core/` | Engine loop, frame time, dan konfigurasi engine |
| Math | `lib/game/math/` | Vektor, matriks, quaternion, transform, random, easing |
| ECS | `lib/game/ecs/` | Entity/komponen SOA, query, dan world |
| Input | `lib/game/input/` | Keyboard, mouse, touch, gamepad, gesture, action mapping |
| Render | `lib/game/render/` | Render backend (Null/GLES/Vulkan) dan pipeline 2D |
| Physics | `lib/game/physics/` | Fisika 2D: body, collider, broad/narrow phase, solver, joint |
| UI | `lib/game/ui/` | Widget tree, layout flex/grid/absolute, fokus, tema |
| Animation | `lib/game/animation/` | Clip, state machine, blend tree, skeletal, tween, timeline |
| Audio | `lib/game/audio/` | Clip, listener, source, mixer, music, backend, engine |
| Scene & Asset | `lib/game/scene/` | Scene graph, prefab, serialisasi, asset manager/loader |
| Utils | `lib/game/utils/` | Color, profiler, debug draw, console |

---

## Core (`lib/game/core/`)

Engine loop, frame time, dan konfigurasi engine.

### `core/Caps.kop`
```kopi
class Caps {
    static int AUDIO()
    static int VK()
    static int GL()
    static int ASSET()
    static int INPUT()
    static int TIME()
    static int SOCKET()
    static int bits()
    static boolean has(int bit)
    static boolean hasAudio()
    static boolean hasVk()
    static boolean hasGl()
    static boolean hasAsset()
    static boolean hasInput()
    static boolean hasTime()
    static boolean hasSocket()
}
```

### `core/Engine.kop`
```kopi
class EngineConfig {
    int windowWidth;
    int windowHeight;
    int vsync;
    int targetFPS;
    float fixedDelta;
    int maxSubSteps;
    float gravityX;
    float gravityY;
    int physicsEnabled;
    String title;
    EngineConfig()
}
class Engine {
    int runningFlag;
    int frameNo;
    int initialized;
    Engine()
    void init(FrameTime ft, EngineConfig cfg)
    boolean running()
    void quit()
    int frame(FrameTime ft, EngineConfig cfg, float frameMs)
}
```

### `core/FrameTime.kop`
```kopi
class FrameTime {
    float deltaTime;
    float fixedDeltaTime;
    float time;
    float fixedTime;
    int frameCount;
    float fps;
    float frameTimeMs;
    float accumulator;
    int maxSubSteps;
    int stepCount;
    FrameTime()
    void setFixedDelta(float d)
    void setMaxSubSteps(int n)
    void reset()
    void tick(float frameMs)
    boolean stepReady()
    void stepPhysics()
    float alpha()
    void endFrame()
}
```

## Math (`lib/game/math/`)

Vektor, matriks, quaternion, transform, random, easing.

### `math/Bounds.kop`
```kopi
class Bounds2D {
    Vec2 min;
    Vec2 max;
    Bounds2D()
    static Bounds2D zero()
    static Bounds2D fromMinMax(Vec2 min, Vec2 max)
    static Bounds2D fromCenter(Vec2 center, Vec2 extents)
    static Bounds2D fromRect(Rect r)
    static Bounds2D fromPoints(float[] xy)
    boolean contains(Vec2 p)
    boolean containsBounds(Bounds2D b)
    boolean intersects(Bounds2D b)
    Bounds2D intersection(Bounds2D b)
    Bounds2D union(Bounds2D b)
    Bounds2D expand(float amount)
    Vec2 center()
    Vec2 size()
    Vec2 extents()
    float width()
    float height()
    float area()
    boolean isEmpty()
    Rect toRect()
    boolean equals(Bounds2D b)
}
class Bounds3D {
    Vec3 min;
    Vec3 max;
    Bounds3D()
    static Bounds3D zero()
    static Bounds3D fromMinMax(Vec3 min, Vec3 max)
    static Bounds3D fromCenter(Vec3 center, Vec3 extents)
    static Bounds3D fromPoints(float[] xyz)
    boolean contains(Vec3 p)
    boolean containsBounds(Bounds3D b)
    boolean intersects(Bounds3D b)
    Bounds3D intersection(Bounds3D b)
    Bounds3D union(Bounds3D b)
    Bounds3D expand(float amount)
    Vec3 center()
    Vec3 size()
    Vec3 extents()
    float width()
    float height()
    float depth()
    float volume()
    boolean isEmpty()
    boolean intersectsRay(Vec3 origin, Vec3 dir)
    boolean equals(Bounds3D b)
}
```

### `math/Easing.kop`
```kopi
class Easing {
    static float linear(float t)
    static float easeInQuad(float t)
    static float easeOutQuad(float t)
    static float easeInOutQuad(float t)
    static float easeInCubic(float t)
    static float easeOutCubic(float t)
    static float easeInOutCubic(float t)
    static float easeInQuart(float t)
    static float easeOutQuart(float t)
    static float easeInOutQuart(float t)
    static float easeInSine(float t)
    static float easeOutSine(float t)
    static float easeInOutSine(float t)
    static float easeInExpo(float t)
    static float easeOutExpo(float t)
    static float easeInCirc(float t)
    static float easeOutCirc(float t)
    static float easeInBack(float t)
    static float easeOutBack(float t)
    static float easeInElastic(float t)
    static float easeOutElastic(float t)
    static float easeOutBounce(float t)
    static float easeInBounce(float t)
    static float easeInOutBounce(float t)
    static float apply(int idx, float t)
}
```

### `math/Mat3.kop`
```kopi
class Mat3 {
    float[] m;
    Mat3()
    static Mat3 identity()
    static Mat3 fromArray(float[] arr)
    static Mat3 fromColumns(Vec3 c0, Vec3 c1, Vec3 c2)
    static Mat3 translation(float x, float y)
    static Mat3 rotation(float angle)
    static Mat3 scale(float sx, float sy)
    Mat3 mul(Mat3 b)
    Vec2 mulVec2(Vec2 v)
    Vec3 mulVec3(Vec3 v)
    Mat3 transpose()
    float determinant()
    Mat3 inverse()
    Vec3 getColumn(int col)
    Vec3 getRow(int row)
    Vec2 getTranslation()
    Vec2 getScale()
    float getRotation()
    Mat3 toArray(float[] out)
}
```

### `math/Mat4.kop`
```kopi
class Mat4 {
    float[] m;
    Mat4()
    static Mat4 identity()
    static Mat4 fromArray(float[] arr)
    static Mat4 fromColumns(Vec4 c0, Vec4 c1, Vec4 c2, Vec4 c3)
    static Mat4 translation(float x, float y, float z)
    static Mat4 translationV(Vec3 v)
    static Mat4 rotationX(float angle)
    static Mat4 rotationY(float angle)
    static Mat4 rotationZ(float angle)
    static Mat4 scale(float x, float y, float z)
    static Mat4 scaleV(Vec3 s)
    static Mat4 lookAt(Vec3 eye, Vec3 target, Vec3 up)
    static Mat4 perspective(float fov, float aspect, float near, float far)
    static Mat4 ortho(float l, float r, float b, float t, float near, float far)
    static Mat4 fromQuat(Quat q)
    static Mat4 compose(Vec3 pos, Quat rot, Vec3 scale)
    Mat4 mul(Mat4 b)
    Vec3 mulVec3(Vec3 v)
    Vec4 mulVec4(Vec4 v)
    Mat4 transpose()
    float determinant()
    Mat4 inverse()
    Vec3 getTranslation()
    Vec3 getScale()
    Quat toQuat()
    Mat4 toArray(float[] out)
}
```

### `math/Quat.kop`
```kopi
class Quat {
    float x;
    float y;
    float z;
    float w;
    static Quat identity()
    static Quat from(float x, float y, float z, float w)
    static Quat fromAxisAngle(Vec3 axis, float angle)
    static Quat fromEuler(float x, float y, float z)
    static Quat lookRotation(Vec3 forward, Vec3 up)
    Quat mul(Quat b)
    Vec3 mulVec3(Vec3 v)
    Quat conjugate()
    Quat inverse()
    Quat normalize()
    Quat slerp(Quat b, float t)
    Vec3 toEuler()
    float dot(Quat b)
    float length()
    boolean equals(Quat b)
}
```

### `math/Random.kop`
```kopi
class Random {
    long[] s;
    Random()
    void init(long seed)
    static Random fromSeed(long seed)
    long nextLong()
    int nextInt()
    int nextIntRange(int min, int max)
    int nextIntInclusive(int min, int max)
    float nextFloat()
    float nextFloatRange(float min, float max)
    boolean nextBool()
    boolean nextBoolWeighted(float probability)
    Vec2 nextVec2()
    Vec2 nextVec2Disk()
    Vec3 nextVec3()
    Quat nextQuat()
    void shuffleInt(int[] array)
    void shuffleLong(long[] array)
    void shuffleFloat(float[] array)
    int chooseIndex(int len)
    int chooseWeighted(float[] weights)
    float nextGaussian()
    float nextGaussian2(float mean, float stdDev)
    long[] getState()
    void setState(long[] state)
    Random fork()
}
```

### `math/Rect.kop`
```kopi
class Rect {
    float x;
    float y;
    float width;
    float height;
    Rect()
    static Rect zero()
    static Rect from(float x, float y, float w, float h)
    static Rect fromMinMax(float minX, float minY, float maxX, float maxY)
    static Rect fromCenter(float cx, float cy, float w, float h)
    float left()
    float right()
    float top()
    float bottom()
    float centerX()
    float centerY()
    float area()
    float perimeter()
    Vec2 min()
    Vec2 max()
    Vec2 center()
    Vec2 size()
    boolean isEmpty()
    void set(float x, float y, float w, float h)
    void setMinMax(float minX, float minY, float maxX, float maxY)
    void setCenter(float cx, float cy, float w, float h)
    boolean contains(float px, float py)
    boolean containsVec2(Vec2 p)
    boolean containsRect(Rect r)
    boolean intersectsRect(Rect r)
    Rect intersection(Rect r)
    Rect union(Rect r)
    Rect inflate(float dx, float dy)
    Rect expand(float amount)
    Rect offset(float dx, float dy)
    Rect scaleRect(float sx, float sy)
    Rect toArray(float[] out)
    boolean equals(Rect other)
}
class RectOffset {
    float left;
    float top;
    float right;
    float bottom;
    RectOffset()
    static RectOffset zero()
    static RectOffset from(float l, float t, float r, float b)
    static RectOffset uniform(float all)
    static RectOffset fromHorizontal(float h)
    static RectOffset fromVertical(float v)
    RectOffset add(RectOffset other)
    float horizontal()
    float vertical()
    Rect apply(Rect r)
    Rect remove(Rect r)
}
```

### `math/Transform.kop`
```kopi
class Transform {
    Vec3 position;
    Quat rotation;
    Vec3 scale;
    Transform()
    static Transform identity()
    static Transform fromPosition(Vec3 pos)
    static Transform fromTRS(Vec3 pos, Quat rot, Vec3 scale)
    static Transform fromMat4(Mat4 m)
    Mat4 localMatrix()
    Mat4 worldMatrix(Transform parent)
    void setFromMat4(Mat4 m)
    void translate(Vec3 v)
    void translateLocal(Vec3 v)
    void rotate(Quat q)
    void rotateLocal(Quat q)
    void rotateAround(Vec3 point, Vec3 axis, float angle)
    void lookAt(Vec3 target, Vec3 up)
    void scaleBy(Vec3 s)
    void setScale(float s)
    Vec3 transformPoint(Vec3 p)
    Vec3 transformVector(Vec3 v)
    Vec3 inverseTransformPoint(Vec3 p)
    Vec3 getForward()
    Vec3 getUp()
    Vec3 getRight()
    Vec3 worldPosition(Transform parent)
    Quat worldRotation(Transform parent)
    Vec3 worldScale(Transform parent)
    Vec3 worldPositionSelf()
    Quat worldRotationSelf()
    Vec3 worldScaleSelf()
    Transform copy()
    boolean equals(Transform other)
}
```

### `math/Vec2.kop`
```kopi
class Vec2 {
    float x;
    float y;
    static Vec2 zero()
    static Vec2 one()
    static Vec2 from(float x, float y)
    static Vec2 fromArray(float[] a)
    Vec2 add(Vec2 b)
    Vec2 sub(Vec2 b)
    Vec2 mul(float s)
    Vec2 div(float s)
    Vec2 neg()
    void addInPlace(Vec2 b)
    void subInPlace(Vec2 b)
    void mulInPlace(float s)
    void divInPlace(float s)
    void negInPlace()
    float length()
    float lengthSq()
    Vec2 normalize()
    Vec2 normalized()
    float dot(Vec2 b)
    float cross(Vec2 b)
    float distance(Vec2 b)
    float distanceSq(Vec2 b)
    Vec2 lerp(Vec2 b, float t)
    Vec2 clamp(Vec2 min, Vec2 max)
    Vec2 clampScalar(float min, float max)
    Vec2 abs()
    Vec2 floor()
    Vec2 ceil()
    Vec2 round()
    Vec2 fract()
    float dotSelf()
    boolean equals(Vec2 b)
    boolean notEquals(Vec2 b)
    boolean isZero()
    boolean isNaN()
    Vec2 projectOnto(Vec2 b)
    Vec2 reflect(Vec2 normal)
    Vec2 perpendicular()
    Vec2 swap()
    Vec2 toArray(float[] out)
}
```

### `math/Vec3.kop`
```kopi
class Vec3 {
    float x;
    float y;
    float z;
    static Vec3 zero()
    static Vec3 one()
    static Vec3 up()
    static Vec3 down()
    static Vec3 left()
    static Vec3 right()
    static Vec3 forward()
    static Vec3 back()
    static Vec3 from(float x, float y, float z)
    static Vec3 fromArray(float[] a)
    static Vec3 fromVec2(Vec2 v, float z)
    Vec3 add(Vec3 b)
    Vec3 sub(Vec3 b)
    Vec3 mul(float s)
    Vec3 div(float s)
    Vec3 neg()
    float length()
    float lengthSq()
    Vec3 normalize()
    Vec3 normalized()
    float dot(Vec3 b)
    Vec3 cross(Vec3 b)
    float distance(Vec3 b)
    float distanceSq(Vec3 b)
    float angle(Vec3 b)
    Vec3 lerp(Vec3 b, float t)
    Vec3 clamp(Vec3 min, Vec3 max)
    Vec3 abs()
    Vec3 floor()
    float dotSelf()
    boolean equals(Vec3 b)
    boolean notEquals(Vec3 b)
    boolean isZero()
    boolean isNaN()
    Vec3 projectOnto(Vec3 b)
    Vec3 reflect(Vec3 normal)
    Vec3 refract(Vec3 normal, float eta)
    Vec2 toVec2()
    Vec3 toArray(float[] out)
}
```

### `math/Vec4.kop`
```kopi
class Vec4 {
    float x;
    float y;
    float z;
    float w;
    static Vec4 zero()
    static Vec4 one()
    static Vec4 from(float x, float y, float z, float w)
    static Vec4 fromArray(float[] a)
    static Vec4 fromVec3(Vec3 v, float w)
    Vec4 add(Vec4 b)
    Vec4 sub(Vec4 b)
    Vec4 mul(float s)
    Vec4 div(float s)
    Vec4 neg()
    float length()
    float lengthSq()
    Vec4 normalize()
    float dot(Vec4 b)
    Vec4 lerp(Vec4 b, float t)
    boolean equals(Vec4 b)
    boolean notEquals(Vec4 b)
    Vec2 toVec2()
    Vec3 toVec3()
    Vec4 toArray(float[] out)
}
```

## ECS (`lib/game/ecs/`)

Entity/komponen SOA, query, dan world.

### `ecs/ComponentPool.kop`
```kopi
class ComponentPool {
    int[] live;
    int count;
    int cap;
    ComponentPool(int cap)
    void ensure(int e)
    boolean has(int e)
    void mark(int e)
    void unmark(int e)
}
```

### `ecs/Components.kop`
```kopi
class Pos2 {
    float x;
    float y;
}
class Vel2 {
    float vx;
    float vy;
}
class SpriteComp {
    int layer;
    int color;
    float w;
    float h;
}
class Body2 {
    float radius;
    float mass;
    float restitution;
    int staticBody;
}
class Health {
    int hp;
    int hpMax;
}
class Tag {
    String name;
    int group;
}
class Life {
    float t;
    float max;
}
```

### `ecs/World.kop`
```kopi
class World {
    int[] liveEntities;
    int entityCount;
    int capacity;
    int nextEntity;
    int[] freeList;
    int freeCount;
    ComponentPool posPool;
    ComponentPool velPool;
    ComponentPool spritePool;
    ComponentPool bodyPool;
    ComponentPool healthPool;
    ComponentPool tagPool;
    ComponentPool lifePool;
    float[] posData;
    float[] velData;
    float[] spriteData;
    float[] bodyData;
    float[] healthData;
    float[] lifeData;
    int[] tagData;
    String[] tagName;
    World()
    int createEntity()
    void destroyEntity(int e)
    boolean isAlive(int e)
    void growEntities(int need)
    float[] growF(float[] a, int need)
    int[] growI(int[] a, int need)
    String[] growS(String[] a, int need)
    void addPos(int e)
    boolean hasPos(int e)
    float posX(int e)
    float posY(int e)
    void setPosX(int e, float v)
    void setPosY(int e, float v)
    void addVel(int e)
    boolean hasVel(int e)
    float velX(int e)
    float velY(int e)
    void setVelX(int e, float v)
    void setVelY(int e, float v)
    void addSprite(int e)
    boolean hasSprite(int e)
    int spriteLayer(int e)
    int spriteColor(int e)
    float spriteW(int e)
    float spriteH(int e)
    void setSpriteLayer(int e, int v)
    void setSpriteColor(int e, int v)
    void setSpriteW(int e, float v)
    void setSpriteH(int e, float v)
    void addBody(int e)
    boolean hasBody(int e)
    float bodyRadius(int e)
    float bodyMass(int e)
    float bodyRest(int e)
    int bodyStatic(int e)
    void setBodyRadius(int e, float v)
    void setBodyMass(int e, float v)
    void setBodyRest(int e, float v)
    void setBodyStatic(int e, int v)
    void addHealth(int e)
    boolean hasHealth(int e)
    int hp(int e)
    int hpMax(int e)
    void setHp(int e, int v)
    void setHpMax(int e, int v)
    void addTag(int e, String name, int group)
    boolean hasTag(int e)
    String tagNameOf(int e)
    int tagGroupOf(int e)
    void addLife(int e, float max)
    boolean hasLife(int e)
    float lifeT(int e)
    float lifeMax(int e)
    void setLifeT(int e, float v)
    void removePos(int e)
    void removeVel(int e)
    void removeSprite(int e)
    void removeBody(int e)
    void removeHealth(int e)
    void removeTag(int e)
    void removeLife(int e)
    int aliveCount()
    int entities(int[] out)
    int movers(int[] out)
}
```

## Input (`lib/game/input/`)

Keyboard, mouse, touch, gamepad, gesture, action mapping.

### `input/Gamepad.kop`
```kopi
class Gamepad {
    float[] axes;
    float[] axesPrev;
    int[] buttons;
    int[] buttonsPrev;
    float[] triggers;
    float[] triggersPrev;
    int connected;
    Gamepad()
    void connect(int on)
    boolean isConnected()
    void setAxis(int i, float v)
    void setButton(int i, int down)
    void setTrigger(int i, float v)
    void poll()
    float axis(int i)
    float axisDelta(int i)
    boolean button(int i)
    boolean buttonPressed(int i)
    boolean buttonReleased(int i)
    float trigger(int i)
}
```

### `input/GestureRecognizer.kop`
```kopi
class Gesture {
    static int NONE()
    static int TAP()
    static int DOUBLE_TAP()
    static int DRAG()
    static int PINCH()
    static int SWIPE()
    static int LONG_PRESS()
}
class GestureRecognizer {
    int tapMaxMs;
    int doubleTapMs;
    int longPressMs;
    float tapSlop;
    float dragSlop;
    float swipeMinDist;
    int flags;
    float tapX;
    float tapY;
    float doubleTapX;
    float doubleTapY;
    float dragDX;
    float dragDY;
    float pinchScale;
    float pinchCenterX;
    float pinchCenterY;
    float swipeX;
    float swipeY;
    float longPressX;
    float longPressY;
    int[] pointerId;
    float[] lastX;
    float[] lastY;
    int[] downMs;
    int[] dragged;
    int[] longFired;
    int timeMs;
    int lastTapMs;
    float lastTapX;
    float lastTapY;
    int haveLastTap;
    float pinchPrevDist;
    int pinchActive;
    GestureRecognizer()
    static float absf(float v)
    static float dist(float ax, float ay, float bx, float by)
    static float sqrtf2(float x)
    void beginFrame()
    void update(Touch t, int dtMs)
    int firstActive(Touch t)
    int secondActive(Touch t, int after)
    boolean has(int flag)
    int getFlags()
}
```

### `input/InputAction.kop`
```kopi
class InputSource {
    static int NONE()
    static int KEY()
    static int MOUSE_BUTTON()
    static int MOUSE_AXIS()
    static int TOUCH()
    static int GAMEPAD_BUTTON()
    static int GAMEPAD_AXIS()
    static int GAMEPAD_TRIGGER()
}
class InputBinding {
    int source;
    int code;
    float scale;
    float deadzone;
    InputBinding(int src, int c, float sc, float dz)
}
class GamepadButton {
    static int A()
    static int B()
    static int X()
    static int Y()
    static int LB()
    static int RB()
    static int BACK()
    static int START()
    static int GUIDE()
    static int LS()
    static int RS()
    static int DPAD_UP()
    static int DPAD_DOWN()
    static int DPAD_LEFT()
    static int DPAD_RIGHT()
}
class GamepadAxis {
    static int LX()
    static int LY()
    static int RX()
    static int RY()
}
```

### `input/InputManager.kop`
```kopi
class InputManager {
    Keyboard keyboard;
    Mouse mouse;
    Touch touch;
    Gamepad gamepad;
    GestureRecognizer gesture;
    InputMapper mapper;
    InputManager()
    void pollEvents()
    void fixedUpdate(int dtMs)
    void endFrame()
    boolean isActionPressed(String action)
    boolean isActionJustPressed(String action)
    boolean isActionJustReleased(String action)
    float getActionValue(String action)
    Vec2 getAxis(String action)
    boolean bindingDown(String action, int k)
    boolean bindingJustPressed(String action, int k)
    boolean bindingJustReleased(String action, int k)
    float bindingValue(String action, int k)
    float deadzone(float v, float dz)
    Keyboard keys()
    Mouse pointer()
    Touch touches()
    Gamepad pad()
    GestureRecognizer gestures()
    InputMapper bindings()
}
```

### `input/InputMapper.kop`
```kopi
class InputMapper {
    String[] actionName;
    int actionCount;
    int actionCap;
    int[] bAction;
    int[] bSource;
    int[] bCode;
    float[] bScale;
    float[] bDeadzone;
    int bindCount;
    int bindCap;
    InputMapper()
    int findAction(String name)
    int addAction(String name)
    void growActions()
    void growBinds()
    int bindAction(String action, int source, int code, float scale, float deadzone)
    void unbindAction(String action)
    int bindingCount(String action)
    int bindingIndex(String action, int k)
    int bindingSourceAt(String action, int k)
    int bindingCodeAt(String action, int k)
    float bindingScaleAt(String action, int k)
    float bindingDeadzoneAt(String action, int k)
    int getActionCount()
    int getBindCount()
    String actionNameAt(int i)
    void loadKeyboardPreset(String preset)
    void loadGamepadPreset(String preset)
}
```

### `input/Keyboard.kop`
```kopi
class Keyboard {
    int[] keys;
    int[] prev;
    Keyboard()
    void setKey(int code, int down)
    void poll()
    boolean isDown(int code)
    boolean isPressed(int code)
    boolean isReleased(int code)
    void clear()
}
```

### `input/Mouse.kop`
```kopi
class Mouse {
    int[] buttons;
    int[] prev;
    int x;
    int y;
    int px;
    int py;
    int scrollX;
    int scrollY;
    int scrollPrevX;
    int scrollPrevY;
    Mouse()
    void setButton(int btn, int down)
    void setPosition(int nx, int ny)
    void setScroll(int sx, int sy)
    void poll()
    boolean isDown(int btn)
    boolean isPressed(int btn)
    boolean isReleased(int btn)
    int getX()
    int getY()
    int dx()
    int dy()
    int getScrollX()
    int getScrollY()
    int scrollDX()
    int scrollDY()
}
```

### `input/Touch.kop`
```kopi
class Touch {
    int[] ids;
    float[] xs;
    float[] ys;
    float[] startXs;
    float[] startYs;
    int[] state;
    int[] prevState;
    int activeCount;
    Touch()
    int find(int id)
    int allocSlot()
    void onTouch(int action, int id, float px, float py)
    void poll()
    void endFrame()
    int count()
    int slotId(int i)
    float slotX(int i)
    float slotY(int i)
    float slotStartX(int i)
    float slotStartY(int i)
    int slotState(int i)
    int slotPrevState(int i)
    boolean isDown(int id)
    boolean justPressed(int id)
    boolean justReleased(int id)
    float getX(int id)
    float getY(int id)
    float getDX(int id)
    float getDY(int id)
}
```

## Render (`lib/game/render/`)

Render backend (Null/GLES/Vulkan) dan pipeline 2D.

### `render/2d/Camera2D.kop`
```kopi
class Camera2D {
    float x;
    float y;
    float zoom;
    int viewW;
    int viewH;
    float rotation;
    float shakeAmp;
    float shakeTime;
    float shakeX;
    float shakeY;
    Camera2D()
    void setView(int w, int h)
    void setPosition(float px, float py)
    void setZoom(float z)
    void zoomBy(float factor)
    void setRotation(float rad)
    void centerOn(float cx, float cy)
    float screenX(float wx)
    float screenY(float wy)
    float worldX(float sx)
    float worldY(float sy)
    Vec2 worldToScreen(Vec2 p)
    Vec2 screenToWorld(Vec2 p)
    boolean visible(float wx, float wy, float margin)
    void follow(float tx, float ty, float t)
    Rect viewRect()
    boolean visibleRect(Rect r)
    void startShake(float amp, float duration)
    void updateShake(float dt)
    float sinF(float v)
}
```

### `render/2d/Canvas2D.kop`
```kopi
class Canvas2D {
    SpriteBatch batch;
    TextRenderer text;
    int circleSegments;
    int primitives;
    Canvas2D(int cap)
    SpriteBatch getBatch()
    TextRenderer getText()
    void begin()
    int end()
    int rect(float x, float y, float w, float h, int color)
    int outline(float x, float y, float w, float h, float t, int color)
    int line(float x1, float y1, float x2, float y2, float t, int color)
    int circle(float cx, float cy, float r, int color)
    int textOut(String s, float x, float y, int color, float scale)
    int textCentered(String s, float cx, float y, int color, float scale)
    int quadCount()
    int primitiveCount()
    float absF(float v)
    float sqrtF(float x)
    float sinF(float v)
    float cosF(float v)
}
```

### `render/2d/Particle2D.kop`
```kopi
class Particle2D {
    int capacity;
    int count;
    float[] px;
    float[] py;
    float[] vx;
    float[] vy;
    float[] life;
    float[] maxLife;
    float[] size;
    int[] color;
    float gravityX;
    float gravityY;
    float startSize;
    float endSize;
    int startColor;
    int endColor;
    int seed;
    int emitted;
    int killed;
    Particle2D(int cap)
    void setGravity(float gx, float gy)
    void setSizeCurve(float s0, float s1)
    void setColorCurve(int c0, int c1)
    void setSeed(int s)
    int nextRand()
    int emit(float x, float y, int n, float speed, float lifeSec)
    int emitDirectional(float x, float y, int n, float speed, float lifeSec, float angle, float spread)
    void update(float dt)
    void kill(int i)
    int render(SpriteBatch b)
    int lerpColor(int a, int b, float t)
    float sinf(float x)
    float cosf(float x)
    int activeCount()
    int getEmitted()
    int getKilled()
    float particleX(int i)
    float particleY(int i)
    float particleLife(int i)
    float particleSize(int i)
}
```

### `render/2d/Renderer2D.kop`
```kopi
class Renderer2D {
    RenderBackend backend;
    SpriteBatch batch;
    Camera2D camera;
    TextRenderer text;
    TextureAtlas atlas;
    int hasBackend;
    int hasAtlas;
    int frames;
    int frameQuads;
    int frameDrawCalls;
    int frameCulled;
    int spritesDrawn;
    int textDrawn;
    Renderer2D(int cap)
    void attachBackend(RenderBackend b)
    void setAtlas(TextureAtlas a)
    int init()
    void beginFrame(int clearColor)
    void beginScene(Camera2D cam)
    void beginSceneNoCull()
    int drawSprite(Sprite s)
    int drawTexture(int tex, Rect dest, Rect src, int color)
    int drawQuad(float x, float y, float w, float h, int color)
    int drawText(String s, float x, float y, int color, float scale)
    int endScene()
    int endFrame()
    int renderSprite(Sprite s)
    int getFrames()
    int getFrameQuads()
    int getFrameDrawCalls()
    int getFrameCulled()
    int getSpritesDrawn()
    int getTextDrawn()
    SpriteBatch getBatch()
    Camera2D getCamera()
    TextRenderer getText()
}
```

### `render/2d/Sprite.kop`
```kopi
class Sprite {
    int texture;
    float x;
    float y;
    float width;
    float height;
    float u0;
    float v0;
    float u1;
    float v1;
    int color;
    float rotation;
    float originX;
    float originY;
    int layer;
    int flipX;
    int flipY;
    Sprite()
    static Sprite make(int tex, float x, float y, float w, float h)
    static Sprite fromRect(int tex, Rect r)
    void setUv(float u0, float v0, float u1, float v1)
    void setRegion(float u, float v, float uw, float vh)
    void centerOrigin()
    void setColor(int c)
    void setRotation(float rad)
    void setLayer(int l)
    void flipHorizontal()
    void flipVertical()
    Rect bounds()
    boolean contains(float px, float py)
    float centerX()
    float centerY()
    Sprite copy()
}
```

### `render/2d/SpriteBatch.kop`
```kopi
class SpriteBatch {
    float[] qx;
    float[] qy;
    float[] qw;
    float[] qh;
    int[] qcolor;
    int[] qtex;
    float[] qu0;
    float[] qv0;
    float[] qu1;
    float[] qv1;
    float[] qrot;
    float[] qox;
    float[] qoy;
    int quadCount;
    int quadCap;
    int maxQuads;
    float pendU0;
    float pendV0;
    float pendU1;
    float pendV1;
    float pendRot;
    float pendOx;
    float pendOy;
    int batches;
    int totalQuads;
    int flushes;
    int textureSwitches;
    int drawCalls;
    int lastTexture;
    int hasLastTexture;
    int lastFlushed;
    Camera2D camera;
    int hasCamera;
    int culled;
    SpriteBatch(int cap)
    void begin()
    void beginWithCamera(Camera2D cam)
    void endCamera()
    void resetTransform()
    void setUv(float u0, float v0, float u1, float v1)
    void setUvRect(Rect r)
    void setTransform(float rot, float ox, float oy)
    int draw(int tex, float x, float y, float w, float h, int color)
    int drawQuad(float x, float y, float w, float h, int color)
    int drawTexture(int tex, float x, float y, float w, float h, int color)
    int drawRect(int tex, Rect dest, Rect src, int color)
    int drawSprite(Sprite s)
    int end()
    int flush()
    int getQuadCount()
    int getQuadCap()
    int getBatches()
    int getTotalQuads()
    int getFlushes()
    int getTextureSwitches()
    int getDrawCalls()
    int getLastFlushed()
    int getCulled()
    int vertexCount()
    int indexCount()
    float quadX(int i)
    float quadY(int i)
    float quadW(int i)
    float quadH(int i)
    int quadColor(int i)
    int quadTexture(int i)
    float quadU0(int i)
    float quadV0(int i)
    float quadU1(int i)
    float quadV1(int i)
    float quadRotation(int i)
}
```

### `render/2d/TextRenderer.kop`
```kopi
class TextRenderer {
    float charWidth;
    float charHeight;
    float advance;
    float lineHeight;
    int spaceWidth;
    int glyphCount;
    TextRenderer()
    static TextRenderer withMetrics(float cw, float ch, float adv, float lh)
    Vec2 measure(String text, float scale)
    int draw(SpriteBatch b, String text, float x, float y, int color, float scale)
    int drawAligned(SpriteBatch b, String text, float x, float y, int color, float scale, int align)
    float drawWrapped(SpriteBatch b, String text, float x, float y, float maxWidth, int color, float scale)
    Vec2 measureWrapped(String text, float maxWidth, float scale)
    float lineY(float y, int line, float scale)
    int glyphsIn(String text)
}
```

### `render/2d/TextureAtlas.kop`
```kopi
class TextureAtlas {
    int width;
    int height;
    int padding;
    int usedX;
    int usedY;
    int shelfHeight;
    int count;
    int cap;
    String[] names;
    int[] rx;
    int[] ry;
    int[] rw;
    int[] rh;
    TextureAtlas(int w, int h)
    int add(String name, int w, int h)
    void grow()
    int find(String name)
    String nameAt(int id)
    int regionX(int id)
    int regionY(int id)
    int regionW(int id)
    int regionH(int id)
    Rect regionRect(int id)
    float u0(int id)
    float v0(int id)
    float u1(int id)
    float v1(int id)
    int occupancy()
    int regionCount()
}
```

### `render/2d/TileMap.kop`
```kopi
class TileMap {
    int width;
    int height;
    int tileW;
    int tileH;
    int layers;
    int chunkSize;
    int[] tiles;
    int rendered;
    int culled;
    int chunkCulled;
    int chunkTotal;
    TextureAtlas atlas;
    int hasAtlas;
    TileMap(int w, int h, int tw, int th, int layerCount)
    void setAtlas(TextureAtlas a)
    int indexOf(int layer, int x, int y)
    int setTile(int layer, int x, int y, int tileId)
    int getTile(int layer, int x, int y)
    void clear()
    int fillLayer(int layer, int tileId)
    int nonEmptyCount()
    int render(SpriteBatch batch, Camera2D cam)
    int getRendered()
    int getCulled()
    int getChunkCulled()
    int getChunkTotal()
}
```

### `render/backend/BackendFactory.kop`
```kopi
class BackendFactory {
    static int idFor(String name)
    static RenderBackend create(String name, int w, int h)
    static String nameOf(int id)
    static boolean known(String name)
}
```

### `render/backend/GLESBackend.kop`
```kopi
class GLESBackend {
    RenderBackend core;
    int major;
    int minor;
    String vendor;
    int maxTextureSize;
    int blendEnabled;
    int depthTest;
    int programCount;
    int drawElementsCalls;
    int boundTexture;
    GLESBackend(int w, int h)
    static String name()
    int init()
    int shutdown()
    int isInit()
    int width()
    int height()
    boolean supportsInstancing()
    int setVersion(int maj, int min)
    int setVendor(String v)
    int setMaxTextureSize(int n)
    int enableBlend(int on)
    int enableDepthTest(int on)
    boolean isBlendEnabled()
    boolean checkShader(String src)
    int createProgram(String vert, String frag)
    int clear(int rgba)
    int drawRect(int x, int y, int w, int h, int rgba)
    int drawCircle(int cx, int cy, int r, int rgba)
    int drawLine(int x1, int y1, int x2, int y2, int rgba)
    int drawText(int x, int y, String text, int rgba)
    int createTexture(int w, int h)
    int createBuffer(int usage, int size)
    int bindTexture(int t)
    int drawElements(int program, int vb, int ib, int count)
    int present()
    int getDrawElementsCalls()
    int getProgramCount()
    int getDrawCount()
}
```

### `render/backend/NullBackend.kop`
```kopi
class NullBackend {
    RenderBackend core;
    int[] cmds;
    int[] arg0;
    int[] arg1;
    int[] arg2;
    int[] arg3;
    int cmdCount;
    int cmdCap;
    int dropped;
    NullBackend(int w, int h)
    static String name()
    int init()
    int shutdown()
    int width()
    int height()
    int isInit()
    int clear(int rgba)
    int drawRect(int x, int y, int w, int h, int rgba)
    int drawCircle(int cx, int cy, int radius, int rgba)
    int drawLine(int x1, int y1, int x2, int y2, int rgba)
    int drawText(int x, int y, String text, int rgba)
    int present()
    int createPipeline(String vert, String frag)
    int draw(int pipeline, int vcount, int instances)
    int drawIndexed(int pipeline, int vb, int ib, int count)
    int createTexture(int w, int h)
    int createBuffer(int usage, int size)
    void record(int code, int a, int b, int c, int d)
    int commandCount()
    int commandAt(int i)
    int argAt(int i, int k)
    int capture(int idx, int[] out)
    int getDropped()
}
```

### `render/backend/RenderBackend.kop`
```kopi
class RenderConfig {
    int width;
    int height;
    int vsync;
    int fullscreen;
    int samples;
    String title;
    RenderConfig()
}
class RenderBackend {
    static int NULL_BACKEND()
    static int GLES()
    static int VULKAN()
    static int BAD_BACKEND()
    static int FMT_RGBA8()
    static int FMT_RGBA4444()
    static int FMT_R8()
    static int USAGE_VERTEX()
    static int USAGE_INDEX()
    static int USAGE_UNIFORM()
    int id;
    int width;
    int height;
    int initialized;
    int frameNo;
    int clearColor;
    float clearDepth;
    int clearStencil;
    int drawCount;
    int vertexCount;
    int indexCount;
    int[] frameLog;
    int frameLogCount;
    int vpX;
    int vpY;
    int vpW;
    int vpH;
    int scX;
    int scY;
    int scW;
    int scH;
    int scissorOn;
    int[] pipeAlive;
    int[] pipeNative;
    int pipeCount;
    int pipeCap;
    int boundPipeline;
    int[] bufAlive;
    int[] bufSize;
    int[] bufUsage;
    int[] bufNative;
    int bufCount;
    int bufCap;
    int[] texAlive;
    int[] texW;
    int[] texH;
    int[] texFmt;
    int[] texNative;
    int texCount;
    int texCap;
    int[] dslAlive;
    int dslCount;
    int dslCap;
    int[] poolAlive;
    int[] poolSets;
    int poolCount;
    int poolCap;
    int[] setAlive;
    int[] setPool;
    int[] setLayout;
    int setCount;
    int setCap;
    int presentCount;
    int waitIdleCount;
    int shaderCompiles;
    int frameBegun;
    int nativeReady;
    RenderBackend(int backendId)
    static RenderBackend make(int backendId, RenderConfig cfg)
    int init()
    int shutdown()
    int isInit()
    int beginFrame()
    int endFrame()
    int present()
    int waitIdle()
    int setViewport(int x, int y, int w, int h)
    int setScissor(int x, int y, int w, int h)
    int disableScissor()
    int clear(int rgba)
    int clearEx(int rgba, float depth, int stencil)
    int drawRect(int x, int y, int w, int h, int rgba)
    int drawCircle(int cx, int cy, int r, int rgba)
    int drawLine(int x1, int y1, int x2, int y2, int rgba)
    int drawText(int x, int y, String text, int rgba)
    int createPipeline(String vertShader, String fragShader, int layout)
    int destroyPipeline(int p)
    int bindPipeline(int p)
    int getBoundPipeline()
    boolean pipeValid(int p)
    void growPipelines()
    int createBuffer(int usage, int size)
    int destroyBuffer(int b)
    int updateBuffer(int b, int offset, int[] data)
    int bufferSize(int b)
    boolean bufValid(int b)
    void growBuffers()
    int createTexture(int w, int h, int fmt)
    int destroyTexture(int t)
    int updateTexture(int t, int[] data, int w, int h)
    int textureWidth(int t)
    int textureHeight(int t)
    int textureFormat(int t)
    boolean texValid(int t)
    void growTextures()
    int createDescriptorSetLayout(int bindingCount)
    int createDescriptorPool(int maxSets)
    int allocateDescriptorSet(int pool, int layout)
    int updateDescriptorSet(int set, int[] writes)
    int freeDescriptorSet(int set)
    void growLayouts()
    void growPools()
    void growSets()
    int drawIndexed(int pipeline, int vb, int ib, int count, int instances)
    int draw(int pipeline, int vcount, int instances, int firstVertex, int firstInstance)
    int getDrawCount()
    int getFrameNo()
    int getClearColor()
    int getVertexCount()
    int getIndexCount()
    int getPresentCount()
    int getWaitIdleCount()
    int getShaderCompiles()
    int pipelineCount()
    int bufferCount()
    int textureCount()
    int liveResources()
    int lastDraw(int[] out)
    void logDraw(int code, int p1, int p2, int p3, int p4, int color)
}
```

### `render/backend/VulkanBackend.kop`
```kopi
class VulkanBackend {
    RenderBackend core;
    int deviceReady;
    String deviceName;
    int apiMajor;
    int apiMinor;
    int validation;
    int swapchainW;
    int swapchainH;
    int imageIndex;
    int framesInFlight;
    int submitted;
    int pipelineCreated;
    int shaderReloads;
    VulkanBackend(int w, int h)
    static String name()
    int init()
    int shutdown()
    int isInit()
    int width()
    int height()
    int setDevice(String name, int validationOn)
    int setApiVersion(int maj, int min)
    boolean supportsCompute()
    int createSwapchain(int w, int h)
    int acquireNextImage()
    int submit()
    int createPipeline(String vertSpirv, String fragSpirv)
    int reloadPipeline(int oldPipeline, String vertSpirv, String fragSpirv)
    int clear(int rgba)
    int drawIndexed(int pipeline, int vb, int ib, int count, int instances)
    int draw(int pipeline, int vcount, int instances)
    int present()
    int getDrawCount()
    int getSubmitted()
    int getPipelineCreated()
    int getShaderReloads()
    int getValidation()
}
```

## Physics (`lib/game/physics/`)

Fisika 2D: body, collider, broad/narrow phase, solver, joint.

### `physics/2d/Body2D.kop`
```kopi
class BodyType {
    static int STATIC()
    static int KINEMATIC()
    static int DYNAMIC()
}
class Body2D {
    int type;
    Vec2 position;
    float rotation;
    Vec2 velocity;
    float angularVelocity;
    Vec2 force;
    float torque;
    float mass;
    float invMass;
    float inertia;
    float invInertia;
    float linearDamping;
    float angularDamping;
    float gravityScale;
    float restitution;
    float friction;
    int shape;
    float radius;
    float halfW;
    float halfH;
    float[] polyX;
    float[] polyY;
    int polyCount;
    int isBullet;
    int isSleeping;
    float sleepThreshold;
    int group;
    int mask;
    Body2D()
    static int SHAPE_CIRCLE()
    static int SHAPE_BOX()
    static int SHAPE_POLYGON()
    static int SHAPE_CAPSULE()
    static Body2D circle(float x, float y, float r, float m)
    static Body2D box(float x, float y, float hw, float hh, float m)
    static Body2D capsule(float x, float y, float hw, float hh, float m)
    static Body2D polygon(float x, float y, float[] vx, float[] vy, int n, float m)
    void setMass(float m)
    void setStatic()
    void setDynamic(float m)
    void setKinematic()
    void setRotation(float rad)
    void setVelocity(float vx, float vy)
    void setAngularVelocity(float w)
    void setRestitution(float e)
    void setFriction(float f)
    void setGravityScale(float g)
    void setBullet(int on)
    void setGroup(int g)
    void setMask(int m)
    void applyForce(float fx, float fy)
    void applyTorque(float t)
    void applyImpulse(float ix, float iy)
    void applyAngularImpulse(float j)
    void applyImpulseAt(float ix, float iy, float px, float py)
    Vec2 worldPoint(float lx, float ly)
    Vec2 localPoint(float wx, float wy)
    Vec2 worldVector(float lx, float ly)
    float kineticEnergy()
}
```

### `physics/2d/BoxCollider2D.kop`
```kopi
class BoxCollider2D {
    static Collider2D make(float halfW, float halfH)
    static void project(float px, float py, float angle, float hw, float hh, float nx, float ny, float[] out)
    static boolean sat(float[] poseA, float[] sizeA, float[] poseB, float[] sizeB, float[] out)
    static void contactPoint(float ax, float ay, float bx, float by, float nx, float ny, float pen, float[] out)
}
```

### `physics/2d/BroadPhase.kop`
```kopi
class BroadPhase {
    int[] pairA;
    int[] pairB;
    int pairCount;
    int pairCap;
    int tests;
    int hits;
    int lastSorted;
    BroadPhase(int cap)
    void clear()
    int update(int n, float[] minX, float[] minY, float[] maxX, float[] maxY, int[] group, int[] mask)
    void addPair(int a, int b)
    void grow()
    int getPairCount()
    int getTests()
    int getHits()
    int pairFirst(int i)
    int pairSecond(int i)
}
```

### `physics/2d/CapsuleCollider2D.kop`
```kopi
class CapsuleCollider2D {
    static Collider2D make(float halfW, float radius)
    static float pointSegmentDist(float px, float py, float hw)
    static boolean contains(float px, float py, float hw, float radius)
}
```

### `physics/2d/CircleCollider2D.kop`
```kopi
class CircleCollider2D {
    static Collider2D make(float radius)
    static boolean overlaps(float ax, float ay, float ar, float bx, float by, float br)
    static float penetration(float ax, float ay, float ar, float bx, float by, float br)
    static void normal(float ax, float ay, float bx, float by, float[] out)
}
```

### `physics/2d/Collider2D.kop`
```kopi
class Collider2D {
    int shape;
    float radius;
    float halfW;
    float halfH;
    float[] vx;
    float[] vy;
    int vertexCount;
    float offsetX;
    float offsetY;
    int sensor;
    float density;
    Collider2D()
    static Collider2D circle(float r)
    static Collider2D box(float hw, float hh)
    static Collider2D capsule(float hw, float hh)
    static Collider2D polygon(float[] xs, float[] ys, int n)
    void setOffset(float ox, float oy)
    void setSensor(int on)
    void setDensity(float d)
    float area()
    float massFor(float density)
    float inertiaFor(float mass)
    void worldAabb(float px, float py, float angle, float[] out)
    void worldVertex(int i, float px, float py, float angle, float[] out)
    boolean containsPoint(float px, float py, float bx, float by, float angle)
}
```

### `physics/2d/Contact2D.kop`
```kopi
class Contact2D {
    int a;
    int b;
    float normalX;
    float normalY;
    float penetration;
    float pointX;
    float pointY;
    float restitution;
    float friction;
    float normalImpulse;
    float tangentImpulse;
    float relVX;
    float relVY;
    int touching;
    Contact2D()
    void reset()
    void setBodies(int ia, int ib)
    void setNormal(float nx, float ny)
    void setPoint(float px, float py)
    void setPenetration(float p)
    void setTouching(int t)
    boolean isTouching()
    float normalVelocity(float vax, float vay, float vbx, float vby)
}
```

### `physics/2d/DistanceJoint2D.kop`
```kopi
class DistanceJoint2D {
    static Joint2D make(int a, int b, float restLength)
    static Joint2D makeAt(int a, int b, float ax, float ay, float bx, float by, float restLength)
    static float distance(float ax, float ay, float bx, float by)
}
```

### `physics/2d/Joint2D.kop`
```kopi
class Joint2D {
    int type;
    int bodyA;
    int bodyB;
    float anchorAX;
    float anchorAY;
    float anchorBX;
    float anchorBY;
    float restLength;
    float stiffness;
    float damping;
    float axisX;
    float axisY;
    float motorSpeed;
    float maxMotorForce;
    int enableMotor;
    int enableLimit;
    float lowerLimit;
    float upperLimit;
    Joint2D()
}
```

### `physics/2d/JointType.kop`
```kopi
class JointType {
    static int DISTANCE()
    static int REVOLUTE()
    static int PRISMATIC()
    static int MOTOR()
}
```

### `physics/2d/Math2D.kop`
```kopi
class Math2D {
    static float PI()
    static float TAU()
    static float abs(float v)
    static float min(float a, float b)
    static float max(float a, float b)
    static float clamp(float v, float lo, float hi)
    static float sqrt(float x)
    static float sin(float v)
    static float cos(float v)
    static float tan(float v)
    static float atan2(float y, float x)
    static float wrapAngle(float a)
    static float lerp(float a, float b, float t)
    static float distSq(float ax, float ay, float bx, float by)
}
```

### `physics/2d/MotorJoint2D.kop`
```kopi
class MotorJoint2D {
    static Joint2D make(int a, int b, float speed, float maxForce)
    static Joint2D withLimit(int a, int b, float speed, float maxForce, float lower, float upper)
}
```

### `physics/2d/NarrowPhase.kop`
```kopi
class NarrowPhase {
    static void project(Shape2D s, float nx, float ny, float[] out)
    static boolean sat(Shape2D a, Shape2D b, float[] out)
    static boolean circlePoly(Shape2D a, Shape2D b, float[] out)
    static boolean collide(Contact2D c, Shape2D a, Shape2D b)
}
```

### `physics/2d/Physics2D.kop`
```kopi
class Physics2D {
    int iterations;
    int collisionCount;
    Physics2D()
    void step(World w, float dt, float gravityY)
    void collideAll(World w, int[] buf, int n)
    void collide(World w, int a, int b)
    static float sqrtf(float x)
    static float minf(float a, float b)
}
```

### `physics/2d/PhysicsWorld2D.kop`
```kopi
class PhysicsWorld2D {
    Vec2 gravity;
    Solver2D solver;
    BroadPhase broad;
    Contact2D scratch;
    Shape2D sa;
    Shape2D sb;
    int velocityIterations;
    int positionIterations;
    int subStepping;
    int seed;
    int cap;
    int slotCount;
    int liveCount;
    int[] alive;
    int[] freeList;
    int freeCount;
    int[] btype;
    float[] bpx;
    float[] bpy;
    float[] brota;
    float[] bvx;
    float[] bvy;
    float[] bav;
    float[] bfx;
    float[] bfy;
    float[] btorque;
    float[] bmass;
    float[] binvmass;
    float[] binertia;
    float[] binvinertia;
    float[] bld;
    float[] bad;
    float[] bgs;
    float[] brest;
    float[] bfric;
    int[] bshape;
    float[] brad;
    float[] bhw;
    float[] bhh;
    float[] bpolyX;
    float[] bpolyY;
    int[] bpolyN;
    int[] bbullet;
    int[] bsleep;
    float[] bsleepT;
    int[] bgroup;
    int[] bmask;
    float[] aminX;
    float[] aminY;
    float[] amaxX;
    float[] amaxY;
    int[] compactId;
    int[] compactGroup;
    int[] compactMask;
    float[] camX;
    float[] camY;
    float[] caxX;
    float[] caxY;
    int compactN;
    float[] pvx;
    float[] pvy;
    int contactCount;
    int contactCap;
    int[] cA;
    int[] cB;
    float[] cnx;
    float[] cny;
    float[] cpen;
    float[] cpx;
    float[] cpy;
    float[] cjn;
    float[] cjt;
    float[] crest;
    float[] cfric;
    float[] cbias;
    int jointCount;
    int jointCap;
    int[] jType;
    int[] jA;
    int[] jB;
    float[] jAnchAX;
    float[] jAnchAY;
    float[] jAnchBX;
    float[] jAnchBY;
    float[] jRest;
    float[] jStiff;
    float[] jDamp;
    float[] jAxisX;
    float[] jAxisY;
    float[] jMotorSpeed;
    float[] jMaxForce;
    int[] jEnableMotor;
    int steps;
    int pairsTested;
    int contactsFound;
    int sleepingCount;
    int jointSolved;
    PhysicsWorld2D()
    void setGravity(float gx, float gy)
    void setIterations(int vel, int pos)
    void setSeed(int s)
    int getSeed()
    void setSubStepping(int on)
    void grow()
    int[] growI(int[] a, int nc)
    float[] growF(float[] a, int nc)
    int allocSlot()
    int addBody(Body2D b)
    int addCircle(float x, float y, float r, float mass)
    int addBox(float x, float y, float hw, float hh, float mass)
    int addStaticBox(float x, float y, float hw, float hh)
    int addPolygon(float x, float y, float[] vx, float[] vy, int n, float mass)
    int removeBody(int id)
    boolean aliveAt(int id)
    int bodyCount()
    int slotCapacity()
    int slotCountNow()
    void syncBody(Body2D b, int id)
    float x(int id)
    float y(int id)
    float angle(int id)
    float vx(int id)
    float vy(int id)
    float angularVelocity(int id)
    float mass(int id)
    float radius(int id)
    int shapeOf(int id)
    int typeOf(int id)
    boolean isSleeping(int id)
    void setPosition(int id, float px, float py)
    void setVelocity(int id, float vx, float vy)
    void setAngularVelocity(int id, float w)
    void setRotation(int id, float rad)
    void setRestitution(int id, float e)
    void setFriction(int id, float f)
    void setGravityScale(int id, float g)
    void setBullet(int id, int on)
    void setGroup(int id, int g)
    void setMask(int id, int m)
    void applyForceTo(int id, float fx, float fy)
    void applyTorqueTo(int id, float t)
    void applyImpulseTo(int id, float ix, float iy)
    void wake(int id)
    int addJoint(Joint2D j)
    void growJoints()
    int removeJoint(int idx)
    int jointCountNow()
    void fillShape(Shape2D s, int id)
    void computeAabb(int id)
    void step(float dt)
    void integrateForces(float dt)
    void buildContacts()
    void wakePair(int a, int b)
    void addContact(Contact2D c)
    void growContacts()
    void solveContacts(float dt)
    void solveOneContact(int i, float dt)
    void applyImpulsePair(int a, int b, float ix, float iy)
    void integratePositions(float dt)
    void correctPositions()
    void solveJoints(float dt)
    void solveOneJoint(int i, float dt)
    void updateSleep(float dt)
    int queryAABB(Rect r, int[] out)
    int rayCast(float ox, float oy, float dx, float dy, float maxDist, float[] out)
    float rayOne(int id, float ox, float oy, float ux, float uy, float maxT)
    int getContactCount()
    int getPairsTested()
    int getContactsFound()
    int getSteps()
    int getSleepingCount()
    int getJointSolved()
    int getBroadPairCount()
    float contactNormalX(int i)
    float contactNormalY(int i)
    float contactPenetration(int i)
    int contactBodyA(int i)
    int contactBodyB(int i)
}
```

### `physics/2d/PolygonCollider2D.kop`
```kopi
class PolygonCollider2D {
    static Collider2D make(float[] xs, float[] ys, int n)
    static Collider2D regular(int sides, float radius)
    static void edgeNormal(Collider2D c, int i, float[] out)
}
```

### `physics/2d/PrismaticJoint2D.kop`
```kopi
class PrismaticJoint2D {
    static Joint2D make(int a, int b, float axisX, float axisY)
    static Joint2D withLimit(int a, int b, float axisX, float axisY, float lower, float upper)
}
```

### `physics/2d/RevoluteJoint2D.kop`
```kopi
class RevoluteJoint2D {
    static Joint2D make(int a, int b, float lax, float lay, float lbx, float lby)
    static Joint2D centered(int a, int b)
    static Joint2D withLimit(int a, int b, float lax, float lay, float lbx, float lby, float lower, float upper)
}
```

### `physics/2d/Shape2D.kop`
```kopi
class Shape2D {
    int kind;
    float x;
    float y;
    float radius;
    float[] wx;
    float[] wy;
    int n;
    Shape2D()
    void setCircle(float cx, float cy, float r)
    void setPoly(float cx, float cy, float angle, float[] vx, float[] vy, int count)
    void setBox(float cx, float cy, float angle, float hw, float hh)
}
```

### `physics/2d/Solver2D.kop`
```kopi
class Solver2D {
    int velocityIterations;
    int positionIterations;
    float baumgarte;
    float slop;
    float restitutionThreshold;
    int contactsSolved;
    int impulsesApplied;
    Solver2D()
    void setIterations(int vel, int pos)
    static float effectiveMass(float invMassSum, float raCn, float rbCn, float invIa, float invIb)
    static float normalImpulse(float relV, float invMassSum, float restitution)
    static float frictionImpulse(float relV, float invMassSum, float normalImpulse, float friction)
    float positionCorrection(float penetration, float invMassSum)
    boolean shouldSleep(float vx, float vy, float w, float threshold)
}
```

## UI (`lib/game/ui/`)

Widget tree, layout flex/grid/absolute, fokus, tema.

### `ui/AbsoluteLayout.kop`
```kopi
class AbsoluteLayout {
    static void arrange(Widget c)
    static void applyTo(Widget c)
}
```

### `ui/Button.kop`
```kopi
class Button {
    static Widget make(String label)
    static Widget makeSized(String label, float wd, float ht)
    static boolean isClicked(Widget w)
    static boolean consumeClick(Widget w)
    static void press(Widget w)
    static void release(Widget w, boolean inside)
    static void activate(Widget w)
    static int clickCount(Widget w)
}
```

### `ui/Container.kop`
```kopi
class Container {
    Widget widget;
    Container(Widget w)
    static Container make()
    static Container of(Widget w)
    Widget node()
    void add(Widget c)
    void remove(Widget c)
    int count()
    Widget at(int i)
    void clear()
    void setDirection(int d)
    void setGap(float g)
}
```

### `ui/FlexLayout.kop`
```kopi
class FlexLayout {
    int direction;
    int justifyContent;
    int alignItems;
    int alignContent;
    float gap;
    boolean wrap;
    FlexLayout()
    static FlexLayout row()
    static FlexLayout column()
    void applyTo(Widget c)
    static boolean isRow(Widget c)
    static float mainPref(Widget ch, boolean row)
    static float mainMargin(Widget ch, boolean row)
    static float crossMargin(Widget ch, boolean row)
    static float crossPref(Widget ch, boolean row)
    static void arrange(Widget c)
    static void placeLine(Widget c, int[] vis, int s, int e, float availMain, float availCross)
    static void placeLineAt(Widget c, int[] vis, int s, int e, float availMain, float availCross, float yCross, float xCross)
    static void setMain(Widget ch, boolean row, float v)
}
```

### `ui/FocusManager.kop`
```kopi
class FocusManager {
    static int TAB()
    static int ENTER()
    static int ESC()
    static int LEFT()
    static int UP()
    static int RIGHT()
    static int DOWN()
    static int DIR_UP()
    static int DIR_RIGHT()
    static int DIR_DOWN()
    static int DIR_LEFT()
    Widget root;
    Widget current;
    Widget miss;
    int tabCount;
    FocusManager()
    void setRoot(Widget r)
    Widget sentinel()
    Widget focused()
    boolean hasFocus()
    void clearFocus()
    boolean focus(Widget w)
    static Widget nextOf(Widget root, Widget n)
    static int countFocus(Widget root)
    static Widget nthFocus(Widget root, int idx, Widget miss)
    static int indexOfFocus(Widget root, Widget target)
    int count()
    Widget first()
    Widget next()
    Widget prev()
    Widget findDir(int dir)
    boolean handleKey(int key)
    boolean handleGamepad(Gamepad gp)
}
```

### `ui/GridLayout.kop`
```kopi
class GridLayout {
    int columns;
    float gap;
    float rowHeight;
    GridLayout()
    void applyTo(Widget c)
    static void arrange(Widget c)
}
```

### `ui/Image.kop`
```kopi
class Image {
    static Widget make(int imageId, float wd, float ht)
    static void setImage(Widget w, int id)
    static int imageOf(Widget w)
    static void fit(Widget w, float availW, float availH)
}
```

### `ui/InputField.kop`
```kopi
class InputField {
    static String chars()
    static Widget make(String placeholder, int maxLen)
    static void focus(Widget w)
    static void blur(Widget w)
    static boolean typeChar(Widget w, int c)
    static boolean backspace(Widget w)
    static void clear(Widget w)
    static void submit(Widget w)
    static boolean submitted(Widget w)
    static int length(Widget w)
}
```

### `ui/Layout.kop`
```kopi
class Layout {
    static int FLEX()
    static int GRID()
    static int ABSOLUTE()
    static float clampf(float v, float lo, float hi)
    static void arrange(Widget w)
    static void apply(Widget root)
    static float maxChildW(Widget w)
    static float maxChildH(Widget w)
}
```

### `ui/ListView.kop`
```kopi
class ListView {
    static Widget make(float wd, float ht)
    static Widget addItem(Widget list, String label)
    static int itemCount(Widget list)
    static Widget itemAt(Widget list, int i)
    static void select(Widget list, int i)
    static int selected(Widget list)
    static String selectedLabel(Widget list)
    static void scrollBy(Widget list, float dy)
}
```

### `ui/Navigation.kop`
```kopi
class Navigation {
    FocusManager manager;
    Navigation()
    void setRoot(Widget r)
    Widget focused()
    boolean hasFocus()
    void clear()
    Widget move(int dir)
    boolean focus(Widget w)
    Widget next()
    boolean activate()
    boolean handleKey(int key)
    boolean handleGamepad(Gamepad gp)
}
```

### `ui/ScrollView.kop`
```kopi
class ScrollView {
    static Widget make(float wd, float ht)
    static void setContent(Widget w, float cw, float ch)
    static void scrollBy(Widget w, float dx, float dy)
    static void clampScroll(Widget w)
    static void pinch(Widget w, float factor)
    static float scrollRatio(Widget w)
    static boolean atBottom(Widget w)
}
```

### `ui/Slider.kop`
```kopi
class Slider {
    static float clampf(float v, float lo, float hi)
    static Widget make(float lo, float hi, float initial)
    static void setRange(Widget w, float lo, float hi)
    static void setStep(Widget w, float s)
    static float snap(Widget w, float v)
    static void setValue(Widget w, float v)
    static float value(Widget w)
    static float normalized(Widget w)
    static float thumbSize(Widget w)
    static void dragTo(Widget w, float px)
    static void nudge(Widget w, float delta)
    static void inc(Widget w)
    static void dec(Widget w)
    static float thumbX(Widget w)
}
```

### `ui/TextWidget.kop`
```kopi
class TextWidget {
    static Widget make(String s)
    static Widget makeSized(String s, float wd, float ht)
    static void setText(Widget w, String s)
    static void setColor(Widget w, int c)
    static float textWidth(Widget w)
}
```

### `ui/Theme.kop`
```kopi
class Theme {
    static int DARK()
    static int LIGHT()
    static int CUSTOM()
    int mode;
    int bg;
    int panel;
    int text;
    int textDim;
    int accent;
    int accentText;
    int border;
    int buttonBg;
    int buttonHover;
    int inputBg;
    int track;
    int fill;
    int scrollbar;
    float fontSize;
    float smallFont;
    float titleFont;
    Theme()
    static Theme dark()
    static Theme light()
    void setAccent(int c)
    void setFonts(float normal, float small, float title)
    void style(Widget w)
    void apply(Widget w)
    int colorFor(int kind)
}
```

### `ui/Toggle.kop`
```kopi
class Toggle {
    static Widget make(String label, boolean on)
    static boolean isOn(Widget w)
    static void setOn(Widget w, boolean on)
    static boolean toggle(Widget w)
    static boolean click(Widget w)
    static int knobX(Widget w)
}
```

### `ui/Tooltip.kop`
```kopi
class Tooltip {
    static Widget make(String text)
    static void attach(Widget target, String text)
    static void detach(Widget target)
    static void setDelay(Widget target, float d)
    static void hover(Widget target, float dt)
    static boolean shouldShow(Widget target)
    static void place(Widget tip, float px, float py)
    static void hide(Widget tip)
    static float progress(Widget target)
}
```

### `ui/UIEvent.kop`
```kopi
class UIEvent {
    static int TOUCH_DOWN()
    static int TOUCH_UP()
    static int TOUCH_MOVE()
    static int KEY_DOWN()
    static int KEY_UP()
    static int SCROLL()
    int kind;
    float x;
    float y;
    float dx;
    float dy;
    int key;
    int button;
    int pointerId;
    int consumed;
    UIEvent()
    static UIEvent touch(int kind, float x, float y)
    static UIEvent move(float x, float y, float dx, float dy)
    static UIEvent key(int kind, int code)
    static UIEvent scroll(float x, float y, float dy)
    void consume()
    boolean isConsumed()
}
```

### `ui/UIManager.kop`
```kopi
class UIManager {
    Widget root;
    Widget miss;
    Widget hovered;
    Widget pressed;
    Navigation nav;
    UIRenderer renderer;
    Theme theme;
    RenderBackend backend;
    float time;
    int drawCount;
    UIManager()
    void init(RenderBackend b)
    void setTheme(Theme t)
    Theme getTheme()
    void setRoot(Widget w)
    Widget getRoot()
    void relayout()
    void update(float dt)
    void render()
    int present()
    int getDrawCount()
    UIRenderer getRenderer()
    Navigation navigation()
    Widget hit(float x, float y)
    Widget hoveredWidget()
    Widget pressedWidget()
    boolean onTouch(UIEvent e)
    boolean onKey(UIEvent e)
    boolean onGamepad(Gamepad gp)
    Widget focused()
}
```

### `ui/UIRenderer.kop`
```kopi
class UIRenderer {
    static int CMD_RECT()
    static int CMD_TEXT()
    int cap;
    int count;
    int[] ckind;
    float[] cx;
    float[] cy;
    float[] cw;
    float[] ch;
    int[] ccolor;
    String[] ctext;
    float[] cfont;
    UIRenderer()
    void reset()
    void grow()
    void addRect(float x, float y, float w, float h, int color)
    void addText(float x, float y, String text, int color, float font)
    void addBorder(float x, float y, float w, float h, int color, float t)
    int commandCount()
    int kindAt(int i)
    float xAt(int i)
    float yAt(int i)
    float wAt(int i)
    float hAt(int i)
    int colorAt(int i)
    String textAt(int i)
    float fontAt(int i)
    int rectCount()
    int textCount()
    void drawNode(Widget w, float ox, float oy)
    void draw(Widget root)
    int flush(RenderBackend b)
}
```

### `ui/Widget.kop`
```kopi
class Widget {
    static int PANEL()
    static int BUTTON()
    static int TEXT()
    static int IMAGE()
    static int INPUT()
    static int SCROLL()
    static int LIST()
    static int SLIDER()
    static int TOGGLE()
    static int TOOLTIP()
    static int LAYOUT_FLEX()
    static int LAYOUT_GRID()
    static int LAYOUT_ABSOLUTE()
    int kind;
    int id;
    String name;
    float x;
    float y;
    float width;
    float height;
    float minWidth;
    float minHeight;
    float maxWidth;
    float maxHeight;
    float marginL;
    float marginT;
    float marginR;
    float marginB;
    float paddingL;
    float paddingT;
    float paddingR;
    float paddingB;
    float flexGrow;
    float flexShrink;
    float flexBasis;
    float flexMain;
    int alignSelf;
    boolean visible;
    boolean enabled;
    boolean focusable;
    boolean focused;
    boolean hovered;
    boolean pressed;
    int clicked;
    int clickCount;
    Widget parent;
    Widget firstChild;
    Widget lastChild;
    Widget nextSibling;
    int childCount;
    float lx;
    float ly;
    float lw;
    float lh;
    int layoutKind;
    int flexDirection;
    int justifyContent;
    int alignItems;
    float gap;
    boolean wrap;
    int gridColumns;
    String text;
    int textColor;
    int bgColor;
    int borderColor;
    float fontSize;
    int imageId;
    float value;
    float minValue;
    float maxValue;
    float stepValue;
    int maxLen;
    int checked;
    float scrollX;
    float scrollY;
    float contentW;
    float contentH;
    float zoom;
    int selectedIndex;
    String tooltip;
    float tooltipDelay;
    float tooltipTimer;
    Widget()
    static Widget make(int kind)
    void setSize(float w, float h)
    void setPos(float px, float py)
    void setMargin(float l, float t, float r, float b)
    void setPadding(float l, float t, float r, float b)
    void setFlex(float grow, float shrink, float basis)
    void setLayout(int mode)
    void setFlexDirection(int d)
    void setJustify(int j)
    void setAlign(int a)
    void setGap(float g)
    void setWrap(boolean on)
    void setGrid(int cols)
    void setText(String s)
    void setColors(int fg, int bg, int border)
    void setFontSize(float s)
    void show()
    void hide()
    void setEnabled(boolean on)
    void addChild(Widget c)
    void removeChild(Widget c)
    void clearChildren()
    int indexOfChild(Widget c)
    Widget childAt(int i)
    float absX()
    float absY()
    float centerX()
    float centerY()
    boolean containsPoint(float px, float py)
    boolean canFocus()
    Widget findHit(float px, float py, Widget miss)
    void press()
    void release(boolean inside)
    boolean takeClick()
}
```

## Animation (`lib/game/animation/`)

Clip, state machine, blend tree, skeletal, tween, timeline.

### `animation/AnimationClip.kop`
```kopi
class AnimationClip {
    static int POS_X()
    static int POS_Y()
    static int ROT()
    static int SCALE_X()
    static int SCALE_Y()
    static int FLOAT()
    static int COLOR_R()
    static int COLOR_G()
    static int COLOR_B()
    static int COLOR_A()
    String name;
    float duration;
    float frameRate;
    int trackCount;
    int trackCap;
    int[] trackKind;
    int[] trackStart;
    int[] trackN;
    int keyCount;
    int keyCap;
    float[] keyTime;
    float[] keyValue;
    int eventCount;
    int eventCap;
    float[] evtTime;
    String[] evtName;
    AnimationClip()
    static AnimationClip make(String name, float duration)
    void growTracks()
    void growKeys()
    void growEvents()
    int findTrack(int kind)
    int addTrack(int kind)
    int trackCountOf()
    int keyCountOf()
    int kindOfTrack(int t)
    int keysOfTrack(int t)
    void addKey(int track, float time, float value)
    float sampleTrack(int track, float time)
    float sample(int kind, float time)
    float sampleLoop(int kind, float time)
    void addEvent(String name, float time)
    int getEventCount()
    String eventNameAt(int i)
    float eventTimeAt(int i)
    int eventsBetween(float t0, float t1)
    int firstEventBetween(float t0, float t1)
}
```

### `animation/AnimationState.kop`
```kopi
class AnimationState {
    String name;
    AnimationClip clip;
    int hasClip;
    float speed;
    float time;
    float weight;
    boolean loop;
    boolean enabled;
    AnimationState next;
    AnimationState()
    static AnimationState make(String name, AnimationClip clip)
    float duration()
    void reset()
    void advance(float dt)
    float normalized()
    boolean finished()
    float sample(int kind)
}
```

### `animation/AnimationSystem.kop`
```kopi
class AnimationSystem {
    Animator aHead;
    Tween tHead;
    Timeline lHead;
    int animatorCount;
    int tweenCount;
    int timelineCount;
    float time;
    int frameCount;
    AnimationSystem()
    void addAnimator(Animator a)
    void addTween(Tween t)
    void addTimeline(Timeline tl)
    int getAnimatorCount()
    int getTweenCount()
    int getTimelineCount()
    int getFrameCount()
    int update(float dt)
    int removeFinishedTweens()
    int activeTweens()
}
```

### `animation/AnimationTransition.kop`
```kopi
class AnimationTransition {
    static int GREATER()
    static int LESS()
    static int EQUAL()
    static int NOT_EQUAL()
    static int TRIGGER()
    static int BOOL_TRUE()
    static int BOOL_FALSE()
    static int ALWAYS()
    String from;
    String to;
    String param;
    int mode;
    float threshold;
    float duration;
    int hasExitTime;
    float exitTime;
    int priority;
    AnimationTransition next;
    AnimationTransition()
    static AnimationTransition make(String from, String to, int mode, String param, float threshold)
    static AnimationTransition trigger(String from, String to, String param)
    void setExitTime(float t)
    void setBlend(float d)
    boolean matches(String curState, String pname, float pval, float curNorm)
}
```

### `animation/Animator.kop`
```kopi
class Animator {
    String name;
    float speed;
    int playing;
    AnimationState head;
    AnimationState current;
    AnimationState previous;
    int stateCount;
    AnimationTransition thead;
    int transitionCount;
    int paramCount;
    int paramCap;
    String[] paramNames;
    float[] paramValues;
    int triggerCount;
    int triggerCap;
    String[] triggerNames;
    int[] triggerOn;
    float blendDuration;
    float blendTime;
    int blending;
    Animator next;
    Animator()
    AnimationState findState(String n)
    void addState(String n, AnimationClip clip)
    int getStateCount()
    String currentName()
    float currentTime()
    float normalizedTime()
    boolean isPlaying()
    void play(String n)
    void crossFade(String n, float d)
    void stop()
    float blendWeight()
    float sample(int kind)
    int findParam(String n)
    void ensureParam(String n)
    void setFloat(String n, float v)
    float getFloat(String n)
    void setBool(String n, boolean v)
    boolean getBool(String n)
    int getParamCount()
    int findTrigger(String n)
    void setTrigger(String n)
    boolean triggerActive(String n)
    void resetTrigger(String n)
    int getTriggerCount()
    void addTransition(AnimationTransition t)
    int getTransitionCount()
    float paramFor(String pname)
    AnimationTransition pickTransition()
    void update(float dt)
}
```

### `animation/BlendTree.kop`
```kopi
class BlendNode {
    AnimationClip clip;
    float threshold;
    int hasClip;
    BlendNode next;
    BlendNode()
    static BlendNode make(AnimationClip c, float t)
}
class BlendTree {
    String param;
    BlendNode head;
    int nodeCount;
    BlendTree()
    void add(AnimationClip clip, float threshold)
    int count()
    float sample(int kind, float p)
    float weightAt(float p)
}
```

### `animation/MorphTarget.kop`
```kopi
class MorphTarget {
    int count;
    int cap;
    String[] names;
    float[] weights;
    float[] targets;
    MorphTarget()
    int indexOf(String n)
    int add(String n)
    void setWeight(String n, float w)
    float weight(String n)
    float target(String n)
    void update(float dt, float speed)
    boolean settled()
    int getCount()
    String nameAt(int i)
    float blend(String n, float base, float morphed)
}
```

### `animation/SkeletalAnimation.kop`
```kopi
class SkeletalAnimation {
    int boneCount;
    int boneCap;
    int[] parent;
    float[] bx;
    float[] by;
    float[] baseRot;
    float[] rot;
    float[] wx;
    float[] wy;
    float[] wrot;
    int keyCount;
    int keyCap;
    int[] keyBone;
    float[] keyTime;
    float[] keyRot;
    int[] boneKeyStart;
    int[] boneKeyN;
    float time;
    float speed;
    float duration;
    boolean loop;
    int frameCount;
    SkeletalAnimation()
    static SkeletalAnimation make(int bones)
    void growBones()
    int addBone(int p)
    int getBoneCount()
    int getFrameCount()
    void setBoneOffset(int bone, float x, float y)
    void setBoneRotation(int bone, float a)
    void growKeys()
    void addKey(int bone, float t, float angle)
    float sampleBone(int bone, float t)
    void applyPose()
    void update(float dt)
    float boneWorldX(int i)
    float boneWorldY(int i)
    float boneWorldRot(int i)
}
```

### `animation/Timeline.kop`
```kopi
class Timeline {
    String name;
    float duration;
    float time;
    float speed;
    boolean loop;
    int playing;
    int frameCount;
    Timeline next;
    int trackCount;
    int trackCap;
    int[] trackKind;
    int[] trackStart;
    int[] trackN;
    int keyCount;
    int keyCap;
    float[] keyTime;
    float[] keyValue;
    int markerCount;
    int markerCap;
    String[] markerName;
    float[] markerTime;
    int[] markerFired;
    Timeline()
    static Timeline make(String n, float d)
    int findTrack(int kind)
    int addTrack(int kind)
    void addKey(int track, float t, float v)
    float sampleTrack(int track, float t)
    float sample(int kind, float t)
    void addMarker(String n, float t)
    int getMarkerCount()
    String markerNameAt(int i)
    boolean markerFired(int i)
    void play()
    void stop()
    void reset()
    float progress()
    int fireRange(float a, float b)
    void rearm()
    int update(float dt)
}
```

### `animation/Tween.kop`
```kopi
class Tween {
    static int LINEAR()
    static int IN_QUAD()
    static int OUT_QUAD()
    static int IN_OUT_QUAD()
    static int IN_CUBIC()
    static int OUT_CUBIC()
    static int IN_OUT_CUBIC()
    static int IN_SINE()
    static int OUT_SINE()
    static int IN_OUT_SINE()
    static int OUT_BACK()
    static int OUT_BOUNCE()
    static int OUT_ELASTIC()
    float from;
    float to;
    float duration;
    float elapsed;
    float delay;
    float value;
    int easing;
    boolean loop;
    boolean pingPong;
    int dir;
    int playing;
    int done;
    int started;
    int loopCount;
    Tween next;
    Tween()
    static Tween make(float from, float to, float duration)
    static Tween fromTo(float from, float to, float duration)
    void setEasing(int e)
    void setDelay(float d)
    void setLoop(boolean on)
    void setPingPong(boolean on)
    void chain(Tween t)
    void reset()
    float current()
    float progress()
    boolean isDone()
    int getLoopCount()
    void update(float dt)
    void finish()
    static float ease(int kind, float t)
    static float exp(float x)
    static float pow2(float x)
}
```

## Audio (`lib/game/audio/`)

Clip, listener, source, mixer, music, backend, engine.

### `audio/Audio.kop`
```kopi
class Audio {
    static int VERSION()
}
```

### `audio/AudioClip.kop`
```kopi
class AudioClip {
    String name;
    int channels;
    int sampleRate;
    int frames;
    float[] samples;
    float volume;
    AudioClip()
    static AudioClip make(String n, int ch, int rate, int frameCount)
    float duration()
    int sampleCount()
    void setSample(int frame, int ch, float v)
    float sample(int frame, int ch)
    float peak()
    float rms()
    void normalize()
    void gain(float g)
    void fadeIn(float seconds)
    void fadeOut(float seconds)
    void clear()
    AudioClip copy()
}
```

### `audio/AudioEngine.kop`
```kopi
class AudioEngine {
    AudioBackend backend;
    float masterVolume;
    Mixer mixer;
    AudioListener listener;
    Music music;
    int initialized;
    int voiceCap;
    int voiceCount;
    int[] vAlive;
    int[] vSource;
    int[] vGroup;
    float[] vVolume;
    float[] vPitch;
    int[] vLoop;
    int bufferTotal;
    int voiceSeq;
    AudioEngine()
    int init(String backendName)
    int shutdown()
    boolean isInit()
    AudioBackend getBackend()
    Music getMusic()
    Mixer getMixer()
    AudioListener getListener()
    void setMasterVolume(float v)
    float getMasterVolume()
    int groupFor(String name)
    int allocVoice()
    int playSound(AudioClip clip, float volume, float pitch, boolean loop)
    int playSoundGroup(AudioClip clip, float volume, float pitch, boolean loop, String group)
    int playSoundObj(Sound s)
    int playSource(AudioSource s)
    void stopVoice(int v)
    int activeVoices()
    int activeBackendVoices()
    void setVoiceVolume(int v, float vol)
    float voiceVolume(int v)
    void setVoicePosition(int v, float x, float y, float z)
    float voiceGain(int v)
    void setListenerPosition(float x, float y, float z)
    void setListenerOrientation(float fx0, float fy0, float fz0, float ux0, float uy0, float uz0)
    void playMusic(AudioClip clip, float volume, boolean loop)
    void stopMusic(float fade)
    void update(float dt)
    int getBufferTotal()
}
```

### `audio/AudioListener.kop`
```kopi
class AudioListener {
    float x;
    float y;
    float z;
    float fx;
    float fy;
    float fz;
    float ux;
    float uy;
    float uz;
    float masterVolume;
    AudioListener()
    void setPosition(float px, float py, float pz)
    void setForward(float px, float py, float pz)
    void setUp(float px, float py, float pz)
    void setOrientation(float fx0, float fy0, float fz0, float ux0, float uy0, float uz0)
    float distanceTo(float px, float py, float pz)
    float distanceTo2D(float px, float py)
    float gainAt(float px, float py, float pz, float minD, float maxD)
    float gainInverse(float px, float py, float pz, float refDist)
}
```

### `audio/AudioSource.kop`
```kopi
class AudioSource {
    int sourceId;
    int hasSource;
    AudioClip clip;
    int hasClip;
    float x;
    float y;
    float z;
    float volume;
    float pitch;
    float minDist;
    float maxDist;
    int loop;
    int playing;
    int paused;
    int group;
    AudioSource()
    static AudioSource make(AudioClip c)
    void attach(int id)
    void setPosition(float px, float py, float pz)
    void setRange(float mn, float mx)
    void setVolume(float v)
    void setPitch(float p)
    void setLoop(boolean on)
    void setGroup(int g)
    float attenuation(AudioListener l)
    float effectiveVolume(AudioListener l)
    void stop()
    void pause()
    void resume()
    boolean isPlaying()
}
```

### `audio/Mixer.kop`
```kopi
class MixerGroup {
    String name;
    float volume;
    int muted;
    MixerGroup next;
    MixerGroup()
    static MixerGroup make(String n, float v)
}
class Mixer {
    MixerGroup head;
    int groupCount;
    float master;
    Mixer()
    void addGroup(String n, float v)
    MixerGroup find(String n)
    boolean has(String n)
    void setVolume(String n, float v)
    float volume(String n)
    void setMute(String n, boolean on)
    boolean muted(String n)
    float effective(String n)
    int count()
    String nameAt(int i)
}
```

### `audio/Music.kop`
```kopi
class Music {
    AudioClip current;
    AudioClip next;
    int hasCurrent;
    int hasNext;
    int sourceId;
    int nextSourceId;
    float volume;
    float targetVolume;
    float fadeSpeed;
    float fadeTime;
    int playing;
    int crossfading;
    boolean loop;
    String name;
    Music()
    void play(AudioClip c, float vol, boolean lp)
    void stop(float fade)
    void crossFadeTo(AudioClip c, float dur)
    void setVolume(float v)
    void update(float dt)
    float currentVolume()
    String currentName()
    boolean isPlaying()
    boolean isCrossfading()
}
```

### `audio/Sound.kop`
```kopi
class Sound {
    String name;
    AudioClip clip;
    int hasClip;
    int sourceId;
    float volume;
    float pitch;
    float x;
    float y;
    float z;
    float minDist;
    float maxDist;
    boolean loop;
    int playing;
    int paused;
    int group;
    Sound()
    static Sound make(String n, AudioClip c)
    void setSource(int id)
    void setVolume(float v)
    void setPitch(float p)
    void setPosition(float px, float py, float pz)
    void setRange(float mn, float mx)
    void setLoop(boolean on)
    void setGroup(int g)
    boolean isPlaying()
    void stop()
    void pause()
    void resume()
    float duration()
    float gainAt(AudioListener l)
    float effectiveVolume(AudioListener l)
}
```

### `audio/backend/AudioBackend.kop`
```kopi
class AudioBackend {
    static int NULL_BACKEND()
    static int OPENSL()
    static int OPENAL()
    static int BAD_BACKEND()
    int backendId;
    int initialized;
    int sampleRate;
    int channels;
    int maxVoices;
    int bufferCap;
    int bufferCount;
    int[] bufAlive;
    int[] bufChannels;
    int[] bufRate;
    int[] bufFrames;
    int[] bufNative;
    int sourceCap;
    int sourceCount;
    int[] srcAlive;
    int[] srcBuffer;
    int[] srcLoop;
    int[] srcNative;
    float[] srcVolume;
    float[] srcPitch;
    float[] srcX;
    float[] srcY;
    float[] srcZ;
    int playCount;
    int stopCount;
    int activeVoices;
    int nativeReady;
    float masterVolume;
    float listenerX;
    float listenerY;
    float listenerZ;
    AudioBackend()
    static AudioBackend make(int id)
    int id()
    int init()
    int shutdown()
    int isInit()
    void growBuffers()
    int createBuffer(int ch, int rate, int frames)
    int bufferChannels(int b)
    int bufferRate(int b)
    int bufferFrames(int b)
    int getBufferCount()
    int play(int buffer, float volume, float pitch, int loop)
    int stop(int source)
    int stopAll()
    int setVolume(int source, float v)
    int setPitch(int source, float p)
    int setSourcePos(int source, float x, float y, float z)
    int setListener(float x, float y, float z, float fx, float fy, float fz)
    int getActiveVoices()
    int getPlayCount()
    int getStopCount()
    int getMaxVoices()
    boolean sourceAlive(int s)
    float sourceVolume(int s)
    float sourcePitch(int s)
    float distanceGain(float x, float y, float z, float minD, float maxD)
}
```

### `audio/backend/NullAudioBackend.kop`
```kopi
class NullAudioBackend {
    AudioBackend core;
    int cmdCap;
    int cmdCount;
    int[] cmds;
    int[] arg0;
    int[] arg1;
    int[] arg2;
    int[] arg3;
    int dropped;
    NullAudioBackend()
    void record(int code, int a, int b, int c, int d)
    int init()
    int shutdown()
    int createBuffer(int ch, int rate, int frames)
    int play(int buffer, float volume, float pitch, int loop)
    int stop(int source)
    int setListener(float x, float y, float z, float fx, float fy, float fz)
    int commandCount()
    int commandAt(int i)
    int argAt(int i, int k)
    int getActiveVoices()
    int getBufferCount()
}
```

### `audio/backend/OpenALBackend.kop`
```kopi
class OpenALBackend {
    AudioBackend core;
    OpenALBackend()
    int init()
    int shutdown()
    int createBuffer(int ch, int rate, int frames)
    int play(int buffer, float volume, float pitch, int loop)
    int stop(int source)
    int setListener(float x, float y, float z, float fx, float fy, float fz)
    int getActiveVoices()
    int getBufferCount()
    int getPlayCount()
    String name()
}
```

### `audio/backend/OpenSLBackend.kop`
```kopi
class OpenSLBackend {
    AudioBackend core;
    OpenSLBackend()
    int init()
    int shutdown()
    int createBuffer(int ch, int rate, int frames)
    int play(int buffer, float volume, float pitch, int loop)
    int stop(int source)
    int setListener(float x, float y, float z, float fx, float fy, float fz)
    int getActiveVoices()
    int getBufferCount()
    int getPlayCount()
    String name()
}
```

## Scene & Asset (`lib/game/scene/`)

Scene graph, prefab, serialisasi, asset manager/loader.

### `scene/AssetManager.kop`
```kopi
class LoaderEntry {
    String ext;
    int kind;
    LoaderEntry next;
    LoaderEntry()
    static LoaderEntry make(String ext, int kind)
}
class AssetJob {
    int id;
    String path;
    float progress;
    float duration;
    int done;
    int assetId;
    AssetJob next;
    AssetJob()
    static AssetJob make(int id, String path, float duration)
}
class AssetManager {
    static int UNKNOWN()
    static int TEXT()
    static int BINARY()
    static int IMAGE()
    static int AUDIO()
    static int SCENE()
    AssetRef head;
    LoaderEntry lhead;
    AssetJob jhead;
    int assetCount;
    int nextAssetId;
    int jobCount;
    int nextJobId;
    int totalBytes;
    int loadCalls;
    AssetManager()
    String extOf(String path)
    void registerLoader(String ext, int kind)
    int kindFor(String path)
    int loaderCount()
    AssetRef findRef(String path)
    void appendRef(AssetRef r)
    void unlinkRef(AssetRef target)
    int load(String path)
    int acquire(String path)
    int release(String path)
    int refCount(String path)
    int unload(String path)
    int unloadUnused()
    boolean has(String path)
    boolean isLoaded(String path)
    int idOf(String path)
    int kindOf(String path)
    int bytesOf(String path)
    String textOf(String path)
    int count()
    int getTotalBytes()
    int getLoadCalls()
    String pathAt(int idx)
    AssetJob findJob(int id)
    int loadAsync(String path)
    int loadAsyncTimed(String path, float duration)
    float asyncProgress(int id)
    boolean asyncDone(int id)
    int asyncAsset(int id)
    int pendingJobs()
    int completedJobs()
    int updateAsync(float dt)
}
```

### `scene/AssetRef.kop`
```kopi
class AssetRef {
    int id;
    String path;
    int kind;
    int refCount;
    int loaded;
    int bytes;
    String text;
    AssetRef next;
    AssetRef()
    static AssetRef make(int id, String path, int kind)
    boolean isLoaded()
    void acquire()
    int release()
    void free()
}
```

### `scene/Prefab.kop`
```kopi
class Prefab {
    String name;
    int hasPos;
    float px;
    float py;
    int hasSprite;
    int spriteLayer;
    int spriteColor;
    float sw;
    float sh;
    int hasBody;
    float radius;
    float mass;
    float rest;
    int bodyStatic;
    int hasHealth;
    int hp;
    int hpMax;
    int hasTag;
    String tagName;
    int tagGroup;
    Prefab()
    static Prefab make(String n)
    Prefab copy()
    void setPos(float x, float y)
    void setSprite(int layer, int color, float w, float h)
    void setSpriteColor(int color)
    void setBody(float r, float m, float e, boolean isStatic)
    void setHealth(int cur, int max)
    void setTag(String n, int group)
    void overrideTag(String n)
    int instantiate(World w)
    int instantiateAt(World w, float dx, float dy)
}
```

### `scene/Scene.kop`
```kopi
class Scene {
    String name;
    World world;
    PhysicsWorld2D physics;
    int hasPhysics;
    Widget uiRoot;
    int hasUI;
    int[] entities;
    int entityCount;
    boolean loaded;
    int loadCount;
    int unloadCount;
    Scene next;
    int[] bodyMap;
    int bodyMapCap;
    int bodyCount;
    Scene()
    static Scene make(String n)
    void ensureEntityCap(int need)
    int indexOf(int e)
    int addEntity(int e)
    int removeEntity(int e)
    int entityAt(int i)
    int count()
    int findEntity(String n)
    int[] getEntitiesWithTag(String tag)
    void enablePhysics()
    void setGravity(float x, float y)
    void ensureBodyMap(int e)
    int attachPhysics(int e)
    int bodyOf(int e)
    int physicsBodyCount()
    void stepPhysics(float dt)
    void setUIRoot(Widget w)
    Widget getUIRoot()
    boolean hasUIRoot()
    void onLoad()
    void onUnload()
    boolean isLoaded()
    int getLoadCount()
    int getUnloadCount()
}
```

### `scene/SceneLoader.kop`
```kopi
class SceneLoader {
    static int saveFile(Scene s, String path)
    static int loadFile(Scene s, String path)
    static int loadFrom(Scene s, AssetManager am, String path)
    static int loadNamed(SceneManager sm, String sceneName, String path)
    static int spawn(Scene s, Prefab p)
    static int spawnAt(Scene s, Prefab p, float x, float y)
    static int spawnMany(Scene s, Prefab p, int n, float stepX)
}
```

### `scene/SceneManager.kop`
```kopi
class SceneManager {
    Scene head;
    Scene active;
    int sceneCount;
    SceneManager()
    Scene find(String n)
    Scene add(Scene s)
    Scene create(String n)
    boolean has(String n)
    int count()
    Scene activeScene()
    String activeName()
    boolean hasActive()
    Scene load(String n)
    void unloadActive()
    int remove(String n)
    void update(float dt)
    String nameAt(int i)
}
```

### `scene/Serialization.kop`
```kopi
class Serialization {
    static int[] numI(int v)
    static int[] numF(float v)
    static int[] saveEntity(World w, int e)
    static String saveScene(Scene s)
    static int loadEntity(World w, int[] eo)
    static int loadScene(Scene s, String text)
    static String saveEntities(World w, int[] ids, int n)
}
```

## Utils (`lib/game/utils/`)

Color, profiler, debug draw, console.

### `utils/Color.kop`
```kopi
class Color {
    static int rgb(int r, int g, int b)
    static int rgba(int r, int g, int b, int a)
    static int red(int c)
    static int green(int c)
    static int blue(int c)
    static int alpha(int c)
    static int withAlpha(int c, int a)
    static int lerp(int a, int b, float t)
    static int c_white()
    static int c_black()
    static int c_red()
    static int c_green()
    static int c_blue()
    static int c_yellow()
    static int c_cyan()
    static int c_magenta()
    static int c_gray()
    static int c_lightGray()
    static int c_darkGray()
    static int c_orange()
    static int transparent()
}
```

---

## Konvensi
- Kopi tidak punya `null`, `var`, inheritance, interface, overloading,
  method chaining, maupun array-of-class. Semua koleksi objek memakai
  linked list (`firstChild`/`nextSibling`, `head`/`next`) atau resource id
  `int` 1-based (SOA).
- Field class tidak boleh punya inisialisasi di deklarasi; nilai diisi di
  constructor. Static field adalah konstanta immutable, jadi state mutable
  selalu berupa field instance.
- Panggilan method pada field/hasil method tidak didukung
  (`this.batch.begin()`); simpan ke variabel lokal dulu.
- `!x.field` tidak didukung; tulis `x.field == false`.
- Nama class tidak boleh sama dengan nama file modul lain
  (`TextWidget`, `NullAudioBackend`, `SpriteComp` adalah hasil rename).
- `json` adalah keyword bahasa (literal `json {...}`), jangan dipakai
  sebagai nama variabel.

---

## Net.* Builtins (Android VM)

> Indeks 80-119 disediakan untuk game engine. Lihat `vm-android/vm_ops_net_android.inc`.

| Index | Builtin | Signature |
|-------|---------|-----------|
| 80 | `vkInit` | `Net.vkInit(surface: Object) -> int` |
| 81 | `vkCreatePipeline` | `Net.vkCreatePipeline(vertSpirv: String, fragSpirv: String, layout: int) -> int` |
| 82 | `vkDrawIndexed` | `Net.vkDrawIndexed(pipeline, vb, ib, count, instances: int)` |
| 83 | `vkCreateBuffer` | `Net.vkCreateBuffer(usage, size: int, data: int[]) -> int` |
| 84 | `vkUpdateBuffer` | `Net.vkUpdateBuffer(buffer, offset: int, data: int[])` |
| 85 | `vkCreateTexture` | `Net.vkCreateTexture(width, height, format: int, data: int[]) -> int` |
| 86 | `vkSetViewport` | `Net.vkSetViewport(x, y, w, h: int)` |
| 87 | `vkPresent` | `Net.vkPresent()` |
| 90 | `audioCreateBuffer` | `Net.audioCreateBuffer(channels, sampleRate: int, pcm: int[]) -> int` |
| 91 | `audioPlay` | `Net.audioPlay(bufferId: int, volume, pitch: float, loop: boolean) -> int` |
| 92 | `audioStop` | `Net.audioStop(sourceId: int)` |
| 93 | `audioSetListener` | `Net.audioSetListener(x, y, z, fx, fy, fz: float)` |
| 94 | `audioSetSourcePos` | `Net.audioSetSourcePos(sourceId: int, x, y, z: float)` |
| 100 | `injectTouch` | `Net.injectTouch(action, pointerId: int, x, y: float, timestamp: long)` |
| 101 | `injectKey` | `Net.injectKey(keyCode, action: int)` |
| 102 | `injectGamepad` | `Net.injectGamepad(deviceId, button: int, value: float)` |
| 110 | `assetOpen` | `Net.assetOpen(path: String) -> int` |
| 111 | `assetRead` | `Net.assetRead(fd: int, buf: int[], len: int) -> int` |
| 112 | `assetClose` | `Net.assetClose(fd: int)` |
| 113 | `assetSize` | `Net.assetSize(path: String) -> int` |

---

## Version History

| Version | Date | Changes |
|---------|------|---------|
| 0.1.0-dev | 2026 | Fase 1-11 (core, math, ecs, input, render, physics, ui, animation, audio, scene) |
