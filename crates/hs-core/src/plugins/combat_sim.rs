//! Simulation des combats.
//! - Début de combat : probabilités victoire / égalité / défaite, dégâts, risque de mort.
//! - Recrutement : ton board actuel contre le dernier board connu du prochain adversaire.
//! - Fin de combat : comparaison prédiction / résultat réel.

use serde_json::json;

use super::{Ctx, Plugin};
use crate::bg::{BgEvent, CombatSnapshot, DuoFighter, HeroView, MinionView, Outcome, PowerView};
use crate::bg::pool::{Odds, Pool};
use crate::bg::projection;
use crate::sim::{simulate, Effects, Side, SimSummary};

const NAME: &str = "combat_sim";

pub struct CombatSim {
    runs: u32,
    pending: Option<SimSummary>,
    /// Dernier conseil « combat » (pour y ajouter le résultat réel)
    last: Option<(String, String, &'static str, serde_json::Value)>,
    n: u32,
    hits: u32,
    brier: f64,
    pool: Option<std::sync::Arc<Pool>>,
}

impl CombatSim {
    pub fn new(runs: u32) -> Self {
        CombatSim { runs, pending: None, last: None, n: 0, hits: 0, brier: 0.0, pool: None }
    }
}

fn pct(x: f64) -> String {
    format!("{} %", (x * 100.0).round())
}

/// Nombre à une décimale, à la française.
fn dec(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

struct SideInfo<'a> {
    board: &'a [MinionView],
    hero: Option<&'a HeroView>,
    hand: &'a [MinionView],
    gem_bonus: (i32, i32),
    power: Option<&'a PowerView>,
    turn: i64,
    deity: Option<&'a crate::sim::Deity>,
}

fn side(i: SideInfo, fx: &Effects) -> Side {
    Side {
        board: i.board.iter().map(|m| m.to_sim(fx)).collect(),
        tier: i.hero.map_or(1, |h| h.tier.max(1) as i32),
        hero_hp: i.hero.map_or(40, |h| h.hp.max(1) as i32),
        hand: i.hand.iter().map(|m| m.to_sim(fx)).collect(),
        gem_bonus: i.gem_bonus,
        hero_power: i.power.map_or(String::new(), |p| p.card_id.clone()),
        hp_sdn: i.power.map_or([0; 4], |p| p.sdn),
        turn: i.turn as i32,
        relay: None,
        deity: i.deity.cloned(),
    }
}

/// Duo : une équipe = son premier combattant, avec le second en relais.
fn duo_team(fighters: &[DuoFighter], snap: &CombatSnapshot, mine: bool, fx: &Effects) -> Option<Side> {
    let mut sides: Vec<Side> = fighters
        .iter()
        .enumerate()
        .map(|(i, f)| {
            // Main et gemmes ne sont connues que pour moi
            let me_here = mine && f.player_id == snap.me.as_ref().map_or(-1, |h| h.player_id);
            side(
                SideInfo {
                    board: &f.board,
                    hero: f.hero.as_ref(),
                    hand: if me_here { &snap.my_hand } else { &[] },
                    gem_bonus: if me_here { snap.gem_bonus[0] } else if !mine && i == 0 { snap.gem_bonus[1] } else { (0, 0) },
                    power: f.power.as_ref(),
                    turn: snap.turn,
                    deity: None,
                },
                fx,
            )
        })
        .collect();
    let second = if sides.len() > 1 { Some(sides.remove(1)) } else { None };
    let mut first = sides.into_iter().next()?;
    first.relay = second.map(Box::new);
    Some(first)
}

/// Pouvoirs héroïques et bibelots qui peuvent agir en combat mais ne sont pas simulés.
fn unmodeled_powers(fx: &Effects, powers: &[Option<&PowerView>], trinkets: &[&[PowerView]]) -> Vec<String> {
    let mut out = Vec::new();
    for p in powers.iter().flatten() {
        if fx.hero_power_modeled(&p.card_id).is_none() {
            out.push(p.name.clone());
        }
    }
    for t in trinkets.iter().flat_map(|t| t.iter()) {
        if hs_core_trinket_in_combat(&t.card_id) && !out.contains(&t.name) {
            out.push(t.name.clone());
        }
    }
    out
}

fn hs_core_trinket_in_combat(id: &str) -> bool {
    crate::sim::defaults::COMBAT_TRINKETS.contains(&id)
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
        parts.push(format!("Victoire : environ {} dégâts infligés en moyenne.", dec(r.avg_damage_dealt)));
    }
    if r.loss > 0.0 {
        parts.push(format!("Défaite : environ {} dégâts subis en moyenne.", dec(r.avg_damage_taken)));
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
                let turn = ctx.tracker.turn;
                let mut me = side(
                    SideInfo { board: &snap.my_board, hero: snap.me.as_ref(), hand: &snap.my_hand, gem_bonus: snap.gem_bonus[0], power: snap.hero_powers[0].as_ref(), turn, deity: snap.deities[0].as_ref() },
                    ctx.fx,
                );
                let mut opp = side(
                    SideInfo { board: &snap.opp_board, hero: snap.opponent.as_ref(), hand: &[], gem_bonus: snap.gem_bonus[1], power: snap.hero_powers[1].as_ref(), turn, deity: snap.deities[1].as_ref() },
                    ctx.fx,
                );
                // Duo : combat en relais, les quatre bandes dans l'ordre de passage
                let mut boards: Vec<&[MinionView]> = vec![&snap.my_board, &snap.opp_board];
                if let Some(d) = &snap.duo {
                    if let (Some(a), Some(b)) = (duo_team(&d.mine, snap, true, ctx.fx), duo_team(&d.theirs, snap, false, ctx.fx)) {
                        me = a;
                        opp = b;
                    }
                    boards = d.mine.iter().chain(&d.theirs).map(|f| f.board.as_slice()).collect();
                }
                let r = simulate(&me, &opp, ctx.fx, self.runs, snap.damage_cap as i32, None);
                let mut um = unmodeled(ctx.fx, &boards);
                um.extend(unmodeled_powers(
                    ctx.fx,
                    &[snap.hero_powers[0].as_ref(), snap.hero_powers[1].as_ref()],
                    &[&snap.trinkets[0], &snap.trinkets[1]],
                ));
                let opp_name = snap.opponent.as_ref().map_or("l'adversaire".to_string(), |h| h.name.clone());
                ctx.clear(NAME, "preview");
                let title = format!("Combat contre {opp_name}");
                let text = describe(&r, &um);
                let data = json!({ "kind": "sim", "sim": r, "turn": snap.turn, "unmodeled": um,
                                   "my_board": snap.my_board, "opp_board": snap.opp_board, "duo": snap.duo });
                ctx.advise(NAME, "combat", title.clone(), text.clone(), level(&r), data.clone());
                self.last = Some((title, text, level(&r), data));
                self.pending = Some(r);
            }
            BgEvent::CombatEnd(o) if ctx.live => {
                // Le résultat réel s'affiche à côté de la prédiction
                if let Some((title, text, lvl, mut data)) = self.last.take() {
                    data["result"] = json!(o.result);
                    data["damage"] = json!(o.damage);
                    ctx.advise(NAME, "combat", title, text, lvl, data);
                }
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
        let me = side(
            SideInfo { board: &st.board, hero: st.me.as_ref(), hand: &st.hand, gem_bonus: st.gem_bonus, power: st.hero_power.as_ref(), turn: st.turn, deity: st.deity.as_ref() },
            ctx.fx,
        );
        let opp = side(
            SideInfo {
                board: &known.board,
                hero: Some(next),
                hand: &[],
                gem_bonus: known.gem_bonus,
                power: known.hero_power.as_ref(),
                turn: st.turn,
                deity: known.deity.as_ref(),
            },
            ctx.fx,
        );
        let ago = st.turn - known.turn;
        let um = unmodeled(ctx.fx, &[&st.board, &known.board]);
        if ago <= 0 {
            let r = simulate(&me, &opp, ctx.fx, self.runs, 0, None);
            ctx.advise(
                NAME,
                "preview",
                format!("Si tu affrontais {} maintenant", next.name),
                format!("Contre son board actuel. {}", describe(&r, &um)),
                level(&r),
                json!({ "kind": "sim", "sim": r, "estimate": true }),
            );
            return;
        }
        // Board vu il y a quelques tours : on le projette jusqu'à aujourd'hui (trois scénarios).
        if self.pool.as_ref().is_none_or(|p| p.is_empty()) {
            self.pool = Some(std::sync::Arc::new(Pool::from_effects(ctx.fx)));
        }
        let pool = self.pool.clone().unwrap_or_default();
        let odds = Odds::new(&pool, ctx.tracker.lobby_races(), &Default::default());
        let now = projection::Now { turn: st.turn, tier: next.tier, triples: next.triples, streak: next.streak };
        let sc = projection::project(known, &now, &odds, &pool, ctx.fx, st.turn as u64 * 131 + next.player_id as u64);
        let mut main = None;
        let mut scenarios = Vec::new();
        for s in &sc {
            let mut o = opp.clone();
            o.board = s.board.clone();
            let r = simulate(&me, &o, ctx.fx, (self.runs / 2).max(500), 0, None);
            scenarios.push(json!({ "label": s.label, "weight": s.weight, "stats": s.stats(), "size": s.board.len(), "win": r.win, "tie": r.tie, "loss": r.loss }));
            if s.label == "médian" {
                main = Some(r);
            }
        }
        let Some(r) = main else { return };
        ctx.advise(
            NAME,
            "preview",
            format!("Si tu affrontais {} maintenant", next.name),
            format!("Son board vu il y a {ago} tour(s), projeté à aujourd'hui (progression normale). {}", describe(&r, &um)),
            level(&r),
            json!({ "kind": "sim", "sim": r, "estimate": true, "scenarios": scenarios, "seen_turn": known.turn }),
        );
    }
}
