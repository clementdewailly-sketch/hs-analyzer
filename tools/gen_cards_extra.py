"""Cartes Battlegrounds absentes de HearthstoneJSON (souvent en retard d'un patch), tirées des
définitions de cartes du jeu (paquet hearthstone-data, CardDefs.xml du client) en français.

    pip install -U hearthstone-data
    python tools/gen_cards_extra.py <cards_frFR.json de HearthstoneJSON>
"""
import json
import re
import sys
from pathlib import Path

from hearthstone import cardxml
from hearthstone.enums import CardType, GameTag, Locale

hsjson = {c["id"] for c in json.load(open(sys.argv[1], encoding="utf-8"))}
db, _ = cardxml.load(locale="frFR")
by_dbf = {c.dbf_id: c for c in db.values()}
out = []
for c in sorted(db.values(), key=lambda c: c.id):
    if c.id in hsjson or not c.id.startswith(("BG", "TB_Bacon", "EBG")):
        continue
    gold = by_dbf.get(c.tags.get(GameTag(1429)))
    text = c.strings.get(GameTag.CARDTEXT, {}).get(Locale.frFR, "") if hasattr(c, "strings") else ""
    out.append({
        "id": c.id,
        "dbfId": c.dbf_id,
        "name": c.name,
        "type": c.type.name,
        "attack": c.atk,
        "health": c.health,
        "techLevel": c.tags.get(GameTag.TECH_LEVEL) or 0,
        "races": [r.name for r in c.races if r.name not in ("INVALID", "BLANK")],
        "battlegroundsPremiumDbfId": gold.dbf_id if gold else None,
        "isBattlegroundsPoolMinion": bool(c.tags.get(GameTag.IS_BACON_POOL_MINION)),
        # « @ » sépare la version « mission accomplie » ; « _ » = espace insécable
        "text": re.sub(r"\s+", " ", (text or c.description or "").split("@")[0].replace("_", " ")),
    })
dest = Path(__file__).resolve().parents[1] / "crates/hs-core/src/cards_extra.json"
dest.write_text(json.dumps(out, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
print(f"{len(out)} cartes ajoutées ({dest.stat().st_size // 1024} Ko)")
