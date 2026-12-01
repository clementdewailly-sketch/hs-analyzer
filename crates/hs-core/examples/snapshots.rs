//! Rejoue un Power.log et écrit des payloads réels pour tester l'interface :
//! shop_<tour>.json (avec le plan), combat_<tour>.json, over.json.
//! cargo run --release --example snapshots -- <cards.json> <Power.log> <dossier>
use std::sync::{Arc, RwLock};

use hs_core::carddb::CardDb;
use hs_core::engine::Engine;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&args[0]).unwrap()).unwrap();
    let out = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out).unwrap();
    let cards = Arc::new(RwLock::new(CardDb::from_json(&std::fs::read(&args[0]).unwrap()).unwrap()));
    let mut eng = Engine::new(cards);
    eng.on_cards_loaded(&db);
    let text = String::from_utf8_lossy(&std::fs::read(&args[1]).unwrap()).to_string();
    let lines: Vec<&str> = text.lines().collect();
    let mut last_odds = 0;
    let write = |name: String, eng: &Engine| std::fs::write(out.join(name), serde_json::to_string(&eng.payload()).unwrap()).unwrap();
    for chunk in lines.chunks(200) {
        eng.feed(chunk, true);
        eng.idle(true);
        let p = eng.payload();
        let Some(st) = p.state.as_ref() else { continue };
        let odds = p.advice.iter().find(|a| a.key == "odds").map_or(0, |a| a.ts);
        if st.phase == "shop" && odds != last_odds {
            last_odds = odds;
            let t = std::time::Instant::now();
            while t.elapsed().as_secs() < 5 {
                eng.poll();
                if eng.payload().advice.iter().any(|a| a.key == "plan" && a.ts >= odds) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if st.tavern.as_ref().map_or(0, |t| t.offers.len()) >= 3 {
                write(format!("shop_{}.json", st.turn), &eng);
            }
        }
        if st.phase == "combat" && p.advice.iter().any(|a| a.key == "combat" && a.data["turn"] == st.turn) {
            let f = out.join(format!("combat_{}.json", st.turn));
            if !f.exists() {
                write(format!("combat_{}.json", st.turn), &eng);
            }
        }
    }
    write("over.json".into(), &eng);
}
