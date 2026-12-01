#!/bin/sh
# test_shader_cache.sh — pastikan shader disimpan lalu dimuat dari cache.
#
# Peluncuran pertama: program di-link dan biner driver disimpan.
# Peluncuran kedua: semua program dimuat lewat glProgramBinary (tanpa miss).
set -e
cd "$(dirname "$0")"

[ -x ../bin/kopivm ] || { echo "../bin/kopivm tidak ada (jalankan make)" >&2; exit 1; }
[ -f app/assets/viewer.kbc ] || { echo "viewer.kbc belum ada" >&2; exit 1; }

CACHE="${TMPDIR:-/tmp}/kopi-shader-cache-test.$$"
OUT="${TMPDIR:-/tmp}/kopi-shader-cache-test.$$.ppm"
trap 'rm -rf "$CACHE" "$OUT"' EXIT INT TERM
rm -rf "$CACHE"

cd app/assets
first=$(KOPI_CACHE="$CACHE" KOPI_CACHE_DEBUG=1 \
    ../../../bin/kopivm viewer.kbc 3 "$OUT" 2>&1)
second=$(KOPI_CACHE="$CACHE" KOPI_CACHE_DEBUG=1 \
    ../../../bin/kopivm viewer.kbc 3 "$OUT" 2>&1)

if ! printf '%s\n' "$first" | grep -q "CACHE save"; then
    echo "FAIL  peluncuran pertama tidak menyimpan biner shader"
    exit 1
fi
hits=$(printf '%s\n' "$second" | grep -c "CACHE hit" || true)
if [ "$hits" -lt 3 ]; then
    echo "FAIL  peluncuran kedua hanya $hits cache hit (harus >= 3)"
    exit 1
fi
if printf '%s\n' "$second" | grep -q "CACHE miss"; then
    echo "FAIL  peluncuran kedua masih ada cache miss"
    exit 1
fi
echo "PASS  shader cache ($hits program dimuat dari cache)"
