//! Ce que fait vraiment chaque carte pendant le recrutement, mesuré dans le Power.log.
//!
//! Les effets des cartes sont exécutés par les serveurs de Blizzard : ni le client ni les données
//! de cartes ne contiennent leur logique, seulement leur texte. En revanche, le journal montre le
//! résultat de chaque effet : un bloc POWER (carte jouée : cri de guerre, sort) ou TRIGGER (effet
//! déclenché : fin de tour, « quand vous… ») dont la source est une de nos cartes, suivi des
//! changements d'attaque et de vie qu'il provoque. On les additionne carte par carte.

use std::collections::HashMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// Un effet observé (un bloc du journal).
#[derive(Clone, Debug)]
pub struct Observed {
    pub card_id: String,
    pub name: String,
    /// "POWER" (jouée) ou "TRIGGER" (déclenchée)
    pub kind: &'static str,
    pub turn: i64,
    /// Stats données à mes serviteurs (board et main) et nombre de serviteurs touchés
    pub atk: i64,
    pub hp: i64,
    pub targets: usize,
    /// Stats données aux serviteurs de la taverne
    pub shop_atk: i64,
    pub shop_hp: i64,
    /// Dont stats données aux cartes en main
    pub hand: i64,
    /// Serviteurs invoqués sur mon board, et leurs stats
    pub summons: usize,
    pub summon_stats: i64,
    /// Cartes arrivées dans ma main (découvertes, sorts, copies…)
    pub to_hand: usize,
    /// Or gagné ce tour (pièces) et or maximum gagné
    pub gold: i64,
    pub max_gold: i64,
    /// Variation du coût des serviteurs de la taverne
    pub shop_cost: i64,
    /// Autres compteurs du joueur modifiés (bonus permanents : gemmes de sang, sorts…)
    pub tags: Vec<(String, i64)>,
}

/// Ce qu'on sait d'une carte (par façon de se déclencher).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stat {
    pub name: String,
    pub n: u32,
    pub atk: i64,
    pub hp: i64,
    pub targets: u64,
    pub shop: i64,
    /// Tours où on l'a vue (somme, pour le tour moyen)
    pub turns: i64,
    #[serde(default)]
    pub hand: i64,
    #[serde(default)]
    pub summons: u64,
    #[serde(default)]
    pub summon_stats: i64,
    #[serde(default)]
    pub to_hand: u64,
    #[serde(default)]
    pub gold: i64,
    #[serde(default)]
    pub max_gold: i64,
    #[serde(default)]
    pub shop_cost: i64,
    #[serde(default)]
    pub tags: std::collections::BTreeMap<String, i64>,
}

impl Stat {
    /// Stats données à mes serviteurs par déclenchement
    pub fn per_trigger(&self) -> f64 {
        (self.atk + self.hp) as f64 / self.n.max(1) as f64
    }

    fn avg(&self, x: i64) -> f64 {
        x as f64 / self.n.max(1) as f64
    }

    /// Tout ce que la carte apporte, en résumé lisible (moyennes par déclenchement).
    pub fn summary(&self) -> String {
        let mut p = Vec::new();
        let st = self.per_trigger();
        if st.abs() >= 0.5 {
            let hand = if self.hand != 0 { format!(" dont {:+.0} en main", self.avg(self.hand)) } else { String::new() };
            p.push(format!("{st:+.0} stats{hand}"));
        }
        if self.summons > 0 {
            p.push(format!("{:.1} invocation(s) ({:+.0} stats)", self.summons as f64 / self.n as f64, self.avg(self.summon_stats)));
        }
        if self.to_hand > 0 {
            p.push(format!("{:.1} carte(s) en main", self.to_hand as f64 / self.n as f64));
        }
        if self.gold != 0 {
            p.push(format!("{:+.1} or", self.avg(self.gold)));
        }
        if self.max_gold != 0 {
            p.push(format!("{:+.1} or max", self.avg(self.max_gold)));
        }
        if self.shop != 0 {
            p.push(format!("{:+.0} stats à la taverne", self.avg(self.shop)));
        }
        if self.shop_cost != 0 {
            p.push(format!("{:+.1} au coût des offres", self.avg(self.shop_cost)));
        }
        for (t, v) in self.tags.iter().filter(|(_, v)| **v != 0).take(3) {
            p.push(format!("{t} {:+.1}", self.avg(*v)));
        }
        p.join(", ")
    }
}

/// Clé : "carte|POWER" ou "carte|TRIGGER"
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Table(pub HashMap<String, Stat>);

