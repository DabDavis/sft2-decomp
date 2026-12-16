import sys,struct,re,hashlib
from collections import Counter
from capstone import *
g=sys.argv[1]
op=open(g+'.op.bin','rb').read(); da=open(g+'.data.bin','rb').read()
md=Cs(CS_ARCH_M68K,CS_MODE_BIG_ENDIAN|CS_MODE_M68K_000); N=len(op)
# traced instructions are certain: nothing may start inside one
traced={int(l.split()[0],16) for l in open(sys.argv[2])} if len(sys.argv)>2 else set()
inside=set()
for _a in traced:
  _i=next(md.disasm(op[_a:_a+10],_a,1),None)
  if _i:inside.update(range(_a+1,_a+_i.size))
inside-=traced
L=lambda b,a:struct.unpack('>I',b[a:a+4])[0]
W=lambda a:struct.unpack('>h',op[a:a+2])[0]
seen={};bad=[];ind={};funcs=Counter();entries=set();st=[];tables={}
PCX=re.compile(r'\$([0-9a-f]+)\(pc, (d\d)\.w\)')
def prevs(a,n):
  out=[]
  for _ in range(n):
    for s in (2,4,6,8,10):
      if a-s in seen and seen[a-s][0]==s: a-=s;out.append((a,)+seen[a]);break
    else:break
  return out
def table(a,o):
  m=PCX.search(o)
  if not m:return None
  base=int(m[1],16);r=m[2];T=None
  for p in prevs(a,4):
    q=re.match(r'\$([0-9a-f]+)\(pc, d\d\.w\), '+r+'$',p[3])
    if q and p[2].startswith('move.w'):T=int(q[1],16);break
  out=[]
  if T is None:
    for k in range(0,0x100,4):   # table of bra.w / jmp
      x=base+k;w=op[x:x+2]
      if w==b'\x60\x00' or w in(b'\x4e\xf9',b'\x4e\xfa'):out.append(x)
      else:break
    return out or None
  lo=N;p=T
  while p<lo and p-T<0x400:
    t=base+W(p)
    if t&1 or not 0x100<=t<N or t in inside or p in traced:break
    i=next(md.disasm(op[t:t+10],t,1),None)
    if i is None or i.mnemonic[:2]=='dc':break
    out.append(t)
    if t>T:lo=min(lo,t)
    if len(out)>1 and op[t:t+2]==b'\0\0':out.pop();break
    p+=2
  return out or None
def go():
  while st:
    a=st.pop()
    while a not in seen and a not in inside and a<N and not a&1:
      i=next(md.disasm(op[a:a+10],a,1),None)
      if i is None or i.mnemonic.startswith('dc'):bad.append(a);break
      seen[a]=(i.size,i.mnemonic,i.op_str);m=i.mnemonic.split('.')[0];o=i.op_str
      q=re.search(r'\$([0-9a-f]+)(?:\.[wl])?$',o);t=int(q[1],16) if q else None
      if m in('rts','rte','rtr','illegal','stop'):break
      if m in('jmp','jsr','bsr','bra'):
        if t is None:
          r=re.match(r'\$([0-9a-f]+)\(pc\)$',o);t=int(r[1],16) if r else None
        if t is None:
          tb=table(a,o)
          if tb:tables[a]=tb;st.extend(tb);entries.update(tb)
          else:ind[a]=i.mnemonic+' '+o
        elif t<N:
          if m in('jsr','bsr'):funcs[t]+=1
          st.append(t)
        if m in('jmp','bra'):break
      elif (m[0]=='b' and m not in('btst','bset','bclr','bchg')) or m.startswith('db'):
        if t is not None and t<N:st.append(t)
      a+=i.size
print('ssp %08X reset %08X'%(L(op,0),L(op,4)))
st=[L(op,4)]+[L(da,4*i) for i in range(2,64) if 0x100<=L(da,4*i)<N];go()
def rep(n):print(n,'insns',len(seen),'bytes',sum(x[0] for x in seen.values()),'called',len(funcs),'tables',len(tables),'table entries',len(entries),'bad',len(bad),'unresolved',len(ind))
rep('from vectors:')
if len(sys.argv)>2:
  P={int(l.split()[0],16) for l in open(sys.argv[2])}; P={a for a in P if a<N}
  print('traced PCs',len(P),'already known statically',sum(a in seen for a in P))
  for a in sorted(P):
    if a not in seen: st.append(a); go()
  rep('with trace:')
# code pointers loaded as immediates/absolute lea into (an) used by the task creator etc.
for _ in range(8):
  c=0
  for a,(s,m,o) in list(seen.items()):
    q=re.match(r'#\$([0-9a-f]+), ',o) if m=='move.l' else re.match(r'\$([0-9a-f]+)(?:\.l|\(pc\))?, a\d$',o) if m.startswith('lea') else None
    if q:
      t=int(q[1],16)
      if 0x100<=t<N and not t&1 and t not in seen:
        # weak entry: accept only if 12 insns decode and it reaches flow end
        k=list(md.disasm(op[t:t+400],t)); ok=False
        for i in k:
          if i.mnemonic[:2]=='dc':break
          if i.mnemonic in('rts','rte') or i.mnemonic.startswith(('jmp','bra')):ok=True;break
        if ok and op[t:t+4]!=b'\0\0\0\0':st.append(t);entries.add(t);c+=1
  go()
  if not c:break
rep('with code pointers:')
print(Counter(ind.values()).most_common(12)); print('lowest/highest code %06X %06X'%(min(seen),max(seen)))
pages=Counter(a>>16 for a in seen);print({'%X0000'%k:v for k,v in sorted(pages.items())})
import pickle
# position independent signature per called function: mnemonics + operands w/o addresses
def sig(f):
  out=[];a=f;n=0
  while a in seen and n<300:
    s,m,o=seen[a];out.append(m+' '+re.sub(r'\$[0-9a-f]{4,}','@',o));n+=1
    if m in('rts','rte') or m.startswith(('jmp','bra')):break
    a+=s
  return hashlib.md5('\n'.join(out).encode()).hexdigest(),n
F=set(funcs)|entries
pickle.dump({f:sig(f) for f in F if f in seen},open(g+'.sig','wb'))
pickle.dump({'ins':seen,'tables':tables,'calls':dict(funcs),'entries':entries},open(g+'.flow','wb'))
open(g+'.ins','w').writelines('%06X\n'%a for a in sorted(seen))
