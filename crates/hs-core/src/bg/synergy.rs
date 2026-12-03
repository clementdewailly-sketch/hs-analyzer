//! Synergies d'un board, mesurées en combat.
//!
//! On simule chaque sous-ensemble du board (128 pour 7 serviteurs, dans l'ordre du board) contre
//! les mêmes adversaires et les mêmes tirages. La force d'un sous-ensemble est sa chance de gagner
//! (une égalité compte pour moitié), plus un centième des dégâts nets attendus : un board qui
//! gagne à coup sûr se départage encore par ce qu'il inflige. On en tire, avec la théorie des
//! jeux coopératifs :
//! - l'**utilité** de chaque carte : sa valeur de Shapley, la part moyenne de la victoire qu'elle
//!   apporte quand on l'ajoute au board dans tous les ordres possibles (la somme fait la force du board) ;
//! - les **synergies** entre 2 cartes, puis 3 : l'indice d'interaction de Shapley, ce que la paire
//!   (ou le trio) apporte de plus que ses cartes chacune de son côté (négatif : elles se gênent) ;
//! - la **synergie du board** : sa force moins la somme des forces de ses cartes seules.
//!
//! Le poids d'une carte en taverne (effets de recrutement) est donné à côté, en stats par tour.

use serde::Serialize;

use crate::bg::MinionView;
use crate::sim::{simulate, Effects, Side};

const MAX_CARDS: usize = 7;

