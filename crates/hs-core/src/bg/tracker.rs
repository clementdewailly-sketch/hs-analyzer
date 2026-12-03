use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use super::view::*;
use crate::carddb::CardDb;
use crate::powerlog::{Choice, Entity, Game, Listener, Val};

const BOARD_TAGS: [&str; 15] = [
    "ZONE", "ZONE_POSITION", "ATK", "HEALTH", "DAMAGE", "CONTROLLER", "TAUNT", "DIVINE_SHIELD", "POISONOUS",
    "VENOMOUS", "REBORN", "WINDFURY", "MEGA_WINDFURY", "STEALTH", "PREMIUM",
];
const HERO_TAGS: [&str; 5] = ["HEALTH", "DAMAGE", "ARMOR", "PLAYER_TECH_LEVEL", "PLAYER_LEADERBOARD_PLACE"];

/// Événements de haut niveau produits par le tracker.
#[derive(Clone, Debug)]
pub enum BgEvent {
    GameStart,
    ShopStart { turn: i64 },
    BoardChanged,
    NextOpponent,
    CombatStart(Box<CombatSnapshot>),
    CombatEnd(CombatOutcome),
    GameEnd { place: Option<i64> },
    StateChanged,
    /// La taverne, l'or ou le board ont changé pendant le recrutement (après stabilisation)
    TavernChanged,
    /// Un tour complet (recrutement + combat) est terminé
    TurnRecorded(Box<TurnRecord>),
    /// Héros proposés, puis héros choisi
    HeroOptions(HeroChoice),
    HeroChosen(HeroChoice),
    /// Découverte proposée, puis résolue
    DiscoverOffered(Discover),
    DiscoverChosen(Discover),
    /// Effet d'une de mes cartes pendant le recrutement (cri de guerre, sort, fin de tour…)
    TavernEffect(Box<super::tavernfx::Observed>),
    /// Offres de la taverne en fin de recrutement : types et écart à leurs stats imprimées
    ShopBoost { turn: i64, offers: Vec<(Vec<String>, i32, i32)> },
}

fn hero_hp(h: &Entity) -> i64 {
    h.int("HEALTH") - h.int("DAMAGE") + h.int("ARMOR")
}

struct PendingCombat {
    turn: i64,
    opponent_id: i64,
    hp_before: HashMap<i64, i64>,
    /// La copie du héros adverse est en place : on attend le premier bloc
    hero_ready: bool,
    snapshot_taken: bool,
    /// Attaques réelles (ID de cartes)
    attacks: Vec<[String; 2]>,
    /// Dernière entité existant avant le combat (les copies du Duo viennent après)
    first_id: u32,
    /// Mon board au début du combat (en Duo, mon coéquipier peut ensuite l'occuper)
    my_board: Vec<MinionView>,
}

pub struct BgTracker {
    cards: Arc<RwLock<CardDb>>,
    pub phase: &'static str,
    pub turn: i64,
    combat: Option<PendingCombat>,
    /// PLAYER_ID adverse -> dernier board vu
    last_boards: HashMap<i64, KnownBoard>,
    /// PLAYER_ID -> série en cours (> 0 sans défaite, < 0 défaites)
    streaks: HashMap<i64, i32>,
    /// Combats perdus par joueur (ses PV ont baissé)
    losses: HashMap<i64, i32>,
    history: Vec<CombatOutcome>,
    place: Option<i64>,
    /// PLAYER_ID -> dernière place du classement annoncée (les copies de héros gardent une
    /// place périmée : seule la dernière mise à jour fait foi)
    places: HashMap<i64, i64>,
    /// Partie finie pour moi : la place définitive arrive juste avant STATE=COMPLETE
    end_pending: bool,
    board_dirty: bool,
    state_dirty: bool,
    tavern_dirty: bool,
    /// Tour en cours d'enregistrement
    record: Option<TurnRecord>,
    /// Types vus dans la partie (bits de `sim::engine::RACES`)
    lobby_races: u16,
    hero_choice: Option<HeroChoice>,
    discover: Option<Discover>,
    /// Découvertes résolues pendant ce tour (avant que le TurnRecord n'existe, ex. tour 1)
    discovers_done: Vec<Discover>,
    /// Blocs du journal pendant le recrutement (effets de taverne mesurés)
    blocks: super::tavernfx::Blocks,
    /// Entités créées pendant le recrutement, pas encore arrivées dans une zone utile
    fresh: std::collections::HashSet<u32>,
    /// Événements en attente, vidés par le moteur
    pub events: Vec<BgEvent>,
}

impl BgTracker {
    pub fn new(cards: Arc<RwLock<CardDb>>) -> Self {
        BgTracker {
            cards,
            phase: "idle",
            turn: 0,
            combat: None,
            last_boards: HashMap::new(),
            streaks: HashMap::new(),
            losses: HashMap::new(),
            history: Vec::new(),
            place: None,
            places: HashMap::new(),
            end_pending: false,
            board_dirty: false,
            state_dirty: false,
            tavern_dirty: false,
            record: None,
            lobby_races: 0,
            hero_choice: None,
            discover: None,
            discovers_done: Vec::new(),
            blocks: Default::default(),
            fresh: Default::default(),
            events: Vec::new(),
        }
    }

    pub fn is_bg(game_type: &str) -> bool {
        game_type.contains("BATTLEGROUNDS")
    }

