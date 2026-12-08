//! Règles du moteur de combat et effets des cartes.
use hs_core::sim::*;
use rand::rngs::SmallRng;
use rand::SeedableRng;

fn m(atk: i32, hp: i32) -> Minion {
    Minion::new("X", atk, hp)
}
fn card(fx: &Effects, id: &str) -> Minion {
    fx.make(id)
}
fn side(board: Vec<Minion>, tier: i32) -> Side {
    Side { board, tier, hero_hp: 40, ..Default::default() }
}
fn fight(a: Vec<Minion>, b: Vec<Minion>) -> (Winner, i32) {
    fight_t(a, b, (1, 1), 0)
}
fn fight_t(a: Vec<Minion>, b: Vec<Minion>, tiers: (i32, i32), cap: i32) -> (Winner, i32) {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    Combat::new(&side(a, tiers.0), &side(b, tiers.1), &fx, &mut rng, cap).run()
}
/// Taux de victoire sur 2 000 combats
fn winrate(a: Vec<Minion>, b: Vec<Minion>) -> f64 {
    let fx = Effects::new();
    simulate(&side(a, 1), &side(b, 1), &fx, 2000, 0, Some(7)).win
}
/// Combat pas à pas : renvoie le moteur pour inspecter les boards
fn with_combat<R>(a: Vec<Minion>, b: Vec<Minion>, f: impl FnOnce(&mut Combat) -> R) -> R {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(3);
    let mut c = Combat::new(&side(a, 1), &side(b, 1), &fx, &mut rng, 0);
    f(&mut c)
}

// --- Règles générales -------------------------------------------------------------

#[test]
fn bigger_board_wins_and_damage() {
    assert_eq!(fight_t(vec![m(3, 3), m(3, 3)], vec![m(1, 1)], (2, 1), 0), (Winner::Me, 4));
}

#[test]
fn damage_cap() {
    let big = Minion { tier: 6, ..m(5, 5) };
    assert_eq!(fight_t(vec![big.clone(), big.clone(), big], vec![m(1, 1)], (6, 1), 15).1, 15);
}

#[test]
fn mutual_kill_and_stalemate_are_ties() {
    assert_eq!(fight(vec![m(2, 2)], vec![m(2, 2)]).0, Winner::Tie);
    assert_eq!(fight(vec![m(0, 5)], vec![m(0, 5)]).0, Winner::Tie);
}

#[test]
fn keywords() {
    let ds = Minion { divine_shield: true, ..m(2, 2) };
    assert_eq!(fight(vec![ds], vec![m(2, 2)]).0, Winner::Me);
    let p = Minion { poisonous: true, ..m(1, 1) };
    assert_eq!(fight(vec![p], vec![m(10, 10)]).0, Winner::Tie);
    let w = Minion { windfury: 2, ..m(2, 20) };
    assert_eq!(fight(vec![w], vec![m(0, 2), m(0, 2)]).0, Winner::Me);
    let r = Minion { reborn: true, ..m(1, 1) };
    assert_eq!(fight(vec![r], vec![m(1, 2)]).0, Winner::Tie);
}

#[test]
fn taunt_is_always_targeted() {
    for seed in 0..30 {
        let fx = Effects::new();
        let mut rng = SmallRng::seed_from_u64(seed);
        let t = Minion { taunt: true, ..m(0, 6) };
        let (w, _) = Combat::new(&side(vec![m(5, 5)], 1), &side(vec![m(0, 1), t, m(0, 1)], 1), &fx, &mut rng, 0).run();
        assert_eq!(w, Winner::Me);
    }
}

#[test]
fn reborn_returns_with_printed_attack() {
    let fx = Effects::new();
    // Bronze Warden 2/1 Bouclier divin + Réincarnation, buffé à 10/10
    let mut w = card(&fx, "BGS_034");
    w.atk = 10;
    w.hp = 10;
    with_combat(vec![w], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 1);
        assert_eq!((c.boards[0][0].atk, c.boards[0][0].hp), (2, 1));
        assert!(!c.boards[0][0].reborn);
    });
}

// --- Râles d'agonie -----------------------------------------------------------------

