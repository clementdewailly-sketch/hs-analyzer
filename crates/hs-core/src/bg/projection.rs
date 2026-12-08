//! Projection des boards adverses : ce qu'un adversaire a probablement construit depuis
//! la dernière fois qu'on l'a vu.
//!
//! On part du dernier board vu, puis on applique ce qu'on observe dans le classement :
//! tours écoulés, niveau de taverne actuel, triples réalisés depuis, série en cours, et les
//! types qu'il joue. Trois scénarios (prudent, médian, fort) couvrent l'incertitude.
//!
//! La vitesse de croissance par niveau de taverne est apprise par l'IA locale à chaque fois
//! qu'on revoit un adversaire (`observe`) ; avant ça, des valeurs de départ servent.

use std::sync::RwLock;

use rand::rngs::SmallRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};

use crate::bg::pool::{Odds, Pool};
use crate::bg::prior::{PRIOR as PRIOR_TABLE, PRIOR_QS};
use crate::bg::view::{HeroView, KnownBoard};
use crate::sim::{Effects, Minion};

const MAX_BOARD: usize = 7;

/// Poids des valeurs de départ face aux observations (en nombre d'observations)
const PRIOR: f64 = 15.0;
/// Observations gardées par tour
const KEEP: usize = 300;
/// Réglages des projections, calés sur les vraies parties (`examples/lobby_data.rs`).
///
/// Le total des stats d'un board suit une courbe par tour ; un joueur s'en écarte selon ce qu'on a vu
/// de lui (qui s'estompe) et ce que dit le classement : PV, niveau de taverne et triples comparés
/// au reste du lobby. Tout se compte en logarithme (un écart de 0,1 ≈ 10 % de stats en plus).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Params {
    /// Courbe des stats totales : log S = a·t² + b·t + c (tour plafonné à 16)
    pub curve: [f64; 3],
    /// Part de l'écart vu qu'il garde (multipliée par `persist` à chaque tour écoulé)
    pub seen: f64,
    pub persist: f64,
    /// Par PV d'avance sur la moyenne du lobby
    pub hp: f64,
    /// Par niveau de taverne d'avance (l'or est parti dans la taverne plutôt que le board)
    pub tier: f64,
    /// Par triple d'avance
    pub triple: f64,
    pub bias: f64,
    /// Par combat de série en cours (victoires +, défaites −), bornée à ±5
    #[serde(default)]
    pub streak: f64,
    /// Par défaite subie depuis le début de la partie
    #[serde(default)]
    pub losses: f64,
    /// Écart type de ce qu'on ne peut pas savoir, et position des trois scénarios (en écarts types)
    pub sigma: f64,
    pub z: [f64; 3],
}

/// Recalage du 03/12/2026 sur 10 journaux (43 combats contre un adversaire revu, `proj_check`) :
/// le spécialiste des adversaires trouvait le board vu trop pesant (−0,77) et la série oubliée
/// (+0,09). Board vu 0,77 → 0,15 et série 0,09 : Brier 0,200 → 0,183.
const STREAK: f64 = 0.09;

pub const PARAMS: Params = Params {
    curve: [-0.0128, 0.6820, 0.3695],
    seen: 0.15,
    persist: 0.9,
    hp: 0.0091,
    tier: -0.105,
    triple: 0.067,
    bias: 0.037,
    streak: STREAK,
    losses: 0.0,
    sigma: 0.6,
    z: [-1.2, 0.0, 1.2],
};

impl Params {
    /// log des stats totales d'un board typique à ce tour
    pub fn typical(&self, turn: i64) -> f64 {
        let t = turn.clamp(1, 16) as f64;
        self.curve[0] * t * t + self.curve[1] * t + self.curve[2]
    }

