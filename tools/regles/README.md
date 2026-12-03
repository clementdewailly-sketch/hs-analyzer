# Vérifier les règles de combat dans les journaux

Scripts Python qui relisent les `Power.log` pour trancher les règles « à vérifier » du doc de référence
(https://claude.ai/artifact/81Ca1jokVMs2tTus2TsHK9).

    python3 check.py Logs/*/Power.log     # découpe les combats -> /tmp/combats.pkl
    python3 first.py                      # premier attaquant : compté avant ou après le Début du combat ?
    CARDS=cards.json python3 pointer.py   # file d'attaque : « plus à gauche pas encore attaqué » (A) contre pointeur (B)
    python3 deaths.py                     # morts simultanées des deux camps : qui passe en premier ?

Résultats du 03/12/2026 (8 journaux, 94 combats, 1 017 attaques) : premier attaquant compté après le
Début du combat, file d'attaque par pointeur (99 %), Ralliement avant les coups (91/91), morts du camp qui
n'attaque pas en premier (7 cas sur 8).
