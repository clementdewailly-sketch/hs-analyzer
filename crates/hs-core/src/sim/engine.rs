//! Moteur de combat Battlegrounds (Monte Carlo).
//!
//! Déroulé d'un combat :
//! 1. premier attaquant = le plus gros board (tirage si égalité) ;
//! 2. effets de « Début du combat » ;
//! 3. attaques alternées, de gauche à droite (les serviteurs à 0 ATQ ne peuvent pas attaquer) :
//!    Ralliement de l'attaquant → déclencheurs « quand un allié attaque » → échange de dégâts
//!    → morts → déclencheurs « après avoir attaqué » → morts ;
//! 4. morts : compteurs de Vengeance, déclencheurs « quand un allié meurt », râles d'agonie
//!    (répétés par Titus), puis Réincarnations ;
//! 5. dégâts au héros = niveau de taverne + niveaux des survivants (plafonnés).
//!
//! Les effets propres aux cartes sont dans `effects.rs` ; ce fichier ne contient que les règles
//! génériques et les outils qu'utilisent les effets.

use std::sync::Arc;

use rand::rngs::SmallRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use super::effects::{self, Effects, Fx};

pub const MAX_BOARD: usize = 7;
const MAX_ATTACKS: u32 = 300;
const MAX_DEPTH: u32 = 30;

/// Types de serviteurs, un bit chacun (ALL = tous les types).
pub const RACES: [&str; 12] =
    ["BEAST", "DEMON", "DRAGON", "ELEMENTAL", "MECHANICAL", "MURLOC", "NAGA", "PIRATE", "QUILBOAR", "UNDEAD", "ABERRATION", "ALL"];
const ALL_BIT: u16 = 1 << 11;

pub fn race_bit(race: &str) -> u16 {
    RACES.iter().position(|r| *r == race).map_or(0, |i| 1 << i)
}

pub fn race_bits<S: AsRef<str>>(races: &[S]) -> u16 {
    races.iter().fold(0, |acc, r| acc | race_bit(r.as_ref()))
}

#[derive(Clone, Debug, Default)]
pub struct Minion {
    pub card_id: Arc<str>,
    pub atk: i32,
    pub hp: i32,
    pub tier: i32,
    pub golden: bool,
    pub taunt: bool,
    pub divine_shield: bool,
    pub poisonous: bool,
    pub venomous: bool,
    pub reborn: bool,
    /// Attaques par tour d'attaque (1, 2 = Furie des vents, 4 = Méga-furie)
    pub windfury: u8,
    pub stealth: bool,
    /// Résistant : ne subit que la moitié des dégâts (arrondie au-dessus) quand il est attaqué
    pub resilient: bool,
    pub cleave: bool,
    /// Possède un effet de Ralliement (déclenché quand il attaque)
    pub rally: bool,
    /// Types (bits de `RACES`)
    pub races: u16,
    /// Valeurs dynamiques de la carte ({0}..{3} du texte), lues dans le log
    pub sdn: [i32; 4],
    // --- état de combat ----------------------------------------------------------
    pub fx: Fx,
    /// Effet, valeurs par défaut et mots-clés déjà complétés (`Effects::prepare`)
    pub prepared: bool,
    pub uid: u32,
    pub attacked: bool,
    pub dead: bool,
    pub killed_by: Option<u32>,
    /// Progression de Vengeance (morts alliées depuis le dernier déclenchement)
    pub avenge: i32,
    /// Compteur d'utilisations propre à l'effet (ex. Kodo : 3 fois par combat)
    pub uses: i32,
    /// Serviteurs mémorisés par l'effet (ex. Récupérateur cousu : copies à réinvoquer)
    pub stash: Vec<Minion>,
    /// Possède un râle d'agonie (compte pour les effets « râles déclenchés »)
    pub has_dr: bool,
}

