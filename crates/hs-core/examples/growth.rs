//! Mesure la croissance des boards adverses et la qualité des projections sur de vrais journaux.
//! cargo run --release --example growth -- <cards.json> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::bg::pool::{Odds, Pool};
use hs_core::bg::projection::{self, Now};
use hs_core::bg::{BgEvent, BgTracker};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};
use hs_core::sim::Effects;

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

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cdb = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&cdb.golden_to_base, cdb.sim_cards());
    let pool = Pool::from_effects(&fx);
    let db = Arc::new(RwLock::new(cdb));
    let mut typical: Vec<(i64, f64, usize)> = Vec::new();
    // (vu, réel, prudent, médian, fort, ancienne méthode)
    let mut evals: Vec<(i64, f64, f64, f64, f64, f64)> = Vec::new();
    for path in &a[1..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        for line in text.lines() {
            p.feed(line, &mut l);
            let Some(t) = l.0.as_mut() else { continue };
            if let Some(g) = p.game.as_ref() {
                t.tick_with(g);
            }
            for ev in std::mem::take(&mut t.events) {
                let BgEvent::CombatStart(s) = ev else { continue };
                let mut boards = vec![s.opp_board.clone()];
                if let Some(d) = &s.duo {
                    boards.extend(d.theirs.iter().skip(1).map(|f| f.board.clone()));
                }
                for b in boards.iter().filter(|b| !b.is_empty()) {
                    typical.push((s.turn, projection::avg_stats(b), b.len()));
                }
                let boards_seen = boards;
                let (Some(prev), Some(opp)) = (s.opp_prev.as_ref(), s.opponent.as_ref()) else { continue };
                if s.opp_board.is_empty() || prev.board.is_empty() {
                    continue;
                }
                let now = Now { turn: s.turn, tier: opp.tier, triples: opp.triples, streak: opp.streak };
                let odds = Odds::new(&pool, t.lobby_races(), &Default::default());
                let sc = projection::project(prev, &now, &odds, &pool, &fx, s.turn as u64);
                let real: i32 = s.opp_board.iter().map(|m| m.atk + m.hp).sum();
                let age = (s.turn - prev.turn) as i32;
                let old: i32 = prev.board.iter().map(|m| m.atk + m.hp + 2 * age.clamp(0, 3)).sum();
                let st = |l: &str| sc.iter().find(|x| x.label == l).map_or(0.0, |x| x.stats() as f64);
                if sc.len() == 3 {
                    evals.push((s.turn, real as f64, st("prudent"), st("médian"), st("fort"), old as f64));
                    println!(
                        "T{:<2} {:<24} niv {} vu T{} ({} serv., {} stats) -> réel {} serv. {} stats | prudent {} médian {} fort {} | ancien {}",
                        s.turn, opp.name, opp.tier, prev.turn, prev.board.len(),
                        prev.board.iter().map(|m| m.atk + m.hp).sum::<i32>(), s.opp_board.len(), real,
                        st("prudent"), st("médian"), st("fort"), old
                    );
                }
                for b in boards_seen.iter().filter(|b| !b.is_empty()) {
                    projection::observe(s.turn, b);
                }
            }
        }
    }
    println!("\nBoards adverses par tour (stats moyennes par serviteur : q25 q50 q80 ; taille médiane) :");
    for turn in 1..=16 {
        let mut v: Vec<f64> = typical.iter().filter(|x| x.0 == turn).map(|x| x.1).collect();
        let mut sz: Vec<usize> = typical.iter().filter(|x| x.0 == turn).map(|x| x.2).collect();
        if v.is_empty() { continue; }
        v.sort_by(f64::total_cmp);
        sz.sort();
        let q = |f: f64| v[((v.len() - 1) as f64 * f).round() as usize];
        println!("  T{turn:<2} n={:<3} {:6.1} {:6.1} {:6.1} ; {}", v.len(), q(0.25), q(0.5), q(0.8), sz[sz.len() / 2]);
    }
    if !evals.is_empty() {
        let n = evals.len() as f64;
        let inside = evals.iter().filter(|e| e.1 >= e.2 && e.1 <= e.4).count() as f64;
        // Erreur en facteur : exp(moyenne |ln(prévu / réel)|), 1,0 = parfait
        let err = |f: fn(&(i64, f64, f64, f64, f64, f64)) -> f64| (evals.iter().map(|e| (f(e).max(1.0) / e.1.max(1.0)).ln().abs()).sum::<f64>() / n).exp();
        println!(
            "\n{} projections : réel dans [prudent, fort] {:.0} % ; erreur médian x{:.2} ; ancienne méthode x{:.2}",
            evals.len(), 100.0 * inside / n, err(|e| e.3), err(|e| e.5)
        );
    }
}
