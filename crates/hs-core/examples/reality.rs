//! Extrait des vrais journaux ce qui sert à caler le labo : boards vus par tour (les miens et
//! ceux des adversaires), niveau et PV de tout le lobby à chaque combat.
//! cargo run --release --example reality -- <cards.json> <sortie.json> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::bg::{BgEvent, BgTracker, MinionView};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};
use serde_json::json;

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

fn row(game: usize, duo: bool, round: i64, who: &str, tier: i64, b: &[MinionView]) -> serde_json::Value {
    let stats: i32 = b.iter().map(|m| m.atk + m.hp).sum();
    json!({ "game": game, "duo": duo, "round": round, "who": who, "tier": tier, "size": b.len(), "stats": stats,
            "avg": if b.is_empty() { 0.0 } else { stats as f64 / b.len() as f64 },
            "golden": b.iter().filter(|m| m.golden).count() })
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = Arc::new(RwLock::new(CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap()));
    let (mut boards, mut lobby, mut places) = (Vec::new(), Vec::new(), Vec::new());
    let mut game = 0;
    for path in &a[2..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let mut seen_game = None;
        for line in text.lines() {
            p.feed(line, &mut l);
            let (Some(t), Some(g)) = (l.0.as_mut(), p.game.as_ref()) else { continue };
            t.tick_with(g);
            let duo = g.game_type.contains("DUO");
            for ev in std::mem::take(&mut t.events) {
                match ev {
                    BgEvent::CombatStart(s) => {
                        if seen_game != Some(l_id(&s)) {
                            game += 1;
                            seen_game = Some(l_id(&s));
                        }
                        let st = t.state(g);
                        boards.push(row(game, duo, s.turn, "moi", s.me.as_ref().map_or(0, |h| h.tier), &s.my_board));
                        if !s.opp_board.is_empty() {
                            boards.push(row(game, duo, s.turn, "adversaire", s.opponent.as_ref().map_or(0, |h| h.tier), &s.opp_board));
                        }
                        if let Some(d) = &s.duo {
                            for f in d.theirs.iter().skip(1).filter(|f| !f.board.is_empty()) {
                                boards.push(row(game, duo, s.turn, "adversaire", f.hero.as_ref().map_or(0, |h| h.tier), &f.board));
                            }
                        }
                        for h in &st.leaderboard {
                            lobby.push(json!({ "game": game, "duo": duo, "round": s.turn, "pid": h.player_id, "tier": h.tier,
                                               "hp": h.hp, "dead": h.dead, "place": h.place }));
                        }
                    }
                    BgEvent::GameEnd { place } => {
                        places.push(json!({ "game": game, "duo": duo, "place": place }));
                    }
                    _ => {}
                }
            }
        }
    }
    eprintln!("{} boards, {} lignes de lobby, {} classements", boards.len(), lobby.len(), places.len());
    std::fs::write(&a[1], serde_json::to_string(&json!({ "boards": boards, "lobby": lobby, "places": places })).unwrap()).unwrap();
}

/// Identifiant de partie : le héros du joueur (change d'une partie à l'autre dans un même journal).
fn l_id(s: &hs_core::bg::CombatSnapshot) -> String {
    s.me.as_ref().map_or(String::new(), |h| h.card_id.clone())
}
