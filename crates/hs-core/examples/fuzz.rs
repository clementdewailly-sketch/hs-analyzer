//! Fuzz du simulateur : boards aléatoires du pool, capture des panics.
use hs_core::sim::*;
use rand::rngs::SmallRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20000);
    let fx = Effects::new();
    let pool: Vec<&str> = hs_core::sim::defaults::MINIONS.iter().filter(|c| c.5 & 256 != 0).map(|c| c.0).collect();
    let all: Vec<&str> = hs_core::sim::defaults::MINIONS.iter().map(|c| c.0).collect();
    let powers = ["", "TB_BaconShop_HP_069", "TB_BaconShop_HP_061", "TB_BaconShop_HP_086", "TB_BaconShop_HP_037a", "BG22_HERO_002p", "BG22_HERO_003p", "BG23_HERO_201p", "BG22_HERO_305p", "TB_BaconShop_HP_107", "BG20_HERO_282p", "TB_BaconShop_HP_103"];
    std::panic::set_hook(Box::new(|_| {}));
    let mut fails = 0;
    let t0 = std::time::Instant::now();
    for i in 0..n {
        let mut rng = SmallRng::seed_from_u64(i as u64);
        let mk = |rng: &mut SmallRng| -> Side {
            let k = rng.gen_range(0..=7);
            let board = (0..k).map(|_| {
                let id = if rng.gen_bool(0.9) { *pool.choose(rng).unwrap() } else { *all.choose(rng).unwrap() };
                let mut m = fx.make(id);
                if rng.gen_bool(0.25) { let g = fx.make(&format!("{id}_G")); if g.atk + g.hp > 0 { m = g; } }
                m.atk += rng.gen_range(0..60); m.hp = m.hp.max(1) + rng.gen_range(0..60);
                m.taunt |= rng.gen_bool(0.1); m.divine_shield |= rng.gen_bool(0.1); m.reborn |= rng.gen_bool(0.1);
                m.venomous |= rng.gen_bool(0.05); m.windfury = *[1u8,1,1,2,4].choose(rng).unwrap();
                for s in m.sdn.iter_mut() { if rng.gen_bool(0.3) { *s = rng.gen_range(0..30); } }
                m
            }).collect();
            let hand = (0..rng.gen_range(0..5)).map(|_| fx.make(pool.choose(rng).unwrap())).collect();
            Side { board, tier: rng.gen_range(1..=7), hero_hp: rng.gen_range(1..40), hand, gem_bonus: (rng.gen_range(0..5), rng.gen_range(0..5)),
                   hero_power: powers.choose(rng).unwrap().to_string(), hp_sdn: [rng.gen_range(0..5),0,0,0], turn: rng.gen_range(1..20), relay: None,
                   deity: rng.gen_bool(0.5).then(|| hs_core::sim::Deity { card_id: ["BGFYM_000", "BGFYM_009", "BGFYM_011_G"].choose(rng).unwrap().to_string(), atk: rng.gen_range(1..60), hp: rng.gen_range(1..60) }) }
        };
        let (a, b) = (mk(&mut rng), mk(&mut rng));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| simulate(&a, &b, &fx, 10, 15, Some(i as u64))));
        if r.is_err() {
            fails += 1;
            if fails <= 5 {
                eprintln!("PANIC seed {i}: me={:?} | opp={:?} | hp {} / {}", a.board.iter().map(|m| (&m.card_id, m.golden)).collect::<Vec<_>>(), b.board.iter().map(|m| (&m.card_id, m.golden)).collect::<Vec<_>>(), a.hero_power, b.hero_power);
            }
        }
    }
    eprintln!("{n} cas, {fails} panics, {:.1}s", t0.elapsed().as_secs_f64());
}
