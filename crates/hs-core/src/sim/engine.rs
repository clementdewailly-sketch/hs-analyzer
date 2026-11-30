//! Moteur de combat Battlegrounds (Monte Carlo).
//!
//! Règles génériques : premier attaquant = le plus gros board (tirage si égalité),
//! attaques de gauche à droite, Provocation / Camouflage, Bouclier divin, Toxicité,
//! Venimeux, Furie des vents (méga : 4 attaques), Réincarnation, Écrasement,
//! dégâts = niveau de taverne + niveaux des survivants (plafonnés).
//! Les effets propres aux cartes passent par le registre (`effects.rs`).

use rand::rngs::SmallRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use super::effects::Effects;

pub const MAX_BOARD: usize = 7;
const MAX_ATTACKS: u32 = 400;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Minion {
    pub card_id: String,
    pub atk: i32,
    pub hp: i32,
    pub tier: i32,
    pub golden: bool,
    pub taunt: bool,
    pub divine_shield: bool,
    pub poisonous: bool,
    pub venomous: bool,
    pub reborn: bool,
    pub windfury: u8,
    pub stealth: bool,
    pub cleave: bool,
    pub races: Vec<String>,
    // état de combat
    #[serde(skip)]
    pub uid: u32,
    #[serde(skip)]
    pub attacked: bool,
    #[serde(skip)]
    pub dead: bool,
    #[serde(skip)]
    pub killed_by: Option<u32>,
}

impl Minion {
    pub fn new(card_id: &str, atk: i32, hp: i32) -> Self {
        Minion { card_id: card_id.into(), atk, hp, tier: 1, windfury: 1, ..Default::default() }
    }
    pub fn is_race(&self, race: &str) -> bool {
        self.races.iter().any(|r| r == race || r == "ALL")
    }
}

#[derive(Clone, Debug)]
pub struct Side {
    pub board: Vec<Minion>,
    /// Niveau de taverne du héros
    pub tier: i32,
    /// PV + armure restants
    pub hero_hp: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Winner {
    Me,
    Opp,
    Tie,
}

pub struct Combat<'a> {
    pub boards: [Vec<Minion>; 2],
    pub rng: &'a mut SmallRng,
    pub fx: &'a Effects,
    tiers: [i32; 2],
    damage_cap: i32,
    next_uid: u32,
}

impl<'a> Combat<'a> {
    pub fn new(me: &Side, opp: &Side, fx: &'a Effects, rng: &'a mut SmallRng, damage_cap: i32) -> Self {
        let mut c = Combat {
            boards: [Vec::with_capacity(MAX_BOARD), Vec::with_capacity(MAX_BOARD)],
            rng,
            fx,
            tiers: [me.tier, opp.tier],
            damage_cap,
            next_uid: 0,
        };
        for (s, side) in [me, opp].into_iter().enumerate() {
            for m in &side.board {
                let m = c.fresh(m.clone());
                c.boards[s].push(m);
            }
        }
        c
    }

    fn fresh(&mut self, mut m: Minion) -> Minion {
        self.next_uid += 1;
        m.uid = self.next_uid;
        m.attacked = false;
        m.dead = false;
        m.killed_by = None;
        m
    }

    /// Invoque un serviteur à une position (rien si le board est plein).
    pub fn summon(&mut self, side: usize, m: Minion, pos: usize) -> bool {
        if self.boards[side].len() >= MAX_BOARD {
            return false;
        }
        let m = self.fresh(m);
        let pos = pos.min(self.boards[side].len());
        self.boards[side].insert(pos, m);
        true
    }

    /// Indices des serviteurs vivants d'un camp.
    pub fn alive(&self, side: usize) -> Vec<usize> {
        (0..self.boards[side].len()).filter(|&i| !self.boards[side][i].dead && self.boards[side][i].hp > 0).collect()
    }

