//! Rejoue les combats de vrais journaux avec les vrais boards et liste ceux que le simulateur
//! rate, avec le détail des deux boards (effets simulés, lus dans le texte ou inconnus).
//! cargo run --release --example combat_check -- <cards.json> <Power.log>...
use std::sync::{Arc, RwLock};

use hs_core::bg::{BgEvent, BgTracker, CombatSnapshot, MinionView, Outcome};
use hs_core::carddb::CardDb;
use hs_core::powerlog::{Choice, Game, Listener, Parser, Val};
use hs_core::sim::{simulate, Effects, Fx, Side};

struct L(Option<BgTracker>, Arc<RwLock<CardDb>>);
impl Listener for L {
    fn on_game_start(&mut self, g: &Game) {
        let mut t = BgTracker::new(self.1.clone());
        t.on_game_start(g);
        self.0 = Some(t);
    }
    fn on_entity(&mut self, g: &Game, id: u32) { if let Some(t) = self.0.as_mut() { t.on_entity(g, id) } }
    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, o: Option<&Val>, n: &Val) { if let Some(t) = self.0.as_mut() { t.on_tag(g, id, tag, o, n) } }
    fn on_block_start(&mut self, g: &Game, b: &str, e: Option<u32>, x: Option<u32>) { if let Some(t) = self.0.as_mut() { t.on_block_start(g, b, e, x) } }
    fn on_block_end(&mut self, g: &Game) { if let Some(t) = self.0.as_mut() { t.on_block_end(g) } }
    fn on_choices(&mut self, g: &Game, c: &Choice) { if let Some(t) = self.0.as_mut() { t.on_choices(g, c) } }
    fn on_chosen(&mut self, g: &Game, id: u32, c: &[String]) { if let Some(t) = self.0.as_mut() { t.on_chosen(g, id, c) } }
}

fn side(s: &CombatSnapshot, mine: bool, fx: &Effects) -> Side {
    let (b, h, k) = if mine { (&s.my_board, &s.me, 0) } else { (&s.opp_board, &s.opponent, 1) };
    Side {
        board: b.iter().map(|m| m.to_sim(fx)).collect(),
        tier: h.as_ref().map_or(1, |h| h.tier.max(1) as i32),
        hero_hp: h.as_ref().map_or(40, |h| h.hp.max(1) as i32),
        hand: if mine { s.my_hand.iter().map(|m| m.to_sim(fx)).collect() } else { Vec::new() },
        gem_bonus: s.gem_bonus[k],
        hero_power: s.hero_powers[k].as_ref().map_or(String::new(), |p| p.card_id.clone()),
        hp_sdn: s.hero_powers[k].as_ref().map_or([0; 4], |p| p.sdn),
        turn: s.turn as i32,
        relay: None,
        deity: s.deities[k].clone(),
    }
}

fn show(b: &[MinionView], fx: &Effects) -> String {
    b.iter()
        .map(|m| {
            let tag = match fx.fx_of(&m.card_id) {
                Fx::Unknown if !m.special.is_empty() => "?",
                Fx::Unknown | Fx::Neutral => "",
                Fx::Text => "t",
                _ => "*",
            };
            let kw: String = [(m.taunt, "P"), (m.divine_shield, "B"), (m.reborn, "R"), (m.venomous || m.poisonous, "V"), (m.windfury > 1, "W"), (m.golden, "D")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| *c)
                .collect();
            format!("{}{tag} {}/{}{}", m.name, m.atk, m.hp, if kw.is_empty() { String::new() } else { format!(" [{kw}]") })
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let cdb = CardDb::from_json(&std::fs::read(&a[0]).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&cdb.golden_to_base, cdb.sim_cards());
    fx.load_texts(cdb.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
    let db = Arc::new(RwLock::new(cdb));
    let (mut n, mut ok, mut brier) = (0, 0, 0.0);
    let mut buckets = [(0u32, 0u32); 10];
    let mut unknown: std::collections::BTreeMap<String, u32> = Default::default();
    for path in &a[1..] {
        let mut l = L(None, db.clone());
        let mut p = Parser::new();
        let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).to_string();
        let mut pending: Option<(Box<CombatSnapshot>, f64, f64, f64)> = None;
        for line in text.lines() {
            p.feed(line, &mut l);
            let (Some(t), Some(g)) = (l.0.as_mut(), p.game.as_ref()) else { continue };
            t.tick_with(g);
            for ev in std::mem::take(&mut t.events) {
                match ev {
                    BgEvent::CombatStart(s) if s.duo.is_none() && !s.opp_board.is_empty() => {
                        for m in s.my_board.iter().chain(&s.opp_board) {
                            if !m.special.is_empty() && !fx.is_modeled(&m.card_id) {
                                *unknown.entry(format!("{} ({})", m.name, m.card_id)).or_default() += 1;
                            }
                        }
                        let r = simulate(&side(&s, true, &fx), &side(&s, false, &fx), &fx, 2000, s.damage_cap as i32, Some(7));
                        pending = Some((s, r.win, r.tie, r.loss));
                    }
                    BgEvent::CombatEnd(o) => {
                        let Some((s, w, ti, lo)) = pending.take() else { continue };
                        let (p_real, real) = match o.result {
                            Outcome::Win => (w, "V"),
                            Outcome::Tie => (ti, "É"),
                            Outcome::Loss => (lo, "D"),
                        };
                        n += 1;
                        let best = if w >= ti && w >= lo { "V" } else if lo >= ti { "D" } else { "É" };
                        ok += usize::from(best == real);
                        let y = f64::from(u8::from(real == "V"));
                        brier += (w - y).powi(2);
                        let b = &mut buckets[((w * 10.0) as usize).min(9)];
                        b.0 += 1;
                        b.1 += u32::from(real == "V");
                        if p_real < 0.25 {
                            println!(
                                "\n{} T{} {real} ({} dégâts) prédit V{:.0} É{:.0} D{:.0} | pouvoirs {:?} / {:?} | divinités {:?} / {:?}",
                                path.rsplit('/').nth(1).unwrap_or(""),
                                s.turn,
                                o.damage,
                                w * 100.0,
                                ti * 100.0,
                                lo * 100.0,
                                s.hero_powers[0].as_ref().map(|p| &p.name),
                                s.hero_powers[1].as_ref().map(|p| (&p.name, p.sdn)),
                                s.deities[0].as_ref().map(|d| d.label()),
                                s.deities[1].as_ref().map(|d| d.label())
                            );
                            println!("  moi  : {}", show(&s.my_board, &fx));
                            println!("  lui  : {} ({})", show(&s.opp_board, &fx), s.opponent.as_ref().map_or("?", |h| h.name.as_str()));
                            let tr: Vec<&String> = s.trinkets.iter().flatten().map(|t| &t.name).collect();
                            if !tr.is_empty() {
                                println!("  bibelots : {tr:?}");
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    println!("\n{ok}/{n} issues les plus probables justes ({:.0} %), Brier {:.3}", 100.0 * ok as f64 / n.max(1) as f64, brier / n.max(1) as f64);
    let mut u: Vec<_> = unknown.into_iter().collect();
    u.sort_by_key(|x| std::cmp::Reverse(x.1));
    println!("Effets inconnus vus en combat : {u:?}");
    for (i, (c, w)) in buckets.iter().enumerate().filter(|(_, b)| b.0 > 0) {
        println!("  prédit {}-{} % : {c} combats, {:.0} % gagnés", i * 10, i * 10 + 10, 100.0 * *w as f64 / *c as f64);
    }
}
