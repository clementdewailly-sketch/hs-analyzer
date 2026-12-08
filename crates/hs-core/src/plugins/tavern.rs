//! Conseils de taverne pendant le recrutement :
//! - probabilités immédiates (paires à tripler, types du board) à partir du pool ;
//! - plan du tour et classement des serviteurs proposés, calculés par le moteur de
//!   recrutement (`bg::advisor`) dans un thread à part pour ne jamais bloquer la lecture.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, RwLock};

use serde::Serialize;
use serde_json::json;

use super::{Ctx, Plugin};
use crate::bg::advisor::{self, DiscoverAdvice, Opponent, Recommendation, RecruitInput, Step};
use crate::bg::pool::{Odds, Pool};
use crate::bg::projection;
use crate::bg::synergy::{self, BoardSynergy};
use crate::bg::view::Discover;
use crate::bg::{BgEvent, BgState, MinionView};
use crate::sim::engine::{race_bits, RACES};
use crate::sim::{Effects, Side};

const NAME: &str = "tavern";

struct Job {
    seq: u64,
    input: RecruitInput,
    pool: Arc<Pool>,
    /// Une découverte à conseiller (sinon le plan du tour)
    discover: Option<Discover>,
    /// Synergies du board (au lieu du plan)
    synergy: bool,
}

struct Done {
    seq: u64,
    input: RecruitInput,
    rec: Option<Recommendation>,
    disc: Option<DiscoverAdvice>,
    syn: Option<BoardSynergy>,
}

/// Un tour du débrief : le plan conseillé et ce que le board réellement posé valait.
#[derive(Clone, Debug, serde::Serialize)]
struct DebriefTurn {
    turn: i64,
    plan: String,
    plan_win: f64,
    actual_win: f64,
    plan_hp_loss: f64,
    actual_hp_loss: f64,
}

pub struct Tavern {
    pool: Option<Arc<Pool>>,
    worker: Option<(Sender<Job>, Receiver<Done>)>,
    seq: u64,
    /// Les découvertes ont leur propre fil, pour ne pas chasser le plan du tour
    dworker: Option<(Sender<Job>, Receiver<Done>)>,
    dseq: u64,
    /// Synergies du board : leur propre fil aussi, recalculées quand le board change
    sworker: Option<(Sender<Job>, Receiver<Done>)>,
    sseq: u64,
    syn_key: String,
    /// Empreinte de la dernière demande (on ne recalcule pas un état identique)
    last_key: String,
    /// Dernier plan conseillé et sa demande (pour le débrief)
    last: Option<(RecruitInput, Recommendation)>,
    debrief: Vec<DebriefTurn>,
}

impl Tavern {
    pub fn new() -> Self {
        Tavern { pool: None, worker: None, seq: 0, dworker: None, dseq: 0, sworker: None, sseq: 0, syn_key: String::new(), last_key: String::new(), last: None, debrief: Vec::new() }
    }

    fn worker(&mut self, fx: &Arc<RwLock<Effects>>) -> &Sender<Job> {
        let (tx, _) = self.worker.get_or_insert_with(|| spawn_worker(fx.clone()));
        tx
    }

    fn pool(&mut self, fx: &Effects) -> Arc<Pool> {
        if self.pool.as_ref().is_none_or(|p| p.is_empty()) {
            self.pool = Some(Arc::new(Pool::from_effects(fx)));
        }
        self.pool.clone().unwrap_or_default()
    }
}

