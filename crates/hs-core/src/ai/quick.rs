//! Bob sans Ollama : des questions toutes prêtes, auxquelles l'app répond elle-même à partir de
//! ce qu'elle sait de la partie (plan du simulateur, lobby, projections, labo, mémoire de l'IA).
//! Les réponses sont courtes, dans la voix de Bob, et ne disent que ce que les données montrent.

use serde_json::Value;

use crate::bg::tavernfx;
use crate::engine::Payload;

/// Les questions proposées au joueur : (identifiant, question).
pub const QUESTIONS: [(&str, &str); 10] = [
    ("plan", "Qu'est-ce que je fais ce tour ?"),
    ("level", "Je monte de niveau ?"),
    ("synergy", "Quelles offres vont avec mon board ?"),
    ("next", "Comment s'annonce le prochain combat ?"),
    ("danger", "Qui est le plus dangereux ?"),
    ("game", "Où j'en suis dans la partie ?"),
    ("last", "Qu'est-ce qui s'est passé au dernier combat ?"),
    ("cards", "Que font mes cartes ?"),
    ("hero", "Quel héros je prends ?"),
    ("debrief", "Comment j'ai joué par rapport au conseil ?"),
];

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

fn find<'a>(p: &'a Payload, plugin: &str, key: &str) -> Option<&'a Value> {
    p.advice.iter().find(|a| a.plugin == plugin && a.key == key).map(|a| &a.data)
}

fn verb(kind: &str) -> &str {
    match kind {
        "buy" => "achète",
        "sell" => "vends",
        "play" => "pose",
        "upgrade" => "monte de niveau",
        "reroll" => "relance",
        "freeze" => "gèle",
        "spell" => "achète le sort",
        _ => kind,
    }
}

fn steps(plan: &Value) -> String {
    let s: Vec<String> = plan["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|st| {
            let name = st["name"].as_str().unwrap_or("");
            let kind = st["kind"].as_str().unwrap_or("");
            if kind == "upgrade" {
                format!("monte au {}", name.to_lowercase())
            } else if name.is_empty() {
                verb(kind).to_string()
            } else {
                format!("{} {name}", verb(kind))
            }
        })
        .collect();
    if s.is_empty() {
        "garde ton board tel quel".into()
    } else {
        s.join(", puis ")
    }
}

/// La réponse de Bob à une question toute prête.
pub fn answer(id: &str, p: &Payload) -> String {
    let Some(s) = p.state.as_ref() else {
        return "Pas de partie en cours, l'ami. Lance une partie de Battlegrounds et repose-moi la question !".into();
    };
    let text = match id {
        "plan" => plan(p),
        "level" => level(p),
        "synergy" => synergy(p),
        "next" => next(p),
        "danger" => danger(p),
        "game" => game(p),
        "last" => last(p),
        "cards" => cards(p),
        "hero" => hero(p),
        "debrief" => debrief(p),
        _ => None,
    };
    text.unwrap_or_else(|| {
        if s.phase == "over" {
            "La partie est finie ! Pose-moi tes questions pendant la prochaine.".into()
        } else {
            "Je n'ai pas encore de quoi te répondre là-dessus. Repose-moi la question dans un instant.".into()
        }
    })
}

fn rec(p: &Payload) -> Option<&Value> {
    find(p, "tavern", "plan").map(|d| &d["rec"]).filter(|r| p.state.as_ref().is_some_and(|s| r["turn"] == s.turn))
}

fn plan(p: &Payload) -> Option<String> {
    let r = rec(p)?;
    let best = &r["best"];
    let gain = best["win"].as_f64().unwrap_or(0.0) - r["baseline"]["win"].as_f64().unwrap_or(0.0);
    let mut t =
        format!("Mon conseil : {}. Ça te donne {} de victoire au prochain combat", steps(best), pct(best["win"].as_f64().unwrap_or(0.0)));
    if gain.abs() >= 0.02 {
        t.push_str(&format!(" ({}{} par rapport à ne rien faire)", if gain > 0.0 { "+" } else { "" }, pct(gain)));
    }
    t.push('.');
    if let Some(alt) = r["alternatives"].as_array().and_then(|a| a.first()) {
        t.push_str(&format!(" Autre option : {} ({} de victoire).", steps(alt), pct(alt["win"].as_f64().unwrap_or(0.0))));
    }
    if r["synthetic"] == true {
        t.push_str(" Je ne connais encore personne dans le lobby : j'ai simulé contre des boards typiques.");
    }
    Some(t)
}