    // --- accès -------------------------------------------------------------------
    fn my_hero<'g>(&self, g: &'g Game) -> Option<&'g Entity> {
        g.local_player().and_then(|p| g.get(p.int("HERO_ENTITY") as u32))
    }

    /// PLAYER_ID -> héros portant les infos du classement (hors copies de combat).
    fn leaderboard<'g>(&self, g: &'g Game) -> HashMap<i64, &'g Entity> {
        let mut out: HashMap<i64, &Entity> = HashMap::new();
        for e in g.entities.values() {
            let pid = e.int("PLAYER_ID");
            if e.cardtype() != "HERO" || pid == 0 || e.int("PLAYER_LEADERBOARD_PLACE") == 0 || e.flag("BACON_COMBAT_PHASE_HERO") {
                continue;
            }
            // Mon héros reste en jeu (ou au cimetière) ; ses copies de combat, mises de côté,
            // gardent des PV et une place périmés.
            let rank = |x: &Entity| (pid == g.local_pid.unwrap_or(-1) && matches!(x.zone(), "PLAY" | "GRAVEYARD"), x.id);
            match out.get(&pid) {
                Some(prev) if rank(prev) > rank(e) => {}
                _ => {
                    out.insert(pid, e);
                }
            }
        }
        out
    }

    fn board_of<'g>(&self, g: &'g Game, controller: i64) -> Vec<&'g Entity> {
        let mut b: Vec<&Entity> = g
            .entities
            .values()
            .filter(|e| e.controller() == controller && e.zone() == "PLAY" && e.cardtype() == "MINION")
            .collect();
        b.sort_by_key(|e| e.int("ZONE_POSITION"));
        b
    }

    fn minion_view(&self, db: &CardDb, e: &Entity) -> MinionView {
        let mut races = db.races(&e.card_id);
        if races.is_empty() && !e.str("CARDRACE").is_empty() {
            races.push(e.str("CARDRACE").to_string());
        }
        let tier = match e.int("TECH_LEVEL") {
            0 => db.tech_level(&e.card_id) as i64,
            t => t,
        };
        let sdn = [
            e.int("TAG_SCRIPT_DATA_NUM_1") as i32,
            e.int("TAG_SCRIPT_DATA_NUM_2") as i32,
            e.int("TAG_SCRIPT_DATA_NUM_3") as i32,
            e.int("TAG_SCRIPT_DATA_NUM_4") as i32,
        ];
        MinionView {
            id: e.id,
            card_id: e.card_id.clone(),
            name: db.name(&e.card_id),
            text: db.display_text(&e.card_id, sdn),
            atk: e.int("ATK") as i32,
            hp: (e.int("HEALTH") - e.int("DAMAGE")) as i32,
            tier: tier as i32,
            golden: e.flag("PREMIUM"),
            taunt: e.flag("TAUNT"),
            divine_shield: e.flag("DIVINE_SHIELD"),
            poisonous: e.flag("POISONOUS"),
            venomous: e.flag("VENOMOUS"),
            reborn: e.flag("REBORN"),
            stealth: e.flag("STEALTH"),
            resilient: e.flag("KEYWORD_RESILIENT"),
            windfury: if e.flag("MEGA_WINDFURY") {
                4
            } else if e.flag("WINDFURY") {
                2
            } else {
                1
            },
            races,
            special: SPECIAL_TAGS.iter().copied().filter(|t| e.flag(t)).collect(),
            art: db.art(&e.card_id),
            sdn,
            rally: e.flag("BACON_RALLY"),
            cost: if e.tags.contains_key("COST") { e.int("COST") as i32 } else { 3 },
            refs: db.refs(&e.card_id),
        }
    }

    fn hand_views(&self, g: &Game, controller: i64) -> Vec<MinionView> {
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        let mut h: Vec<&Entity> = g
            .entities
            .values()
            .filter(|e| e.controller() == controller && e.zone() == "HAND" && e.cardtype() == "MINION")
            .collect();
        h.sort_by_key(|e| e.int("ZONE_POSITION"));
        h.into_iter().map(|e| self.minion_view(&db, e)).collect()
    }

    fn power_view(db: &CardDb, e: &Entity) -> PowerView {
        PowerView {
            card_id: e.card_id.clone(),
            name: db.name(&e.card_id),
            art: db.art(&e.card_id),
            sdn: [
                e.int("TAG_SCRIPT_DATA_NUM_1") as i32,
                e.int("TAG_SCRIPT_DATA_NUM_2") as i32,
                e.int("TAG_SCRIPT_DATA_NUM_3") as i32,
                e.int("TAG_SCRIPT_DATA_NUM_4") as i32,
            ],
        }
    }

    /// Pouvoir héroïque et bibelots en jeu d'un joueur.
    fn powers(&self, db: &CardDb, g: &Game, controller: i64) -> (Option<PowerView>, Vec<PowerView>) {
        let mut hp: Option<&Entity> = None;
        let mut trinkets: Vec<&Entity> = Vec::new();
        for e in g.entities.values().filter(|e| e.controller() == controller && e.zone() == "PLAY") {
            match e.cardtype() {
                "HERO_POWER" if hp.is_none_or(|h| e.id > h.id) => hp = Some(e),
                "BATTLEGROUND_TRINKET" => trinkets.push(e),
                _ => {}
            }
        }
        trinkets.sort_by_key(|e| e.id);
        (hp.map(|e| Self::power_view(db, e)), trinkets.into_iter().map(|e| Self::power_view(db, e)).collect())
    }

    /// Force la republication de la taverne et du board (passage en direct après un rattrapage).
    pub fn touch(&mut self) {
        self.tavern_dirty = true;
        self.board_dirty = true;
        self.state_dirty = true;
    }

    /// Dernier board vu de chaque adversaire (par PLAYER_ID).
    pub fn known_boards(&self) -> &HashMap<i64, KnownBoard> {
        &self.last_boards
    }

    /// Types vus dans la partie (bits de `sim::engine::RACES`).
    pub fn lobby_races(&self) -> u16 {
        self.lobby_races
    }

    /// La taverne de Bob (serviteurs et sorts du joueur fictif en zone PLAY).
    pub fn tavern(&self, g: &Game) -> TavernView {
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        let dummy = g.other_pid().unwrap_or(-1);
        let local = g.local_pid.unwrap_or(-1);
        let mut offers: Vec<&Entity> = Vec::new();
        let mut spells = Vec::new();
        let mut spell_offers = Vec::new();
        let (mut upgrade_cost, mut reroll_cost) = (0, 1);
        for e in g.entities.values() {
            if e.zone() != "PLAY" {
                continue;
            }
            if e.controller() == dummy {
                match e.cardtype() {
                    "MINION" => offers.push(e),
                    "BATTLEGROUND_SPELL" => {
                        spells.push(db.name(&e.card_id));
                        spell_offers.push(super::view::SpellOffer {
                            card_id: e.card_id.clone(),
                            name: db.name(&e.card_id),
                            cost: e.int("COST"),
                            art: db.art(&e.card_id),
                            text: db.display_text(&e.card_id, [e.int("TAG_SCRIPT_DATA_NUM_1") as i32, e.int("TAG_SCRIPT_DATA_NUM_2") as i32, 0, 0]),
                        });
                    }
                    _ => {}
                }
            } else if e.controller() == local {
                if e.card_id.starts_with("TB_BaconShopTechUp") {
                    upgrade_cost = e.int("COST");
                } else if e.card_id.starts_with("TB_BaconShop_8p_Reroll") {
                    reroll_cost = e.int("COST");
                }
            }
        }
        offers.sort_by_key(|e| e.int("ZONE_POSITION"));
        let frozen = offers.iter().any(|e| e.flag("FROZEN"));
        let offers = offers.into_iter().map(|e| self.minion_view(&db, e)).collect();
        let lobby_races = crate::sim::engine::RACES
            .iter()
            .enumerate()
            .filter(|(i, r)| self.lobby_races & (1 << i) != 0 && **r != "ALL")
            .map(|(_, r)| *r)
            .collect();
        TavernView { offers, spells, spell_offers, frozen, upgrade_cost, reroll_cost, lobby_races }
    }

    fn note_races(&mut self, views: &[MinionView]) {
        for m in views {
            self.lobby_races |= crate::sim::engine::race_bits(&m.races) & !(1 << 11);
        }
    }

    /// La Divinité d'un camp : le sceau « Divinité secrète » qu'il contrôle (le plus récent), avec la
    /// carte réveillée ({5}) et ses stats ({1}/{2}).
    fn deity(db: &CardDb, g: &Game, controller: i64) -> Option<crate::sim::Deity> {
        let e = g
            .entities
            .values()
            .filter(|e| e.card_id == "BG_OldGod" && e.int("BACON_DEITY_SIGIL") == 1 && e.controller() == controller && e.zone() != "REMOVEDFROMGAME")
            .max_by_key(|e| e.id)?;
        let dbf = Some(e.int("TAG_SCRIPT_DATA_NUM_6")).filter(|d| *d > 0).unwrap_or_else(|| e.int("BACON_EVOLUTION_CARD_ID"));
        let card_id = db.cards.values().find(|c| c.dbf_id == dbf && dbf > 0)?.id.clone();
        Some(crate::sim::Deity { card_id, atk: e.int("TAG_SCRIPT_DATA_NUM_2").max(1) as i32, hp: e.int("TAG_SCRIPT_DATA_NUM_3").max(1) as i32 })
    }

    fn gem_bonus(&self, g: &Game, pid: Option<i64>) -> (i32, i32) {
        pid.and_then(|p| g.player(p)).map_or((0, 0), |p| {
            (p.int("BACON_BLOODGEMBUFFATKVALUE") as i32, p.int("BACON_BLOODGEMBUFFHEALTHVALUE") as i32)
        })
    }

    fn hero_view(&self, db: &CardDb, h: &Entity) -> HeroView {
        HeroView {
            player_id: h.int("PLAYER_ID"),
            card_id: h.card_id.clone(),
            name: db.name(&h.card_id),
            hp: hero_hp(h).max(0),
            armor: h.int("ARMOR"),
            tier: h.int("PLAYER_TECH_LEVEL"),
            place: self.places.get(&h.int("PLAYER_ID")).copied().unwrap_or_else(|| h.int("PLAYER_LEADERBOARD_PLACE")),
            dead: hero_hp(h) <= 0,
            art: db.art(&h.card_id),
            triples: h.int("PLAYER_TRIPLES"),
            streak: self.streaks.get(&h.int("PLAYER_ID")).copied().unwrap_or(0),
            losses: self.losses.get(&h.int("PLAYER_ID")).copied().unwrap_or(0),
        }
    }

    fn board_views(&self, g: &Game, controller: i64) -> Vec<MinionView> {
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        self.board_of(g, controller).into_iter().map(|e| self.minion_view(&db, e)).collect()
    }

    fn next_opponent_id(&self, g: &Game) -> i64 {
        g.local_player().map_or(0, |p| p.int("NEXT_OPPONENT_PLAYER_ID"))
    }

    // --- logique de phase -------------------------------------------------------
    fn start(&mut self, g: &Game) {
        *self = BgTracker::new(self.cards.clone());
        let turn = g.game_entity().map_or(0, |e| e.int("TURN"));
        self.turn = (turn + 1) / 2;
        self.phase = if turn > 0 && turn % 2 == 0 { "combat" } else { "shop" };
        self.events.push(BgEvent::GameStart);
        self.board_dirty = true;
        self.state_dirty = true;
    }

    fn on_turn(&mut self, g: &Game, turn: i64) {
        if let Some(o) = self.blocks.flush(self.turn) {
            self.events.push(BgEvent::TavernEffect(Box::new(o)));
        }
        // Une découverte sans réponse (choix automatique du jeu) ne reste pas affichée.
        if let Some(d) = self.discover.take() {
            self.discovers_done.push(d);
        }
        if turn % 2 == 0 && self.phase == "shop" {
            // Bonus de la taverne : les offres comparées à leurs stats imprimées
            let offers = self.tavern(g).offers;
            let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
            let boost: Vec<(Vec<String>, i32, i32)> = offers
                .iter()
                .filter(|m| !m.golden)
                .filter_map(|m| db.get(&m.card_id).map(|c| (m.races.clone(), m.atk - c.attack, m.hp - c.health)))
                .collect();
            drop(db);
            if !boost.is_empty() {
                self.events.push(BgEvent::ShopBoost { turn: self.turn, offers: boost });
            }
        }
        if turn % 2 == 0 {
            if self.record.is_some() {
                let board = self.board_views(g, g.local_pid.unwrap_or(0));
                let hand = self.hand_views(g, g.local_pid.unwrap_or(0)).into_iter().map(|m| m.card_id).collect();
                let lp = g.local_player();
                let Some(r) = self.record.as_mut() else { unreachable!() };
                r.tier_end = lp.map_or(0, |p| p.int("PLAYER_TECH_LEVEL"));
                r.gold_left = lp.map_or(0, |p| p.int("RESOURCES") - p.int("RESOURCES_USED") + p.int("TEMP_RESOURCES"));
                r.board = board;
                r.hand = hand;
            }
            let hp_before = self.leaderboard(g).into_iter().map(|(pid, h)| (pid, hero_hp(h))).collect();
            let my_board = self.board_views(g, g.local_pid.unwrap_or(0));
            self.phase = "combat";
            self.combat = Some(PendingCombat {
                turn: self.turn,
                opponent_id: self.next_opponent_id(g),
                hp_before,
                hero_ready: false,
                snapshot_taken: false,
                attacks: Vec::new(),
                first_id: g.entities.keys().copied().max().unwrap_or(0),
                my_board,
            });
        } else {
            if self.combat.is_some() {
                self.finish_combat(g);
            }
            self.turn = (turn + 1) / 2;
            self.phase = "shop";
            self.board_dirty = true;
            self.tavern_dirty = true;
            let me = self.my_hero(g);
            let mut lobby: Vec<LobbyEntry> = self
                .leaderboard(g)
                .values()
                .map(|h| LobbyEntry {
                    player_id: h.int("PLAYER_ID"),
                    hero: h.card_id.clone(),
                    hp: hero_hp(h).max(0),
                    tier: h.int("PLAYER_TECH_LEVEL"),
                    place: self.places.get(&h.int("PLAYER_ID")).copied().unwrap_or_else(|| h.int("PLAYER_LEADERBOARD_PLACE")),
                })
                .collect();
            lobby.sort_by_key(|e| e.place);
            self.record = Some(TurnRecord {
                turn: self.turn,
                hero: me.map_or(String::new(), |h| h.card_id.clone()),
                hp_start: me.map_or(0, hero_hp),
                tier_start: g.local_player().map_or(0, |p| p.int("PLAYER_TECH_LEVEL")),
                lobby,
                ..Default::default()
            });
            self.events.push(BgEvent::ShopStart { turn: self.turn });
        }
        self.state_dirty = true;
    }

    fn snapshot_combat(&mut self, g: &Game) {
        let Some(c) = self.combat.as_mut() else { return };
        c.snapshot_taken = true;
        let dummy = g.other_pid().unwrap_or(0);
        // Le héros de combat porte maintenant le PLAYER_ID de l'adversaire (2026) ;
        // sinon on se fie à NEXT_OPPONENT_PLAYER_ID.
        let copy = g.player(dummy).and_then(|p| g.get(p.int("HERO_ENTITY") as u32));
        if let Some(pid) = copy.map(|h| h.int("PLAYER_ID")).filter(|p| *p > 0) {
            c.opponent_id = pid;
        }
        let (turn, mut opp_id) = (c.turn, c.opponent_id);
        let hp_before = c.hp_before.clone();
        let (first_id, my_board_start) = (c.first_id, c.my_board.clone());
        let duo_mode = g.game_type.contains("DUO");

        // En Duo, le board local peut déjà être celui du coéquipier : on garde celui du début.
        let my_board = if duo_mode { my_board_start.clone() } else { self.board_views(g, g.local_pid.unwrap_or(0)) };
        let mut opp_board = self.board_views(g, dummy);
        let my_hand = self.hand_views(g, g.local_pid.unwrap_or(0));
        let gem_bonus = [self.gem_bonus(g, g.local_pid), self.gem_bonus(g, Some(dummy))];
        let (my_hp, my_tr, opp_hp, opp_tr) = {
            let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
            let (a, b) = self.powers(&db, g, g.local_pid.unwrap_or(0));
            let (c, d) = self.powers(&db, g, dummy);
            (a, b, c, d)
        };
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        let lb = self.leaderboard(g);
        let duo = duo_mode.then(|| self.duo_snapshot(g, &db, first_id, &my_board_start, &lb, &hp_before)).flatten();
        if let Some(first) = duo.as_ref().and_then(|d| d.theirs.first()) {
            opp_id = first.player_id;
            opp_board = first.board.clone();
        }
        let local_hero = g.local_pid.and_then(|p| lb.get(&p).copied()).or_else(|| self.my_hero(g));
        let mut me = local_hero.map(|h| self.hero_view(&db, h));
        let mut opponent = lb.get(&opp_id).map(|h| self.hero_view(&db, h)).or_else(|| copy.map(|h| self.hero_view(&db, h)));
        // Le serveur applique les dégâts tout de suite : on affiche les PV d'avant le combat.
        for h in [me.as_mut(), opponent.as_mut()].into_iter().flatten() {
            if let Some(hp) = hp_before.get(&h.player_id) {
                h.hp = *hp;
            }
        }
        let deities = [Self::deity(&db, g, g.local_pid.unwrap_or(0)), Self::deity(&db, g, dummy)];
        let lobby = lb
            .values()
            .map(|h| {
                let mut v = self.hero_view(&db, h);
                if let Some(hp) = hp_before.get(&v.player_id) {
                    v.hp = *hp;
                    v.dead = *hp <= 0;
                }
                v
            })
            .collect();
        drop(db);
        let snap = CombatSnapshot {
            turn,
            me,
            opponent,
            my_board,
            opp_board: opp_board.clone(),
            my_hand,
            gem_bonus,
            hero_powers: [my_hp, opp_hp],
            trinkets: [my_tr, opp_tr],
            damage_cap: g.game_entity().map_or(0, |e| e.int("BACON_COMBAT_DAMAGE_CAP")),
            duo,
            deities,
            opp_prev: self.last_boards.get(&opp_id).cloned(),
            lobby,
        };
        self.note_races(&snap.opp_board);
        let seen = |pid: i64| lb.get(&pid).map_or((0, 0), |h| (h.int("PLAYER_TECH_LEVEL"), h.int("PLAYER_TRIPLES")));
        // Duo : on retient les boards des deux adversaires (le premier est enregistré plus bas).
        if let Some(d) = &snap.duo {
            for f in d.theirs.iter().skip(1).filter(|f| !f.board.is_empty()) {
                self.note_races(&f.board);
                self.last_boards.insert(f.player_id, {
                    let (tier, triples) = seen(f.player_id);
                    KnownBoard { turn, board: f.board.clone(), hero_power: f.power.clone(), gem_bonus: (0, 0), tier, triples, deity: None }
                });
            }
        }
        if opp_id > 0 {
            let (tier, triples) = seen(opp_id);
            self.last_boards.insert(
                opp_id,
                KnownBoard { turn, board: opp_board, hero_power: snap.hero_powers[1].clone(), gem_bonus: snap.gem_bonus[1], tier, triples, deity: snap.deities[1].clone() },
            );
        }
        self.events.push(BgEvent::CombatStart(Box::new(snap)));
    }

    fn finish_combat(&mut self, g: &Game) {
        self.finish_combat_with(g, None);
    }

    /// Duo : au début du combat, le jeu crée (mises de côté) des copies des bandes à venir,
    /// chacune précédée de la copie du héros de son propriétaire ; la copie de mon propre board
    /// vient en dernier, sans héros. L'ordre de passage est donné par
    /// BACON_DUO_PLAYER_FIGHTS_FIRST_NEXT_COMBAT sur les héros du classement.
    fn duo_snapshot(
        &self,
        g: &Game,
        db: &CardDb,
        first_id: u32,
        my_board: &[MinionView],
        lb: &HashMap<i64, &Entity>,
        hp_before: &HashMap<i64, i64>,
    ) -> Option<DuoSnapshot> {
        let local = g.local_pid?;
        let lp = g.local_player()?;
        let mate = lp.int("BACON_DUO_TEAMMATE_PLAYER_ID");
        let (opp, opp_mate) = (lp.int("NEXT_OPPONENT_PLAYER_ID"), lp.int("NEXT_OPPONENT_TEAMMATE_PLAYER_ID"));
        let mut copies: Vec<&Entity> = g.entities.values().filter(|e| e.id > first_id && e.zone() == "SETASIDE" && e.controller() == local).collect();
        copies.sort_by_key(|e| e.id);
        let mut groups: Vec<(i64, Vec<MinionView>, Option<PowerView>)> = Vec::new();
        for e in copies {
            match e.cardtype() {
                "HERO" if e.int("PLAYER_ID") > 0 => groups.push((e.int("PLAYER_ID"), Vec::new(), None)),
                "HERO_POWER" => {
                    if let Some(gr) = groups.last_mut().filter(|gr| gr.2.is_none() && gr.1.is_empty()) {
                        gr.2 = Some(Self::power_view(db, e));
                    }
                }
                "MINION" => {
                    if let Some(gr) = groups.last_mut() {
                        gr.1.push(self.minion_view(db, e));
                    }
                }
                _ => {}
            }
        }
        if groups.is_empty() {
            return None;
        }
        // La copie de mon board termine le dernier groupe : on la retire.
        if let Some(last) = groups.last_mut() {
            let k = my_board.len();
            if k > 0 && last.1.len() >= k {
                let mut tail: Vec<&str> = last.1[last.1.len() - k..].iter().map(|m| m.card_id.as_str()).collect();
                let mut mine: Vec<&str> = my_board.iter().map(|m| m.card_id.as_str()).collect();
                tail.sort_unstable();
                mine.sort_unstable();
                // Plus de 7 serviteurs : c'est forcément ma copie, même si une carte a changé depuis.
                if tail == mine || last.1.len() > 7 {
                    let n = last.1.len() - k;
                    last.1.truncate(n);
                }
            }
        }
        for gr in groups.iter_mut() {
            gr.1.truncate(7);
        }
        let fighter = |pid: i64, board: Vec<MinionView>, power: Option<PowerView>| {
            let mut hero = lb.get(&pid).map(|h| self.hero_view(db, h));
            if let (Some(h), Some(hp)) = (hero.as_mut(), hp_before.get(&pid)) {
                h.hp = *hp;
            }
            DuoFighter { player_id: pid, hero, board, power }
        };
        let find = |pid: i64| groups.iter().find(|g| g.0 == pid).map(|g| (g.1.clone(), g.2.clone()));
        let first = |pid: i64| lb.get(&pid).is_some_and(|h| h.int("BACON_DUO_PLAYER_FIGHTS_FIRST_NEXT_COMBAT") == 1);
        let my_power = self.powers(db, g, local).0;
        let mut mine = vec![fighter(local, my_board.to_vec(), my_power)];
        if mate > 0 {
            let (b, p) = find(mate).unwrap_or_default();
            mine.push(fighter(mate, b, p));
        }
        if mine.len() == 2 && first(mate) && !first(local) {
            mine.swap(0, 1);
        }
        let mut theirs: Vec<DuoFighter> = [opp, opp_mate]
            .into_iter()
            .filter(|p| *p > 0)
            .filter_map(|p| find(p).map(|(b, pw)| fighter(p, b, pw)))
            .collect();
        if theirs.len() == 2 && first(theirs[1].player_id) && !first(theirs[0].player_id) {
            theirs.swap(0, 1);
        }
        (!theirs.is_empty()).then_some(DuoSnapshot { mine, theirs })
    }

    fn finish_combat_with(&mut self, g: &Game, forced: Option<Outcome>) {
        let Some(c) = self.combat.take() else { return };
        let lb = self.leaderboard(g);
        let my_pid = g.local_pid.unwrap_or_else(|| self.my_hero(g).map_or(0, |h| h.int("PLAYER_ID")));
        let hp_now = |pid: i64| lb.get(&pid).map(|h| hero_hp(h));
        let lost = match (c.hp_before.get(&my_pid), hp_now(my_pid)) {
            (Some(b), Some(n)) => b - n,
            _ => 0,
        };
        let dealt = match (c.hp_before.get(&c.opponent_id), hp_now(c.opponent_id)) {
            (Some(b), Some(n)) => b - n,
            _ => 0,
        };
        // Le serveur dit si j'ai gagné : contre un fantôme (joueur éliminé), la victoire ne retire
        // de PV à personne et passait pour une égalité.
        let won = g.local_player().is_some_and(|p| p.int("BACON_WON_LAST_COMBAT") == 1);
        let (result, damage) = match forced {
            // Défaite fatale : les PV restants (le journal ne les a pas encore retirés)
            Some(Outcome::Loss) => (Outcome::Loss, lost.max(c.hp_before.get(&my_pid).copied().unwrap_or(0))),
            Some(Outcome::Win) => (Outcome::Win, dealt.max(0)),
            _ if lost > 0 => (Outcome::Loss, lost),
            _ if dealt > 0 || won => (Outcome::Win, dealt.max(0)),
            _ => (Outcome::Tie, 0),
        };
        // Séries de tout le lobby : un joueur qui a perdu des PV a perdu son combat.
        for (pid, before) in &c.hp_before {
            let Some(now) = hp_now(*pid) else { continue };
            let s = self.streaks.entry(*pid).or_insert(0);
            let lost = if *pid == my_pid { matches!(result, Outcome::Loss) } else { now < *before };
            *s = if lost { (*s).min(0) - 1 } else { (*s).max(0) + 1 };
            if lost {
                *self.losses.entry(*pid).or_insert(0) += 1;
            }
        }
        let o = CombatOutcome { turn: c.turn, result, damage, opponent_id: c.opponent_id };
        self.history.push(o.clone());
        self.events.push(BgEvent::CombatEnd(o.clone()));
        if let Some(mut r) = self.record.take() {
            r.attacks = c.attacks;
            r.discovers.extend(std::mem::take(&mut self.discovers_done));
            r.outcome = Some(o);
            r.opponent = lb.get(&c.opponent_id).map(|h| h.card_id.clone());
            self.events.push(BgEvent::TurnRecorded(Box::new(r)));
        }
    }

    /// À appeler quand le log se calme : publie les changements de board / d'état.
    pub fn tick_with(&mut self, g: &Game) {
        if (self.tavern_dirty || self.board_dirty) && self.phase == "shop" {
            let t = self.tavern(g);
            self.note_races(&t.offers);
            let ids: Vec<String> = t.offers.iter().map(|m| m.card_id.clone()).collect();
            if let Some(r) = self.record.as_mut() {
                if !ids.is_empty() && r.offers_seen.last() != Some(&ids) {
                    r.offers_seen.push(ids);
                }
            }
            self.tavern_dirty = false;
            self.events.push(BgEvent::TavernChanged);
        }
        self.tick();
    }

    pub fn tick(&mut self) {
        if self.board_dirty && self.phase == "shop" {
            self.events.push(BgEvent::BoardChanged);
        }
        self.board_dirty = false;
        if self.state_dirty {
            self.state_dirty = false;
            self.events.push(BgEvent::StateChanged);
        }
    }

    fn hand_views_with(&self, db: &CardDb, g: &Game) -> Vec<MinionView> {
        let local = g.local_pid.unwrap_or(0);
        let mut h: Vec<&Entity> = g
            .entities
            .values()
            .filter(|e| e.controller() == local && e.zone() == "HAND" && e.cardtype() == "MINION")
            .collect();
        h.sort_by_key(|e| e.int("ZONE_POSITION"));
        h.into_iter().map(|e| self.minion_view(db, e)).collect()
    }

    pub fn state(&self, g: &Game) -> BgState {
        // La taverne prend son propre accès à la base de cartes : avant celui de `db`.
        let tavern = (self.phase == "shop").then(|| self.tavern(g));
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        let lb = self.leaderboard(g);
        let me = self.my_hero(g).map(|h| self.hero_view(&db, lb.get(&h.int("PLAYER_ID")).copied().unwrap_or(h)));
        let next = lb.get(&self.next_opponent_id(g)).map(|h| self.hero_view(&db, h));
        let mut leaderboard: Vec<HeroView> = lb.values().map(|h| self.hero_view(&db, h)).collect();
        leaderboard.sort_by_key(|h| if h.place > 0 { h.place } else { 99 });
        let lp = g.local_player();
        let board = self.board_of(g, g.local_pid.unwrap_or(0)).into_iter().map(|e| self.minion_view(&db, e)).collect();
        BgState {
            phase: self.phase,
            tavern,
            hand: self.hand_views_with(&db, g),
            gem_bonus: self.gem_bonus(g, g.local_pid),
            hero_power: self.powers(&db, g, g.local_pid.unwrap_or(0)).0,
            trinkets: self.powers(&db, g, g.local_pid.unwrap_or(0)).1,
            turn: self.turn,
            gold: lp.map_or(0, |p| p.int("RESOURCES") - p.int("RESOURCES_USED") + p.int("TEMP_RESOURCES")),
            tier: lp.map_or(0, |p| p.int("PLAYER_TECH_LEVEL")),
            me,
            board,
            leaderboard,
            next_opponent_board: next.as_ref().and_then(|n| self.last_boards.get(&n.player_id).cloned()),
            next_opponent: next,
            history: self.history.clone(),
            place: self.place,
            // Le choix du héros n'a d'intérêt qu'avant le premier tour
            hero_choice: self.hero_choice.clone().filter(|h| h.chosen.is_none()),
            discover: self.discover.clone(),
            duo: g.game_type.contains("DUO"),
            deity: Self::deity(&db, g, g.local_pid.unwrap_or(0)),
            alt_tavern_in: g.game_entity().and_then(|e| {
                let left = e.int("BACON_TOTAL_TIMEWARPS_FOR_GAME") - e.int("BACON_TIMES_VISITED_ALT_TAVERN");
                // Le compteur avance d'un tour de jeu à chaque recrutement et chaque combat
                let n = e.int("BACON_TURNS_UNTIL_ALT_TAVERN");
                (e.flag("BACON_ALT_TAVERN_SYSTEM_ACTIVE") && left > 0 && (n > 0 || e.flag("BACON_ALT_TAVERN_IN_PROGRESS"))).then_some((n + 1) / 2)
            }),
            alt_tavern: g.game_entity().is_some_and(|e| e.flag("BACON_ALT_TAVERN_IN_PROGRESS")),
            teammate: lp.map(|p| p.int("BACON_DUO_TEAMMATE_PLAYER_ID")).filter(|id| *id > 0),
            next_opponent_mate: lp.map(|p| p.int("NEXT_OPPONENT_TEAMMATE_PLAYER_ID")).filter(|id| *id > 0),
            bartender: {
                let dbf = lp.map(|p| p.int("BACON_BARTENDER_CARD_ID")).filter(|d| *d > 0).or_else(|| {
                    g.entities.values().map(|e| e.int("BACON_BARTENDER_CARD_ID")).find(|d| *d > 0)
                });
                dbf.map(|d| db.art_by_dbf(d)).filter(|a| !a.is_empty()).unwrap_or_else(|| db.art("TB_BaconShopBob"))
            },
        }
    }
}

