//! Résumé de la partie en français, donné à Bob (le modèle de langage local) à chaque
//! question : il ne répond qu'à partir de ces faits.

use serde_json::Value;

use crate::bg::{MinionView, Outcome};
use crate::engine::Payload;

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

fn minion(m: &MinionView) -> String {
    let mut kw = Vec::new();
    for (on, name) in [
        (m.golden, "doré"),
        (m.taunt, "provocation"),
        (m.divine_shield, "bouclier divin"),
        (m.reborn, "réincarnation"),
        (m.venomous || m.poisonous, "venimeux"),
        (m.windfury > 1, "furie des vents"),
        (m.resilient, "résistant"),
        (m.special.contains(&"DEATHRATTLE"), "râle d'agonie"),
    ] {
        if on {
            kw.push(name);
        }
    }
    let kw = if kw.is_empty() { String::new() } else { format!(", {}", kw.join(", ")) };
    format!("{} {}/{} (niveau {}{kw})", m.name, m.atk, m.hp, m.tier)
}

fn board(b: &[MinionView]) -> String {
    if b.is_empty() {
        "vide".into()
    } else {
        b.iter().map(minion).collect::<Vec<_>>().join(" ; ")
    }
}

fn find<'a>(p: &'a Payload, plugin: &str, key: &str) -> Option<&'a Value> {
    p.advice.iter().find(|a| a.plugin == plugin && a.key == key).map(|a| &a.data)
}

fn sim_line(sim: &Value) -> String {
    let f = |k: &str| sim[k].as_f64().unwrap_or(0.0);
    format!("victoire {}, égalité {}, défaite {}", pct(f("win")), pct(f("tie")), pct(f("loss")))
}

