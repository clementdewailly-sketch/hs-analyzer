//! Rejoue de vrais Power.log. Les logs ne sont pas versionnés : indiquer leur dossier avec
//! HS_TEST_LOGS=<dossier> (tous les fichiers *.log / Power.log y sont pris, récursivement).
//! Sans la variable, le test est ignoré.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use hs_core::carddb::CardDb;
use hs_core::engine::Engine;

fn logs(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            logs(&p, out);
        } else if p.extension().map_or(false, |x| x == "log") && p.to_string_lossy().contains("ower") {
            out.push(p);
        }
    }
}

#[test]
fn replays_detect_battlegrounds_and_combats() {
    let Ok(dir) = std::env::var("HS_TEST_LOGS") else {
        eprintln!("HS_TEST_LOGS non défini : test ignoré");
        return;
    };
    let mut files = Vec::new();
    logs(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "aucun log trouvé dans {dir}");
    for f in files {
        let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap()).to_string();
        let lines: Vec<&str> = text.lines().collect();
        let mut eng = Engine::new(Arc::new(RwLock::new(CardDb::default())));
        // Lots de taille irrégulière : les paquets du log sont coupés n'importe où
        for (i, chunk) in lines.chunks(173).enumerate() {
            eng.feed(chunk, i * 173 > lines.len() / 2);
            eng.idle(true);
        }
        let p = eng.payload();
        assert_eq!(p.mode, "battlegrounds", "{f:?}");
        let st = p.state.unwrap();
        assert!(!st.leaderboard.is_empty(), "{f:?} : classement vide");
        assert!(!st.history.is_empty() || st.turn <= 1, "{f:?} : aucun combat détecté en {} tours", st.turn);
    }
}
