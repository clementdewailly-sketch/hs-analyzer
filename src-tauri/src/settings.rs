//! Réglages de l'utilisateur, enregistrés en JSON dans le dossier de configuration de l'app.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Dossier d'installation de Hearthstone, si la détection automatique échoue
    pub hearthstone_dir: Option<String>,
    /// Modèle Ollama utilisé par Bob (défaut : qwen3:8b)
    pub bob_model: Option<String>,
    /// Bob commente le plan à chaque tour
    pub bob_comments: bool,
    /// Le labo simule des parties en arrière-plan (place prévue en partie)
    pub lab_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { hearthstone_dir: None, bob_model: None, bob_comments: true, lab_enabled: true }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    pub fn install_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.hearthstone_dir.iter().map(PathBuf::from).collect();
        dirs.extend(hs_core::logfiles::default_install_dirs());
        dirs
    }
}
