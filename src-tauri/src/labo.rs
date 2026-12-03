//! Le labo de Bob en tâche de fond : il joue des parties simulées (calées sur les vraies, avec
//! les effets mesurés dans tes parties) pour remplir la table de place prévue affichée en partie.
//! Il s'active et se désactive dans les réglages ; il tourne doucement (une rafale de parties,
//! puis une pause) pour ne pas gêner le jeu. Hors partie, il fait aussi les essais des
//! spécialistes (conseiller contre bot, primes de synergie).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use hs_core::ai::SharedBrain;
use hs_core::bg::cardtext;
use hs_core::bg::pool::Pool;
use hs_core::carddb::CardDb;
use hs_core::lab::forecast::{self, Forecast};
use hs_core::lab::Arena;
use hs_core::sim::Effects;

use crate::settings::Settings;

/// Parties jouées par le labo (toutes sessions confondues) et état du fil.
pub static GAMES: AtomicU64 = AtomicU64::new(0);
pub static RUNNING: AtomicBool = AtomicBool::new(false);

/// Parties par rafale, pause entre deux rafales, rafales avant de rafraîchir les effets mesurés.
const BATCH: u64 = 20;
const PAUSE: Duration = Duration::from_millis(1500);
const REFRESH: u32 = 15;

pub fn spawn(cards: Arc<RwLock<CardDb>>, brain: SharedBrain, settings: Arc<RwLock<Settings>>, dir: PathBuf) {
    let _ = std::thread::Builder::new().name("labo".into()).spawn(move || {
        let path = dir.join("labo.json");
        let cfg_path = dir.join("labo_config.json");
        // Le calage du dépôt, puis ce que le recalage sur tes parties en a fait
        let mut cfg = std::fs::read_to_string(&cfg_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(Arena::default_config);
        let mut table: Forecast = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let duo_path = dir.join("labo_duo.json");
        let mut duo: Forecast = std::fs::read_to_string(&duo_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(Forecast::duo);
        GAMES.store(table.games + duo.games, Ordering::Relaxed);
        if table.games > 0 {
            forecast::set(table.clone());
        }
        if duo.games > 0 {
            forecast::set(duo.clone());
        }
        std::thread::sleep(Duration::from_secs(30));
        let mut saved = Instant::now();
        let mut trials: u64 = 0;
        loop {
            if !settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled || cards.read().unwrap_or_else(|e| e.into_inner()).is_empty() {
                RUNNING.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            RUNNING.store(true, Ordering::Relaxed);
            // Le labo avec les cartes, les textes lus et les effets mesurés du moment
            let mut fx = Effects::new();
            let spells: Vec<(String, i32)> = {
                let db = cards.read().unwrap_or_else(|e| e.into_inner());
                fx.load_cards(&db.golden_to_base, db.sim_cards());
                fx.load_texts(db.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
                db.cards.values().filter(|c| c.kind == "BATTLEGROUND_SPELL" && (1..=6).contains(&c.tech_level)).map(|c| (c.id.clone(), c.tech_level)).collect()
            };
            let spell_text = spells.iter().filter_map(|(id, _)| cardtext::get(id).map(|t| (id.clone(), t))).collect();
            let pool = Pool::from_effects(&fx);
            let text = pool.cards.iter().filter_map(|c| cardtext::get(&c.id).map(|t| (c.id.clone(), t))).collect();
            let (tavern, boost, real) = {
                let b = brain.lock().unwrap_or_else(|e| e.into_inner());
                (b.tavern.clone(), b.shop_boost.clone(), b.growth.clone())
            };
            let mut seen: Vec<(usize, f64)> = Vec::new();
            let mut arena = Arena::new(cfg.clone(), &pool, &fx).with_text(text, cardtext::TEXT_FACTOR).with_measured(tavern, boost).with_spells(spells.clone(), spell_text);
            for _ in 0..REFRESH {
                if !settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled {
                    break;
                }
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    arena.duo = false;
                    for _ in 0..BATCH {
                        let seed = table.games.wrapping_mul(7919).wrapping_add(17);
                        seen.extend(arena.feed(&mut table, seed));
                    }
                    // Quelques parties en Duo, pour la place prévue des équipes
                    arena.duo = true;
                    for _ in 0..BATCH / 4 {
                        let seed = duo.games.wrapping_mul(6007).wrapping_add(29);
                        arena.feed(&mut duo, seed);
                    }
                }));
                if r.is_err() {
                    log::error!("labo : une partie simulée a échoué");
                }
                GAMES.store(table.games + duo.games, Ordering::Relaxed);
                forecast::set(table.clone());
                forecast::set(duo.clone());
                if saved.elapsed() > Duration::from_secs(300) {
                    let _ = std::fs::write(&path, serde_json::to_string(&table).unwrap_or_default());
                    let _ = std::fs::write(&duo_path, serde_json::to_string(&duo).unwrap_or_default());
                    saved = Instant::now();
                }
                std::thread::sleep(PAUSE);
            }
            // Les spécialistes : écart du labo à tes parties, et (hors partie) un essai du conseiller
            // contre un bot ordinaire, avec une prime de synergie à l'essai, sur une même partie.
            brain.lock().unwrap_or_else(|e| e.into_inner()).experts.labo.observe_gaps(Arena::gaps(&seen, &real, 8, cfg.scaling.len()));
            if settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled && !hs_core::plugins::in_game() {
                let w = brain.lock().unwrap_or_else(|e| e.into_inner()).experts.synergies.next_weight();
                trials += 1;
                let seed = trials.wrapping_mul(104_729).wrapping_add(table.games);
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| arena.trial(seed, w))) {
                    Ok([bot, advisor, with]) => {
                        let mut b = brain.lock().unwrap_or_else(|e| e.into_inner());
                        b.experts.labo.trial(bot, advisor);
                        b.experts.synergies.trial(w, advisor, with);
                        if trials % 10 == 0 {
                            b.save();
                        }
                    }
                    Err(_) => log::error!("labo : un essai des spécialistes a échoué"),
                }
            }
            // Recalage : le labo se rapproche des boards réellement vus dans tes parties
            if let Some(gap) = Arena::recalibrate(&mut cfg, &seen, &real, 8) {
                log::info!("labo : recalé sur tes parties (écart moyen x{gap:.2})");
                let _ = std::fs::write(&cfg_path, serde_json::to_string(&cfg).unwrap_or_default());
            }
        }
    });
}