impl Default for Tavern {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn_worker(fx: Arc<RwLock<Effects>>) -> (Sender<Job>, Receiver<Done>) {
    let (job_tx, job_rx) = channel::<Job>();
    let (done_tx, done_rx) = channel::<Done>();
    std::thread::Builder::new()
        .name("conseiller".into())
        .spawn(move || {
            while let Ok(mut job) = job_rx.recv() {
                // Seule la demande la plus récente compte.
                while let Ok(newer) = job_rx.try_recv() {
                    job = newer;
                }
                let (mut rec, mut disc, mut syn) = (None, None, None);
                {
                    let fx = fx.read().unwrap_or_else(|e| e.into_inner());
                    if job.synergy {
                        syn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| board_synergy(&job.input, &job.pool, &fx))).ok();
                    } else if let Some(d) = &job.discover {
                        disc = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| advisor::advise_discover(&job.input, d, &job.pool, &fx))).ok();
                    } else {
                        rec = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| advisor::advise(&job.input, &job.pool, &fx))).ok();
                    }
                }
                if done_tx.send(Done { seq: job.seq, input: job.input, rec, disc, syn }).is_err() {
                    return;
                }
            }
        })
        .expect("thread du conseiller");
    (job_tx, done_rx)
}

/// Adversaires de référence et fiches du lobby.
///
/// Chaque board connu est projeté jusqu'à maintenant (niveau, triples, série, types) :
/// le prochain adversaire compte avec ses trois scénarios, les autres avec le médian.
fn opponents(st: &BgState, ctx: &Ctx, pool: &Pool) -> (Vec<Opponent>, Vec<serde_json::Value>) {
    let next = st.next_opponent.as_ref().map(|h| h.player_id);
    let me = st.me.as_ref().map(|h| h.player_id);
    let mate = st.teammate;
    let odds = Odds::new(pool, ctx.tracker.lobby_races(), &Default::default());
    let known = ctx.tracker.known_boards();
    let mut list: Vec<(bool, i64, Opponent)> = Vec::new();
    let mut intel = Vec::new();
    for hero in st.leaderboard.iter().filter(|h| Some(h.player_id) != me && Some(h.player_id) != mate && !h.dead && h.hp > 0) {
        let is_next = next == Some(hero.player_id) || (next.is_some() && st.next_opponent_mate == Some(hero.player_id));
        let kb = known.get(&hero.player_id).filter(|kb| !kb.board.is_empty());
        let now = projection::Now::of(st.turn, hero, &st.leaderboard);
        let scenarios = kb.map(|kb| projection::project(kb, &now, &odds, pool, ctx.fx, st.turn as u64 * 131 + hero.player_id as u64)).unwrap_or_default();
        let races: Vec<&str> = kb.map_or(Vec::new(), |kb| main_races(&kb.board));
        intel.push(json!({
            "player_id": hero.player_id,
            "name": hero.name,
            "art": hero.art,
            "tier": hero.tier,
            "hp": hero.hp,
            "triples": hero.triples,
            "streak": hero.streak,
            "next": is_next,
            "races": races,
            "seen_turn": kb.map(|kb| kb.turn),
            "seen_size": kb.map_or(0, |kb| kb.board.len()),
            "seen_stats": kb.map_or(0, |kb| kb.board.iter().map(|m| m.atk + m.hp).sum::<i32>()),
            "scenarios": projection::views(&scenarios),
        }));
        let Some(kb) = kb else { continue };
        let stale = if st.turn - kb.turn >= 4 { 0.5 } else { 1.0 };
        for s in scenarios.iter().filter(|s| is_next || s.label == "médian" || s.label == "vu") {
            let side = Side {
                board: s.board.clone(),
                tier: hero.tier.max(1) as i32,
                hero_hp: hero.hp.max(1) as i32,
                gem_bonus: kb.gem_bonus,
                hero_power: kb.hero_power.as_ref().map_or(String::new(), |p| p.card_id.clone()),
                hp_sdn: kb.hero_power.as_ref().map_or([0; 4], |p| p.sdn),
                turn: st.turn as i32,
                deity: kb.deity.clone(),
                ..Default::default()
            };
            let weight = if is_next { 2.0 * s.weight } else { 1.0 } * stale;
            let name = if is_next && s.label != "vu" { format!("{} ({})", hero.name, s.label) } else { hero.name.clone() };
            list.push((is_next, kb.turn, Opponent { name, weight, side }));
        }
    }
    list.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    (list.into_iter().map(|(_, _, o)| o).collect(), intel)
}

