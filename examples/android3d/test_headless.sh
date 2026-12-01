#!/bin/sh
# test_headless.sh — jalankan penampil tanpa Android (EGL pbuffer).
#
# Pemakaian: ./test_headless.sh [jumlah-frame] [keluaran.ppm]
# Hasil PPM bisa diperiksa dengan tools/ppm2png.py (butuh python3).
set -e
cd "$(dirname "$0")"
FRAMES="${1:-3}"
OUT="${2:-/data/data/com.termux/files/usr/tmp/opencode/kopi3d.ppm}"

[ -x ../bin/kopivm ] || { echo "../bin/kopivm tidak ada (jalankan make)" >&2; exit 1; }
[ -f app/assets/viewer.kbc ] || { echo "viewer.kbc belum ada" >&2; exit 1; }

cd app/assets
../../../bin/kopivm viewer.kbc "$FRAMES" "$OUT"
echo "✓ frame: $OUT"
