# Analyseur HS

Application de bureau Windows qui suit tes parties de **Hearthstone Battlegrounds** en temps réel
et te conseille : classement, boards, et simulation de chaque combat (5 000 combats simulés en
quelques millisecondes).

Elle se met à jour toute seule : quand une nouvelle version est publiée, un bandeau propose
de l'installer.

## Installation

1. Télécharge `Analyseur HS_x.y.z_x64-setup.exe` dans la page **Releases** du dépôt.
2. Lance-le. Windows peut afficher « Windows a protégé votre ordinateur », car l'app n'est pas
   signée par un éditeur reconnu : clique sur « Informations complémentaires », puis « Exécuter quand même ».
3. Ouvre l'app, puis **redémarre Hearthstone** la première fois : l'app active le journal du jeu
   (`log.config`), et Hearthstone ne le lit qu'au démarrage.

## Fonctionnement

L'app lit uniquement le journal que Hearthstone écrit (`Logs/…/Power.log`), comme les deck
trackers. Pas d'injection, pas de lecture mémoire, aucune action dans le jeu.

```
Power.log ─► Tail ─► Parser ─► Tracker BG ─► événements ─► plugins ─► conseils ─► fenêtre
```

| Dossier | Rôle |
|---|---|
| `crates/hs-core` | Le cœur, indépendant de l'interface et testable seul |
| `crates/hs-core/src/powerlog.rs` | Parser incrémental du journal (supporte les reconnexions) |
| `crates/hs-core/src/bg/` | Suivi Battlegrounds : phases, boards, classement, résultats |
| `crates/hs-core/src/sim/` | Simulateur de combat et registre des effets de cartes |
| `crates/hs-core/src/plugins/` | Les fonctionnalités d'analyse (un fichier = un plugin) |
| `src-tauri/` | L'application : fenêtre, surveillance du log, base de cartes, mises à jour |
| `ui/` | L'interface (HTML/CSS/JS, sans framework) |

### Ajouter une fonctionnalité

Créer `crates/hs-core/src/plugins/mon_plugin.rs`, implémenter le trait `Plugin`
(`name`, `title`, `on_event`), puis l'ajouter à `plugins::all()`. Les événements disponibles :
`GameStart`, `ShopStart`, `BoardChanged`, `NextOpponent`, `CombatStart`, `CombatEnd`, `GameEnd`,
`StateChanged`. Un conseil publié avec `ctx.advise(...)` s'affiche automatiquement.

### Ajouter l'effet d'une carte au simulateur

Dans `crates/hs-core/src/sim/effects.rs` : écrire la fonction et l'enregistrer dans
`Effects::new()`. Les versions dorées sont reconnues automatiquement. Les serviteurs à effet
spécial non encore simulés sont signalés dans l'interface.

## Développement

Prérequis : Rust (stable) et les « Build Tools » de Visual Studio (C++), plus la CLI Tauri :

```bash
cargo install tauri-cli --version "^2" --locked
cargo tauri dev                  # lance l'app en mode développement
cargo test -p hs-core            # tests du cœur
HS_TEST_LOGS=chemin/vers/logs cargo test -p hs-core --release   # rejoue de vrais Power.log
cargo run -p hs-core --release --example replay -- cards_frFR.json Power.log   # prédictions vs réalité
```

## Publier une version

1. Changer `version` dans `src-tauri/Cargo.toml` (ex. `0.2.0`).
2. Committer et pousser sur `main`.
3. GitHub Actions voit la nouvelle version, lance les tests, compile l'installateur, le signe,
   crée le tag `v0.2.0` et publie la version. Les apps déjà installées proposent la mise à jour
   au démarrage (puis toutes les 6 heures).

Prérequis côté dépôt (une seule fois) : le secret `TAURI_SIGNING_PRIVATE_KEY` contenant la clé
privée de signature des mises à jour. **Sans cette clé, plus aucune mise à jour ne peut être
publiée pour les installations existantes** : garde-la précieusement, hors du dépôt.

## Ce que simule le moteur

- **Règles** : ordre d'attaque, Provocation, Camouflage, Bouclier divin, Toxicité, Venimeux, Furie des
  vents et Méga-furie, Réincarnation (stats imprimées), limite de 7 serviteurs, plafond de dégâts.
- **Déclencheurs** : Début du combat, Ralliement, « quand un allié attaque », « après avoir attaqué »,
  Vengeance, râles d'agonie (et Titus), « quand un allié meurt », Réincarnation, invocations, dégâts
  infligés, gemmes de sang, auras de combat (Bêtes, Morts-vivants, Scarabées).
- **Cartes** : les 303 serviteurs du pool actuel sont classés. Ceux qui agissent en combat sont
  simulés, versions dorées comprises (d'après leur propre texte). Les autres sont marqués sans effet
  en combat (taverne, main, coéquipier). Les valeurs qui grandissent pendant la partie (Scarabées,
  Ralliements, Vengeance…) sont lues dans le log (`TAG_SCRIPT_DATA_NUM_1..4`).
- **Ta main** : utilisée par les effets qui en dépendent (Éclaireur volage, Fourrageur, Mrrrglr…).
- **Pouvoirs héroïques** : Illidan, Ragnaros, Al'Akir, Mukla (Cire), Phylactère, Pousse-toi de là,
  Fervolupe/Force Foudrepique, Ozumat, Onyxia, Rage.

Pas encore simulés (signalés dans l'interface quand ils sont en jeu) : les **bibelots** à effet de
combat, quelques pouvoirs liés à un choix fait en taverne, les **anomalies**, et la main de
l'adversaire (inconnue).

Mettre à jour les données de cartes après un patch : `pip install -U hearthstone-data` puis
`python tools/gen_sdn_defaults.py`. Le test `every_pool_minion_is_classified` liste les nouveautés.

Illustrations et données de cartes : [HearthstoneJSON](https://hearthstonejson.com). Hearthstone et
ses illustrations © Blizzard Entertainment. Projet non affilié à Blizzard.
