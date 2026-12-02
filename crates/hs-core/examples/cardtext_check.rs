//! Lit l'effet de recrutement de chaque carte du pool dans son texte, puis le compare aux effets
//! mesurés dans de vrais journaux (cerveau.json).
//! cargo run --release --example cardtext_check -- <cards.json> <cerveau.json>
use hs_core::bg::cardtext::{self, Target};
use hs_core::bg::pool::Pool;
use hs_core::bg::tavernfx::Table;
use hs_core::carddb::CardDb;
use hs_core::sim::Effects;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&db.golden_to_base, db.sim_cards());
    let unknown_before = fx.pool_minions().filter(|(id, _)| !fx.is_modeled(id)).count();
    fx.load_texts(db.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
    let unknown_after: Vec<String> = fx.pool_minions().filter(|(id, _)| !fx.is_modeled(id)).map(|(id, _)| db.name(id)).collect();
    println!("Serviteurs du pool sans effet de combat connu : {unknown_before} avant lecture des textes, {} après", unknown_after.len());
    println!("  restent : {}", unknown_after.join(", "));
    let pool = Pool::from_effects(&fx);
    let brain: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let table: Table = serde_json::from_value(brain["tavern"].clone()).unwrap_or_default();
    // Toutes les cartes de la base passent sans erreur
    let all = db.cards.values().filter(|c| cardtext::parse(&c.text, fx.sdn_of(&c.id)).is_some()).count();
    println!("{} cartes de la base lues ({} avec un effet de recrutement)", db.cards.len(), all);
    let (mut read, mut total) = (0, 0);
    let mut cmp = Vec::new();
    for c in &pool.cards {
        total += 1;
        let Some(card) = db.get(&c.id) else { continue };
        let Some(f) = cardtext::parse(&card.text, fx.sdn_of(&c.id)) else { continue };
        read += 1;
        let n = f.targets(6, |_| 3) as f64;
        let pred = (f.atk + f.hp) as f64 * n * f.rate;
        if let Some(s) = table.get(&c.id, f.kind).filter(|s| s.n >= 2) {
            cmp.push((card.name.clone(), f.kind, pred, s.per_trigger(), s.turns as f64 / s.n as f64, f.target));
        }
    }
    println!("{read} cartes du pool sur {total} ont un effet de recrutement lisible dans leur texte");
    println!("\nComparaison avec les effets mesurés (board type : 6 serviteurs, 3 du type visé) :");
    let mut ratios = Vec::new();
    for (name, kind, pred, real, turn, target) in &cmp {
        println!("  {name:<32} {kind:<7} {target:?}: texte {pred:.1}, mesuré {real:.1} (tour moyen {turn:.1})");
        if *pred > 0.0 && *real > 0.0 && *target != Target::Shop {
            ratios.push(real / pred);
        }
    }
    ratios.sort_by(f64::total_cmp);
    if !ratios.is_empty() {
        println!("\nMesuré / lu dans le texte : médiane x{:.2} sur {} cartes", ratios[ratios.len() / 2], ratios.len());
    }
}
