//! Vues sérialisables envoyées à l'interface et aux plugins.

use serde::Serialize;

use crate::sim::{Effects, Minion};

pub const SPECIAL_TAGS: [&str; 6] = ["DEATHRATTLE", "AVENGE", "START_OF_COMBAT", "AURA", "TRIGGER_VISUAL", "OVERKILL"];

#[derive(Clone, Debug, Default, Serialize)]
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
    pub resilient: bool,
    pub windfury: u8,
    pub races: Vec<String>,
    pub special: Vec<&'static str>,
    pub art: String,
    /// Valeurs variables de la carte ({0}..{3})
    pub sdn: [i32; 4],
    pub rally: bool,
    /// Coût en taverne (3 par défaut)
    pub cost: i32,
    /// Types cités dans le texte de la carte (synergies)
    #[serde(skip)]
    pub refs: u16,
    /// Texte de la carte, valeurs remplies (seules <b> et <i> restent)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl MinionView {
    /// Vue d'un serviteur du simulateur (labo, projections).
    pub fn from_sim(m: &Minion) -> MinionView {
        MinionView {
            card_id: m.card_id.to_string(),
            atk: m.atk,
            hp: m.hp,
            tier: m.tier,
            golden: m.golden,
            taunt: m.taunt,
            divine_shield: m.divine_shield,
            poisonous: m.poisonous,
            venomous: m.venomous,
            reborn: m.reborn,
            stealth: m.stealth,
            resilient: m.resilient,
            windfury: m.windfury,
            races: crate::sim::engine::RACES.iter().enumerate().filter(|(i, _)| m.races & (1 << i) != 0).map(|(_, r)| r.to_string()).collect(),
            sdn: m.sdn,
            rally: m.rally,
            cost: 3,
            ..Default::default()
        }
    }

    pub fn to_sim(&self, fx: &Effects) -> Minion {
        Minion {
            card_id: self.card_id.as_str().into(),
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
            resilient: self.resilient,
            cleave: fx.has_cleave(&self.card_id),
            rally: self.rally,
            races: crate::sim::engine::race_bits(&self.races),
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
    /// Triples réalisés dans la partie
    pub triples: i64,
    /// Série en cours : > 0 combats sans défaite, < 0 défaites d'affilée
    pub streak: i32,
    /// Combats perdus depuis le début de la partie
    pub losses: i32,
}

/// Pouvoir héroïque ou bibelot.
#[derive(Clone, Debug, Serialize)]
pub struct PowerView {
    pub card_id: String,
    pub name: String,
    pub sdn: [i32; 4],
    /// Illustration (vide dans les tests)
    pub art: String,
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
    /// Duo : les quatre bandes, dans l'ordre de passage
    pub duo: Option<DuoSnapshot>,
    /// Divinités (moi, adversaire) : la carte qu'elles réveillent et leurs stats
    pub deities: [Option<crate::sim::Deity>; 2],
    /// Board de l'adversaire vu la fois précédente (pour mesurer sa progression)
    #[serde(skip)]
    pub opp_prev: Option<KnownBoard>,
    /// Le lobby au début du combat (pour situer l'adversaire)
    #[serde(skip)]
    pub lobby: Vec<HeroView>,
}

/// Une bande de Duo : le joueur, son héros, son board.
#[derive(Clone, Debug, Serialize)]
pub struct DuoFighter {
    pub player_id: i64,
    pub hero: Option<HeroView>,
    pub board: Vec<MinionView>,
    pub power: Option<PowerView>,
}

/// Combat de Duo : chaque équipe, premier combattant en tête.
#[derive(Clone, Debug, Serialize)]
pub struct DuoSnapshot {
    pub mine: Vec<DuoFighter>,
    pub theirs: Vec<DuoFighter>,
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
    /// Niveau de taverne et triples du joueur quand on a vu ce board
    pub tier: i64,
    pub triples: i64,
    /// Sa Divinité vue à ce combat
    pub deity: Option<crate::sim::Deity>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct BgState {
    pub phase: &'static str,
    pub tavern: Option<TavernView>,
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
    /// Héros proposés (tant que la partie n'a pas vraiment commencé)
    pub hero_choice: Option<HeroChoice>,
    /// Découverte en attente du choix du joueur
    pub discover: Option<Discover>,
    pub duo: bool,
    /// Illustration du tavernier choisi par le joueur (Bob ou un de ses costumes)
    pub bartender: String,
    /// Duo : PLAYER_ID du coéquipier et du coéquipier du prochain adversaire
    pub teammate: Option<i64>,
    pub next_opponent_mate: Option<i64>,
    /// Ma Divinité (sceau de la saison), si j'en ai une
    pub deity: Option<crate::sim::Deity>,
    /// Taverne distordue : tours de recrutement avant la prochaine (None : plus aucune), en cours
    pub alt_tavern_in: Option<i64>,
    pub alt_tavern: bool,
}

/// Taverne de Bob pendant le recrutement.
#[derive(Clone, Debug, Serialize, Default)]
pub struct SpellOffer {
    pub card_id: String,
    pub name: String,
    pub cost: i64,
    pub art: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct TavernView {
    pub offers: Vec<MinionView>,
    /// Sorts de taverne proposés (noms)
    pub spells: Vec<String>,
    /// Sorts de taverne proposés : carte, nom, coût
    pub spell_offers: Vec<SpellOffer>,
    pub frozen: bool,
    /// Coût pour monter de niveau (0 = niveau maximum)
    pub upgrade_cost: i64,
    pub reroll_cost: i64,
    /// Types de serviteurs vus dans la partie (taverne, boards)
    pub lobby_races: Vec<&'static str>,
}

/// Une action du joueur pendant le recrutement.
#[derive(Clone, Debug, Serialize)]
pub struct Action {
    /// buy | sell | reroll | freeze | upgrade | play | hero_power | spell
    pub kind: &'static str,
    pub card_id: String,
    pub name: String,
    pub gold_before: i64,
}

/// Résumé d'un tour, enregistré pour les debriefs.
#[derive(Clone, Debug, Serialize, Default)]
pub struct TurnRecord {
    pub turn: i64,
    pub hero: String,
    pub hp_start: i64,
    pub tier_start: i64,
    pub tier_end: i64,
    pub gold_left: i64,
    /// Chaque taverne vue pendant le tour (ID des offres)
    pub offers_seen: Vec<Vec<String>>,
    pub actions: Vec<Action>,
    pub board: Vec<MinionView>,
    pub hand: Vec<String>,
    pub outcome: Option<CombatOutcome>,
    pub opponent: Option<String>,
    /// Découvertes du tour (récompenses de triple, marché, dons…)
    pub discovers: Vec<Discover>,
    /// Le lobby au début du tour
    pub lobby: Vec<LobbyEntry>,
    /// Attaques réelles du combat : [attaquant, cible] (ID de cartes)
    pub attacks: Vec<[String; 2]>,
}

/// Une découverte : ce qui était proposé et ce que le joueur a pris.
#[derive(Clone, Debug, Serialize, Default)]
pub struct Discover {
    #[serde(skip)]
    pub id: u32,
    pub turn: i64,
    pub source: String,
    pub source_name: String,
    pub options: Vec<String>,
    pub names: Vec<String>,
    pub chosen: Option<String>,
    /// Taverne distordue : coût de chaque carte en Chronum, et Chronum disponibles
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub costs: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget: Option<i64>,
    /// Ce qui est proposé, lu dans le journal (None pour un sort ou un pouvoir)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub minions: Vec<Option<MinionView>>,
    /// Texte de chaque carte proposée (sans balises), pour estimer un sort
    #[serde(skip)]
    pub texts: Vec<String>,
}

/// Les héros proposés en début de partie.
#[derive(Clone, Debug, Serialize, Default)]
pub struct HeroChoice {
    #[serde(skip)]
    pub id: u32,
    pub options: Vec<HeroOption>,
    pub chosen: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HeroOption {
    pub card_id: String,
    pub name: String,
    pub art: String,
}

/// Un joueur du lobby à un instant donné.
#[derive(Clone, Debug, Serialize)]
pub struct LobbyEntry {
    pub player_id: i64,
    pub hero: String,
    pub hp: i64,
    pub tier: i64,
    pub place: i64,
}
