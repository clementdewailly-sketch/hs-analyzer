//! Le cerveau de l'IA locale : ce qu'elle a appris et ce qu'elle a remarqué.
//!
//! Il est sauvegardé dans `ia/cerveau.json` ; le rapport lisible dans `ia/rapport.md`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::nn::Mlp;
use crate::bg::{CombatOutcome, CombatSnapshot, MinionView, Outcome};
use crate::sim::SimSummary;

pub type SharedBrain = Arc<Mutex<Brain>>;

const VERSION: u32 = 3;
const FEATURES: usize = 14;
const MAX_SAMPLES: usize = 5000;
const MAX_ISSUES: usize = 300;
/// Exemples avant de comparer le réseau au simulateur
const MIN_SAMPLES: usize = 40;
/// Sous cette probabilité, le résultat réel est jugé « improbable » pour le simulateur
const SURPRISE: f64 = 0.02;

/// Un problème remarqué par l'IA.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Issue {
    pub key: String,
    /// combat_improbable | degats | carte_non_simulee | carte_suspecte | lenteur | erreur | donnees
    pub kind: String,
    /// 1 info, 2 à surveiller, 3 probable bug
    pub severity: u8,
    pub title: String,
    pub detail: String,
    pub count: u32,
    pub first_ts: u64,
    pub last_ts: u64,
    #[serde(default)]
    pub example: Value,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sample {
    pub x: Vec<f64>,
    /// 0 victoire, 1 égalité, 2 défaite
    pub y: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CardStat {
    pub name: String,
    pub seen: u32,
    pub surprises: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GameStat {
    pub ts: u64,
    pub hero: String,
    pub hero_name: String,
    pub place: i64,
    pub duo: bool,
    pub turns: i64,
    pub wins: u32,
    pub ties: u32,
    pub losses: u32,
    /// Type dominant du board final
    pub main_race: String,
    /// Débrief : tours au niveau du conseil, tours analysés
    #[serde(default)]
    pub advice: (u32, u32),
    /// Place prévue par le labo au dernier combat
    #[serde(default)]
    pub forecast: Option<f64>,
    /// Notée avant une remise à zéro de l'IA : le rejeu de son journal la corrige
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

/// Le conseiller a-t-il été suivi, et avec quel résultat ?
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlanStat {
    pub turns: u32,
    pub followed: u32,
    /// [victoires, égalités, défaites] quand le plan est suivi / ignoré
    pub followed_results: [u32; 3],
    pub ignored_results: [u32; 3],
}

/// Qualité des projections de boards adverses.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjStat {
    pub n: u32,
    /// Board réel entre le scénario prudent et le fort
    pub inside: u32,
    /// Somme de |ln(médian / réel)| et de même pour l'ancienne méthode (+1/+1 par tour)
    pub log_err: f64,
    pub old_log_err: f64,
    /// Dernières projections : (tour, héros, réel, prudent, médian, fort)
    pub recent: Vec<(i64, String, i32, i32, i32, i32)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Brain {
    pub version: u32,
    pub combats: u32,
    /// Issues les plus probables du simulateur qui étaient justes
    pub sim_hits: u32,
    /// Somme des scores de Brier du simulateur
    pub sim_brier: f64,
    /// Calibration : par tranche de 10 % de victoire prédite, [combats, victoires]
    pub calibration: [[u32; 2]; 10],
    pub samples: Vec<Sample>,
    pub net: Option<Mlp>,
    /// Pertes logarithmiques mesurées sur les exemples mis de côté
    pub net_logloss: f64,
    pub sim_logloss: f64,
    pub net_better: bool,
    pub cards: HashMap<String, CardStat>,
    /// Cartes avec effet non simulé : id -> (nom, fois vues en combat)
    pub unmodeled: HashMap<String, (String, u32)>,
    pub issues: Vec<Issue>,
    pub games: Vec<GameStat>,
    pub plans: PlanStat,
    /// Journaux Hearthstone déjà appris
    pub processed_logs: HashSet<String>,
    /// Boards adverses typiques par tour (projections)
    #[serde(default)]
    pub growth: crate::bg::projection::Growth,
    #[serde(default)]
    pub projections: ProjStat,
    /// Ce que fait chaque carte pendant le recrutement, mesuré dans le journal
    #[serde(default)]
    pub tavern: crate::bg::tavernfx::Table,
    /// Bonus de la taverne par type (offres comparées à leurs stats imprimées)
    #[serde(default)]
    pub shop_boost: crate::bg::tavernfx::ShopBoost,
    /// Les spécialistes (un par problème majeur)
    #[serde(default)]
    pub experts: super::experts::Experts,
    #[serde(skip)]
    dir: Option<PathBuf>,
}

fn now() -> u64 {
    crate::plugins::now_ms()
}

/// Probabilités lissées (un simulateur certain à 100 % rendrait la perte infinie).
fn smooth(p: [f64; 3]) -> [f64; 3] {
    p.map(|v| 0.94 * v + 0.02)
}

fn result_index(r: &Outcome) -> usize {
    match r {
        Outcome::Win => 0,
        Outcome::Tie => 1,
        Outcome::Loss => 2,
    }
}

fn stats(b: &[MinionView]) -> i32 {
    b.iter().map(|m| m.atk + m.hp).sum()
}

impl Brain {
    pub fn load(dir: &Path) -> Brain {
        let mut b: Brain = std::fs::read_to_string(dir.join("cerveau.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if b.version < 3 {
            // Avant la v3, les victoires contre un fantôme passaient pour des égalités et la place
            // finale pouvait être fausse : on réapprend tout depuis les journaux. Les parties notées
            // restent (avec leurs conseils suivis) et le rejeu de leur journal corrige leurs résultats.
            let mut games = std::mem::take(&mut b.games);
            for g in &mut games {
                g.stale = true;
            }
            b = Brain { games, ..Default::default() };
        }
        if b.version != VERSION {
            // Format changé : on garde les statistiques, le réseau et ses exemples repartent de zéro.
            b.net = None;
            b.net_better = false;
            b.samples.clear();
            b.version = VERSION;
        }
        b.dir = Some(dir.to_path_buf());
        crate::bg::projection::set_growth(b.growth.clone());
        crate::bg::tavernfx::set_table(b.tavern.clone());
        b
    }

    /// Un effet de taverne observé.
    pub fn observe_tavern(&mut self, o: &crate::bg::tavernfx::Observed) {
        self.tavern.observe(o);
        crate::bg::tavernfx::observe(o);
    }

    /// Un board adverse vu à ce tour : il enrichit les boards typiques.
    pub fn observe_board(&mut self, turn: i64, board: &[MinionView]) {
        self.growth.observe(turn, board);
        crate::bg::projection::set_growth(self.growth.clone());
    }

    /// Un adversaire revu : l'écart à ce qu'on attendait de lui recale les projections suivantes.
    pub fn observe_resid(&mut self, kb: &crate::bg::KnownBoard, now: &crate::bg::projection::Now, opp: &crate::bg::HeroView, real: &[MinionView]) {
        self.growth.observe_resid(kb, now, real);
        self.experts.adversaires.observe(kb, now, opp, real);
        crate::bg::projection::set_growth(self.growth.clone());
    }

    /// Compare une projection au board réellement rencontré.
    pub fn observe_projection(&mut self, turn: i64, hero: &str, real: i32, sc: [i32; 3], old: i32) {
        let p = &mut self.projections;
        let lr = |x: i32| ((x.max(1) as f64) / (real.max(1) as f64)).ln().abs();
        p.n += 1;
        p.inside += u32::from(real >= sc[0] && real <= sc[2]);
        p.log_err += lr(sc[1]);
        p.old_log_err += lr(old);
        p.recent.push((turn, hero.to_string(), real, sc[0], sc[1], sc[2]));
        if p.recent.len() > 20 {
            p.recent.remove(0);
        }
        if real > sc[2] * 2 || real * 2 < sc[0] {
            self.issue(
                "projection",
                &format!("proj-{hero}-{turn}"),
                1,
                format!("Board de {hero} mal anticipé au tour {turn}"),
                format!("réel {real} stats, scénarios {} / {} / {}", sc[0], sc[1], sc[2]),
                json!({ "turn": turn, "hero": hero, "real": real, "scenarios": sc }),
            );
        }
    }

    pub fn shared(dir: &Path) -> SharedBrain {
        Arc::new(Mutex::new(Brain::load(dir)))
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Enregistre le cerveau et le rapport (écriture atomique).
    pub fn save(&self) {
        let Some(dir) = &self.dir else { return };
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| {
            let tmp = dir.join("cerveau.json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(self).unwrap_or_default())?;
            std::fs::rename(&tmp, dir.join("cerveau.json"))?;
            std::fs::write(dir.join("rapport.md"), self.report())?;
            self.write_expert_recaps(dir)
        }) {
            log::warn!("Sauvegarde de l'IA impossible : {e}");
        }
    }

    // --- Problèmes ------------------------------------------------------------------

    pub fn issue(&mut self, kind: &str, key: &str, severity: u8, title: String, detail: String, example: Value) {
        let ts = now();
        if let Some(i) = self.issues.iter_mut().find(|i| i.key == key) {
            i.count += 1;
            i.last_ts = ts;
            i.detail = detail;
            i.severity = i.severity.max(severity);
            if !example.is_null() {
                i.example = example;
            }
            return;
        }
        self.issues.push(Issue { key: key.into(), kind: kind.into(), severity, title, detail, count: 1, first_ts: ts, last_ts: ts, example });
        if self.issues.len() > MAX_ISSUES {
            // On oublie d'abord les moins graves et les plus anciens.
            self.issues.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.last_ts.cmp(&a.last_ts)));
            self.issues.truncate(MAX_ISSUES);
        }
    }

    // --- Combats ----------------------------------------------------------------------

    fn features(pred: &SimSummary, snap: &CombatSnapshot, unmodeled: (usize, usize, usize)) -> Vec<f64> {
        let tier = |h: &Option<crate::bg::HeroView>| h.as_ref().map_or(1.0, |h| h.tier as f64) / 6.0;
        vec![
            pred.win,
            pred.tie,
            pred.loss,
            pred.lethal_for_me,
            unmodeled.0 as f64 / 7.0,
            unmodeled.1 as f64 / 7.0,
            snap.turn as f64 / 15.0,
            tier(&snap.me),
            tier(&snap.opponent),
            snap.my_board.len() as f64 / 7.0,
            snap.opp_board.len() as f64 / 7.0,
            ((stats(&snap.my_board) - stats(&snap.opp_board)) as f64 / 60.0).tanh(),
            unmodeled.2 as f64 / 2.0,
            snap.duo.is_some() as u8 as f64,
        ]
    }

    /// Estimation corrigée par le réseau, s'il bat le simulateur sur les exemples mis de côté.
    pub fn predict(&self, pred: &SimSummary, snap: &CombatSnapshot, unmodeled: (usize, usize, usize)) -> Option<[f64; 3]> {
        let net = self.net.as_ref().filter(|_| self.net_better)?;
        let p = net.predict(&Self::features(pred, snap, unmodeled));
        Some([p[0], p[1], p[2]])
    }

    /// Apprend d'un combat terminé et note ce qui cloche.
    /// `unmodeled` : (cartes non simulées chez moi, chez l'adversaire, pouvoirs/bibelots non simulés) ;
    /// `names` : noms des effets non simulés.
    pub fn observe_combat(&mut self, pred: &SimSummary, snap: &CombatSnapshot, o: &CombatOutcome, unmodeled: (usize, usize, usize), names: &[(String, String)]) {
        let y = result_index(&o.result);
        let probs = [pred.win, pred.tie, pred.loss];
        self.combats += 1;
        let best = (0..3).max_by(|a, b| probs[*a].total_cmp(&probs[*b])).unwrap_or(0);
        self.sim_hits += (best == y) as u32;
        self.sim_brier += (0..3).map(|i| (probs[i] - if i == y { 1.0 } else { 0.0 }).powi(2)).sum::<f64>();
        let bin = ((pred.win * 10.0) as usize).min(9);
        self.calibration[bin][0] += 1;
        self.calibration[bin][1] += (y == 0) as u32;

        for (id, name) in names {
            let e = self.unmodeled.entry(id.clone()).or_insert_with(|| (name.clone(), 0));
            e.1 += 1;
        }

        // Résultat que le simulateur jugeait (presque) impossible
        let surprise = probs[y] < SURPRISE;
        if surprise {
            let label = ["une victoire", "une égalité", "une défaite"][y];
            let explained = unmodeled.0 + unmodeled.1 + unmodeled.2 > 0;
            let who = snap.opponent.as_ref().map_or("?".to_string(), |h| h.name.clone());
            let mut detail = format!(
                "Tour {} contre {who} : résultat réel {label}, que le simulateur estimait à {} % (V {:.0} %, É {:.0} %, D {:.0} %).",
                snap.turn,
                format!("{:.1}", probs[y] * 100.0).replace('.', ","),
                pred.win * 100.0,
                pred.tie * 100.0,
                pred.loss * 100.0
            );
            if explained {
                detail.push_str(&format!(" Effets non simulés présents : {}.", names.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")));
            } else {
                detail.push_str(" Aucun effet non simulé : probable erreur de règle ou de lecture du board.");
            }
            let example = json!({ "turn": snap.turn, "pred": probs, "result": y, "damage": o.damage,
                                  "my_board": snap.my_board, "opp_board": snap.opp_board, "powers": snap.hero_powers, "trinkets": snap.trinkets });
            self.issue(
                "combat_improbable",
                &format!("combat:{}:{}", now(), snap.turn),
                if explained { 2 } else { 3 },
                format!("Combat improbable au tour {}", snap.turn),
                detail,
                example,
            );
        }
        // Dégâts que le simulateur ne produit jamais (règle de dégâts ou niveaux mal lus)
        if y == 2 && o.damage > 0 && !pred.damage_taken_dist.is_empty() && pred.lethal_for_me < 0.5 {
            let possible = pred.damage_taken_dist.iter().any(|(d, p)| *d as i64 == o.damage && *p > 0.0);
            let capped = snap.damage_cap > 0 && o.damage >= snap.damage_cap;
            if !possible && !capped {
                let mut dist = pred.damage_taken_dist.clone();
                dist.sort_by(|a, b| b.1.total_cmp(&a.1));
                let prevus: Vec<String> = dist.iter().take(4).map(|(d, p)| format!("{d} ({:.0} %)", p * 100.0)).collect();
                self.issue(
                    "degats",
                    &format!("degats:{}:{}", now(), snap.turn),
                    2,
                    format!("Dégâts inattendus au tour {}", snap.turn),
                    format!("Tu as perdu {} PV ; le simulateur prévoyait plutôt : {}.", o.damage, prevus.join(", ")),
                    json!({ "turn": snap.turn, "damage": o.damage, "dist": pred.damage_taken_dist, "opp_board": snap.opp_board }),
                );
            }
        }
        // Statistiques par carte : une carte souvent présente lors des surprises est suspecte
        for m in snap.my_board.iter().chain(&snap.opp_board) {
            let base = m.card_id.trim_end_matches("_G").to_string();
            let c = self.cards.entry(base).or_insert_with(|| CardStat { name: m.name.clone(), ..Default::default() });
            c.seen += 1;
            c.surprises += surprise as u32;
        }

        // Les spécialistes des combats et des synergies
        self.experts.combats.observe(probs, y, snap, names);
        self.experts.synergies.observe_combat(&snap.my_board, pred.win + pred.tie / 2.0, [1.0, 0.5, 0.0][y]);

        // Apprentissage
        let x = Self::features(pred, snap, unmodeled);
        let mut t = [0.0; 3];
        t[y] = 1.0;
        let net = self.net.get_or_insert_with(|| Mlp::new(&[FEATURES, 16, 3], 0x7a7e));
        for _ in 0..3 {
            net.train(&x, &t, 0.01);
        }
        self.samples.push(Sample { x, y });
        if self.samples.len() > MAX_SAMPLES {
            self.samples.remove(0);
        }
        if self.samples.len() >= MIN_SAMPLES && self.samples.len() % 20 == 0 {
            self.retrain();
        }
    }

    /// Réentraîne le réseau et le compare au simulateur sur un exemple sur cinq mis de côté.
    pub fn retrain(&mut self) {
        let (train, hold): (Vec<&Sample>, Vec<&Sample>) = {
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for (i, s) in self.samples.iter().enumerate() {
                if i % 5 == 4 { b.push(s) } else { a.push(s) }
            }
            (a, b)
        };
        // Assez d'exemples de contrôle pour que la comparaison veuille dire quelque chose
        if hold.len() < 25 {
            self.net_better = false;
            return;
        }
        let mut net = Mlp::new(&[FEATURES, 16, 3], 0x7a7e + self.samples.len() as u64);
        use rand::seq::SliceRandom;
        use rand::SeedableRng;
        let mut rng = rand::rngs::SmallRng::seed_from_u64(self.samples.len() as u64);
        let mut order: Vec<usize> = (0..train.len()).collect();
        let epochs = if train.len() < 1000 { 60 } else { 20 };
        for _ in 0..epochs {
            order.shuffle(&mut rng);
            for &i in &order {
                let mut t = [0.0; 3];
                t[train[i].y] = 1.0;
                net.train(&train[i].x, &t, 0.005);
            }
        }
        let ll = |p: [f64; 3], y: usize| -smooth(p)[y].ln();
        let (mut net_ll, mut sim_ll) = (0.0, 0.0);
        for s in &hold {
            let p = net.predict(&s.x);
            net_ll += ll([p[0], p[1], p[2]], s.y);
            sim_ll += ll([s.x[0], s.x[1], s.x[2]], s.y);
        }
        let n = hold.len() as f64;
        self.net_logloss = net_ll / n;
        self.sim_logloss = sim_ll / n;
        // Le réseau ne prend la main que s'il fait nettement mieux que le simulateur seul.
        self.net_better = self.net_logloss < self.sim_logloss * 0.95;
        self.net = Some(net);
    }

    // --- Parties et conseils --------------------------------------------------------

    pub fn observe_game(&mut self, g: GameStat) {
        // Une partie déjà notée, rejouée depuis son journal : on corrige ses résultats.
        if let Some(old) = self.games.iter_mut().find(|o| o.stale && o.hero == g.hero && o.turns == g.turns && o.duo == g.duo) {
            old.place = g.place;
            old.wins = g.wins;
            old.ties = g.ties;
            old.losses = g.losses;
            old.main_race = g.main_race;
            old.stale = false;
            return;
        }
        self.games.push(g);
    }

    /// Un tour enregistré : les achats nourrissent le spécialiste de la taverne.
    pub fn observe_turn(&mut self, r: &crate::bg::TurnRecord) {
        self.experts.taverne.observe_turn(r);
    }

    pub fn observe_plan(&mut self, followed: bool, result: Option<&Outcome>) {
        self.plans.turns += 1;
        self.plans.followed += followed as u32;
        if let Some(r) = result {
            let i = result_index(r);
            if followed {
                self.plans.followed_results[i] += 1;
            } else {
                self.plans.ignored_results[i] += 1;
            }
        }
    }

    /// Place moyenne et nombre de parties avec ce héros (hors Duo).
    pub fn hero_record(&self, hero: &str) -> Option<(f64, usize)> {
        let base = |h: &str| h.split("_SKIN").next().unwrap_or(h).to_string();
        let mine: Vec<&GameStat> = self.games.iter().filter(|g| !g.duo && g.place > 0 && base(&g.hero) == base(hero)).collect();
        (!mine.is_empty()).then(|| (mine.iter().map(|g| g.place as f64).sum::<f64>() / mine.len() as f64, mine.len()))
    }

    pub fn accuracy(&self) -> Option<f64> {
        (self.combats > 0).then(|| self.sim_hits as f64 / self.combats as f64)
    }

    /// Cartes souvent présentes lors des combats improbables.
    pub fn suspects(&self) -> Vec<(&String, &CardStat)> {
        let mut v: Vec<(&String, &CardStat)> = self.cards.iter().filter(|(_, c)| c.seen >= 4 && c.surprises as f64 / c.seen as f64 >= 0.25).collect();
        v.sort_by(|a, b| (b.1.surprises as f64 / b.1.seen as f64).total_cmp(&(a.1.surprises as f64 / a.1.seen as f64)));
        v
    }

    /// Tout ce que l'écran « Progrès » montre : parties, conseils suivis, fiabilité de l'IA.
    pub fn progress(&self) -> Value {
        let mut issues: Vec<&Issue> = self.issues.iter().collect();
        issues.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.count.cmp(&a.count)).then(b.last_ts.cmp(&a.last_ts)));
        let mut unmodeled: Vec<(&String, &(String, u32))> = self.unmodeled.iter().collect();
        unmodeled.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
        let p = &self.projections;
        json!({
            "games": self.games,
            "plans": self.plans,
            "combats": self.combats,
            "accuracy": self.accuracy(),
            "brier": (self.combats > 0).then(|| self.sim_brier / self.combats as f64),
            "calibration": self.calibration,
            "net_active": self.net_better,
            "samples": self.samples.len(),
            "min_samples": MIN_SAMPLES,
            "net_logloss": self.net_logloss,
            "sim_logloss": self.sim_logloss,
            "projections": { "n": p.n, "inside": p.inside, "err": (p.n > 0).then(|| (p.log_err / p.n as f64).exp()), "old_err": (p.n > 0).then(|| (p.old_log_err / p.n as f64).exp()) },
            "tavern_effects": self.tavern.0.len(),
            "logs": self.processed_logs.len(),
            "issues": issues.iter().take(12).map(|i| json!({ "title": i.title, "detail": i.detail, "severity": i.severity, "count": i.count, "kind": i.kind })).collect::<Vec<_>>(),
            "issue_count": self.issues.len(),
            "unmodeled": unmodeled.iter().take(10).map(|(_, (n, c))| json!({ "name": n, "count": c })).collect::<Vec<_>>(),
            "report": self.dir.as_ref().map(|d| d.join("rapport.md").display().to_string()),
            "experts": self.expert_recaps().iter().map(|r| r.to_json()).collect::<Vec<_>>(),
        })
    }

    /// Résumé court pour l'interface.
    pub fn summary(&self) -> Value {
        let mut top: Vec<&Issue> = self.issues.iter().collect();
        top.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.count.cmp(&a.count)).then(b.last_ts.cmp(&a.last_ts)));
        let mut unmodeled: Vec<(&String, &(String, u32))> = self.unmodeled.iter().collect();
        unmodeled.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
        json!({
            "combats": self.combats,
            "games": self.games.len(),
            "accuracy": self.accuracy(),
            "net_active": self.net_better,
            "samples": self.samples.len(),
            "min_samples": MIN_SAMPLES,
            "net_logloss": self.net_logloss,
            "sim_logloss": self.sim_logloss,
            "issues": top.iter().take(4).map(|i| json!({ "title": i.title, "detail": i.detail, "severity": i.severity, "count": i.count })).collect::<Vec<_>>(),
            "issue_count": self.issues.len(),
            "unmodeled": unmodeled.iter().take(5).map(|(_, (n, c))| json!({ "name": n, "count": c })).collect::<Vec<_>>(),
            "report": self.dir.as_ref().map(|d| d.join("rapport.md").display().to_string()),
            "experts": self.expert_recaps().iter().map(|r| r.to_json()).collect::<Vec<_>>(),
        })
    }

    /// Rapport complet, en Markdown.
    pub fn report(&self) -> String {
        let mut r = String::new();
        let pct = |x: f64| format!("{:.0} %", x * 100.0);
        r.push_str("# Rapport de l'IA locale (le Tavernier)\n\n");
        r.push_str(&format!(
            "Appris de **{} combats** et **{} parties**. Journaux Hearthstone appris : {}.\n\n",
            self.combats,
            self.games.len(),
            self.processed_logs.len()
        ));

        r.push_str("## Fiabilité du simulateur\n\n");
        if let Some(a) = self.accuracy() {
            r.push_str(&format!(
                "- Issue la plus probable juste : {} des combats ; score de Brier moyen {:.3} (0 = parfait).\n",
                pct(a),
                self.sim_brier / self.combats.max(1) as f64
            ));
        }
        if self.samples.len() >= MIN_SAMPLES && self.net_logloss > 0.0 {
            r.push_str(&format!(
                "- Réseau de neurones : perte {:.3} contre {:.3} pour le simulateur seul sur les combats mis de côté. {}\n",
                self.net_logloss,
                self.sim_logloss,
                if self.net_better { "Il corrige les estimations affichées." } else { "Il ne fait pas encore mieux : estimations du simulateur conservées." }
            ));
        } else {
            r.push_str(&format!("- Réseau de neurones : en apprentissage ({} / {} combats).\n", self.samples.len(), MIN_SAMPLES));
        }
        r.push_str("\n| Victoire prédite | Combats | Victoires réelles |\n|---|---|---|\n");
        for (i, [n, w]) in self.calibration.iter().enumerate() {
            if *n > 0 {
                r.push_str(&format!("| {}–{} % | {n} | {} |\n", i * 10, i * 10 + 10, pct(*w as f64 / *n as f64)));
            }
        }

        let mut issues: Vec<&Issue> = self.issues.iter().collect();
        issues.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.last_ts.cmp(&a.last_ts)));
        r.push_str("\n## Projections des boards adverses\n\n");
        let p = &self.projections;
        if p.n == 0 {
            r.push_str("Pas encore de projection vérifiée (il faut recroiser un adversaire déjà vu).\n");
        } else {
            let f = |s: f64| (s / p.n as f64).exp();
            r.push_str(&format!(
                "{} projections vérifiées : board réel entre le scénario prudent et le fort dans {} des cas ; écart du scénario médian x{:.2} (ancienne méthode x{:.2}).\n\n",
                p.n,
                pct(p.inside as f64 / p.n as f64),
                f(p.log_err),
                f(p.old_log_err)
            ));
            r.push_str("| Tour | Héros | Réel | Prudent | Médian | Fort |\n|---|---|---|---|---|---|\n");
            for (t, h, real, a, m, s) in p.recent.iter().rev().take(10) {
                r.push_str(&format!("| {t} | {h} | {real} | {a} | {m} | {s} |\n"));
            }
        }
        r.push_str(&format!("\nBoards adverses typiques appris ({} boards) : stats moyennes par serviteur.\n\n", self.growth.samples()));
        r.push_str("| Tour | Vus | Bas (q25) | Médian | Haut (q80) | Taille |\n|---|---|---|---|---|---|\n");
        for t in 1..=15 {
            let n = self.growth.avg.get(t as usize).map_or(0, Vec::len);
            r.push_str(&format!(
                "| {t} | {n} | {:.1} | {:.1} | {:.1} | {:.1} |\n",
                self.growth.quantile(t, 0.25),
                self.growth.quantile(t, 0.5),
                self.growth.quantile(t, 0.8),
                self.growth.typical_size(t)
            ));
        }

        r.push_str("\n## Effets en taverne mesurés\n\n");
        let mut fx: Vec<(&String, &crate::bg::tavernfx::Stat)> = self.tavern.0.iter().filter(|(_, s)| s.n >= 2 && !s.summary().is_empty()).collect();
        if fx.is_empty() {
            r.push_str("Pas encore assez d'effets observés.\n");
        } else {
            fx.sort_by(|a, b| b.1.n.cmp(&a.1.n));
            r.push_str("Ce que chaque carte a fait pendant le recrutement, en moyenne par déclenchement (d'après le journal).\n\n| Carte | Déclenchement | Vu | Tour moyen | Effet |\n|---|---|---|---|---|\n");
            for (k, s) in fx.iter().take(60) {
                let (id, kind) = k.split_once('|').unwrap_or((k, ""));
                let kind = if kind == "POWER" { "jouée" } else { "déclenchée" };
                let name = if s.name.is_empty() { id.to_string() } else { format!("{} ({id})", s.name) };
                r.push_str(&format!("| {name} | {kind} | {} | {:.1} | {} |\n", s.n, s.turns as f64 / s.n as f64, s.summary()));
            }
        }
        r.push_str("\n## Bonus de la taverne observés\n\nÉcart moyen (attaque + vie) entre les offres de Bob et leurs stats imprimées, par type.\n\n| Type | Tours 1-4 | Tours 5-8 | Tours 9-12 | Tours 13+ |\n|---|---|---|---|---|\n");
        for race in self.shop_boost.0.keys() {
            let cell = |t: std::ops::RangeInclusive<i64>| self.shop_boost.average(race, t).map_or("—".into(), |(v, n)| format!("{v:+.1} ({n})"));
            r.push_str(&format!("| {race} | {} | {} | {} | {} |\n", cell(1..=4), cell(5..=8), cell(9..=12), cell(13..=40)));
        }

        r.push_str(&format!("\n## Problèmes détectés ({})\n\n", issues.len()));
        for i in issues.iter().take(40) {
            let sev = ["", "info", "à surveiller", "probable bug"][i.severity.min(3) as usize];
            let times = if i.count > 1 { format!(" (×{})", i.count) } else { String::new() };
            r.push_str(&format!("- **{}**{times} [{sev}, {}] {}\n", i.title, i.kind, i.detail));
        }

        let mut unmodeled: Vec<(&String, &(String, u32))> = self.unmodeled.iter().collect();
        unmodeled.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
        r.push_str("\n## Effets non simulés les plus fréquents\n\n");
        for (id, (name, n)) in unmodeled.iter().take(25) {
            r.push_str(&format!("- {name} (`{id}`) : {n} combats\n"));
        }

        r.push_str("\n## Cartes suspectes\n\nCartes souvent présentes quand le résultat réel était improbable pour le simulateur.\n\n");
        for (id, c) in self.suspects().iter().take(20) {
            r.push_str(&format!("- {} (`{id}`) : {} combats improbables sur {}\n", c.name, c.surprises, c.seen));
        }

        r.push_str("\n## Ce qui marche pour toi\n\n");
        let solo: Vec<&GameStat> = self.games.iter().filter(|g| !g.duo && g.place > 0).collect();
        if !solo.is_empty() {
            r.push_str(&format!("- Place moyenne en solo : {:.2} sur {} parties.\n", solo.iter().map(|g| g.place as f64).sum::<f64>() / solo.len() as f64, solo.len()));
            let mut by: HashMap<&str, (f64, u32, &str)> = HashMap::new();
            for g in &solo {
                let e = by.entry(g.hero.as_str()).or_insert((0.0, 0, g.hero_name.as_str()));
                e.0 += g.place as f64;
                e.1 += 1;
            }
            let mut heroes: Vec<_> = by.into_iter().collect();
            heroes.sort_by(|a, b| (a.1 .0 / a.1 .1 as f64).total_cmp(&(b.1 .0 / b.1 .1 as f64)));
            for (_, (sum, n, name)) in heroes.iter().take(10) {
                r.push_str(&format!("- {name} : place moyenne {:.1} ({n} partie{})\n", sum / *n as f64, if *n > 1 { "s" } else { "" }));
            }
            let mut races: HashMap<&str, (f64, u32)> = HashMap::new();
            for g in solo.iter().filter(|g| !g.main_race.is_empty()) {
                let e = races.entry(g.main_race.as_str()).or_default();
                e.0 += g.place as f64;
                e.1 += 1;
            }
            for (race, (sum, n)) in races {
                r.push_str(&format!("- Board final {race} : place moyenne {:.1} ({n})\n", sum / n as f64));
            }
        }
        let p = &self.plans;
        if p.turns > 0 {
            let wr = |x: &[u32; 3]| {
                let n = x.iter().sum::<u32>();
                if n == 0 { "—".to_string() } else { format!("{} de victoires sur {n}", pct(x[0] as f64 / n as f64)) }
            };
            r.push_str(&format!(
                "- Plan du tour suivi {} fois sur {} ; suivi : {} ; ignoré : {}.\n",
                p.followed,
                p.turns,
                wr(&p.followed_results),
                wr(&p.ignored_results)
            ));
        }

        if let Some(dir) = &self.dir {
            if let Ok(err) = std::fs::read_to_string(dir.join("erreurs.log")) {
                let last: Vec<&str> = err.lines().rev().take(10).collect();
                if !last.is_empty() {
                    r.push_str("\n## Erreurs internes récentes\n\n");
                    for l in last {
                        r.push_str(&format!("- {l}\n"));
                    }
                }
            }
        }
        r
    }
}