    /// log des stats totales attendues pour ce joueur maintenant
    pub fn expected(&self, kb: &KnownBoard, now: &Now) -> f64 {
        let seen: i32 = kb.board.iter().map(|m| m.atk + m.hp).sum();
        let age = (now.turn - kb.turn).max(0) as i32;
        let edge = if seen > 0 { (seen as f64).ln() - self.typical(kb.turn) } else { 0.0 };
        self.typical(now.turn)
            + self.bias
            + self.seen * edge * self.persist.powi(age)
            + self.hp * now.hp_rel
            + self.tier * now.tier_rel
            + self.triple * now.trip_rel
            + self.streak * now.streak.clamp(-5, 5) as f64
            + self.losses * now.losses as f64
    }
}

fn turn_idx(turn: i64) -> usize {
    turn.clamp(0, 15) as usize
}

/// Boards adverses observés : stats moyennes par serviteur et taille, par tour.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Growth {
    pub avg: Vec<Vec<f32>>,
    pub size: Vec<Vec<u8>>,
    /// Écarts (en log) entre le board attendu et celui vraiment rencontré, les plus récents
    #[serde(default)]
    pub resid: Vec<f32>,
}

impl Growth {
    fn ready(&mut self) {
        self.avg.resize(16, Vec::new());
        self.size.resize(16, Vec::new());
    }

    pub fn samples(&self) -> usize {
        self.avg.iter().map(Vec::len).sum()
    }

    /// Quantile des stats moyennes par serviteur à ce tour (q dans 0..1).
    pub fn quantile(&self, turn: i64, q: f64) -> f64 {
        let t = turn_idx(turn);
        let prior = prior_quantile(t, q);
        let Some(v) = self.avg.get(t).filter(|v| !v.is_empty()) else { return prior };
        let mut v = v.clone();
        v.sort_by(f32::total_cmp);
        let emp = v[((v.len() - 1) as f64 * q).round() as usize] as f64;
        let n = v.len() as f64;
        (prior * PRIOR + emp * n) / (PRIOR + n)
    }

    /// Corrige les réglages avec les écarts déjà constatés (vite au début, puis de moins en moins).
    pub fn tuned(&self, pr: &Params) -> Params {
        let n = self.resid.len() as f64;
        if n < 3.0 {
            return *pr;
        }
        let mean = self.resid.iter().map(|x| *x as f64).sum::<f64>() / n;
        let var = self.resid.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / (n - 1.0);
        let w = n / (n + 30.0);
        Params { bias: pr.bias + w * mean, sigma: ((1.0 - w) * pr.sigma.powi(2) + w * var).sqrt().clamp(0.3, 1.0), ..*pr }
    }

    /// Un adversaire revu : écart entre ce que les réglages de base attendaient de lui et son vrai board.
    pub fn observe_resid(&mut self, kb: &KnownBoard, now: &Now, real: &[crate::bg::MinionView]) {
        let stats: i32 = real.iter().map(|m| m.atk + m.hp).sum();
        if stats <= 0 || kb.board.is_empty() {
            return;
        }
        self.resid.push(((stats as f64).ln() - PARAMS.expected(kb, now)) as f32);
        if self.resid.len() > KEEP {
            self.resid.remove(0);
        }
    }

    pub fn typical_size(&self, turn: i64) -> f64 {
        let t = turn_idx(turn);
        let Some(v) = self.size.get(t).filter(|v| !v.is_empty()) else { return PRIOR_TABLE[t].1 };
        let n = v.len() as f64;
        let mean = v.iter().map(|x| *x as f64).sum::<f64>() / n;
        (PRIOR_TABLE[t].1 * PRIOR + mean * n) / (PRIOR + n)
    }

    pub fn observe(&mut self, turn: i64, board: &[crate::bg::MinionView]) {
        if board.is_empty() {
            return;
        }
        self.ready();
        let t = turn_idx(turn);
        self.avg[t].push(avg_stats(board) as f32);
        self.size[t].push(board.len() as u8);
        if self.avg[t].len() > KEEP {
            self.avg[t].remove(0);
            self.size[t].remove(0);
        }
    }
}