#[derive(Clone, Debug, Serialize, Default)]
pub struct CardUtility {
    pub index: usize,
    pub card_id: String,
    pub name: String,
    /// Valeur de Shapley : force apportée (0,18 ≈ 18 points de victoire)
    pub utility: f64,
    /// Part de la force du board qu'elle porte (somme des parts = 1)
    pub share: f64,
    /// Chance de victoire de la carte seule
    pub alone: f64,
    /// Ce qu'elle perd au board si on la retire (dernier arrivé)
    pub marginal: f64,
    /// Stats par tour en taverne (effets mesurés ou lus), 0 si aucun
    pub tavern: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Interaction {
    pub cards: Vec<usize>,
    pub names: Vec<String>,
    /// Force en plus (ou en moins) quand elles sont ensemble, en part de la force du board
    pub value: f64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct BoardSynergy {
    pub turn: i64,
    /// Chance de victoire du board complet (égalité pour moitié)
    pub value: f64,
    /// Part de la force qui ne vient que des cartes ensemble (1 − forces seules / force du board)
    pub synergy: f64,
    pub cards: Vec<CardUtility>,
    /// Les plus fortes interactions (en valeur absolue)
    pub pairs: Vec<Interaction>,
    pub trios: Vec<Interaction>,
    pub combats: u32,
    pub micros: u64,
}

fn fact(n: usize) -> f64 {
    (1..=n).map(|k| k as f64).product()
}

/// Indice d'interaction de Shapley d'un groupe `t` (masque) : moyenne pondérée, sur tous les
/// sous-ensembles qui ne le contiennent pas, de sa dérivée discrète.
fn interaction(v: &[f64], n: usize, t: usize) -> f64 {
    let k = t.count_ones() as usize;
    let all = (1usize << n) - 1;
    let rest = all & !t;
    let mut total = 0.0;
    let mut s = rest;
    loop {
        let size = s.count_ones() as usize;
        let w = fact(size) * fact(n - size - k) / fact(n - k + 1);
        // Dérivée discrète : somme alternée sur les sous-ensembles du groupe
        let mut d = 0.0;
        let mut l = t;
        loop {
            let sign = if (k - l.count_ones() as usize).is_multiple_of(2) { 1.0 } else { -1.0 };
            d += sign * v[s | l];
            if l == 0 {
                break;
            }
            l = (l - 1) & t;
        }
        total += w * d;
        if s == 0 {
            break;
        }
        s = (s - 1) & rest;
    }
    total
}

/// Analyse un board : `me` porte tout sauf le board (main, pouvoir, Divinité…), `opps` les
/// adversaires de référence avec leur poids.
pub fn analyze(turn: i64, board: &[MinionView], me: &Side, opps: &[(f64, Side)], fx: &Effects, runs: u32) -> BoardSynergy {
    let t0 = std::time::Instant::now();
    let n = board.len().min(MAX_CARDS);
    if n == 0 || opps.is_empty() {
        return BoardSynergy { turn, ..Default::default() };
    }
    let minions: Vec<_> = board.iter().take(n).map(|m| m.to_sim(fx)).collect();
    let opps: Vec<(f64, Side)> = opps.iter().map(|(w, s)| (*w, fx.prepare_side(s))).collect();
    let wsum: f64 = opps.iter().map(|(w, _)| w).sum::<f64>().max(1e-9);
    let mut v = vec![0.0; 1 << n];
    let mut win_full = 0.0;
    for (mask, slot) in v.iter_mut().enumerate().skip(1) {
        let side = Side { board: (0..n).filter(|i| mask & (1 << i) != 0).map(|i| minions[i].clone()).collect(), ..me.clone() };
        let side = fx.prepare_side(&side);
        let mut s = 0.0;
        let mut won = 0.0;
        for (k, (w, o)) in opps.iter().enumerate() {
            // Mêmes tirages pour tous les sous-ensembles : les écarts viennent des cartes
            let r = simulate(&side, o, fx, runs, 0, Some(0x5_1e9 + k as u64 * 7919 + turn as u64));
            s += w * (r.win + 0.5 * r.tie + 0.01 * (r.win * r.avg_damage_dealt - r.loss * r.avg_damage_taken));
            won += w * (r.win + 0.5 * r.tie);
        }
        *slot = s / wsum;
        win_full = won / wsum;
    }
    let full = (1usize << n) - 1;
    let tavern = |id: &str| crate::bg::tavernfx::stat(id, "TRIGGER", 2).map_or(0.0, |s| s.per_trigger());
    let cards: Vec<CardUtility> = (0..n)
        .map(|i| CardUtility {
            index: i,
            card_id: board[i].card_id.clone(),
            name: board[i].name.clone(),
            utility: interaction(&v, n, 1 << i),
            share: 0.0,
            alone: v[1 << i],
            marginal: v[full] - v[full & !(1 << i)],
            tavern: tavern(&board[i].card_id),
        })
        .collect();
    let mut cards = cards;
    let total: f64 = cards.iter().map(|c| c.utility.max(0.0)).sum();
    if total > 0.0 {
        for c in cards.iter_mut() {
            c.share = c.utility.max(0.0) / total;
        }
    }
    let scale = if total > 0.0 { total } else { 1.0 };
    let named = |t: usize| -> Interaction {
        let idx: Vec<usize> = (0..n).filter(|i| t & (1 << i) != 0).collect();
        Interaction { names: idx.iter().map(|&i| board[i].name.clone()).collect(), cards: idx, value: interaction(&v, n, t) / scale }
    };
    let mut pairs: Vec<Interaction> = Vec::new();
    let mut trios: Vec<Interaction> = Vec::new();
    for t in 1..=full {
        match t.count_ones() {
            2 => pairs.push(named(t)),
            3 => trios.push(named(t)),
            _ => {}
        }
    }
    // Les plus fortes, une fois chaque combinaison de noms (deux copies d'une carte = une ligne)
    let strongest = |x: &mut Vec<Interaction>, k: usize| {
        x.sort_by(|a, b| b.value.abs().total_cmp(&a.value.abs()));
        x.retain(|i| i.value.abs() >= 0.02);
        let mut seen = std::collections::HashSet::new();
        x.retain(|i| {
            let mut key = i.names.clone();
            key.sort();
            seen.insert(key)
        });
        x.truncate(k);
    };
    strongest(&mut pairs, 6);
    // Un trio « négatif » dit surtout que la force sature (trois cartes fortes gagnent déjà) : on
    // ne garde que les vrais trios
    trios.retain(|t| t.value > 0.0);
    strongest(&mut trios, 3);
    BoardSynergy {
        turn,
        value: win_full,
        synergy: if v[full] > 0.0 { (1.0 - (0..n).map(|i| v[1 << i].max(0.0)).sum::<f64>() / v[full]).clamp(0.0, 1.0) } else { 0.0 },
        cards,
        pairs,
        trios,
        combats: ((1u32 << n) - 1) * runs * opps.len() as u32,
        micros: t0.elapsed().as_micros() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapley_of_a_pure_pair() {
        // Deux cartes qui ne valent rien seules et 1 ensemble : 0,5 chacune, interaction 1
        let v = vec![0.0, 0.0, 0.0, 1.0];
        assert!((interaction(&v, 2, 1) - 0.5).abs() < 1e-9);
        assert!((interaction(&v, 2, 3) - 1.0).abs() < 1e-9);
        // Additif : aucune interaction, chacune sa valeur
        let v = vec![0.0, 0.3, 0.2, 0.5];
        assert!((interaction(&v, 2, 1) - 0.3).abs() < 1e-9);
        assert!(interaction(&v, 2, 3).abs() < 1e-9);
    }

    #[test]
    fn shapley_values_add_up_to_the_board() {
        let n = 3;
        let v: Vec<f64> = (0..8usize).map(|m| (m.count_ones() as f64).powi(2) / 9.0 + if m == 5 { 0.1 } else { 0.0 }).collect();
        let sum: f64 = (0..n).map(|i| interaction(&v, n, 1 << i)).sum();
        assert!((sum - (v[7] - v[0])).abs() < 1e-9);
    }
}
