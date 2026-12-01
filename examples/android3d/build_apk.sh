#!/bin/sh
# build_apk.sh — bangun APK Kopi 3D (game balap Kopi Racing).
#
# Hasil: android3d/dist/Kopi3D-1.0.apk
# Memakai ulang ../android/sdk/android.jar (tidak mengunduh SDK).
set -e

cd "$(dirname "$0")"
APP="$PWD"
ROOT="$(cd .. && pwd)"
SDK="$ROOT/android/sdk"
JAR="$SDK/android.jar"
BUILD="$APP/build"
DIST="$APP/dist"
VER="1.0"

need() { command -v "$1" >/dev/null 2>&1 || { echo "butuh $1 di PATH" >&2; exit 1; }; }
need aapt; need javac; need dx; need zipalign; need apksigner
need python3; need clang

[ -f "$JAR" ] || { echo "android.jar tidak ada di $JAR" >&2; exit 1; }

echo "→ kompilasi bytecode Kopi"
if [ -x "$ROOT/bin/kopicc" ]; then
    ( cd "$ROOT" && KOPPATH=lib ./bin/kopicc android3d/src/Racing.kop -t vm \
        -o android3d/app/assets/viewer.kbc )
else
    [ -f "$APP/app/assets/viewer.kbc" ] || { echo "kopicc tidak ada" >&2; exit 1; }
fi

echo "→ validasi shader saat build (GLSL ES, glslangValidator)"
python3 "$ROOT/tools/check_shaders.py" "$ROOT/lib" "$ROOT/android3d/src"

echo "→ atlas font TTF (bakar ulang bila TTF sistem tersedia)"
mkdir -p "$APP/app/assets/fonts"
FONT="${KOPI_FONT:-/system/fonts/RobotoStatic-Regular.ttf}"
if [ -f "$FONT" ]; then
    python3 "$ROOT/tools/bake_font.py" "$FONT" \
        "$APP/app/assets/fonts/ui.kfa" 48
elif [ -f "$APP/app/assets/fonts/ui.kfa" ]; then
    echo "   (memakai ui.kfa yang sudah ada)"
else
    echo "   ui.kfa tidak ada — APK memakai font bitmap 5x7" >&2
fi

echo "→ paket model KCM (geometri + tekstur, tanpa parse teks)"
python3 "$ROOT/tools/pack_kcm.py" \
    "$APP/app/assets/models/sedan-sports.obj" \
    "$APP/app/assets/models/sedan-sports.kcm"

echo "→ bangun libkopivm.so (JNI + EGL/GLES)"
mkdir -p "$APP/jniLibs/arm64-v8a"
clang -O2 -std=c11 -fPIC -shared -DANDROID_VM=1 \
    -I "$ROOT/src" -I "$ROOT/vm" -I "$ROOT/vm-android" -I "$ROOT/vm-android/jni" \
    -o "$APP/jniLibs/arm64-v8a/libkopivm.so" \
    "$ROOT/vm/kopivm.c" "$ROOT/vm-android/kopivm_android.c" \
    "$ROOT/vm-android/jni/kopivm_jni.c" \
    -Wl,-z,max-page-size=16384 \
    -lpthread -lm -ldl -llog -landroid

echo "→ ikon"
python3 "$APP/tools/gen_icon.py" "$APP/app/res"

echo "→ bersihkan build lama"
rm -rf "$BUILD" "$DIST"
mkdir -p "$BUILD/classes" "$BUILD/dex" "$BUILD/gen" "$DIST"

echo "→ aapt package (manifest + res + assets)"
aapt package -f -M "$APP/app/AndroidManifest.xml" \
    -S "$APP/app/res" -A "$APP/app/assets" \
    -I "$JAR" -F "$BUILD/base.apk" -J "$BUILD/gen"

echo "→ javac"
javac -nowarn -source 8 -target 8 -bootclasspath "$JAR" \
    -d "$BUILD/classes" $(find "$APP/app/src" -name '*.java')

echo "→ dx → classes.dex"
dx --dex --output="$BUILD/dex/classes.dex" "$BUILD/classes"
python3 "$ROOT/android/tools/addzip.py" "$BUILD/base.apk" \
    "$BUILD/dex/classes.dex" classes.dex

echo "→ jniLibs ke APK"
python3 "$ROOT/android/tools/addzip.py" "$BUILD/base.apk" \
    "$APP/jniLibs/arm64-v8a/libkopivm.so" lib/arm64-v8a/libkopivm.so

echo "→ zipalign"
zipalign -f 4 "$BUILD/base.apk" "$BUILD/aligned.apk"

KS="$ROOT/android/debug.keystore"
if [ ! -f "$KS" ]; then
    KS="$APP/debug.keystore"
    if [ ! -f "$KS" ]; then
        echo "→ buat debug keystore"
        keytool -genkeypair -keystore "$KS" -alias kopi -storepass android \
            -keypass android -keyalg RSA -keysize 2048 -validity 10000 \
            -dname "CN=Kopi 3D, O=Rinnejay, C=ID" >/dev/null 2>&1
    fi
fi

echo "→ tanda tangan"
apksigner sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
    --out "$DIST/Kopi3D-$VER.apk" "$BUILD/aligned.apk"
apksigner verify --verbose "$DIST/Kopi3D-$VER.apk" | sed -n '1,6p'

ls -lh "$DIST/Kopi3D-$VER.apk"
echo "✓ APK: $DIST/Kopi3D-$VER.apk"

DL="/storage/emulated/0/Download"
if [ -d "$DL" ] && [ -w "$DL" ]; then
    cp -f "$DIST/Kopi3D-$VER.apk" "$DL/Kopi3D-$VER.apk" \
        && echo "✓ disalin ke $DL/Kopi3D-$VER.apk"
fi