/// Types qui reviennent au moins deux fois sur un board (les plus fréquents d'abord).
fn main_races(board: &[MinionView]) -> Vec<&'static str> {
    let mut counts: Vec<(&'static str, usize)> = RACES[..11]
        .iter()
        .enumerate()
        .map(|(i, r)| (*r, board.iter().filter(|m| race_bits(&m.races) & (1 << i) != 0).count()))
        .filter(|(_, n)| *n >= 2)
        .collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    counts.into_iter().take(2).map(|(r, _)| r).collect()
}

fn key(inp: &RecruitInput) -> String {
    let ids = |v: &[MinionView]| v.iter().map(|m| format!("{}:{}:{}", m.card_id, m.atk, m.hp)).collect::<Vec<_>>().join(",");
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        inp.turn,
        inp.gold,
        inp.tier,
        inp.upgrade_cost,
        ids(&inp.board),
        ids(&inp.hand),
        ids(&inp.offers),
        inp.opponents.len(),
        inp.hp
    )
}

#[derive(Serialize)]
struct RaceOdds {
    race: &'static str,
    on_board: usize,
    p_refresh: f64,
    expected: f64,
}

/// Probabilités immédiates : types du board dans la prochaine taverne.
fn race_odds(inp: &RecruitInput, pool: &Pool) -> Vec<RaceOdds> {
    let odds = Odds::new(pool, inp.lobby, &inp.taken);
    let mut out: Vec<RaceOdds> = RACES[..11]
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let on_board = inp.board.iter().filter(|m| race_bits(&m.races) & (1 << i) != 0).count();
            (on_board >= 2).then(|| {
                let n = odds.race_copies(1 << i, inp.tier);
                RaceOdds { race: r, on_board, p_refresh: odds.p_refresh(n, inp.tier), expected: odds.expected(n, inp.tier) }
            })
        })
        .collect();
    out.sort_by(|a, b| b.on_board.cmp(&a.on_board));
    out.truncate(2);
    out
}

fn describe(rec: &Recommendation) -> String {
    let b = &rec.best;
    let mut parts: Vec<String> = Vec::new();
    for s in &b.steps {
        parts.push(step_text(s));
    }
    let what = if parts.is_empty() { "Garde ton board tel quel".to_string() } else { parts.join(", ") };
    let mut text = format!("{what}. Victoire estimée {} %", (b.win * 100.0).round());
    if b.steps.iter().any(|s| matches!(s.kind, "buy" | "sell" | "play")) {
        text.push_str(&format!(" (contre {} % sans rien changer)", (rec.baseline.win * 100.0).round()));
    }
    text.push('.');
    if let Some(r) = rec.rolls.first().filter(|r| r.p_turn > 0.0) {
        text.push_str(&format!(" Avec l'or restant, {} % de chances de tripler {}.", (r.p_turn * 100.0).round(), r.name));
    }
    text
}

/// Synergies du board contre les adversaires du plan (les 3 plus lourds, sinon des boards types).
fn board_synergy(inp: &RecruitInput, pool: &Pool, fx: &Effects) -> BoardSynergy {
    let mut opps: Vec<Opponent> = inp.opponents.clone();
    if opps.is_empty() {
        opps = advisor::synthetic_opponents(inp, pool, fx);
    }
    opps.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let opps: Vec<(f64, Side)> = opps.into_iter().take(3).map(|o| (o.weight, o.side)).collect();
    let me = Side {
        tier: inp.tier,
        hero_hp: inp.hp.max(1) as i32,
        hand: inp.hand.iter().map(|m| m.to_sim(fx)).collect(),
        gem_bonus: inp.gem_bonus,
        hero_power: inp.hero_power.clone(),
        hp_sdn: inp.hp_sdn,
        turn: inp.turn as i32,
        deity: inp.deity.clone(),
        ..Default::default()
    };
    synergy::analyze(inp.turn, &inp.board, &inp.offers, &me, &opps, fx, 300)
}