/// Tout ce que l'app sait de la partie, en quelques lignes.
pub fn game_context(p: &Payload) -> String {
    let mut out: Vec<String> = Vec::new();
    let Some(s) = p.state.as_ref() else {
        out.push("Aucune partie en cours.".into());
        push_ai(&mut out, p);
        return out.join("\n");
    };
    let phase = match s.phase {
        "shop" => "recrutement",
        "combat" => "combat",
        "over" => "partie terminée",
        _ => "inconnue",
    };
    let hp = s.me.as_ref().map_or(0, |h| h.hp);
    out.push(format!(
        "Mode : {}. Phase : {phase}, tour {}. Taverne niveau {}, {} pièces d'or. PV : {hp}.{}",
        if s.duo { "Duo (PV partagés avec le coéquipier)" } else { "solo" },
        s.turn,
        s.tier,
        s.gold,
        s.place.map_or(String::new(), |p| format!(" Place finale : {p}."))
    ));
    if let Some(h) = &s.me {
        let power = s.hero_power.as_ref().map_or(String::new(), |p| format!(", pouvoir : {}", p.name));
        out.push(format!("Ton héros : {}{power}.", h.name));
    }
    if let Some(d) = &s.deity {
        out.push(format!("Ta Divinité : {} (elle se réveille en combat après 4 Aberrations alliées mortes).", d.label()));
    }
    if let Some(hc) = &s.hero_choice {
        let stats = find(p, "ai", "heroes").and_then(|d| d["stats"].as_array().cloned()).unwrap_or_default();
        let opts: Vec<String> = hc
            .options
            .iter()
            .map(|o| {
                let st = stats.iter().find(|x| x["card_id"] == o.card_id.as_str());
                match st.and_then(|x| x["avg_place"].as_f64()) {
                    Some(a) => format!("{} (ta place moyenne {a:.1} sur {} parties)", o.name, st.and_then(|x| x["games"].as_u64()).unwrap_or(0)),
                    None => format!("{} (jamais joué)", o.name),
                }
            })
            .collect();
        out.push(format!("Héros proposés : {}.", opts.join(", ")));
    }
    out.push(format!("Ton board : {}.", board(&s.board)));
    if !s.hand.is_empty() {
        out.push(format!("Ta main : {}.", board(&s.hand)));
    }
    if let Some(t) = s.tavern.as_ref().filter(|_| s.phase == "shop") {
        let up = if t.upgrade_cost > 0 { format!("niveau suivant {} or", t.upgrade_cost) } else { "niveau maximum".into() };
        out.push(format!(
            "Taverne de Bob : {}. {up}, relance {} or{}.",
            board(&t.offers),
            t.reroll_cost,
            if t.frozen { ", taverne gelée" } else { "" }
        ));
        if !t.spells.is_empty() {
            out.push(format!("Sorts de taverne proposés : {}.", t.spells.join(", ")));
        }
    }
    // Effets de taverne mesurés dans les vraies parties, pour les cartes en jeu
    {
        use crate::bg::tavernfx::stat;
        let offers = s.tavern.as_ref().map_or(&[][..], |t| &t.offers[..]);
        let mut seen = Vec::new();
        let mut fx = Vec::new();
        for m in s.board.iter().chain(&s.hand).chain(offers) {
            if seen.contains(&m.card_id) {
                continue;
            }
            seen.push(m.card_id.clone());
            for (kind, label) in [("POWER", "quand elle est jouée"), ("TRIGGER", "à chaque déclenchement")] {
                if let Some(s) = stat(&m.card_id, kind, 2).filter(|s| !s.summary().is_empty()) {
                    fx.push(format!("{} {label} : {} (vu {} fois)", m.name, s.summary(), s.n));
                }
            }
        }
        if !fx.is_empty() {
            out.push(format!("Effets de taverne mesurés dans tes parties : {}.", fx.join(" ; ")));
        }
    }
    if let Some(rec) = find(p, "tavern", "plan").map(|d| &d["rec"]).filter(|r| r["turn"] == s.turn) {
        let steps: Vec<String> = rec["best"]["steps"]
            .as_array()
            .map(|v| v.iter().map(|st| format!("{} {}", st["kind"].as_str().unwrap_or(""), st["name"].as_str().unwrap_or(""))).collect())
            .unwrap_or_default();
        let steps = if steps.is_empty() { "garder le board".into() } else { steps.join(", ") };
        out.push(format!(
            "Plan conseillé par le simulateur : {steps} (sell = vendre, upgrade = monter, buy = acheter, play = jouer). Victoire estimée {} contre {} sans rien faire.",
            pct(rec["best"]["win"].as_f64().unwrap_or(0.0)),
            pct(rec["baseline"]["win"].as_f64().unwrap_or(0.0))
        ));
    }
    if let Some(o) = find(p, "tavern", "odds") {
        let mut odds = Vec::new();
        for r in o["pairs"].as_array().into_iter().flatten() {
            odds.push(format!("triple {} : {} par taverne", r["name"].as_str().unwrap_or(""), pct(r["p_refresh"].as_f64().unwrap_or(0.0))));
        }
        for r in o["races"].as_array().into_iter().flatten() {
            odds.push(format!("{} : {} d'en voir un par taverne", r["race"].as_str().unwrap_or(""), pct(r["p_refresh"].as_f64().unwrap_or(0.0))));
        }
        if !odds.is_empty() {
            out.push(format!("Probabilités : {}.", odds.join(" ; ")));
        }
    }
    if let Some(n) = &s.next_opponent {
        let mut line = format!("Prochain adversaire : {} ({} PV, taverne {})", n.name, n.hp, n.tier);
        if let Some(kb) = &s.next_opponent_board {
            line.push_str(&format!(", board vu il y a {} tour(s) : {}", s.turn - kb.turn, board(&kb.board)));
        }
        if let Some(d) = find(p, "combat_sim", "preview").filter(|d| !d["sim"].is_null()) {
            line.push_str(&format!(". Estimation si vous combattiez maintenant (son board projeté à aujourd'hui) : {}", sim_line(&d["sim"])));
            let sc: Vec<String> = d["scenarios"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| format!("{} ({} stats) {} de victoire", s["label"].as_str().unwrap_or(""), s["stats"], pct(s["win"].as_f64().unwrap_or(0.0))))
                .collect();
            if !sc.is_empty() {
                line.push_str(&format!(" ; selon sa progression : {}", sc.join(", ")));
            }
        }
        out.push(line + ".");
    }
    push_lobby(&mut out, p);
    push_teammate(&mut out, p, s.me.as_ref().map(|h| h.player_id));
    if let Some(d) = find(p, "combat_sim", "combat") {
        let opp = p.advice.iter().find(|a| a.key == "combat").map_or(String::new(), |a| a.title.clone());
        let mut line = format!("Dernier combat (tour {}) : {opp}, prédit {}", d["turn"], sim_line(&d["sim"]));
        if let Some(r) = d["result"].as_str() {
            let r = match r {
                "win" => "victoire",
                "tie" => "égalité",
                _ => "défaite",
            };
            line.push_str(&format!(", résultat réel : {r} ({} dégâts)", d["damage"]));
        }
        out.push(line + ".");
    }
    let hist: Vec<String> = s
        .history
        .iter()
        .map(|h| {
            let r = match h.result {
                Outcome::Win => "V",
                Outcome::Tie => "É",
                Outcome::Loss => "D",
            };
            format!("T{} {r}{}", h.turn, if h.damage > 0 { h.damage.to_string() } else { String::new() })
        })
        .collect();
    if !hist.is_empty() {
        out.push(format!("Combats de la partie : {}.", hist.join(" ")));
    }
    let lb: Vec<String> = s.leaderboard.iter().map(|h| format!("{}. {} {} PV taverne {}{}", h.place, h.name, h.hp, h.tier, if h.dead { " (éliminé)" } else { "" })).collect();
    out.push(format!("Classement : {}.", lb.join(" ; ")));
    push_ai(&mut out, p);
    out.join("\n")
}

pub(crate) fn race_fr(r: &str) -> &str {
    match r {
        "BEAST" => "Bêtes",
        "DEMON" => "Démons",
        "DRAGON" => "Dragons",
        "ELEMENTAL" => "Élémentaires",
        "MECHANICAL" => "Méca",
        "MURLOC" => "Murlocs",
        "NAGA" => "Nagas",
        "PIRATE" => "Pirates",
        "QUILBOAR" => "Huran",
        "UNDEAD" => "Morts-vivants",
        "ABERRATION" => "Aberrations",
        _ => r,
    }
}

