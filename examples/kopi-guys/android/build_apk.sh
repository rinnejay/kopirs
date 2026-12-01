#!/bin/sh
# build_apk.sh — bangun APK Kopi Guys 3D.
#
# Memakai ulang scaffolding + SDK + keystore dari project lain di repo ini
# (../../android dan ../../android3d). TIDAK mengunduh Android SDK.
#
# Hasil: android/dist/KopiGuys3D-1.0.apk
set -e

cd "$(dirname "$0")"
APP="$PWD"                       # kopi-guys/android
PROJ="$(cd .. && pwd)"            # kopi-guys
ROOT="$(cd ../../.. && pwd)"      # ~/kopi
SDK="$ROOT/android/sdk"
JAR="$SDK/android.jar"
KS="$ROOT/android/debug.keystore"
BUILD="$APP/build"
DIST="$APP/dist"
VER="1.0"

need() { command -v "$1" >/dev/null 2>&1 || { echo "butuh $1 di PATH" >&2; exit 1; }; }
need aapt; need javac; need zipalign; need apksigner; need python3

# dx tidak selalu ada di PATH (mis. Debian menaruhnya di build-tools).
DX="$(command -v dx 2>/dev/null || true)"
if [ -z "$DX" ]; then
    DX="$(dirname "$(readlink -f "$(command -v aapt)")")/dx"
fi
[ -x "$DX" ] || { echo "butuh dx — tidak ditemukan di PATH atau build-tools" >&2; exit 1; }

[ -f "$JAR" ] || { echo "android.jar tidak ada di $JAR" >&2; exit 1; }
[ -f "$KS" ] || { echo "debug.keystore tidak ada di $KS" >&2; exit 1; }
[ -x "$ROOT/bin/kopicc" ] || { echo "kopicc belum dibuild (jalankan make di $ROOT)" >&2; exit 1; }

echo "→ kompilasi bytecode Kopi Guys"
mkdir -p "$APP/app/assets"
( cd "$PROJ" && "$ROOT/bin/kopicc" src/Main.kop -t vm -o "$APP/app/assets/kopi_guys.kbc" )

echo "→ salin aset banner map"
rm -rf "$APP/app/assets/maps"
mkdir -p "$APP/app/assets/maps"
( cd "$PROJ" && cp assets/maps/*.rgba "$APP/app/assets/maps/" )
( cd "$PROJ" && cp assets/maps/*.png "$APP/app/assets/maps/" )

echo "→ bangun libkopivm.so (JNI + EGL/GLES)"
mkdir -p "$APP/jniLibs/arm64-v8a"
SO="$APP/jniLibs/arm64-v8a/libkopivm.so"

# Cari cross-compiler Android (NDK/Termux). Di host x86_64 tanpa NDK,
# pakai .so ARM64 yang sudah dibangun agar APK tetap bisa dibuat.
CC_ANDROID="${ANDROID_CC:-}"
if [ -z "$CC_ANDROID" ] && command -v aarch64-linux-android-clang >/dev/null 2>&1; then
    CC_ANDROID=aarch64-linux-android-clang
fi
if [ -z "$CC_ANDROID" ] && [ -n "$ANDROID_NDK_HOME" ]; then
    for c in "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/aarch64-linux-android24-clang \
             "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/aarch64-linux-android*-clang; do
        [ -x "$c" ] && { CC_ANDROID="$c"; break; }
    done
fi

if [ -n "$CC_ANDROID" ]; then
    "$CC_ANDROID" -O2 -std=c11 -fPIC -shared -DANDROID_VM=1 \
        -I "$ROOT/src" -I "$ROOT/vm" -I "$ROOT/vm-android" -I "$ROOT/vm-android/jni" \
        -o "$SO" \
        "$ROOT/vm/kopivm.c" "$ROOT/vm-android/kopivm_android.c" \
        "$ROOT/vm-android/jni/kopivm_jni.c" \
        -Wl,-z,max-page-size=16384 \
        -lm -ldl -llog -landroid
elif [ -f "$SO" ]; then
    echo "  (cross-compiler Android tidak tersedia — memakai $SO yang sudah ada)"
else
    echo "butuh cross-compiler Android (NDK) atau libkopivm.so ARM64 yang sudah dibangun" >&2
    exit 1
fi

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
"$DX" --dex --output="$BUILD/dex/classes.dex" "$BUILD/classes"
python3 "$ROOT/android/tools/addzip.py" "$BUILD/base.apk" \
    "$BUILD/dex/classes.dex" classes.dex

echo "→ jniLibs ke APK"
python3 "$ROOT/android/tools/addzip.py" "$BUILD/base.apk" \
    "$APP/jniLibs/arm64-v8a/libkopivm.so" lib/arm64-v8a/libkopivm.so

echo "→ zipalign"
zipalign -f 4 "$BUILD/base.apk" "$BUILD/aligned.apk"

echo "→ tanda tangan"
apksigner sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
    --out "$DIST/KopiGuys3D-$VER.apk" "$BUILD/aligned.apk"
apksigner verify --verbose "$DIST/KopiGuys3D-$VER.apk" | sed -n '1,6p'

echo "→ verifikasi isi APK"
aapt dump badging "$DIST/KopiGuys3D-$VER.apk" | sed -n '1,3p'
unzip -l "$DIST/KopiGuys3D-$VER.apk" | grep -E 'assets/kopi_guys.kbc|lib/arm64-v8a/libkopivm.so|classes.dex'

ls -lh "$DIST/KopiGuys3D-$VER.apk"
echo "✓ APK: $DIST/KopiGuys3D-$VER.apk"

DL="/storage/emulated/0/Download"
if [ -d "$DL" ] && [ -w "$DL" ]; then
    cp -f "$DIST/KopiGuys3D-$VER.apk" "$DL/KopiGuys3D-$VER.apk" \
        && echo "✓ disalin ke $DL/KopiGuys3D-$VER.apk"
fi