impl Minion {
    pub fn new(card_id: &str, atk: i32, hp: i32) -> Self {
        Minion { card_id: card_id.into(), atk, hp, tier: 1, windfury: 1, ..Default::default() }
    }
    pub fn is_race(&self, race: &str) -> bool {
        self.races & (race_bit(race) | ALL_BIT) != 0 && race_bit(race) != 0
    }
    /// Types du serviteur, sans « ALL ».
    pub fn race_list(&self) -> impl Iterator<Item = &'static str> + '_ {
        RACES.iter().enumerate().filter(move |(i, r)| self.races & (1 << i) != 0 && **r != "ALL").map(|(_, r)| *r)
    }
    pub fn alive(&self) -> bool {
        !self.dead && self.hp > 0
    }
    /// Multiplicateur doré (2 si doré, sinon 1).
    pub fn g(&self) -> i32 {
        if self.golden {
            2
        } else {
            1
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Side {
    pub board: Vec<Minion>,
    /// Niveau de taverne du héros
    pub tier: i32,
    /// PV + armure restants
    pub hero_hp: i32,
    /// Main (connue seulement pour le joueur local)
    pub hand: Vec<Minion>,
    /// Bonus des gemmes de sang au-delà du +1/+1 de base
    pub gem_bonus: (i32, i32),
    /// Pouvoir héroïque (ID de carte) et ses valeurs variables
    pub hero_power: String,
    pub hp_sdn: [i32; 4],
    /// Tour de jeu (certains pouvoirs se débloquent au tour 7)
    pub turn: i32,
    /// Duo : le coéquipier qui prend le relais quand cette bande est détruite
    pub relay: Option<Box<Side>>,
    /// Divinité de la saison (sceau « Divinité secrète ») : se réveille en combat
    pub deity: Option<Deity>,
}

/// La Divinité d'un joueur : la carte qu'elle réveille et ses stats (améliorées pendant la partie).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Deity {
    pub card_id: String,
    pub atk: i32,
    pub hp: i32,
}

impl Deity {
    pub fn name(&self) -> &'static str {
        match self.card_id.get(..9) {
            Some("BGFYM_000") => "C'Thun",
            Some("BGFYM_009") => "N'Zoth",
            Some("BGFYM_011") => "Y'Shaarj",
            _ => "ta Divinité",
        }
    }

    /// « N'Zoth 12/8 »
    pub fn label(&self) -> String {
        format!("{} {}/{}", self.name(), self.atk, self.hp)
    }
}

/// Aberrations alliées mortes avant que la Divinité se réveille : « Divinité (X) » sur sa carte
/// (N'Zoth 3, C'Thun et Y'Shaarj 4).
pub fn deity_wake(card_id: &str) -> i32 {
    if card_id.starts_with("BGFYM_009") {
        3
    } else {
        4
    }
}
const ABERRATION_BIT: u16 = 1 << 10;

/// C'Thun, N'Zoth, Y'Shaarj (et leurs versions dorées)
pub fn is_deity(card_id: &str) -> bool {
    ["BGFYM_000", "BGFYM_009", "BGFYM_011"].iter().any(|d| card_id.starts_with(d))
}

/// État propre à un camp pendant un combat.
#[derive(Clone, Debug, Default)]
pub struct SideState {
    pub tier: i32,
    pub hand: Vec<Minion>,
    /// Valeur d'une gemme de sang (attaque, vie)
    pub gem: (i32, i32),
    /// Serviteurs alliés morts pendant ce combat
    pub deaths: i32,
    /// Bonus de combat appliqués aux Bêtes / Morts-vivants (y compris celles invoquées ensuite)
    pub beast_aura: (i32, i32),
    pub undead_atk: i32,
    /// Bonus des Scarabées « pour cette partie » gagné pendant le combat
    pub beetle_bonus: (i32, i32),
    /// Pouvoir héroïque
    pub hero: effects::HeroFx,
    pub hp_sdn: [i32; 4],
    pub turn: i32,
    /// Effet « quand vous avez de la place » déjà utilisé
    pub space_done: bool,
    /// Divinité : la carte à réveiller, Aberrations mortes depuis son dernier sommeil, réveillée ?
    pub deity: Option<Deity>,
    pub aberrations: i32,
    pub deity_awake: bool,
    /// Aberrations mortes pendant ce combat, avec leurs meilleures stats (pour Y'Shaarj)
    pub dead_aberrations: Vec<Minion>,
    /// Stats de départ de chaque serviteur (uid -> attaque, vie)
    pub start: Vec<(u32, i32, i32)>,
    /// Progression de Vengeance du pouvoir héroïque
    pub hp_avenge: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Winner {
    Me,
    Opp,
    Tie,
}

pub struct Combat<'a> {
    pub boards: [Vec<Minion>; 2],
    pub sides: [SideState; 2],
    pub rng: &'a mut SmallRng,
    pub fx: &'a Effects,
    damage_cap: i32,
    next_uid: u32,
    depth: u32,
    /// Duo : coéquipier de chaque camp qui n'est pas encore entré
    relays: [Option<Side>; 2],
    /// Camp qui attaque en ce moment : les morts du camp adverse sont traitées en premier
    active: usize,
    /// Début du combat terminé : les effets « quand vous avez de la place » peuvent agir
    soc_done: bool,
    /// Pointeur d'attaque de chaque camp : dernier attaquant et serviteurs à sa gauche
    ptr: [(Option<u32>, Vec<u32>); 2],
}

impl<'a> Combat<'a> {
    pub fn new(me: &Side, opp: &Side, fx: &'a Effects, rng: &'a mut SmallRng, damage_cap: i32) -> Self {
        let mut c = Combat {
            boards: [Vec::with_capacity(MAX_BOARD), Vec::with_capacity(MAX_BOARD)],
            sides: Default::default(),
            rng,
            fx,
            damage_cap,
            next_uid: 0,
            depth: 0,
            relays: [me.relay.as_deref().cloned(), opp.relay.as_deref().cloned()],
            active: 0,
            soc_done: false,
            ptr: Default::default(),
        };
        for (s, side) in [me, opp].into_iter().enumerate() {
            c.load_side(s, side);
        }
        c
    }

