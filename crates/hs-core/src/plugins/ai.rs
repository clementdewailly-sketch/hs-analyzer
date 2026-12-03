//! Branche l'IA locale sur la partie : elle apprend de chaque combat, compare les plans
//! conseillés à ce que le joueur a fait, retient les héros et publie son résumé.

use serde_json::json;

use super::{Ctx, Plugin};
use crate::ai::brain::GameStat;
use crate::ai::SharedBrain;
use crate::bg::pool::{Odds, Pool};
use crate::bg::projection;
use crate::bg::{BgEvent, CombatSnapshot, MinionView, Outcome};
use crate::sim::engine::RACES;
use crate::sim::SimSummary;

const NAME: &str = "ai";

pub struct Ai {
    brain: SharedBrain,
    pending: Option<(Box<CombatSnapshot>, SimSummary, (usize, usize, usize), Vec<(String, String)>)>,
    since_save: u32,
    pool: Option<std::sync::Arc<Pool>>,
    /// Faux pour le rejeu des anciens journaux : il ne signale pas de partie en cours
    watches: bool,
}

impl Ai {
    pub fn new(brain: SharedBrain) -> Self {
        Ai { brain, pending: None, since_save: 0, pool: None, watches: true }
    }

    /// Pour rejouer les anciens journaux.
    pub fn learner(brain: SharedBrain) -> Self {
        Ai { watches: false, ..Ai::new(brain) }
    }

    fn publish(&self, ctx: &mut Ctx) {
        let summary = self.brain.lock().unwrap_or_else(|e| e.into_inner()).summary();
        ctx.advise(NAME, "ia", "Le Tavernier".into(), String::new(), "info", summary);
    }

    /// Les boards adverses du combat : vérifie la projection faite avant, puis les apprend.
    fn scout(&mut self, snap: &CombatSnapshot, ctx: &Ctx) {
        if self.pool.as_ref().is_none_or(|p| p.is_empty()) {
            self.pool = Some(std::sync::Arc::new(Pool::from_effects(ctx.fx)));
        }
        let Some(pool) = self.pool.clone() else { return };
        let mut brain = self.brain.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(prev), Some(opp)) = (snap.opp_prev.as_ref(), snap.opponent.as_ref()) {
            if !snap.opp_board.is_empty() && !prev.board.is_empty() && snap.turn > prev.turn {
                let now = projection::Now::of(snap.turn, opp, &snap.lobby);
                let odds = Odds::new(&pool, ctx.tracker.lobby_races(), &Default::default());
                let sc = projection::project(prev, &now, &odds, &pool, ctx.fx, snap.turn as u64);
                if sc.len() == 3 {
                    let real: i32 = snap.opp_board.iter().map(|m| m.atk + m.hp).sum();
                    let age = (snap.turn - prev.turn).clamp(0, 3) as i32;
                    let old: i32 = prev.board.iter().map(|m| m.atk + m.hp + 2 * age).sum();
                    brain.observe_projection(snap.turn, &opp.name, real, [sc[0].stats(), sc[1].stats(), sc[2].stats()], old);
                }
                brain.observe_resid(prev, &now, opp, &snap.opp_board);
            }
        }
        brain.observe_board(snap.turn, &snap.opp_board);
        if let Some(d) = &snap.duo {
            for f in d.theirs.iter().skip(1) {
                brain.observe_board(snap.turn, &f.board);
            }
        }
    }

    fn save(&mut self) {
        self.brain.lock().unwrap_or_else(|e| e.into_inner()).save();
        self.since_save = 0;
    }
}