impl BgTracker {
    /// Note une action du joueur (bloc PLAY) dans le tour en cours.
    fn record_action(&mut self, g: &Game, e: Option<u32>, target: Option<u32>) {
        let Some(ent) = e.and_then(|id| g.get(id)) else { return };
        let local = g.local_pid.unwrap_or(-1);
        let id = ent.card_id.as_str();
        let kind = if id.contains("DragBuy") {
            "buy"
        } else if id.contains("DragSell") {
            "sell"
        } else if id.contains("Reroll") {
            "reroll"
        } else if id.contains("LockAll") {
            "freeze"
        } else if id.contains("TechUp") {
            "upgrade"
        } else if ent.cardtype() == "HERO_POWER" && ent.controller() == local {
            "hero_power"
        } else if ent.cardtype() == "MINION" && ent.controller() == local {
            "play"
        } else if ent.cardtype() == "BATTLEGROUND_SPELL" {
            "spell"
        } else {
            return;
        };
        let card = match kind {
            "buy" | "sell" => target.and_then(|t| g.get(t)),
            "play" | "hero_power" | "spell" => Some(ent),
            _ => None,
        };
        let card_id = card.map_or(String::new(), |c| c.card_id.clone());
        let name = if card_id.is_empty() { String::new() } else { self.cards.read().unwrap_or_else(|e| e.into_inner()).name(&card_id) };
        let gold_before = g.local_player().map_or(0, |p| p.int("RESOURCES") - p.int("RESOURCES_USED") + p.int("TEMP_RESOURCES"));
        if let Some(r) = self.record.as_mut() {
            r.actions.push(Action { kind, card_id, name, gold_before });
        }
        self.tavern_dirty = true;
    }
}

