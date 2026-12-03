//! Les spécialistes : une IA par problème majeur de la simulation.
//!
//! Chacun apprend de tes vraies parties (et du labo pour certains), juge où en est son problème
//! (à corriger, à l'étude, réglé) et écrit son récap dans `ia/specialistes/<id>.md`, relu par
//! Claude à chaque mise à jour. Quand un problème est réglé, on décide ensemble si le spécialiste
//! reste ou s'en va. Bob, lui, reste dédié aux échanges entre le joueur et le simulateur.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::brain::Brain;
use super::context::race_fr;
use crate::bg::cardtext::{self, KW_BATTLECRY, KW_DEATHRATTLE, KW_END_TURN, KW_SHIELD};
use crate::bg::projection::{Now, PARAMS};
use crate::bg::{CombatSnapshot, HeroView, KnownBoard, MinionView, TurnRecord};
use crate::sim::engine::RACES;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Status {
    #[serde(rename = "a_corriger")]
    Fix,
    #[serde(rename = "a_l_etude")]
    Study,
    #[serde(rename = "regle")]
    Done,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Fix => "À corriger",
            Status::Study => "À l'étude",
            Status::Done => "Réglé : à décider si on le garde",
        }
    }
}

/// Le récap d'un spécialiste.
pub struct Recap {
    pub id: &'static str,
    pub name: &'static str,
    /// Catégorie du projet (voir `claude/categories.md`)
    pub category: &'static str,
    pub problem: &'static str,
    pub status: Status,
    /// Le constat principal, en une phrase
    pub headline: String,
    /// Le détail (Markdown)
    pub body: String,
}

impl Recap {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "category": self.category, "problem": self.problem,
                "status": self.status, "status_label": self.status.label(), "headline": self.headline })
    }

    pub fn markdown(&self, date: &str) -> String {
        format!(
            "# {} ({})\n\n**Problème suivi** : {}\n\n**État** : {}\n\n**En bref** : {}\n\n{}\n\n_Mis à jour le {date}._\n",
            self.name,
            self.category,
            self.problem,
            self.status.label(),
            self.headline,
            self.body.trim_end()
        )
    }
}

/// Une moyenne qui se cumule, avec son erreur type.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Acc {
    pub n: u32,
    pub sum: f64,
    pub sq: f64,
}

