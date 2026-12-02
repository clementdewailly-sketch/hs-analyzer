//! Le labo en ligne de commande.
//!   lab calibrate <cards.json> <real.json> <dossier>   cale le labo sur les vraies parties
//!   lab run <cards.json> <dossier> <parties>            joue, exporte, teste les projections
//!   lab guided <cards.json> <dossier> <parties>         un joueur suit le conseiller : que valent ses conseils ?
use std::collections::HashMap;
use std::io::Write;

use hs_core::bg::pool::{Odds, Pool};
use hs_core::bg::projection::{self, Growth, Now, Params};
use hs_core::bg::{KnownBoard, MinionView};
use hs_core::carddb::CardDb;
use hs_core::lab::{Arena, Config, Record, MAX_ROUNDS};
use hs_core::sim::Effects;
use serde_json::Value;

const ROUNDS: usize = 14;

static CARDS: std::sync::OnceLock<CardDb> = std::sync::OnceLock::new();

fn setup(cards: &str) -> (Effects, Pool) {
    let cdb = CardDb::from_json(&std::fs::read(cards).unwrap()).unwrap();
    let mut fx = Effects::new();
    fx.load_cards(&cdb.golden_to_base, cdb.sim_cards());
    if std::env::var("LAB_TEXT").is_ok() {
        fx.load_texts(cdb.cards.values().map(|c| (c.id.as_str(), c.text.as_str())));
    }
    let pool = Pool::from_effects(&fx);
    let _ = CARDS.set(cdb);
    (fx, pool)
}

/// Le labo, avec les effets de taverne mesurés si LAB_EFFECTS désigne un cerveau (cerveau.json).
fn arena<'a>(cfg: Config, pool: &'a Pool, fx: &'a Effects) -> Arena<'a> {
    let mut a = Arena::new(cfg, pool, fx);
    // Effets lus dans le texte de chaque carte du pool (LAB_TEXT = facteur de correction)
    if let (Ok(f), Some(db)) = (std::env::var("LAB_TEXT"), CARDS.get()) {
        let text = pool
            .cards
            .iter()
            .filter_map(|c| db.get(&c.id).and_then(|card| hs_core::bg::cardtext::parse(&card.text, fx.sdn_of(&c.id))).map(|t| (c.id.clone(), t)))
            .collect();
        a = a.with_text(text, f.parse().unwrap_or(1.0));
    }
    // Sorts de la taverne achetés par les bots (LAB_SPELLS=1)
    let spells = |a: Arena<'a>| -> Arena<'a> {
        let (Ok(_), Some(db)) = (std::env::var("LAB_SPELLS"), CARDS.get()) else { return a };
        let list: Vec<(String, i32)> = db.cards.values().filter(|c| c.kind == "BATTLEGROUND_SPELL" && (1..=6).contains(&c.tech_level)).map(|c| (c.id.clone(), c.tech_level)).collect();
        let text = list.iter().filter_map(|(id, _)| hs_core::bg::cardtext::parse_spell(&db.cards[id].text, fx.sdn_of(id)).map(|t| (id.clone(), t))).collect();
        let a = a.with_spells(list, text);
        eprintln!("sorts achetables : {}", a.spells.len());
        a
    };
    let Ok(path) = std::env::var("LAB_EFFECTS") else { return spells(a) };
    let b: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let table = serde_json::from_value(b["tavern"].clone()).unwrap_or_default();
    let boost = serde_json::from_value(b["shop_boost"].clone()).unwrap_or_default();
    spells(a.with_measured(table, boost))
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// Ce que montrent les vraies parties, tour par tour.
struct Real {
    med: Vec<f64>,
    q25: Vec<f64>,
    q80: Vec<f64>,
    tier: Vec<f64>,
    n: Vec<usize>,
}

fn real(path: &str) -> Real {
    let d: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut by: Vec<Vec<f64>> = vec![Vec::new(); ROUNDS + 2];
    for b in d["boards"].as_array().unwrap() {
        let r = b["round"].as_u64().unwrap() as usize;
        if r <= ROUNDS + 1 && b["size"].as_u64().unwrap() > 0 {
            by[r].push(b["avg"].as_f64().unwrap());
        }
    }
    let mut tiers: Vec<Vec<f64>> = vec![Vec::new(); ROUNDS + 2];
    for l in d["lobby"].as_array().unwrap() {
        let r = l["round"].as_u64().unwrap() as usize;
        if r <= ROUNDS + 1 && l["dead"] == false && l["duo"] == false {
            tiers[r].push(l["tier"].as_f64().unwrap());
        }
    }
    // Lissage sur trois tours (peu de boards par tour) et croissance imposée.
    let mut med = vec![0.0; ROUNDS + 1];
    let mut q25 = vec![0.0; ROUNDS + 1];
    let mut q80 = vec![0.0; ROUNDS + 1];
    let mut n = vec![0; ROUNDS + 1];
    for r in 1..=ROUNDS {
        let mut w: Vec<f64> = (r.saturating_sub(1).max(1)..=r + 1).flat_map(|k| by[k].iter().map(move |x| x / 1.0)).collect();
        n[r] = by[r].len();
        med[r] = quantile(&mut w, 0.5);
        q25[r] = quantile(&mut w, 0.25);
        q80[r] = quantile(&mut w, 0.8);
    }
    for r in 2..=ROUNDS {
        med[r] = med[r].max(med[r - 1]);
        q25[r] = q25[r].max(q25[r - 1]);
        q80[r] = q80[r].max(q80[r - 1]);
    }
    let tier = (0..=ROUNDS).map(|r| if tiers[r].is_empty() { f64::NAN } else { tiers[r].iter().sum::<f64>() / tiers[r].len() as f64 }).collect();
    Real { med, q25, q80, tier, n }
}

struct Stats {
    med: Vec<f64>,
    q25: Vec<f64>,
    q80: Vec<f64>,
    tier: Vec<f64>,
}

fn run(arena: &Arena, games: u64, seed: u64) -> (Vec<Record>, Stats) {
    let mut recs = Vec::new();
    for g in 0..games {
        recs.extend(arena.play(seed + g).records);
    }
    let mut by: Vec<Vec<f64>> = vec![Vec::new(); MAX_ROUNDS + 1];
    let mut tiers: Vec<Vec<f64>> = vec![Vec::new(); MAX_ROUNDS + 1];
    for r in &recs {
        if r.size > 0 {
            by[r.round].push(r.avg);
        }
        tiers[r.round].push(r.tier as f64);
    }
    let st = Stats {
        med: by.iter_mut().map(|v| quantile(v, 0.5)).collect(),
        q25: by.iter_mut().map(|v| quantile(v, 0.25)).collect(),
        q80: by.iter_mut().map(|v| quantile(v, 0.8)).collect(),
        tier: tiers.iter().map(|v| if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }).collect(),
    };
    (recs, st)
}

