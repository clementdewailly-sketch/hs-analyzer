//! Pool de serviteurs partagé et probabilités de la taverne.
//!
//! Chaque niveau a un nombre fixe de copies par serviteur ; les copies sur les boards et en
//! main sont retirées du pool. Une taverne de k emplacements tire sans remise parmi toutes
//! les copies des niveaux ≤ au niveau du joueur, donc :
//!     P(au moins une des n copies visées) = 1 − C(N−n, k) / C(N, k)

use std::collections::HashMap;

use crate::bg::MinionView;
use crate::sim::Effects;

/// Copies de chaque serviteur selon son niveau (1 à 7)
pub const COPIES: [u32; 7] = [15, 15, 13, 11, 9, 7, 5];
/// Serviteurs proposés par la taverne selon le niveau du joueur
pub const SHOP_SIZE: [usize; 7] = [3, 4, 4, 5, 5, 6, 6];
/// Types tirés au sort pour chaque partie
pub const LOBBY_RACES: u32 = 5;
const ALL: u16 = 1 << 11;

fn tier_idx(tier: i32) -> usize {
    (tier.clamp(1, 7) - 1) as usize
}

#[derive(Clone, Debug)]
pub struct PoolCard {
    pub id: String,
    pub tier: i32,
    pub races: u16,
    pub atk: i32,
    pub hp: i32,
}

/// Les serviteurs qui peuvent apparaître en taverne (solo).
#[derive(Clone, Debug, Default)]
pub struct Pool {
    pub cards: Vec<PoolCard>,
    index: HashMap<String, usize>,
    /// carte normale -> dorée
    golden: HashMap<String, String>,
    /// carte dorée -> normale
    base: HashMap<String, String>,
    /// Types présents dans le pool (sans « Tous »)
    race_universe: u16,
}

impl Pool {
    pub fn from_effects(fx: &Effects) -> Pool {
        let mut cards: Vec<PoolCard> = fx
            .pool_minions()
            .map(|(id, c)| PoolCard { id: id.to_string(), tier: c.tier.clamp(1, 7), races: c.races, atk: c.atk, hp: c.hp })
            .collect();
        cards.sort_by(|a, b| a.id.cmp(&b.id));
        let index = cards.iter().enumerate().map(|(i, c)| (c.id.clone(), i)).collect();
        let race_universe = cards.iter().fold(0, |acc, c| if c.races & ALL != 0 { acc } else { acc | c.races });
        let golden = fx.golden_to_base.iter().map(|(g, b)| (b.clone(), g.clone())).collect();
        Pool { cards, index, golden, base: fx.golden_to_base.clone(), race_universe }
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&PoolCard> {
        self.index.get(self.base_id(id)).map(|&i| &self.cards[i])
    }

    /// Id de la carte normale (une dorée compte pour sa version normale).
    pub fn base_id<'a>(&'a self, id: &'a str) -> &'a str {
        self.base.get(id).map_or(id, |s| s.as_str())
    }

    pub fn golden_of(&self, base: &str) -> Option<&str> {
        self.golden.get(base).map(|s| s.as_str())
    }

    pub fn is_golden(&self, id: &str) -> bool {
        self.base.contains_key(id)
    }

    /// Copies retirées du pool par les serviteurs visibles (une dorée en vaut 3).
    pub fn taken<'m>(&self, minions: impl IntoIterator<Item = &'m MinionView>) -> HashMap<String, u32> {
        let mut t: HashMap<String, u32> = HashMap::new();
        for m in minions {
            let golden = m.golden || self.is_golden(&m.card_id);
            *t.entry(self.base_id(&m.card_id).to_string()).or_default() += if golden { 3 } else { 1 };
        }
        t
    }
}

/// Le pool tel qu'on peut l'estimer à un instant de la partie.
pub struct Odds<'a> {
    pool: &'a Pool,
    /// Copies restantes attendues par carte (fractionnaires tant que les types de la partie
    /// ne sont pas tous connus)
    pub remaining: Vec<f64>,
}