impl Table {
    pub fn observe(&mut self, o: &Observed) {
        let s = self.0.entry(format!("{}|{}", o.card_id, o.kind)).or_default();
        s.name.clone_from(&o.name);
        s.n += 1;
        s.atk += o.atk;
        s.hp += o.hp;
        s.targets += o.targets as u64;
        s.shop += o.shop_atk + o.shop_hp;
        s.turns += o.turn;
        s.hand += o.hand;
        s.summons += o.summons as u64;
        s.summon_stats += o.summon_stats;
        s.to_hand += o.to_hand as u64;
        s.gold += o.gold;
        s.max_gold += o.max_gold;
        s.shop_cost += o.shop_cost;
        for (t, v) in &o.tags {
            *s.tags.entry(t.clone()).or_insert(0) += v;
        }
    }

    pub fn get(&self, card_id: &str, kind: &str) -> Option<&Stat> {
        if ignored(card_id) {
            return None;
        }
        self.0.get(&format!("{card_id}|{kind}"))
    }
}

/// Bonus de la taverne observés : pour chaque type, (tour, attaque, vie) d'écart entre les
/// offres et leurs stats imprimées.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ShopBoost(pub std::collections::BTreeMap<String, Vec<(i64, i32, i32)>>);

impl ShopBoost {
    pub fn observe(&mut self, turn: i64, offers: &[(Vec<String>, i32, i32)]) {
        for (races, a, h) in offers {
            let key = if races.is_empty() { vec!["NEUTRE".to_string()] } else { races.clone() };
            for r in key {
                let v = self.0.entry(r).or_default();
                v.push((turn, *a, *h));
                if v.len() > 400 {
                    v.remove(0);
                }
            }
        }
    }

    /// Écart moyen (attaque + vie) des offres d'un type entre deux tours.
    pub fn average(&self, race: &str, turns: std::ops::RangeInclusive<i64>) -> Option<(f64, usize)> {
        let v: Vec<i32> = self.0.get(race)?.iter().filter(|x| turns.contains(&x.0)).map(|x| x.1 + x.2).collect();
        (!v.is_empty()).then(|| (v.iter().sum::<i32>() as f64 / v.len() as f64, v.len()))
    }
}

static TABLE: RwLock<Option<Table>> = RwLock::new(None);

pub fn set_table(t: Table) {
    if let Ok(mut w) = TABLE.write() {
        *w = Some(t);
    }
}

/// Ajoute une observation à la table utilisée par le conseiller.
pub fn observe(o: &Observed) {
    if let Ok(mut w) = TABLE.write() {
        w.get_or_insert_with(Table::default).observe(o);
    }
}

/// Tout ce qu'on sait d'une carte (copie), si on l'a vue au moins `min` fois.
pub fn stat(card_id: &str, kind: &str, min: u32) -> Option<Stat> {
    let r = TABLE.read().ok()?;
    r.as_ref()?.get(card_id, kind).filter(|s| s.n >= min).cloned()
}

/// Stats par déclenchement d'une carte, si on l'a vue au moins `min` fois.
pub fn measured(card_id: &str, kind: &str, min: u32) -> Option<f64> {
    let r = TABLE.read().ok()?;
    r.as_ref()?.get(card_id, kind).filter(|s| s.n >= min).map(Stat::per_trigger)
}

/// Cartes système qui ne sont pas des effets de cartes.
pub fn ignored(card_id: &str) -> bool {
    card_id.is_empty()
        || card_id.starts_with("TB_BaconShop_8p_Reroll")
        || card_id.starts_with("TB_BaconShop_8P_PlayerE")
        || card_id.starts_with("TB_BaconShopLockAll")
        || card_id.starts_with("TB_BaconUps")
        || card_id.starts_with("TB_BaconShop_DragBuy")
        || card_id.starts_with("TB_BaconShop_DragSell")
        || card_id.starts_with("TB_BaconShop_3ofKind")
        || card_id.starts_with("TB_BaconShop_CheckTriples")
        || card_id.starts_with("TB_BaconShop_UpdateDmgCap")
        // Taverne distordue : ses Chronum passent par les ressources du joueur
        || card_id.starts_with("BG34_BlackMarket")
}

/// Blocs du journal pendant le recrutement.
///
/// Les bonus passent par des enchantements : le jeu ne recalcule l'attaque et la vie des
/// serviteurs qu'après la fin du bloc. On attribue donc chaque changement au plus haut bloc
/// ouvert venant d'une de mes cartes, ou, s'il n'y en a plus, à la dernière de mes cartes qui a
/// agi, jusqu'à ce qu'une autre agisse.
#[derive(Debug, Default)]
pub struct Blocks {
    stack: Vec<Open>,
    pending: Option<Open>,
}

