import sys
from capstone import *
op=open(sys.argv[1]+'.op.bin','rb').read()
md=Cs(CS_ARCH_M68K,CS_MODE_BIG_ENDIAN|CS_MODE_M68K_000);md.skipdata=True
for r in sys.argv[2:]:
  a,b=[int(x,16) for x in r.split('-')];print('---',r)
  for i in md.disasm(op[a:b],a):print('%06X  %-9s %s'%(i.address,i.mnemonic,i.op_str))
