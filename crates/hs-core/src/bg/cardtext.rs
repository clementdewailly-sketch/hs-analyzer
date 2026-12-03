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

/// Ce qu'une carte rapporte vraiment, par rapport à ce que dit son texte (les valeurs grandissent
/// pendant la partie, les effets se combinent) : ×2,0 en médiane sur les 25 cartes mesurées dans
/// les parties de Bébou et lues (spécialiste de la taverne, décembre 2026 ; ×3,5 avant, calé au labo).
pub const TEXT_FACTOR: f64 = 2.0;

static TEXTS: RwLock<Option<HashMap<String, TextFx>>> = RwLock::new(None);
static LINKS: RwLock<Option<HashMap<String, (u16, u16)>>> = RwLock::new(None);
static UNREAD: RwLock<Option<std::collections::HashSet<String>>> = RwLock::new(None);

/// Le texte d'un serviteur annonce un effet de recrutement que le lecteur n'a pas compris.
pub fn unread(card_id: &str) -> bool {
    UNREAD.read().ok().is_some_and(|u| u.as_ref().is_some_and(|u| u.contains(card_id)))
}

fn hints_recruit(text: &str) -> bool {
    let t = clean(text, [0; 4]);
    ["chaque fois que vous", "après que vous", "quand vous", "lorsque vous", "fin de votre tour", "début de votre tour", "cri de guerre", "magnétique", "gemme de sang", "dans votre main"]
        .iter()
        .any(|w| t.contains(w))
}

/// Familles de synergie hors types (bits 12 à 15, au-dessus de ceux des types).
pub const KW_DEATHRATTLE: u16 = 1 << 12;
pub const KW_BATTLECRY: u16 = 1 << 13;
pub const KW_SHIELD: u16 = 1 << 14;
pub const KW_END_TURN: u16 = 1 << 15;
pub const KW_ALL: u16 = KW_DEATHRATTLE | KW_BATTLECRY | KW_SHIELD | KW_END_TURN;

/// Ce qu'une carte récompense (types cités, mécaniques citées) et les mécaniques qu'elle a.
/// « Vos râles d'agonie se déclenchent… » récompense les Râles d'agonie ; « Râle d'agonie : … »
/// en tête de texte en est un : les titres en gras (et les mots-clés de la carte) sont écartés.
pub fn keyword_links(text: &str, mechanics: &[String]) -> (u16, u16) {
    let has = mechanics.iter().fold(0, |acc, m| {
        acc | match m.as_str() {
            "DEATHRATTLE" => KW_DEATHRATTLE,
            "BATTLECRY" => KW_BATTLECRY,
            "DIVINE_SHIELD" => KW_SHIELD,
            "END_OF_TURN_TRIGGER" => KW_END_TURN,
            _ => 0,
        }
    });
    // Titres « <b>Râle d'agonie :</b> » ou « <b>Cri de guerre</b> et <b>râle d'agonie :</b> »,
    // puis les mots-clés en gras du début (ceux de la carte).
    let t = text.to_lowercase().replace('’', "'").replace("[x]", "");
    let mut rest = String::new();
    let mut lead = true;
    let blank = |x: &str| x.chars().all(|c| c == ',' || c == '.' || c.is_whitespace());
    for part in t.split("<b>") {
        let (bold, after) = part.split_once("</b>").unwrap_or(("", part));
        let after_t = after.trim_start();
        if !(lead || bold.trim_end().ends_with(':') || after_t.starts_with(':') || after_t.starts_with("et ")) {
            rest.push_str(bold);
        }
        rest.push(' ');
        rest.push_str(after);
        lead &= blank(after);
    }
    let refs = [
        ("râle d'agonie", KW_DEATHRATTLE),
        ("râles d'agonie", KW_DEATHRATTLE),
        ("cri de guerre", KW_BATTLECRY),
        ("cris de guerre", KW_BATTLECRY),
        ("bouclier divin", KW_SHIELD),
        ("effets de fin de tour", KW_END_TURN),
    ]
    .iter()
    .filter(|(w, _)| rest.contains(w))
    .fold(0, |acc, (_, b)| acc | b);
    (refs, has)
}

