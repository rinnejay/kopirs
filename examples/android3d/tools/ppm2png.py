#!/usr/bin/env python3
"""Convert the viewer's P6 PPM (header + w*h*3 bytes + padding) to PNG."""
import struct, sys, zlib

src = sys.argv[1] if len(sys.argv) > 1 else 'shot.ppm'
dst = sys.argv[2] if len(sys.argv) > 2 else 'shot.png'
d = open(src, 'rb').read()
i = 0
for _ in range(3):
    i = d.index(b'\n', i) + 1
hdr = d[:i].split()
w, h = int(hdr[1]), int(hdr[2])
px = d[i:i + w * h * 3]
raw = b''.join(b'\x00' + px[y * w * 3:(y + 1) * w * 3] for y in range(h))

def chunk(t, x):
    c = struct.pack('>I', len(x)) + t + x
    return c + struct.pack('>I', zlib.crc32(t + x) & 0xffffffff)

png = (b'\x89PNG\r\n\x1a\n'
       + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
       + chunk(b'IDAT', zlib.compress(raw, 6))
       + chunk(b'IEND', b''))
open(dst, 'wb').write(png)
print(dst, w, h)
