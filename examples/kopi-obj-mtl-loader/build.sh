#!/bin/sh
# build.sh — bangun & jalankan test OBJ+MTL, sim ppm ke png
#
# Jalankan dari mana saja:
#   sh examples/kopi-obj-mtl-loader/build.sh
# Script mencari compiler/VM di root repo (dua tingkat di atas folder ini).

set -e

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)

KOPPATH="$ROOT/lib"
export KOPPATH
KOC="$ROOT/bin/kopicc"
KVM="$ROOT/bin/kopivm"

cd "$HERE"
mkdir -p build

echo "=== Kompilasi test_obj_mtl.kop ==="
$KOC examples/test_obj_mtl.kop -o build/test_obj_mtl.kbc -t vm 2>&1
echo "→ OK"

echo ""
echo "=== Jalankan test_obj_mtl (VM) ==="
$KVM build/test_obj_mtl.kbc

echo ""
echo "=== Kompilasi test_real_obj_mtl.kop (load file sungguhan) ==="
$KOC examples/test_real_obj_mtl.kop -o build/test_real_obj_mtl.kbc -t vm 2>&1
echo "→ OK"

echo ""
echo "=== Jalankan test_real_obj_mtl (VM) ==="
$KVM build/test_real_obj_mtl.kbc

echo ""
echo "=== Kompilasi obj_mtl_viewer.kop ==="
$KOC examples/obj_mtl_viewer.kop -o build/obj_mtl_viewer.kbc -t vm 2>&1
echo "→ OK"

echo ""
echo "=== Kompilasi test_real_obj_mtl_viewer.kop (render sungguhan) ==="
$KOC examples/test_real_obj_mtl_viewer.kop -o build/test_real_obj_mtl_viewer.kbc -t vm 2>&1
echo "→ OK"

echo ""
echo "=== Jalankan test_real_obj_mtl_viewer (render 60 frame) ==="
$KVM build/test_real_obj_mtl_viewer.kbc

echo ""
echo "=== Kompilasi test cases null support & class array ==="
$KOC examples/test_classarr2.kop -o build/test_classarr2.kbc -t vm 2>&1
$KOC examples/test_null_simple.kop -o build/test_null_simple.kbc -t vm 2>&1
$KOC examples/test_classarr_null.kop -o build/test_classarr_null.kbc -t vm 2>&1
echo "→ OK"

echo ""
echo "=== Jalankan test cases ==="
$KVM build/test_classarr2.kbc
$KVM build/test_null_simple.kbc
$KVM build/test_classarr_null.kbc

echo ""
echo "=== Jalankan ppm2png.kop (sim ppm ke png) ==="
if [ -f build/ppm2png.kbc ]; then
    $KVM build/ppm2png.kbc
elif [ -f "$HERE/tools/ppm2png.kop" ]; then
    $KOC "$HERE/tools/ppm2png.kop" -o build/ppm2png.kbc -t vm 2>&1
    $KVM build/ppm2png.kbc
else
    echo "ppm2png.kbc tidak ditemukan — lewati (hanya konversi gambar)."
fi

echo ""
echo "=== Semua test selesai ==="