fn describe_synergy(b: &BoardSynergy) -> String {
    let pct = |x: f64| (x * 100.0).round();
    let mut parts = Vec::new();
    if let Some(c) = b.cards.iter().max_by(|x, y| x.utility.total_cmp(&y.utility)) {
        parts.push(format!("{} porte {} % de la force du board", c.name, pct(c.share)));
    }
    if let Some(p) = b.pairs.iter().find(|p| p.value > 0.0) {
        parts.push(format!("meilleur duo : {} (+{} points de victoire grâce à leurs effets combinés)", p.names.join(" + "), pct(p.value)));
    }
    if let Some(p) = b.pairs.iter().find(|p| p.value < -0.05) {
        parts.push(format!("{} se gênent ({} points)", p.names.join(" et "), pct(p.value)));
    }
    if let Some(o) = b.offers.iter().filter(|o| o.effect >= 0.03).max_by(|x, y| x.effect.total_cmp(&y.effect)) {
        let with = o.partner.as_ref().map_or(String::new(), |p| format!(", surtout avec {}", p.0));
        parts.push(format!("dans la taverne, {} irait bien avec ton board (+{} points{with})", o.name, pct(o.effect)));
    }
    if let Some(c) = b.cards.iter().min_by(|x, y| x.utility.total_cmp(&y.utility)).filter(|c| c.utility < 0.02 && c.tavern < 1.0) {
        parts.push(format!("{} n'apporte presque rien en combat", c.name));
    }
    let mut t = parts.join(" ; ");
    if !t.is_empty() {
        t.push('.');
    }
    t
}

fn describe_discover(a: &DiscoverAdvice) -> String {
    let Some(best) = a.ranked.first() else { return String::new() };
    let what = best.names.join(" + ");
    let mut text = match a.budget {
        Some(b) => format!("Avec tes {b} Chronum, prends {what}"),
        None => format!("Prends {what}"),
    };
    text.push_str(&format!(" (victoire estimée {} %).", (best.win * 100.0).round()));
    if let Some(second) = a.ranked.get(1) {
        text.push_str(&format!(" Sinon : {} ({:+.1}).", second.names.join(" + "), second.delta - best.delta));
    }
    text
}

fn step_text(s: &Step) -> String {
    match s.kind {
        "sell" => format!("vends {}", s.name),
        "upgrade" => format!("monte au {}", s.name.to_lowercase()),
        "buy" => format!("achète {}", s.name),
        "play" => format!("joue {}", s.name),
        "reroll" => format!("relance la taverne ({})", s.name),
        "freeze" => format!("gèle la taverne ({})", s.name),
        _ => s.name.clone(),
    }
}

impl Tavern {
    /// Ce que voit le conseiller : board, main, taverne, or, adversaires projetés.
    fn input(&mut self, st: &BgState, ctx: &Ctx) -> Option<(RecruitInput, Vec<serde_json::Value>, crate::bg::view::TavernView)> {
        let tav = st.tavern.clone()?;
        let pool = self.pool(ctx.fx);
        let (opponents, intel) = opponents(st, ctx, &pool);
        let mut seen: Vec<&MinionView> = st.board.iter().chain(&st.hand).collect();
        for kb in ctx.tracker.known_boards().values() {
            seen.extend(kb.board.iter());
        }
        let input = RecruitInput {
            turn: st.turn,
            gold: st.gold,
            tier: st.tier.max(1) as i32,
            upgrade_cost: tav.upgrade_cost,
            reroll_cost: tav.reroll_cost,
            hp: st.me.as_ref().map_or(30, |h| h.hp),
            taken: pool.taken(seen),
            board: st.board.clone(),
            hand: st.hand.clone(),
            offers: tav.offers.clone(),
            gem_bonus: st.gem_bonus,
            hero_power: st.hero_power.as_ref().map_or(String::new(), |p| p.card_id.clone()),
            hp_sdn: st.hero_power.as_ref().map_or([0; 4], |p| p.sdn),
            opponents,
            lobby: ctx.tracker.lobby_races(),
            spells: tav.spell_offers.clone(),
            deity: st.deity.clone(),
            synergy: 0.0,
            archetype: advisor::ARCHETYPE,
        };
        Some((input, intel, tav))
    }

