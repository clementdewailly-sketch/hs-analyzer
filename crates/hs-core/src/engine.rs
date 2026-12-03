//! Assemblage : parser -> tracker du mode de jeu -> plugins -> conseils.

use std::sync::{Arc, RwLock};

use serde::Serialize;

use crate::ai::SharedBrain;
use crate::bg::{BgEvent, BgState, BgTracker};
use crate::carddb::CardDb;
use crate::plugins::{self, Advice, AdviceStore, Ctx, Plugin};
use crate::powerlog::{Choice, Game, Listener, Parser, Val};
use crate::sim::Effects;

/// Aiguille chaque partie vers le tracker de son mode.
struct Router {
    cards: Arc<RwLock<CardDb>>,
    bg: Option<BgTracker>,
    unsupported: Option<String>,
}

impl Listener for Router {
    fn on_game_start(&mut self, g: &Game) {
        if BgTracker::is_bg(&g.game_type) {
            let mut t = BgTracker::new(self.cards.clone());
            t.on_game_start(g);
            self.bg = Some(t);
            self.unsupported = None;
        } else {
            self.bg = None;
            self.unsupported = Some(g.game_type.clone());
        }
    }
    fn on_entity(&mut self, g: &Game, id: u32) {
        if let Some(t) = self.bg.as_mut() {
            t.on_entity(g, id)
        }
    }
    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, old: Option<&Val>, new: &Val) {
        if let Some(t) = self.bg.as_mut() {
            t.on_tag(g, id, tag, old, new)
        }
    }
    fn on_block_start(&mut self, g: &Game, bt: &str, e: Option<u32>, target: Option<u32>) {
        if let Some(t) = self.bg.as_mut() {
            t.on_block_start(g, bt, e, target)
        }
    }
    fn on_block_end(&mut self, g: &Game) {
        if let Some(t) = self.bg.as_mut() {
            t.on_block_end(g)
        }
    }
    fn on_choices(&mut self, g: &Game, c: &Choice) {
        if let Some(t) = self.bg.as_mut() {
            t.on_choices(g, c)
        }
    }
    fn on_chosen(&mut self, g: &Game, id: u32, cards: &[String]) {
        if let Some(t) = self.bg.as_mut() {
            t.on_chosen(g, id, cards)
        }
    }
}

#[derive(Serialize)]
pub struct Payload {
    pub status: String,
    /// "battlegrounds", "unsupported" ou "idle"
    pub mode: String,
    pub game_type: Option<String>,
    pub state: Option<BgState>,
    pub advice: Vec<Advice>,
    /// Résumé de l'IA locale
    pub ai: Option<serde_json::Value>,
}

pub struct Engine {
    parser: Parser,
    router: Router,
    plugins: Vec<Box<dyn Plugin>>,
    advice: AdviceStore,
    pub fx: Arc<RwLock<Effects>>,
    pub status: String,
    dirty: bool,
    record_dir: Option<std::path::PathBuf>,
    brain: Option<SharedBrain>,
}

impl Engine {
    pub fn new(cards: Arc<RwLock<CardDb>>) -> Self {
        Engine {
            parser: Parser::new(),
            router: Router { cards, bg: None, unsupported: None },
            plugins: plugins::all(),
            advice: AdviceStore::new(),
            fx: Arc::new(RwLock::new(Effects::new())),
            status: "Démarrage…".into(),
            dirty: true,
            record_dir: None,
            brain: None,
        }
    }

    /// Branche l'IA locale (après les autres plugins : elle lit leurs conseils).
    pub fn attach_ai(&mut self, brain: SharedBrain) {
        self.plugins.push(Box::new(plugins::ai::Ai::new(brain.clone())));
        self.brain = Some(brain);
    }

    /// Moteur d'apprentissage : rejoue d'anciens journaux pour l'IA, sans taverne ni enregistrement.
    pub fn learner(cards: Arc<RwLock<CardDb>>, brain: SharedBrain) -> Self {
        let mut e = Engine::new(cards);
        e.plugins = vec![Box::new(plugins::combat_sim::CombatSim::new(800)), Box::new(plugins::ai::Ai::learner(brain))];
        e
    }

    /// Active l'enregistrement des parties dans ce dossier.
    pub fn set_record_dir(&mut self, dir: std::path::PathBuf) {
        self.record_dir = Some(dir);
    }

