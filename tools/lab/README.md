# Le labo

Des parties complètes de Battlegrounds jouées par des bots (`crates/hs-core/src/lab`), calées sur
les vraies parties, pour tester et régler les projections et les estimations de l'app.

```sh
# 1. Ce que montrent les vraies parties (boards par tour, niveaux et PV du lobby)
cargo run --release -p hs-core --example reality -- cards_frFR.json real.json Power.log...
# Variables : LAB_EFFECTS=<cerveau.json> (effets de taverne mesurés et bonus de la taverne, carte par
# carte) et LAB_TEXT=<facteur> (effets lus dans le texte des cartes jamais vues, 3,5 au dernier calage)
# 2. Caler le labo dessus (courbes de niveau, budget de stats par tour, dispersion, coût du niveau)
cargo run --release -p hs-core --example lab -- calibrate cards_frFR.json real.json tools/lab
# 3. Jouer, exporter records.jsonl, tester et régler les projections
cargo run --release -p hs-core --example lab -- run cards_frFR.json tools/lab 4000
# 4. Boards typiques pour l'app
python3 tools/lab_prior.py tools/lab/records.jsonl crates/hs-core/src/bg/prior.rs
```

`config.json` et `calibrage.md` : le dernier calage (v0.8 : LAB_EFFECTS + LAB_TEXT=3.5 ; les effets des cartes
suffisent jusqu'au tour 8, le budget global ne sert plus qu'à partir du tour 9). `records.jsonl` n'est pas versionné (gros).
