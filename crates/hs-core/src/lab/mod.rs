//! Le labo : des parties complètes de Battlegrounds (8 joueurs) jouées par des bots, pour
//! entraîner l'IA et vérifier les projections sur des parties dont on connaît tout.
//!
//! Ce qui est fidèle au jeu : pool partagé (copies par niveau), boutique par niveau, or par tour,
//! coûts de niveau dégressifs, achats / ventes / relances, triples (doré + découverte du niveau
//! au-dessus), appariements sans revoir le même adversaire, fantôme quand le nombre est impair,
//! combats complets du simulateur, dégâts plafonnés comme en solo (5, 10, 15 puis sans plafond).
//!
//! Ce qui est modélisé globalement : tout ce qui fait grandir un board hors combat (cris de guerre,
//! effets de fin de tour, sorts de taverne, pouvoirs héroïques, gemmes…). Chaque tour, un « budget
//! de stats » est réparti sur le board ; il est calé pour que les boards du labo ressemblent à ceux
//! observés dans les vraies parties (`calibrate`).

pub mod forecast;

use std::collections::HashMap;

use rand::rngs::SmallRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::Serialize;

use crate::bg::pool::{Odds, Pool, SHOP_SIZE};
use std::cell::{Cell, RefCell};

use crate::bg::advisor::{self, Opponent, RecruitInput};
use crate::bg::cardtext::TextFx;
use crate::bg::MinionView;
use crate::bg::tavernfx::{ShopBoost, Stat, Table};
use crate::sim::{simulate, Effects, Minion, Side};

/// Coût pour passer au niveau t (avant réduction de 1 par tour)
pub const UP_COST: [i32; 7] = [0, 0, 5, 7, 8, 11, 11];
pub const MAX_ROUNDS: usize = 30;
/// Taille de la main (MAXHANDSIZE lu dans le Power.log)
pub const MAX_HAND: usize = 10;
const ALL: u16 = 1 << 11;

/// Plafond de dégâts d'un combat en solo (observé dans les journaux : 5 aux trois premiers
/// combats, 10 jusqu'au 7e, 15 ensuite, retiré vers le 10e).
pub fn damage_cap(round: usize) -> i32 {
    match round {
        1..=3 => 5,
        4..=7 => 10,
        8..=9 => 15,
        _ => 0,
    }
}

/// Façon de jouer d'un bot : tour visé pour chaque niveau, goût pour la relance, et part du
/// budget de stats qu'il obtient (les joueurs qui « scalent » bien ou mal).
#[derive(Clone, Debug, Serialize)]
pub struct Style {
    pub name: &'static str,
    /// curve[t] = tour à partir duquel il veut le niveau t
    pub curve: [usize; 7],
    pub reroll: f64,
}

pub const STYLES: [Style; 4] = [
    Style { name: "standard", curve: [0, 0, 2, 4, 6, 10, 13], reroll: 0.5 },
    Style { name: "rapide", curve: [0, 0, 2, 4, 5, 8, 10], reroll: 0.3 },
    Style { name: "tempo", curve: [0, 0, 3, 5, 7, 11, 14], reroll: 0.8 },
    Style { name: "reroll", curve: [0, 0, 2, 5, 7, 12, 15], reroll: 1.0 },
];

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Config {
    pub players: usize,
    /// Budget de stats par board et par tour (index = tour)
    pub scaling: Vec<f64>,
    /// Dispersion (log) du talent de « scaling » entre joueurs
    pub spread: f64,
    /// Variation du talent d'un tour à l'autre (cartes clés trouvées ou non, triples…)
    #[serde(default)]
    pub drift: f64,
    /// Rendement d'un niveau de taverne d'avance sur le lobby (meilleures cartes pour grandir)
    #[serde(default = "one")]
    pub tier_yield: f64,
    /// Décalage des courbes de niveau des styles (en tours, pour coller aux vrais lobbys)
    pub curve_shift: i32,
    /// Part des effets de cartes (mesurés, lus, bonus de la taverne) gardée à chaque tour : quand le
    /// labo gonfle sans budget à retirer, c'est elle qui baisse (index = tour, 1 par défaut)
    #[serde(default)]
    pub effects: Vec<f64>,
}

impl Config {
    fn effects_at(&self, round: usize) -> f64 {
        self.effects.get(round).copied().unwrap_or(1.0)
    }
}

impl Default for Config {
    fn default() -> Self {
        // Point de départ avant calibrage : de quoi suivre à peu près une partie moyenne.
        let scaling = (0..=MAX_ROUNDS).map(|r| 1.5 * (1.32f64).powi(r as i32)).collect();
        Config { players: 8, scaling, spread: 0.45, drift: 0.0, tier_yield: 1.0, curve_shift: 0, effects: Vec::new() }
    }
}

fn one() -> f64 {
    1.0
}

/// Niveau moyen des joueurs encore en vie, par tour, dans les vrais lobbys solo.
const TIER_REF: [f64; 16] = [1.0, 1.0, 1.8, 1.8, 2.2, 2.6, 2.9, 3.3, 4.0, 4.4, 4.4, 4.5, 4.5, 4.6, 4.7, 4.8];

