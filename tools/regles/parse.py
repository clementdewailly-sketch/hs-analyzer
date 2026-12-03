"""Lecture des combats du Power.log : événements de combat dans l'ordre du serveur."""
import re, json, glob, sys
ENT = re.compile(r"\[entityName=(.*?) id=(\d+) zone=(\w+) zonePos=(\d+) cardId=(\S*) player=(\d+)\]")
def ent_id(s):
    m = ENT.search(s)
    if m: return int(m.group(2))
    m = re.match(r"\s*(\d+)\s*$", s)
    return int(m.group(1)) if m else None

def events(path):
    """Yield (depth, kind, data) for GameState lines."""
    cur = None
    for line in open(path, errors='ignore'):
        i = line.find('GameState.DebugPrintPower() - ')
        if i < 0: continue
        body = line[i+30:].rstrip('\n')
        depth = (len(body) - len(body.lstrip(' '))) // 4
        b = body.strip()
        if b.startswith('CREATE_GAME'):
            cur = None
            yield depth, 'game', None
            continue
        if b.startswith('FULL_ENTITY') or b.startswith('SHOW_ENTITY') or b.startswith('CHANGE_ENTITY'):
            m = re.search(r"(?:ID=(\d+)|Entity=(\[.*?\]|\d+)) CardID=(\S*)", b)
            eid = int(m.group(1)) if m.group(1) else ent_id(m.group(2))
            cur = eid
            yield depth, 'create', (eid, m.group(3))
        elif b.startswith('tag=') and cur is not None:
            m = re.match(r"tag=(\S+) value=(\S+)", b)
            if m: yield depth, 'tag', (cur, m.group(1), m.group(2))
        elif b.startswith('TAG_CHANGE'):
            cur = None
            m = re.match(r"TAG_CHANGE Entity=(.*) tag=(\S+) value=(\S+)", b)
            if m:
                e = m.group(1)
                eid = ent_id(e) if e.startswith('[') else (e if not e.isdigit() else int(e))
                yield depth, 'tag', (eid, m.group(2), m.group(3))
        elif b.startswith('BLOCK_START'):
            cur = None
            m = re.match(r"BLOCK_START BlockType=(\w+) Entity=(\[.*?\]|\S+)", b)
            e = m.group(2)
            yield depth, 'block', (m.group(1), ent_id(e) if (e.startswith('[') or e.isdigit()) else e)
        elif b.startswith('BLOCK_END'):
            cur = None
            yield depth, 'end', None
        elif b.startswith('META_DATA'):
            cur = None
            m = re.match(r"META_DATA - Meta=(\w+) Data=(-?\d+)", b)
            if m: yield depth, 'meta', (m.group(1), int(m.group(2)))
        else:
            cur = None if not b.startswith('Info[') else cur

class State:
    def __init__(s):
        s.e = {}
    def get(s, eid):
        return s.e.setdefault(eid, {'id': eid})
    def apply(s, kind, data):
        if kind == 'create':
            d = s.get(data[0]); d['card'] = data[1]
        elif kind == 'tag':
            eid, tag, val = data
            if isinstance(eid, int):
                v = int(val) if val.lstrip('-').isdigit() else val
                s.get(eid)[tag] = v
    def board(s, ctrl):
        b = [d for d in s.e.values() if d.get('ZONE') == 'PLAY' and d.get('CARDTYPE') == 'MINION' and d.get('CONTROLLER') == ctrl]
        return sorted(b, key=lambda d: d.get('ZONE_POSITION', 0))