impl BgTracker {
    /// Un changement sur une carte pendant le recrutement, attribué à la carte responsable.
    #[allow(clippy::too_many_arguments)]
    fn effect_change(&mut self, g: &Game, id: u32, e: &crate::powerlog::Entity, tag: &str, old: Option<&Val>, new: &Val, local: i64) {
        use super::tavernfx::Change;
        let dummy = g.other_pid().unwrap_or(-1);
        let zone = e.zone();
        match (tag, old, new) {
            ("ATK" | "HEALTH", Some(Val::Int(o)), Val::Int(n)) if *n != *o && e.cardtype() == "MINION" => {
                let delta = n - o;
                if e.controller() == local && (zone == "PLAY" || zone == "HAND") {
                    self.blocks.apply(Change::Stat { entity: id, atk: tag == "ATK", delta, shop: false, hand: zone == "HAND" });
                } else if e.controller() == dummy && zone == "PLAY" {
                    self.blocks.apply(Change::Stat { entity: id, atk: tag == "ATK", delta, shop: true, hand: false });
                }
            }
            ("COST", Some(Val::Int(o)), Val::Int(n)) if e.controller() == dummy && zone == "PLAY" && e.cardtype() == "MINION" => {
                self.blocks.apply(Change::ShopCost(n - o));
            }
            // Création : la carte arrive avec ses tags, on la juge une fois complète (on_entity)
            ("ZONE", None, _) => {
                self.fresh.insert(id);
            }
            // Sortie de la réserve (découverte, invocation préparée hors du plateau)
            ("ZONE", Some(Val::Str(o)), Val::Str(n)) if o == "SETASIDE" && (n == "PLAY" || n == "HAND") => {
                self.arrived(g, id, e);
            }
            _ => {}
        }
    }