    /// Installe une bande (et son héros) dans un camp.
    fn load_side(&mut self, s: usize, side: &Side) {
        let fx = self.fx;
        self.sides[s] = SideState {
            tier: side.tier,
            hand: side.hand.iter().map(|m| if m.prepared { m.clone() } else { fx.prepare(m.clone()) }).collect(),
            gem: (1 + side.gem_bonus.0, 1 + side.gem_bonus.1),
            hero: effects::hero_fx(&side.hero_power),
            hp_sdn: if side.hp_sdn == [0; 4] { fx.sdn_of(&side.hero_power) } else { side.hp_sdn },
            turn: side.turn,
            deity: side.deity.clone(),
            ..Default::default()
        };
        self.boards[s].clear();
        self.ptr[s] = Default::default();
        for m in &side.board {
            let m = if m.prepared { m.clone() } else { fx.prepare(m.clone()) };
            let m = self.fresh(m);
            self.sides[s].start.push((m.uid, m.atk, m.hp));
            self.boards[s].push(m);
        }
    }

    /// Divinité : chaque Aberration alliée morte la rapproche du réveil ; N'Zoth retourne dormir
    /// à sa mort, Y'Shaarj ramène les premières Aberrations mortes.
    fn deity_on_death(&mut self, side: usize, m: &Minion, pos: usize) {
        if is_deity(&m.card_id) {
            let n = if m.golden { 2 } else { 1 };
            if m.card_id.starts_with("BGFYM_009") {
                self.sides[side].deity_awake = false;
                self.sides[side].aberrations = 0;
            } else if m.card_id.starts_with("BGFYM_011") {
                let back: Vec<Minion> = self.sides[side].dead_aberrations.iter().take(2 * n).cloned().collect();
                for (i, b) in back.into_iter().enumerate() {
                    let mut c = self.make(&b.card_id);
                    c.atk = b.atk;
                    c.hp = b.hp;
                    c.golden = b.golden;
                    c.sdn = b.sdn;
                    self.summon(side, c, pos + i);
                }
            }
            return;
        }
        if m.races & (ABERRATION_BIT | ALL_BIT) == 0 {
            return;
        }
        let st = &mut self.sides[side];
        let (sa, sh) = st.start.iter().find(|(u, _, _)| *u == m.uid).map_or((m.atk, 1), |(_, a, h)| (*a, *h));
        let mut best = m.clone();
        best.atk = best.atk.max(sa);
        best.hp = sh.max(1);
        st.dead_aberrations.push(best);
        st.aberrations += 1;
        if st.deity_awake || st.deity.as_ref().is_none_or(|d| st.aberrations < deity_wake(&d.card_id)) {
            return;
        }
        let Some(d) = st.deity.clone() else { return };
        st.deity_awake = true;
        let mut g = self.make(&d.card_id);
        g.atk = d.atk.max(1);
        g.hp = d.hp.max(1);
        // Réveillée là où est morte la dernière Aberration
        let Some(uid) = self.summon(side, g, pos) else { return };
        // C'Thun : ses stats réparties entre les autres serviteurs
        if d.card_id.starts_with("BGFYM_000") {
            let k = if d.card_id.ends_with("_G") { 2 } else { 1 };
            let others: Vec<u32> = self.boards[side].iter().filter(|x| x.uid != uid && x.alive()).map(|x| x.uid).collect();
            if !others.is_empty() {
                let n = others.len() as i32;
                for (i, o) in others.iter().enumerate() {
                    let share = |t: i32| t * k / n + i32::from((i as i32) < (t * k) % n);
                    self.buff(side, *o, share(d.atk), share(d.hp));
                }
            }
        }
    }

