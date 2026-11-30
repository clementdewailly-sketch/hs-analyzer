use hs_core::powerlog::*;
struct L;
impl Listener for L {
    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, _o: Option<&Val>, n: &Val) {
        if id == g.game_entity_id && tag == "TURN" {
            for e in g.entities.values().filter(|e| e.int("PLAYER_ID") == 3 && e.cardtype() == "HERO") { println!("   hero pid3: key? id {} card {} place {} combat {}", e.id, e.card_id, e.int("PLAYER_LEADERBOARD_PLACE"), e.int("BACON_COMBAT_PHASE_HERO")); }
            let e = g.get(100);
            println!("TURN {:?} e100: {:?}", n, e.map(|e| (e.cardtype().to_string(), e.int("PLAYER_ID"), e.int("PLAYER_LEADERBOARD_PLACE"), e.int("HEALTH"), e.int("ARMOR"), e.tags.len())));
        }
    }
}
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
    let mut p = Parser::new(); let mut l = L;
    for line in text.lines() { p.feed(line, &mut l); }
}
