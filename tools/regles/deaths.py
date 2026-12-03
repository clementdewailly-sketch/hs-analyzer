import os, pickle, sys, collections
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from check import *
allc = pickle.load(open('/tmp/combats.pkl','rb'))
R=collections.Counter(); W=collections.Counter(); ex=[]
for p, cs in allc.items():
    for c in cs:
        top=c.top
        for i,n in enumerate(top):
            if n['kind']!='DEATHS': continue
            # triggers right after, from dead minions (zone GRAVEYARD at block time)
            seq=[]
            for m in top[i+1:]:
                if m['kind']!='TRIGGER': break
                e=m['ent']
                if e['type']=='MINION' and e['zone']=='GRAVEYARD': seq.append(e)
            # also nested in DEATHS
            nested=[ch['ent'] for ch in n['children'] if ch['kind']=='TRIGGER' and ch['ent']['type']=='MINION']
            sides=[e['ctrl'] for e in seq]
            if len(set(sides))==2:
                att=c.attacks[n['nat']-1]['ent']['ctrl'] if n['nat']>0 else None
                first=sides[0]
                R['first=attacker' if first==att else 'first=defender']+=1
                ids=[e['id'] for e in seq]
                R['ids sorted' if ids==sorted(ids) else 'ids not sorted']+=1
                if len(ex)<6: ex.append((p.split('/')[-2][-8:],c.turn,'att',att,[(e['ctrl'],e['id'],e['card']) for e in seq]))
            # within side order
            for s in set(sides):
                ids=[e['id'] for e in seq if e['ctrl']==s]
                if len(ids)>1: W['within sorted by id' if ids==sorted(ids) else 'within not sorted']+=1
print(R, W)
for e in ex: print(e)
