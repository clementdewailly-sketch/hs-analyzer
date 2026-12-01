//! Conseils de taverne pendant le recrutement :
//! - probabilités immédiates (paires à tripler, types du board) à partir du pool ;
//! - plan du tour et classement des serviteurs proposés, calculés par le moteur de
//!   recrutement (`bg::advisor`) dans un thread à part pour ne jamais bloquer la lecture.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, RwLock};

use serde::Serialize;
use serde_json::json;

use super::{Ctx, Plugin};
use crate::bg::advisor::{self, Opponent, Recommendation, RecruitInput, Step};
use crate::bg::pool::{Odds, Pool};
use crate::bg::{BgEvent, BgState, MinionView};
use crate::sim::engine::{race_bits, RACES};
use crate::sim::{Effects, Side};

const NAME: &str = "tavern";

struct Job {
    seq: u64,
    input: RecruitInput,
    pool: Arc<Pool>,
}

struct Done {
    seq: u64,
    rec: Option<Recommendation>,
}

pub struct Tavern {
    pool: Option<Arc<Pool>>,
    worker: Option<(Sender<Job>, Receiver<Done>)>,
    seq: u64,
    /// Empreinte de la dernière demande (on ne recalcule pas un état identique)
    last_key: String,
}

impl Tavern {
    pub fn new() -> Self {
        Tavern { pool: None, worker: None, seq: 0, last_key: String::new() }
    }

    fn worker(&mut self, fx: &Arc<RwLock<Effects>>) -> &Sender<Job> {
        let (tx, _) = self.worker.get_or_insert_with(|| spawn_worker(fx.clone()));
        tx
    }

    fn pool(&mut self, fx: &Effects) -> Arc<Pool> {
        if self.pool.as_ref().map_or(true, |p| p.is_empty()) {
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
                let rec = {
                    let fx = fx.read().unwrap_or_else(|e| e.into_inner());
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| advisor::advise(&job.input, &job.pool, &fx))).ok()
                };
                if done_tx.send(Done { seq: job.seq, rec }).is_err() {
                    return;
                }
            }
        })
        .expect("thread du conseiller");
    (job_tx, done_rx)
}

/// Adversaires de référence : le prochain d'abord, puis les boards vus le plus récemment.
fn opponents(st: &BgState, ctx: &Ctx) -> Vec<Opponent> {
    let next = st.next_opponent.as_ref().map(|h| h.player_id);
    let mut list: Vec<(bool, i64, Opponent)> = Vec::new();
    for (pid, kb) in ctx.tracker.known_boards() {
        let Some(hero) = st.leaderboard.iter().find(|h| h.player_id == *pid) else { continue };
        if hero.dead || hero.hp <= 0 || kb.board.is_empty() {
            continue;
        }
        // Le board a grandi depuis qu'on l'a vu : petite estimation de croissance.
        let age = (st.turn - kb.turn - 1).clamp(0, 3) as i32;
        let board = kb
            .board
            .iter()
            .map(|m| {
                let mut s = m.to_sim(ctx.fx);
                s.atk += age;
                s.hp += age;
                s
            })
            .collect();
        let is_next = next == Some(*pid);
        let side = Side {
            board,
            tier: hero.tier.max(1) as i32,
            hero_hp: hero.hp.max(1) as i32,
            gem_bonus: kb.gem_bonus,
            hero_power: kb.hero_power.as_ref().map_or(String::new(), |p| p.card_id.clone()),
            hp_sdn: kb.hero_power.as_ref().map_or([0; 4], |p| p.sdn),
            turn: st.turn as i32,
            ..Default::default()
        };
        let weight = if is_next { 2.0 } else { 1.0 } * if st.turn - kb.turn >= 4 { 0.5 } else { 1.0 };
        list.push((is_next, kb.turn, Opponent { name: hero.name.clone(), weight, side }));
    }
    list.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    list.into_iter().map(|(_, _, o)| o).collect()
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

fn step_text(s: &Step) -> String {
    match s.kind {
        "sell" => format!("vends {}", s.name),
        "upgrade" => format!("monte au {}", s.name.to_lowercase()),
        "buy" => format!("achète {}", s.name),
        "play" => format!("joue {}", s.name),
        _ => s.name.clone(),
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
                ctx.clear(NAME, "plan");
                ctx.clear(NAME, "odds");
            }
            BgEvent::CombatStart(_) => {
                // La taverne est fermée : on fige le plan (il reste visible pour le debrief).
                self.seq += 1;
                ctx.clear(NAME, "odds");
            }
            BgEvent::ShopStart { .. } | BgEvent::TavernChanged if ctx.live && ctx.tracker.phase == "shop" => {
                let st = ctx.tracker.state(ctx.game);
                let Some(tav) = st.tavern.clone() else { return };
                let pool = self.pool(ctx.fx);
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
                    opponents: opponents(&st, ctx),
                    lobby: ctx.tracker.lobby_races(),
                };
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
                let job = Job { seq: self.seq, input, pool };
                let _ = self.worker(ctx.fx_shared).send(job);
            }
            _ => {}
        }
    }

    fn poll(&mut self, ctx: &mut Ctx) -> bool {
        let Some((_, rx)) = self.worker.as_ref() else { return false };
        let mut changed = false;
        while let Ok(done) = rx.try_recv() {
            if done.seq != self.seq {
                continue;
            }
            match done.rec {
                Some(rec) => {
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
