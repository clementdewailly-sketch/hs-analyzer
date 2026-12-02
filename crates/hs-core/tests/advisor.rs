//! Moteur de recrutement et pool : comportements attendus sur des situations simples.
use std::collections::HashMap;

use hs_core::bg::advisor::{advise, curve_tier, Opponent, RecruitInput};
use hs_core::bg::pool::{hypergeom_any, Odds, Pool, COPIES};
use hs_core::bg::projection::{self, Now};
use hs_core::bg::{KnownBoard, MinionView};
use hs_core::sim::{Effects, Side};

fn view(fx: &Effects, id: &str, atk: i32, hp: i32) -> MinionView {
    let m = fx.make(id);
    MinionView {
        id: 0,
        card_id: id.into(),
        name: id.into(),
        atk,
        hp,
        tier: m.tier,
        golden: false,
        taunt: false,
        divine_shield: false,
        poisonous: false,
        venomous: false,
        reborn: false,
        stealth: false,
        resilient: false,
        windfury: 0,
        races: vec![],
        special: vec![],
        art: String::new(),
        sdn: m.sdn,
        rally: false,
        cost: 3,
        refs: 0,
        text: String::new(),
    }
}

fn input(board: Vec<MinionView>, offers: Vec<MinionView>, gold: i64, opp: Vec<Opponent>) -> RecruitInput {
    RecruitInput {
        turn: 6,
        gold,
        tier: 3,
        upgrade_cost: 0,
        reroll_cost: 1,
        hp: 30,
        board,
        hand: vec![],
        offers,
        gem_bonus: (0, 0),
        hero_power: String::new(),
        hp_sdn: [0; 4],
        opponents: opp,
        lobby: 0,
        taken: HashMap::new(),
        spells: Vec::new(),
        deity: None,
    }
}

fn wall(fx: &Effects) -> Vec<Opponent> {
    let board = (0..4).map(|_| fx.make("BG_TID_713")).map(|mut m| {
        m.atk = 4;
        m.hp = 6;
        m
    });
    vec![Opponent { name: "mur".into(), weight: 1.0, side: Side { board: board.collect(), tier: 3, hero_hp: 30, turn: 6, ..Default::default() } }]
}

#[test]
fn pool_matches_known_sizes() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    for tier in 1..=7 {
        let n = pool.cards.iter().filter(|c| c.tier == tier).count();
        assert!(n >= 10, "niveau {tier} : {n} serviteurs");
    }
    // Sans aucune copie prise ni type connu, le niveau 1 compte 15 copies par serviteur neutre.
    let odds = Odds::new(&pool, 0, &HashMap::new());
    let neutral = pool.cards.iter().find(|c| c.tier == 1 && c.races == 0).unwrap();
    assert_eq!(odds.copies(&neutral.id), COPIES[0] as f64);
    // Prendre des copies réduit les chances de les revoir.
    let mut taken = HashMap::new();
    taken.insert(neutral.id.clone(), 10);
    let fewer = Odds::new(&pool, 0, &taken);
    assert!(fewer.p_refresh(fewer.copies(&neutral.id), 1) < odds.p_refresh(odds.copies(&neutral.id), 1));
    assert!(hypergeom_any(100.0, 5.0, 3) > 0.13 && hypergeom_any(100.0, 5.0, 3) < 0.15);
}

#[test]
fn completes_a_triple() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let id = pool.cards.iter().find(|c| c.tier == 2 && pool.golden_of(&c.id).is_some()).unwrap().id.clone();
    let board = vec![view(&fx, &id, 3, 3), view(&fx, &id, 3, 3)];
    let offers = vec![view(&fx, &id, 3, 3), view(&fx, "BG_TID_713", 1, 1)];
    let r = advise(&input(board, offers, 3, wall(&fx)), &pool, &fx);
    assert!(r.offers[0].triple, "{:?}", r.offers);
    assert!(r.offers[0].in_best, "le triple doit être conseillé : {:?}", r.best);
    assert_eq!(r.best.triples, 1);
}

#[test]
fn sells_the_weakest_when_full() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let mut board: Vec<MinionView> = (0..6).map(|_| view(&fx, "BG_TID_713", 6, 6)).collect();
    board.push(view(&fx, "BGS_061", 1, 1));
    let offers = vec![view(&fx, "BG_TID_713", 10, 10)];
    let r = advise(&input(board, offers, 3, wall(&fx)), &pool, &fx);
    let sells: Vec<&str> = r.best.steps.iter().filter(|s| s.kind == "sell").map(|s| s.card_id.as_str()).collect();
    assert_eq!(sells, vec!["BGS_061"], "{:?}", r.best.steps);
    assert!(r.best.win >= r.baseline.win);
}

#[test]
fn early_game_runs_without_known_boards() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let mut inp = input(vec![], vec![view(&fx, "BG_TID_713", 2, 3)], 3, vec![]);
    inp.turn = 1;
    inp.tier = 1;
    let r = advise(&inp, &pool, &fx);
    assert!(r.synthetic);
    assert!(r.best.steps.iter().any(|s| s.kind == "buy"), "acheter au tour 1 : {:?}", r.best);
    assert_eq!(curve_tier(2), 2);
}

#[test]
fn counts_the_real_cost_of_offers() {
    let fx = Effects::new();
    // Deux offres à 1 pièce : avec 2 pièces, le plan peut acheter les deux.
    let mut a = view(&fx, "BG_TID_713", 5, 5);
    let mut b = view(&fx, "BG_TID_713", 5, 5);
    a.cost = 1;
    b.cost = 1;
    let r = advise(&input(vec![], vec![a, b], 2, wall(&fx)), &Pool::from_effects(&fx), &fx);
    let buys = r.best.steps.iter().filter(|s| s.kind == "buy").count();
    assert_eq!(buys, 2, "{:?}", r.best.steps);
}

#[test]
fn projects_known_boards_into_three_scenarios() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let odds = Odds::new(&pool, 0, &HashMap::new());
    let kb = KnownBoard {
        turn: 4,
        board: (0..3).map(|_| view(&fx, "BG_TID_713", 3, 4)).collect(),
        hero_power: None,
        gem_bonus: (0, 0),
        tier: 3,
        triples: 0,
        deity: None,
    };
    let seen = projection::project(&kb, &Now { turn: 4, tier: 3, triples: 0, streak: 0 }, &odds, &pool, &fx, 1);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].stats(), 21);
    let sc = projection::project(&kb, &Now { turn: 8, tier: 5, triples: 1, streak: 3 }, &odds, &pool, &fx, 1);
    assert_eq!(sc.iter().map(|s| s.label).collect::<Vec<_>>(), ["prudent", "médian", "fort"]);
    assert!(sc[0].stats() <= sc[1].stats() && sc[1].stats() <= sc[2].stats(), "{:?}", sc.iter().map(|s| s.stats()).collect::<Vec<_>>());
    assert!(sc.iter().all(|s| s.board.len() >= 3 && s.board.len() <= 7));
    assert!(sc[0].stats() > 21, "le board a forcément grandi");
    assert!(sc[1].board.iter().any(|m| m.golden), "le triple réalisé depuis apparaît");
}
