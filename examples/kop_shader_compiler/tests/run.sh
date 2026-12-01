#!/bin/sh
# tests/run.sh — test suite positif & negatif untuk kompiler shader Kopi.
#
# Dijalankan dari mana saja:
#   sh kop_shader_compiler/tests/run.sh
#
# Positif: wajib exit 0, empat file output ada, dan (bila tersedia)
# divalidasi oleh glslangValidator.
# Negatif: wajib exit != 0, pesan error berisi line:col, dan TIDAK ada
# file output yang tertinggal.

set -u
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PROJ=$(CDPATH= cd -- "$HERE/.." && pwd)
ROOT=$(CDPATH= cd -- "$PROJ/.." && pwd)
KOPICC="$ROOT/bin/kopicc"
KOPIVM="$ROOT/bin/kopivm"
WORK=${KOPI_SHADER_TMP:-"$HERE/.work"}

if [ ! -x "$KOPICC" ] || [ ! -x "$KOPIVM" ]; then
    echo "ERROR: kopicc/kopivm tidak ditemukan di $ROOT (jalankan make dulu)" >&2
    exit 1
fi

rm -rf "$WORK"
mkdir -p "$WORK/out"

echo "== build compiler =="
if ! "$KOPICC" "$PROJ/src/main.kop" -t vm -o "$WORK/ksc.kbc" >"$WORK/build.log" 2>&1; then
    cat "$WORK/build.log"
    echo "FAIL  build compiler"
    exit 1
fi
echo "PASS  build compiler"

PASS=0
FAIL=0

pass() { PASS=$((PASS + 1)); echo "PASS  $1"; }
fail() { FAIL=$((FAIL + 1)); echo "FAIL  $1"; shift; for m in "$@"; do echo "      $m"; done; }

run_case() {
    name=$1
    target=$2
    out="$WORK/out/$name"
    log="$WORK/$name.log"
    rm -rf "$out"
    mkdir -p "$out"
    "$KOPIVM" "$WORK/ksc.kbc" --input "$HERE/cases/$name.kshader" \
        --out-dir "$out" --target "$target" >"$log" 2>&1
    return $?
}

# ---------------------------------------------------------------- positif
for name in pos_01_basic_unlit pos_02_textured_bindings; do
    files="$name.vk.vert $name.vk.frag $name.gles.vert $name.gles.frag"
    if run_case "$name" both; then
        ok=1
        for f in $files; do
            [ -s "$WORK/out/$name/$f" ] || { ok=0; break; }
        done
        if [ "$ok" -eq 1 ] &&
           grep -q '^#version 450' "$WORK/out/$name/$name.vk.vert" &&
           grep -q 'gl_Position' "$WORK/out/$name/$name.vk.vert" &&
           grep -q '^#version 310 es' "$WORK/out/$name/$name.gles.vert" &&
           grep -q 'precision highp float;' "$WORK/out/$name/$name.gles.vert" &&
           grep -q '_kopi_fragColor' "$WORK/out/$name/$name.vk.frag"; then
            pass "positive $name (vk+gles)"
        else
            fail "positive $name" "output tidak lengkap / marker GLSL tidak ditemukan" \
                 "lihat $WORK/$name.log"
        fi
    else
        fail "positive $name" "compiler exit != 0" "$(cat "$log")"
    fi
done

# validasi GLSL opsional (tidak menggagalkan suite bila tool tidak ada)
if command -v glslangValidator >/dev/null 2>&1; then
    for name in pos_01_basic_unlit pos_02_textured_bindings; do
        ok=1
        for st in vert frag; do
            glslangValidator -V -S "$st" "$WORK/out/$name/$name.vk.$st" \
                >"$WORK/glslang-$name-$st.log" 2>&1 || ok=0
            glslangValidator -S "$st" "$WORK/out/$name/$name.gles.$st" \
                >"$WORK/glslang-$name-gles-$st.log" 2>&1 || ok=0
        done
        if [ "$ok" -eq 1 ]; then
            pass "glslangValidator $name"
        else
            fail "glslangValidator $name" "lihat $WORK/glslang-*.log"
        fi
    done
else
    echo "SKIP  glslangValidator tidak tersedia"
fi

# ---------------------------------------------------------------- negatif
neg_check() {
    name=$1
    pattern=$2
    out="$WORK/out/$name-neg"
    log="$WORK/$name.log"
    rm -rf "$out"
    mkdir -p "$out"
    "$KOPIVM" "$WORK/ksc.kbc" --input "$HERE/cases/$name.kshader" \
        --out-dir "$out" --target both >"$log" 2>&1
    rc=$?
    left=$(find "$out" -type f 2>/dev/null | wc -l | tr -d ' ')
    if [ "$rc" -eq 0 ]; then
        fail "negative $name" "exit 0 (seharusnya gagal)"
    elif [ "$left" -ne 0 ]; then
        fail "negative $name" "output korup tertinggal: $(find "$out" -type f | tr '\n' ' ')"
    elif ! grep -q "$pattern" "$log"; then
        fail "negative $name" "pesan error tidak cocok pola: $pattern" "$(cat "$log")"
    elif ! grep -q 'line [0-9][0-9]*:[0-9][0-9]*' "$log"; then
        fail "negative $name" "pesan error tanpa line:col" "$(cat "$log")"
    else
        pass "negative $name"
    fi
}

neg_check neg_01_missing_semicolon "ParseError line 7:5"
neg_check neg_02_type_mismatch "Type mismatch: cannot assign 'vec2' to 'vec4'"
neg_check neg_03_undeclared_var "Undeclared identifier 'undeclaredPos'"
neg_check neg_04_duplicate_location "Duplicate @location(0) for 'in'"
neg_check neg_05_missing_fragment_stage "Missing required 'stage fragment' block"

echo
echo "Ringkasan: $PASS lulus, $FAIL gagal"
[ "$FAIL" -eq 0 ]
