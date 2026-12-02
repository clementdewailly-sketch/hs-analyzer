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
}

impl Stat {
    /// Stats données à mes serviteurs par déclenchement
    pub fn per_trigger(&self) -> f64 {
        (self.atk + self.hp) as f64 / self.n.max(1) as f64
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
    }

    pub fn get(&self, card_id: &str, kind: &str) -> Option<&Stat> {
        self.0.get(&format!("{card_id}|{kind}"))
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
        }
    }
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
        self.stack.push(Open { card_id, name, kind, mine, atk: 0, hp: 0, targets: Vec::new(), shop_atk: 0, shop_hp: 0 });
        if outermost {
            self.pending.take().map(|p| p.observed(turn))
        } else {
            None
        }
    }

    /// Un changement d'attaque ou de vie d'un de mes serviteurs (ou de la taverne).
    pub fn change(&mut self, entity: u32, atk: bool, delta: i64, shop: bool) {
        let b = match self.stack.iter_mut().find(|b| b.mine) {
            Some(b) => b,
            None if shop => return,
            None => match self.pending.as_mut() {
                Some(p) => p,
                None => return,
            },
        };
        match (shop, atk) {
            (false, true) => b.atk += delta,
            (false, false) => b.hp += delta,
            (true, true) => b.shop_atk += delta,
            (true, false) => b.shop_hp += delta,
        }
        if !shop && !b.targets.contains(&entity) {
            b.targets.push(entity);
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
