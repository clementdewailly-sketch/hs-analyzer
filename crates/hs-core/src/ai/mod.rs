//! IA locale (« le Tavernier ») : elle apprend des parties réelles, surveille la
//! cohérence de l'analyseur et écrit un rapport lisible.
//!
//! - `nn` : petit réseau de neurones entraîné sur place ;
//! - `brain` : mémoire persistante, apprentissage, diagnostics, rapport ;
//! - `experts` : les spécialistes, une IA par problème majeur de la simulation.

pub mod brain;
pub mod context;
pub mod experts;
pub mod nn;
pub mod quick;

pub use brain::{Brain, Issue, SharedBrain};