/// (ce que la carte récompense, ce qu'elle a) : types dans les bits bas, mécaniques au-dessus.
pub fn links(card_id: &str) -> (u16, u16) {
    LINKS.read().ok().and_then(|l| l.as_ref()?.get(card_id).copied()).unwrap_or((0, 0))
}

/// Lit toutes les cartes Battlegrounds de la base (appelé quand les cartes sont chargées).
pub fn load(db: &crate::carddb::CardDb, fx: &crate::sim::Effects) {
    let map: HashMap<String, TextFx> = db
        .cards
        .values()
        .filter(|c| c.id.starts_with("BG") || c.id.starts_with("TB_Bacon") || c.id.starts_with("EBG"))
        .filter_map(|c| {
            let sdn = fx.sdn_of(&c.id);
            if c.kind == "BATTLEGROUND_SPELL" { parse_spell(&c.text, sdn) } else { parse(&c.text, sdn) }.map(|t| (c.id.clone(), t))
        })
        .collect();
    if let Ok(mut w) = TEXTS.write() {
        *w = Some(map);
    }
    let unread = db
        .cards
        .values()
        .filter(|c| c.kind == "MINION" && c.tech_level > 0 && c.id.starts_with("BG") && !c.id.ends_with("_G"))
        .filter(|c| !TEXTS.read().ok().is_some_and(|t| t.as_ref().is_some_and(|t| t.contains_key(&c.id))) && hints_recruit(&c.text))
        .map(|c| c.id.clone())
        .collect();
    if let Ok(mut w) = UNREAD.write() {
        *w = Some(unread);
    }
    let links: HashMap<String, (u16, u16)> = db
        .cards
        .values()
        .filter(|c| c.kind == "MINION" && (c.id.starts_with("BG") || c.id.starts_with("TB_Bacon") || c.id.starts_with("EBG")))
        .map(|c| {
            let (refs, has) = keyword_links(&c.text, &c.mechanics);
            (c.id.clone(), (refs | db.refs(&c.id), has))
        })
        .collect();
    if let Ok(mut w) = LINKS.write() {
        *w = Some(links);
    }
}

/// Effet immédiat d'un sort de la taverne (sauf ceux qui ne durent qu'un combat ou un tour).
pub fn parse_spell(text: &str, sdn: [i32; 4]) -> Option<TextFx> {
    let t = clean(text, sdn);
    if t.contains("début du combat") || t.contains("jusqu'au prochain") || t.contains("dure ") {
        return None;
    }
    parse(&format!("Cri de guerre : {text}"), sdn)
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

/// Moment d'un effet de combat lu dans le texte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Deathrattle,
    StartOfCombat,
}

/// Effet de combat lu dans le texte (pour les cartes que le simulateur ne connaît pas).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatText {
    pub when: When,
    /// Invocation : nombre, stats (0/0 = serviteur aléatoire du niveau `tier` ou du type `summon_race`)
    pub summon: Option<(i32, i32, i32)>,
    pub summon_tier: i32,
    /// Invocation de serviteurs aléatoires d'un type (bits)
    pub summon_race: u16,
    /// Stats données à mes serviteurs
    pub buff: Option<(i32, i32, Target)>,
    /// Dégâts : montant, à tous les serviteurs adverses (sinon un aléatoire)
    pub damage: Option<(i32, bool)>,
}

