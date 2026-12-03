//! Plugins : chaque fonctionnalité d'analyse est un plugin qui réagit aux événements
//! du tracker et publie des conseils.
//!
//! Ajouter un plugin = créer un fichier dans ce dossier, implémenter `Plugin`,
//! puis l'ajouter à `all()` ci-dessous.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::bg::{BgEvent, BgTracker};
use crate::powerlog::Game;
use crate::sim::Effects;

pub mod ai;
pub mod combat_sim;
pub mod recorder;
pub mod tavern;

pub fn all() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(combat_sim::CombatSim::new(5000)), Box::new(tavern::Tavern::new()), Box::new(recorder::Recorder::new())]
}

#[derive(Clone, Debug, Serialize)]
pub struct Advice {
    pub plugin: &'static str,
    pub key: &'static str,
    pub title: String,
    pub text: String,
    /// info | good | warn | danger
    pub level: &'static str,
    pub data: Value,
    /// horodatage (ms depuis l'époque Unix)
    pub ts: u64,
}

static LIVE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Note qu'une partie se joue en direct (ou qu'elle vient de finir).
pub fn mark_live(playing: bool) {
    LIVE_MS.store(if playing { now_ms() } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

/// Une partie est-elle en cours ? (dernier événement en direct il y a moins de 3 minutes)
pub fn in_game() -> bool {
    let t = LIVE_MS.load(std::sync::atomic::Ordering::Relaxed);
    t > 0 && now_ms().saturating_sub(t) < 180_000
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub type AdviceStore = BTreeMap<(&'static str, &'static str), Advice>;

/// Ce qu'un plugin voit et peut faire pendant un événement.
pub struct Ctx<'a> {
    pub game: &'a Game,
    pub tracker: &'a BgTracker,
    pub fx: &'a Effects,
    /// Le même, partageable avec un thread de calcul
    pub fx_shared: &'a std::sync::Arc<std::sync::RwLock<Effects>>,
    /// false pendant le rattrapage d'un log déjà écrit : éviter les calculs lourds
    pub live: bool,
    /// Dossier où enregistrer les parties (None = pas d'enregistrement)
    pub record_dir: Option<&'a std::path::Path>,
    pub(crate) advice: &'a mut AdviceStore,
}

impl Ctx<'_> {
    pub fn advise(&mut self, plugin: &'static str, key: &'static str, title: String, text: String, level: &'static str, data: Value) {
        self.advice.insert((plugin, key), Advice { plugin, key, title, text, level, data, ts: now_ms() });
    }
    pub fn clear(&mut self, plugin: &'static str, key: &'static str) {
        self.advice.remove(&(plugin, key));
    }
    /// Conseil publié par un plugin (lecture).
    pub fn get(&self, plugin: &'static str, key: &'static str) -> Option<&Advice> {
        self.advice.get(&(plugin, key))
    }
    /// Conseil publié par un plugin (pour l'enrichir).
    pub fn get_mut(&mut self, plugin: &'static str, key: &'static str) -> Option<&mut Advice> {
        self.advice.get_mut(&(plugin, key))
    }
}

pub trait Plugin: Send {
    fn name(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn on_event(&mut self, ev: &BgEvent, ctx: &mut Ctx);
    /// Appelé souvent : récupère les résultats de calculs en arrière-plan.
    /// Renvoie vrai si des conseils ont changé.
    fn poll(&mut self, _ctx: &mut Ctx) -> bool {
        false
    }
}