/// Pente de log(stats par serviteur) selon l'écart de niveau avec les autres au même tour.
fn tier_slope(recs: &[Record]) -> f64 {
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for r in 4..=12 {
        let v: Vec<&Record> = recs.iter().filter(|x| x.round == r && x.size > 0).collect();
        if v.len() < 3 {
            continue;
        }
        let mt = v.iter().map(|x| x.tier as f64).sum::<f64>() / v.len() as f64;
        let my = v.iter().map(|x| x.avg.ln()).sum::<f64>() / v.len() as f64;
        for x in v {
            sxy += (x.tier as f64 - mt) * (x.avg.ln() - my);
            sxx += (x.tier as f64 - mt).powi(2);
        }
    }
    sxy / sxx.max(1e-9)
}

fn calibrate(a: &[String]) {
    let (fx, pool) = setup(&a[0]);
    let re = real(&a[1]);
    let dir = &a[2];
    // 1. Courbe de niveau : le décalage qui colle le mieux aux vrais lobbys solo
    let mut best = (f64::MAX, 0);
    for shift in -1..=2 {
        let cfg = Config { curve_shift: shift, ..Config::default() };
        let (_, st) = run(&arena(cfg, &pool, &fx), 120, 1);
        let err: f64 = (2..=ROUNDS).filter(|r| !re.tier[*r].is_nan()).map(|r| (st.tier[r] - re.tier[r]).powi(2)).sum();
        println!("décalage {shift:+} : écart des niveaux {err:.2}");
        if err < best.0 {
            best = (err, shift);
        }
    }
    let mut cfg = Config { curve_shift: best.1, ..Config::default() };
    fit_budget(&mut cfg, &re, &pool, &fx);
    // 3. Dispersion entre joueurs (q80 / q25 des boards d'un même tour) et instabilité d'un
    //    tour à l'autre (erreur des projections sur les vraies parties : x1,9 à 2-4 tours)
    let target: f64 = (3..=ROUNDS).map(|r| (re.q80[r] / re.q25[r]).ln()).sum::<f64>() / (ROUNDS - 2) as f64;
    let real_proj = 1.9f64.ln();
    let mut best = (f64::MAX, cfg.spread, cfg.drift);
    for spread in [0.6, 0.8, 1.0, 1.2] {
        for drift in [0.0, 0.15, 0.3, 0.45] {
            let c = Config { spread, drift, ..cfg.clone() };
            let arena = arena(c, &pool, &fx);
            let (recs, st) = run(&arena, 160, 7);
            let got: f64 = (3..=ROUNDS).map(|r| (st.q80[r] / st.q25[r]).ln()).sum::<f64>() / (ROUNDS - 2) as f64;
            let mut gr = Growth::default();
            for r in recs.iter().filter(|r| r.game < 7 + 100 && r.size > 0) {
                gr.observe(r.round as i64, &view(r));
            }
            let test: Vec<Record> = recs.into_iter().filter(|r| r.game >= 7 + 100).collect();
            let (cov, err, _) = eval_projections(&test, &gr, &fx, &pool, &projection::PARAMS, 2..=4);
            let score = (got - target).abs() + (err.ln() - real_proj).abs();
            println!("dispersion {spread} / instabilité {drift} : q80/q25 x{:.2} (réel x{:.2}), projections x{err:.2} et {:.0} % (réel x1,9 et ~60 %)", got.exp(), target.exp(), 100.0 * cov);
            if score < best.0 {
                best = (score, spread, drift);
            }
        }
    }
    cfg.spread = best.1;
    cfg.drift = best.2;
    fit_budget(&mut cfg, &re, &pool, &fx);
    // 4. Monter coûte du tempo : dans les vraies parties, à tour égal, un niveau d'avance va avec
    //    des boards plus faibles (pente -0,20 sur 89 boards). Le rendement d'un niveau d'avance
    //    est calé pour retrouver cette pente.
    let mut best = (f64::MAX, 1.0);
    for y in [0.7, 0.85, 1.0, 1.15, 1.3, 1.5] {
        let c = Config { tier_yield: y, ..cfg.clone() };
        let (recs, _) = run(&arena(c, &pool, &fx), 160, 11);
        let slope = tier_slope(&recs);
        println!("rendement d'un niveau d'avance x{y} : pente {slope:+.3} (réel -0,203)");
        if (slope + 0.203).abs() < best.0 {
            best = ((slope + 0.203).abs(), y);
        }
    }
    cfg.tier_yield = best.1;
    fit_budget(&mut cfg, &re, &pool, &fx);
    let (_, st) = run(&arena(cfg.clone(), &pool, &fx), 200, 99);
    let mut out = String::from("| Tour | Boards réels | Réel q25 / médian / q80 | Labo q25 / médian / q80 | Niveau réel | Niveau labo |\n|---|---|---|---|---|---|\n");
    for r in 1..=ROUNDS {
        out.push_str(&format!(
            "| {r} | {} | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {:.2} | {:.2} |\n",
            re.n[r], re.q25[r], re.med[r], re.q80[r], st.q25[r], st.med[r], st.q80[r], re.tier[r], st.tier[r]
        ));
    }
    println!("\n{out}");
    std::fs::write(format!("{dir}/config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    std::fs::write(format!("{dir}/calibrage.md"), out).unwrap();
}

/// Budget de stats par tour : calé tour après tour, du début à la fin de partie.
fn fit_budget(cfg: &mut Config, re: &Real, pool: &Pool, fx: &Effects) {
    for r in 1..=ROUNDS {
        for it in 0..4 {
            let (_, st) = run(&arena(cfg.clone(), pool, fx), 160, 1000 + (r * 10 + it) as u64 * 1000);
            if re.med[r].is_nan() || st.med[r].is_nan() {
                break;
            }
            let ratio = (re.med[r] / st.med[r].max(0.5)).clamp(0.3, 3.0);
            // L'écart vient du budget de ce tour : on le corrige en stats par serviteur
            let gap = (re.med[r] - st.med[r]) * 7.0;
            cfg.scaling[r] = (cfg.scaling[r] + gap * 0.8).max(0.0);
            for k in r + 1..cfg.scaling.len() {
                cfg.scaling[k] = (cfg.scaling[k] * ratio.powf(0.5)).max(0.0);
            }
            if (ratio - 1.0).abs() < 0.03 {
                break;
            }
        }
    }
    {
        let (_, st) = run(&arena(cfg.clone(), pool, fx), 200, 5);
        let err: f64 = (1..=ROUNDS).filter(|r| !re.med[*r].is_nan()).map(|r| (re.med[r] / st.med[r]).ln().abs()).sum::<f64>() / ROUNDS as f64;
        println!("budget calé : écart moyen x{:.3}", err.exp());
    }
}

fn view(r: &Record) -> Vec<MinionView> {
    r.board.iter().map(MinionView::from_sim).collect()
}

/// Projections testées sur des parties dont on connaît tout.
fn eval_projections(recs: &[Record], train: &Growth, fx: &Effects, pool: &Pool, pr: &Params, ks: std::ops::RangeInclusive<usize>) -> (f64, f64, Vec<(usize, f64, f64, usize)>) {
    let mut by: HashMap<(u64, usize), Vec<&Record>> = HashMap::new();
    for r in recs {
        by.entry((r.game, r.pid)).or_default().push(r);
    }
    let odds = Odds::new(pool, 0, &HashMap::new());
    let mut per_k: Vec<(usize, f64, f64, usize)> = (0..=5).map(|k| (k, 0.0, 0.0, 0)).collect();
    let (mut n, mut inside, mut lerr) = (0usize, 0usize, 0.0);
    for v in by.values() {
        for (i, a) in v.iter().enumerate() {
            for b in v.iter().skip(i + 1) {
                let k = b.round - a.round;
                if !ks.contains(&k) || a.size < 2 || b.size == 0 {
                    continue;
                }
                let kb = KnownBoard { turn: a.round as i64, board: view(a), hero_power: None, gem_bonus: (0, 0), tier: a.tier as i64, triples: a.triples as i64, deity: None };
                let now = Now { turn: b.round as i64, tier: b.tier as i64, triples: b.triples as i64, streak: b.streak };
                let sc = projection::project_with(train, pr, &kb, &now, &odds, pool, fx, (a.game << 8) ^ a.pid as u64);
                if sc.len() != 3 {
                    continue;
                }
                let real = b.stats as f64;
                let e = (sc[1].stats().max(1) as f64 / real.max(1.0)).ln().abs();
                let ins = real >= sc[0].stats() as f64 && real <= sc[2].stats() as f64;
                n += 1;
                inside += usize::from(ins);
                lerr += e;
                per_k[k].1 += f64::from(u8::from(ins));
                per_k[k].2 += e;
                per_k[k].3 += 1;
            }
        }
    }
    (inside as f64 / n.max(1) as f64, (lerr / n.max(1) as f64).exp(), per_k)
}

fn run_lab(a: &[String]) {
    let (fx, pool) = setup(&a[0]);
    let dir = &a[1];
    let games: u64 = a[2].parse().unwrap();
    let cfg: Config = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/config.json")).unwrap()).unwrap();
    let arena = arena(cfg, &pool, &fx);
    let t0 = std::time::Instant::now();
    let mut recs = Vec::new();
    for g in 0..games {
        recs.extend(arena.play(1_000_000 + g).records);
    }
    println!("{games} parties, {} lignes, {:.1} s, {} pouvoirs héroïques mesurés", recs.len(), t0.elapsed().as_secs_f64(), arena.powers.len());
    let (m, t, b) = (arena.from_measured.get(), arena.from_text.get(), arena.from_budget.get());
    let all = (m + t + b).max(1.0);
    println!(
        "Stats gagnées hors combat : {:.0} % par les effets mesurés, {:.0} % par les textes des cartes, {:.0} % par le budget global",
        100.0 * m / all,
        100.0 * t / all,
        100.0 * b / all
    );
    let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/records.jsonl")).unwrap());
    for r in &recs {
        writeln!(f, "{}", serde_json::to_string(r).unwrap()).unwrap();
    }
    drop(f);
    // Boards typiques appris sur la première moitié, projections testées sur la seconde.
    let half = 1_000_000 + games / 2;
    let mut gr = Growth::default();
    for r in recs.iter().filter(|r| r.game < half && r.size > 0) {
        gr.observe(r.round as i64, &view(r));
    }
    let test: Vec<Record> = recs.into_iter().filter(|r| r.game >= half && r.game < half + 150).collect();
    let base = projection::PARAMS;
    let (cov, err, per_k) = eval_projections(&test, &gr, &fx, &pool, &base, 1..=5);
    println!("\nProjections actuelles : réel dans la fourchette {:.0} %, écart du médian x{:.2}", 100.0 * cov, err);
    for (k, ins, e, n) in per_k.iter().filter(|x| x.3 > 0) {
        println!("  vu il y a {k} tour(s) : {n} cas, fourchette {:.0} %, écart x{:.2}", 100.0 * ins / *n as f64, (e / *n as f64).exp());
    }
    // Recherche des meilleurs réglages
    println!("\nRéglages testés (persistance, série, triple) :");
    let mut best = (f64::MAX, base);
    for persist in [0.6, 0.7, 0.8, 0.9, 1.0] {
        for streak in [0.0, 0.03, 0.06] {
            for triple in [0.0, 0.06, 0.12] {
                let pr = Params { persist, streak, triple, ..base };
                let (cov, err, _) = eval_projections(&test, &gr, &fx, &pool, &pr, 1..=5);
                if err < best.0 {
                    best = (err, pr);
                }
                if triple == 0.06 && streak == 0.03 {
                    println!("  {persist:.1} / {streak:.2} / {triple:.2} : écart x{err:.3}, fourchette {:.0} %", 100.0 * cov);
                }
            }
        }
    }
    let mut pr = best.1;
    // Quantiles des scénarios : viser une fourchette qui contient le réel une fois sur deux
    for (lo, hi) in [(0.1, 0.9), (0.15, 0.85), (0.2, 0.8), (0.25, 0.75)] {
        let p = Params { q: [lo, 0.5, hi], ..pr };
        let (cov, err, _) = eval_projections(&test, &gr, &fx, &pool, &p, 1..=5);
        println!("  quantiles {lo}–{hi} : fourchette {:.0} %, écart x{err:.3}", 100.0 * cov);
        if (cov - 0.5).abs() < 0.08 {
            pr.q = p.q;
        }
    }
    println!("\nMeilleurs réglages : {}", serde_json::to_string(&pr).unwrap());
    std::fs::write(format!("{dir}/params.json"), serde_json::to_string_pretty(&pr).unwrap()).unwrap();
}

/// Place du joueur 0 avec et sans le conseiller, sur les mêmes parties.
fn guided(a: &[String]) {
    let (fx, pool) = setup(&a[0]);
    let games: u64 = a[2].parse().unwrap();
    let cfg: Config = serde_json::from_str(&std::fs::read_to_string(format!("{}/config.json", a[1])).unwrap()).unwrap();
    let t0 = std::time::Instant::now();
    for with in [false, true] {
        let mut arena = arena(cfg.clone(), &pool, &fx);
        arena.guided = with.then_some(0);
        let (mut place, mut top4, mut win) = (0.0, 0, 0);
        let mut by_round = [(0.0, 0.0, 0.0, 0); 13];
        for g in 0..games {
            let log = arena.play(1000 + g);
            for r in log.records.iter().filter(|r| r.pid == 0 && r.round < 13) {
                let x = &mut by_round[r.round];
                x.0 += r.tier as f64;
                x.1 += r.stats as f64;
                x.2 += r.hp as f64;
                x.3 += 1;
            }
            let p = log.records.iter().find(|r| r.pid == 0).map_or(8, |r| r.placement);
            place += p as f64;
            top4 += usize::from(p <= 4);
            win += usize::from(p == 1);
        }
        let n = games as f64;
        println!(
            "{} : place moyenne {:.2}, top 4 {:.0} %, 1re place {:.0} % ({} parties, {:.0} s)",
            if with { "Joueur guidé par le conseiller" } else { "Même joueur, en bot ordinaire" },
            place / n,
            100.0 * top4 as f64 / n,
            100.0 * win as f64 / n,
            games,
            t0.elapsed().as_secs_f64()
        );
        let rows: Vec<String> = by_round.iter().enumerate().skip(2).step_by(2).filter(|(_, x)| x.3 > 0).map(|(r, x)| format!("T{r} niv {:.1} stats {:.0} PV {:.0}", x.0 / x.3 as f64, x.1 / x.3 as f64, x.2 / x.3 as f64)).collect();
        println!("  {}", rows.join(" | "));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "calibrate" => calibrate(&a[1..]),
        "run" => run_lab(&a[1..]),
        "guided" => guided(&a[1..]),
        _ => eprintln!("usage : lab calibrate|run …"),
    }
}