    /// Met à jour les infos du simulateur issues de la base de cartes.
    pub fn on_cards_loaded(&mut self, db: &CardDb) {
        let mut fx = self.fx.write().unwrap_or_else(|e| e.into_inner());
        fx.load_cards(&db.golden_to_base, db.sim_cards());
        fx.load_texts(db.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
        crate::bg::cardtext::load(db, &fx);
        self.dirty = true;
    }

    /// Nouvelle session de log (Hearthstone redémarré) : on repart de zéro.
    pub fn reset(&mut self) {
        self.parser = Parser::new();
        self.router.bg = None;
        self.router.unsupported = None;
        self.advice.clear();
        self.dirty = true;
    }

    pub fn feed<S: AsRef<str>>(&mut self, lines: &[S], live: bool) {
        for l in lines {
            self.parser.feed(l.as_ref(), &mut self.router);
            // On distribue au fil de l'eau pour que les instantanés de combat soient exacts.
            if self.router.bg.as_ref().is_some_and(|t| !t.events.is_empty()) {
                self.dispatch(live);
            }
        }
        self.dispatch(live);
    }

    /// Le log est calme : publication des changements stabilisés.
    pub fn idle(&mut self, live: bool) {
        self.parser.flush(&mut self.router);
        if let (Some(t), Some(g)) = (self.router.bg.as_mut(), self.parser.game.as_ref()) {
            t.tick_with(g);
        }
        self.dispatch(live);
    }

    /// Fin du rattrapage : l'état courant est republié en direct (conseils de la taverne,
    /// aperçu du prochain combat) sans attendre la prochaine action du joueur.
    pub fn go_live(&mut self) {
        if let Some(t) = self.router.bg.as_mut() {
            t.touch();
        }
        self.idle(true);
    }

    fn dispatch(&mut self, live: bool) {
        let Some(t) = self.router.bg.as_mut() else { return };
        let events: Vec<BgEvent> = std::mem::take(&mut t.events);
        let Some(game) = self.parser.game.as_ref() else { return };
        let fx = self.fx.read().unwrap_or_else(|e| e.into_inner());
        for ev in &events {
            match ev {
                BgEvent::GameStart => self.advice.clear(),
                BgEvent::BoardChanged | BgEvent::NextOpponent | BgEvent::ShopStart { .. } | BgEvent::TavernChanged => {}
                _ => self.dirty = true,
            }
            let tracker = self.router.bg.as_ref().unwrap();
            let mut ctx = Ctx { game, tracker, fx: &fx, fx_shared: &self.fx, live, record_dir: self.record_dir.as_deref(), advice: &mut self.advice };
            for p in self.plugins.iter_mut() {
                p.on_event(ev, &mut ctx);
            }
        }
        if !events.is_empty() {
            self.dirty = true;
        }
    }

    /// Récupère les calculs terminés en arrière-plan (à appeler souvent, c'est léger).
    pub fn poll(&mut self) {
        let (Some(tracker), Some(game)) = (self.router.bg.as_ref(), self.parser.game.as_ref()) else { return };
        let fx = self.fx.read().unwrap_or_else(|e| e.into_inner());
        let mut ctx = Ctx { game, tracker, fx: &fx, fx_shared: &self.fx, live: true, record_dir: self.record_dir.as_deref(), advice: &mut self.advice };
        let mut changed = false;
        for p in self.plugins.iter_mut() {
            changed |= p.poll(&mut ctx);
        }
        self.dirty |= changed;
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.dirty = true;
    }

    /// Vrai (une seule fois) si l'interface doit être rafraîchie.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    pub fn payload(&self) -> Payload {
        let state = match (&self.router.bg, &self.parser.game) {
            (Some(t), Some(g)) => Some(t.state(g)),
            _ => None,
        };
        let mode = if state.is_some() {
            "battlegrounds"
        } else if self.router.unsupported.is_some() {
            "unsupported"
        } else {
            "idle"
        };
        let mut advice: Vec<Advice> = self.advice.values().cloned().collect();
        advice.sort_by_key(|a| a.ts);
        Payload {
            status: self.status.clone(),
            mode: mode.into(),
            game_type: self.router.unsupported.clone(),
            state,
            advice,
            ai: self.brain.as_ref().map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).summary()),
        }
    }

    pub fn plugin_names(&self) -> Vec<(&'static str, &'static str)> {
        self.plugins.iter().map(|p| (p.name(), p.title())).collect()
    }
}