    /// Une carte créée qui arrive sur mon plateau (invocation) ou dans ma main.
    fn arrived(&mut self, g: &Game, _id: u32, e: &crate::powerlog::Entity) {
        use super::tavernfx::Change;
        if self.phase != "shop" || e.controller() != g.local_pid.unwrap_or(-1) {
            return;
        }
        match (e.zone(), e.cardtype()) {
            ("PLAY", "MINION") => self.blocks.apply(Change::Summon { stats: e.int("ATK") + e.int("HEALTH") }),
            ("HAND", t) if t != "ENCHANTMENT" => self.blocks.apply(Change::ToHand),
            _ => {}
        }
    }

    /// Compteurs du joueur : or, or max, bonus permanents.
    fn player_change(&mut self, tag: &str, old: Option<&Val>, new: &Val) {
        use super::tavernfx::Change;
        let (Some(Val::Int(o)), Val::Int(n)) = (old, new) else { return };
        let d = n - o;
        if d == 0 {
            return;
        }
        match tag {
            "TEMP_RESOURCES" if d > 0 => self.blocks.apply(Change::Gold(d)),
            "RESOURCES" if d > 0 => self.blocks.apply(Change::MaxGold(d)),
            t if (t.starts_with("BACON_") || t.contains("BUFF") || t.contains("SPELLPOWER") || t.contains("SPELL_POWER"))
                && !["DUO", "NEXT", "COMBAT", "LEADERBOARD", "HERO", "TIMEWARP", "BUDDY", "TURN"].iter().any(|x| t.contains(x)) =>
            {
                self.blocks.apply(Change::Tag(t.to_string(), d));
            }
            _ => {}
        }
    }
}