#[derive(Clone, Debug)]
pub struct Bot {
    pub pid: usize,
    pub style: usize,
    pub curve: [usize; 7],
    pub talent: f64,
    pub hp: i32,
    pub tier: i32,
    pub up_cost: i32,
    pub board: Vec<Minion>,
    /// Main : achats gardés pour un triple quand le board est plein, cartes données en main
    pub hand: Vec<Minion>,
    pub focus: u16,
    pub alive: bool,
    pub streak: i32,
    pub triples: i32,
    pub placement: usize,
    pub last_opp: Option<usize>,
    /// Or maximum gagné par des effets
    pub max_gold: i32,
    /// Pouvoir héroïque (mesuré dans tes parties) : carte et façon de se déclencher
    pub power: Option<(String, &'static str)>,
}

/// Un joueur au moment d'un combat.
#[derive(Clone, Debug, Serialize)]
pub struct Record {
    pub game: u64,
    pub round: usize,
    pub pid: usize,
    pub style: &'static str,
    pub talent: f64,
    pub tier: i32,
    pub hp: i32,
    pub size: usize,
    /// Cartes en main
    pub hand: usize,
    pub stats: i32,
    pub avg: f64,
    pub golden: usize,
    pub triples: i32,
    pub streak: i32,
    pub focus_count: usize,
    pub alive: usize,
    pub opp: Option<usize>,
    /// 1 victoire, 0,5 égalité, 0 défaite
    pub result: f64,
    pub damage_taken: i32,
    pub placement: usize,
    #[serde(skip)]
    pub board: Vec<Minion>,
}

pub struct GameLog {
    pub records: Vec<Record>,
    pub rounds: usize,
}

fn keyword_value(m: &Minion) -> f64 {
    let s = (m.atk + m.hp) as f64;
    let mut v = 0.0;
    if m.divine_shield {
        v += 2.0 + 0.5 * m.atk as f64;
    }
    if m.taunt {
        v += 1.0;
    }
    if m.venomous || m.poisonous {
        v += 4.0;
    }
    if m.reborn {
        v += s / 3.0;
    }
    if m.windfury > 0 {
        v += 0.5 * m.atk as f64;
    }
    if m.cleave {
        v += 0.5 * m.atk as f64;
    }
    v
}

/// Ce que vaut un serviteur pour un bot : stats, mots-clés, niveau (proxy de la puissance de
/// l'effet), et cohérence avec son type.
fn value(m: &Minion, focus: u16) -> f64 {
    let mut v = (m.atk + m.hp) as f64 + keyword_value(m) + 2.5 * m.tier as f64;
    if focus != 0 && (m.races & focus != 0 || m.races & ALL != 0) {
        v += 4.0 + m.tier as f64;
    }
    if m.golden {
        v += 6.0;
    }
    v
}

pub struct Arena<'a> {
    /// Tour en cours (pour les bonus de la taverne)
    round: Cell<usize>,
    pub cfg: Config,
    pub pool: &'a Pool,
    pub fx: &'a Effects,
    /// Effets de taverne mesurés dans les vraies parties (carte par carte) et bonus de la taverne
    pub measured: Option<(Table, ShopBoost)>,
    /// Stats données par les effets mesurés et par le budget global (pour savoir ce qui est expliqué)
    pub from_measured: Cell<f64>,
    pub from_budget: Cell<f64>,
    /// Effets lus dans le texte des cartes (pour celles jamais mesurées), et leur correction
    pub text: HashMap<String, TextFx>,
    pub text_factor: f64,
    pub from_text: Cell<f64>,
    /// Pouvoirs héroïques mesurés dans les vraies parties (donnés au hasard aux bots)
    pub powers: Vec<(String, &'static str)>,
    /// Sorts de la taverne (id, niveau) que les bots peuvent acheter ; leur coût ≈ leur niveau
    pub spells: Vec<(String, i32)>,
    /// Joueur qui suit le conseiller de l'app (pour mesurer ce que valent ses conseils)
    pub guided: Option<usize>,
    /// Prime de synergie du joueur guidé (essais du spécialiste des synergies)
    pub synergy: f64,
    /// Joueur guidé : poids de la direction de composition (archétypes), 1 comme en partie
    pub archetype: f64,
    /// Boards des autres joueurs au début du tour (ce que le conseiller voit)
    boards: RefCell<Vec<(usize, Side)>>,
    /// Parties en Duo : 4 équipes de deux, PV partagés, combats en relais
    pub duo: bool,
    /// Taverne distordue : serviteurs chronodistordus des niveaux 3 et 5
    timewarped: [Vec<String>; 2],
}

impl<'a> Arena<'a> {
    pub fn new(cfg: Config, pool: &'a Pool, fx: &'a Effects) -> Self {
        Arena { round: Cell::new(0), cfg, pool, fx, measured: None, from_measured: Cell::new(0.0), from_budget: Cell::new(0.0), text: HashMap::new(), text_factor: 1.0, from_text: Cell::new(0.0), powers: Vec::new(), spells: Vec::new(), guided: None, synergy: 0.0, archetype: crate::bg::advisor::ARCHETYPE, boards: RefCell::new(Vec::new()), duo: false, timewarped: [fx.timewarped(3), fx.timewarped(5)] }
    }

