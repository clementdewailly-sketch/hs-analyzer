//! Simulation des combats.
//! - Début de combat : probabilités victoire / égalité / défaite, dégâts, risque de mort.
//! - Recrutement : ton board actuel contre le dernier board connu du prochain adversaire.
//! - Fin de combat : comparaison prédiction / résultat réel.

use serde_json::json;

use super::{Ctx, Plugin};
use crate::bg::{BgEvent, HeroView, MinionView, Outcome};
use crate::sim::{simulate, Effects, Side, SimSummary};

const NAME: &str = "combat_sim";

pub struct CombatSim {
    runs: u32,
    pending: Option<SimSummary>,
    n: u32,
    hits: u32,
    brier: f64,
}

impl CombatSim {
    pub fn new(runs: u32) -> Self {
        CombatSim { runs, pending: None, n: 0, hits: 0, brier: 0.0 }
    }
}

fn pct(x: f64) -> String {
    format!("{} %", (x * 100.0).round())
}

fn side(board: &[MinionView], hero: Option<&HeroView>, fx: &Effects) -> Side {
    Side {
        board: board.iter().map(|m| m.to_sim(fx)).collect(),
        tier: hero.map_or(1, |h| h.tier.max(1) as i32),
        hero_hp: hero.map_or(40, |h| h.hp.max(1) as i32),
    }
}

fn unmodeled(fx: &Effects, boards: &[&[MinionView]]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for b in boards {
        for m in b.iter() {
            if !m.special.is_empty() && !fx.is_modeled(&m.card_id) && !names.contains(&m.name) {
                names.push(m.name.clone());
            }
        }
    }
    names
}

fn level(r: &SimSummary) -> &'static str {
    if r.lethal_for_me > 0.05 {
        "danger"
    } else if r.win >= 0.6 {
        "good"
    } else if r.loss >= 0.6 {
        "warn"
    } else {
        "info"
    }
}

fn describe(r: &SimSummary, unmodeled: &[String]) -> String {
    let mut parts = Vec::new();
    if r.win > 0.0 {
        parts.push(format!("Victoire : ~{:.1} dégâts infligés en moyenne.", r.avg_damage_dealt));
    }
    if r.loss > 0.0 {
        parts.push(format!("Défaite : ~{:.1} dégâts subis en moyenne.", r.avg_damage_taken));
    }
    if r.lethal_for_me > 0.0 {
        parts.push(format!("Risque de mort : {}.", pct(r.lethal_for_me)));
    }
    if r.lethal_for_opp > 0.0 {
        parts.push(format!("Létal sur l'adversaire : {}.", pct(r.lethal_for_opp)));
    }
    if !unmodeled.is_empty() {
        let mut shown = unmodeled.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        if unmodeled.len() > 4 {
            shown.push_str(&format!(" et {} autre(s)", unmodeled.len() - 4));
        }
        parts.push(format!("Effets non simulés, précision réduite : {shown}."));
    }
    parts.join(" ")
}

impl Plugin for CombatSim {
    fn name(&self) -> &'static str {
        NAME
    }
    fn title(&self) -> &'static str {
        "Simulateur de combat"
    }

    fn on_event(&mut self, ev: &BgEvent, ctx: &mut Ctx) {
        match ev {
            BgEvent::GameStart => {
                *self = CombatSim::new(self.runs);
            }
            BgEvent::CombatStart(snap) if ctx.live => {
                if snap.my_board.is_empty() && snap.opp_board.is_empty() {
                    return;
                }
                let me = side(&snap.my_board, snap.me.as_ref(), ctx.fx);
                let opp = side(&snap.opp_board, snap.opponent.as_ref(), ctx.fx);
                let r = simulate(&me, &opp, ctx.fx, self.runs, snap.damage_cap as i32, None);
                let um = unmodeled(ctx.fx, &[&snap.my_board, &snap.opp_board]);
                let opp_name = snap.opponent.as_ref().map_or("l'adversaire".to_string(), |h| h.name.clone());
                ctx.clear(NAME, "preview");
                ctx.advise(
                    NAME,
                    "combat",
                    format!("Combat contre {opp_name}"),
                    describe(&r, &um),
                    level(&r),
                    json!({ "kind": "sim", "sim": r, "turn": snap.turn,
                            "my_board": snap.my_board, "opp_board": snap.opp_board }),
                );
                self.pending = Some(r);
            }
            BgEvent::CombatEnd(o) if ctx.live => {
                let Some(r) = self.pending.take() else { return };
                let probs = [r.win, r.tie, r.loss];
                let actual = match o.result {
                    Outcome::Win => 0,
                    Outcome::Tie => 1,
                    Outcome::Loss => 2,
                };
                self.n += 1;
                self.brier += (0..3).map(|i| (probs[i] - if i == actual { 1.0 } else { 0.0 }).powi(2)).sum::<f64>();
                let best = (0..3).max_by(|a, b| probs[*a].total_cmp(&probs[*b])).unwrap_or(0);
                self.hits += (best == actual) as u32;
                let label = ["Victoire", "Égalité", "Défaite"][actual];
                let dmg = if o.damage > 0 { format!(" ({} dégâts)", o.damage) } else { String::new() };
                ctx.advise(
                    NAME,
                    "accuracy",
                    "Fiabilité du simulateur".into(),
                    format!(
                        "Dernier combat : {label}{dmg}, prédit à {}. Sur la partie : {}/{} issues les plus probables correctes.",
                        pct(probs[actual]),
                        self.hits,
                        self.n
                    ),
                    "info",
                    json!({ "kind": "accuracy", "n": self.n, "hits": self.hits, "brier": self.brier / self.n as f64 }),
                );
            }
            BgEvent::BoardChanged | BgEvent::NextOpponent | BgEvent::ShopStart { .. } if ctx.live => self.preview(ctx),
            _ => {}
        }
    }
}

impl CombatSim {
    fn preview(&mut self, ctx: &mut Ctx) {
        if ctx.tracker.phase != "shop" {
            return;
        }
        let st = ctx.tracker.state(ctx.game);
        let Some(next) = st.next_opponent.as_ref() else { return };
        let Some(known) = st.next_opponent_board.as_ref().filter(|k| !k.board.is_empty()) else {
            ctx.advise(
                NAME,
                "preview",
                format!("Prochain adversaire : {}", next.name),
                "Son board sera connu après votre premier affrontement.".into(),
                "info",
                json!({ "kind": "note" }),
            );
            return;
        };
        if st.board.is_empty() {
            ctx.clear(NAME, "preview");
            return;
        }
        let me = side(&st.board, st.me.as_ref(), ctx.fx);
        let opp = side(&known.board, Some(next), ctx.fx);
        let r = simulate(&me, &opp, ctx.fx, self.runs, 0, None);
        let ago = st.turn - known.turn;
        let um = unmodeled(ctx.fx, &[&st.board, &known.board]);
        ctx.advise(
            NAME,
            "preview",
            format!("Si tu affrontais {} maintenant", next.name),
            format!("Contre son board d'il y a {ago} tour(s), il a sûrement progressé depuis. {}", describe(&r, &um)),
            level(&r),
            json!({ "kind": "sim", "sim": r, "estimate": true }),
        );
    }
}
