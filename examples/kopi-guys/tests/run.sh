#!/bin/sh
# tests/run.sh — regresi kolisi Kopi Guys.
#
# Kasus utama: kotak kolisi spinner harus berputar SAMA dengan yang
# dirender (Mat4.rotationY). Kalau tandanya terbalik, bean terlempar
# sebelum bar terlihat menyentuhnya.
set -e
cd "$(dirname "$0")/.."

../../bin/kopicc tests/collision_test.kop -t vm -o build/collision_test.kbc
out=$(../../bin/kopivm build/collision_test.kbc)

expect="1
0
0
0"

if [ "$out" != "$expect" ]; then
    echo "FAIL kolisi spinner: hasil tidak sesuai" >&2
    echo "--- harapan ---" >&2
    echo "$expect" >&2
    echo "--- hasil ---" >&2
    echo "$out" >&2
    exit 1
fi

echo "PASS kolisi spinner (1 kena, 0 lewat ujung, 0 samping, 0 posisi cermin)"