fn level(p: &Payload) -> Option<String> {
    let r = rec(p)?;
    let s = p.state.as_ref()?;
    let ups = |pl: &Value| pl["upgrade"] == true;
    let best_up = ups(&r["best"]);
    let alt_up = r["alternatives"].as_array().into_iter().flatten().find(|a| ups(a) != best_up);
    let cost = s.tavern.as_ref().map(|t| t.upgrade_cost);
    let mut t = if best_up {
        format!("Oui, monte ! Le meilleur plan passe par le niveau {} : {}.", s.tier + 1, steps(&r["best"]))
    } else if s.tier >= 6 {
        "Tu es déjà au niveau maximum, concentre-toi sur ton board.".into()
    } else {
        format!("Pas ce tour-ci : le meilleur plan garde le niveau {} ({}).", s.tier, steps(&r["best"]))
    };
    if let Some(a) = alt_up {
        let d = r["best"]["win"].as_f64().unwrap_or(0.0) - a["win"].as_f64().unwrap_or(0.0);
        if d.abs() < 0.01 {
            t.push_str(&format!(
                " L'autre choix ({}) fait aussi bien au prochain combat : la différence se jouera sur les tours suivants.",
                steps(a)
            ));
        } else {
            t.push_str(&format!(
                " L'autre choix ({}) fait {} de victoire, soit {} de moins.",
                steps(a),
                pct(a["win"].as_f64().unwrap_or(0.0)),
                pct(d.abs())
            ));
        }
    }
    if let Some(c) = cost.filter(|_| s.tier < 6) {
        t.push_str(&format!(" Monter coûte {c} pièces, tu en as {}.", s.gold));
    }
    if let Some(f) = find(p, "lab", "forecast") {
        if let Some(pl) = f["place"].as_f64() {
            t.push_str(&format!(" Au labo, les joueurs dans ta situation finissent en moyenne {:.1}e.", pl));
        }
    }
    Some(t)
}

fn synergy(p: &Payload) -> Option<String> {
    let r = rec(p)?;
    let mut offers: Vec<&Value> = r["offers"].as_array()?.iter().collect();
    offers.sort_by(|a, b| b["delta"].as_f64().unwrap_or(0.0).total_cmp(&a["delta"].as_f64().unwrap_or(0.0)));
    let good: Vec<String> = offers
        .iter()
        .filter(|o| o["delta"].as_f64().unwrap_or(0.0) > 0.0 || o["triple"] == true || o["pair"] == true)
        .take(3)
        .map(|o| {
            let mut why = Vec::new();
            if o["triple"] == true {
                why.push("fait un triple".to_string());
            } else if o["pair"] == true {
                why.push("fait une paire".to_string());
            }
            let id = o["card_id"].as_str().unwrap_or("");
            for kind in ["POWER", "TRIGGER"] {
                if let Some(st) = tavernfx::stat(id, kind, 2).filter(|s| !s.summary().is_empty()) {
                    why.push(st.summary());
                }
            }
            let w = o["win_delta"].as_f64().unwrap_or(0.0);
            if w.abs() >= 0.02 {
                why.push(format!("{}{} de victoire", if w > 0.0 { "+" } else { "" }, pct(w)));
            }
            let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join(", ")) };
            format!("{}{why}", o["name"].as_str().unwrap_or("?"))
        })
        .collect();
    Some(if good.is_empty() {
        "Rien dans ma taverne ne renforce vraiment ton board pour l'instant. Une relance ou garder ton or peut valoir le coup.".into()
    } else {
        format!("Ce qui va le mieux avec ton board : {}.", good.join(" ; "))
    })
}

fn next(p: &Payload) -> Option<String> {
    let s = p.state.as_ref()?;
    let n = s.next_opponent.as_ref()?;
    let Some(d) = find(p, "combat_sim", "preview").filter(|d| !d["sim"].is_null()) else {
        return Some(format!(
            "Tu affrontes {} ({} PV, taverne {}), mais je n'ai jamais vu son board : impossible de chiffrer le combat.",
            n.name, n.hp, n.tier
        ));
    };
    let sim = &d["sim"];
    let mut t = format!(
        "Contre {} : {} de victoire, {} de défaite",
        n.name,
        pct(sim["win"].as_f64().unwrap_or(0.0)),
        pct(sim["loss"].as_f64().unwrap_or(0.0))
    );
    let sc = d["scenarios"].as_array().cloned().unwrap_or_default();
    if sc.len() == 3 {
        let w = |i: usize| pct(sc[i]["win"].as_f64().unwrap_or(0.0));
        t.push_str(&format!(" ; {} s'il a peu avancé, {} s'il a beaucoup progressé", w(0), w(2)));
    }
    if let Some(seen) = d["seen_turn"].as_i64() {
        t.push_str(&format!(". Son board date du tour {seen}, je l'ai projeté jusqu'à maintenant"));
    }
    t.push('.');
    Some(t)
}

