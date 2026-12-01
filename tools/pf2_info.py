#!/usr/bin/env python3
"""Print the structure of GRUB PF2 font files (and the first glyph record), to compare a hand-made file with grub-mkfont's."""
import struct
import sys


def info(path):
    b = open(path, "rb").read()
    print("==", path, len(b), "bytes")
    p = 0
    first = None
    while p + 8 <= len(b):
        tag = b[p:p + 4]
        ln = struct.unpack(">I", b[p + 4:p + 8])[0]
        p += 8
        if tag == b"DATA":
            print("  DATA header at", p - 8, "length field", hex(ln), "-> glyph data starts at", p)
            break
        d = b[p:p + ln]
        p += ln
        if tag in (b"NAME", b"FAMI", b"WEIG", b"SLAN"):
            print("  %s %r" % (tag.decode(), d))
        elif tag == b"CHIX":
            ents = [struct.unpack(">IBI", d[i:i + 9]) for i in range(0, ln, 9)]
            print("  CHIX %d entries, first %s, 'A'(65)=%s, last %s" % (len(ents), ents[0], next((e for e in ents if e[0] == 65), None), ents[-1]))
            first = next((e for e in ents if e[0] == 65), ents[0])
        elif tag == b"FILE":
            print("  FILE", d)
        else:
            print("  %s %s" % (tag.decode(), struct.unpack(">H", d)[0] if ln == 2 else d))
    if first:
        off = first[2]
        w, h, xo, yo, dw = struct.unpack(">HHhhh", b[off:off + 10])
        print("  glyph 'A' at", off, ": w=%d h=%d xoff=%d yoff=%d advance=%d bitmap bytes=%d" % (w, h, xo, yo, dw, (w * h + 7) // 8))


for f in sys.argv[1:]:
    info(f)