/// Lit un râle d'agonie ou un effet de début de combat dans le texte d'une carte.
/// Vrai si le texte peut agir pendant un combat. Faux pour les cartes qui n'agissent qu'en
/// taverne (achats, ventes, sorts, actualisations, cartes obtenues…) : le simulateur les traite
/// alors comme des serviteurs sans effet au lieu de « non simulés ».
pub fn combat_relevant(text: &str) -> bool {
    let t = clean(text, [0; 4]).replace("mort-vivant", "").replace("morts-vivants", "");
    // Un râle d'agonie ou une vengeance qui ne donne qu'une carte, de l'or ou une actualisation
    // n'agit pas sur le combat en cours.
    let gives_only = |key: &str| {
        t.split(key).skip(1).all(|after| {
            let clause = after.split(['.', '!']).next().unwrap_or("");
            ["vous obtenez", "vous gagnez", "actualisation", "pièce", "votre main"].iter().any(|w| clause.contains(w)) && !clause.contains("invoque")
        })
    };
    let words = [
        "début du combat", "attaqu", " tue", "meurt", "meurent", "mort", "invoqu", "dégât", "perd", "combat", "détruit", "ralliement",
        "réincarné", "gagne de l'atq", "a gagné", "râles d'agonie",
    ];
    let dr = t.contains("râle d'agonie") && !gives_only("râle d'agonie");
    let av = t.contains("vengeance") && !gives_only("vengeance");
    dr || av || words.iter().any(|w| t.contains(w))
}

pub fn parse_combat(text: &str, sdn: [i32; 4]) -> Option<CombatText> {
    let t = clean(text, sdn);
    let (when, start) = if let Some(p) = t.find("râle d'agonie") {
        (When::Deathrattle, p)
    } else if let Some(p) = t.find("début du combat") {
        (When::StartOfCombat, p)
    } else {
        return None;
    };
    // Seulement la phrase de l'effet (jusqu'au point suivant)
    let rest = &t[start..];
    let e = &rest[..rest.find('.').unwrap_or(rest.len())];
    let mut out = CombatText { when, summon: None, summon_tier: 0, summon_race: 0, buff: None, damage: None };
    if let Some(p) = e.find("invoque") {
        let n = e[p..].split_whitespace().nth(1).and_then(number_word).unwrap_or(1.0) as i32;
        if let Some(q) = e[p..].find('/') {
            let left: String = e[p..p + q].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
            let right = num_after(&e[p + q + 1..]).map_or(0, |x| x.0);
            if let Ok(a) = left.parse::<i32>() {
                out.summon = Some((n, a, right.max(1)));
            }
        } else if let Some(q) = e[p..].find("de niveau ") {
            if let Some((tier, _)) = num_after(&e[p + q + 10..]) {
                out.summon = Some((n, 0, 0));
                out.summon_tier = tier;
            }
        } else {
            // « vous invoquez et obtenez 2 Pirates aléatoires », « une création morte-vivante aléatoire »
            let tail = e[p..].replace("morte-vivante", "mort-vivant");
            let race = RACE_WORDS.iter().filter(|(w, _)| tail.contains(w)).fold(0u16, |acc, (_, r)| acc | race_bit(r));
            if race != 0 && tail.contains("aléatoire") {
                let n = tail.split_whitespace().find_map(number_word).unwrap_or(1.0) as i32;
                out.summon = Some((n, 0, 0));
                out.summon_race = race;
            }
        }
    }
    if let Some((a, h, _)) = stats(e) {
        let race = RACE_WORDS.iter().filter(|(w, _)| e.contains(&format!("vos {w}"))).fold(0u16, |acc, (_, r)| acc | race_bit(r));
        let target = if race != 0 {
            Target::Race(race)
        } else if e.contains("vos serviteurs") || e.contains("vos autres serviteurs") {
            Target::All
        } else if e.contains("adjacent") {
            Target::Adjacent
        } else {
            Target::One
        };
        out.buff = Some((a, h, target));
    }
    if let Some(p) = e.find("inflige ") {
        if let Some((n, _)) = num_after(&e[p + 8..]) {
            out.damage = Some((n, e.contains("à tous les serviteurs")));
        }
    }
    (out.summon.is_some() || out.buff.is_some() || out.damage.is_some()).then_some(out)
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
        let c = parse_combat("<b>Râle d’agonie :</b> invoque deux singes {0}/{1}.", [2, 3, 0, 0]).unwrap();
        assert_eq!((c.when, c.summon), (When::Deathrattle, Some((2, 2, 3))));
        let c = parse_combat("<b>Début du combat :</b> inflige {0} points de dégâts à un serviteur adverse aléatoire.", [4, 0, 0, 0]).unwrap();
        assert_eq!((c.when, c.damage), (When::StartOfCombat, Some((4, false))));
        let c = parse_combat("Râle d’agonie : donne +{0}/+{1} à vos Démons.", [1, 2, 0, 0]).unwrap();
        assert_eq!(c.buff, Some((1, 2, Target::Race(race_bit("DEMON")))));
        let c = parse_combat("Râle d’agonie_: vous invoquez et obtenez {0}_Pirates aléatoires.", [2, 0, 0, 0]).unwrap();
        assert_eq!((c.summon, c.summon_race), (Some((2, 0, 0)), race_bit("PIRATE")));
    }
}

