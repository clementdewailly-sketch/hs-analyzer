//! Rejoue un Power.log et affiche prédictions vs résultats.
//! cargo run --release --example replay -- <cards.json> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::carddb::CardDb;
use hs_core::engine::Engine;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&args[0]).unwrap()).unwrap();
    let cards = Arc::new(RwLock::new(CardDb::default()));
    for path in &args[1..] {
        *cards.write().unwrap() = CardDb::from_json(&std::fs::read(&args[0]).unwrap()).unwrap();
        let mut eng = Engine::new(cards.clone());
        eng.on_cards_loaded(&db);
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let lines: Vec<&str> = text.lines().collect();
        let t0 = std::time::Instant::now();
        let mut last_combat_ts = 0;
        let mut last_acc_ts = 0;
        let (mut n, mut hits) = (0, 0);
        for chunk in lines.chunks(200) {
            eng.feed(chunk, true);
            eng.idle(true);
            let p = eng.payload();
            for a in &p.advice {
                if a.key == "combat" && a.ts != last_combat_ts {
                    last_combat_ts = a.ts;
                    let s = &a.data["sim"];
                    println!("  T{:>2} {} vs {} | V{:>3.0} E{:>3.0} D{:>3.0} | {:.1} ms | {}", a.data["turn"],
                        a.data["my_board"].as_array().map_or(0, |b| b.len()), a.data["opp_board"].as_array().map_or(0, |b| b.len()),
                        s["win"].as_f64().unwrap()*100.0, s["tie"].as_f64().unwrap()*100.0, s["loss"].as_f64().unwrap()*100.0,
                        s["micros"].as_f64().unwrap()/1000.0, a.title);
                    if std::env::var("DEBUG").is_ok() {
                        for side in ["my_board", "opp_board"] {
                            let b: Vec<String> = a.data[side].as_array().unwrap().iter().map(|m| format!("{}({}) {}/{} t{} {}{}", m["name"].as_str().unwrap(), m["card_id"].as_str().unwrap(), m["atk"], m["hp"], m["tier"], if m["divine_shield"].as_bool().unwrap() {"DS "} else {""}, m["special"])).collect();
                            println!("      {side}: {b:?}");
                        }
                    }
                }
                if a.key == "accuracy" && a.ts != last_acc_ts {
                    last_acc_ts = a.ts;
                    n = a.data["n"].as_u64().unwrap(); hits = a.data["hits"].as_u64().unwrap();
                    println!("      -> {}", a.text);
                }
            }
        }
        let p = eng.payload();
        let st = p.state.as_ref();
        println!("{} | mode {} | {} combats, {}/{} bien prédits | tour {} | place {:?} | {:.0} ms",
            path.rsplit('/').nth(1).unwrap_or(path), p.mode, st.map_or(0, |s| s.history.len()), hits, n,
            st.map_or(0, |s| s.turn), st.and_then(|s| s.place), t0.elapsed().as_secs_f64()*1000.0);
        if let Some(s) = st {
            println!("   historique: {:?}", s.history.iter().map(|h| format!("{:?}{}", h.result, h.damage)).collect::<Vec<_>>());
            println!("   classement: {:?}", s.leaderboard.iter().map(|h| format!("{}:{}({}pv,t{})", h.place, h.name, h.hp, h.tier)).collect::<Vec<_>>());
        }
    }
}