impl Listener for BgTracker {
    fn on_game_start(&mut self, g: &Game) {
        self.start(g);
    }

    fn on_choices(&mut self, g: &Game, c: &Choice) {
        // Le jeu imprime parfois deux fois le même choix ; on ne garde que ceux du joueur local.
        let me = g.local_pid.and_then(|p| g.player_names.get(&p));
        if c.options.is_empty() || me.is_some_and(|n| !c.player.is_empty() && n != &c.player) {
            return;
        }
        let db = self.cards.read().unwrap_or_else(|e| e.into_inner());
        if c.kind == "MULLIGAN" {
            if self.hero_choice.as_ref().is_some_and(|h| h.id == c.id && h.options.len() == c.options.len()) {
                return;
            }
            let options = c.options.iter().map(|id| HeroOption { card_id: id.clone(), name: db.name(id), art: db.art(id) }).collect();
            let hc = HeroChoice { id: c.id, options, chosen: None };
            drop(db);
            self.events.push(BgEvent::HeroOptions(hc.clone()));
            self.hero_choice = Some(hc);
        } else {
            if self.discover.as_ref().is_some_and(|d| d.id == c.id && d.options == c.options) {
                return;
            }
            // Taverne distordue : chaque carte coûte 1 ou 2 Chronum, ceux du joueur sont ses « ressources »
            let alt = c.source == "BG34_BlackMarket";
            let ents: Vec<Option<&Entity>> = c.entities.iter().map(|id| g.get(*id)).collect();
            let d = Discover {
                id: c.id,
                turn: self.turn,
                source: c.source.clone(),
                source_name: if c.source.is_empty() || c.source == "GameEntity" { String::new() } else { db.name(&c.source) },
                names: c.options.iter().map(|id| db.name(id)).collect(),
                options: c.options.clone(),
                chosen: None,
                costs: if alt { ents.iter().map(|e| e.map_or(1, |e| e.int("BACON_OVERRIDE_BG_COST"))).collect() } else { Vec::new() },
                budget: alt.then(|| g.local_player().map_or(2, |p| p.int("RESOURCES") - p.int("RESOURCES_USED"))),
                minions: ents.iter().map(|e| e.filter(|e| e.cardtype() == "MINION").map(|e| self.minion_view(&db, e))).collect(),
                texts: c.options.iter().map(|id| db.get(id).map_or(String::new(), |k| k.text.replace("<b>", "").replace("</b>", "").replace('\n', " "))).collect(),
            };
            drop(db);
            self.events.push(BgEvent::DiscoverOffered(d.clone()));
            self.discover = Some(d);
        }
        self.state_dirty = true;
    }

