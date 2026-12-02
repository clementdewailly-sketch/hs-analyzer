//! Base de cartes au format HearthstoneJSON (cards.json).
//! Le log ne donne que des CardID : la base fournit noms, races, niveaux et le lien doré -> normal.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};

/// null -> valeur par défaut (HearthstoneJSON contient des champs null)
fn nullable<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

pub const API_URL: &str = "https://api.hearthstonejson.com/v1/latest/{locale}/cards.json";
pub const ART_URL: &str = "https://art.hearthstonejson.com/v1/256x/{id}.jpg";

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    #[serde(default, deserialize_with = "nullable")]
    pub dbf_id: i64,
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    pub kind: String,
    #[serde(default, deserialize_with = "nullable")]
    pub attack: i32,
    #[serde(default, deserialize_with = "nullable")]
    pub health: i32,
    #[serde(default, deserialize_with = "nullable")]
    pub tech_level: i32,
    #[serde(default, deserialize_with = "nullable")]
    pub races: Vec<String>,
    #[serde(default)]
    pub race: Option<String>,
    #[serde(default)]
    pub battlegrounds_premium_dbf_id: Option<i64>,
    #[serde(default, deserialize_with = "nullable")]
    pub mechanics: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub is_battlegrounds_pool_minion: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub text: String,
}

#[derive(Default)]
pub struct CardDb {
    pub cards: HashMap<String, Card>,
    /// ID doré -> ID normal
    pub golden_to_base: HashMap<String, String>,
}