#[cfg(test)]
mod keyword_links_test {
    use super::*;

    fn kw(t: &str, m: &[&str]) -> (u16, u16) {
        keyword_links(t, &m.iter().map(|x| x.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn payoffs_and_own_keywords() {
        assert_eq!(kw("Vos <b>Râles d’agonie</b> se déclenchent une fois supplémentaire.", &["AURA"]).0, KW_DEATHRATTLE);
        assert_eq!(kw("<b>Râle d’agonie :</b> Invoque une tortue 2/3 avec <b>Provocation</b>.", &["DEATHRATTLE"]), (0, KW_DEATHRATTLE));
        assert_eq!(kw("<b>Provocation</b> <b>Cri de guerre</b> et <b>Râle d’agonie :</b> Vous obtenez un ragoût.", &["BATTLECRY", "DEATHRATTLE"]).0, 0);
        assert_eq!(kw("<b>Bouclier divin</b> Chaque fois qu’une <b>gemme de sang</b> a été jouée sur lui…", &["DIVINE_SHIELD"]).0, 0);
        assert_eq!(kw("<b>Ralliement :</b> Déclenche votre <b>Râle d’agonie</b> le plus à gauche.", &[]).0, KW_DEATHRATTLE);
        assert_eq!(kw("Une fois qu’un serviteur allié a perdu <b>Bouclier divin</b>, donne +1/+1 à vos serviteurs.", &[]).0, KW_SHIELD);
        assert_eq!(kw("Vos effets de fin de tour se déclenchent deux fois.", &[]).0, KW_END_TURN);
        assert_eq!(kw("Vos <b>Cris de guerre</b> se déclenchent deux fois.", &[]).0, KW_BATTLECRY);
    }
}

#[cfg(test)]
mod combat_relevance {
    use super::combat_relevant;

    #[test]
    fn shop_only_cards_are_recognised() {
        assert!(!combat_relevant("<b>Provocation</b> Une fois que vous avez acheté un Élémentaire, gagne ses caractéristiques."));
        assert!(!combat_relevant("<b>Râle d’agonie :</b> vous obtenez une carte Pièce de la taverne."));
        assert!(!combat_relevant("<b>Vengeance (4) :</b> vous gagnez une <b>actualisation</b> gratuite."));
        assert!(combat_relevant("<b>Râle d’agonie :</b> invoque deux squelettes 1/1."));
        assert!(combat_relevant("Chaque fois qu’un serviteur allié est attaqué, lui donne définitivement +8 ATQ."));
        assert!(combat_relevant("<b>Vengeance (3) :</b> donne +7/+7 à votre <b>Divinité</b>."));
        assert!(combat_relevant("Vos râles d’agonie se déclenchent une fois supplémentaire."));
    }
}
