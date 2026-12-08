//! Archétypes de la saison : les compositions qui gagnent, leurs pièces maîtresses et leurs soutiens
//! (`archetypes.json`, généré par `tools/gen_archetypes.py` depuis `tools/archetypes/<saison>.txt`).
//!
//! Le conseiller s'en sert pour voir plus loin que le prochain combat : une carte qui rapproche
//! le board d'une composition (surtout de celle qu'il est déjà en train de construire) vaut plus
//! que ses stats. La direction se lit dans les cartes qu'on a (board et main) : chaque carte
//! d'une composition y compte selon son rôle, et une composition dont le type n'est pas dans le
//! lobby est écartée.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
pub struct ArchCard {
    pub id: String,
    pub role: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Archetype {
    pub name: String,
    /// Type de serviteur demandé (« ALL » : aucun)
    pub race: String,
    /// Force de la composition (S 1, A 0,85, B 0,7, C 0,55, non classée 0,6)
    pub rating: f64,
    pub cards: Vec<ArchCard>,
    pub plan: String,
}

pub fn all() -> &'static [Archetype] {
    static A: OnceLock<Vec<Archetype>> = OnceLock::new();
    A.get_or_init(|| serde_json::from_str(include_str!("archetypes.json")).unwrap_or_default())
}

/// Poids d'une carte selon son rôle dans la composition.
pub fn weight(role: &str) -> f64 {
    match role {
        "core" => 1.0,
        "support" => 0.6,
        "early" => 0.35,
        "optional" => 0.3,
        _ => 0.0,
    }
}

/// Poids le plus fort d'une carte dans une composition (une carte peut y avoir deux rôles).
fn card_weight(a: &Archetype, base: &str) -> f64 {
    a.cards.iter().filter(|c| c.id == base).map(|c| weight(&c.role)).fold(0.0, f64::max)
}

/// La composition est-elle jouable dans ce lobby ? `lobby` : types du lobby (bits), 0 si inconnu.
/// Les 5 types du lobby ne sont sûrs qu'une fois tous vus : avant, rien n'est écarté.
fn allowed(a: &Archetype, lobby: u16) -> bool {
    let known = (lobby & !(1 << 11)).count_ones();
    known < 5 || a.race == "ALL" || crate::sim::engine::race_bits(&[a.race.as_str()]) & lobby != 0
}

/// Avancement d'une composition : somme des poids des cartes distinctes qu'on en a.
fn fit(a: &Archetype, have: &HashSet<&str>) -> f64 {
    let ids: HashSet<&str> = a.cards.iter().filter(|c| weight(&c.role) > 0.0).map(|c| c.id.as_str()).collect();
    ids.into_iter().filter(|id| have.contains(id)).map(|id| card_weight(a, id)).sum()
}

/// Valeur « de direction » d'un ensemble de cartes (identifiants de base), en équivalent PV : la
/// composition la plus avancée compte en entier, la deuxième pour un quart. Elle croît plus vite
/// que l'avancement (deux pièces maîtresses valent plus que deux fois une), et pèse plus en
/// milieu et fin de partie, quand on peut encore la finir.
pub fn value(bases: &[&str], lobby: u16, turn: i64) -> f64 {
    let have: HashSet<&str> = bases.iter().copied().collect();
    let mut v: Vec<f64> = all()
        .iter()
        .filter(|a| allowed(a, lobby))
        .map(|a| {
            let f = fit(a, &have);
            a.rating * f * (1.0 + 0.3 * f)
        })
        .collect();
    v.sort_by(|a, b| b.total_cmp(a));
    let raw = v.first().copied().unwrap_or(0.0) + 0.25 * v.get(1).copied().unwrap_or(0.0);
    let scale = match turn {
        ..=3 => 0.6,
        4..=6 => 1.0,
        7..=10 => 1.4,
        _ => 1.2,
    };
    raw * scale
}

