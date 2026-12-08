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
//! - les **synergies d'effets** entre 2 cartes, puis 3 : on garde tout le board mais on rend
//!   certaines cartes muettes (mêmes stats, aucun texte). L'écart, stats égales, montre ce que
//!   leurs effets font ensemble — sans confondre synergie et simple masse de stats ;
//! - la **synergie du board** : la part de sa force qui vient des effets combinés.
//!
//! Si le board gagne (ou perd) à coup sûr, la mesure ne dirait rien : on règle d'abord la force
//! des adversaires (leurs stats × k) pour que le combat soit disputé.
//!
//! Le poids d'une carte en taverne (effets de recrutement) est donné à côté, en stats par tour.

use serde::Serialize;

use crate::bg::MinionView;
use crate::sim::{simulate, Effects, Fx, Minion, Side};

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
    /// Ce que vaut son texte dans ce board : force perdue si elle devient un corps sans effet
    pub effect: f64,
    /// Stats par tour en taverne (effets mesurés ou lus), 0 si aucun
    pub tavern: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Interaction {
    pub cards: Vec<usize>,
    pub names: Vec<String>,
    /// Force en plus (ou en moins) que leurs effets apportent ensemble, à stats égales
    /// (0,08 ≈ 8 points de victoire)
    pub value: f64,
}

