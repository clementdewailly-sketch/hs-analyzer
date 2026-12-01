//! Fait apprendre l'IA locale sur des journaux, puis affiche son rapport.
//! cargo run --release --example learn -- <cards.json> <dossier ia> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::ai::Brain;
use hs_core::carddb::CardDb;
use hs_core::engine::Engine;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let brain = Brain::shared(std::path::Path::new(&a[1]));
    for path in &a[2..] {
        let t0 = std::time::Instant::now();
        let cards = Arc::new(RwLock::new(CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap()));
        let mut eng = Engine::learner(cards, brain.clone());
        eng.on_cards_loaded(&db);
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let lines: Vec<&str> = text.lines().collect();
        for chunk in lines.chunks(2000) {
            eng.feed(chunk, true);
            eng.idle(true);
        }
        let mut b = brain.lock().unwrap();
        b.processed_logs.insert(path.clone());
        eprintln!("{path} : {} combats appris au total ({:.1} s)", b.combats, t0.elapsed().as_secs_f64());
    }
    let b = brain.lock().unwrap();
    b.save();
    println!("{}", b.report());
}