/// Une composition vers laquelle on va, pour l'affichage.
#[derive(Clone, Debug, Serialize)]
pub struct Direction {
    pub name: String,
    pub race: String,
    pub rating: f64,
    /// Avancement (somme des poids des cartes qu'on en a)
    pub fit: f64,
    /// Part des pièces maîtresses et soutiens déjà là (0 à 1)
    pub progress: f64,
    /// Pièces qu'on a, et pièces maîtresses et soutiens qui manquent (nom, identifiant)
    pub have: Vec<String>,
    pub missing: Vec<(String, String)>,
    pub plan: String,
}

/// Les compositions les plus avancées (au plus `n`), avec ce qu'il manque.
pub fn directions(bases: &[&str], lobby: u16, n: usize) -> Vec<Direction> {
    let have: HashSet<&str> = bases.iter().copied().collect();
    let mut out: Vec<Direction> = all()
        .iter()
        .filter(|a| allowed(a, lobby))
        .map(|a| {
            let mut seen = HashSet::new();
            let mut missing = Vec::new();
            for c in a.cards.iter().filter(|c| matches!(c.role.as_str(), "core" | "support")) {
                if !have.contains(c.id.as_str()) && seen.insert(c.id.as_str()) {
                    missing.push((c.name.clone(), c.id.clone()));
                }
            }
            let mut got = HashSet::new();
            let have_names = a.cards.iter().filter(|c| have.contains(c.id.as_str()) && weight(&c.role) > 0.0 && got.insert(c.id.as_str())).map(|c| c.name.clone()).collect();
            let keys: HashSet<&str> = a.cards.iter().filter(|c| matches!(c.role.as_str(), "core" | "support")).map(|c| c.id.as_str()).collect();
            let total: f64 = keys.iter().map(|id| card_weight(a, id)).sum();
            let got: f64 = keys.iter().filter(|id| have.contains(*id)).map(|id| card_weight(a, id)).sum();
            let progress = if total > 0.0 { got / total } else { 0.0 };
            Direction { name: a.name.clone(), race: a.race.clone(), rating: a.rating, fit: fit(a, &have), progress, have: have_names, missing, plan: a.plan.clone() }
        })
        .filter(|d| d.fit > 0.0)
        .collect();
    out.sort_by(|a, b| (b.fit * b.rating).total_cmp(&(a.fit * a.rating)));
    out.truncate(n);
    out
}

/// Le rôle d'une carte dans la composition où elle compte le plus pour ce board, en clair
/// (« pièce maîtresse de Goldrinn (Deathrattle) »).
pub fn role_of(base: &str, bases: &[&str], lobby: u16) -> Option<String> {
    let have: HashSet<&str> = bases.iter().copied().collect();
    let (a, w) = all()
        .iter()
        .filter(|a| allowed(a, lobby))
        .map(|a| (a, card_weight(a, base)))
        .filter(|(_, w)| *w > 0.0)
        .max_by(|(a, w), (b, v)| (a.rating * (fit(a, &have) + w)).total_cmp(&(b.rating * (fit(b, &have) + v))))?;
    let role = if w >= 1.0 {
        "pièce maîtresse"
    } else if w >= 0.6 {
        "soutien"
    } else {
        "bonus"
    };
    Some(format!("{role} de {}", a.name))
}

/// Priorité d'une carte de la taverne distordue pour les compositions en cours (0 si aucune).
pub fn timewarp_priority(base: &str, bases: &[&str], lobby: u16) -> f64 {
    let have: HashSet<&str> = bases.iter().copied().collect();
    all()
        .iter()
        .filter(|a| allowed(a, lobby) && a.cards.iter().any(|c| c.id == base && matches!(c.role.as_str(), "minor" | "major")))
        .map(|a| a.rating * fit(a, &have).min(3.0))
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_loads_and_core_pieces_pull_value() {
        assert!(all().len() >= 10);
        let crasher = "BG30_129";
        let macaw = "BGS_078";
        let lone = value(&[macaw], 0, 8);
        let both = value(&[macaw, crasher], 0, 8);
        assert!(both > 2.0 * lone - 1e-9, "{lone} {both}");
        assert_eq!(value(&["NOPE"], 0, 8), 0.0);
        let d = directions(&[macaw, crasher], 0, 3);
        assert!(d[0].name.contains("Catacomb Crasher"));
        assert!(!d[0].missing.is_empty());
    }
}