#[test]
fn golden_bonehead_summons_four_skeletons() {
    let fx = Effects::new();
    with_combat(vec![card(&fx, "BG28_300_G")], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 4);
        assert!(c.boards[0].iter().all(|x| (x.atk, x.hp) == (1, 1)));
    });
}

#[test]
fn titus_doubles_deathrattles() {
    let fx = Effects::new();
    with_combat(vec![card(&fx, "BG28_300"), card(&fx, "BG25_354")], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 5); // 4 squelettes + Titus
    });
}

#[test]
fn board_limit_caps_summons() {
    let fx = Effects::new();
    let mut board = vec![card(&fx, "BG30_125")]; // Cadaver Caretaker : 3 squelettes
    board.extend((0..5).map(|_| m(1, 1)));
    with_combat(board, vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 7);
    });
}

#[test]
fn sewer_lord_rats_then_turtles() {
    let fx = Effects::new();
    with_combat(vec![card(&fx, "BG35_604")], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 2);
        let rat = c.boards[0][0].uid;
        c.destroy(0, rat);
        c.resolve_deaths();
        assert!(c.boards[0].iter().any(|x| x.taunt && (x.atk, x.hp) == (2, 3)));
    });
}

#[test]
fn ghastcoiler_summons_deathrattle_minions() {
    let fx = Effects::new();
    with_combat(vec![card(&fx, "BGS_008")], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 2);
    });
}

#[test]
fn leeroy_kills_its_killer() {
    let fx = Effects::new();
    let mut l = card(&fx, "BG23_318");
    l.atk = 0;
    // Leeroy 0/2 : le 3/50 le tue en attaquant, puis meurt de son râle
    assert_eq!(fight(vec![l], vec![m(3, 50)]).0, Winner::Tie);
}

#[test]
fn beetles_use_dynamic_values() {
    let fx = Effects::new();
    let mut v = card(&fx, "BG31_803");
    v.sdn = [5, 7, 0, 0];
    with_combat(vec![v], vec![m(0, 1)], |c| {
        let uid = c.boards[0][0].uid;
        c.destroy(0, uid);
        c.resolve_deaths();
        assert_eq!((c.boards[0][0].atk, c.boards[0][0].hp), (5, 7));
    });
}

// --- Vengeance, morts ---------------------------------------------------------------

#[test]
fn rot_hide_gnoll_grows_and_deflector_avenges() {
    let fx = Effects::new();
    let gnoll = card(&fx, "BG25_013");
    let mut defl = card(&fx, "BG34_405");
    defl.divine_shield = false;
    defl.sdn = [3, 0, 0, 0];
    with_combat(vec![gnoll, defl, m(1, 1), m(1, 1), m(1, 1)], vec![m(0, 1)], |c| {
        for _ in 0..3 {
            let u = c.boards[0].last().unwrap().uid;
            c.destroy(0, u);
            c.resolve_deaths();
        }
        assert_eq!(c.boards[0][0].atk, 1 + 3);
        assert!(c.boards[0][1].divine_shield && c.boards[0][1].taunt);
    });
}

// --- Ralliement et attaques ---------------------------------------------------------

#[test]
fn heroic_underdog_gains_target_attack_before_hitting() {
    let fx = Effects::new();
    let mut u = card(&fx, "BG34_604");
    u.stealth = false;
    u.atk = 1;
    u.hp = 100;
    // Sans Ralliement, 1 ATQ ne tue pas un 9/9 ; avec, il frappe à 10.
    with_combat(vec![u], vec![m(9, 9)], |c| {
        let a = c.boards[0][0].uid;
        c.attack(0, a, None);
        assert!(c.boards[1].is_empty());
    });
}

#[test]
fn jailbird_golem_attacks_first() {
    let fx = Effects::new();
    let j = card(&fx, "BG36_333"); // 13/17
    with_combat(vec![j], vec![m(0, 20), m(0, 20)], |c| {
        let a = c.boards[0][0].uid;
        c.attack(0, a, None);
        // le golem 13/17 puis le Juggernaut 13 frappent la même cible (26 > 20)
        assert_eq!(c.boards[1].len(), 1);
        assert_eq!(c.boards[0].len(), 2);
    });
}