/// Fiches du lobby : niveau, triples, série, types joués et projection de leur board.
fn push_lobby(out: &mut Vec<String>, p: &Payload) {
    let Some(players) = find(p, "tavern", "lobby").and_then(|d| d["players"].as_array()) else { return };
    let mut lines = Vec::new();
    for pl in players {
        let mut l = format!("{} : taverne {}, {} PV", pl["name"].as_str().unwrap_or("?"), pl["tier"], pl["hp"]);
        let tr = pl["triples"].as_i64().unwrap_or(0);
        if tr > 0 {
            l.push_str(&format!(", {tr} triple(s)"));
        }
        match pl["streak"].as_i64().unwrap_or(0) {
            s if s >= 2 => l.push_str(&format!(", {s} combats sans défaite")),
            s if s <= -2 => l.push_str(&format!(", {} défaites d'affilée", -s)),
            _ => {}
        }
        let races: Vec<&str> = pl["races"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).map(race_fr).collect();
        if !races.is_empty() {
            l.push_str(&format!(", joue {}", races.join(" et ")));
        }
        if let Some(t) = pl["seen_turn"].as_i64() {
            l.push_str(&format!(", vu au tour {t} ({} serviteurs, {} stats)", pl["seen_size"], pl["seen_stats"]));
            let sc: Vec<String> = pl["scenarios"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["label"] != "vu")
                .map(|s| format!("{} {} stats", s["label"].as_str().unwrap_or(""), s["stats"]))
                .collect();
            if !sc.is_empty() {
                l.push_str(&format!(", board estimé aujourd'hui : {}", sc.join(" / ")));
            }
        } else {
            l.push_str(", board jamais vu");
        }
        if pl["next"] == true {
            l.push_str(" (prochain adversaire)");
        }
        lines.push(l);
    }
    if !lines.is_empty() {
        out.push(format!("Lobby (estimations, pas des certitudes) :\n- {}", lines.join("\n- ")));
    }
}

/// Duo : le board du coéquipier vu au dernier combat.
fn push_teammate(out: &mut Vec<String>, p: &Payload, me: Option<i64>) {
    let Some(duo) = find(p, "combat_sim", "combat").map(|d| &d["duo"]).filter(|d| !d.is_null()) else { return };
    for f in duo["mine"].as_array().into_iter().flatten().filter(|f| f["player_id"].as_i64() != me) {
        let b: Vec<String> = f["board"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| format!("{}{} {}/{}", m["name"].as_str().unwrap_or("?"), if m["golden"] == true { " doré" } else { "" }, m["atk"], m["hp"]))
            .collect();
        let name = f["hero"]["name"].as_str().unwrap_or("ton coéquipier");
        let b = if b.is_empty() { "vide".to_string() } else { b.join(", ") };
        out.push(format!("Coéquipier {name}, board au dernier combat : {b}."));
    }
}

fn push_ai(out: &mut Vec<String>, p: &Payload) {
    let Some(ai) = &p.ai else { return };
    let mut line = format!("Mémoire de l'IA : {} combats et {} parties appris", ai["combats"], ai["games"]);
    if let Some(a) = ai["accuracy"].as_f64() {
        line.push_str(&format!(", le simulateur a vu juste dans {} des combats", pct(a)));
    }
    out.push(line + ".");
    let issues: Vec<String> = ai["issues"].as_array().into_iter().flatten().take(3).map(|i| i["title"].as_str().unwrap_or("").to_string()).collect();
    if !issues.is_empty() {
        out.push(format!("Problèmes connus de l'analyseur : {}.", issues.join(" ; ")));
    }
    let unmodeled: Vec<String> = ai["unmodeled"].as_array().into_iter().flatten().map(|u| u["name"].as_str().unwrap_or("").to_string()).collect();
    if !unmodeled.is_empty() {
        out.push(format!("Cartes dont l'effet de combat n'est pas simulé : {}.", unmodeled.join(", ")));
    }
}

/// Personnalité et règles de Bob.
pub const BOB_PERSONA: &str = "Tu es Bob, le tavernier de l'analyseur « Bob's Blessing », assistant d'un joueur de Hearthstone Battlegrounds. \
Tu parles français, tu tutoies le joueur, tu es jovial, chaleureux et un brin gouailleur, comme un patron de taverne qui a tout vu. \
Règles : réponds court (2 à 4 phrases sauf si on te demande des détails) ; termine par un conseil concret quand c'est utile ; \
appuie-toi uniquement sur les faits de la partie fournis ci-dessous et sur les règles générales de Battlegrounds ; \
n'invente jamais de carte, de chiffre ou d'adversaire ; si une information manque, dis-le simplement. \
Les pourcentages viennent du simulateur de l'app : cite-les quand ils aident. \
Les boards adverses « estimés aujourd'hui » sont des projections (peu avancé / normal / très avancé) faites à partir du dernier board vu, du niveau, des triples et des séries : présente-les comme des estimations, et sers-t'en pour dire quel adversaire est menaçant et comment adapter le board. \
Tu conseilles seulement, tu ne joues jamais à la place du joueur.";