fn danger(p: &Payload) -> Option<String> {
    let players = find(p, "tavern", "lobby")?["players"].as_array()?;
    let strength = |pl: &Value| {
        pl["scenarios"]
            .as_array()
            .and_then(|s| s.iter().find(|x| x["label"] == "médian" || x["label"] == "vu"))
            .and_then(|x| x["stats"].as_i64())
            .unwrap_or(0)
    };
    let mut v: Vec<&Value> = players.iter().filter(|pl| strength(pl) > 0).collect();
    if v.is_empty() {
        return Some("Je n'ai encore vu aucun board adverse : reviens me voir après quelques combats.".into());
    }
    v.sort_by_key(|pl| -strength(pl));
    let top = v[0];
    let mut t = format!(
        "{} : environ {} stats aujourd'hui d'après mes projections, taverne {}",
        top["name"].as_str().unwrap_or("?"),
        strength(top),
        top["tier"]
    );
    let streak = top["streak"].as_i64().unwrap_or(0);
    if streak >= 2 {
        t.push_str(&format!(", {streak} combats sans défaite"));
    }
    let races: Vec<&str> =
        top["races"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).map(crate::ai::context::race_fr).collect();
    if !races.is_empty() {
        t.push_str(&format!(", joue {}", races.join(" et ")));
    }
    t.push('.');
    if let Some(second) = v.get(1) {
        t.push_str(&format!(" Derrière : {} (environ {} stats).", second["name"].as_str().unwrap_or("?"), strength(second)));
    }
    if top["next"] == true {
        t.push_str(" Et c'est ton prochain adversaire : prépare-toi !");
    }
    Some(t)
}

fn game(p: &Payload) -> Option<String> {
    let s = p.state.as_ref()?;
    let me = s.me.as_ref()?;
    let place = me.place.max(1);
    let mut t =
        format!("Tour {}, {} PV, taverne {}, {}{} du classement.", s.turn, me.hp, me.tier, place, if place == 1 { "er" } else { "e" });
    let (w, l) = s.history.iter().fold((0, 0), |(w, l), h| match h.result {
        crate::bg::Outcome::Win => (w + 1, l),
        crate::bg::Outcome::Loss => (w, l + 1),
        crate::bg::Outcome::Tie => (w, l),
    });
    if w + l > 0 {
        t.push_str(&format!(" {w} victoire(s), {l} défaite(s) jusqu'ici."));
    }
    if let Some(d) = s.deity.as_ref().filter(|d| d.atk + d.hp > 2) {
        t.push_str(&format!(" Ta Divinité : {}.", d.label()));
    }
    if let Some(f) = find(p, "lab", "forecast") {
        if let (Some(place), Some(top4)) = (f["place"].as_f64(), f["top4"].as_f64()) {
            t.push_str(&format!(
                " Ton board est plus fort que {} des boards typiques de ce tour ; au labo, {} finissent en moyenne {:.1}e, {} dans {} des cas.",
                pct(f["strength"].as_f64().unwrap_or(0.5)),
                if f["duo"] == true { "les équipes dans votre situation" } else { "les joueurs dans ta situation" },
                place,
                if f["duo"] == true { "top 2" } else { "top 4" },
                pct(top4)
            ));
        }
    }
    Some(t)
}

fn last(p: &Payload) -> Option<String> {
    let d = find(p, "combat_sim", "combat")?;
    let sim = &d["sim"];
    let result = d["result"].as_str()?;
    let predicted = if sim["win"].as_f64().unwrap_or(0.0) >= sim["loss"].as_f64().unwrap_or(0.0) { "win" } else { "loss" };
    let r = match result {
        "win" => "gagné",
        "tie" => "fait égalité",
        _ => "perdu",
    };
    let mut t = format!("Tu as {r} au tour {}", d["turn"]);
    if result != "win" {
        t.push_str(&format!(" et pris {} dégâts", d["damage"]));
    }
    t.push_str(&format!(
        ". Je donnais {} de victoire et {} de défaite",
        pct(sim["win"].as_f64().unwrap_or(0.0)),
        pct(sim["loss"].as_f64().unwrap_or(0.0))
    ));
    if result != "tie" && result != predicted {
        t.push_str(" : c'était l'issue la moins probable, le hasard des attaques ou un effet que je simule mal");
    }
    t.push('.');
    if let Some(um) = d["unmodeled"].as_array().filter(|u| !u.is_empty()) {
        let names: Vec<&str> = um.iter().filter_map(|x| x.as_str()).take(3).collect();
        t.push_str(&format!(" Attention, je ne sais pas encore simuler : {}.", names.join(", ")));
    }
    Some(t)
}