    pub fn deal_damage(&mut self, src: Option<(usize, usize)>, side: usize, idx: usize, amount: i32) {
        if amount <= 0 {
            return;
        }
        let (poison, venom, src_uid) = match src {
            Some((s, i)) => {
                let m = &self.boards[s][i];
                (m.poisonous, m.venomous, Some(m.uid))
            }
            None => (false, false, None),
        };
        let t = &mut self.boards[side][idx];
        if t.dead {
            return;
        }
        if t.divine_shield {
            t.divine_shield = false;
            return;
        }
        t.hp -= amount;
        if poison || venom {
            t.hp = t.hp.min(0);
        }
        if t.hp <= 0 && t.killed_by.is_none() {
            t.killed_by = src_uid;
        }
        if venom {
            if let Some((s, i)) = src {
                self.boards[s][i].venomous = false;
            }
        }
    }

    pub fn run(mut self) -> (Winner, i32) {
        let (n0, n1) = (self.boards[0].len(), self.boards[1].len());
        let mut turn = if n0 > n1 {
            0
        } else if n1 > n0 {
            1
        } else {
            self.rng.gen_range(0..2)
        };
        let fx = self.fx;
        fx.start_of_combat(&mut self, turn);
        self.resolve_deaths();

        let mut attacks = 0;
        while !self.boards[0].is_empty() && !self.boards[1].is_empty() && attacks < MAX_ATTACKS {
            let Some(a) = self.next_attacker(turn) else {
                if self.next_attacker(1 - turn).is_none() {
                    break; // personne ne peut attaquer
                }
                turn = 1 - turn;
                continue;
            };
            let uid = self.boards[turn][a].uid;
            let swings = self.boards[turn][a].windfury.max(1);
            for _ in 0..swings {
                let Some(ai) = self.boards[turn].iter().position(|m| m.uid == uid) else { break };
                if self.boards[1 - turn].is_empty() {
                    break;
                }
                self.attack(turn, ai);
                attacks += 1;
                self.resolve_deaths();
            }
            if let Some(ai) = self.boards[turn].iter().position(|m| m.uid == uid) {
                self.boards[turn][ai].attacked = true;
            }
            turn = 1 - turn;
        }
        self.result()
    }

    fn next_attacker(&mut self, side: usize) -> Option<usize> {
        let b = &mut self.boards[side];
        let first = b.iter().position(|m| m.atk > 0)?;
        if let Some(i) = b.iter().position(|m| m.atk > 0 && !m.attacked) {
            return Some(i);
        }
        for m in b.iter_mut() {
            m.attacked = false; // nouveau cycle
        }
        Some(first)
    }

    fn pick_target(&mut self, side: usize) -> Option<usize> {
        let b = &self.boards[side];
        let visible: Vec<usize> = (0..b.len()).filter(|&i| !b[i].stealth).collect();
        let pool: Vec<usize> = if visible.is_empty() { (0..b.len()).collect() } else { visible };
        let taunts: Vec<usize> = pool.iter().copied().filter(|&i| b[i].taunt).collect();
        let pool = if taunts.is_empty() { pool } else { taunts };
        pool.choose(self.rng).copied()
    }

    fn attack(&mut self, side: usize, a: usize) {
        let enemy = 1 - side;
        let Some(t) = self.pick_target(enemy) else { return };
        self.boards[side][a].stealth = false;
        let fx = self.fx;
        fx.on_attack(self, side, a, t);
        let atk = self.boards[side][a].atk;
        let def_atk = self.boards[enemy][t].atk;
        let targets: Vec<usize> = if self.boards[side][a].cleave {
            let lo = t.saturating_sub(1);
            let hi = (t + 1).min(self.boards[enemy].len() - 1);
            (lo..=hi).collect()
        } else {
            vec![t]
        };
        for v in targets {
            self.deal_damage(Some((side, a)), enemy, v, atk);
        }
        self.deal_damage(Some((enemy, t)), side, a, def_atk);
    }