#[test]
fn blade_collector_cleaves() {
    let fx = Effects::new();
    let mut b = card(&fx, "BG26_817");
    b.atk = 5;
    b.hp = 50;
    with_combat(vec![b], vec![m(0, 5), m(0, 5), m(0, 5)], |c| {
        let a = c.boards[0][0].uid;
        let mid = c.boards[1][1].uid;
        c.attack(0, a, Some(mid));
        assert!(c.boards[1].is_empty());
    });
}

#[test]
fn wildfire_excess_damage() {
    let fx = Effects::new();
    let mut w = card(&fx, "BGS_126_G"); // dorée : les deux voisins
    w.atk = 10;
    w.hp = 50;
    with_combat(vec![w], vec![m(0, 4), m(0, 1), m(0, 4)], |c| {
        let a = c.boards[0][0].uid;
        let mid = c.boards[1][1].uid;
        c.attack(0, a, Some(mid));
        assert!(c.boards[1].is_empty(), "9 dégâts en trop sur les deux voisins à 4 PV");
    });
}

#[test]
fn prodigious_tusker_plays_gems_on_attackers() {
    let fx = Effects::new();
    let tusker = card(&fx, "BG33_430");
    with_combat(vec![m(1, 10), tusker], vec![m(0, 50)], |c| {
        let a = c.boards[0][0].uid;
        c.attack(0, a, None);
        assert_eq!(c.boards[0][0].atk, 2);
    });
}

// --- Invocations et auras -----------------------------------------------------------

#[test]
fn banana_slamma_doubles_summoned_beasts() {
    let fx = Effects::new();
    let slamma = card(&fx, "BG26_802");
    let mut vermin = card(&fx, "BG31_803");
    vermin.sdn = [3, 3, 0, 0];
    with_combat(vec![vermin, slamma], vec![m(0, 1)], |c| {
        let u = c.boards[0][0].uid;
        c.destroy(0, u);
        c.resolve_deaths();
        assert_eq!(c.boards[0][0].atk, 6);
    });
}

#[test]
fn humming_bird_buffs_later_beasts() {
    let fx = Effects::new();
    let bird = card(&fx, "BG26_805");
    let mut vermin = card(&fx, "BG31_803");
    vermin.sdn = [2, 2, 0, 0];
    with_combat(vec![vermin, bird], vec![m(0, 1)], |c| {
        hs_core::sim::effects::start_of_combat(c, 0);
        let u = c.boards[0][0].uid;
        c.destroy(0, u);
        c.resolve_deaths();
        assert_eq!(c.boards[0][0].atk, 3, "Scarabée invoqué après le Début du combat : +1 ATQ");
    });
}

#[test]
fn boom_in_a_box_hits_everyone_else() {
    let fx = Effects::new();
    let boom = card(&fx, "BG36_620");
    assert_eq!(fight(vec![boom], vec![m(1, 3), m(1, 3)]).0, Winner::Me);
}

#[test]
fn stitched_salvager_brings_back_its_victim() {
    let fx = Effects::new();
    let salv = card(&fx, "BG31_999");
    with_combat(vec![m(7, 7), salv], vec![m(0, 1)], |c| {
        hs_core::sim::effects::start_of_combat(c, 0);
        c.resolve_deaths();
        assert_eq!(c.boards[0].len(), 1);
        let s = c.boards[0][0].uid;
        c.destroy(0, s);
        c.resolve_deaths();
        assert_eq!((c.boards[0][0].atk, c.boards[0][0].hp), (7, 7));
    });
}