#[derive(Debug)]
struct Open {
    card_id: String,
    name: String,
    kind: &'static str,
    mine: bool,
    atk: i64,
    hp: i64,
    targets: Vec<u32>,
    shop_atk: i64,
    shop_hp: i64,
    hand: i64,
    summons: usize,
    summon_stats: i64,
    to_hand: usize,
    gold: i64,
    max_gold: i64,
    shop_cost: i64,
    tags: Vec<(String, i64)>,
}

impl Open {
    fn observed(self, turn: i64) -> Observed {
        Observed {
            card_id: self.card_id,
            name: self.name,
            kind: self.kind,
            turn,
            atk: self.atk,
            hp: self.hp,
            targets: self.targets.len(),
            shop_atk: self.shop_atk,
            shop_hp: self.shop_hp,
            hand: self.hand,
            summons: self.summons,
            summon_stats: self.summon_stats,
            to_hand: self.to_hand,
            gold: self.gold,
            max_gold: self.max_gold,
            shop_cost: self.shop_cost,
            tags: self.tags,
        }
    }
}

/// Ce qu'un changement du journal représente.
pub enum Change {
    /// Attaque ou vie d'un de mes serviteurs (en main ou non) ou de la taverne
    Stat { entity: u32, atk: bool, delta: i64, shop: bool, hand: bool },
    Summon { stats: i64 },
    ToHand,
    Gold(i64),
    MaxGold(i64),
    ShopCost(i64),
    Tag(String, i64),
}

impl Blocks {
    /// Un bloc commence. Renvoie l'effet précédent s'il est terminé (une autre de mes cartes agit).
    pub fn start(&mut self, card_id: String, name: String, block_type: &str, mine: bool, turn: i64) -> Option<Observed> {
        let kind = match block_type {
            "POWER" => "POWER",
            "TRIGGER" => "TRIGGER",
            _ => "",
        };
        let mine = mine && !kind.is_empty() && !ignored(&card_id);
        let outermost = mine && !self.stack.iter().any(|b| b.mine);
        self.stack.push(Open {
            card_id,
            name,
            kind,
            mine,
            atk: 0,
            hp: 0,
            targets: Vec::new(),
            shop_atk: 0,
            shop_hp: 0,
            hand: 0,
            summons: 0,
            summon_stats: 0,
            to_hand: 0,
            gold: 0,
            max_gold: 0,
            shop_cost: 0,
            tags: Vec::new(),
        });
        if outermost {
            self.pending.take().map(|p| p.observed(turn))
        } else {
            None
        }
    }

    /// Un changement dans le journal, attribué à la carte responsable.
    pub fn apply(&mut self, c: Change) {
        let in_block = matches!(c, Change::Stat { shop: true, .. } | Change::ShopCost(_));
        let b = match self.stack.iter_mut().find(|b| b.mine) {
            Some(b) => b,
            // Hors bloc, seuls les recalculs différés de mes serviteurs sont attribués.
            None if in_block => return,
            None => match self.pending.as_mut() {
                Some(p) => p,
                None => return,
            },
        };
        match c {
            Change::Stat { entity, atk, delta, shop, hand } => {
                match (shop, atk) {
                    (false, true) => b.atk += delta,
                    (false, false) => b.hp += delta,
                    (true, true) => b.shop_atk += delta,
                    (true, false) => b.shop_hp += delta,
                }
                if hand && !shop {
                    b.hand += delta;
                }
                if !shop && !b.targets.contains(&entity) {
                    b.targets.push(entity);
                }
            }
            Change::Summon { stats } => {
                b.summons += 1;
                b.summon_stats += stats;
            }
            Change::ToHand => b.to_hand += 1,
            Change::Gold(d) => b.gold += d,
            Change::MaxGold(d) => b.max_gold += d,
            Change::ShopCost(d) => b.shop_cost += d,
            Change::Tag(t, d) => match b.tags.iter_mut().find(|(k, _)| *k == t) {
                Some((_, v)) => *v += d,
                None => b.tags.push((t, d)),
            },
        }
    }

    pub fn end(&mut self, turn: i64) -> Option<Observed> {
        let b = self.stack.pop()?;
        // Fin du plus haut de mes blocs : ses effets peuvent encore arriver juste après.
        if b.mine && !self.stack.iter().any(|x| x.mine) {
            let prev = self.pending.replace(b);
            return prev.map(|p| p.observed(turn));
        }
        None
    }

    /// Fin du recrutement : le dernier effet est complet.
    pub fn flush(&mut self, turn: i64) -> Option<Observed> {
        self.pending.take().map(|p| p.observed(turn))
    }
}