impl<'a> Odds<'a> {
    /// `lobby` : types déjà vus dans la partie ; `taken` : copies hors du pool.
    pub fn new(pool: &'a Pool, lobby: u16, taken: &HashMap<String, u32>) -> Self {
        let lobby = lobby & !ALL;
        let known = lobby.count_ones();
        let unknown = (pool.race_universe & !lobby).count_ones();
        // Chance qu'un type pas encore vu fasse partie de la partie
        let w_unknown = if known >= LOBBY_RACES || unknown == 0 { 0.0 } else { (LOBBY_RACES - known) as f64 / unknown as f64 };
        let remaining = pool
            .cards
            .iter()
            .map(|c| {
                let r = c.races & !ALL;
                let w = if c.races & ALL != 0 || r == 0 || r & lobby != 0 {
                    1.0
                } else {
                    1.0 - (1.0 - w_unknown).powi(r.count_ones() as i32)
                };
                let left = COPIES[tier_idx(c.tier)] as f64 - taken.get(&c.id).copied().unwrap_or(0) as f64;
                w * left.max(0.0)
            })
            .collect();
        Odds { pool, remaining }
    }

    /// Copies en jeu dans une taverne de ce niveau.
    pub fn total(&self, tier: i32) -> f64 {
        self.sum(tier, |_| true)
    }

    pub fn copies(&self, id: &str) -> f64 {
        self.pool.index.get(self.pool.base_id(id)).map_or(0.0, |&i| self.remaining[i])
    }

    /// Copies des serviteurs de ce type (ou « Tous ») accessibles à ce niveau.
    pub fn race_copies(&self, race: u16, tier: i32) -> f64 {
        self.sum(tier, |c| c.races & (race | ALL) != 0)
    }

    fn sum(&self, tier: i32, keep: impl Fn(&PoolCard) -> bool) -> f64 {
        self.pool.cards.iter().zip(&self.remaining).filter(|(c, _)| c.tier <= tier && keep(c)).map(|(_, n)| n).sum()
    }

    /// P(au moins une des `n` copies visées dans la prochaine taverne).
    pub fn p_refresh(&self, n: f64, tier: i32) -> f64 {
        hypergeom_any(self.total(tier), n, SHOP_SIZE[tier_idx(tier)])
    }

    /// Nombre moyen de serviteurs visés par taverne.
    pub fn expected(&self, n: f64, tier: i32) -> f64 {
        let total = self.total(tier);
        if total <= 0.0 {
            0.0
        } else {
            SHOP_SIZE[tier_idx(tier)] as f64 * n / total
        }
    }

    /// Tire une taverne au hasard (pour estimer la valeur d'une relance).
    pub fn sample_shop(&self, tier: i32, rng: &mut impl rand::Rng) -> Vec<&'a PoolCard> {
        let mut weights: Vec<f64> = self.pool.cards.iter().zip(&self.remaining).map(|(c, n)| if c.tier <= tier { *n } else { 0.0 }).collect();
        let mut out = Vec::new();
        for _ in 0..SHOP_SIZE[tier_idx(tier)] {
            let total: f64 = weights.iter().sum();
            if total < 1.0 {
                break;
            }
            let mut x = rng.gen::<f64>() * total;
            let i = weights.iter().position(|w| {
                x -= w;
                x < 0.0
            });
            let i = i.unwrap_or(weights.len() - 1);
            weights[i] = (weights[i] - 1.0).max(0.0);
            out.push(&self.pool.cards[i]);
        }
        out
    }
}

/// P(au moins un succès) en tirant `k` objets parmi `total`, dont `n` succès, sans remise.
pub fn hypergeom_any(total: f64, n: f64, k: usize) -> f64 {
    if n <= 0.0 || total <= 0.0 {
        return 0.0;
    }
    let mut miss = 1.0;
    for i in 0..k {
        let i = i as f64;
        let rest = total - n - i;
        if rest <= 0.0 {
            return 1.0;
        }
        miss *= rest / (total - i);
    }
    1.0 - miss
}

/// P(au moins un succès) sur plusieurs essais indépendants.
pub fn within(p: f64, tries: u32) -> f64 {
    1.0 - (1.0 - p).powi(tries as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypergeometric_matches_closed_form() {
        // 1 − C(98,3)/C(100,3)
        let exact = 1.0 - (98.0 * 97.0 * 96.0) / (100.0 * 99.0 * 98.0);
        assert!((hypergeom_any(100.0, 2.0, 3) - exact).abs() < 1e-12);
        assert_eq!(hypergeom_any(100.0, 0.0, 3), 0.0);
        assert_eq!(hypergeom_any(3.0, 1.0, 3), 1.0);
        assert!((within(0.5, 2) - 0.75).abs() < 1e-12);
    }
}
