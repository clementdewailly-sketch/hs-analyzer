//! IA locale : lecture des choix, diagnostics, sauvegarde.
use hs_core::ai::Brain;
use hs_core::bg::{CombatOutcome, CombatSnapshot, Outcome};
use hs_core::powerlog::{Choice, Game, Listener, Parser};
use hs_core::sim::SimSummary;

#[derive(Default)]
struct Rec(Vec<Choice>, Vec<(u32, Vec<String>)>);
impl Listener for Rec {
    fn on_choices(&mut self, _g: &Game, c: &Choice) {
        self.0.push(c.clone());
    }
    fn on_chosen(&mut self, _g: &Game, id: u32, cards: &[String]) {
        self.1.push((id, cards.to_vec()));
    }
}

#[test]
fn parses_hero_choice_and_pick() {
    let log = "D 20:55:26.27 GameState.DebugPrintPower() - CREATE_GAME
D 20:55:26.52 GameState.DebugPrintEntityChoices() - id=1 Player=Moi#1 TaskList= ChoiceType=MULLIGAN CountMin=1 CountMax=1
D 20:55:26.52 GameState.DebugPrintEntityChoices() -   Source=GameEntity
D 20:55:26.52 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Sire Denathrius id=88 zone=HAND zonePos=4 cardId=BG24_HERO_100 player=2]
D 20:55:26.52 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Varden id=86 zone=HAND zonePos=2 cardId=BG22_HERO_004 player=2]
D 20:56:03.08 GameState.SendChoices() - id=1 ChoiceType=MULLIGAN
D 20:56:03.08 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Varden id=86 zone=HAND zonePos=2 cardId=BG22_HERO_004 player=2]
D 20:56:03.09 GameState.DebugPrintPower() - BLOCK_END";
    let (mut p, mut r) = (Parser::new(), Rec::default());
    for l in log.lines() {
        p.feed(l, &mut r);
    }
    assert_eq!(r.0.len(), 1);
    assert_eq!(r.0[0].kind, "MULLIGAN");
    assert_eq!(r.0[0].options, vec!["BG24_HERO_100", "BG22_HERO_004"]);
    assert_eq!(r.1, vec![(1, vec!["BG22_HERO_004".to_string()])]);
}

#[test]
fn flags_an_impossible_combat_and_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("hs_ia_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut b = Brain::load(&dir);
    let pred = SimSummary { runs: 1000, win: 1.0, ..Default::default() };
    let snap = CombatSnapshot {
        turn: 5,
        me: None,
        opponent: None,
        my_board: vec![],
        opp_board: vec![],
        my_hand: vec![],
        gem_bonus: [(0, 0); 2],
        hero_powers: [None, None],
        trinkets: [vec![], vec![]],
        damage_cap: 0,
        duo: None,
        deities: [None, None],
        opp_prev: None,
        lobby: vec![],
    };
    let lost = CombatOutcome { turn: 5, result: Outcome::Loss, damage: 4, opponent_id: 2 };
    b.observe_combat(&pred, &snap, &lost, (0, 0, 0), &[]);
    assert_eq!(b.combats, 1);
    assert_eq!(b.issues.len(), 1);
    assert_eq!(b.issues[0].severity, 3, "aucun effet non simulé : probable bug");
    b.save();
    let again = Brain::load(&dir);
    assert_eq!(again.combats, 1);
    assert!(std::fs::read_to_string(dir.join("rapport.md")).unwrap().contains("Combat improbable"));
    let _ = std::fs::remove_dir_all(dir);
}
