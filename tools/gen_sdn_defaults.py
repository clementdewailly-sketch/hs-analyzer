"""Génère crates/hs-core/src/sim/defaults.rs à partir des données du jeu (paquet hearthstone-data) :
- SDN : valeurs par défaut des {0}..{3} (TAG_SCRIPT_DATA_NUM_1..4), quand le log ne les donne pas ;
- GOLDEN : carte dorée -> carte normale ;
- MINIONS : stats et mots-clés imprimés des serviteurs BG (jetons compris), pour les invocations.
À relancer après un gros patch :
    pip install -U hearthstone-data && python tools/gen_sdn_defaults.py"""
from pathlib import Path
from hearthstone import cardxml
from hearthstone.enums import GameTag, CardType

db, _ = cardxml.load(locale="enUS")
by_dbf = {c.dbf_id: c for c in db.values()}
tags = [GameTag(2), GameTag(3), GameTag(2889), GameTag(2919)]
bg = [c for c in sorted(db.values(), key=lambda c: c.id) if c.id.startswith(("BG", "TB_Bacon"))]

sdn, golden, minions = [], [], []
for c in bg:
    v = [c.tags.get(t) or 0 for t in tags]
    if any(v):
        sdn.append(f'    ("{c.id}", [{v[0]}, {v[1]}, {v[2]}, {v[3]}]),')
    g = by_dbf.get(c.tags.get(GameTag(1429)))
    if g:
        golden.append(f'    ("{g.id}", "{c.id}"),')
    if c.type == CardType.MINION:
        flags = 0
        for bit, t in enumerate(("TAUNT", "DIVINE_SHIELD", "REBORN", "VENOMOUS", "POISONOUS", "WINDFURY", "DEATHRATTLE", "BACON_RALLY", "IS_BACON_POOL_MINION", "STEALTH", "MEGA_WINDFURY", "IS_BACON_DUOS_EXCLUSIVE", "KEYWORD_RESILIENT")):
            gt = getattr(GameTag, t, None)
            if gt is not None and c.tags.get(gt):
                flags |= 1 << bit
        races = ",".join(r.name for r in c.races)
        minions.append(f'    ("{c.id}", {c.atk}, {c.health}, {c.tags.get(GameTag.TECH_LEVEL) or 1}, "{races}", {flags}),')

import re
combat_kw = re.compile(r"Start of Combat|in combat|this combat|Avenge|Deathrattle|Reborn|attacks|dies|Divine Shield|summon", re.I)
trinkets = [f'    "{c.id}",' for c in bg if c.type == CardType.BATTLEGROUND_TRINKET and combat_kw.search(c.description or "")]

out = Path(__file__).resolve().parents[1] / "crates/hs-core/src/sim/defaults.rs"
import hearthstone_data
out.write_text(
    "//! Généré par tools/gen_sdn_defaults.py — ne pas modifier à la main.\n"
    f"//! Source : hearthstone-data {getattr(hearthstone_data, '__version__', '')}\n\n"
    "pub const SDN: &[(&str, [i32; 4])] = &[\n" + "\n".join(sdn) + "\n];\n\n"
    "pub const GOLDEN: &[(&str, &str)] = &[\n" + "\n".join(golden) + "\n];\n\n"
    "/// (id, attaque, vie, niveau, races, drapeaux : bit 0 Provocation, 1 Bouclier divin, 2 Réincarnation,\n"
    "/// 3 Venimeux, 4 Toxicité, 5 Furie des vents, 6 Râle d'agonie, 7 Ralliement, 8 pool, 9 Camouflage, 10 Méga-furie)\n"
    "/// Bibelots dont le texte peut agir en combat (pas encore simulés)\n"
    "pub const COMBAT_TRINKETS: &[&str] = &[\n" + "\n".join(trinkets) + "\n];\n\n"
    "pub const MINIONS: &[(&str, i32, i32, i32, &str, u32)] = &[\n" + "\n".join(minions) + "\n];\n",
    encoding="utf-8",
)
print(len(sdn), "SDN,", len(golden), "dorées,", len(minions), "serviteurs ->", out)
