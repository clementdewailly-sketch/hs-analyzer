//! Ce qu'une carte fait pendant le recrutement, lu dans son texte (définitions du jeu, en
//! français) avec ses valeurs ({0}..{3}). Sert pour toutes les cartes qu'on n'a pas encore vues
//! agir dans un vrai journal ; dès qu'une mesure existe (`tavernfx`), elle prend le dessus.
//!
//! On reconnaît le déclencheur (cri de guerre, fin ou début de tour, « chaque fois que »,
//! Activation / Vengeance (n)…), les stats données (+X/+Y, +X ATQ), les cibles (vos serviteurs,
//! vos <type>, un serviteur aléatoire, les adjacents, lui-même, la taverne), les invocations,
//! l'or et les cartes obtenues. Les effets de combat (râle d'agonie, début du combat…) restent
//! au simulateur, sauf s'ils donnent des stats « pendant cette partie ».

use std::collections::HashMap;
use std::sync::RwLock;

use crate::sim::engine::race_bit;

/// Les textes lus pèsent environ 3,5 fois moins que ce qu'on mesure en vrai partie (les valeurs
/// grandissent pendant la partie, les effets se combinent) : correction calée au labo.
pub const TEXT_FACTOR: f64 = 3.5;

static TEXTS: RwLock<Option<HashMap<String, TextFx>>> = RwLock::new(None);

/// Lit toutes les cartes Battlegrounds de la base (appelé quand les cartes sont chargées).
pub fn load(db: &crate::carddb::CardDb, fx: &crate::sim::Effects) {
    let map: HashMap<String, TextFx> = db
        .cards
        .values()
        .filter(|c| c.id.starts_with("BG") || c.id.starts_with("TB_Bacon") || c.id.starts_with("EBG"))
        .filter_map(|c| parse(&c.text, fx.sdn_of(&c.id)).map(|t| (c.id.clone(), t)))
        .collect();
    if let Ok(mut w) = TEXTS.write() {
        *w = Some(map);
    }
}

/// L'effet lu dans le texte d'une carte, s'il y en a un.
pub fn get(card_id: &str) -> Option<TextFx> {
    TEXTS.read().ok()?.as_ref()?.get(card_id).cloned()
}

/// Qui reçoit les stats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Tous mes serviteurs (ou les autres)
    All,
    /// Mes serviteurs de ce type (bits)
    Race(u16),
    /// Un serviteur (aléatoire ou choisi)
    One,
    /// Les voisins
    Adjacent,
    /// La carte elle-même
    Myself,
    /// Les serviteurs de la taverne
    Shop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextFx {
    /// "POWER" (quand elle est jouée) ou "TRIGGER" (à chaque déclenchement)
    pub kind: &'static str,
    /// Déclenchements par tour pour un effet récurrent
    pub rate: f64,
    pub atk: i32,
    pub hp: i32,
    pub target: Target,
    pub summons: f64,
    pub summon_stats: i32,
    pub gold: i32,
    pub to_hand: f64,
}

impl TextFx {
    /// Nombre de cibles sur un board donné (taille, et combien de serviteurs de chaque type).
    pub fn targets(&self, board: usize, race_count: impl Fn(u16) -> usize) -> usize {
        match self.target {
            Target::All => board,
            Target::Race(r) => race_count(r),
            Target::One | Target::Myself => usize::from(board > 0),
            Target::Adjacent => board.saturating_sub(1).min(2),
            Target::Shop => 0,
        }
    }
}

const RACE_WORDS: [(&str, &str); 11] = [
    ("bête", "BEAST"),
    ("démon", "DEMON"),
    ("dragon", "DRAGON"),
    ("élémentaire", "ELEMENTAL"),
    ("méca", "MECHANICAL"),
    ("murloc", "MURLOC"),
    ("naga", "NAGA"),
    ("pirate", "PIRATE"),
    ("huran", "QUILBOAR"),
    ("mort-vivant", "UNDEAD"),
    ("aberration", "ABERRATION"),
];

/// Texte nettoyé : minuscules, sans balises ni espaces insécables, valeurs remplacées.
fn clean(text: &str, sdn: [i32; 4]) -> String {
    let mut t = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if in_tag => {}
            '_' | '\u{a0}' | '\u{202f}' => t.push(' '),
            '$' | '#' => {}
            _ => t.extend(c.to_lowercase()),
        }
    }
    for (i, v) in sdn.iter().enumerate() {
        t = t.replace(&format!("{{{i}}}"), &v.to_string());
    }
    t.replace("morts-vivants", "mort-vivant").replace('’', "'")
}

fn num_after(s: &str) -> Option<(i32, usize)> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok().map(|n| (n, digits.len()))
}

/// Premier « +X/+Y » ou « +X ATQ » / « +X PV » du texte.
fn stats(t: &str) -> Option<(i32, i32, usize)> {
    let mut i = 0;
    while let Some(p) = t[i..].find('+') {
        let at = i + p;
        if let Some((a, n)) = num_after(&t[at + 1..]) {
            let rest = &t[at + 1 + n..];
            if let Some(r) = rest.strip_prefix("/+") {
                if let Some((h, _)) = num_after(r) {
                    return Some((a, h, at));
                }
            }
            let rest = rest.trim_start();
            if rest.starts_with("atq") {
                return Some((a, 0, at));
            }
            if rest.starts_with("pv") {
                return Some((0, a, at));
            }
        }
        i = at + 1;
    }
    None
}

fn number_word(w: &str) -> Option<f64> {
    Some(match w {
        "un" | "une" => 1.0,
        "deux" => 2.0,
        "trois" => 3.0,
        "quatre" => 4.0,
        _ => w.parse().ok()?,
    })
}

