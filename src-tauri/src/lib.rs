//! Application de bureau : fenêtre, surveillance du log, base de cartes, mises à jour.

mod bob;
mod cards;
mod labo;
mod learn;
mod settings;
mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use hs_core::carddb::CardDb;
use hs_core::engine::Engine;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::UpdaterExt;

use settings::Settings;

struct AppState {
    engine: Arc<Mutex<Engine>>,
    settings: Arc<RwLock<Settings>>,
    settings_path: PathBuf,
    brain: hs_core::ai::SharedBrain,
    cards: Arc<RwLock<CardDb>>,
}

#[tauri::command]
fn get_payload(state: State<AppState>) -> serde_json::Value {
    serde_json::to_value(state.engine.lock().unwrap_or_else(|e| e.into_inner()).payload()).unwrap_or_default()
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Enregistre le dossier de Hearthstone choisi par l'utilisateur.
#[tauri::command]
fn set_hearthstone_dir(state: State<AppState>, dir: String) -> Result<bool, String> {
    let dir = dir.trim().trim_matches('"').to_string();
    let found = PathBuf::from(&dir).join("Logs").is_dir() || PathBuf::from(&dir).join("Hearthstone.exe").is_file();
    let mut s = state.settings.write().unwrap_or_else(|e| e.into_inner());
    s.hearthstone_dir = if dir.is_empty() { None } else { Some(dir) };
    s.save(&state.settings_path).map_err(|e| e.to_string())?;
    Ok(found)
}

#[tauri::command]
fn bob_status(state: State<AppState>) -> bob::BobStatus {
    bob::status(&state.settings)
}

#[tauri::command]
fn bob_ask(app: AppHandle, state: State<AppState>, question: String, history: Vec<bob::Msg>) -> u64 {
    bob::ask(app, state.engine.clone(), state.settings.clone(), question, history)
}

/// Bob sans Ollama : les questions toutes prêtes.
#[tauri::command]
fn bob_questions() -> Vec<(&'static str, &'static str)> {
    hs_core::ai::quick::QUESTIONS.to_vec()
}

/// Bob sans Ollama : la réponse de l'app à une question toute prête.
#[tauri::command]
fn bob_quick(state: State<AppState>, id: String) -> String {
    let payload = state.engine.lock().unwrap_or_else(|e| e.into_inner()).payload();
    hs_core::ai::quick::answer(&id, &payload)
}

/// Le labo : activé ou non, parties simulées, en train de tourner.
#[tauri::command]
fn lab_status(state: State<AppState>) -> serde_json::Value {
    use std::sync::atomic::Ordering;
    serde_json::json!({
        "enabled": state.settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled,
        "games": labo::GAMES.load(Ordering::Relaxed),
        "running": labo::RUNNING.load(Ordering::Relaxed),
    })
}

/// Écran « Progrès » : tes parties, les conseils suivis, ce que l'IA et le labo ont appris.
#[tauri::command]
fn player_stats(state: State<AppState>) -> serde_json::Value {
    use std::sync::atomic::Ordering;
    let mut v = state.brain.lock().unwrap_or_else(|e| e.into_inner()).progress();
    let db = state.cards.read().unwrap_or_else(|e| e.into_inner());
    if let Some(games) = v["games"].as_array_mut() {
        for g in games {
            let art = db.art(g["hero"].as_str().unwrap_or(""));
            g["art"] = art.into();
        }
    }
    v["lab"] = serde_json::json!({
        "enabled": state.settings.read().unwrap_or_else(|e| e.into_inner()).lab_enabled,
        "games": labo::GAMES.load(Ordering::Relaxed),
        "running": labo::RUNNING.load(Ordering::Relaxed),
    });
    v
}

/// Plein écran (F11) : la fenêtre couvre tout l'écran, barre des tâches comprise.
#[tauri::command]
fn toggle_fullscreen(window: tauri::WebviewWindow) -> Result<bool, String> {
    let on = !window.is_fullscreen().map_err(|e| e.to_string())?;
    window.set_fullscreen(on).map_err(|e| e.to_string())?;
    Ok(on)
}

#[tauri::command]
fn lab_settings(state: State<AppState>, enabled: bool) -> Result<(), String> {
    let mut s = state.settings.write().unwrap_or_else(|e| e.into_inner());
    s.lab_enabled = enabled;
    s.save(&state.settings_path).map_err(|e| e.to_string())
}

#[tauri::command]
fn bob_pull(app: AppHandle, model: String) {
    bob::pull(app, model);
}

/// Réglages de Bob : modèle et commentaires automatiques.
#[tauri::command]
fn bob_settings(state: State<AppState>, model: String, comments: bool) -> Result<(), String> {
    let mut s = state.settings.write().unwrap_or_else(|e| e.into_inner());
    s.bob_model = if model.trim().is_empty() { None } else { Some(model.trim().to_string()) };
    s.bob_comments = comments;
    s.save(&state.settings_path).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone() }))
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let Some(update) = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())? else {
        return Ok(());
    };
    log::info!("Installation de la version {}", update.version);
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .clear_targets()
                .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                .level(log::LevelFilter::Info)
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir { file_name: Some("analyseur".into()) }))
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout))
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            let settings_path = config_dir.join("settings.json");
            let settings = Arc::new(RwLock::new(Settings::load(&settings_path)));

            let cards = Arc::new(RwLock::new(CardDb::default()));
            let data_dir = app.path().app_local_data_dir()?;
            let ia_dir = data_dir.join("ia");
            let brain = hs_core::ai::Brain::shared(&ia_dir);
            let mut eng = Engine::new(cards.clone());
            // Chaque partie est enregistrée tour par tour (base des futurs debriefs).
            eng.set_record_dir(data_dir.join("parties"));
            // L'IA locale apprend de chaque combat et surveille l'analyseur.
            eng.attach_ai(brain.clone());
            let engine = Arc::new(Mutex::new(eng));
            app.manage(AppState { engine: engine.clone(), settings: settings.clone(), settings_path, brain: brain.clone(), cards: cards.clone() });

            // Base de cartes en arrière-plan : l'app démarre tout de suite, les noms arrivent ensuite.
            {
                let (cards, engine) = (cards.clone(), engine.clone());
                std::thread::spawn(move || {
                    if let Some(db) = cards::load(&cache_dir) {
                        engine.lock().unwrap_or_else(|e| e.into_inner()).on_cards_loaded(&db);
                        *cards.write().unwrap_or_else(|e| e.into_inner()) = db;
                    }
                });
            }

            watch::spawn(app.handle().clone(), engine, settings.clone(), brain.clone(), ia_dir.clone());
            labo::spawn(cards.clone(), brain.clone(), settings.clone(), ia_dir);
            learn::spawn(cards.clone(), brain, settings);
            log::info!("Analyseur HS {} démarré", app.package_info().version);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_payload,
            get_settings,
            set_hearthstone_dir,
            app_version,
            check_update,
            install_update,
            bob_status,
            bob_ask,
            bob_questions,
            bob_quick,
            lab_status,
            lab_settings,
            player_stats,
            toggle_fullscreen,
            bob_pull,
            bob_settings
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de l'application");
}