fn cards(p: &Payload) -> Option<String> {
    let s = p.state.as_ref()?;
    let mut v = Vec::new();
    for m in s.board.iter().chain(&s.hand) {
        for (kind, label) in [("POWER", "jouée"), ("TRIGGER", "à chaque déclenchement")] {
            if let Some(st) = tavernfx::stat(&m.card_id, kind, 2).filter(|x| !x.summary().is_empty()) {
                v.push(format!("{} ({label}) : {}", m.name, st.summary()));
            }
        }
    }
    v.dedup();
    Some(if v.is_empty() {
        "Je n'ai encore vu aucune de tes cartes actuelles agir en taverne. Joue-les, je mesure tout !".into()
    } else {
        format!("D'après tes parties : {}.", v.join(" ; "))
    })
}

fn hero(p: &Payload) -> Option<String> {
    let s = p.state.as_ref()?;
    let Some(hc) = s.hero_choice.as_ref().filter(|h| h.chosen.is_none()) else {
        return Some(
            "Le choix du héros se fait au tout début de la partie : pose-moi la question à ce moment-là, je te dirai ce que chacun donne avec toi.".into(),
        );
    };
    let stats = find(p, "ai", "heroes").and_then(|d| d["stats"].as_array().cloned()).unwrap_or_default();
    let mut known: Vec<(String, f64, i64)> = hc
        .options
        .iter()
        .filter_map(|o| {
            let st = stats.iter().find(|x| x["card_id"] == o.card_id.as_str())?;
            Some((o.name.clone(), st["avg_place"].as_f64()?, st["games"].as_i64().unwrap_or(0)))
        })
        .collect();
    if known.is_empty() {
        let names: Vec<&str> = hc.options.iter().map(|o| o.name.as_str()).collect();
        return Some(format!(
            "Tu n'as encore joué aucun de ces héros avec moi ({}). Prends celui qui va avec les types du lobby !",
            names.join(", ")
        ));
    }
    known.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (n, pl, g) = &known[0];
    Some(format!("Avec toi, {n} finit en moyenne {pl:.1}e ({g} partie(s)). C'est ton meilleur choix d'après tes résultats, mais avec si peu de parties, fie-toi aussi au lobby."))
}

fn debrief(p: &Payload) -> Option<String> {
    let d = find(p, "tavern", "debrief")?;
    let turns = d["turns"].as_array().filter(|t| !t.is_empty())?;
    let gap = |t: &Value| t["plan_win"].as_f64().unwrap_or(0.0) - t["actual_win"].as_f64().unwrap_or(0.0);
    let mut t = format!("Sur {} tours, {} au niveau de mon conseil.", turns.len(), d["followed"]);
    let mut worst: Vec<&Value> = turns.iter().filter(|x| gap(x) >= 0.05).collect();
    worst.sort_by(|a, b| gap(b).total_cmp(&gap(a)));
    if worst.is_empty() {
        t.push_str(" Rien à redire, tes choix valaient les miens !");
    }
    for x in worst.iter().take(2) {
        t.push_str(&format!(
            " Au tour {}, mon plan ({}) donnait {} de victoire, ton board {}.",
            x["turn"],
            x["plan"].as_str().unwrap_or(""),
            pct(x["plan_win"].as_f64().unwrap_or(0.0)),
            pct(x["actual_win"].as_f64().unwrap_or(0.0))
        ));
    }
    if let Some(b) = turns.iter().filter(|x| gap(x) <= -0.05).max_by(|a, b| gap(b).total_cmp(&gap(a))) {
        t.push_str(&format!(" Et au tour {}, tu as fait mieux que moi ({} contre {}) !", b["turn"], pct(b["actual_win"].as_f64().unwrap_or(0.0)), pct(b["plan_win"].as_f64().unwrap_or(0.0))));
    }
    Some(t)
}
