//! Registre des effets propres aux cartes.
//!
//! Ajouter une carte = écrire une fonction et l'enregistrer dans `Effects::new()`.
//! Les versions dorées (ID différents : TB_BaconUps_xxx, BGxx_xxx_G) sont ramenées
//! à l'ID de base via `golden_to_base` (rempli depuis la base de cartes) ou le suffixe « _G ».

use std::collections::{HashMap, HashSet};

use rand::seq::SliceRandom;

use super::engine::{Combat, Minion};

/// (combat, camp, serviteur mort, position où il était)
pub type Deathrattle = fn(&mut Combat, usize, &Minion, usize);
/// (combat, camp, index du serviteur)
pub type StartOfCombat = fn(&mut Combat, usize, usize);
/// (combat, camp, index attaquant, index cible)
pub type OnAttack = fn(&mut Combat, usize, usize, usize);

#[derive(Default)]
pub struct Effects {
    deathrattles: HashMap<&'static str, Deathrattle>,
    start_of_combat: HashMap<&'static str, StartOfCombat>,
    on_attack: HashMap<&'static str, OnAttack>,
    cleave: HashSet<&'static str>,
    pub golden_to_base: HashMap<String, String>,
    /// Statistiques imprimées (pour la réincarnation, qui revient sans ses buffs)
    pub base_stats: HashMap<String, (i32, i32)>,
}

impl Effects {
    pub fn new() -> Self {
        let mut fx = Effects::default();
        fx.deathrattle("BG28_300", harmless_lich);
        fx.deathrattle("BG30_125", corpse_guard);
        fx.deathrattle("BG29_611", cable_shooter);
        fx.deathrattle("BG25_010", armless_forsaken);
        fx.deathrattle("BG21_029", disgusting_imp);
        fx.deathrattle("BG25_022", scarlet_skull);
        fx.deathrattle("BG28_309", mummification);
        fx.deathrattle("BGS_040", nadina);
        fx.deathrattle("BG23_318", leeroy);
        fx
    }

    pub fn deathrattle(&mut self, id: &'static str, f: Deathrattle) {
        self.deathrattles.insert(id, f);
    }
    pub fn start_of_combat_effect(&mut self, id: &'static str, f: StartOfCombat) {
        self.start_of_combat.insert(id, f);
    }
    pub fn on_attack_effect(&mut self, id: &'static str, f: OnAttack) {
        self.on_attack.insert(id, f);
    }
    pub fn cleave_card(&mut self, id: &'static str) {
        self.cleave.insert(id);
    }

    pub fn base_id<'b>(&'b self, id: &'b str) -> &'b str {
        if let Some(b) = self.golden_to_base.get(id) {
            return b;
        }
        id.strip_suffix("_G").unwrap_or(id)
    }

    pub fn has_cleave(&self, id: &str) -> bool {
        self.cleave.contains(self.base_id(id))
    }

    pub fn is_modeled(&self, id: &str) -> bool {
        let b = self.base_id(id);
        self.deathrattles.contains_key(b) || self.start_of_combat.contains_key(b) || self.on_attack.contains_key(b)
    }

    pub fn base_stats(&self, id: &str) -> Option<(i32, i32)> {
        self.base_stats.get(id).copied()
    }

    // --- crochets appelés par le moteur ------------------------------------------
    pub fn start_of_combat(&self, c: &mut Combat, first: usize) {
        for side in [first, 1 - first] {
            let uids: Vec<(u32, String)> = c.boards[side].iter().map(|m| (m.uid, m.card_id.clone())).collect();
            for (uid, cid) in uids {
                if let Some(f) = self.start_of_combat.get(self.base_id(&cid)) {
                    if let Some((s, i)) = c.find(uid) {
                        f(c, s, i);
                    }
                }
            }
        }
    }

    pub fn on_attack(&self, c: &mut Combat, side: usize, a: usize, t: usize) {
        let cid = c.boards[side][a].card_id.clone();
        if let Some(f) = self.on_attack.get(self.base_id(&cid)) {
            f(c, side, a, t);
        }
    }

    pub fn on_death(&self, c: &mut Combat, side: usize, m: &Minion, pos: usize) {
        if let Some(f) = self.deathrattles.get(self.base_id(&m.card_id)) {
            f(c, side, m, pos);
        }
    }
}