/// Effets non simulés d'un combat : (chez moi, chez l'adversaire, pouvoirs/bibelots) et leurs noms.
fn unmodeled(snap: &CombatSnapshot, ctx: &Ctx) -> ((usize, usize, usize), Vec<(String, String)>) {
    let mut names: Vec<(String, String)> = Vec::new();
    let mut count = |b: &[MinionView]| {
        let mut n = 0;
        for m in b.iter().filter(|m| !m.special.is_empty() && !ctx.fx.is_modeled(&m.card_id)) {
            n += 1;
            if !names.iter().any(|(id, _)| id == &m.card_id) {
                names.push((m.card_id.clone(), m.name.clone()));
            }
        }
        n
    };
    let (mine, theirs) = (count(&snap.my_board), count(&snap.opp_board));
    let mut powers = 0;
    for p in snap.hero_powers.iter().flatten() {
        if ctx.fx.hero_power_modeled(&p.card_id).is_none() {
            powers += 1;
            names.push((p.card_id.clone(), p.name.clone()));
        }
    }
    for t in snap.trinkets.iter().flatten() {
        if crate::sim::defaults::COMBAT_TRINKETS.contains(&t.card_id.as_str()) {
            powers += 1;
            names.push((t.card_id.clone(), t.name.clone()));
        }
    }
    ((mine, theirs, powers), names)
}

fn main_race(board: &[MinionView]) -> String {
    RACES[..11]
        .iter()
        .map(|r| (r, board.iter().filter(|m| m.races.iter().any(|x| x == r)).count()))
        .filter(|(_, n)| *n >= 3)
        .max_by_key(|(_, n)| *n)
        .map_or(String::new(), |(r, _)| r.to_string())
}

