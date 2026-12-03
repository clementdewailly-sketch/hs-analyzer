import os, pickle, sys, collections, json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from check import *
cards={x['id']:x for x in json.load(open(os.environ.get('CARDS', 'cards.json')))}
nm=lambda c:(cards.get(c,{}).get('name') or c or '?')[:16]
allc = pickle.load(open('/tmp/combats.pkl','rb'))
R=collections.Counter(); diffs=[]
for p, cs in allc.items():
    for c in cs:
        st={}
        for k,a in enumerate(c.attacks):
            e=a['ent']
            if e['type']!='MINION': continue
            s=e['ctrl']; b=[x for x in a['board'].get(s,[])]
            S=st.setdefault(s,{'att':set(),'last':None,'lastboard':None,'streak':0})
            ids=[x[0] for x in b]
            # windfury repeat
            if S['last'] in ids and S['streak']==1 and [x for x in b if x[0]==S['last']][0][4]:
                pred=S['last']; predA=predB=pred
            else:
                el=[x for x in b if x[2]>0]
                cand=[x for x in el if x[0] not in S['att']]
                predA=(cand or el or [(None,)])[0][0]
                # B: pointer right of anchor
                start=None
                if S['last'] in ids: start=ids.index(S['last'])+1
                elif S['lastboard']:
                    lb=[x[0] for x in S['lastboard']]; i=lb.index(S['last']) if S['last'] in lb else -1
                    left=[ids.index(x) for x in lb[:i] if x in ids]
                    start=left[-1]+1 if left else 0
                if start is None: predB=predA
                else:
                    right=[x for x in b[start:] if x[2]>0]
                    predB=right[0][0] if right else ((el or [(None,)])[0][0])
            ok=(predA==e['id'], predB==e['id']); R[ok]+=1
            if ok[0]!=ok[1]: diffs.append((p.split('/')[-2][-8:],c.turn,k,s,'real',nm(e['card']),'A',nm(next((x[1] for x in b if x[0]==predA),None)),'B',nm(next((x[1] for x in b if x[0]==predB),None)),[(nm(x[1]),x[0] in S['att']) for x in b]))
            # update
            if S['last']==e['id']: S['streak']+=1
            else: S['streak']=1
            S['att'].add(e['id'])
            if all(x[0] in S['att'] for x in b if x[2]>0): S['att']=set() if S['streak']>1 or True else S['att']
            S['last']=e['id']; S['lastboard']=b
print(R)
for d in diffs[:40]: print(d)
