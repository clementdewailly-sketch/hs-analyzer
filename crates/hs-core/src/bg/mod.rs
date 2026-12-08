//! Battlegrounds : suivi de la partie à partir des entités du log.
//!
//! Structure d'une partie BG dans le log (constatée sur des logs réels, 2022 et 2026) :
//! - TURN impair = recrutement, TURN pair = combat ;
//! - le joueur local a un GameAccountId non nul ; l'autre joueur est « fictif »
//!   (BACON_DUMMY_PLAYER), change de nom et contrôle les copies de l'adversaire en combat ;
//! - au combat, le HERO_ENTITY du joueur fictif passe sur une copie du héros adverse
//!   (BACON_COMBAT_PHASE_HERO) puis revient sur Bob ; les serviteurs adverses sont créés
//!   juste après, avant le premier BLOCK_START ;
//! - chaque joueur du lobby a un héros avec PLAYER_ID (1..8), PV, armure, niveau, place ;
//! - le serveur résout le combat en ~0,2 s alors que l'animation dure ~30 s.

pub mod advisor;
pub mod cardtext;
pub mod pool;
pub mod prior;
pub mod projection;
pub mod synergy;
pub mod archetypes;
pub mod tavernfx;
pub mod tracker;
pub mod view;

pub use tracker::{BgEvent, BgTracker};
pub use view::*;
