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
        if let Ok(d) = std::env::var("RECORD") {
            eng.set_record_dir(d.into());
        }
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let lines: Vec<&str> = text.lines().collect();
        let t0 = std::time::Instant::now();
        let mut last_combat_ts = 0;
        let mut last_acc_ts = 0;
        let (mut n, mut hits) = (0, 0);
        let mut last_odds_ts = 0;
        let mut last_disc = String::new();
        let mut last_syn = 0;
        let show_plans = std::env::var("PLAN").is_ok();
        for chunk in lines.chunks(200) {
            eng.feed(chunk, true);
            eng.idle(true);
            if show_plans {
                // Découverte en attente : on attend son conseil
                let pending = eng.payload().state.and_then(|s| s.discover).filter(|d| d.chosen.is_none()).map(|d| format!("{}{:?}", d.turn, d.options));
                if let Some(k) = pending.filter(|k| *k != last_disc) {
                    last_disc = k;
                    let t = std::time::Instant::now();
                    while t.elapsed().as_secs() < 30 {
                        eng.poll();
                        if let Some(a) = eng.payload().advice.iter().find(|a| a.key == "discover") {
                            println!("  [{}] {} ({:.0} ms)", a.title, a.text, a.data["advice"]["micros"].as_f64().unwrap_or(0.0) / 1000.0);
                            for p in a.data["advice"]["ranked"].as_array().into_iter().flatten().take(4) {
                                println!("      {:<50} coût {} delta {:+6.2} win {:3.0}%", p["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap_or("")).collect::<Vec<_>>().join(" + "), p["cost"], p["delta"].as_f64().unwrap_or(0.0), p["win"].as_f64().unwrap_or(0.0) * 100.0);
                            }
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
                if let Some(a) = eng.payload().advice.iter().find(|a| a.key == "synergy" && a.ts != last_syn) {
                    last_syn = a.ts;
                    let b = &a.data["board"];
                    println!("  [Synergies T{}] {} | victoire {:.0} %, handicap x{:.2}, effets {:+.0}, synergie {:.0} %, {} combats, {:.0} ms", b["turn"], a.text, b["value"].as_f64().unwrap_or(0.0) * 100.0, b["handicap"].as_f64().unwrap_or(1.0), b["effects"].as_f64().unwrap_or(0.0) * 100.0, b["synergy"].as_f64().unwrap_or(0.0) * 100.0, b["combats"], b["micros"].as_f64().unwrap_or(0.0) / 1000.0);
                    let c: Vec<String> = b["cards"].as_array().into_iter().flatten().map(|c| format!("{} {:+.0}/txt {:+.0}", c["name"].as_str().unwrap_or(""), c["share"].as_f64().unwrap_or(0.0) * 100.0, c["effect"].as_f64().unwrap_or(0.0) * 100.0)).collect();
                    println!("      utilité : {}", c.join(" | "));
                    for o in b["offers"].as_array().into_iter().flatten() {
                        println!("      offre {} : texte {:+.0} pts{}", o["name"].as_str().unwrap_or(""), o["effect"].as_f64().unwrap_or(0.0) * 100.0, o["partner"].as_array().map_or(String::new(), |p| format!(" (avec {} {:+.0})", p[0].as_str().unwrap_or(""), p[1].as_f64().unwrap_or(0.0) * 100.0)));
                    }
                    for p in b["pairs"].as_array().into_iter().flatten().chain(b["trios"].as_array().into_iter().flatten()) {
                        println!("      {} : {:+.1}", p["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap_or("")).collect::<Vec<_>>().join(" + "), p["value"].as_f64().unwrap_or(0.0) * 100.0);
                    }
                }
                let odds_ts = eng.payload().advice.iter().find(|a| a.key == "odds").map_or(0, |a| a.ts);
                if odds_ts != last_odds_ts {
                    last_odds_ts = odds_ts;
                    let t = std::time::Instant::now();
                    while t.elapsed().as_secs() < 5 {
                        eng.poll();
                        if let Some(a) = eng.payload().advice.iter().find(|a| a.key == "plan" && a.ts >= odds_ts) {
                            let r = &a.data["rec"];
                            println!("  [{}] {} | {} plans eval, {} combats, {:.0} ms", a.title, a.text, r["alternatives"].as_array().map_or(0, |v| v.len()), r["combats"], r["micros"].as_f64().unwrap_or(0.0) / 1000.0);
                            for o in r["offers"].as_array().into_iter().flatten() {
                                println!("      {:<28} delta {:+6.2}  win {:+5.0}%  compo {:+5.2} {}{}{}", o["name"].as_str().unwrap_or(""), o["delta"].as_f64().unwrap_or(0.0), o["win_delta"].as_f64().unwrap_or(0.0) * 100.0, o["arch"].as_f64().unwrap_or(0.0), o["comp"].as_str().unwrap_or(""), if o["triple"].as_bool() == Some(true) { " TRIPLE" } else { "" }, if o["in_best"].as_bool() == Some(true) { " *" } else { "" });
                            }
                            for d in r["best"]["directions"].as_array().into_iter().flatten() {
                                println!("      -> {} (avancement {:.1}, {:.0} %) a {:?} manque {:?}", d["name"].as_str().unwrap_or(""), d["fit"].as_f64().unwrap_or(0.0), d["progress"].as_f64().unwrap_or(0.0) * 100.0, d["have"], d["missing"].as_array().map(|m| m.iter().take(4).map(|x| x[0].as_str().unwrap_or("").to_string()).collect::<Vec<_>>()));
                            }
                            if !r["shop"].is_null() {
                                println!("      TAVERNE : {} ({}) maintenant {:.2} relance {:.2} pièce {:.0}%", r["shop"]["kind"], r["shop"]["why"], r["shop"]["now"].as_f64().unwrap_or(0.0), r["shop"]["reroll"].as_f64().unwrap_or(0.0), r["shop"]["p_piece"].as_f64().unwrap_or(0.0) * 100.0);
                            }
                            if let Ok(dump) = std::env::var("DUMP") {
                                // DUMP=<tour>:<fichier> : payload complet pour tester l'interface
                                let (t, f) = dump.split_once(':').unwrap_or(("0", "payload.json"));
                                let full = eng.payload().state.and_then(|s| s.tavern).map_or(0, |t| t.offers.len()) >= 4;
                                if r["turn"].as_i64() == t.parse().ok() && full && !std::path::Path::new(f).exists() {
                                    std::fs::write(f, serde_json::to_string(&eng.payload()).unwrap()).unwrap();
                                }
                            }
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            }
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