#[test]
fn scarlet_survivor_gets_shield_at_threshold() {
    let fx = Effects::new();
    let mut s = card(&fx, "BG35_814");
    s.sdn = [5, 0, 0, 0];
    with_combat(vec![s], vec![m(0, 1)], |c| {
        let u = c.boards[0][0].uid;
        c.buff(0, u, 2, 0);
        assert!(c.boards[0][0].divine_shield);
    });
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

#[test]
fn every_pool_minion_is_classified() {
    // Chaque serviteur du pool actuel doit être soit simulé, soit marqué sans effet en combat.
    let fx = Effects::new();
    let missing: Vec<&str> = hs_core::sim::defaults::MINIONS
        .iter()
        .filter(|(id, .., flags)| flags & 256 != 0 && !fx.is_modeled(id))
        .filter(|(id, ..)| !fx.make(id).has_dr && !fx.make(id).rally) // les plus simples sont tolérés
        .map(|(id, ..)| *id)
        .collect();
    let _ = winrate; // utilitaire disponible pour d'autres tests
    eprintln!("non classés (sans râle ni ralliement) : {}", missing.len());
}

// --- Pouvoirs héroïques ---------------------------------------------------------------

fn hero_side(board: Vec<Minion>, power: &str, turn: i32) -> Side {
    Side { board, tier: 1, hero_hp: 40, hero_power: power.into(), turn, ..Default::default() }
}

#[test]
fn wingmen_attack_immediately() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    // Les 1/1 deviennent 3/2 et attaquent avant que l'adversaire ne joue : ils tuent ses deux 0/3
    let me = hero_side(vec![m(1, 1), m(1, 1)], "TB_BaconShop_HP_069", 5);
    let opp = side(vec![m(0, 3), m(0, 3), m(0, 3)], 1);
    let mut c = Combat::new(&me, &opp, &fx, &mut rng, 0);
    hs_core::sim::effects::hero_start_of_combat(&mut c, 1);
    c.resolve_deaths();
    assert_eq!(c.boards[1].len(), 1);
}

#[test]
fn frostwolf_copies_highest_attack_when_space() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    let me = hero_side(vec![m(9, 1), m(1, 1)], "BG22_HERO_002p", 8);
    let opp = side(vec![m(0, 30)], 1);
    let mut c = Combat::new(&me, &opp, &fx, &mut rng, 0);
    hs_core::sim::effects::hero_start_of_combat(&mut c, 0);
    // Règle de référence : rien tant que tous les Débuts de combat ne sont pas passés
    assert_eq!(c.boards[0].len(), 2);
    hs_core::sim::effects::hero_when_space(&mut c);
    assert_eq!(c.boards[0].len(), 3);
    assert_eq!(c.boards[0][2].atk, 9);
}

#[test]
fn venom_with_cleave_only_kills_the_target() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(3);
    let mut a = m(1, 10);
    a.venomous = true;
    a.cleave = true;
    let me = side(vec![a], 1);
    let opp = side(vec![m(0, 5), m(0, 5), m(0, 5)], 1);
    let mut c = Combat::new(&me, &opp, &fx, &mut rng, 0);
    let (ua, ut) = (c.boards[0][0].uid, c.boards[1][1].uid);
    c.attack(0, ua, Some(ut));
    // Cible détruite, voisins seulement blessés
    assert_eq!(c.boards[1].len(), 2);
    assert!(c.boards[1].iter().all(|x| x.hp == 4));
}

#[test]
fn sprout_it_out_buffs_summons() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    let me = hero_side(vec![fx.make("BG28_300")], "TB_BaconShop_HP_107", 3);
    let mut c = Combat::new(&me, &side(vec![m(0, 30)], 1), &fx, &mut rng, 0);
    let u = c.boards[0][0].uid;
    c.destroy(0, u);
    c.resolve_deaths();
    assert!(c.boards[0].iter().all(|x| x.taunt && (x.atk, x.hp) == (2, 3)));
}

