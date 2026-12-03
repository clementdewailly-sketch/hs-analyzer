//! Vérifie les projections des adversaires sur de vrais journaux : avant chaque combat contre un
//! adversaire déjà vu, on projette son board et on compare la victoire prédite au vrai résultat
//! (et à la prédiction faite avec son vrai board).
//! cargo run --release --example proj_check -- <cards.json> <cerveau.json|-> <params.json|-> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::bg::pool::{Odds, Pool};
use hs_core::bg::projection::{self, Now};
use hs_core::bg::{BgEvent, BgTracker, CombatSnapshot, Outcome};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};
use hs_core::sim::{simulate, Effects, Side};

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

fn side(s: &CombatSnapshot, mine: bool, fx: &Effects) -> Side {
    let (b, h, k) = if mine { (&s.my_board, &s.me, 0) } else { (&s.opp_board, &s.opponent, 1) };
    Side {
        board: b.iter().map(|m| m.to_sim(fx)).collect(),
        tier: h.as_ref().map_or(1, |h| h.tier.max(1) as i32),
        hero_hp: h.as_ref().map_or(40, |h| h.hp.max(1) as i32),
        hand: if mine { s.my_hand.iter().map(|m| m.to_sim(fx)).collect() } else { Vec::new() },
        gem_bonus: s.gem_bonus[k],
        hero_power: s.hero_powers[k].as_ref().map_or(String::new(), |p| p.card_id.clone()),
        hp_sdn: s.hero_powers[k].as_ref().map_or([0; 4], |p| p.sdn),
        turn: s.turn as i32,
        relay: None,
        deity: s.deities[k].clone(),
    }
}


fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cdb = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&cdb.golden_to_base, cdb.sim_cards());
    fx.load_texts(cdb.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
    let pool = Pool::from_effects(&fx);
    if a[1] != "-" {
        let brain: serde_json::Value = serde_json::from_slice(&std::fs::read(&a[1]).unwrap()).unwrap();
        if let Ok(g) = serde_json::from_value(brain["growth"].clone()) {
            projection::set_growth(g);
        }
    }
    let pr: projection::Params = if a[2] != "-" { serde_json::from_slice(&std::fs::read(&a[2]).unwrap()).unwrap() } else { projection::PARAMS };
    let db = Arc::new(RwLock::new(cdb));
    let (mut n, mut brier, mut brier_real, mut gap, mut lerr, mut inside) = (0, 0.0, 0.0, 0.0, 0.0, 0);
    for path in &a[3..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let mut pending: Option<(f64, f64)> = None;
        for line in text.lines() {
            p.feed(line, &mut l);
            let (Some(t), Some(g)) = (l.0.as_mut(), p.game.as_ref()) else { continue };
            t.tick_with(g);
            for ev in std::mem::take(&mut t.events) {
                match ev {
                    BgEvent::CombatStart(s) if s.duo.is_none() && !s.opp_board.is_empty() => {
                        pending = None;
                        let (Some(prev), Some(opp)) = (s.opp_prev.as_ref(), s.opponent.as_ref()) else { continue };
                        if prev.board.is_empty() || s.turn <= prev.turn {
                            continue;
                        }
                        let me = side(&s, true, &fx);
                        let real = simulate(&me, &side(&s, false, &fx), &fx, 2000, s.damage_cap as i32, Some(7)).win;
                        let odds = Odds::new(&pool, t.lobby_races(), &Default::default());
                        let now = Now::of(s.turn, opp, &s.lobby);
                        let sc = projection::project_with(&projection::growth(), &pr, prev, &now, &odds, &pool, &fx, s.turn as u64 * 131 + opp.player_id as u64);
                        let mut w = 0.0;
                        for x in &sc {
                            let mut o = side(&s, false, &fx);
                            o.board = x.board.clone();
                            w += x.weight * simulate(&me, &o, &fx, 600, s.damage_cap as i32, Some(7)).win;
                        }
                        let stats: i32 = s.opp_board.iter().map(|m| m.atk + m.hp).sum();
                        if sc.len() == 3 {
                            lerr += (sc[1].stats().max(1) as f64 / stats.max(1) as f64).ln().abs();
                            inside += usize::from(stats >= sc[0].stats() && stats <= sc[2].stats());
                        }
                        println!("T{:>2} vu T{:>2} : réel {stats:>4} projeté {:?} | victoire projetée {:>3.0} % (vrai board {:>3.0} %)",
                            s.turn, prev.turn, sc.iter().map(|x| x.stats()).collect::<Vec<_>>(), w * 100.0, real * 100.0);
                        pending = Some((w, real));
                    }
                    BgEvent::CombatEnd(o) => {
                        let Some((w, real)) = pending.take() else { continue };
                        let y = f64::from(u8::from(o.result == Outcome::Win));
                        n += 1;
                        brier += (w - y).powi(2);
                        brier_real += (real - y).powi(2);
                        gap += (w - real).abs();
                    }
                    _ => {}
                }
            }
        }
    }
    let k = n.max(1) as f64;
    println!("\n{n} combats : Brier {:.3} (avec le vrai board {:.3}), écart à la vraie proba {:.1} pts, stats médian x{:.2}, réel dans la fourchette {:.0} %",
        brier / k, brier_real / k, 100.0 * gap / k, (lerr / k).exp(), 100.0 * inside as f64 / k);
}