    fn on_chosen(&mut self, _g: &Game, id: u32, cards: &[String]) {
        let pick = cards.first().cloned();
        if let Some(h) = self.hero_choice.as_mut().filter(|h| h.id == id && h.chosen.is_none()) {
            h.chosen = pick;
            let h = h.clone();
            self.events.push(BgEvent::HeroChosen(h));
        } else if let Some(mut d) = self.discover.take().filter(|d| d.id == id) {
            d.chosen = pick;
            self.events.push(BgEvent::DiscoverChosen(d.clone()));
            match self.record.as_mut() {
                Some(r) => r.discovers.push(d),
                None => self.discovers_done.push(d),
            }
        }
        self.state_dirty = true;
    }

    fn on_tag(&mut self, g: &Game, id: u32, tag: &str, old: Option<&Val>, new: &Val) {
        if id == g.game_entity_id {
            if tag == "TURN" {
                if let Val::Int(t) = new {
                    self.on_turn(g, *t);
                }
            } else if tag == "STATE" && self.end_pending && matches!(new, Val::Str(s) if s == "COMPLETE") {
                self.end_pending = false;
                self.place = g.local_pid.and_then(|p| self.places.get(&p).copied()).or(self.place);
                self.events.push(BgEvent::GameEnd { place: self.place });
                self.state_dirty = true;
            }
            return;
        }
        let Some(e) = g.get(id) else { return };
        let local = g.local_pid.unwrap_or(-1);

        if e.is_player {
            let pid = e.int("PLAYER_ID");
            if pid == local && self.phase == "shop" {
                self.player_change(tag, old, new);
            }
            if pid == local {
                if matches!(tag, "RESOURCES" | "RESOURCES_USED" | "TEMP_RESOURCES" | "PLAYER_TECH_LEVEL") {
                    self.tavern_dirty = true;
                }
                match tag {
                    "NEXT_OPPONENT_PLAYER_ID" => self.events.push(BgEvent::NextOpponent),
                    "PLAYSTATE" if self.phase != "over" && matches!(new, Val::Str(s) if s == "WON" || s == "LOST" || s == "CONCEDED") => {
                        // Le dernier combat n'a pas de tour suivant pour le clore : on le clôt ici
                        // (le serveur a déjà appliqué les dégâts).
                        if self.combat.is_some() {
                            // PLAYSTATE arrive avant la mise à jour des PV : il fait foi.
                            let forced = if matches!(new, Val::Str(s) if s == "WON") { Outcome::Win } else { Outcome::Loss };
                            self.finish_combat_with(g, Some(forced));
                        }
                        // Place provisoire : la définitive arrive juste avant la fin (STATE=COMPLETE)
                        self.place = g.local_pid.and_then(|p| self.places.get(&p).copied());
                        self.phase = "over";
                        self.end_pending = true;
                    }
                    _ => {}
                }
                self.state_dirty = true;
            } else if tag == "HERO_ENTITY" {
                // Le joueur fictif passe sur la copie du héros adverse : le combat s'installe
                if let (Some(c), Val::Int(hid)) = (self.combat.as_mut(), new) {
                    let is_bob = g.get(*hid as u32).is_none_or(|h| h.card_id.starts_with("TB_BaconShopBob"));
                    if !is_bob && !c.snapshot_taken {
                        c.hero_ready = true;
                    }
                }
            }
            return;
        }

        // Effets de taverne : tout ce que mes cartes changent pendant le recrutement
        if self.phase == "shop" {
            self.effect_change(g, id, e, tag, old, new, local);
        }
        if self.phase == "shop" {
            let dummy = g.other_pid().unwrap_or(-1);
            if e.controller() == dummy || (tag == "CONTROLLER" && matches!(old, Some(Val::Int(c)) if *c == dummy)) || tag == "COST" {
                self.tavern_dirty = true;
            }
        }
        match e.cardtype() {
            "MINION" if self.phase == "shop" && BOARD_TAGS.contains(&tag) => {
                let was_mine = tag == "CONTROLLER" && matches!(old, Some(Val::Int(c)) if *c == local);
                if e.controller() == local || was_mine {
                    self.board_dirty = true;
                    self.state_dirty = true;
                }
            }
            "HERO" if HERO_TAGS.contains(&tag) => {
                if let (true, Val::Int(p), pid @ 1..) = (tag == "PLAYER_LEADERBOARD_PLACE", new, e.int("PLAYER_ID")) {
                    if *p > 0 {
                        self.places.insert(pid, *p);
                    }
                }
                self.state_dirty = true;
            }
            _ => {}
        }
    }

