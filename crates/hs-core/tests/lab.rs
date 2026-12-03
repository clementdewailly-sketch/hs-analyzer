use hs_core::bg::pool::Pool;
use hs_core::lab::{Arena, Config};
use hs_core::sim::Effects;

#[test]
fn a_lab_game_runs_to_the_end_with_eight_distinct_places() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let arena = Arena::new(Config::default(), &pool, &fx);
    for game in 0..5 {
        let log = arena.play(game);
        let mut places: Vec<usize> = (0..8).filter_map(|p| log.records.iter().find(|r| r.pid == p).map(|r| r.placement)).collect();
        places.sort_unstable();
        assert_eq!(places, (1..=8).collect::<Vec<_>>(), "partie {game}");
        assert!(log.records.iter().all(|r| r.size <= 7 && r.tier >= 1 && r.tier <= 6));
        assert!(log.rounds >= 8, "une partie dure au moins 8 tours ({})", log.rounds);
    }
}

#[test]
fn the_forecast_puts_strong_boards_ahead() {
    use hs_core::lab::forecast::Forecast;
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let arena = Arena::new(Arena::default_config(), &pool, &fx);
    let mut f = Forecast::default();
    for g in 0..400 {
        arena.feed(&mut f, g);
    }
    assert_eq!(f.games, 400);
    let (strong, top4_strong, _) = f.lookup(8, 0.85, 25).expect("assez de joueurs forts");
    let (weak, top4_weak, _) = f.lookup(8, 0.15, 25).expect("assez de joueurs faibles");
    assert!(strong + 1.0 < weak, "fort {strong:.2} contre faible {weak:.2}");
    assert!(top4_strong > top4_weak);
}

#[test]
fn a_duo_game_ranks_four_teams_and_teammates_share_their_place() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let mut arena = Arena::new(Arena::default_config(), &pool, &fx);
    arena.duo = true;
    for game in 0..5 {
        let log = arena.play(game);
        let place = |p: usize| log.records.iter().find(|r| r.pid == p).map(|r| r.placement).unwrap();
        let mut teams: Vec<usize> = (0..4).map(|t| place(2 * t)).collect();
        assert!((0..4).all(|t| place(2 * t) == place(2 * t + 1)), "partie {game}");
        teams.sort_unstable();
        assert_eq!(teams, vec![1, 2, 3, 4], "partie {game}");
        // PV partagés : les deux coéquipiers ont toujours les mêmes
        for r in &log.records {
            let mate = log.records.iter().find(|x| x.round == r.round && x.pid == r.pid ^ 1);
            assert!(mate.is_none_or(|m| m.hp == r.hp));
        }
    }
}

#[test]
fn a_bot_guided_by_the_advisor_plays_full_games() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let mut arena = Arena::new(Arena::default_config(), &pool, &fx);
    arena.guided = Some(0);
    let log = arena.play(3);
    let mine: Vec<_> = log.records.iter().filter(|r| r.pid == 0).collect();
    assert!(!mine.is_empty());
    assert!(mine.iter().all(|r| r.size <= 7 && (1..=6).contains(&r.tier)));
    assert!(mine.iter().any(|r| r.size >= 3), "le joueur guidé achète des serviteurs");
}

#[test]
fn a_round_budget_at_zero_grows_back_when_the_lab_is_short() {
    let mut cfg = Arena::default_config();
    cfg.scaling[5] = 0.0;
    let lab: Vec<(usize, f64)> = (0..40).map(|_| (5, 4.0)).collect();
    let mut real = hs_core::bg::projection::Growth::default();
    for _ in 0..10 {
        real.observe(5, &[hs_core::bg::MinionView { atk: 4, hp: 4, ..Default::default() }]);
    }
    Arena::recalibrate(&mut cfg, &lab, &real, 8);
    assert!(cfg.scaling[5] > 0.0);
}

#[test]
fn a_specialist_trial_replays_the_same_game_three_ways() {
    let fx = Effects::new();
    let pool = Pool::from_effects(&fx);
    let mut arena = Arena::new(Arena::default_config(), &pool, &fx);
    let places = arena.trial(5, 0.4);
    assert!(places.iter().all(|p| (1..=8).contains(p)));
    assert_eq!(arena.guided, None, "l'arène retrouve ses réglages");
    assert_eq!(arena.synergy, 0.0);
}
