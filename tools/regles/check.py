import os, sys, glob
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from parse import events, State

LOGS = sys.argv[1:] or sorted(glob.glob('Logs/*/Power.log'))

class Combat:
    def __init__(c, turn):
        c.turn = turn; c.pre = None; c.attacks = []; c.top = []

def snapshot(st):
    out = {}
    for d in st.e.values():
        if d.get('ZONE') == 'PLAY' and d.get('CARDTYPE') == 'MINION':
            out.setdefault(d.get('CONTROLLER'), []).append(d)
    return {k: [(d['id'], d.get('card'), d.get('ATK', 0), d.get('HEALTH', 0) - d.get('DAMAGE', 0),
                 d.get('WINDFURY', 0), d.get('ZONE_POSITION', 0)) for d in sorted(v, key=lambda d: d.get('ZONE_POSITION', 0))]
            for k, v in out.items()}

def info(st, eid):
    e = st.e.get(eid, {}) if isinstance(eid, int) else {}
    return dict(id=eid, card=e.get('card'), ctrl=e.get('CONTROLLER'), zone=e.get('ZONE'), pos=e.get('ZONE_POSITION'), type=e.get('CARDTYPE'))

def run(path):
    st = State(); combats = []; cur = None; stack = []
    for depth, kind, data in events(path):
        if kind == 'block':
            node = {'kind': data[0], 'ent': info(st, data[1]), 'dmg_before': None, 'children': [], 'nat': len(cur.attacks) if cur else 0,
                    'board': snapshot(st) if cur is not None and data[0] in ('ATTACK', 'DEATHS') else None, 'damaged': []}
            if stack:
                stack[-1]['children'].append(node)
                for s in stack:
                    if s['kind'] == 'ATTACK' and data[0] == 'TRIGGER': node['dmg_before'] = s.get('dmg', False)
            elif cur is not None:
                cur.top.append(node)
            if cur is not None and data[0] == 'ATTACK':
                cur.attacks.append(node)
            stack.append(node)
            continue
        if kind == 'game':
            st = State(); cur = None; stack = []
            continue
        if kind == 'end':
            if stack: stack.pop()
            continue
        if kind == 'tag' and data[0] == 'GameEntity' and data[1] == 'PROPOSED_DEFENDER' and stack and data[2] != '0':
            for s_ in stack:
                if s_['kind'] == 'ATTACK': s_['def'] = info(st, int(data[2]))
        if kind == 'meta' and data[0] == 'DAMAGE':
            for s in stack: s['dmg'] = True
        if kind == 'tag' and cur is not None and data[1] == 'DAMAGE' and stack:
            stack[-1]['damaged'].append((data[0], int(data[2])))
        if kind == 'tag' and data[0] == 'GameEntity':
            if data[1] == 'TURN':
                t = int(data[2])
                cur = Combat(t) if t % 2 == 0 else None
                if cur: combats.append(cur)
            if data[1] == 'STEP' and data[2] == 'MAIN_START' and cur is not None:
                st.apply(kind, data); cur.pre = snapshot(st); continue
        st.apply(kind, data)
    return combats

if __name__ == '__main__':
    import pickle
    allc = {p: run(p) for p in LOGS}
    pickle.dump(allc, open('/tmp/combats.pkl', 'wb'))
    print(sum(len(v) for v in allc.values()), 'combats')