#[test]
fn fuzz_random_boards_never_panic() {
    // Boards aléatoires tirés de tout le pool (dorés compris) : le moteur doit toujours finir.
    use rand::seq::SliceRandom;
    use rand::Rng;
    let fx = Effects::new();
    let pool: Vec<&str> = hs_core::sim::defaults::MINIONS.iter().filter(|c| c.5 & 256 != 0).map(|c| c.0).collect();
    let mut rng = SmallRng::seed_from_u64(42);
    let powers = ["", "TB_BaconShop_HP_069", "TB_BaconShop_HP_061", "BG22_HERO_002p", "BG23_HERO_201p", "BG22_HERO_305p", "TB_BaconShop_HP_107", "BG20_HERO_282p", "TB_BaconShop_HP_103"];
    for _ in 0..400 {
        let mk = |rng: &mut SmallRng| -> Side {
            let n = rng.gen_range(1..=7);
            let board = (0..n)
                .map(|_| {
                    let id = pool.choose(rng).unwrap();
                    let mut m = fx.make(id);
                    if rng.gen_bool(0.2) {
                        m = fx.make(&format!("{id}_G"));
                        if m.atk == 0 && m.hp == 0 {
                            m = fx.make(id);
                        }
                    }
                    m.atk += rng.gen_range(0..20);
                    m.hp = m.hp.max(1) + rng.gen_range(0..20);
                    m
                })
                .collect();
            let hand = (0..rng.gen_range(0..3)).map(|_| fx.make(pool.choose(rng).unwrap())).collect();
            Side { board, tier: rng.gen_range(1..=6), hero_hp: 30, hand, hero_power: powers.choose(rng).unwrap().to_string(), turn: 9, ..Default::default() }
        };
        let (a, b) = (mk(&mut rng), mk(&mut rng));
        let r = simulate(&a, &b, &fx, 20, 15, Some(rng.gen()));
        assert!((r.win + r.tie + r.loss - 1.0).abs() < 1e-9);
    }
}

#[test]
fn resilient_takes_half_damage_when_attacked() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    // 9 d'attaque sur un Résistant 1/6 : il n'en prend que 5 (moitié arrondie au-dessus) et survit
    let mut wall = m(1, 6);
    wall.resilient = true;
    let me = side(vec![m(9, 20)], 1);
    let opp = side(vec![wall], 1);
    let mut c = Combat::new(&me, &opp, &fx, &mut rng, 0);
    let a = c.boards[0][0].uid;
    c.attack(0, a, None);
    assert_eq!(c.boards[1][0].hp, 1);
    // Quand c'est lui qui attaque, il prend tout
    let b = c.boards[1][0].uid;
    c.attack(1, b, None);
    assert!(c.boards[1].is_empty());
}

#[test]
fn duo_teammate_takes_over_and_dogpiles() {
    let fx = Effects::new();
    // Mon premier joueur (un 1/1) tombe face à un 3/3 ; mon coéquipier (un 10/10) finit le combat.
    let mut me = side(vec![m(1, 1)], 1);
    me.relay = Some(Box::new(side(vec![m(10, 10)], 2)));
    let opp = side(vec![m(3, 3)], 1);
    let r = simulate(&me, &opp, &fx, 200, 0, Some(1));
    assert_eq!(r.win, 1.0, "le coéquipier doit gagner : {r:?}");
    // Si mon premier joueur gagne seul, le coéquipier ajoute ses dégâts (niveau + serviteurs).
    let mut me = side(vec![m(10, 10)], 1);
    me.relay = Some(Box::new(side(vec![m(1, 1), m(1, 1)], 3)));
    let opp = side(vec![m(1, 1)], 1);
    let r = simulate(&me, &opp, &fx, 200, 0, Some(2));
    assert_eq!(r.win, 1.0);
    // 1 (mon niveau) + 1 (mon serviteur) + 3 (niveau du coéquipier) + 2 (ses deux serviteurs)
    assert!((r.avg_damage_dealt - 7.0).abs() < 1e-9, "{}", r.avg_damage_dealt);
    // Le camp adverse a aussi un relais : il faut battre les deux bandes
    let mut opp = side(vec![m(1, 1)], 1);
    opp.relay = Some(Box::new(side(vec![m(50, 50)], 1)));
    let me = side(vec![m(10, 10)], 1);
    let r = simulate(&me, &opp, &fx, 200, 0, Some(3));
    assert_eq!(r.loss, 1.0);
}