    /// Duo : une bande détruite est remplacée par celle du coéquipier.
    fn relay_if_needed(&mut self) {
        for s in 0..2 {
            if self.boards[s].iter().all(|m| !m.alive()) {
                if let Some(next) = self.relays[s].take() {
                    self.load_side(s, &next);
                }
            }
        }
    }

    fn fresh(&mut self, mut m: Minion) -> Minion {
        self.next_uid += 1;
        m.uid = self.next_uid;
        m.attacked = false;
        m.dead = false;
        m.killed_by = None;
        m.avenge = 0;
        m
    }

    // ==========================================================================
    // Outils pour les effets
    // ==========================================================================

    pub fn idx(&self, side: usize, uid: u32) -> Option<usize> {
        self.boards[side].iter().position(|m| m.uid == uid)
    }
    pub fn get(&self, side: usize, uid: u32) -> Option<&Minion> {
        self.boards[side].iter().find(|m| m.uid == uid)
    }
    pub fn get_mut(&mut self, side: usize, uid: u32) -> Option<&mut Minion> {
        self.boards[side].iter_mut().find(|m| m.uid == uid)
    }
    /// Retrouve un serviteur dans l'un ou l'autre camp.
    pub fn find(&self, uid: u32) -> Option<(usize, usize)> {
        (0..2).find_map(|s| self.idx(s, uid).map(|i| (s, i)))
    }
    pub fn alive(&self, side: usize) -> Vec<u32> {
        self.boards[side].iter().filter(|m| m.alive()).map(|m| m.uid).collect()
    }
    pub fn alive_where(&self, side: usize, f: impl Fn(&Minion) -> bool) -> Vec<u32> {
        self.boards[side].iter().filter(|m| m.alive() && f(m)).map(|m| m.uid).collect()
    }
    pub fn random_where(&mut self, side: usize, f: impl Fn(&Minion) -> bool) -> Option<u32> {
        let c = self.alive_where(side, f);
        c.choose(self.rng).copied()
    }

    /// Donne des stats (gère les effets « quand ATQ atteint X »).
    pub fn buff(&mut self, side: usize, uid: u32, atk: i32, hp: i32) {
        let Some(m) = self.get_mut(side, uid) else { return };
        if !m.alive() {
            return;
        }
        m.atk = m.atk.saturating_add(atk).max(0);
        m.hp = m.hp.saturating_add(hp);
        effects::on_stats_changed(self, side, uid);
    }

    pub fn give_divine_shield(&mut self, side: usize, uid: u32) {
        if let Some(m) = self.get_mut(side, uid) {
            m.divine_shield = true;
            effects::on_shield_changed(m);
        }
    }

