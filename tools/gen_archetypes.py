"""Base d'archétypes du conseiller : tools/archetypes/<saison>.txt (noms anglais, rôles) traduit en
identifiants de cartes grâce aux définitions du jeu (paquet hearthstone-data).

    pip install -U hearthstone-data
    python tools/gen_archetypes.py tools/archetypes/s15.txt crates/hs-core/src/bg/archetypes.json
"""
import json
import re
import sys

from hearthstone import cardxml
from hearthstone.enums import CardType, GameTag

TIERS = {"S": 1.0, "A": 0.85, "B": 0.7, "C": 0.55, "-": 0.6}

db, _ = cardxml.load(locale="enUS")
fr, _ = cardxml.load(locale="frFR")


def candidates(name):
    out = []
    for c in db.values():
        if c.name.lower() != name.lower() or not c.id.startswith(("BG", "TB_Bacon")):
            continue
        if c.tags.get(GameTag.PREMIUM) or c.id.endswith("_G") or re.search(r"_G\d*$", c.id):
            continue
        if c.type not in (CardType.MINION, CardType.BATTLEGROUND_SPELL, CardType.SPELL, CardType.HERO_POWER):
            continue
        rank = 0 if c.tags.get(GameTag.IS_BACON_POOL_MINION) else 1
        rank += 0 if c.tags.get(GameTag.TECH_LEVEL) else 2
        out.append((rank, len(c.id), c.id))
    return [i for _, _, i in sorted(out)]


archs, cur, missing = [], None, []
for line in open(sys.argv[1], encoding="utf-8"):
    line = line.strip()
    if not line or line.startswith("# "):
        continue
    if line.startswith("## "):
        name, race, tier, score = [x.strip() for x in line[3:].split("|")]
        cur = {"name": name, "race": race, "rating": TIERS[tier], "score": float(score), "cards": [], "plan": ""}
        archs.append(cur)
        continue
    role, rest = line.split(":", 1)
    if role == "plan":
        cur["plan"] = rest.strip()
        continue
    # Les noms qui contiennent une virgule (« Kalecgos, Arcane Aspect ») sont reconnus en priorité
    parts, buf = [p.strip() for p in rest.split(",")], []
    names, i = [], 0
    while i < len(parts):
        two = f"{parts[i]}, {parts[i + 1]}" if i + 1 < len(parts) else None
        if two and candidates(two):
            names.append(two)
            i += 2
        else:
            names.append(parts[i])
            i += 1
    for n in names:
        ids = candidates(n)
        if not ids:
            missing.append(f"{cur['name']} / {role}: {n}")
            continue
        cur["cards"].append({"id": ids[0], "role": role, "name": fr[ids[0]].name if ids[0] in fr else n})

json.dump(archs, open(sys.argv[2], "w", encoding="utf-8"), ensure_ascii=False, indent=1)
print(f"{len(archs)} archétypes, {sum(len(a['cards']) for a in archs)} cartes")
for m in missing:
    print("introuvable :", m)