    fn on_entity(&mut self, g: &Game, id: u32) {
        if self.fresh.remove(&id) {
            if let Some(e) = g.get(id) {
                self.arrived(g, id, e);
            }
        }
    }

    fn on_block_end(&mut self, _g: &Game) {
        if let Some(o) = self.blocks.end(self.turn) {
            self.events.push(BgEvent::TavernEffect(Box::new(o)));
        }
    }

    fn on_block_start(&mut self, g: &Game, bt: &str, e: Option<u32>, target: Option<u32>) {
        // Tous les blocs sont empilés (pour rester alignés d'une phase à l'autre) ; seuls ceux de
        // mes cartes pendant le recrutement sont mesurés.
        let src = e.and_then(|i| g.get(i)).filter(|_| self.phase == "shop");
        let local = g.local_pid.unwrap_or(-1);
        let card = src.map_or(String::new(), |s| s.card_id.clone());
        let name = if card.is_empty() { String::new() } else { self.cards.read().map(|db| db.name(&card)).unwrap_or_default() };
        if let Some(o) = self.blocks.start(card, name, bt, src.is_some_and(|s| s.controller() == local), self.turn) {
            self.events.push(BgEvent::TavernEffect(Box::new(o)));
        }
        if bt == "PLAY" && self.phase == "shop" {
            self.record_action(g, e, target);
        }
        if bt == "ATTACK" {
            if let Some(c) = self.combat.as_mut().filter(|c| c.snapshot_taken) {
                let id = |x: Option<u32>| x.and_then(|i| g.get(i)).map_or(String::new(), |e| e.card_id.clone());
                c.attacks.push([id(e), id(target)]);
            }
        }
        if self.combat.as_ref().is_some_and(|c| c.hero_ready && !c.snapshot_taken) {
            self.snapshot_combat(g);
        }
    }
}
