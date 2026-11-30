//! Thread de surveillance : suit le Power.log, nourrit le moteur et pousse l'état à l'interface.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use hs_core::engine::Engine;
use hs_core::logfiles::{ensure_log_config, find_install, find_power_log, log_config_path, Tail};
use tauri::{AppHandle, Emitter};

use crate::settings::Settings;

const POLL: Duration = Duration::from_millis(80);
/// Délai sans nouvelle ligne avant de considérer le log « calme »
const IDLE_AFTER: Duration = Duration::from_millis(150);
const EMIT_EVERY: Duration = Duration::from_millis(100);
const LOOK_FOR_LOG_EVERY: Duration = Duration::from_secs(2);

pub fn spawn(app: AppHandle, engine: Arc<Mutex<Engine>>, settings: Arc<RwLock<Settings>>) {
    std::thread::Builder::new()
        .name("log-watcher".into())
        .spawn(move || run(app, engine, settings))
        .expect("thread de surveillance");
}

fn status(engine: &Mutex<Engine>, s: String) {
    let mut e = engine.lock().unwrap();
    if e.status != s {
        log::info!("{s}");
        e.set_status(s);
    }
}

fn run(app: AppHandle, engine: Arc<Mutex<Engine>>, settings: Arc<RwLock<Settings>>) {
    // Le jeu n'écrit le Power.log que si log.config le demande.
    match log_config_path().map(|p| (ensure_log_config(&p), p)) {
        Some((Ok(true), p)) => {
            log::info!("Journal activé dans {}", p.display());
            status(&engine, "Journal de Hearthstone activé : redémarre Hearthstone s'il est ouvert.".into());
        }
        Some((Err(e), p)) => log::error!("Impossible d'écrire {} : {e}", p.display()),
        _ => {}
    }

    let mut tail: Option<Tail> = None;
    let mut last_look = Instant::now() - LOOK_FOR_LOG_EVERY;
    let mut last_data = Instant::now();
    let mut idle_sent = true;
    let mut last_emit = Instant::now() - EMIT_EVERY;

    loop {
        if last_look.elapsed() >= LOOK_FOR_LOG_EVERY {
            last_look = Instant::now();
            let dirs: Vec<PathBuf> = settings.read().unwrap().install_dirs();
            match find_power_log(&dirs) {
                Some(path) if tail.as_ref().map_or(true, |t| t.path != path) => {
                    tail = open_and_catch_up(&engine, path);
                }
                None if tail.is_none() => {
                    let msg = if find_install(&dirs).is_some() {
                        "En attente d'une partie : lance une partie de Battlegrounds."
                    } else {
                        "Hearthstone introuvable : indique son dossier dans les réglages."
                    };
                    status(&engine, msg.into());
                }
                _ => {}
            }
        }

        if let Some(t) = tail.as_mut() {
            match t.read_lines() {
                Ok(lines) if !lines.is_empty() => {
                    engine.lock().unwrap().feed(&lines, true);
                    last_data = Instant::now();
                    idle_sent = false;
                }
                Ok(_) => {}
                Err(e) => {
                    log::warn!("Lecture du log interrompue : {e}");
                    tail = None;
                }
            }
        }
        if !idle_sent && last_data.elapsed() >= IDLE_AFTER {
            engine.lock().unwrap().idle(true);
            idle_sent = true;
        }

        if last_emit.elapsed() >= EMIT_EVERY {
            let mut e = engine.lock().unwrap();
            if e.take_dirty() {
                let payload = serde_json::to_value(e.payload()).unwrap_or_default();
                drop(e);
                let _ = app.emit("payload", payload);
                last_emit = Instant::now();
            }
        }
        std::thread::sleep(POLL);
    }
}

/// Ouvre un nouveau Power.log et relit ce qu'il contient déjà (sans calculs lourds).
fn open_and_catch_up(engine: &Mutex<Engine>, path: PathBuf) -> Option<Tail> {
    let mut t = match Tail::open(path.clone()) {
        Ok(t) => t,
        Err(e) => {
            log::warn!("Ouverture de {} impossible : {e}", path.display());
            return None;
        }
    };
    let started = Instant::now();
    let lines = t.read_lines().unwrap_or_default();
    let mut e = engine.lock().unwrap();
    e.reset();
    e.feed(&lines, false);
    e.idle(false);
    e.set_status(format!("En direct : {}", path.display()));
    log::info!("{} lignes rattrapées en {} ms ({})", lines.len(), started.elapsed().as_millis(), path.display());
    Some(t)
}
