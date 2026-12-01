#!/bin/sh
set -e

mkdir -p build
# Cache program GLSL disimpan di build/ proyek (bukan ~/.cache atau /tmp).
export KOPI_CACHE="$PWD/build"
mkdir -p "$KOPI_CACHE"
rm -f "$KOPI_CACHE"/*.ksb

../../bin/kopicc src/Main.kop -t vm -o build/kopi_guys_final.kbc
echo "Berhasil build bytecode: build/kopi_guys_final.kbc"
../../bin/kopivm build/kopi_guys_final.kbc
