"""gfx.py ZIP OUT: put the twelve graphics ROMs of ssf2t.zip together and undo the board's address shuffle.

OUT (16 MB) holds 8 bytes per 16 pixels: two groups of 8 pixels, one byte per bit plane, lowest plane first."""
import sys, zipfile
import numpy as np

z = zipfile.ZipFile(sys.argv[1])
mem = np.zeros(0x1000000 // 2, np.uint16).reshape(-1, 4)
for base, first in (0, 13), (0x800000, 14), (0xc00000, 21):
    for i in range(4):
        rom = np.frombuffer(z.read(f"sfx.{first + 2 * i}m"), np.uint16)
        mem[base // 8:base // 8 + len(rom), i] = rom

def unshuffle(a):
    """Each bank is the even entries followed by the odd ones, at every size down to 4."""
    n = len(a)
    if n == 2:
        return a
    h, q = n // 2, n // 4
    x, y = unshuffle(a[:h]), unshuffle(a[h:])
    return np.concatenate([x[:q], y[:q], x[q:], y[q:]])

q = mem.reshape(-1).view(np.uint64)
BANK = 0x200000 // 8
with open(sys.argv[2], "wb") as f:
    for b in range(0, len(q), BANK):
        f.write(unshuffle(q[b:b + BANK]).tobytes())