    /// Joue `n` gemmes de sang sur un serviteur.
    pub fn play_gems(&mut self, side: usize, uid: u32, n: i32) {
        if self.depth > MAX_DEPTH {
            return;
        }
        self.depth += 1;
        for _ in 0..n {
            let (a, h) = self.sides[side].gem;
            self.buff(side, uid, a, h);
            effects::on_gem_played(self, side, uid);
        }
        self.depth -= 1;
    }

    /// Invoque un serviteur. Renvoie son identifiant (None si le board est plein).
    pub fn summon(&mut self, side: usize, m: Minion, pos: usize) -> Option<u32> {
        if self.boards[side].len() >= MAX_BOARD {
            effects::on_overflow(self, side);
            return None;
        }
        let m = if m.prepared { m } else { self.fx.prepare(m) };
        let mut m = self.fresh(m);
        let st = &self.sides[side];
        if m.is_race("BEAST") {
            m.atk += st.beast_aura.0;
            m.hp += st.beast_aura.1;
        }
        if m.is_race("UNDEAD") {
            m.atk += st.undead_atk;
        }
        if m.fx == Fx::Beetle {
            m.atk += st.beetle_bonus.0;
            m.hp += st.beetle_bonus.1;
        }
        let uid = m.uid;
        let pos = pos.min(self.boards[side].len());
        self.boards[side].insert(pos, m);
        effects::on_summon(self, side, uid);
        Some(uid)
    }

    /// Crée un serviteur à partir des données de la carte (stats et mots-clés imprimés).
    pub fn make(&self, card_id: &str) -> Minion {
        self.fx.make(card_id)
    }

    /// Inflige des dégâts. `src` = (camp, uid) de la source éventuelle.
    pub fn damage(&mut self, src: Option<(usize, u32)>, side: usize, uid: u32, amount: i32) -> i32 {
        if amount <= 0 {
            return 0;
        }
        let (poison, venom) = src
            .and_then(|(s, u)| self.get(s, u))
            .map_or((false, false), |m| (m.poisonous, m.venomous));
        let Some(t) = self.get_mut(side, uid) else { return 0 };
        if !t.alive() {
            return 0;
        }
        if t.divine_shield {
            t.divine_shield = false;
            effects::on_shield_changed(t);
            effects::on_shield_lost(self, side);
            return 0;
        }
        t.hp -= amount;
        effects::on_damage_taken(self, side, uid);
        let Some(t) = self.get_mut(side, uid) else { return amount };
        if poison || venom {
            t.hp = t.hp.min(0);
        }
        if t.hp <= 0 && t.killed_by.is_none() {
            t.killed_by = src.map(|(_, u)| u);
        }
        if let Some((s, u)) = src {
            if venom {
                if let Some(m) = self.get_mut(s, u) {
                    m.venomous = false;
                }
            }
            effects::on_damage_dealt(self, s, u, amount);
        }
        amount
    }

    /// Détruit un serviteur.
    pub fn destroy(&mut self, side: usize, uid: u32) {
        if let Some(m) = self.get_mut(side, uid) {
            m.hp = m.hp.min(0);
        }
    }

    // ==========================================================================
    // Déroulé
    // ==========================================================================

    pub fn run(mut self) -> (Winner, i32) {
        self.relay_if_needed();
        let soc = self.who_starts();
        self.active = soc;
        effects::hero_start_of_combat(&mut self, soc);
        self.resolve_deaths();
        effects::start_of_combat(&mut self, soc);
        self.resolve_deaths();
        // « Quand vous avez de la place » : seulement une fois tous les Débuts de combat passés
        self.soc_done = true;
        effects::hero_when_space(&mut self);
        effects::minions_when_space(&mut self);
        self.resolve_deaths();
        // Le premier attaquant se décide après le Début du combat (journaux : Éclaireur véloce
        // invoqué depuis la main, serviteur tué par Boum-en-boîte)
        let mut turn = self.who_starts();

        let mut attacks = 0;
        while attacks < MAX_ATTACKS {
            self.relay_if_needed();
            if self.boards[0].is_empty() || self.boards[1].is_empty() {
                break;
            }
            let Some(uid) = self.next_attacker(turn) else {
                if self.next_attacker(1 - turn).is_none() {
                    break; // personne ne peut attaquer : égalité
                }
                turn = 1 - turn;
                continue;
            };
            let swings = self.get(turn, uid).map_or(1, |m| m.windfury.max(1));
            self.active = turn;
            for _ in 0..swings {
                if self.get(turn, uid).is_none_or(|m| !m.alive()) || self.boards[1 - turn].is_empty() {
                    break;
                }
                let i = self.idx(turn, uid).unwrap_or(0);
                self.ptr[turn] = (Some(uid), self.boards[turn][..i].iter().map(|m| m.uid).collect());
                self.attack(turn, uid, None);
                attacks += 1;
            }
            turn = 1 - turn;
        }
        self.result()
    }