impl CardDb {
    pub fn from_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut list: Vec<Card> = serde_json::from_slice(bytes)?;
        // Cartes du dernier patch absentes de HearthstoneJSON, tirées des données du jeu
        let extra: Vec<Card> = serde_json::from_str(include_str!("cards_extra.json")).unwrap_or_default();
        let known: std::collections::HashSet<String> = list.iter().map(|c| c.id.clone()).collect();
        list.extend(extra.into_iter().filter(|c| !known.contains(&c.id)));
        let by_dbf: HashMap<i64, String> = list.iter().map(|c| (c.dbf_id, c.id.clone())).collect();
        let mut golden_to_base = HashMap::new();
        for c in &list {
            if let Some(gid) = c.battlegrounds_premium_dbf_id.and_then(|d| by_dbf.get(&d)) {
                golden_to_base.insert(gid.clone(), c.id.clone());
            }
        }
        let cards = list.into_iter().map(|c| (c.id.clone(), c)).collect();
        Ok(CardDb { cards, golden_to_base })
    }

    pub fn len(&self) -> usize {
        self.cards.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    pub fn base_id<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(b) = self.golden_to_base.get(id) {
            return b;
        }
        id.strip_suffix("_G").unwrap_or(id)
    }

    pub fn get(&self, id: &str) -> Option<&Card> {
        self.cards.get(id).or_else(|| self.cards.get(self.base_id(id)))
    }

    pub fn name(&self, id: &str) -> String {
        self.get(id).map(|c| c.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| id.to_string())
    }

    pub fn races(&self, id: &str) -> Vec<String> {
        match self.get(id) {
            Some(c) if !c.races.is_empty() => c.races.clone(),
            Some(c) => c.race.iter().cloned().collect(),
            None => vec![],
        }
    }

    /// Types cités dans le texte de la carte (« vos Murlocs », « gemmes de sang »…).
    pub fn refs(&self, id: &str) -> u16 {
        const WORDS: [(&str, &str); 12] = [
            ("bête", "BEAST"),
            ("démon", "DEMON"),
            ("dragon", "DRAGON"),
            ("élémentaire", "ELEMENTAL"),
            ("méca", "MECHANICAL"),
            ("murloc", "MURLOC"),
            ("naga", "NAGA"),
            ("pirate", "PIRATE"),
            ("huran", "QUILBOAR"),
            ("gemme", "QUILBOAR"),
            ("mort-vivant", "UNDEAD"),
            ("aberration", "ABERRATION"),
        ];
        let Some(c) = self.get(id) else { return 0 };
        let t = c.text.to_lowercase().replace("morts-vivants", "mort-vivant");
        WORDS.iter().filter(|(w, _)| t.contains(w)).fold(0, |acc, (_, r)| acc | crate::sim::engine::race_bit(r))
    }

    /// Texte de la carte tel qu'affiché en jeu : valeurs {0}..{3} remplies (celles du serviteur,
    /// sinon celles des données du jeu), accords « |4(pièce,pièces) », seules <b> et <i> gardées.
    pub fn display_text(&self, id: &str, sdn: [i32; 4]) -> String {
        let Some(c) = self.get(id) else { return String::new() };
        let raw = c.text.split('@').next().unwrap_or("").replace("[x]", "");
        let defaults = default_sdn(id);
        let mut t = String::with_capacity(raw.len());
        let mut chars = raw.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '{' => {
                    let mut k = String::new();
                    for d in chars.by_ref() {
                        if d == '}' {
                            break;
                        }
                        k.push(d);
                    }
                    let i: usize = k.parse().unwrap_or(9);
                    let v = sdn.get(i).copied().filter(|v| *v != 0).or_else(|| defaults.get(i).copied()).unwrap_or(0);
                    t.push_str(&v.to_string());
                }
                '|' if chars.peek() == Some(&'4') => {
                    chars.next();
                    let mut inner = String::new();
                    if chars.peek() == Some(&'(') {
                        chars.next();
                        for d in chars.by_ref() {
                            if d == ')' {
                                break;
                            }
                            inner.push(d);
                        }
                    }
                    let (one, many) = inner.split_once(',').unwrap_or((&inner, &inner));
                    let n: i64 = t.trim_end().rsplit(|c: char| !c.is_ascii_digit()).next().and_then(|d| d.parse().ok()).unwrap_or(2);
                    t.push_str(if n > 1 { many } else { one });
                }
                '_' => t.push('\u{a0}'),
                '\n' | '\r' => t.push(' '),
                '$' | '#' => {}
                _ => t.push(ch),
            }
        }
        // Balises : seules <b> et <i> restent
        let mut out = String::with_capacity(t.len());
        let mut rest = t.as_str();
        while let Some(p) = rest.find('<') {
            out.push_str(&rest[..p]);
            let Some(e) = rest[p..].find('>') else {
                rest = "";
                break;
            };
            let tag = &rest[p..p + e + 1];
            if ["<b>", "</b>", "<i>", "</i>"].contains(&tag) {
                out.push_str(tag);
            }
            rest = &rest[p + e + 1..];
        }
        out.push_str(rest);
        out.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// Illustration d'un ID de base de données (tavernier, etc.).
    pub fn art_by_dbf(&self, dbf: i64) -> String {
        self.cards.values().find(|c| c.dbf_id == dbf).map_or(String::new(), |c| self.art(&c.id))
    }

    pub fn tech_level(&self, id: &str) -> i32 {
        self.get(id).map_or(0, |c| c.tech_level)
    }

    /// Illustration (les dorés partagent celle de la carte normale).
    pub fn art(&self, id: &str) -> String {
        ART_URL.replace("{id}", self.base_id(id))
    }

    /// Serviteurs BG pour le simulateur (stats imprimées, races, mots-clés).
    pub fn sim_cards(&self) -> impl Iterator<Item = (String, crate::sim::effects::CardBase)> + '_ {
        const KW: [&str; 13] = ["TAUNT", "DIVINE_SHIELD", "REBORN", "VENOMOUS", "POISONOUS", "WINDFURY", "DEATHRATTLE", "BACON_RALLY", "", "STEALTH", "MEGA_WINDFURY", "", "KEYWORD_RESILIENT"];
        self.cards
            .values()
            .filter(|c| c.kind == "MINION" && (c.id.starts_with("BG") || c.id.starts_with("TB_Bacon")))
            .map(|c| {
                let mut flags = 0u32;
                for (bit, k) in KW.iter().enumerate() {
                    if !k.is_empty() && c.mechanics.iter().any(|m| m == k) {
                        flags |= 1 << bit;
                    }
                }
                if c.is_battlegrounds_pool_minion {
                    flags |= 1 << 8;
                }
                let races = if c.races.is_empty() { c.race.iter().cloned().collect() } else { c.races.clone() };
                (c.id.clone(), crate::sim::effects::CardBase { atk: c.attack, hp: c.health, tier: c.tech_level.max(1), races: crate::sim::engine::race_bits(&races), flags })
            })
    }
}

/// Valeurs {0}..{3} d'une carte d'après les données du jeu.
fn default_sdn(id: &str) -> [i32; 4] {
    static MAP: std::sync::OnceLock<HashMap<&'static str, [i32; 4]>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| crate::sim::defaults::SDN.iter().copied().collect()).get(id).copied().unwrap_or([0; 4])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_text_fills_values_and_keeps_bold() {
        let card = r#"[{"id":"T1","dbfId":1,"name":"Test","type":"MINION","text":"[x]<b>Cri de guerre :</b> donne +{0}/+{1} et {2} |4(pièce,pièces) d’or_à <i>vos</i> <span>serviteurs</span>.@Autre"}]"#;
        let db = CardDb::from_json(card.as_bytes()).unwrap();
        assert_eq!(db.display_text("T1", [2, 3, 1, 0]), "<b>Cri de guerre :</b> donne +2/+3 et 1 pièce d’or\u{a0}à <i>vos</i> serviteurs.");
        assert_eq!(db.display_text("T1", [2, 3, 4, 0]), "<b>Cri de guerre :</b> donne +2/+3 et 4 pièces d’or\u{a0}à <i>vos</i> serviteurs.");
    }
}