    /// Fin du recrutement : le board réellement posé, évalué contre les mêmes adversaires que le
    /// plan conseillé.
    fn debrief_turn(&mut self, snap: &crate::bg::CombatSnapshot, ctx: &mut Ctx) {
        let Some((inp, rec)) = self.last.take().filter(|(_, r)| r.turn == snap.turn) else { return };
        let pool = self.pool(ctx.fx);
        let tier = snap.me.as_ref().map_or(inp.tier, |h| h.tier as i32);
        // En Duo, le combat peut s'ouvrir sur le board du coéquipier : on reprend alors le tien
        let board = if snap.my_board.is_empty() { ctx.tracker.state(ctx.game).board } else { snap.my_board.clone() };
        if board.is_empty() {
            return;
        }
        let (win, hp_loss) = advisor::evaluate_board(&inp, &board, tier, &pool, ctx.fx, 200);
        let plan = rec.best.steps.iter().map(step_text).collect::<Vec<_>>().join(", ");
        self.debrief.push(DebriefTurn {
            turn: snap.turn,
            plan: if plan.is_empty() { "garder le board".into() } else { plan },
            plan_win: rec.best.win,
            actual_win: win,
            plan_hp_loss: rec.best.hp_loss,
            actual_hp_loss: hp_loss,
        });
        let followed = self.debrief.iter().filter(|d| (d.plan_win - d.actual_win).abs() < 0.03).count();
        let mut gaps: Vec<&DebriefTurn> = self.debrief.iter().filter(|d| d.plan_win - d.actual_win >= 0.05).collect();
        gaps.sort_by(|a, b| (b.plan_win - b.actual_win).total_cmp(&(a.plan_win - a.actual_win)));
        let text = match gaps.first() {
            None => format!("Tes choix valent ceux du conseiller sur les {} tours analysés.", self.debrief.len()),
            Some(d) => format!(
                "Plus gros écart au tour {} : le conseil ({}) donnait {} % de victoire, ton board {} %.",
                d.turn,
                d.plan,
                (d.plan_win * 100.0).round(),
                (d.actual_win * 100.0).round()
            ),
        };
        ctx.advise(
            NAME,
            "debrief",
            "Débrief".into(),
            text,
            "info",
            json!({ "kind": "debrief", "turns": self.debrief, "followed": followed, "total": self.debrief.len() }),
        );
    }
}

