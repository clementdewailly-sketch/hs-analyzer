//! Règles du moteur de combat.
use hs_core::sim::*;
use rand::rngs::SmallRng;
use rand::SeedableRng;

fn m(atk: i32, hp: i32) -> Minion {
    Minion::new("X", atk, hp)
}
fn side(board: Vec<Minion>, tier: i32) -> Side {
    Side { board, tier, hero_hp: 40 }
}
fn fight(a: Vec<Minion>, b: Vec<Minion>, tiers: (i32, i32), cap: i32) -> (Winner, i32) {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    Combat::new(&side(a, tiers.0), &side(b, tiers.1), &fx, &mut rng, cap).run()
}

#[test]
fn bigger_board_wins_and_damage() {
    assert_eq!(fight(vec![m(3, 3), m(3, 3)], vec![m(1, 1)], (2, 1), 0), (Winner::Me, 4));
}

#[test]
fn damage_cap() {
    let big = Minion { tier: 6, ..m(5, 5) };
    assert_eq!(fight(vec![big.clone(), big.clone(), big], vec![m(1, 1)], (6, 1), 15).1, 15);
}

#[test]
fn mutual_kill_is_tie() {
    assert_eq!(fight(vec![m(2, 2)], vec![m(2, 2)], (1, 1), 0).0, Winner::Tie);
}

#[test]
fn zero_attack_stalemate() {
    assert_eq!(fight(vec![m(0, 5)], vec![m(0, 5)], (1, 1), 0).0, Winner::Tie);
}

#[test]
fn divine_shield_absorbs() {
    let ds = Minion { divine_shield: true, ..m(2, 2) };
    assert_eq!(fight(vec![ds], vec![m(2, 2)], (1, 1), 0).0, Winner::Me);
}

#[test]
fn poisonous_kills_big() {
    let p = Minion { poisonous: true, ..m(1, 1) };
    assert_eq!(fight(vec![p], vec![m(10, 10)], (1, 1), 0).0, Winner::Tie);
}

#[test]
fn taunt_is_targeted() {
    let fx = Effects::new();
    for seed in 0..30 {
        let mut rng = SmallRng::seed_from_u64(seed);
        let t = Minion { taunt: true, ..m(0, 6) };
        // le 5/5 doit toujours frapper la Provocation
        let (w, _) = Combat::new(&side(vec![m(5, 5)], 1), &side(vec![m(0, 1), t, m(0, 1)], 1), &fx, &mut rng, 0).run();
        assert_eq!(w, Winner::Me);
    }
}

#[test]
fn reborn_comes_back() {
    let r = Minion { reborn: true, ..m(1, 1) };
    assert_eq!(fight(vec![r], vec![m(1, 2)], (1, 1), 0).0, Winner::Tie);
}

#[test]
fn windfury_attacks_twice() {
    let w = Minion { windfury: 2, ..m(2, 20) };
    assert_eq!(fight(vec![w], vec![m(0, 2), m(0, 2)], (1, 1), 0).0, Winner::Me);
}

#[test]
fn deathrattle_tokens_and_golden() {
    let lich = Minion::new("BG28_300", 1, 1); // deux 1/1
    assert_eq!(fight(vec![lich.clone()], vec![m(1, 3)], (1, 1), 0).0, Winner::Tie);
    let golden = Minion { golden: true, ..lich }; // deux 2/2
    assert_eq!(fight(vec![golden], vec![m(1, 3)], (1, 1), 0).0, Winner::Me);
}

#[test]
fn golden_id_is_recognised() {
    let mut fx = Effects::new();
    fx.golden_to_base.insert("TB_BaconUps_999".into(), "BG28_300".into());
    assert!(fx.is_modeled("TB_BaconUps_999"));
    assert!(fx.is_modeled("BG28_300_G"));
}

#[test]
fn probabilities_sum_to_one_and_fast() {
    let fx = Effects::new();
    let me = side(vec![m(3, 2), m(2, 3), m(4, 4), m(1, 6), m(5, 1), m(2, 2), m(3, 3)], 4);
    let opp = side(vec![m(2, 2), m(4, 1), m(3, 5), m(6, 2), m(1, 1), m(2, 7), m(3, 3)], 4);
    let r = simulate(&me, &opp, &fx, 10_000, 0, Some(3));
    assert!((r.win + r.tie + r.loss - 1.0).abs() < 1e-9);
    assert!(r.micros < 2_000_000, "10 000 combats en {} µs", r.micros);
}