    /// Le camp qui a le plus de serviteurs attaque en premier (au hasard si égalité).
    fn who_starts(&mut self) -> usize {
        let (n0, n1) = (self.boards[0].len(), self.boards[1].len());
        if n0 != n1 {
            usize::from(n1 > n0)
        } else {
            self.rng.gen_range(0..2)
        }
    }

    /// Pointeur d'attaque : le serviteur juste à droite du dernier attaquant. S'il est mort, sa
    /// place (et ce qui y a été invoqué) attaque ensuite ; ce qui apparaît plus à gauche attend
    /// le prochain tour de plateau. Vérifié sur 1 017 attaques des journaux (99 %).
    fn next_attacker(&mut self, side: usize) -> Option<u32> {
        let b = &self.boards[side];
        let ok = |m: &Minion| m.atk > 0 && m.alive();
        let (last, left) = &self.ptr[side];
        let start = match last.and_then(|u| b.iter().position(|m| m.uid == u)) {
            Some(i) => i + 1,
            None if last.is_some() => b.iter().rposition(|m| left.contains(&m.uid)).map_or(0, |i| i + 1),
            None => 0,
        };
        b[start.min(b.len())..].iter().chain(b.iter()).find(|m| ok(m)).map(|m| m.uid)
    }

    pub fn pick_target(&mut self, side: usize) -> Option<u32> {
        let b = &self.boards[side];
        let alive: Vec<&Minion> = b.iter().filter(|m| m.alive()).collect();
        let visible: Vec<&Minion> = alive.iter().copied().filter(|m| !m.stealth).collect();
        let pool = if visible.is_empty() { alive } else { visible };
        let taunts: Vec<u32> = pool.iter().filter(|m| m.taunt).map(|m| m.uid).collect();
        let all: Vec<u32> = pool.iter().map(|m| m.uid).collect();
        let pool = if taunts.is_empty() { all } else { taunts };
        pool.choose(self.rng).copied()
    }

    /// Une attaque complète. `forced` impose la cible (effets « attaque immédiatement la cible »).
    pub fn attack(&mut self, side: usize, a: u32, forced: Option<u32>) {
        if self.depth > MAX_DEPTH {
            return;
        }
        self.depth += 1;
        self.attack_inner(side, a, forced);
        self.depth -= 1;
    }

