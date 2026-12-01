#!/bin/sh
# test_aa.sh — uji anti-aliasing (MSAA/FXAA) secara headless.
#
# Merender frame yang sama dengan AA OFF, FXAA, dan AUTO lalu
# memastikan hasil AA benar-benar berbeda dari OFF. Bila driver
# menyediakan MSAA, AUTO memakai MSAA; bila tidak, AUTO jatuh ke FXAA.
#
# Pemakaian: ./test_aa.sh [jumlah-frame]
set -e
cd "$(dirname "$0")"
FRAMES="${1:-2}"
TMP="${KOPI_TMP:-/data/data/com.termux/files/usr/tmp/opencode}"
mkdir -p "$TMP"

[ -x ../bin/kopicc ] || { echo "../bin/kopicc tidak ada (jalankan make)" >&2; exit 1; }
[ -x ../bin/kopivm ] || { echo "../bin/kopivm tidak ada (jalankan make)" >&2; exit 1; }

echo "→ kompilasi viewer"
( cd .. && KOPPATH=lib ./bin/kopicc android3d/src/Viewer.kop -t vm \
    -o android3d/app/assets/viewer.kbc )

cd app/assets
for m in off fxaa auto; do
    KOPI_AA=$m ../../../bin/kopivm viewer.kbc "$FRAMES" "$TMP/aa_$m.ppm" \
        >/dev/null 2>&1
    [ -s "$TMP/aa_$m.ppm" ] || { echo "FAIL: render $m kosong" >&2; exit 1; }
    echo "  render $m: $TMP/aa_$m.ppm"
done

python3 - "$TMP" <<'EOF'
import sys
tmp = sys.argv[1]

def load(p):
    d = open(p, 'rb').read()
    parts = d.split(b'\n', 3)
    w, h = map(int, parts[1].split())
    return w, h, parts[3]

w, h, off = load(tmp + '/aa_off.ppm')
_, _, fxaa = load(tmp + '/aa_fxaa.ppm')
_, _, auto = load(tmp + '/aa_auto.ppm')

def ndiff(a, b):
    n = 0
    for i in range(0, min(len(a), len(b)), 3):
        if a[i:i+3] != b[i:i+3]:
            n += 1
    return n

d_off_fxaa = ndiff(off, fxaa)
d_off_auto = ndiff(off, auto)
print('  piksel beda OFF vs FXAA : %d' % d_off_fxaa)
print('  piksel beda OFF vs AUTO : %d' % d_off_auto)

if d_off_fxaa < 100:
    print('FAIL: FXAA tidak mengubah frame (pass tidak aktif)')
    sys.exit(1)
if d_off_auto < 100:
    print('FAIL: AUTO tidak mengaktifkan anti-aliasing')
    sys.exit(1)
print('PASS  AA (FXAA/AUTO aktif, %dx%d)' % (w, h))
EOF
