//! Parser incrémental du Power.log de Hearthstone.
//!
//! On ne lit que les lignes `GameState.DebugPrintPower/DebugPrintGame` : elles arrivent
//! avant les animations, donc au plus tôt. Le parser maintient un arbre d'entités
//! (id -> tags) et prévient un `Listener` de chaque changement.

use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Int(i64),
    Str(String),
}

impl Val {
    fn parse(raw: &str) -> Val {
        match raw.parse::<i64>() {
            Ok(n) => Val::Int(n),
            Err(_) => Val::Str(raw.to_string()),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Entity {
    pub id: u32,
    pub card_id: String,
    pub tags: HashMap<String, Val>,
    pub is_player: bool,
}

impl Entity {
    /// Valeur entière d'un tag (0 si absent ou textuel).
    pub fn int(&self, tag: &str) -> i64 {
        match self.tags.get(tag) {
            Some(Val::Int(n)) => *n,
            _ => 0,
        }
    }
    /// Valeur textuelle d'un tag ("" si absent ou numérique).
    pub fn str(&self, tag: &str) -> &str {
        match self.tags.get(tag) {
            Some(Val::Str(s)) => s,
            _ => "",
        }
    }
    pub fn flag(&self, tag: &str) -> bool {
        self.int(tag) != 0
    }
    pub fn controller(&self) -> i64 {
        self.int("CONTROLLER")
    }
    pub fn zone(&self) -> &str {
        self.str("ZONE")
    }
    pub fn cardtype(&self) -> &str {
        self.str("CARDTYPE")
    }
}

#[derive(Default)]
pub struct Game {
    pub entities: HashMap<u32, Entity>,
    pub game_entity_id: u32,
    /// PlayerID -> id de l'entité joueur
    pub players: BTreeMap<i64, u32>,
    pub player_names: HashMap<i64, String>,
    /// PlayerID du joueur local (GameAccountId non nul)
    pub local_pid: Option<i64>,
    pub game_type: String,
    pub running: bool,
    pub started: bool,
}

impl Game {
    pub fn get(&self, id: u32) -> Option<&Entity> {
        self.entities.get(&id)
    }
    pub fn game_entity(&self) -> Option<&Entity> {
        self.entities.get(&self.game_entity_id)
    }
    pub fn player(&self, pid: i64) -> Option<&Entity> {
        self.players.get(&pid).and_then(|id| self.entities.get(id))
    }
    pub fn local_player(&self) -> Option<&Entity> {
        self.local_pid.and_then(|p| self.player(p))
    }
    /// PlayerID de l'autre joueur (en Battlegrounds : le joueur « fictif »).
    pub fn other_pid(&self) -> Option<i64> {
        self.players.keys().copied().find(|p| Some(*p) != self.local_pid)
    }
    fn player_by_name(&self, name: &str) -> Option<u32> {
        for (pid, pname) in &self.player_names {
            if pname == name {
                if let Some(id) = self.players.get(pid) {
                    return Some(*id);
                }
            }
        }
        // Le joueur fictif de Battlegrounds change de nom à chaque combat
        // (il prend celui de l'adversaire, ou « Bob ») : tout nom inconnu lui revient.
        self.other_pid().and_then(|p| self.players.get(&p).copied())
    }
}

/// Reçoit les changements. Toutes les méthodes ont une implémentation vide par défaut.
pub trait Listener {
    fn on_game_start(&mut self, _g: &Game) {}
    fn on_entity(&mut self, _g: &Game, _id: u32) {}
    fn on_tag(&mut self, _g: &Game, _id: u32, _tag: &str, _old: Option<&Val>, _new: &Val) {}
    fn on_block_start(&mut self, _g: &Game, _block_type: &str, _entity: Option<u32>, _target: Option<u32>) {}
    fn on_block_end(&mut self, _g: &Game) {}
    /// Choix proposé au joueur (héros, découverte…)
    fn on_choices(&mut self, _g: &Game, _c: &Choice) {}
    /// Cartes choisies par le joueur pour le choix `id`
    fn on_chosen(&mut self, _g: &Game, _id: u32, _cards: &[String]) {}
}

/// Un choix proposé au joueur : MULLIGAN = héros en Battlegrounds, GENERAL = découverte.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub id: u32,
    pub kind: String,
    pub player: String,
    /// Carte à l'origine du choix (« GameEntity » pour le choix du héros)
    pub source: String,
    pub options: Vec<String>,
    /// Entités proposées (pour lire leurs tags : coût en Chronum, stats…)
    pub entities: Vec<u32>,
}

/// Valeur `cardId=` d'une description d'entité « [entityName=… cardId=X player=N] ».
fn card_id_of(desc: &str) -> String {
    desc.split_once("cardId=").map_or(String::new(), |(_, r)| r.split_whitespace().next().unwrap_or("").trim_end_matches(']').to_string())
}

#[derive(Default)]
pub struct Parser {
    pub game: Option<Game>,
    current: Option<u32>,
    /// Paquet FULL/SHOW/CHANGE en cours (pour prévenir le listener à la fin)
    current_kind: Option<&'static str>,
    /// Tags d'un SHOW/CHANGE, appliqués comme des TAG_CHANGE en fin de paquet
    pending: Option<Vec<(String, Val)>>,
    /// Choix en cours de lecture (ses options arrivent ligne par ligne)
    choice: Option<Choice>,
    /// Choix envoyé en cours de lecture : (id, cartes choisies)
    chosen: Option<(u32, Vec<String>)>,
}

const POWER: &str = "GameState.DebugPrintPower() - ";
const GAME: &str = "GameState.DebugPrintGame() - ";
const CHOICES: &str = "GameState.DebugPrintEntityChoices() - ";
const SEND_CHOICES: &str = "GameState.SendChoices() - ";

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, line: &str, l: &mut dyn Listener) {
        if let Some(i) = line.find(CHOICES) {
            self.choices(&line[i + CHOICES.len()..], l);
            return;
        }
        if let Some(i) = line.find(SEND_CHOICES) {
            self.send_choices(&line[i + SEND_CHOICES.len()..], l);
            return;
        }
        // Toute autre ligne termine un choix en cours de lecture.
        self.end_choices(l);
        if let Some(i) = line.find(POWER) {
            self.power(line[i + POWER.len()..].trim(), l);
        } else if let Some(i) = line.find(GAME) {
            self.meta(line[i + GAME.len()..].trim(), l);
        }
    }

