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
use crate::bg::view::KnownBoard;
use crate::sim::{Effects, Minion};

const MAX_BOARD: usize = 7;

/// Poids des valeurs de départ face aux observations (en nombre d'observations)
const PRIOR: f64 = 15.0;
/// Observations gardées par tour
const KEEP: usize = 300;
/// Réglages des projections (calés au labo, vérifiés sur les vraies parties).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Params {
    /// Part de l'avance (ou du retard) d'un joueur qu'il garde d'un tour sur l'autre
    pub persist: f64,
    /// Effet d'un combat de plus dans la série (sans défaite ou de défaites)
    pub streak: f64,
    /// Effet d'un triple réalisé depuis
    pub triple: f64,
    /// Quantiles des boards typiques pour les scénarios peu avancé / normal / très avancé
    pub q: [f64; 3],
}

/// Calés au labo (persistance 0,9 et série 0,03 donnent l'écart le plus faible ; un triple se voit
/// déjà dans les stats du board, l'ajouter en plus n'améliore rien).
pub const PARAMS: Params = Params { persist: 0.9, streak: 0.03, triple: 0.0, q: [0.15, 0.5, 0.9] };

fn turn_idx(turn: i64) -> usize {
    turn.clamp(0, 15) as usize
}

/// Boards adverses observés : stats moyennes par serviteur et taille, par tour.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Growth {
    pub avg: Vec<Vec<f32>>,
    pub size: Vec<Vec<u8>>,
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

static GROWTH: RwLock<Growth> = RwLock::new(Growth { avg: Vec::new(), size: Vec::new() });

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

/// Ce qu'on sait d'un adversaire maintenant.
#[derive(Clone, Debug)]
pub struct Now {
    pub turn: i64,
    pub tier: i64,
    pub triples: i64,
    pub streak: i32,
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
    project_with(&growth(), &PARAMS, kb, now, odds, pool, fx, seed)
}

#[allow(clippy::too_many_arguments)]
pub fn project_with(gr: &Growth, pr: &Params, kb: &KnownBoard, now: &Now, odds: &Odds, pool: &Pool, fx: &Effects, seed: u64) -> Vec<Scenario> {
    let seen: Vec<Minion> = kb.board.iter().map(|m| m.to_sim(fx)).collect();
    let age = (now.turn - kb.turn).max(0);
    if age == 0 || seen.is_empty() {
        return vec![Scenario { label: "vu", weight: 1.0, board: seen }];
    }
    // Avance du joueur sur un board typique quand on l'a vu, qui s'estompe avec le temps.
    let then = avg_stats(&kb.board) / gr.quantile(kb.turn, 0.5).max(1.0);
    let edge = then.clamp(0.3, 6.0).powf(pr.persist.powi(age as i32));
    let streak = 1.0 + pr.streak * now.streak.clamp(-4, 4) as f64;
    let new_triples = (now.triples - kb.triples).max(0) as usize;
    let boost = edge * streak * (1.0 + pr.triple * new_triples as f64);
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
        ("prudent", 0.25, pr.q[0], grow(seen.len() + (age as usize).div_ceil(2)).min(grow(typical)), 0),
        ("médian", 0.5, pr.q[1], grow(typical), new_triples),
        ("fort", 0.25, pr.q[2], MAX_BOARD, new_triples + usize::from(age >= 2)),
    ];
    plans
        .iter()
        .enumerate()
        .map(|(k, &(label, weight, q, size, triples))| {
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
            // Stats : on amène la moyenne du board à celle visée, en gardant les proportions.
            let target = gr.quantile(now.turn, q) * boost;
            let cur = board.iter().map(|m| (m.atk + m.hp) as f64).sum::<f64>() / board.len().max(1) as f64;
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
