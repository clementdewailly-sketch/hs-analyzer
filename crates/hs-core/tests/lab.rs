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
