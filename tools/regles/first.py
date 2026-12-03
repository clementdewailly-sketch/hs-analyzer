import os, pickle, sys, collections
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from check import *
allc = pickle.load(open('/tmp/combats.pkl','rb'))
res = collections.Counter(); odd=[]
for p, cs in allc.items():
    for c in cs:
        if not c.attacks or c.pre is None: continue
        a = c.attacks[0]; side = a['ent']['ctrl']
        sides = [k for k in set(c.pre) | set(a['board']) if k is not None]
        if len(sides) != 2: res['sides?']+=1; continue
        other = [s for s in sides if s != side][0]
        pre = (len(c.pre.get(side, [])), len(c.pre.get(other, [])))
        post = (len(a['board'].get(side, [])), len(a['board'].get(other, [])))
        def verdict(x): return 'tie' if x[0]==x[1] else ('more' if x[0]>x[1] else 'LESS')
        res[(verdict(pre), verdict(post))] += 1
        if verdict(pre) != verdict(post): odd.append((p.split('/')[-2][-8:], c.turn, pre, post))
for k,v in sorted(res.items(), key=str): print(k, v)
for o in odd: print(o)