impl Plugin for Tavern {
    fn name(&self) -> &'static str {
        NAME
    }
    fn title(&self) -> &'static str {
        "Conseiller de taverne"
    }

    fn on_event(&mut self, ev: &BgEvent, ctx: &mut Ctx) {
        match ev {
            BgEvent::GameStart => {
                self.seq += 1; // un calcul de la partie précédente ne s'affichera pas
                self.pool = None;
                self.last_key.clear();
                self.last = None;
                self.debrief.clear();
                ctx.clear(NAME, "plan");
                ctx.clear(NAME, "odds");
                ctx.clear(NAME, "debrief");
            }
            BgEvent::CombatStart(snap) => {
                // La taverne est fermée : on fige le plan (il reste visible pour le debrief).
                self.seq += 1;
                ctx.clear(NAME, "odds");
                self.debrief_turn(snap, ctx);
            }
            BgEvent::DiscoverOffered(d) if ctx.live && ctx.tracker.phase == "shop" => {
                let st = ctx.tracker.state(ctx.game);
                let Some((input, _, _)) = self.input(&st, ctx) else { return };
                self.dseq += 1;
                let job = Job { seq: self.dseq, input, pool: self.pool(ctx.fx), discover: Some(d.clone()), synergy: false };
                let (tx, _) = self.dworker.get_or_insert_with(|| spawn_worker(ctx.fx_shared.clone()));
                let _ = tx.send(job);
            }
            BgEvent::DiscoverChosen(_) => {
                self.dseq += 1;
                ctx.clear(NAME, "discover");
            }
            BgEvent::ShopStart { .. } | BgEvent::TavernChanged if ctx.live && ctx.tracker.phase == "shop" => {
                let st = ctx.tracker.state(ctx.game);
                let Some((input, intel, tav)) = self.input(&st, ctx) else { return };
                let pool = self.pool(ctx.fx);
                ctx.advise(NAME, "lobby", "Le lobby".into(), String::new(), "info", json!({ "kind": "lobby", "turn": st.turn, "players": intel }));
                let k = key(&input);
                if k == self.last_key || tav.offers.is_empty() {
                    return;
                }
                self.last_key = k;
                let races = race_odds(&input, &pool);
                let pairs = advisor::roll_odds(&input, &pool, input.gold);
                ctx.advise(
                    NAME,
                    "odds",
                    "Probabilités de la taverne".into(),
                    String::new(),
                    "info",
                    json!({ "kind": "odds", "races": races, "pairs": pairs, "lobby": tav.lobby_races, "gold": input.gold, "reroll_cost": input.reroll_cost }),
                );
                self.seq += 1;
                // Synergies du board : seulement quand le board a changé
                let sk = input.board.iter().map(|m| format!("{}:{}:{}", m.card_id, m.atk, m.hp)).collect::<Vec<_>>().join(",");
                if sk != self.syn_key && !input.board.is_empty() {
                    self.syn_key = sk;
                    self.sseq += 1;
                    let job = Job { seq: self.sseq, input: input.clone(), pool: pool.clone(), discover: None, synergy: true };
                    let (tx, _) = self.sworker.get_or_insert_with(|| spawn_worker(ctx.fx_shared.clone()));
                    let _ = tx.send(job);
                }
                let job = Job { seq: self.seq, input, pool, discover: None, synergy: false };
                let _ = self.worker(ctx.fx_shared).send(job);
            }
            _ => {}
        }
    }

    fn poll(&mut self, ctx: &mut Ctx) -> bool {
        let mut changed = false;
        if let Some((_, rx)) = self.sworker.as_ref() {
            while let Ok(done) = rx.try_recv() {
                let Some(b) = done.syn.filter(|_| done.seq == self.sseq) else { continue };
                ctx.advise(NAME, "synergy", "Synergies du board".into(), describe_synergy(&b), "info", json!({ "kind": "synergy", "board": b }));
                changed = true;
            }
        }
        if let Some((_, rx)) = self.dworker.as_ref() {
            while let Ok(done) = rx.try_recv() {
                let Some(a) = done.disc.filter(|_| done.seq == self.dseq) else { continue };
                let text = describe_discover(&a);
                ctx.advise(NAME, "discover", a.source_name.clone(), text, "good", json!({ "kind": "discover", "advice": a }));
                changed = true;
            }
        }
        let Some((_, rx)) = self.worker.as_ref() else { return changed };
        while let Ok(done) = rx.try_recv() {
            if done.seq != self.seq {
                continue;
            }
            match done.rec {
                Some(rec) => {
                    self.last = Some((done.input, rec.clone()));
                    let level = if rec.best.lethal > 0.05 { "danger" } else { "good" };
                    ctx.advise(NAME, "plan", format!("Plan du tour {}", rec.turn), describe(&rec), level, json!({ "kind": "plan", "rec": rec }));
                }
                None => log::warn!("Le conseiller de taverne a échoué sur ce tour"),
            }
            changed = true;
        }
        changed
    }
}