// =============================================================================
// Effets implémentés (textes vérifiés sur les données de cartes actuelles)
// =============================================================================

fn token(id: &str, atk: i32, hp: i32, golden: bool, races: &[&str]) -> Minion {
    let k = if golden { 2 } else { 1 };
    let mut m = Minion::new(id, atk * k, hp * k);
    m.golden = golden;
    m.races = races.iter().map(|r| r.to_string()).collect();
    m
}

fn summon_n(c: &mut Combat, side: usize, pos: usize, t: Minion, n: usize) {
    for i in 0..n {
        c.summon(side, t.clone(), pos + i);
    }
}

/// Liche inoffensive : invoque deux squelettes 1/1.
fn harmless_lich(c: &mut Combat, s: usize, m: &Minion, pos: usize) {
    summon_n(c, s, pos, token("BG28_300t", 1, 1, m.golden, &["UNDEAD"]), 2);
}

/// Garde-cadavres : invoque trois squelettes 1/1.
fn corpse_guard(c: &mut Combat, s: usize, m: &Minion, pos: usize) {
    summon_n(c, s, pos, token("BG28_300t", 1, 1, m.golden, &["UNDEAD"]), 3);
}

/// Tireur de câble : invoque un microbot 1/1.
fn cable_shooter(c: &mut Combat, s: usize, m: &Minion, pos: usize) {
    summon_n(c, s, pos, token("BG29_611t", 1, 1, m.golden, &["MECHANICAL"]), 1);
}

/// Réprouvée sans bras : invoque une main 2/1 avec Réincarnation.
fn armless_forsaken(c: &mut Combat, s: usize, m: &Minion, pos: usize) {
    let mut t = token("BG25_010t", 2, 1, m.golden, &["UNDEAD"]);
    t.reborn = true;
    summon_n(c, s, pos, t, 1);
}

/// Diablotin dégoûtant : invoque deux diablotins 1/1.
fn disgusting_imp(c: &mut Combat, s: usize, m: &Minion, pos: usize) {
    summon_n(c, s, pos, token("BG21_029t", 1, 1, m.golden, &["DEMON"]), 2);
}

/// Crâne écarlate : donne +1/+2 à un Mort-vivant allié.
fn scarlet_skull(c: &mut Combat, s: usize, m: &Minion, _pos: usize) {
    let undead: Vec<usize> = c.alive(s).into_iter().filter(|&i| c.boards[s][i].is_race("UNDEAD")).collect();
    if let Some(&i) = undead.choose(c.rng) {
        let k = if m.golden { 2 } else { 1 };
        c.boards[s][i].atk += k;
        c.boards[s][i].hp += 2 * k;
    }
}

/// Momification : confère Réincarnation à un autre Mort-vivant allié.
fn mummification(c: &mut Combat, s: usize, m: &Minion, _pos: usize) {
    for _ in 0..(if m.golden { 2 } else { 1 }) {
        let cands: Vec<usize> =
            c.alive(s).into_iter().filter(|&i| c.boards[s][i].is_race("UNDEAD") && !c.boards[s][i].reborn).collect();
        if let Some(&i) = cands.choose(c.rng) {
            c.boards[s][i].reborn = true;
        }
    }
}

/// Nadina la Rouge : confère Bouclier divin à 3 Dragons alliés.
fn nadina(c: &mut Combat, s: usize, m: &Minion, _pos: usize) {
    let mut cands: Vec<usize> =
        c.alive(s).into_iter().filter(|&i| c.boards[s][i].is_race("DRAGON") && !c.boards[s][i].divine_shield).collect();
    cands.shuffle(c.rng);
    for i in cands.into_iter().take(if m.golden { 6 } else { 3 }) {
        c.boards[s][i].divine_shield = true;
    }
}

/// Leeroy le Téméraire : détruit le serviteur qui l'a tué.
fn leeroy(c: &mut Combat, _s: usize, m: &Minion, _pos: usize) {
    if let Some((ks, ki)) = m.killed_by.and_then(|uid| c.find(uid)) {
        c.boards[ks][ki].hp = 0;
    }
}
