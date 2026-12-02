//! Le labo de Bob en tâche de fond : il joue des parties simulées (calées sur les vraies, avec
//! les effets mesurés dans tes parties) pour remplir la table de place prévue affichée en partie.
//! Il s'active et se désactive dans les réglages ; il tourne doucement (une rafale de parties,
//! puis une pause) pour ne pas gêner le jeu.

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
        let mut table: Forecast = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        GAMES.store(table.games, Ordering::Relaxed);
        if table.games > 0 {
            forecast::set(table.clone());
        }
        std::thread::sleep(Duration::from_secs(30));
        let mut saved = Instant::now();
        loop {
            if !settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled || cards.read().unwrap_or_else(|e| e.into_inner()).is_empty() {
                RUNNING.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            RUNNING.store(true, Ordering::Relaxed);
            // Le labo avec les cartes, les textes lus et les effets mesurés du moment
            let mut fx = Effects::new();
            {
                let db = cards.read().unwrap_or_else(|e| e.into_inner());
                fx.load_cards(&db.golden_to_base, db.sim_cards());
                fx.load_texts(db.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
            }
            let pool = Pool::from_effects(&fx);
            let text = pool.cards.iter().filter_map(|c| cardtext::get(&c.id).map(|t| (c.id.clone(), t))).collect();
            let (tavern, boost) = {
                let b = brain.lock().unwrap_or_else(|e| e.into_inner());
                (b.tavern.clone(), b.shop_boost.clone())
            };
            let arena = Arena::new(Arena::default_config(), &pool, &fx).with_text(text, cardtext::TEXT_FACTOR).with_measured(tavern, boost);
            for _ in 0..REFRESH {
                if !settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled {
                    break;
                }
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    for _ in 0..BATCH {
                        let seed = table.games.wrapping_mul(7919).wrapping_add(17);
                        arena.feed(&mut table, seed);
                    }
                }));
                if r.is_err() {
                    log::error!("labo : une partie simulée a échoué");
                }
                GAMES.store(table.games, Ordering::Relaxed);
                forecast::set(table.clone());
                if saved.elapsed() > Duration::from_secs(300) {
                    let _ = std::fs::write(&path, serde_json::to_string(&table).unwrap_or_default());
                    saved = Instant::now();
                }
                std::thread::sleep(PAUSE);
            }
        }
    });
}
