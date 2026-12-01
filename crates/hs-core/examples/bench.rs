//! Mesure du simulateur : 7 contre 7 avec effets, 5 000 combats.
use hs_core::sim::*;
fn board(fx: &Effects, ids: &[&str]) -> Vec<Minion> {
    ids.iter().map(|id| { let mut m = fx.make(id); m.atk += 8; m.hp += 10; m }).collect()
}
fn main() {
    let fx = Effects::new();
    let me = Side { board: board(&fx, &["BG28_300", "BG25_354", "BG31_803", "BG26_802", "BG33_430", "BG25_013", "BG34_405"]), tier: 5, hero_hp: 30, ..Default::default() };
    let opp = Side { board: board(&fx, &["BG35_604", "BGS_008", "BG23_318", "BG30_125", "BG26_817", "BG36_620", "BGS_040"]), tier: 5, hero_hp: 30, ..Default::default() };
    let runs: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(5000);
    for _ in 0..3 { simulate(&me, &opp, &fx, runs, 0, Some(1)); }
    let t = std::time::Instant::now();
    let n = 10;
    let mut r = SimSummary::default();
    for i in 0..n { r = simulate(&me, &opp, &fx, runs, 0, Some(i)); }
    println!("5000 combats : {:.1} ms (victoire {:.1} %)", t.elapsed().as_secs_f64() * 1000.0 / n as f64, r.win * 100.0);
}
