//! Rejoue le recalage du labo de fond hors de l'app : rafales de parties, écart aux vrais boards
//! (croissance du cerveau), recalage, et ainsi de suite.
//! cargo run --release --example lab_recal -- <cards.json> <cerveau.json> <labo_config.json> <cycles>
use hs_core::bg::cardtext;
use hs_core::bg::pool::Pool;
use hs_core::carddb::CardDb;
use hs_core::lab::{forecast::Forecast, Arena, Config};
use hs_core::sim::Effects;
use serde_json::Value;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&db.golden_to_base, db.sim_cards());
    fx.load_texts(db.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
    cardtext::load(&db, &fx);
    let brain: Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let real: hs_core::bg::projection::Growth = serde_json::from_value(brain["growth"].clone()).unwrap();
    let tavern: hs_core::bg::tavernfx::Table = serde_json::from_value(brain["tavern"].clone()).unwrap_or_default();
    let boost: hs_core::bg::tavernfx::ShopBoost = serde_json::from_value(brain["shop_boost"].clone()).unwrap_or_default();
    let mut cfg: Config = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let cycles: usize = a[3].parse().unwrap();
    let spells: Vec<(String, i32)> = db.cards.values().filter(|c| c.kind == "BATTLEGROUND_SPELL" && (1..=6).contains(&c.tech_level)).map(|c| (c.id.clone(), c.tech_level)).collect();
    let spell_text: std::collections::HashMap<String, cardtext::TextFx> = spells.iter().filter_map(|(id, _)| cardtext::get(id).map(|t| (id.clone(), t))).collect();
    let pool = Pool::from_effects(&fx);
    let text: std::collections::HashMap<String, cardtext::TextFx> = pool.cards.iter().filter_map(|c| cardtext::get(&c.id).map(|t| (c.id.clone(), t))).collect();
    let mut table = Forecast::default();
    for k in 0..cycles {
        let arena = Arena::new(cfg.clone(), &pool, &fx).with_text(text.clone(), cardtext::TEXT_FACTOR).with_measured(tavern.clone(), boost.clone()).with_spells(spells.clone(), spell_text.clone());
        let mut seen = Vec::new();
        for g in 0..300u64 {
            seen.extend(arena.feed(&mut table, k as u64 * 1000 + g));
        }
        let gaps = Arena::gaps(&seen, &real, 8, cfg.scaling.len());
        let gap = Arena::recalibrate(&mut cfg, &seen, &real, 8);
        let rows: Vec<String> = gaps.iter().map(|(r, x)| format!("{r}:{x:.2}")).collect();
        println!("cycle {k} : écart x{:.2} | {}", gap.unwrap_or(f64::NAN), rows.join(" "));
    }
    println!("{}", serde_json::to_string(&cfg).unwrap());
}
