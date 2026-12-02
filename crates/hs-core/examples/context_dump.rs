//! Affiche le contexte donné à Bob au premier recrutement d'un tour donné (avec le plan).
//! cargo run --release --example context_dump -- <cards.json> <Power.log> <tour> [partie]
use std::sync::{Arc, RwLock};
use hs_core::carddb::CardDb;
use hs_core::engine::Engine;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let turn: i64 = a[2].parse().unwrap();
    let want_game: usize = a.get(3).map_or(0, |g| g.parse().unwrap());
    let mut eng = Engine::new(Arc::new(RwLock::new(CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap())));
    eng.on_cards_loaded(&db);
    eng.attach_ai(hs_core::ai::Brain::shared(std::path::Path::new("/tmp/ia_ctx")));
    let text = String::from_utf8_lossy(&std::fs::read(&a[1]).unwrap()).to_string();
    let mut game = 0;
    for chunk in text.lines().collect::<Vec<_>>().chunks(300) {
        if chunk.iter().any(|l| l.contains("GameState.DebugPrintPower() - CREATE_GAME")) { game += 1; }
        eng.feed(chunk, true);
        eng.idle(true);
        if game != want_game + 1 { continue; }
        let p = eng.payload();
        // Chaque tour de recrutement attend son plan, comme en vrai partie (pour le débrief)
        if let Some(t) = p.state.as_ref().filter(|s| s.phase == "shop" && s.turn < turn && s.tavern.as_ref().is_some_and(|t| t.offers.len() >= 3)).map(|s| s.turn) {
            for _ in 0..300 {
                eng.poll();
                if eng.payload().advice.iter().any(|a| a.key == "plan" && a.data["rec"]["turn"] == t) { break; }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let ready = p.state.as_ref().is_some_and(|s| s.phase == "shop" && s.turn == turn && s.tavern.as_ref().is_some_and(|t| t.offers.len() >= 3));
        if ready {
            for _ in 0..300 { eng.poll(); if eng.payload().advice.iter().any(|a| a.key == "plan") { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
            let p = eng.payload();
            if std::env::var("QUICK").is_ok() {
                for (id, q) in hs_core::ai::quick::QUESTIONS {
                    println!("« {q} »\n  {}\n", hs_core::ai::quick::answer(id, &p));
                }
            } else {
                println!("{}", hs_core::ai::context::game_context(&p));
            }
            return;
        }
    }
}
