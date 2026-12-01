#!/bin/sh
# build_appimage.sh — bangun AppImage Linux x86_64 untuk Kopi Guys 3D.
#
# Memakai VM Linux (kopivm) + bytecode portabel (.kbc). Semua artefak build
# disimpan di ./build/appimage/ (bukan /tmp).
#
# Hasil: build/KopiGuys3D-<ver>-x86_64.AppImage
set -e

cd "$(dirname "$0")"
PROJ="$PWD"
ROOT="$(cd ../.. && pwd)"          # ~/kopi
BUILD="$PROJ/build/appimage"
APPDIR="$BUILD/KopiGuys3D.AppDir"
TOOLS="$BUILD/tools"
VER="1.0"
ARCH="x86_64"
OUT="$PROJ/build/KopiGuys3D-$VER-$ARCH.AppImage"
TOOL="$TOOLS/appimagetool-$ARCH.AppImage"

need() { command -v "$1" >/dev/null 2>&1 || { echo "butuh $1 di PATH" >&2; exit 1; }; }
need python3; need curl; need mksquashfs

[ -x "$ROOT/bin/kopicc" ] || { echo "kopicc belum dibuild (jalankan make di $ROOT)" >&2; exit 1; }
[ -x "$ROOT/bin/kopivm" ] || { echo "kopivm belum dibuild (jalankan make di $ROOT)" >&2; exit 1; }

echo "→ siapkan AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/kopiguys3d" "$APPDIR/usr/share/applications" "$TOOLS"

echo "→ kompilasi bytecode"
"$ROOT/bin/kopicc" src/Main.kop -t vm -o "$APPDIR/usr/share/kopiguys3d/kopi_guys.kbc"

echo "→ salin aset (screenshot banner map)"
rm -rf "$APPDIR/usr/share/kopiguys3d/assets"
cp -r assets "$APPDIR/usr/share/kopiguys3d/assets"

echo "→ salin VM Linux"
cp "$ROOT/bin/kopivm" "$APPDIR/usr/bin/kopivm"
chmod 755 "$APPDIR/usr/bin/kopivm"
strip "$APPDIR/usr/bin/kopivm" 2>/dev/null || true

echo "→ AppRun"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
# AppRun — titik masuk AppImage.
HERE="$(dirname "$(readlink -f "$0")")"
# Cache shader di cache pengguna (bukan /tmp).
: "${KOPI_CACHE:=${XDG_CACHE_HOME:-$HOME/.cache}/kopi-guys}"
export KOPI_CACHE
mkdir -p "$KOPI_CACHE" 2>/dev/null || true
# Aset dibaca relatif (assets/maps/...), jadi jalankan dari folder data.
cd "$HERE/usr/share/kopiguys3d" || exit 1
exec "$HERE/usr/bin/kopivm" "$HERE/usr/share/kopiguys3d/kopi_guys.kbc" "$@"
EOF
chmod 755 "$APPDIR/AppRun"

echo "→ .desktop"
cat > "$APPDIR/kopiguys3d.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Kopi Guys 3D
Comment=Fall Guys-style 3D game (Complementary Reimagined renderer)
Exec=kopivm
Icon=kopiguys3d
Categories=Game;ActionGame;
Terminal=false
X-AppImage-Version=$VER
EOF
cp "$APPDIR/kopiguys3d.desktop" "$APPDIR/usr/share/applications/kopiguys3d.desktop"

echo "→ ikon"
ICON_SRC="android/app/res/mipmap-xxxhdpi/ic_launcher.png"
if [ -f "$ICON_SRC" ]; then
    # Perbesar ke 256x256 bila PIL tersedia; kalau tidak, pakai apa adanya.
    python3 - "$ICON_SRC" "$APPDIR/kopiguys3d.png" <<'PY' 2>/dev/null || cp "$ICON_SRC" "$APPDIR/kopiguys3d.png"
import sys
from PIL import Image
src, dst = sys.argv[1], sys.argv[2]
im = Image.open(src).convert("RGBA").resize((256, 256), Image.LANCZOS)
im.save(dst)
PY
else
    echo "  (ikon tidak ditemukan — dilewati)"
fi
[ -f "$APPDIR/kopiguys3d.png" ] && ln -sf kopiguys3d.png "$APPDIR/.DirIcon"

echo "→ unduh appimagetool (sekali saja)"
if [ ! -x "$TOOL" ]; then
    ok=0
    for url in \
        "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage" \
        "https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-$ARCH.AppImage"
    do
        if curl -fL --retry 2 -o "$TOOL" "$url"; then ok=1; break; fi
    done
    [ "$ok" = 1 ] || { echo "gagal mengunduh appimagetool" >&2; exit 1; }
    chmod 755 "$TOOL"
fi

echo "→ bungkus AppImage"
rm -f "$OUT"
ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" "$APPDIR" "$OUT"

echo "→ verifikasi"
file "$OUT"
ls -lh "$OUT"
echo "✓ AppImage: $OUT"