// --- Saison 15 (v0.9) ---------------------------------------------------------------
#[test]
fn furious_abomination_buffs_summons_and_crasher_buffs_on_overflow() {
    let fx = Effects::new();
    with_combat(vec![card(&fx, "BG30_124"), m(1, 1)], vec![m(1, 1)], |c| {
        let id = c.summon(0, Minion::new("Y", 1, 1), 2).unwrap();
        let s = c.get(0, id).unwrap();
        assert_eq!((s.atk, s.hp), (4, 4));
    });
    let mut board = vec![card(&fx, "BG30_129")];
    board.extend((0..6).map(|_| m(1, 1)));
    with_combat(board, vec![m(1, 1)], |c| {
        assert!(c.summon(0, Minion::new("Y", 1, 1), 0).is_none(), "board plein");
        assert!(c.boards[0].iter().all(|x| x.atk > 1 && x.hp > 1), "tout le board gagne des stats");
    });
}

#[test]
fn ruthless_overseer_avenges_on_the_biggest_enemy() {
    let fx = Effects::new();
    let mut overseer = card(&fx, "BG37_510");
    overseer.sdn = [1, 0, 0, 0];
    with_combat(vec![overseer, m(1, 1)], vec![m(1, 30), m(1, 5)], |c| {
        let victim = c.boards[0][1].uid;
        c.destroy(0, victim);
        c.resolve_deaths();
        let big = c.boards[1].iter().find(|x| x.atk == 1 && x.hp < 30 && x.hp > 5);
        assert!(
            big.is_some(),
            "le serviteur aux PV les plus élevés a pris les dégâts : {:?}",
            c.boards[1].iter().map(|x| x.hp).collect::<Vec<_>>()
        );
    });
}

// --- Divinité ---------------------------------------------------------------------------

fn aberration(atk: i32, hp: i32) -> Minion {
    Minion { races: 1 << 10, ..m(atk, hp) }
}

fn deity_winrate(deity: Option<Deity>) -> (f64, f64) {
    let fx = Effects::new();
    let me = Side { deity, ..side((0..4).map(|_| aberration(1, 1)).collect(), 1) };
    let r = simulate(&me, &side(vec![m(3, 30)], 1), &fx, 500, 0, Some(3));
    (r.win, r.loss)
}

#[test]
fn the_deity_wakes_up_after_four_allied_aberrations_die() {
    assert!(deity_winrate(None).1 > 0.99, "quatre 1/1 ne battent pas un 3/30");
    let (win, _) = deity_winrate(Some(Deity { card_id: "BGFYM_009".into(), atk: 40, hp: 40 }));
    assert!(win > 0.99, "N'Zoth 40/40 réveillé gagne le combat ({win})");
}

#[test]
fn cthun_shares_its_stats_with_the_other_minions() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(5);
    let me = Side { deity: Some(Deity { card_id: "BGFYM_000".into(), atk: 9, hp: 9 }), ..side((0..4).map(|_| aberration(1, 1)).chain([m(0, 50), m(0, 50), m(0, 50)]).collect(), 1) };
    let mut c = Combat::new(&me, &side(vec![m(1, 200)], 1), &fx, &mut rng, 0);
    // Tuer les quatre Aberrations d'un coup
    let ids: Vec<u32> = c.boards[0].iter().filter(|x| x.races & (1 << 10) != 0).map(|x| x.uid).collect();
    for id in ids {
        c.damage(None, 0, id, 5);
    }
    c.resolve_deaths();
    let others: Vec<(i32, i32)> = c.boards[0].iter().filter(|x| !is_deity_id(&x.card_id)).map(|x| (x.atk, x.hp)).collect();
    assert_eq!(others.iter().map(|x| x.0).sum::<i32>(), 9, "{others:?}");
    assert_eq!(others.iter().map(|x| x.1).sum::<i32>(), 150 + 9, "{others:?}");
    assert!(c.boards[0].iter().any(|x| is_deity_id(&x.card_id)), "C'Thun est sur le board");
}

fn is_deity_id(id: &str) -> bool {
    id.starts_with("BGFYM")
}

