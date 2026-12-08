//! Conseiller de recrutement : notre moteur de phase de taverne.
//!
//! 1. On énumère les plans du tour : monter de niveau ou non, quels serviteurs acheter,
//!    lesquels vendre quand le board déborde (les plus faibles), triples compris.
//! 2. Chaque board obtenu est simulé contre les boards connus du lobby (le prochain
//!    adversaire compte double). Les mêmes graines servent à tous les plans pour que
//!    les écarts viennent des plans, pas du hasard.
//! 3. Le score est en « équivalent PV » : PV perdus attendus (pondérés par le danger),
//!    dégâts infligés, risque de mort, plus la valeur future du niveau, des triples et
//!    des relances.
//!
//! Tout se joue en deux passes : une passe rapide sur tous les plans, puis une passe
//! précise sur les meilleurs.

use std::collections::HashMap;

use rand::rngs::SmallRng;
use rand::SeedableRng;
use serde::Serialize;

use crate::bg::archetypes;
use crate::bg::pool::{within, Odds, Pool};
use crate::bg::MinionView;
use crate::sim::engine::worker_threads;
use crate::sim::{simulate, Effects, Minion, Side};

const MAX_BOARD: usize = 7;
const FAST_RUNS: u32 = 80;
const PRECISE_RUNS: u32 = 600;
const PRECISE_PLANS: usize = 6;
const MAX_OPPONENTS: usize = 6;
const SYNTHETIC_BOARDS: usize = 6;

/// Un adversaire de référence pour évaluer les boards.
#[derive(Clone)]
pub struct Opponent {
    pub name: String,
    pub weight: f64,
    pub side: Side,
}

/// Tout ce qu'il faut pour conseiller un tour de recrutement.
#[derive(Clone)]
pub struct RecruitInput {
    pub turn: i64,
    pub gold: i64,
    pub tier: i32,
    /// 0 = niveau maximum
    pub upgrade_cost: i64,
    pub reroll_cost: i64,
    pub hp: i64,
    pub board: Vec<MinionView>,
    pub hand: Vec<MinionView>,
    pub offers: Vec<MinionView>,
    pub gem_bonus: (i32, i32),
    pub hero_power: String,
    pub hp_sdn: [i32; 4],
    pub opponents: Vec<Opponent>,
    /// Types vus dans la partie et copies hors du pool (pour les relances)
    pub lobby: u16,
    pub taken: HashMap<String, u32>,
    /// Sorts de taverne proposés
    pub spells: Vec<crate::bg::view::SpellOffer>,
    /// Ma Divinité (elle se réveille en combat après 4 Aberrations alliées mortes)
    pub deity: Option<crate::sim::Deity>,
    /// Prime par lien de synergie (équivalent PV). 0 en partie : seul le spécialiste des
    /// synergies en essaie d'autres au labo.
    pub synergy: f64,
    /// Poids de la direction de composition (archétypes de la saison) ; `ARCHETYPE` en partie,
    /// 0 pour l'ignorer
    pub archetype: f64,
}

