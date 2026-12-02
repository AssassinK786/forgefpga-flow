#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

"""usage: mcu_image.py <bitstream_mcu.bin> <bitstream_spi.bin>"""
import struct
import sys
PREAMBLE, SYNC = (1280, 4)
HEADER_WORDS, ROW_WORDS, ROWS = (9, 11, 1024)
TRAILER = 32

def crc16(words):
    r = 0
    for w in words:
        for b in range(32):
            r ^= w >> b & 1
            r = r >> 1 ^ 55109 if r & 1 else r >> 1
    return r

def main(src, dst):
    image = open(src, 'rb').read()
    blocks = [HEADER_WORDS] + [ROW_WORDS] * ROWS
    expected = PREAMBLE + SYNC + 4 * sum((n + 1 for n in blocks))
    if len(image) != expected:
        sys.exit(f'{src}: {len(image)} bytes, not an MCU image with check words ({expected})')
    out = bytearray(image[:PREAMBLE + SYNC])
    at = PREAMBLE + SYNC
    for k, n in enumerate(blocks):
        *words, check = struct.unpack_from(f'<{n + 1}I', image, at)
        if crc16(words) != check:
            sys.exit(f"{src}: block {k} ({('the header' if k == 0 else f'row {k - 1}')}): check word {check:#x}, not {crc16(words):#x}")
        out += struct.pack(f'<{n}I', *words)
        at += 4 * (n + 1)
    open(dst, 'wb').write(bytes(out) + bytes(TRAILER))
if __name__ == '__main__':
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
