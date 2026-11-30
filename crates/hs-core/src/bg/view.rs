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
            races: self.races.clone(),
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

#[derive(Clone, Debug, Serialize)]
pub struct CombatSnapshot {
    pub turn: i64,
    pub me: Option<HeroView>,
    pub opponent: Option<HeroView>,
    pub my_board: Vec<MinionView>,
    pub opp_board: Vec<MinionView>,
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
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct BgState {
    pub phase: &'static str,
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
