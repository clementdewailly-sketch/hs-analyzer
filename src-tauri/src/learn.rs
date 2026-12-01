//! Apprentissage en tâche de fond : l'IA rejoue les anciens journaux de Hearthstone qu'elle
//! n'a pas encore vus, puis repasse toutes les 10 minutes (une session qui vient de se
//! terminer devient un ancien journal). La session en cours est apprise en direct.

use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

use hs_core::ai::SharedBrain;
use hs_core::carddb::CardDb;
use hs_core::engine::Engine;
use hs_core::logfiles::all_power_logs;

use crate::settings::Settings;

pub fn spawn(cards: Arc<RwLock<CardDb>>, brain: SharedBrain, settings: Arc<RwLock<Settings>>) {
    let _ = std::thread::Builder::new().name("apprentissage".into()).spawn(move || {
        // On laisse l'app démarrer et la base de cartes se charger.
        std::thread::sleep(Duration::from_secs(20));
        for _ in 0..120 {
            if !cards.read().unwrap_or_else(|e| e.into_inner()).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        loop {
            learn_once(&cards, &brain, &settings);
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

fn learn_once(cards: &Arc<RwLock<CardDb>>, brain: &SharedBrain, settings: &Arc<RwLock<Settings>>) {
    {
        let dirs = settings.read().unwrap_or_else(|e| e.into_inner()).install_dirs();
        let mut logs = all_power_logs(&dirs);
        logs.pop(); // le plus récent est la session suivie en direct
        for (path, modified) in logs {
            // Un journal modifié il y a moins d'une minute est peut-être encore ouvert.
            if SystemTime::now().duration_since(modified).unwrap_or_default() < Duration::from_secs(60) {
                continue;
            }
            let key = path.display().to_string();
            if brain.lock().unwrap_or_else(|e| e.into_inner()).processed_logs.contains(&key) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let before = brain.lock().unwrap_or_else(|e| e.into_inner()).combats;
            let mut eng = Engine::learner(cards.clone(), brain.clone());
            {
                let db = cards.read().unwrap_or_else(|e| e.into_inner());
                eng.on_cards_loaded(&db);
            }
            let lines: Vec<&str> = text.lines().collect();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for chunk in lines.chunks(2000) {
                    eng.feed(chunk, true);
                    eng.idle(true);
                    std::thread::sleep(Duration::from_millis(2)); // priorité basse
                }
            }));
            let mut b = brain.lock().unwrap_or_else(|e| e.into_inner());
            b.processed_logs.insert(key.clone());
            if r.is_err() {
                b.issue("erreur", &format!("apprentissage:{key}"), 3, "Erreur pendant l'apprentissage".into(),
                    format!("Le rejeu de {key} a planté : voir erreurs.log."), serde_json::Value::Null);
            }
            log::info!("IA : {} combats appris de {key}", b.combats - before);
            b.save();
        }
    }
}