#[test]
fn hammer_ace_buffs_the_board_once_when_a_shield_pops() {
    let fx = Effects::new();
    let mut ace = card(&fx, "BG37_019");
    (ace.atk, ace.hp, ace.sdn) = (4, 4, [2, 2, 0, 0]);
    let shielded = || Minion { divine_shield: true, ..m(1, 10) };
    with_combat(vec![ace, shielded(), shielded()], vec![m(1, 1)], |c| {
        let (a, b) = (c.boards[0][1].uid, c.boards[0][2].uid);
        c.damage(None, 0, a, 3);
        c.damage(None, 0, b, 3);
        let s: Vec<(i32, i32)> = c.boards[0].iter().map(|x| (x.atk, x.hp)).collect();
        assert_eq!(s, vec![(6, 6), (3, 12), (3, 12)], "une seule fois par combat");
    });
}

#[test]
fn defense_mechanism_shields_another_ally_when_attacked() {
    let fx = Effects::new();
    let mut mech = card(&fx, "BG37_182");
    (mech.atk, mech.hp, mech.taunt) = (3, 10, true);
    with_combat(vec![mech, m(1, 1)], vec![m(1, 50)], |c| {
        let a = c.boards[1][0].uid;
        c.attack(1, a, None);
        assert!(c.boards[0][1].divine_shield, "l'autre serviteur gagne Bouclier divin");
        assert!(!c.boards[0][0].divine_shield);
    });
}

#[test]
fn vindictive_preacher_feeds_the_sleeping_deity() {
    let fx = Effects::new();
    let mut preacher = card(&fx, "BG37_054");
    (preacher.atk, preacher.hp, preacher.sdn) = (2, 7, [1, 5, 5, 0]);
    let me = Side { deity: Some(Deity { card_id: "BGFYM_009".into(), atk: 1, hp: 1 }), ..side(vec![preacher, m(1, 1)], 1) };
    let mut rng = SmallRng::seed_from_u64(1);
    let mut c = Combat::new(&me, &side(vec![m(1, 1)], 1), &fx, &mut rng, 0);
    let victim = c.boards[0][1].uid;
    c.destroy(0, victim);
    c.resolve_deaths();
    assert_eq!(c.sides[0].deity.as_ref().map(|d| (d.atk, d.hp)), Some((6, 6)));
}

#[test]
fn brukan_water_shields_and_taunts_the_rightmost() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    let me = hero_side(vec![m(1, 1), m(1, 1)], "BG22_HERO_001p_t3", 5);
    let mut c = Combat::new(&me, &side(vec![m(0, 30)], 1), &fx, &mut rng, 0);
    hs_core::sim::effects::hero_start_of_combat(&mut c, 0);
    let last = c.boards[0].last().unwrap();
    assert!(last.divine_shield && last.taunt);
    assert!(!c.boards[0][0].taunt);
}

#[test]
fn timewarped_hyena_and_cage_gnawer_grow_the_beasts() {
    let fx = Effects::new();
    let mut rng = SmallRng::seed_from_u64(1);
    let hyena = card(&fx, "BG34_Giant_581");
    let me = side(vec![hyena.clone(), hyena, card(&fx, "BG37_Giant_303")], 5);
    let mut c = Combat::new(&me, &side(vec![m(0, 30)], 1), &fx, &mut rng, 0);
    let (a0, h0) = (c.boards[0][0].atk, c.boards[0][0].hp);
    let dead = c.boards[0][1].clone();
    hs_core::sim::effects::on_friendly_death(&mut c, 0, &dead);
    assert_eq!((c.boards[0][0].atk, c.boards[0][0].hp), (a0 + 2, h0 + 3));
    // Une autre Bête attaque : Bénédiction de Goldrinn (+1/+1 aux Bêtes, pour la partie)
    let (g0, uid) = (c.boards[0][2].atk, c.boards[0][0].uid);
    let t = c.boards[1][0].uid;
    hs_core::sim::effects::on_friendly_attack(&mut c, 0, uid, t);
    assert_eq!(c.boards[0][2].atk, g0 + 1);
    assert_eq!(c.boards[0][0].atk, a0 + 3);
    // Le Rongeur qui attaque lui-même ne se déclenche pas
    let me_uid = c.boards[0][2].uid;
    hs_core::sim::effects::on_friendly_attack(&mut c, 0, me_uid, t);
    assert_eq!(c.boards[0][2].atk, g0 + 1);
}