    /// Les bots appliquent ce que chaque carte fait vraiment (mesuré dans le Power.log).
    pub fn with_measured(mut self, table: Table, boost: ShopBoost) -> Self {
        // Pouvoirs héroïques : « …_HP_… » ou « …_HERO_…p », vus au moins deux fois
        let mut powers: Vec<(String, &'static str)> = table
            .0
            .iter()
            .filter(|(_, s)| s.n >= 2 && !s.summary().is_empty())
            .filter_map(|(k, _)| {
                let (id, kind) = k.split_once('|')?;
                let power = id.contains("_HP_") || (id.contains("_HERO_") && id.ends_with('p'));
                power.then(|| (id.to_string(), if kind == "POWER" { "POWER" } else { "TRIGGER" }))
            })
            .collect();
        powers.sort();
        self.powers = powers;
        self.measured = Some((table, boost));
        self
    }

    /// Les bots appliquent aussi ce que dit le texte des cartes jamais vues agir.
    pub fn with_text(mut self, text: HashMap<String, TextFx>, factor: f64) -> Self {
        self.text = text;
        self.text_factor = factor;
        self
    }

    /// Les bots achètent aussi des sorts de la taverne (ceux dont on connaît l'effet).
    pub fn with_spells(mut self, spells: Vec<(String, i32)>, text: HashMap<String, TextFx>) -> Self {
        self.text.extend(text);
        self.spells = spells.into_iter().filter(|(id, _)| self.text.get(id).is_some_and(|f| f.kind == "POWER" && (f.atk + f.hp > 0 || f.summons > 0.0 || f.gold > 0)) || self.effect(id, "POWER").is_some()).collect();
        self
    }

    /// Effet lu dans le texte, appliqué au board du bot.
    fn text_effect(&self, b: &mut Bot, card_id: &str, kind: &str, round: usize, gold: &mut i32, rng: &mut SmallRng) {
        let base = self.pool.base_id(card_id);
        let Some(f) = self.text.get(card_id).or_else(|| self.text.get(base)).filter(|f| f.kind == kind) else { return };
        let golden = if card_id != base { 2.0 } else { 1.0 };
        let n = f.targets(b.board.len(), |r| b.board.iter().filter(|m| m.races & (r | ALL) != 0).count());
        let scale = (round as f64 / 8.0).clamp(0.5, 2.5);
        let stats = (f.atk + f.hp) as f64 * n as f64 * f.rate * golden * self.text_factor * scale;
        let before = self.from_measured.get();
        self.give(b, stats, n as f64, rng);
        self.summon(b, f.summons * f.rate, f.summon_stats as f64 * golden, rng);
        let added = self.from_measured.get() - before;
        self.from_measured.set(before);
        self.from_text.set(self.from_text.get() + added);
        *gold += (f.gold as f64 * f.rate).round() as i32;
    }

    fn effect(&self, card_id: &str, kind: &str) -> Option<&Stat> {
        let (t, _) = self.measured.as_ref()?;
        let base = self.pool.base_id(card_id);
        t.get(card_id, kind).or_else(|| t.get(base, kind))
    }

    /// Stats données par un effet, réparties sur ses cibles habituelles.
    fn give(&self, b: &mut Bot, stats: f64, targets: f64, rng: &mut SmallRng) {
        if b.board.is_empty() || stats <= 0.0 {
            return;
        }
        let stats = stats * self.cfg.effects_at(self.round.get());
        let n = (targets.round() as usize).clamp(1, b.board.len());
        let mut idx: Vec<usize> = (0..b.board.len()).collect();
        idx.shuffle(rng);
        let each = stats / n as f64;
        for i in idx.into_iter().take(n) {
            b.board[i].atk += (each * 0.45).round() as i32;
            b.board[i].hp += (each * 0.55).round() as i32;
        }
        self.from_measured.set(self.from_measured.get() + stats);
    }

    /// Stats mesurées d'un effet : la part qui allait en main va à une carte de la main (perdue
    /// si la main est vide), le reste au board.
    fn give_split(&self, b: &mut Bot, s: &Stat, k: f64, rng: &mut SmallRng) {
        let n = s.n.max(1) as f64;
        let hand = s.hand as f64 / n * k;
        self.give(b, s.per_trigger() * k - hand, s.targets as f64 / n, rng);
        if hand > 0.0 {
            if let Some(m) = b.hand.choose_mut(rng) {
                m.atk += (hand * 0.45).round() as i32;
                m.hp += (hand * 0.55).round() as i32;
                self.from_measured.set(self.from_measured.get() + hand);
            }
        }
    }

    /// Cartes données en main par un effet : une carte du niveau du joueur.
    fn to_hand(&self, b: &mut Bot, count: f64, rng: &mut SmallRng) {
        let k = count.floor() as usize + usize::from(rng.gen::<f64>() < count.fract());
        for _ in 0..k {
            if b.hand.len() >= MAX_HAND {
                break;
            }
            let odds = Odds::new(self.pool, 0, &HashMap::new());
            if let Some(c) = odds.sample_shop(b.tier, rng).into_iter().next() {
                b.hand.push(self.fx.make(&c.id));
            }
        }
    }

    /// Effet d'une carte jouée (cri de guerre, sort) : stats, invocations, or.
    fn on_play(&self, b: &mut Bot, card_id: &str, round: usize, gold: &mut i32, rng: &mut SmallRng) {
        let Some(s) = self.effect(card_id, "POWER").cloned() else {
            return self.text_effect(b, card_id, "POWER", round, gold, rng);
        };
        let n = s.n.max(1) as f64;
        // Peu d'observations : on modère l'effet mesuré
        let trust = n / (n + 1.0);
        let scale = turn_scale(round, &s);
        self.give_split(b, &s, trust * scale, rng);
        self.summon(b, s.summons as f64 / n * trust, s.summon_stats as f64 / n * scale, rng);
        self.to_hand(b, s.to_hand as f64 / n * trust, rng);
        *gold += (s.gold as f64 / n * trust).round() as i32;
        b.max_gold += (s.max_gold as f64 / n * trust).round() as i32;
    }

    fn summon(&self, b: &mut Bot, count: f64, stats: f64, rng: &mut SmallRng) {
        let k = count.floor() as usize + usize::from(rng.gen::<f64>() < count.fract());
        for _ in 0..k {
            if b.board.len() >= 7 {
                break;
            }
            let per = (stats / count.max(1.0)).max(2.0);
            let m = Minion { atk: (per * 0.45).round().max(1.0) as i32, hp: (per * 0.55).round().max(1.0) as i32, tier: 1, ..Default::default() };
            self.from_measured.set(self.from_measured.get() + per);
            b.board.push(m);
        }
    }

    /// Fin du recrutement : les effets qui se déclenchent à chaque tour (fin de tour…).
    fn end_of_turn(&self, b: &mut Bot, round: usize, rng: &mut SmallRng) {
        let mut ids: Vec<String> = b.board.iter().map(|m| m.card_id.to_string()).collect();
        // Pouvoir héroïque passif : il se déclenche comme un effet de fin de tour
        if let Some((id, "TRIGGER")) = b.power.as_ref().map(|(i, k)| (i.clone(), *k)) {
            ids.push(id);
        }
        for id in ids {
            let Some(s) = self.effect(&id, "TRIGGER").cloned() else {
                let mut g = 0;
                self.text_effect(b, &id, "TRIGGER", round, &mut g, rng);
                continue;
            };
            let n = s.n.max(1) as f64;
            let trust = n / (n + 1.0);
            let scale = turn_scale(round, &s);
            self.give_split(b, &s, trust * scale, rng);
            self.summon(b, s.summons as f64 / n * trust, s.summon_stats as f64 / n * scale, rng);
            self.to_hand(b, s.to_hand as f64 / n * trust, rng);
        }
    }

    /// Bonus de la taverne observé pour ce type à ce moment de la partie.
    fn shop_boost(&self, m: &mut Minion, round: usize) {
        let Some((_, boost)) = self.measured.as_ref() else { return };
        let r = round as i64;
        let bucket = (r - 2).max(1)..=(r + 2);
        let mut best: Option<f64> = None;
        for (i, race) in crate::sim::engine::RACES.iter().enumerate() {
            if m.races & (1 << i) != 0 {
                if let Some((v, n)) = boost.average(race, bucket.clone()).filter(|(_, n)| *n >= 3) {
                    let v = v * n as f64 / (n as f64 + 3.0);
                    best = Some(best.map_or(v, |b: f64| b.max(v)));
                }
            }
        }
        if let Some(v) = best.filter(|v| *v > 0.0).map(|v| v * self.cfg.effects_at(round)) {
            m.atk += (v * 0.5).round() as i32;
            m.hp += (v * 0.5).round() as i32;
        }
    }

    /// Une partie complète.
    pub fn play(&self, game: u64) -> GameLog {
        let mut rng = SmallRng::seed_from_u64(game.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        // 5 types dans le lobby parmi ceux du pool
        let mut races: Vec<u16> = (0..11).map(|b| 1u16 << b).filter(|r| self.pool_races() & r != 0).collect();
        races.shuffle(&mut rng);
        let lobby = races.iter().take(5).fold(0, |a, r| a | r);
        let mut taken: HashMap<String, u32> = HashMap::new();
        let mut bots: Vec<Bot> = (0..self.cfg.players)
            .map(|pid| {
                let style = rng.gen_range(0..STYLES.len());
                let mut curve = STYLES[style].curve;
                for c in curve.iter_mut().skip(3) {
                    *c = (*c as i32 + self.cfg.curve_shift + rng.gen_range(-1..=1)).max(2) as usize;
                }
                let talent = (self.cfg.spread * gauss(&mut rng)).exp();
                Bot {
                    pid,
                    style,
                    curve,
                    talent,
                    hp: 30 + rng.gen_range(8..=18),
                    tier: 1,
                    up_cost: UP_COST[2] + 1,
                    board: Vec::new(),
                    hand: Vec::new(),
                    focus: 0,
                    alive: true,
                    streak: 0,
                    triples: 0,
                    placement: 0,
                    last_opp: None,
                    max_gold: 0,
                    power: self.powers.choose(&mut rng).cloned(),
                }
            })
            .collect();
        // Équipes : un joueur seul, ou deux coéquipiers en Duo (PV partagés, ~60 au départ)
        let teams: Vec<Vec<usize>> = if self.duo { (0..bots.len() / 2).map(|t| vec![2 * t, 2 * t + 1]).collect() } else { (0..bots.len()).map(|p| vec![p]).collect() };
        if self.duo {
            for t in &teams {
                let hp = 48 + rng.gen_range(0..=12);
                for &p in t {
                    bots[p].hp = hp;
                }
            }
        }
        let team_of = |pid: usize| if self.duo { pid / 2 } else { pid };
        let mut records: Vec<Record> = Vec::new();
        let mut ghost: Option<Bot> = None;
        let mut round = 0;
        let alive_teams = |bots: &[Bot]| teams.iter().filter(|t| bots[t[0]].alive).count();
        while alive_teams(&bots) > 1 && round < MAX_ROUNDS {
            round += 1;
            self.round.set(round);
            if self.guided.is_some() {
                *self.boards.borrow_mut() = bots.iter().filter(|b| b.alive && !b.board.is_empty()).map(|b| (b.pid, Side { board: b.board.clone(), hand: b.hand.clone(), tier: b.tier, hero_hp: b.hp.max(1), turn: round as i32, ..Default::default() })).collect();
            }
            for b in bots.iter_mut().filter(|b| b.alive) {
                self.recruit(b, round, lobby, &mut taken, &mut rng);
            }
            // Appariements (par équipe) : on évite de retomber sur le dernier adversaire.
            let mut alive: Vec<usize> = (0..teams.len()).filter(|t| bots[teams[*t][0]].alive).collect();
            alive.shuffle(&mut rng);
            let mut pairs: Vec<(usize, Option<usize>)> = Vec::new();
            while let Some(a) = alive.pop() {
                let last = bots[teams[a][0]].last_opp.map(team_of);
                let pick = alive.iter().position(|o| last != Some(*o)).or(if alive.is_empty() { None } else { Some(0) });
                match pick {
                    Some(i) => pairs.push((a, Some(alive.remove(i)))),
                    None => pairs.push((a, None)),
                }
            }
            let n_alive = alive_teams(&bots);
            let cap = if self.duo { if round < 10 { 15 } else { 0 } } else { damage_cap(round) };
            for (a, b) in pairs {
                let one = |x: &Bot| Side { board: x.board.clone(), hand: x.hand.clone(), tier: x.tier, hero_hp: x.hp.max(1), turn: round as i32, ..Default::default() };
                // En Duo, un coéquipier (au hasard) ouvre le combat, l'autre prend le relais
                let side = |t: &[usize], rng: &mut SmallRng| {
                    let mut m = t.to_vec();
                    m.shuffle(rng);
                    let mut s = one(&bots[m[0]]);
                    if let Some(&r) = m.get(1) {
                        s.relay = Some(Box::new(one(&bots[r])));
                    }
                    s
                };
                let sa = side(&teams[a], &mut rng);
                let sb = match b {
                    Some(b) => side(&teams[b], &mut rng),
                    None => match &ghost {
                        Some(g) => one(g),
                        None => Side { tier: 1, hero_hp: 1, ..Default::default() },
                    },
                };
                let r = simulate(&sa, &sb, self.fx, 1, cap, Some(rng.gen()));
                let (res_a, dmg_a, dmg_b) = if r.win > 0.5 {
                    (1.0, 0, r.avg_damage_dealt.round() as i32)
                } else if r.loss > 0.5 {
                    (0.0, r.avg_damage_taken.round() as i32, 0)
                } else {
                    (0.5, 0, 0)
                };
                let mut push = |me: &Bot, opp: Option<usize>, result: f64, taken_dmg: i32| {
                    let focus_count = me.board.iter().filter(|m| me.focus != 0 && m.races & (me.focus | ALL) != 0).count();
                    let stats: i32 = me.board.iter().map(|m| m.atk + m.hp).sum();
                    records.push(Record {
                        game,
                        round,
                        pid: me.pid,
                        style: STYLES[me.style].name,
                        talent: me.talent,
                        tier: me.tier,
                        hp: me.hp,
                        size: me.board.len(),
                        hand: me.hand.len(),
                        stats,
                        avg: if me.board.is_empty() { 0.0 } else { stats as f64 / me.board.len() as f64 },
                        golden: me.board.iter().filter(|m| m.golden).count(),
                        triples: me.triples,
                        streak: me.streak,
                        focus_count,
                        alive: n_alive,
                        opp,
                        result,
                        damage_taken: taken_dmg,
                        placement: 0,
                        board: me.board.clone(),
                    });
                };
                let opp_b = b.map(|b| teams[b][0]);
                for &p in &teams[a] {
                    push(&bots[p], opp_b, res_a, dmg_a);
                }
                if let Some(b) = b {
                    for &p in &teams[b] {
                        push(&bots[p], Some(teams[a][0]), 1.0 - res_a, dmg_b);
                    }
                }
                let hit = |x: &mut Bot, d: i32, res: f64, opp: Option<usize>| {
                    x.hp -= d;
                    x.streak = if res < 0.5 { x.streak.min(0) - 1 } else { x.streak.max(0) + 1 };
                    x.last_opp = opp;
                };
                for &p in &teams[a] {
                    hit(&mut bots[p], dmg_a, res_a, opp_b);
                }
                if let Some(b) = b {
                    for &p in &teams[b] {
                        hit(&mut bots[p], dmg_b, 1.0 - res_a, Some(teams[a][0]));
                    }
                }
            }
            // Éliminations : les PV les plus bas finissent derniers.
            let mut dead: Vec<usize> = (0..teams.len()).filter(|t| bots[teams[*t][0]].alive && bots[teams[*t][0]].hp <= 0).collect();
            dead.sort_by_key(|t| bots[teams[*t][0]].hp);
            let mut place = alive_teams(&bots);
            for t in dead {
                for &p in &teams[t] {
                    bots[p].alive = false;
                    bots[p].placement = place;
                    let gone: Vec<Minion> = std::mem::take(&mut bots[p].board).into_iter().chain(std::mem::take(&mut bots[p].hand)).collect();
                    for m in gone {
                        give_back(&mut taken, self.pool, &m);
                    }
                }
                place -= 1;
                let p = teams[t][0];
                ghost = Some(bots[p].clone());
                if let Some(g) = ghost.as_mut() {
                    g.board = records.iter().rev().find(|r| r.pid == p).map(|r| r.board.clone()).unwrap_or_default();
                }
            }
        }
        // Survivants au bout des tours maximum : classés par PV.
        let mut survivors: Vec<usize> = (0..teams.len()).filter(|t| bots[teams[*t][0]].alive).collect();
        survivors.sort_by_key(|t| -bots[teams[*t][0]].hp);
        for (i, t) in survivors.into_iter().enumerate() {
            for &p in &teams[t] {
                bots[p].placement = i + 1;
            }
        }
        for r in records.iter_mut() {
            r.placement = bots[r.pid].placement;
        }
        GameLog { records, rounds: round }
    }

    fn pool_races(&self) -> u16 {
        self.pool.cards.iter().fold(0, |a, c| a | c.races) & !ALL
    }

    fn recruit(&self, b: &mut Bot, round: usize, lobby: u16, taken: &mut HashMap<String, u32>, rng: &mut SmallRng) {
        b.talent *= (self.cfg.drift * gauss(rng)).exp();
        let mut gold = (round as i32 + 2).min(10) + b.max_gold;
        let gold0 = gold;
        let mut spent = 0;
        b.up_cost = (b.up_cost - 1).max(0);
        self.alt_tavern(b, round, rng);
        self.play_hand(b, round, &mut gold, rng);
        if self.guided == Some(b.pid) {
            self.shop_advised(b, round, lobby, taken, rng, &mut gold, &mut spent);
        } else {
            self.shop_heuristic(b, round, lobby, taken, rng, &mut gold, &mut spent);
        }
        self.after_shop(b, round, rng, gold, gold0, spent);
    }

    /// Les achats d'un bot ordinaire : courbe de niveaux de son style, meilleure offre, relances.
    #[allow(clippy::too_many_arguments)]
    fn shop_heuristic(&self, b: &mut Bot, round: usize, lobby: u16, taken: &mut HashMap<String, u32>, rng: &mut SmallRng, gold: &mut i32, spent: &mut i32) {
        // Monter quand c'est prévu (ou gratuit)
        while b.tier < 6 && (round >= b.curve[(b.tier + 1) as usize] || b.up_cost == 0) && *gold >= b.up_cost {
            *gold -= b.up_cost;
            b.tier += 1;
            b.up_cost = if b.tier < 6 { UP_COST[(b.tier + 1) as usize] } else { 99 };
        }
        let style = &STYLES[b.style];
        let mut shop = self.shop(b.tier, lobby, taken, rng);
        let mut rerolls = 0;
        loop {
            let worst = b.board.iter().enumerate().min_by(|x, y| value(x.1, b.focus).total_cmp(&value(y.1, b.focus))).map(|(i, m)| (i, value(m, b.focus)));
            let best = shop.iter().enumerate().max_by(|x, y| self.offer_value(b, x.1).total_cmp(&self.offer_value(b, y.1))).map(|(i, m)| (i, self.offer_value(b, m)));
            let full = b.board.len() >= 7;
            if let Some((i, v)) = best {
                let better = !full || worst.is_some_and(|(_, w)| v > w + 3.0);
                // Board plein : une copie de plus d'un serviteur qu'on a déjà se garde en main
                let keep = full && !better && b.hand.len() < MAX_HAND && self.copies(b, &shop[i].card_id) > 0;
                if *gold >= 3 && (better || keep) {
                    if full && !keep {
                        if let Some((wi, _)) = worst {
                            let m = b.board.remove(wi);
                            give_back(taken, self.pool, &m);
                            *gold += 1;
                        }
                    }
                    *gold -= 3;
                    *spent += 3;
                    let m = shop.remove(i);
                    *taken.entry(m.card_id.to_string()).or_insert(0) += 1;
                    let id = m.card_id.to_string();
                    if keep {
                        b.hand.push(m);
                    } else {
                        b.board.push(m);
                        self.on_play(b, &id, round, gold, rng);
                    }
                    self.check_triple(b, &id, round, lobby, taken, rng, gold);
                    continue;
                }
            }
            // Relancer si la boutique est faible et qu'il reste de quoi acheter derrière
            let want = 6.0 + 4.0 * b.tier as f64;
            let weak = best.is_none_or(|(_, v)| v < want || (full && worst.is_some_and(|(_, w)| v <= w + 3.0)));
            if weak && *gold >= 4 && rerolls < (2.0 + 6.0 * style.reroll) as i32 && rng.gen::<f64>() < 0.4 + 0.6 * style.reroll {
                *gold -= 1;
                *spent += 1;
                rerolls += 1;
                shop = self.shop(b.tier, lobby, taken, rng);
                continue;
            }
            break;
        }
        self.play_hand(b, round, gold, rng);
        // L'or restant sert à monter de niveau
        if b.tier < 6 && *gold >= b.up_cost && round + 1 >= b.curve[(b.tier + 1) as usize] {
            b.tier += 1;
            b.up_cost = if b.tier < 6 { UP_COST[(b.tier + 1) as usize] } else { 99 };
        }
    }

    /// Les achats du joueur guidé : il suit le meilleur plan du conseiller, puis relance s'il lui reste de l'or.
    #[allow(clippy::too_many_arguments)]
    fn shop_advised(&self, b: &mut Bot, round: usize, lobby: u16, taken: &mut HashMap<String, u32>, rng: &mut SmallRng, gold: &mut i32, spent: &mut i32) {
        let opponents: Vec<Opponent> = self.boards.borrow().iter().filter(|(p, _)| *p != b.pid).map(|(p, s)| Opponent { name: format!("bot {p}"), weight: 1.0, side: s.clone() }).collect();
        let mut shop = self.shop(b.tier, lobby, taken, rng);
        for _ in 0..4 {
            let inp = RecruitInput {
                turn: round as i64,
                gold: *gold as i64,
                tier: b.tier,
                upgrade_cost: if b.tier < 6 { b.up_cost.max(1) as i64 } else { 0 },
                reroll_cost: 1,
                hp: b.hp as i64,
                board: b.board.iter().map(MinionView::from_sim).collect(),
                hand: b.hand.iter().map(MinionView::from_sim).collect(),
                offers: shop.iter().map(MinionView::from_sim).collect(),
                gem_bonus: (0, 0),
                hero_power: String::new(),
                hp_sdn: [0; 4],
                opponents: opponents.clone(),
                lobby,
                taken: taken.clone(),
                spells: Vec::new(),
                deity: None,
                synergy: self.synergy,
                archetype: self.archetype,
            };
            let rec = advisor::advise(&inp, self.pool, self.fx);
            for st in &rec.best.steps {
                match st.kind {
                    "sell" => {
                        if let Some(i) = b.board.iter().position(|m| *m.card_id == *st.card_id) {
                            let m = b.board.remove(i);
                            give_back(taken, self.pool, &m);
                            *gold += 1;
                        }
                    }
                    "upgrade" if b.tier < 6 && *gold >= b.up_cost => {
                        *gold -= b.up_cost;
                        *spent += b.up_cost;
                        b.tier += 1;
                        b.up_cost = if b.tier < 6 { UP_COST[(b.tier + 1) as usize] } else { 99 };
                    }
                    "buy" if *gold >= 3 && b.board.len() < 7 => {
                        if let Some(i) = shop.iter().position(|m| *m.card_id == *st.card_id) {
                            *gold -= 3;
                            *spent += 3;
                            let m = shop.remove(i);
                            *taken.entry(m.card_id.to_string()).or_insert(0) += 1;
                            let id = m.card_id.to_string();
                            b.board.push(m);
                            self.on_play(b, &id, round, gold, rng);
                            self.check_triple(b, &id, round, lobby, taken, rng, gold);
                        }
                    }
                    "play" if b.board.len() < 7 => {
                        if let Some(i) = b.hand.iter().position(|m| *m.card_id == *st.card_id) {
                            let m = b.hand.remove(i);
                            let id = m.card_id.to_string();
                            b.board.push(m);
                            self.on_play(b, &id, round, gold, rng);
                        }
                    }
                    _ => {}
                }
            }
            // De l'or qui dort : une relance, puis un nouveau conseil sur la nouvelle boutique
            if *gold < 4 {
                break;
            }
            *gold -= 1;
            *spent += 1;
            shop = self.shop(b.tier, lobby, taken, rng);
        }
    }

    /// Ce que tout joueur fait après ses achats : type principal, sort, pouvoir héroïque, fin de tour.
    fn after_shop(&self, b: &mut Bot, round: usize, rng: &mut SmallRng, mut gold: i32, gold0: i32, mut spent: i32) {
        // Type principal : le plus présent à partir du tour 4
        if round >= 4 {
            let mut counts = [0usize; 11];
            for m in &b.board {
                for (i, c) in counts.iter_mut().enumerate() {
                    if m.races & (1 << i) != 0 {
                        *c += 1;
                    }
                }
            }
            if let Some((i, n)) = counts.iter().enumerate().max_by_key(|(_, n)| **n) {
                if *n >= 2 {
                    b.focus = 1 << i;
                }
            }
        }
        // Un sort de la taverne (un par boutique) s'il reste de quoi le payer
        let offer = self.spells.iter().filter(|(_, t)| *t <= b.tier).collect::<Vec<_>>();
        if let Some((id, tier)) = offer.choose(rng).map(|(i, t)| (i.clone(), *t)) {
            if gold >= tier && !b.board.is_empty() && rng.gen::<f64>() < 0.6 {
                gold -= tier;
                spent += tier;
                self.on_play(b, &id, round, &mut gold, rng);
            }
        }
        // Pouvoir héroïque activable : une pièce s'il en reste
        if let Some((id, "POWER")) = b.power.clone().as_ref().map(|(i, k)| (i.clone(), *k)) {
            if gold >= 1 {
                gold -= 1;
                spent += 1;
                self.on_play(b, &id, round, &mut gold, rng);
            }
        }
        let tempo = (spent as f64 / gold0 as f64).clamp(0.25, 1.0);
        self.end_of_turn(b, round, rng);
        self.scale(b, round, tempo, rng);
    }

    fn offer_value(&self, b: &Bot, m: &Minion) -> f64 {
        let mut v = value(m, b.focus);
        // Une paire déjà sur le board rapproche d'un triple
        let base = self.pool.base_id(&m.card_id);
        let same = b.board.iter().filter(|x| !x.golden && self.pool.base_id(&x.card_id) == base).count();
        v += 5.0 * same as f64;
        v
    }

    fn shop(&self, tier: i32, lobby: u16, taken: &HashMap<String, u32>, rng: &mut SmallRng) -> Vec<Minion> {
        let odds = Odds::new(self.pool, lobby, taken);
        let n = SHOP_SIZE[tier as usize];
        let mut out: Vec<Minion> = odds.sample_shop(tier, rng).into_iter().take(n).map(|c| self.fx.make(&c.id)).collect();
        for m in out.iter_mut() {
            m.tier = m.tier.max(1);
            self.shop_boost(m, self.round.get());
        }
        out
    }

    /// Taverne distordue (tours 6 et 9, saison 15) : 2 Chronum, deux offres à 2 et deux à 1 (plus
    /// un sort, ignoré ici). Le bot prend la grosse carte ou les deux petites, selon leur valeur.
    fn alt_tavern(&self, b: &mut Bot, round: usize, rng: &mut SmallRng) {
        let list = match round {
            6 => &self.timewarped[0],
            9 => &self.timewarped[1],
            _ => return,
        };
        if list.len() < 4 || b.hand.len() >= MAX_HAND {
            return;
        }
        let offers: Vec<Minion> = list.choose_multiple(rng, 4).map(|id| self.fx.make(id)).collect();
        let v = |m: &Minion| value(m, b.focus);
        let big = if v(&offers[0]) >= v(&offers[1]) { 0 } else { 1 };
        let room = 7 + MAX_HAND - b.board.len() - b.hand.len();
        let picks: Vec<usize> = if room >= 2 && v(&offers[2]) + v(&offers[3]) > v(&offers[big]) { vec![2, 3] } else { vec![big] };
        for i in picks {
            let mut m = offers[i].clone();
            m.tier = m.tier.max(1);
            b.hand.push(m);
        }
    }

    /// Copies non dorées d'une carte, sur le board et en main.
    fn copies(&self, b: &Bot, card_id: &str) -> usize {
        let base = self.pool.base_id(card_id);
        b.board.iter().chain(&b.hand).filter(|m| !m.golden && self.pool.base_id(&m.card_id) == base).count()
    }

    /// Joue ce qu'il y a en main tant qu'il y a de la place (les meilleures cartes d'abord).
    fn play_hand(&self, b: &mut Bot, round: usize, gold: &mut i32, rng: &mut SmallRng) {
        while b.board.len() < 7 && !b.hand.is_empty() {
            let i = (0..b.hand.len()).max_by(|x, y| value(&b.hand[*x], b.focus).total_cmp(&value(&b.hand[*y], b.focus))).unwrap_or(0);
            let m = b.hand.remove(i);
            let id = m.card_id.to_string();
            b.board.push(m);
            self.on_play(b, &id, round, gold, rng);
        }
    }

    /// Triple : trois copies (board et main confondus) donnent la version dorée et une découverte
    /// du niveau au-dessus. Ce qui ne tient pas sur le board reste en main.
    #[allow(clippy::too_many_arguments)]
    fn check_triple(&self, b: &mut Bot, card_id: &str, round: usize, lobby: u16, taken: &mut HashMap<String, u32>, rng: &mut SmallRng, gold: &mut i32) {
        let base = self.pool.base_id(card_id).to_string();
        if self.copies(b, &base) < 3 {
            return;
        }
        let proto = self.fx.make(&base);
        let (mut da, mut dh) = (0, 0);
        let mut removed = 0;
        for zone in [&mut b.hand, &mut b.board] {
            let mut i = zone.len();
            while i > 0 && removed < 3 {
                i -= 1;
                if !zone[i].golden && self.pool.base_id(&zone[i].card_id) == base {
                    let m = zone.remove(i);
                    da += m.atk - proto.atk;
                    dh += m.hp - proto.hp;
                    removed += 1;
                }
            }
        }
        let gid = self.pool.golden_of(&base).map_or(base.clone(), str::to_string);
        let mut g = self.fx.make(&gid);
        if !g.golden {
            g.golden = true;
            g.atk = proto.atk * 2;
            g.hp = proto.hp * 2;
        }
        g.tier = g.tier.max(proto.tier).max(1);
        g.atk += da.max(0);
        g.hp += dh.max(0);
        b.hand.push(g);
        b.triples += 1;
        // Récompense : découverte au niveau au-dessus
        if b.hand.len() < MAX_HAND {
            let t = (b.tier + 1).min(6);
            let offers = self.shop(t, lobby, taken, rng);
            if let Some(m) = offers.into_iter().filter(|m| m.tier == t).max_by(|x, y| value(x, b.focus).total_cmp(&value(y, b.focus))) {
                *taken.entry(m.card_id.to_string()).or_insert(0) += 1;
                b.hand.push(m);
            }
        }
        self.play_hand(b, round, gold, rng);
    }

    /// Ce qui fait grandir un board hors combat, réparti sur les serviteurs : une moitié sur un
    /// « porteur » (le plus gros), l'autre sur tout le board, les serviteurs du type joué d'abord.
    fn scale(&self, b: &mut Bot, round: usize, tempo: f64, rng: &mut SmallRng) {
        if b.board.is_empty() {
            return;
        }
        // L'or mis dans le board ce tour (tempo) et l'avance de niveau (de meilleures cartes)
        let ahead = b.tier as f64 - TIER_REF[round.min(15)];
        let budget = self.cfg.scaling.get(round).copied().unwrap_or(0.0)
            * b.talent
            * tempo.powf(0.8)
            * self.cfg.tier_yield.powf(ahead)
            * (0.75 + 0.5 * rng.gen::<f64>())
            * b.board.len() as f64
            / 7.0;
        self.from_budget.set(self.from_budget.get() + budget);
        let carry = b.board.iter().enumerate().max_by_key(|(_, m)| m.atk + m.hp).map_or(0, |(i, _)| i);
        let focus = b.focus;
        let weights: Vec<f64> = b.board.iter().map(|m| if focus != 0 && m.races & (focus | ALL) != 0 { 1.5 } else { 1.0 }).collect();
        let wsum: f64 = weights.iter().sum();
        for (i, m) in b.board.iter_mut().enumerate() {
            let mut s = 0.5 * budget * weights[i] / wsum;
            if i == carry {
                s += 0.5 * budget;
            }
            m.atk += (s * 0.45).round() as i32;
            m.hp += (s * 0.55).round() as i32;
        }
    }
}

impl Arena<'_> {
    /// Une partie de plus pour la place prévue : chaque joueur, à chaque tour, avec la force de
    /// son board et ses PV, et la place où il a fini.
    /// Renvoie les stats moyennes par serviteur des boards de la partie, par tour (pour le recalage).
    pub fn feed(&self, f: &mut forecast::Forecast, game: u64) -> Vec<(usize, f64)> {
        let g = crate::bg::projection::growth();
        let log = self.play(game);
        for r in log.records.iter().filter(|r| r.size > 0) {
            f.add(r.round as i64, forecast::strength_with(&g, r.round as i64, r.avg), r.hp, r.placement);
        }
        f.games += 1;
        log.records.iter().filter(|r| r.size > 0).map(|r| (r.round, r.avg)).collect()
    }

    /// Recale le budget de stats sur les vrais boards observés (médiane par tour) : petit pas,
    /// seulement pour les tours avec assez de vrais boards. Renvoie l'écart moyen corrigé.
    pub fn recalibrate(cfg: &mut Config, lab: &[(usize, f64)], real: &crate::bg::projection::Growth, min_real: usize) -> Option<f64> {
        let mut gaps = Vec::new();
        for (round, ratio) in Self::gaps(lab, real, min_real, cfg.scaling.len()) {
            gaps.push(ratio.ln().abs());
            // Le budget de ce tour bouge d'un petit pas vers ce qui manque (ou ce qui déborde)
            // (un budget tombé à zéro repart d'un petit montant s'il manque des stats)
            let step = ratio.powf(0.3).clamp(0.85, 1.2);
            if cfg.effects.len() < cfg.scaling.len() {
                cfg.effects.resize(cfg.scaling.len(), 1.0);
            }
            let e = cfg.effects[round];
            if ratio < 1.0 && cfg.scaling[round] < 0.5 {
                // Plus de budget à retirer : on modère les effets des cartes de ce tour
                cfg.effects[round] = (e * step).max(0.3);
            } else if ratio > 1.0 && e < 1.0 {
                cfg.effects[round] = (e * step).min(1.0);
            } else {
                let cur = if ratio > 1.0 { cfg.scaling[round].max(0.5) } else { cfg.scaling[round] };
                cfg.scaling[round] = (cur * step).max(0.0);
            }
        }
        (!gaps.is_empty()).then(|| (gaps.iter().sum::<f64>() / gaps.len() as f64).exp())
    }

    /// Un essai des spécialistes sur une même partie : place du joueur 0 en bot ordinaire, guidé
    /// par le conseiller, puis guidé avec une prime de synergie.
    pub fn trial(&mut self, seed: u64, synergy: f64) -> [usize; 3] {
        let saved = (self.duo, self.guided, self.synergy);
        self.duo = false;
        let place = |a: &Self| a.play(seed).records.iter().find(|r| r.pid == 0).map_or(8, |r| r.placement);
        self.guided = None;
        let bot = place(self);
        self.guided = Some(0);
        self.synergy = 0.0;
        let advisor = place(self);
        self.synergy = synergy;
        let with = place(self);
        (self.duo, self.guided, self.synergy) = saved;
        [bot, advisor, with]
    }

    /// Stats médianes par serviteur : vrais boards / labo, pour chaque tour assez fourni des deux côtés.
    pub fn gaps(lab: &[(usize, f64)], real: &crate::bg::projection::Growth, min_real: usize, rounds: usize) -> Vec<(usize, f64)> {
        let mut out = Vec::new();
        for (round, real_avg) in real.avg.iter().enumerate().skip(1) {
            if real_avg.len() < min_real || round >= rounds {
                continue;
            }
            let mut l: Vec<f64> = lab.iter().filter(|(r, _)| *r == round).map(|(_, a)| *a).collect();
            if l.len() < 30 {
                continue;
            }
            let mut r: Vec<f64> = real_avg.iter().map(|x| *x as f64).collect();
            l.sort_by(f64::total_cmp);
            r.sort_by(f64::total_cmp);
            out.push((round, (r[r.len() / 2] / l[l.len() / 2].max(0.5)).clamp(0.5, 2.0)));
        }
        out
    }

    /// Le labo tel qu'il est calé dans le dépôt (tools/lab/config.json).
    pub fn default_config() -> Config {
        serde_json::from_str(include_str!("../../../../tools/lab/config.json")).unwrap_or_default()
    }
}

fn give_back(taken: &mut HashMap<String, u32>, pool: &Pool, m: &Minion) {
    let base = pool.base_id(&m.card_id).to_string();
    let n = if m.golden { 3 } else { 1 };
    if let Some(t) = taken.get_mut(&base) {
        *t = t.saturating_sub(n);
    }
}

/// Tirage gaussien (Box-Muller)
pub fn gauss(rng: &mut impl Rng) -> f64 {
    let u: f64 = rng.gen::<f64>().max(1e-12);
    let v: f64 = rng.gen();
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

/// Un effet mesuré vers le tour T moyen grandit avec la partie (les cartes qui « scalent »).
fn turn_scale(round: usize, s: &Stat) -> f64 {
    let t = s.turns as f64 / s.n.max(1) as f64;
    (round as f64 / t.max(1.0)).clamp(0.4, 2.5)
}
