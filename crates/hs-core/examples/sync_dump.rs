//! Vérifie la synchro sur un vrai journal : héros, découvertes, attaques, lobby, résultats.
//! cargo run --release --example sync_dump -- <cards.json> <Power.log>
use std::sync::{Arc, RwLock};

use hs_core::bg::{BgEvent, BgTracker};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};

struct L(Option<BgTracker>, Arc<RwLock<CardDb>>);
impl Listener for L {
    fn on_game_start(&mut self, g: &Game) {
        let mut t = BgTracker::new(self.1.clone());
        t.on_game_start(g);
        println!("=== partie {}", g.game_type);
        self.0 = Some(t);
    }
    fn on_entity(&mut self, g: &Game, id: u32) { if let Some(t) = self.0.as_mut() { t.on_entity(g, id) } }
    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, o: Option<&Val>, n: &Val) { if let Some(t) = self.0.as_mut() { t.on_tag(g, id, tag, o, n) } }
    fn on_block_start(&mut self, g: &Game, b: &str, e: Option<u32>, x: Option<u32>) { if let Some(t) = self.0.as_mut() { t.on_block_start(g, b, e, x) } }
    fn on_block_end(&mut self, g: &Game) { if let Some(t) = self.0.as_mut() { t.on_block_end(g) } }
    fn on_choices(&mut self, g: &Game, c: &Choice) { if let Some(t) = self.0.as_mut() { t.on_choices(g, c) } }
    fn on_chosen(&mut self, g: &Game, id: u32, c: &[String]) { if let Some(t) = self.0.as_mut() { t.on_chosen(g, id, c) } }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = Arc::new(RwLock::new(CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap()));
    let mut l = L(None, db);
    let mut p = Parser::new();
    let text = String::from_utf8_lossy(&std::fs::read(&a[1]).unwrap()).to_string();
    for line in text.lines() {
        p.feed(line, &mut l);
        let Some(t) = l.0.as_mut() else { continue };
        if let Some(g) = p.game.as_ref() { t.tick_with(g); }
        for ev in std::mem::take(&mut t.events) {
            match ev {
                BgEvent::HeroOptions(h) => println!("héros proposés : {:?}", h.options.iter().map(|o| &o.name).collect::<Vec<_>>()),
                BgEvent::HeroChosen(h) => println!("héros choisi : {:?}", h.chosen),
                BgEvent::DiscoverChosen(d) => println!("  T{} découverte via {} ({}) : {:?} -> {:?}", d.turn, d.source_name, d.source, d.names, d.chosen),
                BgEvent::TurnRecorded(r) => println!("T{} {:?} {} dégâts, {} attaques, lobby {} joueurs, {} découvertes",
                    r.turn, r.outcome.as_ref().map(|o| o.result.clone()), r.outcome.as_ref().map_or(0, |o| o.damage), r.attacks.len(), r.lobby.len(), r.discovers.len()),
                BgEvent::GameEnd { place } => println!("fin : place {place:?}"),
                _ => {}
            }
        }
    }
}
