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
        if let Some(sim) = find(p, "combat_sim", "preview").map(|d| &d["sim"]).filter(|v| !v.is_null()) {
            line.push_str(&format!(". Estimation contre ce board : {}", sim_line(sim)));
        }
        out.push(line + ".");
    }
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
Tu conseilles seulement, tu ne joues jamais à la place du joueur.";
