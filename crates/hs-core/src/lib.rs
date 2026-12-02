//! Cœur de l'analyseur : lecture du Power.log, suivi des parties, simulateur de combat,
//! plugins. Indépendant de l'interface (testable en ligne de commande).

pub mod ai;
pub mod bg;
pub mod carddb;
pub mod engine;
pub mod lab;
pub mod logfiles;
pub mod plugins;
pub mod powerlog;
pub mod sim;