/// Quantile d'un board typique selon le labo (interpolé entre les quantiles connus).
fn prior_quantile(t: usize, q: f64) -> f64 {
    let (v, _) = &PRIOR_TABLE[t];
    let q = q.clamp(PRIOR_QS[0], PRIOR_QS[4]);
    let i = PRIOR_QS.windows(2).position(|w| q <= w[1]).unwrap_or(3);
    let f = (q - PRIOR_QS[i]) / (PRIOR_QS[i + 1] - PRIOR_QS[i]);
    v[i] + f * (v[i + 1] - v[i])
}

static GROWTH: RwLock<Growth> = RwLock::new(Growth { avg: Vec::new(), size: Vec::new(), resid: Vec::new() });

pub fn growth() -> Growth {
    GROWTH.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn set_growth(g: Growth) {
    if let Ok(mut w) = GROWTH.write() {
        *w = g;
    }
}

/// Enregistre un board adverse vu à ce tour.
pub fn observe(turn: i64, board: &[crate::bg::MinionView]) {
    if let Ok(mut g) = GROWTH.write() {
        g.observe(turn, board);
    }
}

/// Stats moyennes par serviteur (attaque + vie).
pub fn avg_stats(board: &[crate::bg::MinionView]) -> f64 {
    if board.is_empty() {
        return 0.0;
    }
    board.iter().map(|m| (m.atk + m.hp) as f64).sum::<f64>() / board.len() as f64
}

/// Ce qu'on sait d'un adversaire maintenant, situé par rapport au reste du lobby.
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub turn: i64,
    pub tier: i64,
    pub triples: i64,
    /// Écarts à la moyenne des joueurs en vie : PV, niveau de taverne, triples
    pub hp_rel: f64,
    pub tier_rel: f64,
    pub trip_rel: f64,
    /// Série en cours (victoires +, défaites −)
    pub streak: i64,
    /// Défaites subies depuis le début de la partie
    pub losses: i64,
}

impl Now {
    /// Sans le lobby : un joueur dans la moyenne.
    pub fn plain(turn: i64, tier: i64, triples: i64) -> Self {
        Now { turn, tier, triples, ..Default::default() }
    }