/// Lit l'effet de recrutement d'une carte. `None` si le texte n'en décrit pas.
pub fn parse(text: &str, sdn: [i32; 4]) -> Option<TextFx> {
    let t = clean(text, sdn);
    if t.trim().is_empty() {
        return None;
    }
    let combat = ["râle d'agonie", "début du combat", "riposte", "attaque", "est attaqué", "meurt", "perdu bouclier"];
    let lasting = t.contains("pendant cette partie") || t.contains("où qu'");
    // Déclencheur
    let (kind, rate) = if t.contains("cri de guerre") {
        ("POWER", 1.0)
    } else if t.contains("à la fin de votre tour") || t.contains("au début de votre tour") {
        ("TRIGGER", 1.0)
    } else if let Some(p) = t.find("activation (").or_else(|| t.find("vengeance (")) {
        let n = t[p..].split('(').nth(1).and_then(num_after).map_or(1, |x| x.0).max(1);
        ("TRIGGER", 1.0 / n as f64)
    } else if t.contains("chaque fois que") || t.contains("après que") || t.contains("une fois qu") || t.contains("quand vous") {
        ("TRIGGER", 1.0)
    } else {
        return None;
    };
    if combat.iter().any(|c| t.contains(c)) && !lasting && kind == "TRIGGER" && !t.contains("vous vendez") {
        return None;
    }
    let mut fx = TextFx { kind, rate, atk: 0, hp: 0, target: Target::One, summons: 0.0, summon_stats: 0, gold: 0, to_hand: 0.0 };
    if let Some((a, h, at)) = stats(&t) {
        fx.atk = a;
        fx.hp = h;
        let before = &t[..at];
        let (mut lo, mut hi) = (at.saturating_sub(60), (at + 60).min(t.len()));
        while !t.is_char_boundary(lo) {
            lo -= 1;
        }
        while !t.is_char_boundary(hi) {
            hi += 1;
        }
        let around = &t[lo..hi];
        let race = RACE_WORDS.iter().filter(|(w, _)| around.contains(&format!("vos {w}")) || around.contains(&format!("vos autres {w}"))).fold(0u16, |acc, (_, r)| acc | race_bit(r));
        fx.target = if around.contains("taverne") && !around.contains("sort") {
            Target::Shop
        } else if race != 0 {
            Target::Race(race)
        } else if around.contains("vos serviteurs") || around.contains("vos autres serviteurs") || around.contains("à tous vos") {
            Target::All
        } else if around.contains("adjacent") {
            Target::Adjacent
        } else if before.trim_end().ends_with("gagne") || before.contains("ce serviteur gagne") || around.contains("gagne +") {
            Target::Myself
        } else {
            Target::One
        };
    }
    if let Some(p) = t.find("invoque") {
        let words: Vec<&str> = t[p..].split_whitespace().take(4).collect();
        fx.summons = words.get(1).and_then(|w| number_word(w)).unwrap_or(1.0);
        if let Some(q) = t[p..].find('/') {
            let left: String = t[p..p + q].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
            let right = num_after(&t[p + q + 1..]).map_or(0, |x| x.0);
            fx.summon_stats = left.parse::<i32>().unwrap_or(1) + right;
        } else {
            fx.summon_stats = 2;
        }
    }
    if let Some(p) = t.find("vous gagnez ") {
        if t[p..].contains("or") {
            fx.gold = num_after(&t[p + 12..]).map_or(1, |x| x.0);
        }
    }
    if t.contains("vous obtenez") || t.contains("découvrez") || t.contains("à votre main") {
        fx.to_hand = 1.0;
        if let Some(p) = t.find("vous obtenez ") {
            fx.to_hand = t[p + 13..].split_whitespace().next().and_then(number_word).unwrap_or(1.0);
        }
    }
    let empty = fx.atk == 0 && fx.hp == 0 && fx.summons == 0.0 && fx.gold == 0 && fx.to_hand == 0.0;
    (!empty).then_some(fx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_common_tavern_texts() {
        let f = parse("Gagne +{0}/+{1} à la fin de votre tour.", [2, 3, 0, 0]).unwrap();
        assert_eq!((f.kind, f.atk, f.hp, f.target), ("TRIGGER", 2, 3, Target::Myself));
        let f = parse("<b>Cri de guerre :</b> donne +{0}/+{1} à vos Murlocs.", [2, 2, 0, 0]).unwrap();
        assert_eq!((f.kind, f.target), ("POWER", Target::Race(race_bit("MURLOC"))));
        let f = parse("À la fin de votre tour, donne +{0}/+{1} à vos autres serviteurs.", [1, 1, 0, 0]).unwrap();
        assert_eq!(f.target, Target::All);
        let f = parse("Activation ({0}) : détruit un autre Mort-vivant allié. Vous gagnez {1} |4(pièce,pièces) d’or.", [3, 2, 0, 0]).unwrap();
        assert_eq!((f.gold, (f.rate * 3.0).round()), (2, 1.0));
        let f = parse("Cri de guerre : vous obtenez {0} bananes de taverne.", [2, 0, 0, 0]).unwrap();
        assert_eq!(f.to_hand, 2.0);
        assert!(parse("Râle d’agonie : invoque un singe {0}/{1}.", [2, 2, 0, 0]).is_none());
        assert!(parse("Provocation", [0; 4]).is_none());
        // Accents près des bornes de la fenêtre autour des stats : pas de coupure au milieu d'un caractère
        let long = format!("{}À la fin de votre tour, donne +1/+1 à vos serviteurs{}", "é".repeat(40), "à".repeat(40));
        assert!(parse(&long, [0; 4]).is_some());
    }
}
