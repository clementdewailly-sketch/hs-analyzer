//! Ce que fait chaque carte pendant le recrutement, mesuré dans de vrais journaux.
//! cargo run --release --example tavern_fx -- <cards.json> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::bg::tavernfx;
use hs_core::bg::{BgEvent, BgTracker};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};

struct L(Option<BgTracker>, Arc<RwLock<CardDb>>);
impl Listener for L {
    fn on_game_start(&mut self, g: &Game) {
        let mut t = BgTracker::new(self.1.clone());
        t.on_game_start(g);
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
    let mut table = tavernfx::Table::default();
    for path in &a[1..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        for line in text.lines() {
            p.feed(line, &mut l);
            let (Some(t), Some(g)) = (l.0.as_mut(), p.game.as_ref()) else { continue };
            t.tick_with(g);
            for ev in std::mem::take(&mut t.events) {
                if let BgEvent::TavernEffect(o) = ev {
                    table.observe(&o);
                }
            }
        }
    }
    let mut v: Vec<(&String, &tavernfx::Stat)> = table.0.iter().collect();
    v.retain(|x| !x.1.summary().is_empty());
    v.sort_by(|a, b| b.1.n.cmp(&a.1.n));
    println!("{} cartes/façons de se déclencher", v.len());
    for (k, s) in v.iter().take(70) {
        println!("{:<34} {:<36} x{:<3} {}", k, s.name, s.n, s.summary());
    }
    std::fs::write("/tmp/tavernfx.json", serde_json::to_string(&table).unwrap()).unwrap();
}