    /// Retire les morts puis déclenche râles d'agonie et réincarnations (gauche→droite).
    pub fn resolve_deaths(&mut self) {
        for _ in 0..50 {
            let mut dying: Vec<(usize, usize, Minion)> = Vec::new();
            for side in 0..2 {
                let mut removed = 0;
                let mut keep = Vec::with_capacity(self.boards[side].len());
                for (pos, m) in std::mem::take(&mut self.boards[side]).into_iter().enumerate() {
                    if m.hp <= 0 || m.dead {
                        let mut m = m;
                        m.dead = true;
                        dying.push((side, pos - removed, m));
                        removed += 1;
                    } else {
                        keep.push(m);
                    }
                }
                self.boards[side] = keep;
            }
            if dying.is_empty() {
                return;
            }
            let fx = self.fx;
            for (side, pos, m) in &dying {
                fx.on_death(self, *side, m, *pos);
            }
            for (side, pos, m) in dying {
                if m.reborn {
                    let mut c = m.clone();
                    if let Some((atk, _)) = fx.base_stats(&m.card_id) {
                        c.atk = atk;
                    }
                    c.hp = 1;
                    c.reborn = false;
                    self.summon(side, c, pos);
                }
            }
        }
    }

    /// Le serviteur `uid` est-il encore en vie ? Renvoie sa position.
    pub fn find(&self, uid: u32) -> Option<(usize, usize)> {
        for s in 0..2 {
            if let Some(i) = self.boards[s].iter().position(|m| m.uid == uid) {
                return Some((s, i));
            }
        }
        None
    }

    fn result(&self) -> (Winner, i32) {
        let (a0, a1) = (&self.boards[0], &self.boards[1]);
        let (w, surv, tier) = match (a0.is_empty(), a1.is_empty()) {
            (false, true) => (Winner::Me, a0, self.tiers[0]),
            (true, false) => (Winner::Opp, a1, self.tiers[1]),
            _ => return (Winner::Tie, 0),
        };
        let mut dmg = tier + surv.iter().map(|m| m.tier).sum::<i32>();
        if self.damage_cap > 0 {
            dmg = dmg.min(self.damage_cap);
        }
        (w, dmg)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SimSummary {
    pub runs: u32,
    pub win: f64,
    pub tie: f64,
    pub loss: f64,
    /// Dégâts moyens infligés quand on gagne
    pub avg_damage_dealt: f64,
    /// Dégâts moyens subis quand on perd
    pub avg_damage_taken: f64,
    pub lethal_for_me: f64,
    pub lethal_for_opp: f64,
    /// dégâts subis -> probabilité
    pub damage_taken_dist: Vec<(i32, f64)>,
    pub micros: u64,
}

pub fn simulate(me: &Side, opp: &Side, fx: &Effects, runs: u32, damage_cap: i32, seed: Option<u64>) -> SimSummary {
    let t0 = std::time::Instant::now();
    let mut rng = match seed {
        Some(s) => SmallRng::seed_from_u64(s),
        None => SmallRng::from_entropy(),
    };
    let (mut w, mut t, mut l) = (0u32, 0u32, 0u32);
    let (mut dealt, mut taken) = (0i64, 0i64);
    let (mut lethal_me, mut lethal_opp) = (0u32, 0u32);
    let mut dist = std::collections::BTreeMap::<i32, u32>::new();
    for _ in 0..runs {
        let (winner, dmg) = Combat::new(me, opp, fx, &mut rng, damage_cap).run();
        match winner {
            Winner::Me => {
                w += 1;
                dealt += dmg as i64;
                if dmg >= opp.hero_hp {
                    lethal_opp += 1;
                }
            }
            Winner::Opp => {
                l += 1;
                taken += dmg as i64;
                *dist.entry(dmg).or_default() += 1;
                if dmg >= me.hero_hp {
                    lethal_me += 1;
                }
            }
            Winner::Tie => t += 1,
        }
    }
    let n = runs.max(1) as f64;
    SimSummary {
        runs,
        win: w as f64 / n,
        tie: t as f64 / n,
        loss: l as f64 / n,
        avg_damage_dealt: if w > 0 { dealt as f64 / w as f64 } else { 0.0 },
        avg_damage_taken: if l > 0 { taken as f64 / l as f64 } else { 0.0 },
        lethal_for_me: lethal_me as f64 / n,
        lethal_for_opp: lethal_opp as f64 / n,
        damage_taken_dist: dist.into_iter().map(|(k, v)| (k, v as f64 / n)).collect(),
        micros: t0.elapsed().as_micros() as u64,
    }
}
