"""snd.py ZIP OUT [DSP]: put the sound ROMs of ssf2t.zip together.

OUT: the Z80 program (256 KB), the samples (4 MB) and, if DSP is a real dl-1425.bin, the sound chip's tables (8 KB)."""
import sys, zipfile

z = zipfile.ZipFile(sys.argv[1])
def swapped(b):
    b = bytearray(b)
    b[0::2], b[1::2] = b[1::2], b[0::2]
    return bytes(b)
out = z.read("sfx.01") + z.read("sfx.02") + swapped(z.read("sfx.11m")) + swapped(z.read("sfx.12m"))
if len(sys.argv) > 3:
    dsp = open(sys.argv[3], "rb").read()[:0x2000]
    if any(dsp): out += dsp
    else: print("no tables in", sys.argv[3])
open(sys.argv[2], "wb").write(out)
