//! Ce que le labo apprend pour la partie en cours : d'où finissent les joueurs selon le tour,
//! la force de leur board (comparée aux boards typiques de ce tour) et leurs PV.
//!
//! Le labo joue des parties en tâche de fond et remplit cette table ; l'app la consulte à chaque
//! tour pour afficher une place prévue.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::bg::projection;

const ROUNDS: usize = 16;
const STRENGTH: usize = 10;
const HP: usize = 4;

/// Une case : nombre de joueurs, somme des places finales, nombre de top 4.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Cell {
    pub n: u32,
    pub place: u64,
    pub top4: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forecast {
    /// Parties jouées par le labo
    pub games: u64,
    cells: Vec<Cell>,
    /// Duo : places d'équipe (1 à 4), « top 4 » compte alors les deux premières places, et les
    /// PV (partagés, ~60 au départ) comptent pour moitié
    #[serde(default)]
    pub duo: bool,
}

impl Default for Forecast {
    fn default() -> Self {
        Forecast { games: 0, cells: vec![Cell::default(); ROUNDS * STRENGTH * HP], duo: false }
    }
}

impl Forecast {
    pub fn duo() -> Self {
        Forecast { duo: true, ..Default::default() }
    }

    fn hp(&self, hp: i32) -> i32 {
        if self.duo {
            hp / 2
        } else {
            hp
        }
    }
}

/// Force du board : la part des boards typiques de ce tour qu'il dépasse (0 à 1), d'après les
/// stats moyennes par serviteur.
pub fn strength(round: i64, avg: f64) -> f64 {
    strength_with(&projection::growth(), round, avg)
}

pub fn strength_with(g: &projection::Growth, round: i64, avg: f64) -> f64 {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    if avg <= g.quantile(round, 0.0) {
        return 0.05;
    }
    if avg >= g.quantile(round, 1.0) {
        return 0.95;
    }
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if g.quantile(round, mid) < avg {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

fn hp_bucket(hp: i32) -> usize {
    match hp {
        ..=10 => 0,
        11..=20 => 1,
        21..=30 => 2,
        _ => 3,
    }
}

fn index(round: i64, strength: f64, hp: i32) -> usize {
    let r = (round.clamp(1, ROUNDS as i64) - 1) as usize;
    let s = ((strength * STRENGTH as f64) as usize).min(STRENGTH - 1);
    (r * STRENGTH + s) * HP + hp_bucket(hp)
}

impl Forecast {
    pub fn add(&mut self, round: i64, strength: f64, hp: i32, placement: usize) {
        if self.cells.len() != ROUNDS * STRENGTH * HP {
            self.cells = vec![Cell::default(); ROUNDS * STRENGTH * HP];
        }
        let top = if self.duo { 2 } else { 4 };
        let i = index(round, strength, self.hp(hp));
        let c = &mut self.cells[i];
        c.n += 1;
        c.place += placement as u64;
        c.top4 += u32::from(placement <= top);
    }

    /// Place moyenne et chance de top 4 dans une situation, en élargissant aux forces voisines
    /// s'il y a trop peu de joueurs dans la case.
    pub fn lookup(&self, round: i64, strength: f64, hp: i32) -> Option<(f64, f64, u32)> {
        if self.cells.len() != ROUNDS * STRENGTH * HP {
            return None;
        }
        let r = (round.clamp(1, ROUNDS as i64) - 1) as usize;
        let s = ((strength * STRENGTH as f64) as usize).min(STRENGTH - 1);
        let h = hp_bucket(self.hp(hp));
        for spread in 0..3usize {
            let mut acc = Cell::default();
            for ss in s.saturating_sub(spread)..=(s + spread).min(STRENGTH - 1) {
                let c = self.cells[(r * STRENGTH + ss) * HP + h];
                acc.n += c.n;
                acc.place += c.place;
                acc.top4 += c.top4;
            }
            if acc.n >= 30 {
                return Some((acc.place as f64 / acc.n as f64, acc.top4 as f64 / acc.n as f64, acc.n));
            }
        }
        None
    }
}

static FORECAST: RwLock<Option<Forecast>> = RwLock::new(None);
static FORECAST_DUO: RwLock<Option<Forecast>> = RwLock::new(None);

fn slot(duo: bool) -> &'static RwLock<Option<Forecast>> {
    if duo {
        &FORECAST_DUO
    } else {
        &FORECAST
    }
}

pub fn set(f: Forecast) {
    if let Ok(mut w) = slot(f.duo).write() {
        *w = Some(f);
    }
}

pub fn get(duo: bool) -> Option<Forecast> {
    slot(duo).read().ok()?.clone()
}

/// Place prévue pour un joueur à ce tour : (place moyenne, chance de top 4 — top 2 en Duo —,
/// force, joueurs comparables, parties du labo).
pub fn predict(round: i64, avg: f64, hp: i32, duo: bool) -> Option<(f64, f64, f64, u32, u64)> {
    let r = slot(duo).read().ok()?;
    let f = r.as_ref()?;
    let st = strength(round, avg);
    f.lookup(round, st, hp).map(|(p, t, n)| (p, t, st, n, f.games))
}
