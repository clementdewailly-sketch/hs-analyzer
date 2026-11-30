// Pas de console noire derrière la fenêtre en version publiée (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    hs_analyzer_lib::run()
}
