//! Localisation du Power.log, activation du journal (log.config) et lecture en continu.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const LOG_CONFIG: &str = "[Power]\nLogLevel=1\nFilePrinting=true\nConsolePrinting=false\nScreenPrinting=false\nVerbose=true\n";

/// Emplacements d'installation habituels de Hearthstone.
pub fn default_install_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(p) = std::env::var(var) {
                v.push(PathBuf::from(p).join("Hearthstone"));
            }
        }
        for drive in ["C", "D", "E", "F"] {
            v.push(PathBuf::from(format!(r"{drive}:\Program Files (x86)\Hearthstone")));
            v.push(PathBuf::from(format!(r"{drive}:\Hearthstone")));
            v.push(PathBuf::from(format!(r"{drive}:\Games\Hearthstone")));
        }
    } else {
        v.push(PathBuf::from("/Applications/Hearthstone"));
    }
    v.dedup();
    v
}

pub fn log_config_path() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var("LOCALAPPDATA").ok().map(|p| PathBuf::from(p).join(r"Blizzard\Hearthstone\log.config"))
    } else {
        std::env::var("HOME").ok().map(|h| PathBuf::from(h).join("Library/Preferences/Blizzard/Hearthstone/log.config"))
    }
}

/// Ajoute la section [Power] au log.config si elle manque. Renvoie true si le fichier a changé.
pub fn ensure_log_config(path: &Path) -> std::io::Result<bool> {
    let content = std::fs::read_to_string(path).unwrap_or_default();
    if content.lines().any(|l| l.trim() == "[Power]") {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let sep = if !content.is_empty() && !content.ends_with('\n') { "\n" } else { "" };
    std::fs::write(path, format!("{content}{sep}{LOG_CONFIG}"))?;
    Ok(true)
}

/// Supprime la limite de 10 Mo des journaux de Hearthstone (client.config du dossier du jeu).
/// Peut échouer sans droits administrateur (Program Files) : la lecture gère de toute façon
/// la coupure du fichier.
pub fn ensure_no_log_size_limit(install_dir: &Path) -> std::io::Result<bool> {
    let path = install_dir.join("client.config");
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    if content.contains("FileSizeLimit") {
        return Ok(false);
    }
    let sep = if !content.is_empty() && !content.ends_with('\n') { "\n" } else { "" };
    std::fs::write(&path, format!("{content}{sep}[Log]\nFileSizeLimit.Int=-1\n"))?;
    Ok(true)
}

/// Le Power.log le plus récent : Logs/Hearthstone_<date>/Power.log (ou Logs/Power.log).
pub fn find_power_log(dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for d in dirs {
        let logs = d.join("Logs");
        let Ok(rd) = std::fs::read_dir(&logs) else { continue };
        let mut cands = vec![logs.join("Power.log")];
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("Hearthstone_") {
                cands.push(e.path().join("Power.log"));
            }
        }
        for p in cands {
            if let Ok(m) = std::fs::metadata(&p).and_then(|m| m.modified()) {
                if best.as_ref().is_none_or(|(t, _)| m > *t) {
                    best = Some((m, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Dossier d'installation qui contient un dossier Logs (pour savoir si Hearthstone est là).
/// Tous les Power.log présents (anciennes sessions comprises), du plus ancien au plus récent.
pub fn all_power_logs(dirs: &[PathBuf]) -> Vec<(PathBuf, std::time::SystemTime)> {
    let mut out = Vec::new();
    for d in dirs {
        let logs = d.join("Logs");
        let Ok(rd) = std::fs::read_dir(&logs) else { continue };
        let mut cands = vec![logs.join("Power.log")];
        cands.extend(rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Hearthstone_")).map(|e| e.path().join("Power.log")));
        for p in cands {
            if let Ok(t) = std::fs::metadata(&p).and_then(|m| m.modified()) {
                if !out.iter().any(|(q, _)| q == &p) {
                    out.push((p, t));
                }
            }
        }
    }
    out.sort_by_key(|(_, t)| *t);
    out
}

pub fn find_install(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().find(|d| d.join("Logs").is_dir() || d.join("Hearthstone.exe").is_file()).cloned()
}

/// Lecteur incrémental d'un fichier qui grossit (tolère les lignes coupées en deux).
pub struct Tail {
    pub path: PathBuf,
    file: File,
    pos: u64,
    /// Fin de ligne incomplète, en octets : un caractère accentué peut être coupé entre deux lectures
    partial: Vec<u8>,
}

impl Tail {
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let file = File::open(&path)?;
        Ok(Tail { path, file, pos: 0, partial: Vec::new() })
    }

    /// Hearthstone coupe ses journaux à 10 Mo : le fichier est alors vidé (ou recréé) et la
    /// partie continue dedans. On le détecte par la taille du fichier *au chemin* (et pas par
    /// notre descripteur, qui peut pointer sur l'ancien fichier) et on rouvre depuis le début,
    /// sans perdre l'état de la partie.
    pub fn check_rotated(&mut self) -> std::io::Result<bool> {
        let on_disk = std::fs::metadata(&self.path)?.len();
        let ours = self.file.metadata().map(|m| m.len()).unwrap_or(0);
        if on_disk < self.pos || ours < self.pos {
            self.file = File::open(&self.path)?;
            self.pos = 0;
            self.partial.clear();
            return Ok(true);
        }
        Ok(false)
    }

    /// Lit les nouvelles lignes complètes depuis le dernier appel.
    pub fn read_lines(&mut self) -> std::io::Result<Vec<String>> {
        let len = self.file.metadata()?.len();
        if len < self.pos {
            // fichier tronqué ou recréé
            self.pos = 0;
            self.partial.clear();
        }
        if len == self.pos {
            return Ok(Vec::new());
        }
        self.file.seek(SeekFrom::Start(self.pos))?;
        let start = self.partial.len();
        (&mut self.file).take(len - self.pos).read_to_end(&mut self.partial)?;
        self.pos += (self.partial.len() - start) as u64;
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else { return Ok(Vec::new()) };
        let rest = self.partial.split_off(end + 1);
        let done = std::mem::replace(&mut self.partial, rest);
        Ok(String::from_utf8_lossy(&done).lines().map(str::to_string).collect())
    }
}

/// Heure d'une ligne de log, en secondes depuis minuit (pour les replays).
pub fn line_seconds(line: &str) -> Option<f64> {
    let ts = line.get(2..18)?;
    let (h, rest) = ts.split_once(':')?;
    let (m, s) = rest.split_once(':')?;
    Some(h.parse::<f64>().ok()? * 3600.0 + m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?)
}
