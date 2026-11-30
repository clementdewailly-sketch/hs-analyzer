//! Exporte l'état final des entités en JSON (pour comparer avec un autre parser).
use hs_core::powerlog::*;
struct N;
impl Listener for N {}
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
    let mut p = Parser::new();
    for (i, line) in text.lines().enumerate() { p.feed(line, &mut N); if i % 97 == 0 { p.flush(&mut N); } }
    p.flush(&mut N);
    let g = p.game.unwrap();
    let mut out = serde_json::Map::new();
    for (id, e) in &g.entities {
        let tags: serde_json::Map<String, serde_json::Value> = e.tags.iter().map(|(k, v)| (k.clone(), match v { Val::Int(n) => (*n).into(), Val::Str(s) => s.clone().into() })).collect();
        out.insert(id.to_string(), serde_json::json!({"card_id": e.card_id, "tags": tags}));
    }
    println!("{}", serde_json::Value::Object(out));
}