impl Plugin for Ai {
    fn name(&self) -> &'static str {
        NAME
    }
    fn title(&self) -> &'static str {
        "IA locale"
    }

    fn on_event(&mut self, ev: &BgEvent, ctx: &mut Ctx) {
        if ctx.live && self.watches {
            super::mark_live(!matches!(ev, BgEvent::GameEnd { .. }));
        }
        match ev {
            BgEvent::GameStart => {
                self.pending = None;
                self.publish(ctx);
            }
            BgEvent::HeroOptions(h) => {
                let brain = self.brain.lock().unwrap_or_else(|e| e.into_inner());
                let stats: Vec<_> = h
                    .options
                    .iter()
                    .map(|o| {
                        let r = brain.hero_record(&o.card_id);
                        json!({ "card_id": o.card_id, "avg_place": r.map(|x| x.0), "games": r.map_or(0, |x| x.1) })
                    })
                    .collect();
                drop(brain);
                ctx.advise(NAME, "heroes", "Tes résultats avec ces héros".into(), String::new(), "info", json!({ "kind": "heroes", "stats": stats }));
            }
            BgEvent::HeroChosen(_) => ctx.clear(NAME, "heroes"),
            // Le simulateur est passé juste avant : on lit sa prédiction.
            BgEvent::ShopBoost { turn, offers } => {
                self.brain.lock().unwrap_or_else(|e| e.into_inner()).shop_boost.observe(*turn, offers);
            }
            BgEvent::TavernEffect(o) => {
                self.brain.lock().unwrap_or_else(|e| e.into_inner()).observe_tavern(o);
            }
            BgEvent::CombatStart(snap) => {
                self.scout(snap, ctx);
                forecast(snap, ctx);
                if !ctx.live {
                    return;
                }
                let Some(pred) = ctx.get("combat_sim", "combat").and_then(|a| serde_json::from_value::<SimSummary>(a.data["sim"].clone()).ok()) else {
                    return;
                };
                let (counts, names) = unmodeled(snap, ctx);
                let adjusted = self.brain.lock().unwrap_or_else(|e| e.into_inner()).predict(&pred, snap, counts);
                if let (Some(p), Some(a)) = (adjusted, ctx.get_mut("combat_sim", "combat")) {
                    a.data["ai"] = json!({ "win": p[0], "tie": p[1], "loss": p[2] });
                }
                self.pending = Some((snap.clone(), pred, counts, names));
            }
            BgEvent::CombatEnd(o) => {
                let Some((snap, pred, counts, names)) = self.pending.take() else { return };
                self.brain.lock().unwrap_or_else(|e| e.into_inner()).observe_combat(&pred, &snap, o, counts, &names);
                self.since_save += 1;
                if self.since_save >= 10 {
                    self.save();
                }
                self.publish(ctx);
            }
            BgEvent::TurnRecorded(r) => {
                self.brain.lock().unwrap_or_else(|e| e.into_inner()).observe_turn(r);
                // Le plan conseillé pour ce tour a-t-il été suivi ?
                let Some(rec) = ctx.get("tavern", "plan").map(|a| a.data["rec"].clone()).filter(|rec| rec["turn"] == r.turn) else { return };
                let steps = rec["best"]["steps"].as_array().cloned().unwrap_or_default();
                let base = |id: &str| id.trim_end_matches("_G").to_string();
                let bought: Vec<String> = r.actions.iter().filter(|a| a.kind == "buy").map(|a| base(&a.card_id)).collect();
                let upgraded = r.actions.iter().any(|a| a.kind == "upgrade");
                let advised_buys: Vec<String> = steps.iter().filter(|s| s["kind"] == "buy").filter_map(|s| s["card_id"].as_str().map(base)).collect();
                let advised_up = steps.iter().any(|s| s["kind"] == "upgrade");
                let followed = advised_up == upgraded && advised_buys.iter().all(|b| bought.contains(b));
                let micros = rec["micros"].as_u64().unwrap_or(0);
                let mut brain = self.brain.lock().unwrap_or_else(|e| e.into_inner());
                brain.observe_plan(followed, r.outcome.as_ref().map(|o| &o.result));
                if micros > 1_500_000 {
                    brain.issue(
                        "lenteur",
                        "lenteur:plan",
                        2,
                        "Plan du tour lent à calculer".into(),
                        format!("Le plan du tour {} a pris {} ms (objectif : moins d'une seconde).", r.turn, micros / 1000),
                        json!({ "turn": r.turn, "micros": micros }),
                    );
                }
                if r.board.len() > 7 {
                    brain.issue("donnees", "donnees:board8", 3, "Board de plus de 7 serviteurs lu".into(),
                        format!("Au tour {}, {} serviteurs lus sur le board : erreur de lecture du journal.", r.turn, r.board.len()), json!(r.board));
                }
            }
            BgEvent::GameEnd { place } => {
                let st = ctx.tracker.state(ctx.game);
                let count = |o: Outcome| st.history.iter().filter(|h| h.result == o).count() as u32;
                let g = GameStat {
                    ts: super::now_ms(),
                    hero: st.me.as_ref().map_or(String::new(), |h| h.card_id.clone()),
                    hero_name: st.me.as_ref().map_or(String::new(), |h| h.name.clone()),
                    place: place.unwrap_or(0),
                    duo: st.duo,
                    turns: st.turn,
                    wins: count(Outcome::Win),
                    ties: count(Outcome::Tie),
                    losses: count(Outcome::Loss),
                    main_race: main_race(&st.board),
                    advice: ctx.get("tavern", "debrief").map_or((0, 0), |d| {
                        (d.data["followed"].as_u64().unwrap_or(0) as u32, d.data["total"].as_u64().unwrap_or(0) as u32)
                    }),
                    forecast: ctx.get("lab", "forecast").and_then(|f| f.data["place"].as_f64()),
                    stale: false,
                };
                self.brain.lock().unwrap_or_else(|e| e.into_inner()).observe_game(g);
                self.save();
                self.publish(ctx);
            }
            _ => {}
        }
    }
}

/// Place prévue par le labo pour mon board de ce tour (parties solo).
fn forecast(snap: &CombatSnapshot, ctx: &mut Ctx) {
    if snap.my_board.is_empty() {
        return;
    }
    let duo = snap.duo.is_some();
    let avg = projection::avg_stats(&snap.my_board);
    let hp = snap.me.as_ref().map_or(30, |h| h.hp as i32);
    let Some((place, top4, strength, n, games)) = crate::lab::forecast::predict(snap.turn, avg, hp, duo) else { return };
    let text = if duo {
        format!("Les équipes dans votre situation au labo finissent en moyenne {place:.1}e sur 4 (top 2 : {:.0} %).", top4 * 100.0)
    } else {
        format!("Les joueurs dans ta situation au labo finissent en moyenne {place:.1}e (top 4 : {:.0} %).", top4 * 100.0)
    };
    ctx.advise(
        "lab",
        "forecast",
        "Place prévue".into(),
        text,
        "info",
        json!({ "kind": "forecast", "turn": snap.turn, "place": place, "top4": top4, "strength": strength, "n": n, "games": games, "duo": duo }),
    );
}
