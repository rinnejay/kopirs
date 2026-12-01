#!/usr/bin/env python3
"""Ikon Kopi 3D: kubus isometrik di atas latar gelap membulat."""
import math
import os
import struct
import sys
import zlib


def png(w, h, px):
    raw = b''.join(b'\x00' + bytes(px[y * w * 4:(y + 1) * w * 4]) for y in range(h))

    def chunk(t, d):
        c = struct.pack('>I', len(d)) + t + d
        return c + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)

    return (b'\x89PNG\r\n\x1a\n'
            + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(raw, 9))
            + chunk(b'IEND', b''))


def icon(size):
    px = bytearray(size * size * 4)

    def put(x, y, r, g, b, a=255):
        if 0 <= x < size and 0 <= y < size:
            i = (y * size + x) * 4
            px[i:i + 4] = bytes((r, g, b, a))

    def blend(x, y, r, g, b, a):
        if not (0 <= x < size and 0 <= y < size):
            return
        i = (y * size + x) * 4
        ia = 255 - a
        px[i] = (r * a + px[i] * ia) // 255
        px[i + 1] = (g * a + px[i + 1] * ia) // 255
        px[i + 2] = (b * a + px[i + 2] * ia) // 255
        px[i + 3] = 255

    s = float(size)
    cx = cy = (s - 1) / 2.0
    rad = s * 0.48
    # latar bulat + gradasi
    for y in range(size):
        for x in range(size):
            d = math.hypot(x - cx, y - cy)
            if d <= rad:
                t = y / max(1.0, s - 1.0)
                r = int(18 + 18 * t)
                g = int(24 + 16 * t)
                b = int(38 + 22 * t)
                if d > rad - 2.0:
                    r, g, b = 250, 176, 90
                put(x, y, r, g, b)

    # tiga wajah kubus isometrik
    c = (s * 0.5, s * 0.30)          # puncak atas
    l = (s * 0.20, s * 0.44)
    r = (s * 0.80, s * 0.44)
    m = (s * 0.50, s * 0.58)
    bl = (s * 0.20, s * 0.74)
    br = (s * 0.80, s * 0.74)
    bm = (s * 0.50, s * 0.88)

    def tri(p, q, r, col):
        minx = int(min(p[0], q[0], r[0]))
        maxx = int(max(p[0], q[0], r[0])) + 1
        miny = int(min(p[1], q[1], r[1]))
        maxy = int(max(p[1], q[1], r[1])) + 1
        for y in range(miny, maxy):
            for x in range(minx, maxx):
                pxc = x + 0.5
                pyc = y + 0.5

                def e(a, b):
                    return (b[0] - a[0]) * (pyc - a[1]) - (b[1] - a[1]) * (pxc - a[0])
                d1 = e(p, q)
                d2 = e(q, r)
                d3 = e(r, p)
                if (d1 >= 0 and d2 >= 0 and d3 >= 0) or (d1 <= 0 and d2 <= 0 and d3 <= 0):
                    put(x, y, col[0], col[1], col[2])

    tri(c, l, m, (250, 176, 90))      # atas
    tri(c, m, r, (236, 152, 72))
    tri(l, bl, bm, (196, 112, 52))    # kiri
    tri(l, bm, m, (196, 112, 52))
    tri(m, bm, br, (120, 62, 34))     # kanan
    tri(m, br, r, (120, 62, 34))

    return png(size, size, px)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else 'res'
    for name, size in [('mdpi', 48), ('hdpi', 72), ('xhdpi', 96),
                       ('xxhdpi', 144), ('xxxhdpi', 192)]:
        d = os.path.join(out, 'mipmap-' + name)
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, 'ic_launcher.png'), 'wb') as f:
            f.write(icon(size))
        print('  ', d)


if __name__ == '__main__':
    main()
