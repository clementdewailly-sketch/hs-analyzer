//! Sonde 3 : stats des copies mises de côté au moment de l'instantané (bascule du héros adverse).
use hs_core::powerlog::{Game, Listener, Parser, Val};
struct L { turn: i64, first: u32, armed: bool, done: bool }
impl Listener for L {
    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, _o: Option<&Val>, n: &Val) {
        if id == g.game_entity_id && tag == "TURN" {
            if let Val::Int(t) = n { self.turn = *t; self.first = g.entities.keys().copied().max().unwrap_or(0); self.armed = false; self.done = false; }
        }
        if tag == "HERO_ENTITY" && self.turn % 2 == 0 && g.get(id).is_some_and(|e| e.controller() != g.local_pid.unwrap_or(-1) || true) {
            if let Val::Int(h) = n { if g.get(*h as u32).is_some_and(|h| !h.card_id.starts_with("TB_BaconShopBob")) && Some(g.get(id).map_or(0, |e| e.int("PLAYER_ID"))) != g.local_pid { self.armed = true; } }
        }
    }
    fn on_block_start(&mut self, g: &Game, _bt: &str, _e: Option<u32>, _t: Option<u32>) {
        if self.armed && !self.done && (self.turn == 8 || self.turn == 10) {
            self.done = true;
            let local = g.local_pid.unwrap_or(0);
            let mut v: Vec<_> = g.entities.values().filter(|e| e.id > self.first && e.zone() == "SETASIDE" && e.controller() == local && matches!(e.cardtype(), "MINION" | "HERO")).collect();
            v.sort_by_key(|e| e.id);
            println!("T{} instantané :", self.turn);
            for e in v { println!("   {} {} {} pid{} {}/{}", e.id, e.cardtype(), e.card_id, e.int("PLAYER_ID"), e.int("ATK"), e.int("HEALTH") - e.int("DAMAGE")); }
            let mut b: Vec<_> = g.entities.values().filter(|e| e.zone() == "PLAY" && e.controller() == local && e.cardtype() == "MINION").collect();
            b.sort_by_key(|e| e.int("ZONE_POSITION"));
            println!("   PLAY local : {:?}", b.iter().map(|e| format!("{} {}/{}", e.card_id, e.int("ATK"), e.int("HEALTH"))).collect::<Vec<_>>());
        }
    }
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let text = String::from_utf8_lossy(&std::fs::read(&a[0]).unwrap()).to_string();
    let mut p = Parser::new();
    let mut l = L { turn: 0, first: 0, armed: false, done: false };
    let mut games = 0;
    for line in text.lines() {
        if line.contains("GameState.DebugPrintPower() - CREATE_GAME") { games += 1; if games > 1 { break; } }
        p.feed(line, &mut l);
    }
}