impl Acc {
    pub fn add(&mut self, x: f64) {
        self.n += 1;
        self.sum += x;
        self.sq += x * x;
    }
    pub fn mean(&self) -> f64 {
        self.sum / self.n.max(1) as f64
    }
    pub fn se(&self) -> f64 {
        if self.n < 2 {
            return f64::INFINITY;
        }
        let n = self.n as f64;
        ((self.sq / n - self.mean().powi(2)).max(0.0) / (n - 1.0)).sqrt()
    }
    /// L'écart est-il net (au-delà de deux erreurs types) ?
    pub fn clear(&self) -> bool {
        self.n >= 10 && self.mean().abs() > 2.0 * self.se()
    }
    fn show(&self, digits: usize) -> String {
        if self.n == 0 {
            return "—".into();
        }
        let se = if self.se().is_finite() { format!(" ± {:.*}", digits, self.se()) } else { String::new() };
        format!("{:+.*}{se} ({} cas)", digits, self.mean(), self.n).replace('.', ",")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Experts {
    #[serde(default)]
    pub synergies: Synergies,
    #[serde(default)]
    pub adversaires: Adversaires,
    #[serde(default)]
    pub combats: Combats,
    #[serde(default)]
    pub taverne: Taverne,
    #[serde(default)]
    pub labo: Labo,
}

impl Brain {
    /// Les récaps de tous les spécialistes.
    pub fn expert_recaps(&self) -> Vec<Recap> {
        let e = &self.experts;
        vec![e.synergies.recap(), e.adversaires.recap(), e.combats.recap(self), e.taverne.recap(self), e.labo.recap()]
    }

    /// Écrit `specialistes/<id>.md` et `specialistes/index.md`.
    pub fn write_expert_recaps(&self, dir: &std::path::Path) -> std::io::Result<()> {
        let d = dir.join("specialistes");
        std::fs::create_dir_all(&d)?;
        let date = date(crate::plugins::now_ms());
        let recaps = self.expert_recaps();
        let mut index = String::from("# Les spécialistes de Bob's Blessing\n\nUne IA par problème majeur de la simulation. Chacune écrit son récap dans ce dossier.\n\n| Spécialiste | Catégorie | État | En bref |\n|---|---|---|---|\n");
        for r in &recaps {
            std::fs::write(d.join(format!("{}.md", r.id)), r.markdown(&date))?;
            index.push_str(&format!("| [{}]({}.md) | {} | {} | {} |\n", r.name, r.id, r.category, r.status.label(), r.headline.replace('|', "/")));
        }
        index.push_str(&format!("\n_Mis à jour le {date}._\n"));
        std::fs::write(d.join("index.md"), index)
    }
}

/// Date (UTC) d'un horodatage en millisecondes, au format jj/mm/aaaa hh:mm.
fn date(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    // Jours depuis 1970 → date civile (algorithme de Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}/{m:02}/{y} {:02}:{:02} UTC", secs % 86_400 / 3600, secs % 3600 / 60)
}

/// Nombre à la française (virgule décimale).
fn fr(x: f64, digits: usize) -> String {
    format!("{x:.digits$}").replace('.', ",")
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

// --- Synergies (CON) ------------------------------------------------------------------

/// Primes de synergie essayées au labo (équivalent PV par lien).
const WEIGHTS: [f64; 3] = [0.2, 0.4, 0.8];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Synergies {
    /// Combats réels selon les liens de synergie de mon board (0, 1-2, 3-5, 6 et plus) :
    /// résultat réel moins résultat prévu par le simulateur (1 victoire, 0,5 égalité, 0 défaite)
    pub by_links: [Acc; 4],
    /// Même écart, pour les boards où une famille (type ou mécanique) a au moins 2 liens
    pub by_family: BTreeMap<String, Acc>,
    /// Essais au labo, sur une même partie : place avec la prime moins place sans
    pub trials: BTreeMap<String, Acc>,
    pub next: usize,
}

fn family_names(refs: u16) -> Vec<String> {
    let mut v: Vec<String> = RACES[..11].iter().enumerate().filter(|(i, _)| refs & (1 << i) != 0).map(|(_, r)| race_fr(r).to_string()).collect();
    for (bit, name) in [(KW_DEATHRATTLE, "Râles d'agonie"), (KW_BATTLECRY, "Cris de guerre"), (KW_SHIELD, "Bouclier divin"), (KW_END_TURN, "Effets de fin de tour")] {
        if refs & bit != 0 {
            v.push(name.into());
        }
    }
    v
}

impl Synergies {
    pub fn observe_combat(&mut self, board: &[MinionView], expected: f64, actual: f64) {
        let items: Vec<(u16, u16, u16)> = board.iter().map(crate::bg::advisor::link_bits).collect();
        let links = crate::bg::advisor::links(&items);
        let total: usize = links.iter().map(|(_, n)| (*n).min(4)).sum();
        let bucket = match total {
            0 => 0,
            1..=2 => 1,
            3..=5 => 2,
            _ => 3,
        };
        let gap = actual - expected;
        self.by_links[bucket].add(gap);
        let mut fams: Vec<String> = links.iter().filter(|(_, n)| *n >= 2).flat_map(|(i, _)| family_names(items[*i].1)).collect();
        fams.sort();
        fams.dedup();
        for f in fams {
            self.by_family.entry(f).or_default().add(gap);
        }
    }

    /// La prime à essayer au prochain essai du labo.
    pub fn next_weight(&mut self) -> f64 {
        let w = WEIGHTS[self.next % WEIGHTS.len()];
        self.next += 1;
        w
    }

    pub fn trial(&mut self, weight: f64, without: usize, with: usize) {
        self.trials.entry(format!("{weight:.1}")).or_default().add(with as f64 - without as f64);
    }

    fn recap(&self) -> Recap {
        let mut b = String::from("## Dans tes vraies parties\n\nRésultat réel moins résultat prévu par le simulateur (victoire 1, égalité 0,5, défaite 0), selon les liens de synergie de ton board. Positif : le simulateur sous-estime ces boards.\n\n| Liens | Écart |\n|---|---|\n");
        for (label, a) in ["aucun", "1 à 2", "3 à 5", "6 et plus"].iter().zip(&self.by_links) {
            b.push_str(&format!("| {label} | {} |\n", a.show(2)));
        }
        let mut fams: Vec<(&String, &Acc)> = self.by_family.iter().filter(|(_, a)| a.n >= 3).collect();
        fams.sort_by(|x, y| y.1.n.cmp(&x.1.n));
        if !fams.is_empty() {
            b.push_str("\n| Famille (au moins 2 liens) | Écart |\n|---|---|\n");
            for (f, a) in fams.iter().take(10) {
                b.push_str(&format!("| {f} | {} |\n", a.show(2)));
            }
        }
        b.push_str("\n## Au labo\n\nMême partie jouée deux fois par le joueur guidé : place avec une prime par lien de synergie, moins place sans. Négatif : la prime fait gagner des places.\n\n| Prime (PV par lien) | Écart de place |\n|---|---|\n");
        for w in WEIGHTS {
            let a = self.trials.get(&format!("{w:.1}")).cloned().unwrap_or_default();
            b.push_str(&format!("| {} | {} |\n", fr(w, 1), a.show(2)));
        }
        let better: Vec<String> = self.trials.iter().filter(|(_, a)| a.clear() && a.mean() < 0.0).map(|(w, _)| w.replace('.', ",")).collect();
        let worse = self.trials.values().filter(|a| a.clear() && a.mean() > 0.0).count();
        let real_off: Vec<String> = ["aucun", "1 à 2", "3 à 5", "6 et plus"].iter().zip(&self.by_links).filter(|(_, a)| a.clear()).map(|(l, a)| format!("{l} ({:+.2})", a.mean())).collect();
        let tested = self.trials.values().map(|a| a.n).min().unwrap_or(0);
        let (status, headline) = if !better.is_empty() {
            (Status::Fix, format!("Au labo, une prime de {} PV par lien fait gagner des places : à remettre dans le conseiller.", better.join(" / ")))
        } else if !real_off.is_empty() {
            (Status::Fix, format!("Dans tes parties, le simulateur se trompe nettement sur les boards à liens : {}.", real_off.join(", ")))
        } else if tested >= 100 && self.trials.len() >= WEIGHTS.len() {
            (Status::Done, format!("Aucune prime de synergie ne fait mieux que le conseiller actuel ({worse} sur {} font pire).", WEIGHTS.len()))
        } else {
            (Status::Study, format!("Pas encore d'écart net : {} combats réels, {} essais au labo.", self.by_links.iter().map(|a| a.n).sum::<u32>(), self.trials.values().map(|a| a.n).sum::<u32>()))
        };
        b.push_str("\n## Ce que je propose\n\n");
        b.push_str(match status {
            Status::Fix => "- Revoir la valeur des synergies dans le conseiller (prime par lien, ou ce que le simulateur ne voit pas dans ces boards).\n",
            Status::Done => "- Garder le conseiller tel quel ; on peut retirer ce spécialiste ou le garder en veille.\n",
            Status::Study => "- Continuer à mesurer : il faut une centaine d'essais par prime et plusieurs combats par famille.\n",
        });
        Recap { id: "synergies", name: "Spécialiste des synergies", category: "CON", problem: "Les synergies sont-elles bien comptées par le conseiller et par le simulateur ?", status, headline, body: b }
    }
}

// --- Adversaires (ADV) ----------------------------------------------------------------

/// Un adversaire revu : ce qu'on savait de lui, et l'écart (log) entre son vrai board et l'attendu.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OppRow {
    pub turn: i64,
    /// Écart du board vu à la courbe, estompé par le temps écoulé
    pub seen: f64,
    pub hp_rel: f64,
    pub tier_rel: f64,
    pub trip_rel: f64,
    pub streak: i32,
    pub losses: i32,
    pub resid: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Adversaires {
    pub rows: Vec<OppRow>,
}

const OPP_ROWS: usize = 3000;
const OPP_FEATURES: [&str; 6] = ["board vu", "PV d'avance", "niveaux d'avance", "triples d'avance", "série", "défaites"];

impl Adversaires {
    pub fn observe(&mut self, kb: &KnownBoard, now: &Now, opp: &HeroView, real: &[MinionView]) {
        let stats: i32 = real.iter().map(|m| m.atk + m.hp).sum();
        let seen: i32 = kb.board.iter().map(|m| m.atk + m.hp).sum();
        if stats <= 0 || seen <= 0 {
            return;
        }
        let age = (now.turn - kb.turn).max(0) as i32;
        self.rows.push(OppRow {
            turn: now.turn,
            seen: ((seen as f64).ln() - PARAMS.typical(kb.turn)) * PARAMS.persist.powi(age),
            hp_rel: now.hp_rel,
            tier_rel: now.tier_rel,
            trip_rel: now.trip_rel,
            streak: opp.streak,
            losses: opp.losses,
            resid: (stats as f64).ln() - PARAMS.expected(kb, now),
        });
        if self.rows.len() > OPP_ROWS {
            self.rows.remove(0);
        }
    }

    fn x(r: &OppRow) -> [f64; 7] {
        [1.0, r.seen, r.hp_rel, r.tier_rel, r.trip_rel, r.streak as f64, r.losses as f64]
    }

    fn recap(&self) -> Recap {
        let n = self.rows.len();
        let mut all = Acc::default();
        let mut by_turn = [Acc::default(), Acc::default(), Acc::default(), Acc::default()];
        for r in &self.rows {
            all.add(r.resid);
            by_turn[match r.turn {
                ..=4 => 0,
                5..=8 => 1,
                9..=12 => 2,
                _ => 3,
            }]
            .add(r.resid);
        }
        let sd = (all.sq / all.n.max(1) as f64 - all.mean().powi(2)).max(0.0).sqrt();
        let mut b = format!(
            "## Écart au modèle\n\nÉcart en log entre le vrai board d'un adversaire revu et ce que le modèle attendait (0,1 ≈ 10 % de stats). Le modèle se recale déjà tout seul sur la moyenne ; ce qui suit dit s'il faut changer ses poids.\n\n- {n} adversaires revus ; écart moyen {}, dispersion {} (×{}).\n\n| Tours | Écart |\n|---|---|\n",
            all.show(2),
            fr(sd, 2),
            fr(sd.exp(), 2)
        );
        for (l, a) in ["1 à 4", "5 à 8", "9 à 12", "13 et plus"].iter().zip(&by_turn) {
            b.push_str(&format!("| {l} | {} |\n", a.show(2)));
        }
        let fit = (n >= 30).then(|| ridge(&self.rows.iter().map(Self::x).collect::<Vec<_>>(), &self.rows.iter().map(|r| r.resid).collect::<Vec<_>>(), 3.0)).flatten();
        let mut strong: Vec<String> = Vec::new();
        if let Some((w, se)) = &fit {
            b.push_str("\n## Poids à corriger\n\nCorrection suggérée à ajouter au poids actuel de chaque info (régression sur l'écart). Nette quand elle dépasse deux erreurs types.\n\n| Info | Correction | Nette ? |\n|---|---|---|\n");
            for (k, name) in OPP_FEATURES.iter().enumerate() {
                let c = w[k + 1];
                let net = c.abs() > 2.0 * se[k + 1];
                let signed = if c >= 0.0 { format!("+{}", fr(c, 3)) } else { fr(c, 3) };
                if net {
                    strong.push(format!("{name} ({signed})"));
                }
                b.push_str(&format!("| {name} | {signed} ± {} | {} |\n", fr(se[k + 1], 3), if net { "oui" } else { "non" }));
            }
        }
        let (status, headline) = if n < 30 {
            (Status::Study, format!("{n} adversaires revus : il en faut au moins 30 pour juger les poids."))
        } else if !strong.is_empty() {
            (Status::Fix, format!("Poids à revoir : {}.", strong.join(", ")))
        } else if sd <= 0.45 {
            (Status::Done, format!("Écart ×{} : au niveau du bruit incompressible, aucun poids à revoir.", fr(sd.exp(), 2)))
        } else {
            (Status::Study, format!("Écart ×{} sur {n} adversaires, aucun poids nettement faux pour l'instant.", fr(sd.exp(), 2)))
        };
        b.push_str("\n## Ce que je propose\n\n");
        b.push_str(match status {
            Status::Fix => "- Ajouter les corrections nettes aux poids de `projection::PARAMS`, puis vérifier avec `proj_check`.\n",
            Status::Done => "- Rien à changer ; on peut retirer ce spécialiste ou le garder en veille.\n",
            Status::Study => "- Continuer à collecter ; les lignes sont dans `cerveau.json` (`experts.adversaires.rows`) pour un recalage complet.\n",
        });
        Recap {
            id: "adversaires",
            name: "Spécialiste des adversaires",
            category: "ADV",
            problem: "Le board projeté de chaque adversaire est-il juste, et chaque info du classement a-t-elle le bon poids ?",
            status,
            headline,
            body: b,
        }
    }
}

/// Régression ridge (l'ordonnée n'est pas pénalisée) : poids et erreurs types.
fn ridge(x: &[[f64; 7]], y: &[f64], lambda: f64) -> Option<(Vec<f64>, Vec<f64>)> {
    const K: usize = 7;
    let mut a = [[0.0; K]; K];
    let mut v = [0.0; K];
    for (r, t) in x.iter().zip(y) {
        for i in 0..K {
            v[i] += r[i] * t;
            for j in 0..K {
                a[i][j] += r[i] * r[j];
            }
        }
    }
    for (i, row) in a.iter_mut().enumerate().skip(1) {
        row[i] += lambda;
    }
    let inv = invert(a)?;
    let w: Vec<f64> = (0..K).map(|i| (0..K).map(|j| inv[i][j] * v[j]).sum()).collect();
    let n = x.len() as f64;
    let rss: f64 = x.iter().zip(y).map(|(r, t)| (t - (0..K).map(|i| r[i] * w[i]).sum::<f64>()).powi(2)).sum();
    let s2 = rss / (n - K as f64).max(1.0);
    let se = (0..K).map(|i| (s2 * inv[i][i]).max(0.0).sqrt()).collect();
    Some((w, se))
}

fn invert<const K: usize>(mut a: [[f64; K]; K]) -> Option<[[f64; K]; K]> {
    let mut inv = [[0.0; K]; K];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for c in 0..K {
        let p = (c..K).max_by(|x, y| a[*x][c].abs().total_cmp(&a[*y][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        inv.swap(c, p);
        let d = a[c][c];
        for j in 0..K {
            a[c][j] /= d;
            inv[c][j] /= d;
        }
        for r in 0..K {
            if r != c {
                let f = a[r][c];
                for j in 0..K {
                    a[r][j] -= f * a[c][j];
                    inv[r][j] -= f * inv[c][j];
                }
            }
        }
    }
    Some(inv)
}

// --- Combats (SIM) --------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Improbable {
    pub turn: i64,
    /// Probabilité que le simulateur donnait au vrai résultat
    pub prob: f64,
    pub result: String,
    pub mine: Vec<String>,
    pub theirs: Vec<String>,
    pub unknown: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Combats {
    /// Derniers combats : (issue la plus probable juste, Brier, effet non simulé présent)
    pub recent: VecDeque<(bool, f64, bool)>,
    pub improbable: VecDeque<Improbable>,
}

const RECENT: usize = 100;

impl Combats {
    pub fn observe(&mut self, probs: [f64; 3], y: usize, snap: &CombatSnapshot, unknown: &[(String, String)]) {
        let best = (0..3).max_by(|a, b| probs[*a].total_cmp(&probs[*b])).unwrap_or(0);
        let brier = (0..3).map(|i| (probs[i] - f64::from(u8::from(i == y))).powi(2)).sum();
        self.recent.push_back((best == y, brier, !unknown.is_empty()));
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        if probs[y] < 0.1 {
            let names = |b: &[MinionView]| b.iter().map(|m| format!("{}{} {}/{}", m.name, if m.golden { " (doré)" } else { "" }, m.atk, m.hp)).collect();
            self.improbable.push_back(Improbable {
                turn: snap.turn,
                prob: probs[y],
                result: ["victoire", "égalité", "défaite"][y].into(),
                mine: names(&snap.my_board),
                theirs: names(&snap.opp_board),
                unknown: unknown.iter().map(|(_, n)| n.clone()).collect(),
            });
            if self.improbable.len() > 20 {
                self.improbable.pop_front();
            }
        }
    }

    fn recap(&self, brain: &Brain) -> Recap {
        let n = self.recent.len();
        let acc = self.recent.iter().filter(|r| r.0).count() as f64 / n.max(1) as f64;
        let brier = self.recent.iter().map(|r| r.1).sum::<f64>() / n.max(1) as f64;
        let unknown = self.recent.iter().filter(|r| r.2).count();
        let mut b = format!(
            "## Justesse\n\n- {n} derniers combats : issue la plus probable juste dans {}, Brier {} (0 = parfait), {unknown} avec un effet non simulé.\n",
            pct(acc),
            fr(brier, 3)
        );
        if let Some(a) = brain.accuracy() {
            b.push_str(&format!("- Depuis le début : {} sur {} combats.\n", pct(a), brain.combats));
        }
        b.push_str("\n| Victoire prévue | Combats | Gagnés |\n|---|---|---|\n");
        for (i, c) in brain.calibration.iter().enumerate().filter(|(_, c)| c[0] > 0) {
            b.push_str(&format!("| {}-{} % | {} | {} |\n", i * 10, i * 10 + 10, c[0], pct(c[1] as f64 / c[0] as f64)));
        }
        // Cartes plus souvent là que les autres quand le simulateur se trompe
        let (seen, surprises) = brain.cards.values().fold((0u32, 0u32), |a, c| (a.0 + c.seen, a.1 + c.surprises));
        let base = surprises as f64 / seen.max(1) as f64;
        let mut sus: Vec<(&String, f64, u32, u32)> = brain
            .cards
            .values()
            .filter(|c| c.surprises >= 2 && c.seen >= 4 && base > 0.0)
            .map(|c| (&c.name, c.surprises as f64 / c.seen as f64 / base, c.surprises, c.seen))
            .filter(|s| s.1 >= 2.0)
            .collect();
        sus.sort_by(|a, b| b.1.total_cmp(&a.1));
        if !sus.is_empty() {
            b.push_str("\n## Cartes suspectes\n\nPrésentes dans les combats ratés bien plus souvent que la moyenne.\n\n| Carte | Fois plus souvent | Combats ratés / vus |\n|---|---|---|\n");
            for (name, lift, s, n) in sus.iter().take(8) {
                b.push_str(&format!("| {name} | ×{} | {s} / {n} |\n", fr(*lift, 1)));
            }
        }
        let mut un: Vec<&(String, u32)> = brain.unmodeled.values().collect();
        un.sort_by(|a, b| b.1.cmp(&a.1));
        if !un.is_empty() {
            b.push_str("\n## Effets non simulés vus en combat\n\n");
            for (name, c) in un.iter().take(10) {
                b.push_str(&format!("- {name} : {c} fois\n"));
            }
        }
        if !self.improbable.is_empty() {
            b.push_str("\n## Derniers combats improbables\n\n");
            for i in self.improbable.iter().rev().take(5) {
                b.push_str(&format!(
                    "- Tour {} : {} prévue à {} %.\n  - Moi : {}\n  - Lui : {}\n",
                    i.turn,
                    i.result,
                    fr(i.prob * 100.0, 1),
                    i.mine.join(", "),
                    i.theirs.join(", ")
                ));
                if !i.unknown.is_empty() {
                    b.push_str(&format!("  - Non simulé : {}\n", i.unknown.join(", ")));
                }
            }
        }
        let (status, headline) = if n < 30 {
            (Status::Study, format!("{n} combats récents : pas encore assez pour juger."))
        } else if acc < 0.85 || unknown * 10 > n {
            (Status::Fix, format!("Issue juste dans {} des {n} derniers combats ; {unknown} avec un effet non simulé.", pct(acc)))
        } else if acc >= 0.9 && unknown == 0 {
            (Status::Done, format!("Issue juste dans {} des {n} derniers combats, aucun effet non simulé.", pct(acc)))
        } else {
            (Status::Study, format!("Issue juste dans {} des {n} derniers combats ; {unknown} avec un effet non simulé.", pct(acc)))
        };
        b.push_str("\n## Ce que je propose\n\n- Coder en priorité les effets non simulés les plus vus, puis regarder les cartes suspectes dans les combats improbables.\n");
        Recap { id: "combats", name: "Spécialiste des combats", category: "SIM", problem: "Le simulateur prévoit-il juste l'issue des vrais combats ?", status, headline, body: b }
    }
}

// --- Taverne (TAV) --------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Taverne {
    /// Cartes achetées dans tes parties : id → (nom, achats)
    pub bought: BTreeMap<String, (String, u32)>,
}

impl Taverne {
    pub fn observe_turn(&mut self, r: &TurnRecord) {
        for a in r.actions.iter().filter(|a| a.kind == "buy" && !a.card_id.is_empty()) {
            let e = self.bought.entry(a.card_id.trim_end_matches("_G").to_string()).or_insert_with(|| (a.name.clone(), 0));
            e.1 += 1;
        }
    }

    fn recap(&self, brain: &Brain) -> Recap {
        let measured = |id: &str| ["POWER", "TRIGGER"].iter().filter_map(|k| brain.tavern.get(id, k)).map(|s| s.n).sum::<u32>();
        let mut rows: Vec<(&String, &String, u32, &'static str)> = self
            .bought
            .iter()
            .map(|(id, (name, n))| {
                let state = if measured(id) >= 2 {
                    "mesurée"
                } else if cardtext::get(id).is_some() {
                    "lue dans le texte"
                } else if cardtext::unread(id) {
                    "effet non compris"
                } else {
                    "pas d'effet de recrutement"
                };
                (id, name, *n, state)
            })
            .collect();
        rows.sort_by(|a, b| b.2.cmp(&a.2));
        let missing: Vec<&(&String, &String, u32, &str)> = rows.iter().filter(|r| r.3 == "effet non compris" && r.2 >= 2).collect();
        // Ce que le texte annonce contre ce qu'on mesure : le facteur des textes lus
        let mut ratios: Vec<(String, f64)> = Vec::new();
        for (key, s) in &brain.tavern.0 {
            let Some((id, kind)) = key.split_once('|') else { continue };
            let Some(t) = cardtext::get(id).filter(|t| t.kind == kind) else { continue };
            let read = (t.atk + t.hp) as f64 * (s.targets as f64 / s.n.max(1) as f64).max(1.0);
            if s.n >= 3 && read > 0.0 && s.per_trigger() > 0.0 {
                ratios.push((s.name.clone(), s.per_trigger() / read));
            }
        }
        ratios.sort_by(|a, b| a.1.total_cmp(&b.1));
        let median = (!ratios.is_empty()).then(|| ratios[ratios.len() / 2].1);
        let mut b = String::from("## Facteur des textes lus\n\n");
        match median {
            Some(m) => b.push_str(&format!(
                "- {} cartes mesurées et lues : la mesure vaut ×{} ce que dit le texte (médiane) ; le conseiller utilise ×{}.\n",
                ratios.len(),
                fr(m, 1),
                fr(cardtext::TEXT_FACTOR, 1)
            )),
            None => b.push_str("- Aucune carte à la fois mesurée et lue pour l'instant.\n"),
        }
        b.push_str("\n## Cartes achetées dans tes parties\n\n| Carte | Achats | Valeur en taverne |\n|---|---|---|\n");
        for (_, name, n, state) in rows.iter().take(25) {
            b.push_str(&format!("| {name} | {n} | {state} |\n"));
        }
        let off = median.is_some_and(|m| ratios.len() >= 5 && !(0.7..=1.3).contains(&(m / cardtext::TEXT_FACTOR)));
        let (status, headline) = if !missing.is_empty() || off {
            let mut h = Vec::new();
            if !missing.is_empty() {
                h.push(format!("{} carte(s) achetée(s) souvent sans effet compris ({})", missing.len(), missing.iter().take(3).map(|r| r.1.as_str()).collect::<Vec<_>>().join(", ")));
            }
            if let (true, Some(m)) = (off, median) {
                h.push(format!("facteur des textes à revoir (×{} mesuré)", fr(m, 1)));
            }
            let h = h.join(" ; ");
            (Status::Fix, h[..1].to_uppercase() + &h[1..] + ".")
        } else if rows.len() >= 20 {
            (Status::Done, "Toutes les cartes que tu achètes ont une valeur en taverne mesurée ou lue.".into())
        } else {
            (Status::Study, format!("{} cartes achetées suivies, rien de manquant pour l'instant.", rows.len()))
        };
        b.push_str("\n## Ce que je propose\n\n- Apprendre au lecteur de textes les cartes « effet non compris » les plus achetées, et recaler `TEXT_FACTOR` sur la médiane quand il y a assez de cartes.\n");
        Recap { id: "taverne", name: "Spécialiste de la taverne", category: "TAV", problem: "Que rapportent vraiment les cartes pendant la phase de taverne ?", status, headline, body: b }
    }
}

// --- Labo (LAB) -----------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Labo {
    /// Dernier recalage : stats médianes réelles / labo, par tour
    pub gaps: Vec<(usize, f64)>,
    /// Écart moyen (×) à chaque recalage
    pub history: VecDeque<f64>,
    /// Même partie : place du joueur guidé par le conseiller moins place en bot ordinaire
    pub advisor_vs_bot: Acc,
    pub advisor_place: Acc,
}

impl Labo {
    pub fn observe_gaps(&mut self, gaps: Vec<(usize, f64)>) {
        if gaps.is_empty() {
            return;
        }
        let mean = (gaps.iter().map(|(_, r)| r.ln().abs()).sum::<f64>() / gaps.len() as f64).exp();
        self.history.push_back(mean);
        if self.history.len() > 50 {
            self.history.pop_front();
        }
        self.gaps = gaps;
    }

    pub fn trial(&mut self, bot: usize, advisor: usize) {
        self.advisor_vs_bot.add(advisor as f64 - bot as f64);
        self.advisor_place.add(advisor as f64);
    }

    fn recap(&self) -> Recap {
        let mut b = String::from("## Le labo face à tes vraies parties\n\nStats médianes par serviteur : vrais boards / labo (1 = pareil, < 1 : le labo gonfle).\n\n");
        if self.gaps.is_empty() {
            b.push_str("- Pas encore de recalage (il faut des tours avec au moins 8 vrais boards).\n");
        } else {
            b.push_str("| Tour | Réel / labo |\n|---|---|\n");
            for (r, g) in &self.gaps {
                b.push_str(&format!("| {r} | ×{} |\n", fr(*g, 2)));
            }
            let h: Vec<String> = self.history.iter().rev().take(10).map(|x| format!("×{x:.2}").replace('.', ",")).collect();
            b.push_str(&format!("\nÉcart moyen aux derniers recalages (du plus récent) : {}.\n", h.join(", ")));
        }
        b.push_str(&format!(
            "\n## Le conseiller au labo\n\nMême partie, joueur guidé par le conseiller contre le même joueur en bot ordinaire.\n\n- Place moyenne du joueur guidé : {}.\n- Écart de place (négatif : le conseiller fait mieux) : {}.\n",
            if self.advisor_place.n > 0 { fr(self.advisor_place.mean(), 2) } else { "—".into() },
            self.advisor_vs_bot.show(2)
        ));
        let last = self.history.back().copied();
        let (status, headline) = match last {
            None => (Status::Study, "Pas encore de recalage sur tes parties.".to_string()),
            Some(g) if g > 1.3 => (Status::Fix, format!("Le labo s'écarte encore de ×{} de tes vraies parties.", fr(g, 2))),
            Some(g) if g < 1.15 && self.advisor_vs_bot.n >= 50 => (Status::Done, format!("Labo à ×{} de tes parties, et {} essais du conseiller.", fr(g, 2), self.advisor_vs_bot.n)),
            Some(g) => (Status::Study, format!("Labo à ×{} de tes parties ; {} essais du conseiller.", fr(g, 2), self.advisor_vs_bot.n)),
        };
        b.push_str("\n## Ce que je propose\n\n- Tant que l'écart dépasse ×1,15, ne pas se fier aux conclusions de fin de partie du labo ; prochaine étape : donner une main aux bots.\n");
        Recap { id: "labo", name: "Spécialiste du labo", category: "LAB", problem: "Le labo ressemble-t-il assez à tes vraies parties pour juger une stratégie ?", status, headline, body: b }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ridge_finds_a_planted_weight() {
        let x: Vec<[f64; 7]> = (0..200).map(|i| [1.0, (i % 7) as f64 / 3.0, (i % 11) as f64 - 5.0, ((i * 3) % 5) as f64 - 2.0, ((i * 7) % 9) as f64 - 4.0, (i % 3) as f64 - 1.0, (i % 4) as f64]).collect();
        let y: Vec<f64> = x.iter().map(|r| 0.1 + 0.5 * r[1] - 0.02 * r[2]).collect();
        let (w, _) = ridge(&x, &y, 0.0).unwrap();
        assert!((w[1] - 0.5).abs() < 1e-6 && (w[2] + 0.02).abs() < 1e-6);
    }

    #[test]
    fn dates_are_civil() {
        assert_eq!(date(1_796_000_000_000), "30/11/2026 00:53 UTC");
    }
}
