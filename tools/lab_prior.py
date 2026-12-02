"""Génère crates/hs-core/src/bg/prior.rs à partir des parties du labo (records.jsonl).

Les tours 1 à 10 viennent du labo (calé sur 7 à 15 vrais boards par tour). Au-delà, les vrais
boards sont trop rares pour caler le labo : on prolonge le tour 10 de x1,5 par tour (le réglage
qui colle le mieux aux 23 projections vérifiées sur les vraies parties).

python3 tools/lab_prior.py <records.jsonl> <prior.rs>
"""
import collections
import json
import sys

import numpy as np

QS = [0.1, 0.25, 0.5, 0.75, 0.9]
LAST_LAB_ROUND = 10
LATE_GROWTH = 1.5

avg, size = collections.defaultdict(list), collections.defaultdict(list)
for line in open(sys.argv[1]):
    r = json.loads(line)
    if r["size"] > 0 and r["round"] <= 15:
        avg[r["round"]].append(r["avg"])
        size[r["round"]].append(r["size"])

rows = []
for t in range(16):
    src = min(max(t, 1), LAST_LAB_ROUND)
    q = np.quantile(avg[src], QS) * LATE_GROWTH ** max(0, t - LAST_LAB_ROUND)
    note = f"{len(avg[t])} boards du labo" if 1 <= t <= LAST_LAB_ROUND else (f"tour {LAST_LAB_ROUND} x{LATE_GROWTH}^{t - LAST_LAB_ROUND}" if t else "comme le tour 1")
    rows.append((t, q, float(np.mean(size[max(t, 1)] or size[1])), note))

out = """//! Boards adverses typiques par tour, appris au labo (parties de bots calées sur les vraies parties
//! de Bébou). Généré par `tools/lab_prior.py` : ne pas modifier à la main.

/// Quantiles des stats moyennes par serviteur
pub const PRIOR_QS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 0.9];

/// Par tour : quantiles (PRIOR_QS) des stats moyennes par serviteur, puis taille moyenne
pub const PRIOR: [([f64; 5], f64); 16] = [
"""
for t, q, s, note in rows:
    out += f"    ([{', '.join(f'{x:.1f}' for x in q)}], {s:.2f}), // tour {t} : {note}\n"
out += "];\n"
open(sys.argv[2], "w").write(out)
print(out)
