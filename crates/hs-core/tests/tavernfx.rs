use hs_core::bg::tavernfx::Blocks;

#[test]
fn late_stat_changes_go_to_the_last_card_that_acted() {
    let mut b = Blocks::default();
    // Gemme de sang jouée : le bonus n'apparaît qu'après la fin du bloc
    assert!(b.start("BG20_GEM".into(), "Gemme".into(), "POWER", true, 5).is_none());
    assert!(b.end(5).is_none());
    // Un bloc du jeu (enchantement de joueur) passe entre-temps
    b.start("TB_BaconShop_8P_PlayerE".into(), String::new(), "TRIGGER", true, 5);
    b.end(5);
    b.change(10, true, 2, false);
    b.change(10, false, 2, false);
    b.change(99, true, 1, true); // taverne hors bloc : ignoré
    // Fin de tour d'un autre serviteur, déclenchée par le jeu
    b.start(String::new(), String::new(), "TRIGGER", false, 5);
    let gem = b.start("BG26_523".into(), "Tichondrius".into(), "TRIGGER", true, 5).expect("la gemme est close");
    assert_eq!((gem.card_id.as_str(), gem.kind, gem.atk, gem.hp, gem.targets, gem.shop_atk), ("BG20_GEM", "POWER", 2, 2, 1, 0));
    b.change(10, true, 5, false);
    b.change(11, true, 5, false);
    b.end(5);
    b.end(5);
    let t = b.flush(5).expect("Tichondrius");
    assert_eq!((t.card_id.as_str(), t.kind, t.atk, t.targets), ("BG26_523", "TRIGGER", 10, 2));
    assert!(b.flush(5).is_none());
}