/// Une offre de Bob ajoutée au board (à la place de la carte la plus faible s'il est plein).
#[derive(Clone, Debug, Serialize)]
pub struct OfferFit {
    pub index: usize,
    pub card_id: String,
    pub name: String,
    /// Force que son texte apporterait, à stats égales
    pub effect: f64,
    /// La carte du board avec laquelle son effet s'entend le mieux, et le gain de la paire
    pub partner: Option<(String, f64)>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct BoardSynergy {
    pub turn: i64,
    /// Chance de victoire du board complet (égalité pour moitié)
    pub value: f64,
    /// Facteur appliqué aux stats adverses pour que la mesure soit disputée (1 = vrais adversaires)
    pub handicap: f64,
    /// Force apportée par l'ensemble des textes du board (contre des corps sans effet)
    pub effects: f64,
    /// Part de la force qui ne vient que des effets combinés (au-delà de chaque texte seul)
    pub synergy: f64,
    pub cards: Vec<CardUtility>,
    /// Les plus fortes interactions (en valeur absolue)
    pub pairs: Vec<Interaction>,
    pub trios: Vec<Interaction>,
    /// Les offres de Bob jaugées dans ce board
    pub offers: Vec<OfferFit>,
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

/// Copie « sans texte » d'un serviteur : mêmes stats, mêmes types, aucun effet ni mot-clé.
fn vanilla(m: &Minion) -> Minion {
    Minion {
        card_id: "VANILLA".into(),
        atk: m.atk,
        hp: m.hp,
        tier: m.tier,
        races: m.races,
        windfury: 1,
        fx: Fx::Neutral,
        prepared: true,
        ..Default::default()
    }
}

/// Adversaires aux stats multipliées par `k` (leurs effets restent).
fn scaled(s: &Side, k: f64) -> Side {
    let f = |m: &Minion| Minion { atk: ((m.atk as f64 * k).round() as i32).max(1), hp: ((m.hp as f64 * k).round() as i32).max(1), ..m.clone() };
    Side { board: s.board.iter().map(f).collect(), ..s.clone() }
}

fn strength(side: &Side, opps: &[(f64, Side)], fx: &Effects, runs: u32, seed: u64) -> (f64, f64) {
    let wsum: f64 = opps.iter().map(|(w, _)| w).sum::<f64>().max(1e-9);
    let (mut s, mut won) = (0.0, 0.0);
    for (k, (w, o)) in opps.iter().enumerate() {
        // Mêmes tirages pour tous les sous-ensembles : les écarts viennent des cartes
        let r = simulate(side, o, fx, runs, 0, Some(seed + k as u64 * 7919));
        s += w * (r.win + 0.5 * r.tie + 0.01 * (r.win * r.avg_damage_dealt - r.loss * r.avg_damage_taken));
        won += w * (r.win + 0.5 * r.tie);
    }
    (s / wsum, won / wsum)
}

/// Analyse un board : `me` porte tout sauf le board (main, pouvoir, Divinité…), `opps` les
/// adversaires de référence avec leur poids.
pub fn analyze(turn: i64, board: &[MinionView], offers: &[MinionView], me: &Side, opps: &[(f64, Side)], fx: &Effects, runs: u32) -> BoardSynergy {
    let t0 = std::time::Instant::now();
    let n = board.len().min(MAX_CARDS);
    if n == 0 || opps.is_empty() {
        return BoardSynergy { turn, ..Default::default() };
    }
    let seed = 0x5_1e9 + turn as u64;
    let minions: Vec<Minion> = board.iter().take(n).map(|m| fx.prepare(m.to_sim(fx))).collect();
    let plain: Vec<Minion> = minions.iter().map(vanilla).collect();
    let real: Vec<(f64, Side)> = opps.iter().map(|(w, s)| (*w, fx.prepare_side(s))).collect();
    let side_of = |present: usize, bare: usize| -> Side {
        let board = (0..n).filter(|i| present & (1 << i) != 0).map(|i| if bare & (1 << i) != 0 { plain[i].clone() } else { minions[i].clone() }).collect();
        Side { board, ..fx.prepare_side(me) }
    };
    let full = (1usize << n) - 1;
    let mut combats = 0u32;
    // Chance réelle contre les vrais adversaires
    let (_, win_full) = strength(&side_of(full, 0), &real, fx, runs, seed);
    combats += runs * real.len() as u32;
    // Un board qui gagne (ou perd) à coup sûr ne dit rien de ses cartes : on règle la force des
    // adversaires pour que le combat soit disputé (autour d'une chance sur deux)
    let mut k = 1.0;
    if !(0.2..=0.8).contains(&win_full) {
        let (mut lo, mut hi) = (0.15f64.ln(), 4.0f64.ln());
        for _ in 0..7 {
            let mid = 0.5 * (lo + hi);
            let o: Vec<(f64, Side)> = real.iter().map(|(w, s)| (*w, scaled(s, mid.exp()))).collect();
            let (_, w) = strength(&side_of(full, 0), &o, fx, runs / 2, seed);
            combats += runs / 2 * o.len() as u32;
            if w > 0.5 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        k = (0.5 * (lo + hi)).exp();
        // Toujours joué d'avance (adversaires à effets que les stats n'atteignent pas) : on
        // mesure contre les vrais
        let o: Vec<(f64, Side)> = real.iter().map(|(w, s)| (*w, scaled(s, k))).collect();
        let (_, w) = strength(&side_of(full, 0), &o, fx, runs / 2, seed);
        combats += runs / 2 * o.len() as u32;
        if !(0.1..=0.9).contains(&w) {
            k = 1.0;
        }
    }
    let opps: Vec<(f64, Side)> = if k == 1.0 { real } else { real.iter().map(|(w, s)| (*w, scaled(s, k))).collect() };
    // Présence : chaque sous-ensemble du board (utilité de Shapley de chaque carte)
    let mut v = vec![0.0; 1 << n];
    for (mask, slot) in v.iter_mut().enumerate().skip(1) {
        *slot = strength(&side_of(mask, 0), &opps, fx, runs, seed).0;
        combats += runs * opps.len() as u32;
    }
    // Effets : tout le board est là, mais certaines cartes perdent leur texte. Ce qui reste,
    // stats égales, c'est ce que les effets font ensemble — la vraie synergie
    let mut e = vec![f64::NAN; 1 << n];
    for (bare, slot) in e.iter_mut().enumerate() {
        if bare.count_ones() <= 3 || bare == full {
            *slot = strength(&side_of(full, bare), &opps, fx, runs, seed).0;
            combats += runs * opps.len() as u32;
        }
    }
    let tavern = |id: &str| crate::bg::tavernfx::stat(id, "TRIGGER", 2).map_or(0.0, |s| s.per_trigger());
    let mut cards: Vec<CardUtility> = (0..n)
        .map(|i| CardUtility {
            index: i,
            card_id: board[i].card_id.clone(),
            name: board[i].name.clone(),
            utility: interaction(&v, n, 1 << i),
            share: 0.0,
            alone: v[1 << i],
            marginal: v[full] - v[full & !(1 << i)],
            effect: e[0] - e[1 << i],
            tavern: tavern(&board[i].card_id),
        })
        .collect();
    let total: f64 = cards.iter().map(|c| c.utility.max(0.0)).sum();
    if total > 0.0 {
        for c in cards.iter_mut() {
            c.share = c.utility.max(0.0) / total;
        }
    }
    // Interaction d'effets d'un groupe : somme alternée sur les cartes qu'on rend muettes
    let named = |t: usize| -> Interaction {
        let idx: Vec<usize> = (0..n).filter(|i| t & (1 << i) != 0).collect();
        let mut d = 0.0;
        let mut l = t;
        loop {
            d += if l.count_ones().is_multiple_of(2) { e[l] } else { -e[l] };
            if l == 0 {
                break;
            }
            l = (l - 1) & t;
        }
        Interaction { names: idx.iter().map(|&i| board[i].name.clone()).collect(), cards: idx, value: d }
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
        x.retain(|i| i.value.abs() >= 0.03);
        let mut seen = std::collections::HashSet::new();
        x.retain(|i| {
            let mut key = i.names.clone();
            key.sort();
            seen.insert(key)
        });
        x.truncate(k);
    };
    strongest(&mut pairs, 6);
    // Un trio n'est retenu que s'il ajoute vraiment quelque chose à ses duos
    trios.retain(|t| t.value > 0.0);
    strongest(&mut trios, 3);
    // Offres de Bob : ce que leur texte apporterait à ce board, et avec quelle carte surtout
    let weakest = (0..n).min_by(|&a, &b| cards[a].utility.total_cmp(&cards[b].utility));
    let fits: Vec<OfferFit> = offers
        .iter()
        .enumerate()
        .map(|(k, o)| {
            let om = fx.prepare(o.to_sim(fx));
            let keep: Vec<usize> = (0..n).filter(|&i| n < MAX_CARDS || Some(i) != weakest).collect();
            let with = |bare_offer: bool, bare: Option<usize>| -> f64 {
                let mut b: Vec<Minion> = keep.iter().map(|&i| if Some(i) == bare { plain[i].clone() } else { minions[i].clone() }).collect();
                b.push(if bare_offer { vanilla(&om) } else { om.clone() });
                strength(&Side { board: b, ..fx.prepare_side(me) }, &opps, fx, runs / 2, seed + 101).0
            };
            let (w0, wo) = (with(false, None), with(true, None));
            combats += 2 * runs / 2 * opps.len() as u32;
            let mut partner: Option<(String, f64)> = None;
            if w0 - wo > 0.02 {
                for &i in &keep {
                    let d = w0 - wo - with(false, Some(i)) + with(true, Some(i));
                    combats += 2 * runs / 2 * opps.len() as u32;
                    if d > 0.02 && partner.as_ref().is_none_or(|p| d > p.1) {
                        partner = Some((board[i].name.clone(), d));
                    }
                }
            }
            OfferFit { index: k, card_id: o.card_id.clone(), name: o.name.clone(), effect: w0 - wo, partner }
        })
        .collect();
    let effects = e[0] - e[full];
    let alone: f64 = cards.iter().map(|c| c.effect).sum();
    BoardSynergy {
        turn,
        value: win_full,
        handicap: k,
        effects,
        synergy: if e[0] > 0.0 { ((effects - alone) / e[0]).clamp(0.0, 1.0) } else { 0.0 },
        cards,
        pairs,
        trios,
        offers: fits,
        combats,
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
