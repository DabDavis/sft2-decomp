#!/usr/bin/env python3
"""Functions of the game, with names from tools/names.tsv and the rewrites' tables in
../ssf2t-rust (or $PORT), if it is there. Needs build/PREFIX.flow (tools/flow.py) and
build/prof.txt (the prof program).
  fn.py ADDR|NAME...   listing with counts, callers and names
  fn.py -t [N]         the N functions that cost most cycles, unported ones marked by a dot
  fn.py -c             rewritten functions with parts that neither play nor natcheck's fuzz has reached
  fn.py -l [N]         the N most costly leaf functions (no calls) not yet named"""
import os, pickle, re, sys
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
G = R + '/build/' + os.environ.get('GAME', 'ssf2xjr1')
F = pickle.load(open(G + '.flow', 'rb'))
ins, tables = F['ins'], F['tables']
data = open(G + '.data.bin', 'rb').read(); op = open(G + '.op.bin', 'rb').read()
names, notes = {}, {}
for l in open(R + '/tools/names.tsv'):
    if l[0] != '#' and l.strip():
        a, n, *c = l.rstrip('\n').split('\t')
        names[int(a, 16)] = n; notes[int(a, 16)] = c[0] if c else ''
cov = {}
if os.path.exists(R + '/build/cov.txt'): cov = {int(l.split()[0], 16): int(l.split()[1]) for l in open(R + '/build/cov.txt')}
src = ''.join(open(d + '/' + f).read() for d, _, fs in os.walk(os.environ.get('PORT', R + '/../ssf2t-rust') + '/port/src') for f in fs if f.endswith('.rs'))
for x, n in re.findall(r'\b0x([0-9a-f]+) => (\w+)', src): names.setdefault(int(x, 16), n)
byname = {n: a for a, n in names.items()}
count, cost, callers = {}, {}, {}
for l in open(R + '/build/prof.txt'):
    p = l.split()
    if p[0] == 'I': count[int(p[1], 16)] = int(p[2]); cost[int(p[1], 16)] = int(p[3])
    else: callers.setdefault(int(p[1], 16), {})[int(p[2], 16)] = int(p[3])
ported = {int(x, 16) for x in re.findall(r'\b0x([0-9a-f]+) => ', src)}
heads = set(F['calls']) | set(callers) | F['entries'] | set(names)
HEX = re.compile(r'\$([0-9a-f]+)')
def target(m, o):
    b = m.split('.')[0]
    if b in ('jsr', 'bsr', 'jmp', 'bra') or b.startswith('db') or b[0] == 'b' and b not in ('btst', 'bset', 'bclr', 'bchg'):
        q = re.search(r'\$([0-9a-f]+)(?:\.[wl]|\(pc\))?$', o)
        return int(q[1], 16) if q else None
def body(f):
    """Addresses of a function: what it reaches without calling or entering another."""
    got, st, calls, tails = set(), [f], set(), set()
    while st:
        a = st.pop()
        while a in ins and a not in got:
            if a != f and a in heads and (a in F['calls'] or a in callers or a in names): tails.add(a); break
            got.add(a); s, m, o = ins[a]; b = m.split('.')[0]; t = target(m, o)
            if b in ('jsr', 'bsr'): calls.add(t or o)
            elif b == 'trap': calls.add(o)
            elif a in tables: st.extend(tables[a])
            elif t is not None: st.append(t)
            if b in ('rts', 'rte', 'jmp', 'bra'): break
            a += s
    return sorted(got), calls, tails
def name(a): return names.get(a) or '%06X' % a
def label(m, o):
    def sub(q):
        v = int(q[1], 16)
        if v & 0xff0000 == 0xff0000 or v in names: return names.get(v, q[0])
        return q[0]
    t = target(m, o)
    if t in names: return o + '  ; ' + names[t]
    o2 = HEX.sub(sub, o)
    q = re.search(r'\$([0-9a-f]+)\(a5\)', o); x = None
    if q: x = 0xff8000 + int(q[1], 16)
    q = re.search(r'-\$([0-9a-f]+)\(a5\)', o)
    if q: x = 0xff8000 - int(q[1], 16)
    q = re.search(r'\$(ffff[0-9a-f]{4})\.[wl]', o) or re.search(r'\$(ff[0-9a-f]{4})\.l', o)
    if q: x = int(q[1], 16) & 0xffffff
    return o + ('  ; ' + names[x] if x in names else '')
def show(f):
    b, c, t = body(f)
    k = callers.get(f, {})
    print('=== %s %06X%s  %s' % (name(f), f, '' if f not in ported else ' (ported)', notes.get(f, '')))
    print('    called %d times from %s' % (sum(k.values()), ' '.join('%06X' % x for x in sorted(k, key=lambda x: -k[x])[:8])))
    last = None
    for a in b:
        if last is not None and a != last: print('    ...')
        s, m, o = ins[a]; last = a + s
        x = ' -> ' + ' '.join(map(name, tables[a])) if a in tables else ''
        print('%s%06X %9s  %-9s %s%s' % ('>' if a in names else ' ', a, count.get(a) or ('fuzz' if a in cov else '-'), m, label(m, o), x))
    if t: print('    goes on in ' + ' '.join(map(name, sorted(t))))
def rank():
    r = []
    for f in heads:
        if f in ins and count.get(f):
            b, c, t = body(f)
            r.append((sum(cost.get(a, 0) for a in b), f, len(b), len(c), len(t)))
    return sorted(r, reverse=True)
if __name__ == '__main__':
    A = sys.argv[1:]
    if A[0] == '-c':
        for f in sorted(ported):
            if f not in ins: continue
            b = body(f)[0]; miss = [a for a in b if a not in count and a not in cov]
            if miss: print('%06X %-28s %4d of %4d instructions never run: %s' % (f, names[f], len(miss), len(b), ' '.join('%06X' % a for a in miss[:8])))
    elif A[0] in ('-t', '-l'):
        all_ = sum(cost.values()); n = int(A[1]) if len(A) > 1 else 40
        for c, f, l, k, t in [x for x in rank() if A[0] == '-t' or not x[3] and x[1] not in names][:n]:
            print('%5.2f%% %s %06X %-28s %4d instructions, %d calls, %d tails, entered %d' % (100 * c / all_, ' ' if f in ported else '.', f, names.get(f, ''), l, k, t, count[f]))
    else:
        for x in A: show(byname.get(x) or int(x, 16)); print()