/// Poids des compositions en partie. Labo guidé, 100 parties chacun (08/12/2026) : ×0 4,14e,
/// ×0,4 4,04e, ×1 4,18e (plus de 1res places mais moins de top 4) : à mi-chemin.
pub const ARCHETYPE: f64 = 0.5;

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    /// sell | upgrade | buy | play | roll
    pub kind: &'static str,
    pub name: String,
    pub card_id: String,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct PlanEval {
    pub steps: Vec<Step>,
    pub score: f64,
    pub win: f64,
    pub tie: f64,
    pub loss: f64,
    pub lethal: f64,
    /// PV perdus attendus au prochain combat
    pub hp_loss: f64,
    pub gold_left: i64,
    pub triples: u32,
    pub upgrade: bool,
    pub runs: u32,
    /// Synergies du board obtenu : « carte (serviteurs liés) »
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub synergies: Vec<String>,
    /// Compositions vers lesquelles va le board obtenu (meilleur plan seulement)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<crate::bg::archetypes::Direction>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OfferEval {
    pub index: usize,
    pub card_id: String,
    pub name: String,
    /// Gain de score du meilleur plan qui l'achète sur le meilleur plan qui ne l'achète pas
    pub delta: f64,
    /// Variation de victoire si on l'achète seul
    pub win_delta: f64,
    pub triple: bool,
    pub pair: bool,
    pub in_best: bool,
    /// Ce qu'elle apporte à la composition en cours (équivalent PV), et laquelle
    pub arch: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comp: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RollOdds {
    pub card_id: String,
    pub name: String,
    pub p_refresh: f64,
    pub p_turn: f64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Recommendation {
    pub turn: i64,
    pub best: PlanEval,
    pub alternatives: Vec<PlanEval>,
    /// Ne rien faire (référence)
    pub baseline: PlanEval,
    pub offers: Vec<OfferEval>,
    /// Chances de compléter un triple en relançant avec l'or restant du meilleur plan
    pub rolls: Vec<RollOdds>,
    pub opponents: Vec<String>,
    pub synthetic: bool,
    pub combats: u32,
    pub micros: u64,
    /// Relancer la taverne ou la geler, et pourquoi
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shop: Option<ShopAction>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShopAction {
    /// « reroll » ou « freeze »
    pub kind: &'static str,
    pub why: String,
    /// Valeur rapide de la meilleure carte restante, et moyenne de la meilleure après une relance
    pub now: f64,
    pub reroll: f64,
    /// Chance de voir, après une relance, une pièce d'une composition en cours
    pub p_piece: f64,
}

/// Niveau de taverne « de référence » au tour donné.
pub fn curve_tier(turn: i64) -> i32 {
    // Niveau des joueurs qui finissent dans le top 4, mesuré dans les vrais lobbies
    match turn {
        ..=1 => 1,
        2..=4 => 2,
        5..=7 => 3,
        8 | 9 => 4,
        10 | 11 => 5,
        _ => 6,
    }
}

// --- Construction des plans -----------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Origin {
    Board(usize),
    Hand(usize),
    Offer(usize),
    Triple,
}

#[derive(Clone)]
struct Unit {
    m: Minion,
    name: String,
    card_id: String,
    base: String,
    golden: bool,
    worth: f64,
    from: Origin,
    /// Ce que la carte récompense : types cités (bits bas) et mécaniques citées (`cardtext::KW_*`)
    refs: u16,
    /// Ses mécaniques (Râle d'agonie, Cri de guerre, Bouclier divin, fin de tour)
    kw: u16,
}

struct Plan {
    upgrade: bool,
    buys: u32,
    board: Vec<Unit>,
    hand_left: Vec<Minion>,
    steps: Vec<Step>,
    gold_left: i64,
    triples: u32,
    new_pairs: u32,
    eval: PlanEval,
}

/// Valeur approximative d'un serviteur, pour choisir quoi vendre.
fn worth(v: &MinionView, golden: bool) -> f64 {
    (v.atk + v.hp) as f64 + 2.0 * v.tier as f64 + if golden { 8.0 } else { 0.0 } + if v.special.is_empty() { 0.0 } else { 3.0 }
}

fn unit(v: &MinionView, from: Origin, pool: &Pool, fx: &Effects) -> Unit {
    let golden = v.golden || pool.is_golden(&v.card_id);
    let (_, refs, kw) = link_bits(v);
    Unit {
        m: v.to_sim(fx),
        name: v.name.clone(),
        card_id: v.card_id.clone(),
        base: pool.base_id(&v.card_id).to_string(),
        golden,
        worth: worth(v, golden),
        from,
        refs,
        kw,
    }
}

/// Fusionne trois copies d'un même serviteur en sa version dorée.
fn merge_triples(units: &mut Vec<Unit>, pool: &Pool, fx: &Effects) -> u32 {
    let mut made = 0;
    loop {
        let mut count: HashMap<&str, usize> = HashMap::new();
        for u in units.iter().filter(|u| !u.golden) {
            *count.entry(u.base.as_str()).or_default() += 1;
        }
        let Some(base) = count.iter().find(|(_, n)| **n >= 3).map(|(b, _)| b.to_string()) else { return made };
        let Some(gid) = pool.golden_of(&base).map(str::to_string) else { return made };
        let mut copies = Vec::new();
        units.retain(|u| {
            if !u.golden && u.base == base && copies.len() < 3 {
                copies.push(u.clone());
                false
            } else {
                true
            }
        });
        let printed = pool.get(&base).map_or((0, 0), |c| (c.atk, c.hp));
        let mut m = fx.make(&gid);
        m.golden = true;
        m.atk += copies.iter().map(|c| (c.m.atk - printed.0).max(0)).sum::<i32>();
        m.hp += copies.iter().map(|c| (c.m.hp - printed.1).max(0)).sum::<i32>();
        let worth = (m.atk + m.hp) as f64 + 2.0 * m.tier as f64 + 8.0;
        let (refs, kw) = (copies[0].refs, copies[0].kw);
        units.push(Unit { m, name: format!("{} (doré)", copies[0].name), card_id: gid, base, golden: true, worth, from: Origin::Triple, refs, kw });
        made += 1;
    }
}

fn build_plans(inp: &RecruitInput, pool: &Pool, fx: &Effects) -> Vec<Plan> {
    let n_off = inp.offers.len().min(7);
    let mut plans: Vec<Plan> = Vec::new();
    let mut seen: HashMap<(bool, Vec<String>), usize> = HashMap::new();
    let can_up = inp.upgrade_cost > 0 && inp.gold >= inp.upgrade_cost;
    for upgrade in [false, true] {
        if upgrade && !can_up {
            continue;
        }
        let gold0 = inp.gold - if upgrade { inp.upgrade_cost } else { 0 };
        for buys in 0u32..(1 << n_off) {
            // Coût réel de chaque offre (réductions, serviteurs à 1 ou 2 pièces…)
            let cost: i64 = (0..n_off).filter(|i| buys & (1 << i) != 0).map(|i| inp.offers[i].cost.max(0) as i64).sum();
            if cost > gold0 + inp.board.len() as i64 {
                continue;
            }
            let mut units: Vec<Unit> = inp.board.iter().enumerate().map(|(i, v)| unit(v, Origin::Board(i), pool, fx)).collect();
            units.extend(inp.hand.iter().enumerate().map(|(i, v)| unit(v, Origin::Hand(i), pool, fx)));
            let before: HashMap<String, usize> = units.iter().filter(|u| !u.golden).fold(HashMap::new(), |mut acc, u| {
                *acc.entry(u.base.clone()).or_default() += 1;
                acc
            });
            for i in (0..n_off).filter(|i| buys & (1 << i) != 0) {
                units.push(unit(&inp.offers[i], Origin::Offer(i), pool, fx));
            }
            let triples = merge_triples(&mut units, pool, fx);
            let mut after: HashMap<String, usize> = HashMap::new();
            for u in units.iter().filter(|u| !u.golden) {
                *after.entry(u.base.clone()).or_default() += 1;
            }
            let new_pairs = after.iter().filter(|(b, n)| **n == 2 && before.get(*b).copied().unwrap_or(0) < 2).count() as u32;
            // Les paires valent plus que leurs stats : on évite de les vendre.
            for u in units.iter_mut() {
                if !u.golden && after.get(&u.base).copied().unwrap_or(0) == 2 {
                    u.worth += 5.0;
                }
            }
            // Trop de serviteurs : on garde les meilleurs. Le reste de la main y reste,
            // le reste du board est vendu ; un achat écarté rend le plan inutile.
            let mut order: Vec<usize> = (0..units.len()).collect();
            order.sort_by(|a, b| units[*b].worth.total_cmp(&units[*a].worth));
            // Les cartes qui agissent depuis la main (Éclaireur véloce) y restent.
            let in_hand = |u: &Unit| fx.fx_of(&u.base) == crate::sim::Fx::FlightyScout && !u.golden;
            order.retain(|&i| !in_hand(&units[i]));
            let keep: Vec<bool> = {
                let mut k = vec![false; units.len()];
                for &i in order.iter().take(MAX_BOARD) {
                    k[i] = true;
                }
                k
            };
            // Un achat qui ne tient pas sur le board peut attendre en main s'il y a de la place et
            // qu'il prépare un triple (ou s'il agit depuis la main) ; sinon le plan est inutile.
            let to_hand = units.iter().zip(&keep).filter(|(u, k)| !**k && !matches!(u.from, Origin::Board(_) | Origin::Triple)).count();
            // Copies gardées (board ou main), sans celles qu'on vend
            let mut kept: HashMap<&str, usize> = HashMap::new();
            for (u, k) in units.iter().zip(&keep) {
                if !u.golden && (*k || !matches!(u.from, Origin::Board(_))) {
                    *kept.entry(u.base.as_str()).or_default() += 1;
                }
            }
            let sells_copy = |u: &Unit| units.iter().zip(&keep).any(|(o, k)| !k && matches!(o.from, Origin::Board(_)) && o.base == u.base);
            let waits = |u: &Unit| in_hand(u) || (!u.golden && kept.get(u.base.as_str()).copied().unwrap_or(0) >= 2 && !sells_copy(u));
            if inp.hand.len().max(to_hand) > 10 || units.iter().zip(&keep).any(|(u, k)| !k && matches!(u.from, Origin::Offer(_)) && !waits(u)) {
                continue;
            }
            let sold: Vec<&Unit> = units.iter().zip(&keep).filter(|(u, k)| !**k && matches!(u.from, Origin::Board(_))).map(|(u, _)| u).collect();
            let gold_left = gold0 - cost + sold.len() as i64;
            if gold_left < 0 {
                continue;
            }
            let mut steps: Vec<Step> = sold.iter().map(|u| Step { kind: "sell", name: u.name.clone(), card_id: u.card_id.clone() }).collect();
            if upgrade {
                steps.push(Step { kind: "upgrade", name: format!("Niveau {}", inp.tier + 1), card_id: String::new() });
            }
            for i in (0..n_off).filter(|i| buys & (1 << i) != 0) {
                steps.push(Step { kind: "buy", name: inp.offers[i].name.clone(), card_id: inp.offers[i].card_id.clone() });
            }
            let mut hand_left = Vec::new();
            let mut board = Vec::new();
            for (u, k) in units.into_iter().zip(keep) {
                match (u.from, k) {
                    (Origin::Hand(_), true) | (Origin::Triple, true) => {
                        steps.push(Step { kind: "play", name: u.name.clone(), card_id: u.card_id.clone() });
                        board.push(u);
                    }
                    (Origin::Hand(_), false) => hand_left.push(u.m),
                    (Origin::Offer(_), false) => {
                        if let Some(st) = steps.iter_mut().rev().find(|s| s.kind == "buy" && s.card_id == u.card_id && !s.name.ends_with(')')) {
                            st.name.push_str(" (à garder en main)");
                        }
                        hand_left.push(u.m);
                    }
                    (_, true) => board.push(u),
                    _ => {}
                }
            }
            // Deux plans au même board final : on garde celui qui laisse le plus d'or.
            let mut key: Vec<String> = board.iter().map(|u| format!("{}:{}:{}", u.card_id, u.m.atk, u.m.hp)).collect();
            key.sort();
            key.extend(hand_left.iter().map(|m| format!("main:{}", m.card_id)));
            let plan = Plan { upgrade, buys, board, hand_left, steps, gold_left, triples, new_pairs, eval: PlanEval::default() };
            match seen.get(&(upgrade, key.clone())) {
                Some(&j) if plans[j].gold_left < gold_left => plans[j] = plan,
                Some(_) => {}
                None => {
                    seen.insert((upgrade, key), plans.len());
                    plans.push(plan);
                }
            }
        }
    }
    plans
}

// --- Évaluation -------------------------------------------------------------------------

struct Ctx<'a> {
    inp: &'a RecruitInput,
    fx: &'a Effects,
    opps: Vec<(f64, Side)>,
    seeds: Vec<u64>,
}

fn my_side(c: &Ctx, p: &Plan) -> Side {
    Side {
        board: p.board.iter().map(|u| u.m.clone()).collect(),
        tier: c.inp.tier + p.upgrade as i32,
        hero_hp: c.inp.hp.max(1) as i32,
        hand: p.hand_left.clone(),
        gem_bonus: c.inp.gem_bonus,
        hero_power: c.inp.hero_power.clone(),
        hp_sdn: c.inp.hp_sdn,
        turn: c.inp.turn as i32,
        relay: None,
        deity: c.inp.deity.clone(),
    }
}

fn evaluate(c: &Ctx, p: &Plan, runs: u32) -> PlanEval {
    let me = c.fx.prepare_side(&my_side(c, p));
    let (mut win, mut tie, mut loss, mut lethal, mut taken, mut dealt, mut wsum) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for ((w, opp), seed) in c.opps.iter().zip(&c.seeds) {
        let r = simulate(&me, opp, c.fx, runs, 0, Some(*seed));
        win += w * r.win;
        tie += w * r.tie;
        loss += w * r.loss;
        lethal += w * r.lethal_for_me;
        taken += w * r.loss * r.avg_damage_taken;
        dealt += w * r.win * r.avg_damage_dealt;
        wsum += w;
    }
    let wsum = if wsum > 0.0 { wsum } else { 1.0 };
    let (win, tie, loss, lethal, taken, dealt) = (win / wsum, tie / wsum, loss / wsum, lethal / wsum, taken / wsum, dealt / wsum);
    let hp = c.inp.hp.max(1) as f64;
    // Perdre 5 PV à 40 PV n'a pas le même poids qu'à 10 PV.
    let danger = (30.0 / hp.max(6.0)).clamp(0.75, 4.0);
    let mut score = -taken * danger + 0.3 * dealt - lethal * 60.0;
    score += future_value(c.inp, p);
    PlanEval {
        steps: p.steps.clone(),
        score,
        win,
        tie,
        loss,
        lethal,
        hp_loss: taken,
        gold_left: p.gold_left,
        triples: p.triples,
        upgrade: p.upgrade,
        runs: runs * c.opps.len() as u32,
        synergies: synergy_links(&p.board).iter().map(|(i, n)| format!("{} ({n})", p.board[*i].name)).collect(),
        directions: Vec::new(),
    }
}

/// Évalue un board réellement posé contre les mêmes adversaires que le plan (débrief) :
/// victoire et PV perdus attendus au prochain combat.
pub fn evaluate_board(inp: &RecruitInput, board: &[MinionView], tier: i32, pool: &Pool, fx: &Effects, runs: u32) -> (f64, f64) {
    let mut opponents: Vec<Opponent> = inp.opponents.iter().take(MAX_OPPONENTS).cloned().collect();
    if opponents.is_empty() {
        opponents = synthetic_opponents(inp, pool, fx);
    }
    let me = fx.prepare_side(&Side {
        board: board.iter().map(|m| m.to_sim(fx)).collect(),
        tier,
        hero_hp: inp.hp.max(1) as i32,
        gem_bonus: inp.gem_bonus,
        hero_power: inp.hero_power.clone(),
        hp_sdn: inp.hp_sdn,
        turn: inp.turn as i32,
        deity: inp.deity.clone(),
        ..Default::default()
    });
    let (mut win, mut taken, mut wsum) = (0.0, 0.0, 0.0);
    for (i, o) in opponents.iter().enumerate() {
        let r = simulate(&me, &fx.prepare_side(&o.side), fx, runs, 0, Some(0x5eed_0000 + i as u64 * 104_729 + inp.turn as u64));
        win += o.weight * r.win;
        taken += o.weight * r.loss * r.avg_damage_taken;
        wsum += o.weight;
    }
    let wsum = if wsum > 0.0 { wsum } else { 1.0 };
    (win / wsum, taken / wsum)
}

/// Ce que le plan rapporte pour les tours suivants (en équivalent PV).
/// Identifiant de base d'une carte (sans la marque de la version dorée).
fn base_of(id: &str) -> &str {
    id.strip_suffix("_G").unwrap_or(id)
}

/// Les cartes qu'on a (board et main), en identifiants de base.
fn held(inp: &RecruitInput) -> Vec<&str> {
    inp.board.iter().chain(&inp.hand).map(|m| base_of(&m.card_id)).collect()
}

/// Valeur rapide d'une carte pour ce board, sans combat : direction de composition, copies
/// (paire, triple), stats et type partagé. Sert à comparer la taverne à une relance.
fn quick_value(inp: &RecruitInput, id: &str, tier: i32, atk: i32, hp: i32, races: u16) -> f64 {
    let now = held(inp);
    let base = base_of(id);
    let mut with = now.clone();
    with.push(base);
    let arch = inp.archetype * (archetypes::value(&with, inp.lobby, inp.turn) - archetypes::value(&now, inp.lobby, inp.turn));
    let copies = now.iter().filter(|b| **b == base).count();
    let dup = match copies {
        0 => 0.0,
        1 => 0.8,
        _ => 4.0 + tier as f64,
    };
    let same = inp.board.iter().filter(|m| crate::sim::engine::race_bits(&m.races) & races & !(1 << 11) != 0).count().min(4) as f64;
    arch + dup + 0.03 * (atk + hp) as f64 + 0.15 * same
}

fn future_value(inp: &RecruitInput, p: &Plan) -> f64 {
    let mut v = 0.0;
    if inp.synergy > 0.0 {
        v += inp.synergy * synergy_links(&p.board).iter().map(|(_, n)| (*n).min(4) as f64).sum::<f64>();
    }
    if p.upgrade {
        let curve = curve_tier(inp.turn);
        // Rattraper la courbe vaut cher ; la devancer beaucoup moins (mesuré au labo avec un
        // joueur guidé : 3,5 / 1 le faisait monter trop vite et finir 5,8e en moyenne)
        let base = if inp.tier < curve {
            5.0
        } else if inp.tier == curve {
            1.0
        } else {
            0.3
        };
        // Avec peu de PV, la survie immédiate passe avant le niveau.
        v += base * (inp.hp as f64 / 25.0).clamp(0.35, 1.2);
    }
    v += p.triples as f64 * (4.0 + inp.tier as f64);
    v += p.new_pairs as f64 * 0.8;
    // Direction de composition : ce que le plan rapproche (ou éloigne) d'un archétype de la saison
    if inp.archetype > 0.0 {
        let now = held(inp);
        let after: Vec<&str> = p.board.iter().map(|u| u.base.as_str()).chain(p.hand_left.iter().map(|m| base_of(&m.card_id))).collect();
        v += inp.archetype * (archetypes::value(&after, inp.lobby, inp.turn) - archetypes::value(&now, inp.lobby, inp.turn));
    }
    v += tavern_effects(&p.board);
    // Des stats gardées servent aussi aux combats suivants.
    v += p.board.iter().map(|u| (u.m.atk + u.m.hp) as f64).sum::<f64>() * 0.05;
    // L'or restant ne vaut que s'il permet de relancer puis d'acheter.
    if inp.reroll_cost > 0 && p.gold_left >= 3 + inp.reroll_cost {
        let rolls = ((p.gold_left - 3) / inp.reroll_cost).min(6);
        v += rolls as f64 * 0.4;
    }
    v
}

/// Effets de recrutement de chaque carte : mesurés dans les vraies parties quand on les a vus,
/// sinon lus dans le texte de la carte. Une carte jouée ce tour compte son effet immédiat ; un
/// effet qui revient (fin de tour, « chaque fois que »…) compte pour environ trois tours.
fn tavern_effects(board: &[Unit]) -> f64 {
    use crate::bg::{cardtext, tavernfx};
    // Prix en équivalent PV : stats gardées 0,05 ; une pièce d'or ~2 stats ; une carte en main ~3 pièces
    let value = |stats: f64, summon: f64, gold: f64, cards: f64| 0.05 * (stats + summon) + 0.1 * gold + 0.3 * cards;
    let races = |r: u16| board.iter().filter(|u| u.m.races & (r | (1 << 11)) != 0).count();
    let one = |u: &Unit, kind: &str| -> f64 {
        if let Some(s) = tavernfx::stat(&u.card_id, kind, 2) {
            let n = s.n as f64;
            return value(s.per_trigger(), s.summon_stats as f64 / n, (s.gold + s.max_gold) as f64 / n, s.to_hand as f64 / n);
        }
        let Some(t) = cardtext::get(&u.card_id).filter(|t| t.kind == kind) else { return 0.0 };
        let gold = if u.golden { 2.0 } else { 1.0 };
        let stats = (t.atk + t.hp) as f64 * t.targets(board.len(), races) as f64 * gold * cardtext::TEXT_FACTOR;
        t.rate * value(stats, t.summons * t.summon_stats as f64 * gold, t.gold as f64, t.to_hand)
    };
    board
        .iter()
        .map(|u| {
            let played = matches!(u.from, Origin::Offer(_) | Origin::Hand(_));
            let now = if played { one(u, "POWER").min(10.0) } else { 0.0 };
            now + (one(u, "TRIGGER") * 3.0).min(15.0)
        })
        .sum()
}

/// Synergies du board, pour expliquer le plan : chaque carte qui cite un type (« vos Murlocs »,
/// gemmes de sang…) ou une mécanique (« vos Râles d'agonie », « perd son Bouclier divin »…) et le
/// nombre de serviteurs qui en profitent. Elles ne s'ajoutent pas au score : le combat simulé et les
/// effets de taverne les comptent déjà (au labo, une prime de 0,6 PV par lien faisait finir le
/// joueur guidé 3,81e au lieu de 3,65e, et 4,10e à 1,5 PV).
fn synergy_links(board: &[Unit]) -> Vec<(usize, usize)> {
    links(&board.iter().map(|u| (u.m.races, u.refs, u.kw)).collect::<Vec<_>>())
}

/// Ce qu'un serviteur lu apporte aux synergies : (ses types, ce qu'il récompense, ses mécaniques).
pub fn link_bits(v: &MinionView) -> (u16, u16, u16) {
    use crate::bg::cardtext::{links, KW_DEATHRATTLE, KW_SHIELD};
    let (refs, kw) = links(&v.card_id);
    let kw = kw | if v.divine_shield { KW_SHIELD } else { 0 } | if v.special.contains(&"DEATHRATTLE") { KW_DEATHRATTLE } else { 0 };
    (crate::sim::engine::race_bits(&v.races), v.refs | refs, kw)
}

/// Les liens de synergie d'un board : (indice de la carte qui récompense, serviteurs qui en profitent).
pub fn links(items: &[(u16, u16, u16)]) -> Vec<(usize, usize)> {
    use crate::bg::cardtext::KW_ALL;
    const ALL: u16 = 1 << 11;
    items
        .iter()
        .enumerate()
        .filter(|(_, (_, refs, _))| *refs != 0)
        .map(|(i, (_, refs, _))| {
            let races = refs & !KW_ALL;
            let n = items
                .iter()
                .enumerate()
                .filter(|(j, (r, _, kw))| *j != i && (r & races != 0 || (races != 0 && r & ALL != 0) || kw & refs & KW_ALL != 0))
                .count();
            (i, n)
        })
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// Boards plausibles quand on ne connaît encore personne (début de partie).
pub(crate) fn synthetic_opponents(inp: &RecruitInput, pool: &Pool, fx: &Effects) -> Vec<Opponent> {
    let odds = Odds::new(pool, inp.lobby, &inp.taken);
    let mut rng = SmallRng::seed_from_u64(inp.turn as u64 * 7919);
    let size = (inp.turn.max(1) as usize).min(MAX_BOARD);
    let tier = curve_tier(inp.turn);
    (0..SYNTHETIC_BOARDS)
        .map(|k| {
            let mut board = Vec::new();
            while board.len() < size {
                let shop = odds.sample_shop(tier, &mut rng);
                let Some(c) = shop.first() else { break };
                board.push(fx.make(&c.id));
            }
            Opponent {
                name: format!("Board type n°{}", k + 1),
                weight: 1.0,
                side: Side { board, tier, hero_hp: 30, turn: inp.turn as i32, ..Default::default() },
            }
        })
        .collect()
}

fn run_all(c: &Ctx, plans: &mut [Plan], idx: &[usize], runs: u32) {
    let threads = worker_threads().min(idx.len()).max(1);
    let chunk = idx.len().div_ceil(threads);
    let evals: Vec<(usize, PlanEval)> = std::thread::scope(|sc| {
        let plans = &*plans;
        let handles: Vec<_> = idx
            .chunks(chunk.max(1))
            .map(|part| sc.spawn(move || part.iter().map(|&i| (i, evaluate(c, &plans[i], runs))).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    for (i, e) in evals {
        plans[i].eval = e;
    }
}

/// Calcule la recommandation du tour.
pub fn advise(inp: &RecruitInput, pool: &Pool, fx: &Effects) -> Recommendation {
    let t0 = std::time::Instant::now();
    let mut synthetic = false;
    let mut opponents: Vec<Opponent> = inp.opponents.iter().take(MAX_OPPONENTS).cloned().collect();
    // Les combats sur boards inventés sont rapides : on en prend plus pour lisser.
    if opponents.is_empty() {
        opponents = synthetic_opponents(inp, pool, fx);
        synthetic = true;
    }
    let c = Ctx {
        inp,
        fx,
        opps: opponents.iter().map(|o| (o.weight, fx.prepare_side(&o.side))).collect(),
        seeds: (0..opponents.len() as u64).map(|i| 0x5eed_0000 + i * 104_729 + inp.turn as u64).collect(),
    };
    let mut plans = build_plans(inp, pool, fx);
    let all: Vec<usize> = (0..plans.len()).collect();
    run_all(&c, &mut plans, &all, FAST_RUNS);
    let mut order = all.clone();
    order.sort_by(|a, b| plans[*b].eval.score.total_cmp(&plans[*a].eval.score));
    let top: Vec<usize> = order.iter().take(PRECISE_PLANS).copied().collect();
    // Le plan « ne rien faire » et les achats seuls servent de référence : précis eux aussi.
    let mut precise = top.clone();
    for (i, p) in plans.iter().enumerate() {
        if !p.upgrade && p.buys.count_ones() <= 1 && !precise.contains(&i) {
            precise.push(i);
        }
    }
    run_all(&c, &mut plans, &precise, PRECISE_RUNS);
    order.sort_by(|a, b| {
        let (pa, pb) = (&plans[*a], &plans[*b]);
        // Un plan évalué finement passe devant à score égal.
        pb.eval.score.total_cmp(&pa.eval.score).then(pb.eval.runs.cmp(&pa.eval.runs))
    });
    let combats: u32 = (plans.len() as u32 * FAST_RUNS + precise.len() as u32 * PRECISE_RUNS) * c.opps.len() as u32;
    // Le meilleur est forcément parmi les plans évalués finement.
    order.retain(|i| precise.contains(i));
    let best_i = order[0];
    let baseline_i = plans.iter().position(|p| !p.upgrade && p.buys == 0).unwrap_or(best_i);

    let offers = offer_evals(inp, &plans, best_i, baseline_i);
    let rolls = roll_odds(inp, pool, plans[best_i].eval.gold_left);
    let mut best = plans[best_i].eval.clone();
    // L'or qui reste peut payer un sort de taverne utile (effet mesuré ou lu dans son texte)
    if let Some(sp) = best_spell(inp, &plans[best_i].board, best.gold_left) {
        best.gold_left -= sp.cost;
        best.steps.push(Step { kind: "spell", name: sp.name.clone(), card_id: sp.card_id.clone() });
    }
    let final_bases: Vec<&str> = plans[best_i].board.iter().map(|u| u.base.as_str()).chain(plans[best_i].hand_left.iter().map(|m| base_of(&m.card_id))).collect();
    best.directions = archetypes::directions(&final_bases, inp.lobby, 2);
    let shop = shop_action(inp, pool, &plans[best_i], best.gold_left);
    if let Some(a) = &shop {
        best.steps.push(Step { kind: a.kind, name: a.why.clone(), card_id: String::new() });
    }
    Recommendation {
        turn: inp.turn,
        best,
        alternatives: order.iter().skip(1).take(2).map(|&i| plans[i].eval.clone()).collect(),
        baseline: plans[baseline_i].eval.clone(),
        offers,
        rolls,
        opponents: opponents.iter().map(|o| o.name.clone()).collect(),
        synthetic,
        combats,
        micros: t0.elapsed().as_micros() as u64,
        shop,
    }
}

/// Relancer ou geler. On compare la meilleure carte qui reste en taverne après le plan (valeur
/// rapide : composition, copies, stats, type) à ce que donne une relance, en moyenne sur des
/// tavernes tirées dans le pool restant. Relance si elle rapporte nettement plus et qu'il reste
/// de quoi acheter derrière ; gel si la carte qui reste vaut nettement plus qu'une relance mais
/// qu'on ne peut plus la prendre ce tour.
fn shop_action(inp: &RecruitInput, pool: &Pool, best: &Plan, gold_left: i64) -> Option<ShopAction> {
    if pool.is_empty() || inp.reroll_cost <= 0 {
        return None;
    }
    let left: Vec<&MinionView> = inp.offers.iter().enumerate().filter(|(i, _)| best.buys & (1 << i) == 0).map(|(_, v)| v).collect();
    let q = |v: &MinionView| quick_value(inp, &v.card_id, v.tier, v.atk, v.hp, crate::sim::engine::race_bits(&v.races));
    let (now, now_name) = left.iter().map(|v| (q(v), v.name.clone())).fold((0.0, String::new()), |a, b| if b.0 > a.0 { b } else { a });
    let odds = Odds::new(pool, inp.lobby, &inp.taken);
    let mut rng = SmallRng::seed_from_u64(0x5e1f + inp.turn as u64);
    let (mut sum, mut hits) = (0.0, 0);
    const N: usize = 60;
    let pieces = held(inp);
    for _ in 0..N {
        let shop = odds.sample_shop(inp.tier, &mut rng);
        let best = shop.iter().map(|c| quick_value(inp, &c.id, c.tier, c.atk, c.hp, c.races)).fold(0.0, f64::max);
        sum += best;
        if shop.iter().any(|c| {
            let mut w = pieces.clone();
            w.push(&c.id);
            archetypes::value(&w, inp.lobby, inp.turn) - archetypes::value(&pieces, inp.lobby, inp.turn) > 1.0
        }) {
            hits += 1;
        }
    }
    let reroll = sum / N as f64;
    let p_piece = hits as f64 / N as f64;
    let room = inp.board.len() + inp.hand.len() < 17;
    if gold_left >= inp.reroll_cost + 3 && room && reroll > now + 0.4 {
        let why = if p_piece >= 0.2 {
            format!("la taverne n'a plus rien d'utile ; une relance montre une pièce de ta compo {} fois sur 10", (p_piece * 10.0).round())
        } else {
            "la taverne n'a plus rien d'utile pour ton board".to_string()
        };
        return Some(ShopAction { kind: "reroll", why, now, reroll, p_piece });
    }
    if gold_left < 3 && now > reroll + 0.8 {
        return Some(ShopAction { kind: "freeze", why: format!("{now_name} vaut plus qu'une relance : garde-le pour le prochain tour"), now, reroll, p_piece });
    }
    None
}

/// Le sort de taverne le plus utile qu'on peut se payer avec l'or restant.
fn best_spell<'a>(inp: &'a RecruitInput, board: &[Unit], gold: i64) -> Option<&'a crate::bg::view::SpellOffer> {
    use crate::bg::{cardtext, tavernfx};
    let races = |r: u16| board.iter().filter(|u| u.m.races & (r | (1 << 11)) != 0).count();
    let value = |id: &str| -> f64 {
        if let Some(s) = tavernfx::stat(id, "POWER", 1) {
            let n = s.n as f64;
            return 0.05 * (s.per_trigger() + s.summon_stats as f64 / n) + 0.1 * (s.gold + s.max_gold) as f64 / n + 0.3 * s.to_hand as f64 / n;
        }
        cardtext::get(id).filter(|t| t.kind == "POWER").map_or(0.0, |t| {
            let stats = (t.atk + t.hp) as f64 * t.targets(board.len(), races) as f64 * cardtext::TEXT_FACTOR;
            0.05 * (stats + t.summons * t.summon_stats as f64) + 0.1 * t.gold as f64 + 0.3 * t.to_hand
        })
    };
    inp.spells
        .iter()
        .filter(|s| s.cost <= gold)
        .map(|s| (s, value(&s.card_id) / (s.cost.max(1) as f64)))
        .filter(|(_, v)| *v > 0.05)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| s)
}

/// Valeur immédiate d'un sort (ou d'un pouvoir) joué sur ce board, en équivalent PV : effet
/// mesuré dans tes parties, sinon lu dans son texte.
fn spell_value(id: &str, board: &[MinionView]) -> f64 {
    use crate::sim::engine::race_bits;
    let units: Vec<u16> = board.iter().map(|m| race_bits(&m.races)).collect();
    let races = |r: u16| units.iter().filter(|b| **b & (r | (1 << 11)) != 0).count();
    if let Some(s) = crate::bg::tavernfx::stat(id, "POWER", 1) {
        let n = s.n as f64;
        return 0.05 * (s.per_trigger() + s.summon_stats as f64 / n) + 0.1 * (s.gold + s.max_gold) as f64 / n + 0.3 * s.to_hand as f64 / n;
    }
    crate::bg::cardtext::get(id).filter(|t| t.kind == "POWER").map_or(0.0, |t| {
        let stats = (t.atk + t.hp) as f64 * t.targets(board.len(), races) as f64 * crate::bg::cardtext::TEXT_FACTOR;
        0.05 * (stats + t.summons * t.summon_stats as f64) + 0.1 * t.gold as f64 + 0.3 * t.to_hand
    })
}

/// Un serviteur représentatif d'un niveau (le 3e quart des stats imprimées), pour une découverte.
fn typical(tier: i32, pool: &Pool, fx: &Effects) -> Option<MinionView> {
    let mut c: Vec<&crate::bg::pool::PoolCard> = pool.cards.iter().filter(|c| c.tier == tier).collect();
    c.sort_by_key(|c| c.atk + c.hp);
    let pick = c.get(c.len() * 3 / 4)?;
    let mut m = fx.make(&pick.id);
    m.tier = tier;
    Some(MinionView::from_sim(&m))
}

/// Un sort de la taverne distordue (ou d'une découverte), traduit en ce qu'il change au tour :
/// serviteurs obtenus, or, board renforcé. Renvoie la valeur qui ne passe pas par le plan.
fn apply_spell(x: &mut RecruitInput, id: &str, text: &str, pool: &Pool, fx: &Effects) -> f64 {
    let t = text.to_lowercase();
    let num = |after: &str| t.split_once(after).and_then(|(_, r)| r.trim_start().split(|ch: char| !ch.is_ascii_digit()).next()?.parse::<i32>().ok());
    let best = x.board.iter().enumerate().max_by_key(|(_, m)| m.atk + m.hp).map(|(i, _)| i);
    if t.contains("deuxième pouvoir héroïque") {
        return 2.0;
    }
    if t.contains("niveaux 1, 2 et 3") || t.contains("niveaux 4, 5 et 6") {
        let tiers = if t.contains("4, 5 et 6") { [4, 5, 6] } else { [1, 2, 3] };
        x.hand.extend(tiers.iter().filter_map(|&k| typical(k, pool, fx)));
        return 0.0;
    }
    if t.contains("découvre") {
        if let Some(k) = num("niveau ").or_else(|| t.contains("de votre niveau").then_some(x.tier)) {
            let n = if t.contains("deux serviteurs") { 2 } else if t.contains("3 serviteurs") { 3 } else { 1 };
            for _ in 0..n {
                if let Some(m) = typical(k.clamp(1, 7), pool, fx) {
                    x.hand.push(m);
                }
            }
            return 0.0;
        }
    }
    if let Some(n) = num("vous gagnez ").filter(|_| t.contains("pièce")) {
        x.gold += n as i64;
        return if t.contains("maximum d’or") || t.contains("maximum d'or") { 2.0 } else { 0.0 };
    }
    if let Some(i) = best {
        let m = &mut x.board[i];
        if t.contains("puis double ses caractéristiques") {
            m.atk = (m.atk + 2) * 2;
            m.hp = (m.hp + 2) * 2;
            return 0.0;
        }
        if t.contains("devient doré") {
            m.atk *= 2;
            m.hp *= 2;
            m.golden = true;
            return 0.0;
        }
        if t.contains("copie exacte") {
            let c = m.clone();
            x.hand.push(c);
            return 0.0;
        }
    }
    // Le reste (taverne renforcée, Chronum, armure…) : valeur lue dans le texte, sinon un peu
    spell_value(id, &x.board).max(1.0)
}

/// Un choix possible dans une découverte (ou ce qu'on prend avec ses Chronum).
#[derive(Clone, Debug, Serialize)]
pub struct DiscoverPick {
    pub picks: Vec<usize>,
    pub names: Vec<String>,
    pub cost: i64,
    pub score: f64,
    /// Gain de score sur « ne rien prendre » (équivalent PV)
    pub delta: f64,
    pub win: f64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct DiscoverAdvice {
    pub turn: i64,
    pub source: String,
    pub source_name: String,
    pub budget: Option<i64>,
    /// Meilleurs choix d'abord
    pub ranked: Vec<DiscoverPick>,
    pub micros: u64,
}

/// Conseil pour une découverte : chaque option (ou, dans la taverne distordue, chaque lot payable
/// avec ses Chronum) est ajoutée à la main, puis le tour est replanifié par `advise` ; un sort
/// compte sa valeur immédiate.
pub fn advise_discover(inp: &RecruitInput, d: &crate::bg::view::Discover, pool: &Pool, fx: &Effects) -> DiscoverAdvice {
    let t0 = std::time::Instant::now();
    let n = d.options.len().min(6);
    let cost = |i: usize| d.costs.get(i).copied().unwrap_or(0);
    let mut combos: Vec<Vec<usize>> = (0..n).filter(|&i| d.budget.is_none_or(|b| cost(i) <= b)).map(|i| vec![i]).collect();
    if let Some(b) = d.budget {
        for i in 0..n {
            for j in i + 1..n {
                if cost(i) + cost(j) <= b {
                    combos.push(vec![i, j]);
                }
            }
        }
    }
    let base = advise(inp, pool, fx).best.score;
    let mut ranked: Vec<DiscoverPick> = combos
        .into_iter()
        .map(|c| {
            let mut x = inp.clone();
            let mut extra = 0.0;
            for &i in &c {
                match d.minions.get(i).cloned().flatten() {
                    Some(m) => x.hand.push(m),
                    None => extra += apply_spell(&mut x, &d.options[i], d.texts.get(i).map_or("", |t| t.as_str()), pool, fx),
                }
            }
            let r = advise(&x, pool, fx);
            DiscoverPick {
                names: c.iter().map(|&i| d.names.get(i).cloned().unwrap_or_default()).collect(),
                cost: c.iter().map(|&i| cost(i)).sum(),
                score: r.best.score + extra,
                delta: r.best.score + extra - base,
                win: r.best.win,
                picks: c,
            }
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    DiscoverAdvice {
        turn: inp.turn,
        source: d.source.clone(),
        source_name: d.source_name.clone(),
        budget: d.budget,
        ranked,
        micros: t0.elapsed().as_micros() as u64,
    }
}

fn offer_evals(inp: &RecruitInput, plans: &[Plan], best_i: usize, baseline_i: usize) -> Vec<OfferEval> {
    let n_off = inp.offers.len().min(7);
    let base = &plans[baseline_i].eval;
    (0..n_off)
        .map(|i| {
            let bit = 1 << i;
            let best_with = plans.iter().filter(|p| p.buys & bit != 0).map(|p| p.eval.score).fold(f64::NEG_INFINITY, f64::max);
            let best_without = plans.iter().filter(|p| p.buys & bit == 0).map(|p| p.eval.score).fold(f64::NEG_INFINITY, f64::max);
            let alone = plans.iter().find(|p| !p.upgrade && p.buys == bit);
            let v = &inp.offers[i];
            let now = held(inp);
            let mut with = now.clone();
            with.push(base_of(&v.card_id));
            let arch = inp.archetype * (archetypes::value(&with, inp.lobby, inp.turn) - archetypes::value(&now, inp.lobby, inp.turn));
            OfferEval {
                arch,
                comp: (arch > 0.05).then(|| archetypes::role_of(base_of(&v.card_id), &now, inp.lobby)).flatten(),
                index: i,
                card_id: v.card_id.clone(),
                name: v.name.clone(),
                delta: if best_with.is_finite() && best_without.is_finite() { best_with - best_without } else { 0.0 },
                win_delta: alone.map_or(0.0, |p| p.eval.win - base.win),
                triple: alone.is_some_and(|p| p.triples > 0),
                pair: alone.is_some_and(|p| p.new_pairs > 0),
                in_best: plans[best_i].buys & bit != 0,
            }
        })
        .collect()
}

/// Chances de compléter chaque paire : par relance, et sur les relances que permet l'or.
pub fn roll_odds(inp: &RecruitInput, pool: &Pool, gold_left: i64) -> Vec<RollOdds> {
    if inp.reroll_cost <= 0 || pool.is_empty() {
        return Vec::new();
    }
    let odds = Odds::new(pool, inp.lobby, &inp.taken);
    // Il faut garder 3 pièces pour acheter la copie trouvée.
    let rolls = ((gold_left - 3).max(0) / inp.reroll_cost) as u32;
    let mut count: HashMap<String, (usize, String)> = HashMap::new();
    for v in inp.board.iter().chain(&inp.hand).filter(|v| !v.golden && !pool.is_golden(&v.card_id)) {
        let e = count.entry(pool.base_id(&v.card_id).to_string()).or_insert((0, v.name.clone()));
        e.0 += 1;
    }
    let mut out: Vec<RollOdds> = count
        .into_iter()
        .filter(|(_, (n, _))| *n == 2)
        .filter(|(id, _)| pool.get(id).is_some_and(|c| c.tier <= inp.tier))
        .map(|(id, (_, name))| {
            let p = odds.p_refresh(odds.copies(&id), inp.tier);
            RollOdds { card_id: id, name, p_refresh: p, p_turn: within(p, rolls) }
        })
        .collect();
    out.sort_by(|a, b| b.p_refresh.total_cmp(&a.p_refresh));
    out
}
