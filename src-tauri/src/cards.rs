//! Téléchargement et cache de la base de cartes (HearthstoneJSON, en français).

use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime};

use hs_core::carddb::{CardDb, API_URL};

const LOCALE: &str = "frFR";
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);

/// Charge la base depuis le cache, en la retéléchargeant si elle a plus d'un jour.
/// Hors ligne, on garde l'ancien cache ; sans cache, l'app tourne avec les ID de cartes.
pub fn load(cache_dir: &Path) -> Option<CardDb> {
    let path = cache_dir.join(format!("cards_{LOCALE}.json"));
    let stale = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() > MAX_AGE)
        .unwrap_or(true);
    if stale {
        match download() {
            Ok(bytes) => {
                let _ = std::fs::create_dir_all(cache_dir);
                if let Err(e) = std::fs::write(&path, &bytes) {
                    log::warn!("Écriture du cache de cartes impossible : {e}");
                }
                log::info!("Base de cartes téléchargée ({} Ko)", bytes.len() / 1024);
            }
            Err(e) => log::warn!("Téléchargement de la base de cartes impossible : {e}"),
        }
    }
    let bytes = std::fs::read(&path).ok()?;
    match CardDb::from_json(&bytes) {
        Ok(db) => {
            log::info!("Base de cartes : {} cartes", db.len());
            Some(db)
        }
        Err(e) => {
            log::error!("Cache de cartes illisible : {e}");
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}

fn download() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let url = API_URL.replace("{locale}", LOCALE);
    let resp = ureq::get(&url).timeout(Duration::from_secs(60)).set("User-Agent", "hs-analyzer").call()?;
    let mut bytes = Vec::new();
    resp.into_reader().take(200 * 1024 * 1024).read_to_end(&mut bytes)?;
    CardDb::from_json(&bytes)?; // validation avant d'écraser le cache
    Ok(bytes)
}
