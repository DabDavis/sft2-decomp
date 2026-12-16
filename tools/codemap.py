#!/usr/bin/env python3
"""Map encrypted (= code and inline table) regions: the two sets have different keys, so
bytes that decrypt alike in both were encrypted; plain data decrypts to unrelated garbage.
Usage: codemap.py A.op.bin B.op.bin OUT  -> OUT rows: START END (exclusive), runs >= 16 bytes,
gaps up to 16 bytes joined (region strings/operands that differ between the versions)."""
import sys
a,b=(open(p,'rb').read() for p in sys.argv[1:3])
runs=[];i=0;n=len(a)
while i<n:
    if a[i:i+2]!=b[i:i+2]: i+=2;continue
    j=i
    while j<n and a[j:j+2]==b[j:j+2]: j+=2
    if j-i>=16: runs.append([i,j])
    i=j
out=[]
for r in runs:
    if out and r[0]-out[-1][1]<=16: out[-1][1]=r[1]
    else: out.append(r)
open(sys.argv[3],'w').write(''.join('%06X %06X\n'%tuple(r) for r in out))
print('regions',len(out),'bytes',sum(y-x for x,y in out),'largest',['%06X-%06X'%tuple(r) for r in sorted(out,key=lambda r:r[0]-r[1])[:8]])
