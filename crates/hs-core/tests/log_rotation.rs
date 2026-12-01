//! Hearthstone coupe le Power.log à 10 Mo : la lecture doit reprendre sans perdre de lignes.
use hs_core::logfiles::Tail;
use std::io::Write;

fn append(path: &std::path::Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

#[test]
fn truncation_in_place_and_recreation() {
    let dir = std::env::temp_dir().join(format!("hs-rot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Power.log");
    let _ = std::fs::remove_file(&path);
    append(&path, "ligne 1\nligne 2\nligne 3 assez longue pour dépasser\n");
    let mut t = Tail::open(path.clone()).unwrap();
    assert_eq!(t.read_lines().unwrap().len(), 3);

    // 1) vidé sur place, puis la partie continue
    std::fs::OpenOptions::new().write(true).truncate(true).open(&path).unwrap();
    append(&path, "suite A\n");
    assert!(t.check_rotated().unwrap());
    assert_eq!(t.read_lines().unwrap(), vec!["suite A".to_string()]);

    // 2) supprimé puis recréé
    append(&path, "encore une ligne assez longue\n");
    t.read_lines().unwrap();
    std::fs::remove_file(&path).unwrap();
    append(&path, "suite B\n");
    assert!(t.check_rotated().unwrap());
    assert_eq!(t.read_lines().unwrap(), vec!["suite B".to_string()]);

    // 3) sans coupure : rien à signaler
    append(&path, "suite C\n");
    assert!(!t.check_rotated().unwrap());
    assert_eq!(t.read_lines().unwrap(), vec!["suite C".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn engine_keeps_the_game_across_a_cut() {
    // Le parser garde l'état : couper le flux au milieu d'une partie ne doit rien casser.
    use hs_core::{carddb::CardDb, engine::Engine};
    use std::sync::{Arc, RwLock};
    let Ok(dir) = std::env::var("HS_TEST_LOGS") else { return };
    let path = std::path::Path::new(&dir).join("139963_battlegrounds_perfect_game.power.log");
    let Ok(bytes) = std::fs::read(&path) else { return };
    let text = String::from_utf8_lossy(&bytes).to_string();
    let lines: Vec<&str> = text.lines().collect();
    let run = |cut: Option<usize>| {
        let mut eng = Engine::new(Arc::new(RwLock::new(CardDb::default())));
        for (i, chunk) in lines.chunks(5000).enumerate() {
            // une ligne coupée en deux au moment de la rotation est perdue : on la simule
            let skip = cut == Some(i);
            eng.feed(&chunk[usize::from(skip)..], false);
            eng.idle(false);
        }
        let st = eng.payload().state.unwrap();
        (st.history.len(), st.place)
    };
    assert_eq!(run(None), run(Some(20)));
}

#[test]
fn accent_split_between_reads_survives() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("hs_utf8_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Power.log");
    let bytes = "joueur=Dévoreur\n".as_bytes();
    let cut = bytes.iter().position(|b| *b >= 0x80).unwrap() + 1; // au milieu du « é »
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(&bytes[..cut]).unwrap();
    f.flush().unwrap();
    let mut t = hs_core::logfiles::Tail::open(path.clone()).unwrap();
    assert!(t.read_lines().unwrap().is_empty());
    f.write_all(&bytes[cut..]).unwrap();
    f.flush().unwrap();
    assert_eq!(t.read_lines().unwrap(), vec!["joueur=Dévoreur".to_string()]);
    let _ = std::fs::remove_dir_all(dir);
}