    fn attack_inner(&mut self, side: usize, a: u32, forced: Option<u32>) {
        let enemy = 1 - side;
        let mut t = match forced.filter(|t| self.get(enemy, *t).is_some_and(|m| m.alive())) {
            Some(t) => t,
            None => match self.pick_target(enemy) {
                Some(t) => t,
                None => return,
            },
        };
        if let Some(m) = self.get_mut(side, a) {
            m.stealth = false;
        }

        // Ralliement, puis déclencheurs « quand un allié attaque »
        if self.get(side, a).is_some_and(|m| m.rally) {
            effects::rally(self, side, a, t);
        }
        effects::on_friendly_attack(self, side, a, t);
        if self.boards.iter().flatten().any(|m| m.hp <= 0) {
            self.resolve_deaths();
        }
        if self.get(side, a).is_none_or(|m| !m.alive()) {
            return;
        }
        if self.get(enemy, t).is_none_or(|m| !m.alive()) {
            match self.pick_target(enemy) {
                Some(n) => t = n,
                None => return,
            }
        }

        effects::on_attacked(self, enemy, t);
        // Échange de dégâts
        let (atk, cleave) = {
            let m = self.get(side, a).unwrap();
            (m.atk, m.cleave)
        };
        let def_atk = self.get(enemy, t).map_or(0, |m| m.atk);
        let before = self.get(enemy, t).map_or(0, |m| if m.divine_shield { i32::MAX } else { m.hp });
        let mut victims = vec![t];
        if cleave {
            if let Some(i) = self.idx(enemy, t) {
                if i > 0 {
                    victims.insert(0, self.boards[enemy][i - 1].uid);
                }
                if i + 1 < self.boards[enemy].len() {
                    victims.push(self.boards[enemy][i + 1].uid);
                }
            }
        }
        for v in victims {
            let resilient = v == t && self.get(enemy, v).is_some_and(|m| m.resilient);
            // Venimosité + Fendoir : seule la cible est détruite (correctif du patch 37.2)
            let venom = self.get(side, a).is_some_and(|m| m.venomous);
            if v != t && venom {
                self.get_mut(side, a).unwrap().venomous = false;
            }
            self.damage(Some((side, a)), enemy, v, if resilient { (atk + 1) / 2 } else { atk });
            if v != t && venom {
                self.get_mut(side, a).unwrap().venomous = true;
            }
        }
        self.damage(Some((enemy, t)), side, a, def_atk);
        let killed = self.get(enemy, t).is_some_and(|m| m.hp <= 0);
        let excess = if killed && before != i32::MAX { atk - before } else { 0 };
        let t_pos = self.idx(enemy, t);
        self.resolve_deaths();

        effects::after_attack(self, side, a, killed, excess, t_pos);
        self.resolve_deaths();
    }

