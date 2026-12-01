#!/bin/sh
# capture_maps.sh — ambil ulang screenshot banner map (assets/maps/mapN.*).
#
# Game punya mode tangkapan layar: KOPI_MAPSHOT=<0..7> membuka arena ke-N,
# memakai kamera sinematik, lalu menulis build/mapshot_<n>.ppm.
# Skrip ini mengubahnya menjadi:
#   assets/maps/mapN.rgba  — 640x360x4 mentah (dipakai game; tanpa decode)
#   assets/maps/mapN.png   — versi terkompresi (dokumentasi & cadangan)
#
# Butuh: kopivm terkompilasi, ffmpeg, python3 + Pillow.
set -e
cd "$(dirname "$0")/.."
PROJ="$PWD"
ROOT="$(cd ../.. && pwd)"

need() { command -v "$1" >/dev/null 2>&1 || { echo "butuh $1" >&2; exit 1; }; }
need ffmpeg; need python3

mkdir -p build assets/maps

echo "→ kompilasi"
"$ROOT/bin/kopicc" src/Main.kop -t vm -o build/capture.kbc

echo "→ tangkap 8 arena"
i=0
while [ "$i" -lt 8 ]; do
    DISPLAY="${DISPLAY:-:0}" KOPI_WINDOW=0 KOPI_MAPSHOT="$i" \
        timeout 60 "$ROOT/bin/kopivm" build/capture.kbc >/dev/null 2>&1 || true
    [ -f "build/mapshot_$i.ppm" ] || { echo "mapshot_$i.ppm tidak terbentuk" >&2; exit 1; }
    ffmpeg -loglevel error -i "build/mapshot_$i.ppm" -c:v png -y "build/shot_$i.png"
    i=$((i + 1))
done

echo "→ olah (warna, vignette, gradasi bawah)"
python3 - <<'PY'
from PIL import Image, ImageEnhance, ImageDraw, ImageFilter
import math

W, H = 640, 360
for i in range(8):
    im = Image.open(f"build/shot_{i}.png").convert("RGB").resize((W, H), Image.LANCZOS)
    im = ImageEnhance.Color(im).enhance(1.10)
    im = ImageEnhance.Contrast(im).enhance(1.06)
    im = ImageEnhance.Brightness(im).enhance(0.97)

    mask = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(mask)
    for y in range(H):
        for x in range(0, W, 4):
            dx = (x - W / 2) / (W / 2)
            dy = (y - H / 2) / (H / 2)
            r = min(1.0, math.sqrt(dx * dx + dy * dy) / 1.35)
            d.rectangle([x, y, x + 3, y], fill=int(255 * (1 - 0.45 * r * r)))
    mask = mask.filter(ImageFilter.GaussianBlur(18))
    im = Image.composite(im, Image.new("RGB", (W, H), (6, 10, 20)), mask)

    ov = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    od = ImageDraw.Draw(ov)
    for y in range(H):
        t = max(0.0, (y - H * 0.52) / (H * 0.48))
        od.line([(0, y), (W, y)], fill=(6, 8, 16, int(150 * t * t)))
    im = Image.alpha_composite(im.convert("RGBA"), ov).convert("RGB")

    im.save(f"assets/maps/map{i}.png", optimize=True)
    im.convert("RGBA").tobytes()
    with open(f"assets/maps/map{i}.rgba", "wb") as f:
        f.write(im.convert("RGBA").tobytes())
print("selesai: 8 banner")
PY

ls -lh assets/maps/*.rgba | head -3
echo "✓ banner diperbarui"