    pub fn of(turn: i64, h: &HeroView, lobby: &[HeroView]) -> Self {
        let alive: Vec<&HeroView> = lobby.iter().filter(|x| !x.dead && x.hp > 0).collect();
        let mean = |f: fn(&HeroView) -> f64, own: f64| {
            if alive.is_empty() {
                own
            } else {
                alive.iter().map(|x| f(x)).sum::<f64>() / alive.len() as f64
            }
        };
        let (hp, tier, trip) = (h.hp as f64, h.tier as f64, h.triples as f64);
        Now {
            turn,
            tier: h.tier,
            triples: h.triples,
            hp_rel: hp - mean(|x| x.hp as f64, hp),
            tier_rel: tier - mean(|x| x.tier as f64, tier),
            trip_rel: trip - mean(|x| x.triples as f64, trip),
            streak: h.streak as i64,
            losses: h.losses as i64,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Scenario {
    pub label: &'static str,
    pub weight: f64,
    pub board: Vec<Minion>,
}

impl Scenario {
    pub fn stats(&self) -> i32 {
        self.board.iter().map(|m| m.atk + m.hp).sum()
    }
}

/// Résumé envoyé à l'interface et à Bob.
#[derive(Clone, Debug, Serialize)]
pub struct ScenarioView {
    pub label: &'static str,
    pub weight: f64,
    pub size: usize,
    pub stats: i32,
}

/// Les trois scénarios (ou le board tel quel s'il vient d'être vu).
pub fn project(kb: &KnownBoard, now: &Now, odds: &Odds, pool: &Pool, fx: &Effects, seed: u64) -> Vec<Scenario> {
    let gr = growth();
    project_with(&gr, &gr.tuned(&PARAMS), kb, now, odds, pool, fx, seed)
}

#[allow(clippy::too_many_arguments)]
pub fn project_with(gr: &Growth, pr: &Params, kb: &KnownBoard, now: &Now, odds: &Odds, pool: &Pool, fx: &Effects, seed: u64) -> Vec<Scenario> {
    let seen: Vec<Minion> = kb.board.iter().map(|m| m.to_sim(fx)).collect();
    let age = (now.turn - kb.turn).max(0);
    if age == 0 || seen.is_empty() {
        return vec![Scenario { label: "vu", weight: 1.0, board: seen }];
    }
    let mid = pr.expected(kb, now);
    let new_triples = (now.triples - kb.triples).max(0) as usize;
    // Types joués : ceux qui reviennent au moins deux fois, sinon tous ceux du board.
    let mut counts = [0u32; 16];
    for m in &seen {
        for (b, c) in counts.iter_mut().enumerate() {
            if m.races & (1 << b) != 0 {
                *c += 1;
            }
        }
    }
    let focus = counts.iter().enumerate().filter(|(_, c)| **c >= 2).fold(0u16, |acc, (b, _)| acc | (1 << b));
    let focus = if focus == 0 { seen.iter().fold(0, |acc, m| acc | m.races) } else { focus };
    let tier = now.tier.clamp(1, 6) as i32;
    let typical = gr.typical_size(now.turn).round() as usize;
    let grow = |n: usize| n.max(seen.len()).min(MAX_BOARD);
    let plans: [(&str, f64, f64, usize, usize); 3] = [
        ("prudent", 0.25, pr.z[0], grow(seen.len() + (age as usize).div_ceil(2)).min(grow(typical)), 0),
        ("médian", 0.5, pr.z[1], grow(typical), new_triples),
        ("fort", 0.25, pr.z[2], MAX_BOARD, new_triples + usize::from(age >= 2)),
    ];
    plans
        .iter()
        .enumerate()
        .map(|(k, &(label, weight, z, size, triples))| {
            let mut rng = SmallRng::seed_from_u64(seed.wrapping_mul(31).wrapping_add(k as u64));
            let mut board = seen.clone();
            while board.len() < size {
                let mut pick = None;
                for _ in 0..4 {
                    let shop = odds.sample_shop(tier, &mut rng);
                    if let Some(c) = shop.iter().find(|c| c.races & focus != 0) {
                        pick = Some(c.id.clone());
                        break;
                    }
                    if pick.is_none() {
                        pick = shop.first().map(|c| c.id.clone());
                    }
                }
                let Some(id) = pick else { break };
                let mut m = fx.make(&id);
                m.tier = m.tier.max(1);
                board.push(m);
            }
            // Triples : le meilleur serviteur non doré passe en doré.
            for _ in 0..triples {
                let Some(m) = board.iter_mut().filter(|m| !m.golden).max_by_key(|m| m.atk + m.hp) else { break };
                let base = pool.base_id(&m.card_id).to_string();
                if let Some(g) = pool.golden_of(&base) {
                    m.card_id = g.into();
                }
                m.golden = true;
            }
            // Stats : on amène le total du board à celui visé, en gardant les proportions.
            let target = (mid + z * pr.sigma).exp();
            let cur = board.iter().map(|m| (m.atk + m.hp) as f64).sum::<f64>();
            let f = (target / cur.max(1.0)).max(1.0);
            for m in board.iter_mut() {
                m.atk = ((m.atk as f64 * f).round() as i32).max(m.atk);
                m.hp = ((m.hp as f64 * f).round() as i32).max(m.hp).max(1);
            }
            Scenario { label, weight, board }
        })
        .collect()
}

pub fn views(s: &[Scenario]) -> Vec<ScenarioView> {
    s.iter().map(|s| ScenarioView { label: s.label, weight: s.weight, size: s.board.len(), stats: s.stats() }).collect()
}
