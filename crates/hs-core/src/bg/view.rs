//! Vues sérialisables envoyées à l'interface et aux plugins.

use serde::Serialize;

use crate::sim::{Effects, Minion};

pub const SPECIAL_TAGS: [&str; 6] = ["DEATHRATTLE", "AVENGE", "START_OF_COMBAT", "AURA", "TRIGGER_VISUAL", "OVERKILL"];

#[derive(Clone, Debug, Serialize)]
pub struct MinionView {
    pub id: u32,
    pub card_id: String,
    pub name: String,
    pub atk: i32,
    pub hp: i32,
    pub tier: i32,
    pub golden: bool,
    pub taunt: bool,
    pub divine_shield: bool,
    pub poisonous: bool,
    pub venomous: bool,
    pub reborn: bool,
    pub stealth: bool,
    pub windfury: u8,
    pub races: Vec<String>,
    pub special: Vec<&'static str>,
    pub art: String,
    /// Valeurs variables de la carte ({0}..{3})
    pub sdn: [i32; 4],
    pub rally: bool,
}

impl MinionView {
    pub fn to_sim(&self, fx: &Effects) -> Minion {
        Minion {
            card_id: self.card_id.clone(),
            atk: self.atk,
            hp: self.hp,
            tier: self.tier.max(1),
            golden: self.golden,
            taunt: self.taunt,
            divine_shield: self.divine_shield,
            poisonous: self.poisonous,
            venomous: self.venomous,
            reborn: self.reborn,
            windfury: self.windfury,
            stealth: self.stealth,
            cleave: fx.has_cleave(&self.card_id),
            rally: self.rally,
            races: self.races.clone(),
            sdn: self.sdn,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct HeroView {
    pub player_id: i64,
    pub card_id: String,
    pub name: String,
    pub hp: i64,
    pub armor: i64,
    pub tier: i64,
    pub place: i64,
    pub dead: bool,
    pub art: String,
}

/// Pouvoir héroïque ou bibelot.
#[derive(Clone, Debug, Serialize)]
pub struct PowerView {
    pub card_id: String,
    pub name: String,
    pub sdn: [i32; 4],
}

#[derive(Clone, Debug, Serialize)]
pub struct CombatSnapshot {
    pub turn: i64,
    pub me: Option<HeroView>,
    pub opponent: Option<HeroView>,
    pub my_board: Vec<MinionView>,
    pub opp_board: Vec<MinionView>,
    /// Serviteurs de ma main (certains effets de Début du combat s'en servent)
    pub my_hand: Vec<MinionView>,
    /// Bonus des gemmes de sang au-delà de +1/+1 (moi, adversaire)
    pub gem_bonus: [(i32, i32); 2],
    /// Pouvoirs héroïques et bibelots (moi, adversaire)
    pub hero_powers: [Option<PowerView>; 2],
    pub trinkets: [Vec<PowerView>; 2],
    pub damage_cap: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Win,
    Tie,
    Loss,
}

#[derive(Clone, Debug, Serialize)]
pub struct CombatOutcome {
    pub turn: i64,
    pub result: Outcome,
    pub damage: i64,
    pub opponent_id: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct KnownBoard {
    pub turn: i64,
    pub board: Vec<MinionView>,
    pub hero_power: Option<PowerView>,
    pub gem_bonus: (i32, i32),
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct BgState {
    pub phase: &'static str,
    pub hand: Vec<MinionView>,
    pub gem_bonus: (i32, i32),
    pub hero_power: Option<PowerView>,
    pub trinkets: Vec<PowerView>,
    pub turn: i64,
    pub gold: i64,
    pub tier: i64,
    pub me: Option<HeroView>,
    pub board: Vec<MinionView>,
    pub leaderboard: Vec<HeroView>,
    pub next_opponent: Option<HeroView>,
    pub next_opponent_board: Option<KnownBoard>,
    pub history: Vec<CombatOutcome>,
    pub place: Option<i64>,
}
