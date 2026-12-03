//! Extrait des vrais journaux tout ce que l'on sait du lobby à chaque combat (niveau, triples,
//! PV, place de chaque joueur), les boards réellement vus (les miens et ceux des adversaires)
//! et la projection que l'app aurait faite. Sert à construire et vérifier le modèle du lobby.
//! cargo run --release --example lobby_data -- <cards.json> <cerveau.json|-> <sortie.jsonl> <Power.log>...
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use hs_core::bg::pool::{Odds, Pool};
use hs_core::bg::projection::{self, Now};
use hs_core::bg::{BgEvent, BgTracker, KnownBoard, MinionView};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};
use hs_core::sim::Effects;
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

fn board(b: &[MinionView]) -> serde_json::Value {
    let stats: i32 = b.iter().map(|m| m.atk + m.hp).sum();
    let mut races: HashMap<String, u32> = HashMap::new();
    for m in b {
        for r in &m.races {
            *races.entry(r.clone()).or_default() += 1;
        }
    }
    json!({ "size": b.len(), "stats": stats, "golden": b.iter().filter(|m| m.golden).count(),
            "tiers": b.iter().map(|m| m.tier).sum::<i32>(), "races": races,
            "cards": b.iter().map(|m| (m.card_id.clone(), m.atk, m.hp)).collect::<Vec<_>>() })
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cdb = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&cdb.golden_to_base, cdb.sim_cards());
    let pool = Pool::from_effects(&fx);
    if a[1] != "-" {
        let brain: serde_json::Value = serde_json::from_slice(&std::fs::read(&a[1]).unwrap()).unwrap();
        if let Ok(g) = serde_json::from_value(brain["growth"].clone()) {
            projection::set_growth(g);
        }
    }
    let db = Arc::new(RwLock::new(cdb));
    let mut out = String::new();
    let mut game = 0;
    for path in &a[3..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let mut me_id = String::new();
        let mut seen: HashMap<i64, KnownBoard> = HashMap::new();
        for line in text.lines() {
            p.feed(line, &mut l);
            let (Some(t), Some(g)) = (l.0.as_mut(), p.game.as_ref()) else { continue };
            t.tick_with(g);
            let duo = g.game_type.contains("DUO");
            for ev in std::mem::take(&mut t.events) {
                match ev {
                    BgEvent::CombatStart(s) => {
                        let mine = s.me.as_ref().map_or(String::new(), |h| h.card_id.clone());
                        if mine != me_id {
                            game += 1;
                            me_id = mine;
                            seen.clear();
                        }
                        let st = t.state(g);
                        for h in &st.leaderboard {
                            out += &json!({ "kind": "lobby", "game": game, "duo": duo, "round": s.turn, "pid": h.player_id, "hero": h.card_id,
                                            "tier": h.tier, "triples": h.triples, "hp": h.hp, "place": h.place, "dead": h.dead,
                                            "me": Some(h.player_id) == st.me.as_ref().map(|m| m.player_id) })
                                .to_string();
                            out.push('\n');
                        }
                        let me = s.me.as_ref();
                        out += &json!({ "kind": "mine", "game": game, "duo": duo, "round": s.turn, "pid": me.map(|h| h.player_id),
                                        "tier": me.map(|h| h.tier), "triples": me.map(|h| h.triples), "board": board(&s.my_board) })
                            .to_string();
                        out.push('\n');
                        let Some(opp) = s.opponent.as_ref() else { continue };
                        if s.opp_board.is_empty() {
                            continue;
                        }
                        // Ce que l'app aurait projeté avec le dernier board vu de cet adversaire
                        let proj = seen.get(&opp.player_id).map(|kb| {
                            let odds = Odds::new(&pool, t.lobby_races(), &Default::default());
                            let now = Now::of(s.turn, opp, &s.lobby);
                            let sc = projection::project(kb, &now, &odds, &pool, &fx, s.turn as u64 * 131 + opp.player_id as u64);
                            json!({ "from": kb.turn, "seen": board(&kb.board), "tier_then": kb.tier, "triples_then": kb.triples,
                                    "scen": sc.iter().map(|x| x.stats()).collect::<Vec<_>>() })
                        });
                        out += &json!({ "kind": "fight", "game": game, "duo": duo, "round": s.turn, "pid": opp.player_id, "hero": opp.card_id,
                                        "tier": opp.tier, "triples": opp.triples, "hp": opp.hp, "streak": opp.streak,
                                        "board": board(&s.opp_board), "proj": proj })
                            .to_string();
                        out.push('\n');
                        seen.insert(opp.player_id, KnownBoard {
                            turn: s.turn,
                            board: s.opp_board.clone(),
                            hero_power: None,
                            gem_bonus: (0, 0),
                            tier: opp.tier,
                            triples: opp.triples,
                            deity: None,
                        });
                    }
                    BgEvent::GameEnd { place } => {
                        out += &json!({ "kind": "end", "game": game, "duo": duo, "place": place }).to_string();
                        out.push('\n');
                    }
                    _ => {}
                }
            }
        }
    }
    std::fs::write(&a[2], out).unwrap();
}