    fn choices(&mut self, body: &str, l: &mut dyn Listener) {
        let t = body.trim();
        if let Some(rest) = t.strip_prefix("id=") {
            self.end_choices(l);
            let field = |k: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(k)).unwrap_or("").to_string();
            self.choice = Some(Choice {
                id: rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0),
                kind: field("ChoiceType="),
                player: field("Player="),
                ..Default::default()
            });
        } else if let Some(c) = self.choice.as_mut() {
            if let Some(src) = t.strip_prefix("Source=") {
                c.source = if src.starts_with('[') { card_id_of(src) } else { src.to_string() };
            } else if t.starts_with("Entities[") {
                c.options.push(card_id_of(t));
                let id = t.split_once(" id=").and_then(|(_, r)| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0);
                c.entities.push(id);
            }
        }
    }

    fn send_choices(&mut self, body: &str, l: &mut dyn Listener) {
        let t = body.trim();
        if let Some(rest) = t.strip_prefix("id=") {
            self.end_choices(l);
            let id = rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            self.chosen = Some((id, Vec::new()));
        } else if let (Some((_, cards)), true) = (self.chosen.as_mut(), t.starts_with("m_chosenEntities[")) {
            cards.push(card_id_of(t));
        }
    }

    fn end_choices(&mut self, l: &mut dyn Listener) {
        let Some(g) = self.game.as_ref() else {
            self.choice = None;
            self.chosen = None;
            return;
        };
        if let Some(c) = self.choice.take() {
            l.on_choices(g, &c);
        }
        if let Some((id, cards)) = self.chosen.take() {
            l.on_chosen(g, id, &cards);
        }
    }

    /// À appeler quand le log se calme : publie le paquet en cours. L'entité reste
    /// « courante » : si un lot coupe un paquet en deux, ses lignes tag= suivantes
    /// s'y appliquent encore.
    pub fn flush(&mut self, l: &mut dyn Listener) {
        self.end_choices(l);
        let keep = self.current;
        self.finish_current(l);
        self.current = keep;
    }

    fn meta(&mut self, body: &str, l: &mut dyn Listener) {
        let Some(g) = self.game.as_mut() else { return };
        if let Some(rest) = body.strip_prefix("PlayerID=") {
            if let Some((pid, name)) = rest.split_once(", PlayerName=") {
                if let Ok(pid) = pid.parse() {
                    g.player_names.insert(pid, name.to_string());
                }
            }
        } else if let Some(t) = body.strip_prefix("GameType=") {
            g.game_type = t.trim().to_string();
            self.maybe_start(l);
        }
    }

    /// GameType arrive après STATE=RUNNING : on attend d'avoir les deux.
    fn maybe_start(&mut self, l: &mut dyn Listener) {
        if let Some(g) = self.game.as_mut() {
            if g.running && !g.game_type.is_empty() && !g.started {
                g.started = true;
                l.on_game_start(g);
            }
        }
    }

    fn resolve(&self, r: &str) -> Option<u32> {
        let g = self.game.as_ref()?;
        if let Ok(id) = r.parse::<u32>() {
            return Some(id);
        }
        if r.starts_with('[') {
            let i = r.find(" id=")? + 4;
            let end = r[i..].find(|c: char| !c.is_ascii_digit()).map_or(r.len(), |e| i + e);
            return r[i..end].parse().ok();
        }
        if r == "GameEntity" {
            return Some(g.game_entity_id);
        }
        g.player_by_name(r)
    }

    fn finish_current(&mut self, l: &mut dyn Listener) {
        let (Some(id), Some(g)) = (self.current.take(), self.game.as_mut()) else {
            self.current_kind = None;
            self.pending = None;
            return;
        };
        if let Some(tags) = self.pending.take() {
            for (tag, val) in tags {
                let e = g.entities.entry(id).or_default();
                let old = e.tags.insert(tag.clone(), val.clone());
                if old.as_ref() != Some(&val) {
                    l.on_tag(g, id, &tag, old.as_ref(), &val);
                }
            }
        }
        // Reconnexion : l'état complet est réécrit dans CREATE_GAME, STATE=RUNNING compris.
        if id == g.game_entity_id && g.entities.get(&id).is_some_and(|e| e.str("STATE") == "RUNNING") {
            g.running = true;
        }
        if self.current_kind.take().is_some() {
            l.on_entity(g, id);
        }
        self.maybe_start(l);
    }

    fn power(&mut self, body: &str, l: &mut dyn Listener) {
        if let Some(rest) = body.strip_prefix("tag=") {
            if let (Some(id), Some((tag, val))) = (self.current, rest.split_once(" value=")) {
                let val = Val::parse(val.trim());
                if let Some(p) = self.pending.as_mut() {
                    p.push((tag.to_string(), val));
                } else if let Some(g) = self.game.as_mut() {
                    g.entities.entry(id).or_default().tags.insert(tag.to_string(), val);
                }
            }
            return;
        }
        self.finish_current(l);

        if body.starts_with("CREATE_GAME") {
            self.game = Some(Game::default());
            return;
        }
        if self.game.is_none() {
            return;
        }

        if let Some(rest) = body.strip_prefix("GameEntity EntityID=") {
            if let Ok(id) = rest.trim().parse::<u32>() {
                let g = self.game.as_mut().unwrap();
                g.game_entity_id = id;
                g.entities.entry(id).or_default().id = id;
                self.current = Some(id);
            }
            return;
        }

        if let Some(rest) = body.strip_prefix("Player EntityID=") {
            // Player EntityID=14 PlayerID=5 GameAccountId=[hi=144115198130930503 lo=38593682]
            let mut it = rest.split_whitespace();
            let id: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let pid: i64 = it.next().and_then(|s| s.strip_prefix("PlayerID=")).and_then(|s| s.parse().ok()).unwrap_or(0);
            let hi: i64 = it.next().and_then(|s| s.strip_prefix("GameAccountId=[hi=")).and_then(|s| s.parse().ok()).unwrap_or(0);
            let g = self.game.as_mut().unwrap();
            let e = g.entities.entry(id).or_default();
            e.id = id;
            e.is_player = true;
            g.players.insert(pid, id);
            if hi != 0 {
                g.local_pid = Some(pid);
            }
            self.current = Some(id);
            return;
        }

        if let Some(rest) = body.strip_prefix("TAG_CHANGE Entity=") {
            let Some(ti) = rest.rfind(" tag=") else { return };
            let Some(id) = self.resolve(&rest[..ti]) else { return };
            let Some((tag, val)) = rest[ti + 5..].split_once(" value=") else { return };
            let val = Val::parse(val.split_whitespace().next().unwrap_or(""));
            let g = self.game.as_mut().unwrap();
            let e = g.entities.entry(id).or_insert_with(|| Entity { id, ..Default::default() });
            let old = e.tags.insert(tag.to_string(), val.clone());
            if tag == "STATE" && id == g.game_entity_id && val == Val::Str("RUNNING".into()) {
                g.running = true;
            }
            if old.as_ref() != Some(&val) {
                l.on_tag(g, id, tag, old.as_ref(), &val);
            }
            self.maybe_start(l);
            return;
        }

        if let Some(rest) = body.strip_prefix("FULL_ENTITY - ") {
            let Some((head, card)) = rest.rsplit_once(" CardID=") else { return };
            let id = if let Some(n) = head.strip_prefix("Creating ID=") {
                n.parse().ok()
            } else {
                head.strip_prefix("Updating ").and_then(|r| self.resolve(r))
            };
            let Some(id) = id else { return };
            let g = self.game.as_mut().unwrap();
            let e = g.entities.entry(id).or_default();
            e.id = id;
            e.card_id = card.trim().to_string();
            self.current = Some(id);
            self.current_kind = Some("full");
            return;
        }

        for (prefix, kind) in [("SHOW_ENTITY - Updating Entity=", "show"), ("CHANGE_ENTITY - Updating Entity=", "change")] {
            if let Some(rest) = body.strip_prefix(prefix) {
                let Some((r, card)) = rest.rsplit_once(" CardID=") else { return };
                let Some(id) = self.resolve(r) else { return };
                let g = self.game.as_mut().unwrap();
                let e = g.entities.entry(id).or_default();
                e.id = id;
                e.card_id = card.trim().to_string();
                self.current = Some(id);
                self.current_kind = Some(kind);
                self.pending = Some(Vec::new());
                return;
            }
        }

        if let Some(rest) = body.strip_prefix("HIDE_ENTITY - Entity=") {
            let Some(ti) = rest.rfind(" tag=") else { return };
            let Some(id) = self.resolve(&rest[..ti]) else { return };
            let Some((tag, val)) = rest[ti + 5..].split_once(" value=") else { return };
            let val = Val::parse(val.trim());
            let g = self.game.as_mut().unwrap();
            let e = g.entities.entry(id).or_default();
            let old = e.tags.insert(tag.to_string(), val.clone());
            l.on_tag(g, id, tag, old.as_ref(), &val);
            return;
        }

        if let Some(rest) = body.strip_prefix("BLOCK_START BlockType=") {
            let (bt, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            let ent = rest
                .strip_prefix("Entity=")
                .and_then(|r| r.split_once(" EffectCardId=").map(|(e, _)| e))
                .and_then(|r| self.resolve(r));
            let target = rest
                .split_once(" Target=")
                .map(|(_, t)| t.split_once(" SubOption=").map_or(t, |(t, _)| t))
                .filter(|t| *t != "0")
                .and_then(|t| self.resolve(t));
            l.on_block_start(self.game.as_ref().unwrap(), bt, ent, target);
            return;
        }

        if body.starts_with("BLOCK_END") {
            l.on_block_end(self.game.as_ref().unwrap());
        }
    }
}