    /// Retire les morts puis déclenche Vengeance, râles d'agonie et Réincarnations.
    pub fn resolve_deaths(&mut self) {
        if self.depth > MAX_DEPTH {
            return;
        }
        self.depth += 1;
        for _ in 0..60 {
            if !self.boards.iter().flatten().any(|m| m.hp <= 0 || m.dead) {
                break;
            }
            let mut dying: Vec<(usize, usize, Minion)> = Vec::new();
            // Les morts du camp qui n'attaque pas passent en premier (7 cas sur 8 dans les journaux)
            for side in [1 - self.active, self.active] {
                let mut removed = 0;
                let mut keep = Vec::with_capacity(self.boards[side].len());
                for (pos, mut m) in std::mem::take(&mut self.boards[side]).into_iter().enumerate() {
                    if m.hp <= 0 || m.dead {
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
                break;
            }
            for (side, pos, m) in &dying {
                self.sides[*side].deaths += 1;
                self.deity_on_death(*side, m, *pos);
                effects::on_friendly_death(self, *side, m);
                let times = 1 + effects::extra_deathrattles(self, *side);
                for _ in 0..times {
                    if effects::deathrattle(self, *side, m, *pos) {
                        effects::on_deathrattle_triggered(self, *side);
                    }
                }
            }
            for (side, _, m) in &dying {
                effects::hero_on_friendly_death(self, *side, m);
            }
            for (side, pos, m) in dying {
                if m.reborn {
                    let mut c = self.make(&m.card_id);
                    if c.atk == 0 && c.hp == 0 {
                        c = m.clone();
                    }
                    c.sdn = m.sdn;
                    c.hp = 1;
                    c.reborn = false;
                    if let Some(uid) = self.summon(side, c, pos) {
                        effects::after_reborn(self, side, uid);
                    }
                }
            }
        }
        if self.soc_done {
            effects::hero_when_space(self);
            effects::minions_when_space(self);
        }
        self.depth -= 1;
    }

    fn result(&self) -> (Winner, i32) {
        let (a0, a1) = (&self.boards[0], &self.boards[1]);
        let (w, surv, tier) = match (a0.is_empty(), a1.is_empty()) {
            (false, true) => (Winner::Me, a0, self.sides[0].tier),
            (true, false) => (Winner::Opp, a1, self.sides[1].tier),
            _ => return (Winner::Tie, 0),
        };
        let mut dmg = tier + surv.iter().map(|m| m.tier).sum::<i32>();
        // Duo : le coéquipier qui n'a pas eu à combattre ajoute ses dégâts.
        let w_side = if matches!(w, Winner::Me) { 0 } else { 1 };
        if let Some(r) = &self.relays[w_side] {
            dmg += r.tier + r.board.iter().map(|m| m.tier).sum::<i32>();
        }
        if self.damage_cap > 0 {
            dmg = dmg.min(self.damage_cap);
        }
        (w, dmg)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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

/// Comptes bruts d'une série de combats (additionnables entre threads).
#[derive(Default)]
struct Tally {
    w: u32,
    t: u32,
    l: u32,
    dealt: i64,
    taken: i64,
    lethal_me: u32,
    lethal_opp: u32,
    dist: std::collections::BTreeMap<i32, u32>,
}

impl Tally {
    fn add(&mut self, o: Tally) {
        self.w += o.w;
        self.t += o.t;
        self.l += o.l;
        self.dealt += o.dealt;
        self.taken += o.taken;
        self.lethal_me += o.lethal_me;
        self.lethal_opp += o.lethal_opp;
        for (k, v) in o.dist {
            *self.dist.entry(k).or_default() += v;
        }
    }
}

fn run_batch(me: &Side, opp: &Side, fx: &Effects, runs: u32, damage_cap: i32, mut rng: SmallRng) -> Tally {
    let mut t = Tally::default();
    for _ in 0..runs {
        let (winner, dmg) = Combat::new(me, opp, fx, &mut rng, damage_cap).run();
        match winner {
            Winner::Me => {
                t.w += 1;
                t.dealt += dmg as i64;
                if dmg >= opp.hero_hp {
                    t.lethal_opp += 1;
                }
            }
            Winner::Opp => {
                t.l += 1;
                t.taken += dmg as i64;
                *t.dist.entry(dmg).or_default() += 1;
                if dmg >= me.hero_hp {
                    t.lethal_me += 1;
                }
            }
            Winner::Tie => t.t += 1,
        }
    }
    t
}

/// Nombre de threads de calcul (les cœurs de la machine, au plus 16).
pub fn worker_threads() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16))
}

/// Simule `runs` combats, répartis sur les cœurs disponibles au-delà de 1 000 combats.
pub fn simulate(me: &Side, opp: &Side, fx: &Effects, runs: u32, damage_cap: i32, seed: Option<u64>) -> SimSummary {
    let t0 = std::time::Instant::now();
    let (me, opp) = (&fx.prepare_side(me), &fx.prepare_side(opp));
    let base = seed.unwrap_or_else(rand::random);
    let threads = if runs >= 1000 { worker_threads().min(runs as usize / 250).max(1) } else { 1 };
    let mut total = Tally::default();
    if threads == 1 {
        total = run_batch(me, opp, fx, runs, damage_cap, SmallRng::seed_from_u64(base));
    } else {
        let per = runs / threads as u32;
        std::thread::scope(|sc| {
            let handles: Vec<_> = (0..threads)
                .map(|i| {
                    let n = if i == threads - 1 { runs - per * (threads as u32 - 1) } else { per };
                    let rng = SmallRng::seed_from_u64(base.wrapping_add(i as u64 * 0x9E37_79B9));
                    sc.spawn(move || run_batch(me, opp, fx, n, damage_cap, rng))
                })
                .collect();
            for h in handles {
                if let Ok(t) = h.join() {
                    total.add(t);
                }
            }
        });
    }
    let n = (total.w + total.t + total.l).max(1) as f64;
    SimSummary {
        runs,
        win: total.w as f64 / n,
        tie: total.t as f64 / n,
        loss: total.l as f64 / n,
        avg_damage_dealt: if total.w > 0 { total.dealt as f64 / total.w as f64 } else { 0.0 },
        avg_damage_taken: if total.l > 0 { total.taken as f64 / total.l as f64 } else { 0.0 },
        lethal_for_me: total.lethal_me as f64 / n,
        lethal_for_opp: total.lethal_opp as f64 / n,
        damage_taken_dist: total.dist.into_iter().map(|(k, v)| (k, v as f64 / n)).collect(),
        micros: t0.elapsed().as_micros() as u64,
    }
}
