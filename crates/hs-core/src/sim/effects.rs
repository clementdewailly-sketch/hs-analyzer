//! Effets des cartes Battlegrounds en combat.
//!
//! Chaque carte du pool est classée dans `TABLE` :
//! - un effet `Fx::…` codé dans les crochets ci-dessous ;
//! - `Fx::Neutral` si son effet n'a aucune influence sur le combat (cartes en main, taverne,
//!   coéquipier, effets hors combat) ;
//! - absente de la table : effet inconnu, signalé « non simulé » dans l'interface.
//!
//! Les valeurs variables ({0}..{3} du texte) viennent du log (TAG_SCRIPT_DATA_NUM_1..4),
//! sinon des valeurs par défaut des données du jeu (`defaults.rs`). Les versions dorées sont
//! codées d'après leur propre texte (souvent « deux fois plus de jetons », pas « jetons dorés »).

use rand::seq::SliceRandom;
use std::collections::HashMap;

use super::defaults;
use super::engine::{Combat, Minion, Side};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fx {
    #[default]
    Unknown,
    /// Aucun effet sur le combat
    Neutral,
    // --- Début du combat
    FlightyScout,
    DiremuckForager,
    CostumeEnthusiast,
    ChoralMrrrglr,
    AmberGuardian,
    HummingBird,
    ElectricSynthesizer,
    BoomInABox,
    RunicArcanist,
    Hopebringer,
    UltravioletAscendant,
    HeroicBroodmother,
    StitchedSalvager,
    FireforgedEvoker,
    // --- Ralliement
    GlimGuardian,
    TuskedCamper,
    FlitteringBat,
    Bonker,
    SindoreiStraightShot,
    HeroicUnderdog,
    HoardingHyena,
    WolfPup,
    SanguineRefiner,
    RazorfenVineweaver,
    BileSpitter,
    LastOneStanding,
    CrimsonVindicator,
    ObsidianRavager,
    JailbirdJuggernaut,
    // --- Quand un allié attaque / après une attaque
    ProdigiousTusker,
    RoaringRecruiter,
    CageGnawer,
    WildfireElemental,
    Devolitionist,
    RavagingScorpid,
    Deathstrider,
    BladeCollector,
    // --- Morts, Vengeance, Réincarnation
    RotHideGnoll,
    EternalKnight,
    RelentlessDeflector,
    EternalTycoon,
    Titus,
    FallingSkyGolem,
    BarrierBanshee,
    SnazzyPhantom,
    // --- Râles d'agonie
    HarmlessBonehead,
    CadaverCaretaker,
    CordPuller,
    BuzzingVermin,
    TurquoiseSkitterer,
    UnderrotSpawn,
    ScarletSkull,
    Mummifier,
    HandlessForsaken,
    TastyLobster,
    Leeroy,
    EternalSummoner,
    ShowyCyclist,
    ShipMasterEudora,
    SewerLord,
    SewerRat,
    Ghastcoiler,
    Goldrinn,
    Nadina,
    Plaguerunner,
    SanguineChampion,
    Manasaber,
    AutoAssembler,
    UnderrotInfestor,
    Ucha,
    ThreeLilQuilboar,
    LandUpheaver,
    // --- Invocations, dégâts, stats
    BananaSlamma,
    LurkingLeviathan,
    StalwartKodo,
    DevoutHellcaller,
    ScarletSurvivor,
    GeomagusRoogug,
    /// Jeton Scarabée (reçoit les bonus « Scarabées » de la partie)
    Beetle,
    /// Carte non codée dont l'effet de combat est lu dans son texte (approximation)
    Text,
    // --- Saison 15 (v0.9)
    FuriousAbomination,
    DeflectOBot,
    CorruptedTormentor,
    EmergingEyestalk,
    MonstrousMacaw,
    BloodsnoutWarlord,
    CryptStalker,
    RuthlessOverseer,
    CatacombCrasher,
    SaroniteColossus,
    VindictivePreacher,
    FloatingSacrifice,
    TimewarpedNzothSpawn,
    TimewarpedBassgill,
    TimewarpedNightmare,
    TimewarpedGhoul,
    TimewarpedCrawler,
    TimewarpedReplicator,
    TimewarpedHyena,
    TimewarpedCageGnawer,
    TimewarpedGoldrinn,
    HammerAce,
    DefenseMechanism,
    PrototypeDesigner,
}

use Fx::*;

/// Classement des serviteurs (ID de la version normale).
const TABLE: &[(&str, Fx)] = &[
    // Niveau 1
    ("BG25_013", RotHideGnoll),
    ("BG28_300", HarmlessBonehead),
    // Saison 15 (patch 37.2)
    ("BG26_800", Manasaber),
    ("BG32_172", AutoAssembler),
    ("BG37_051", UnderrotInfestor),
    ("BG37_330", Ucha),
    ("BG26_867", ThreeLilQuilboar),
    ("BG37_014", LandUpheaver),
    ("BG32_822", FireforgedEvoker),
    ("BG30_124", FuriousAbomination),
    ("BGS_071", DeflectOBot),
    ("BG37_049", CorruptedTormentor),
    ("BG37_050", EmergingEyestalk),
    ("BGS_078", MonstrousMacaw),
    ("BG33_884", BloodsnoutWarlord),
    ("BG37_042", CryptStalker),
    ("BG37_510", RuthlessOverseer),
    ("BG30_129", CatacombCrasher),
    ("BG37_039", SaroniteColossus),
    ("BG37_054", VindictivePreacher),
    ("BG37_Giant_531", TimewarpedNzothSpawn),
    ("BG34_Giant_071", TimewarpedBassgill),
    ("BG37_Giant_822", TimewarpedNightmare),
    ("BG34_Giant_331", TimewarpedGhoul),
    ("BG34_Giant_081", TimewarpedCrawler),
    ("BG37_515", TimewarpedReplicator),
    ("BG34_Giant_581", TimewarpedHyena),
    ("BG37_Giant_303", TimewarpedCageGnawer),
    ("BG34_Giant_362", TimewarpedGoldrinn),
    ("BG37_019", HammerAce),
    ("BG37_182", DefenseMechanism),
    ("BG37_018", PrototypeDesigner),
    ("BG29_611", CordPuller),
    ("BG29_888", GlimGuardian),
    ("BG31_803", BuzzingVermin),
    ("BG32_330", FlightyScout),
    ("BG33_886", TuskedCamper),
    ("BG35_814", ScarletSurvivor),
    ("BG36_200", FlitteringBat),
    ("BG36_921", Neutral),
    ("BGS_004", Neutral),
    // Niveau 2
    ("BG20_101", Neutral),
    ("BG21_015", Neutral),
    ("BG25_008", EternalKnight),
    ("BG25_022", ScarletSkull),
    ("BG26_174", Neutral),
    ("BG26_805", HummingBird),
    ("BG26_963", ElectricSynthesizer),
    ("BG27_023", Neutral),
    ("BG29_300", Neutral),
    ("BG31_177", Neutral),
    ("BG31_801", BuzzingVermin),
    ("BG33_430", ProdigiousTusker),
    ("BG34_170t", Neutral),
    ("BG34_170t2", Neutral),
    ("BG34_170t3", Neutral),
    ("BG36_116", UnderrotSpawn),
    ("BGDUO_111", Neutral),
    // Niveau 3
    ("BG23_004", Neutral),
    ("BG23_007", Neutral),
    ("BG24_500", AmberGuardian),
    ("BG25_010", HandlessForsaken),
    ("BG27_005", Neutral),
    ("BG27_084", Neutral),
    ("BG27_556", DiremuckForager),
    ("BG28_309", Mummifier),
    ("BG29_816", RoaringRecruiter),
    ("BG30_125", CadaverCaretaker),
    ("BG33_155", DevoutHellcaller),
    ("BG33_924", Neutral),
    ("BG34_405", RelentlessDeflector),
    ("BG34_856", Neutral),
    ("BG36_101", Neutral),
    ("BG36_108", Neutral),
    ("BG36_113", FloatingSacrifice),
    ("BG36_202", TastyLobster),
    ("BG36_207", WolfPup),
    ("BG36_521", Neutral),
    ("BG36_730", Neutral),
    ("BG36_854", Neutral),
    ("BGDUO31_207", Neutral),
    ("BGDUO_117", Neutral),
    ("BGDUO_700", Neutral),
    ("BGS_126", WildfireElemental),
    // Niveau 4
    ("BG20_104", Bonker),
    ("BG25_016", SindoreiStraightShot),
    ("BG26_137", Neutral),
    ("BG26_802", BananaSlamma),
    ("BG26_810", Neutral),
    ("BG26_817", BladeCollector),
    ("BG28_583", GeomagusRoogug),
    ("BG29_813", Neutral),
    ("BG31_812", Neutral),
    ("BG32_336", Neutral),
    ("BG32_341", Neutral),
    ("BG32_873", Neutral),
    ("BG32_880", Neutral),
    ("BG33_822", Neutral),
    ("BG34_171", Neutral),
    ("BG34_604", HeroicUnderdog),
    ("BG34_682", Neutral),
    ("BG34_690", Plaguerunner),
    ("BG34_925", Neutral),
    ("BG35_881", Neutral),
    ("BG35_921", Neutral),
    ("BG36_106", Neutral),
    ("BG36_204", Neutral),
    ("BG36_206", Neutral),
    ("BG36_210", HoardingHyena),
    ("BG36_211", CageGnawer),
    ("BG36_242", Neutral),
    ("BG36_243", Neutral),
    ("BG36_245", RunicArcanist),
    ("BG36_331", Neutral),
    ("BG36_362", Neutral),
    ("BG36_372", Neutral),
    ("BG36_506", Neutral),
    ("BG36_524", Neutral),
    ("BG36_620", BoomInABox),
    ("BG36_703", Neutral),
    ("BG36_731", Neutral),
    ("BG36_853", Neutral),
    ("BGDUO31_203", Neutral),
    ("BGDUO31_208", Neutral),
    ("BGDUO31_212", Neutral),
    ("BGDUO_110", Neutral),
    ("BGDUO_112", Neutral),
    // Niveau 5
    ("BG21_004", Neutral),
    ("BG23_008", Neutral),
    ("BG23_318", Leeroy),
    ("BG25_009", EternalSummoner),
    ("BG25_354", Titus),
    ("BG26_523", Neutral),
    ("BG28_633", Neutral),
    ("BG28_707", Neutral),
    ("BG28_741", Neutral),
    ("BG31_809", TurquoiseSkitterer),
    ("BG31_925", ShowyCyclist),
    ("BG32_111", Neutral),
    ("BG32_324", Neutral),
    ("BG32_820", Neutral),
    ("BG33_318", BileSpitter),
    ("BG33_821", Neutral),
    ("BG33_828", ShipMasterEudora),
    ("BG33_883", RazorfenVineweaver),
    ("BG33_885", SanguineRefiner),
    ("BG34_142", CostumeEnthusiast),
    ("BG34_403", EternalTycoon),
    ("BG34_633", Neutral),
    ("BG34_858", Neutral),
    ("BG35_602", LurkingLeviathan),
    ("BG35_604", SewerLord),
    ("BG36_097", Neutral),
    ("BG36_102", Devolitionist),
    ("BG36_103", Neutral),
    ("BG36_318", Neutral),
    ("BG36_364", Hopebringer),
    ("BG36_514", BarrierBanshee),
    ("BG36_523", Neutral),
    ("BG36_704", Neutral),
    ("BG36_762", Neutral),
    ("BG36_848", Neutral),
    ("BG36_851", Neutral),
    ("BGDUO_122", Neutral),
    ("BGDUO_701", Neutral),
    ("BGFYM_005", Neutral),
    ("BGS_008", Ghastcoiler),
    ("BGS_018", Goldrinn),
    ("BGS_041", Neutral),
    // Niveau 6
    ("BG23_017", SanguineChampion),
    ("BG26_175", Neutral),
    ("BG26_354", ChoralMrrrglr),
    ("BG31_035", Neutral),
    ("BG31_323", Neutral),
    ("BG31_810", UltravioletAscendant),
    ("BG31_835", Neutral),
    ("BG33_823", Neutral),
    ("BG33_891", Neutral),
    ("BG34_692", Neutral),
    ("BG35_155", Neutral),
    ("BG35_342", FallingSkyGolem),
    ("BG36_104", Neutral),
    ("BG36_109", Neutral),
    ("BG36_208", Deathstrider),
    ("BG36_209", RavagingScorpid),
    ("BG36_241", CrimsonVindicator),
    ("BG36_344", Neutral),
    ("BG36_352", Neutral),
    ("BG36_367", Neutral),
    ("BG36_515", SnazzyPhantom),
    ("BG36_622", Neutral),
    ("BG36_640", Neutral),
    ("BG36_733", Neutral),
    ("BG36_849", HeroicBroodmother),
    ("BGDUO31_211", Neutral),
    ("BGDUO33_150", Neutral),
    ("BGS_040", Nadina),
    // Niveau 7
    ("BG26_149", Neutral),
    ("BG27_016", Neutral),
    ("BG27_017", ObsidianRavager),
    ("BG31_999", StitchedSalvager),
    ("BG34_319", Neutral),
    ("BG34_320", LastOneStanding),
    ("BG34_322", StalwartKodo),
    ("BG34_950", Neutral),
    ("BG36_111", Neutral),
    ("BG36_333", JailbirdJuggernaut),
    ("BGDUO_125", Neutral),
    // Jetons
    ("BG19_010", SewerRat),
    ("BG28_603t", Beetle),
    ("BG25_010t", Neutral),
];

/// Serviteurs du pool sans effet de combat (effets de taverne, de main, de coéquipier, ou
/// simples mots-clés déjà gérés par le moteur).
const NO_COMBAT_EFFECT: &[&str] = &[
    // Chronodistordus sans effet sur le combat en cours (or, gemmes et récompenses pour plus tard, taverne)
    "BG37_Giant_230", // Évadée : coffres
    "BG37_Giant_400", // Monture : sort en main
    "BG34_Giant_207", // Murcule : bonus pour la main
    "BG34_Giant_314", // Poète : garde les bonus pour plus tard
    "BG34_Giant_644", // Fendeur : gemmes de sang des prochains tours
    "BG34_Giant_201", // Sanglier : Bête dorée en main
    "BG37_Giant_500", // Huhuran : quand on joue un serviteur (taverne)
    "TB_BaconShop_HERO_45_Buddy", // Malfrat loyal : copie en main
    "BG34_Giant_082",
    "BG34_Giant_602",
    "BG34_Giant_596",
    "BG37_Giant_231",
    "BG37_Giant_815",
    "BG34_Giant_305",
    "BG34_Giant_069",
    "BG34_Giant_208",
    // Saison 15 (37.2) : missions, « Activer », cris de guerre, fin de tour, cartes données en main
    "BG28_590", "BG37_238", "BG37_400", "BG_CFM_315", "BG26_159", "BG30_103", "BG35_432", "BG37_001",
    "BG37_005", "BG37_009", "BG37_031", "BG37_041", "BG37_314", "BG37_325", "BG_TTN_401", "BG25_032",
    "BG26_160", "BG31_300", "BG37_008", "BG37_015", "BG37_037", "BG37_180", "BG37_232", "BG37_322",
    "BG37_326", "BG37_512", "BG37_521", "BG37_862", "BG37_863", "BG37_870", "BG37_887", "BG23_016",
    "BG29_503", "BG32_332", "BG32_891", "BG33_809", "BG35_143", "BG35_433", "BG37_007", "BG37_012",
    "BG37_016", "BG37_038", "BG37_110", "BG37_231", "BG37_304", "BG37_312", "BG37_327", "BG37_864",
    "BG37_871", "BG37_886", "BG24_003", "BG26_148", "BG28_595", "BG31_301", "BG32_892", "BG33_888",
    "BG34_175", "BG34_694", "BG35_152", "BG37_006", "BG37_013", "BG37_022", "BG37_023", "BG37_033",
    "BG37_034", "BG37_035", "BG37_052", "BG37_318", "BG37_323", "BG37_324", "BG37_514", "BG37_883",
    "BGS_121", "BG31_871", "BG33_826", "BG33_893", "BG35_431", "BG37_011", "BG37_173", "BG37_178",
    "BG37_328", "BG37_888",
    "BG20_100", "BG22_202", "BG22_403", "BG23_000", "BG23_002", "BG23_009", "BG23_357", "BG24_018",
    "BG24_715", "BG25_001", "BG25_011", "BG25_034", "BG26_135", "BG26_146", "BG26_147", "BG26_152",
    "BG26_505", "BG26_524", "BG26_525", "BG26_814", "BG26_ICC_901", "BG27_000", "BG27_514", "BG28_303",
    "BG28_550", "BG28_582", "BG30_121", "BG30_123", "BG31_148", "BG31_149", "BG31_320", "BG31_326",
    "BG31_327", "BG31_330", "BG31_815", "BG31_816", "BG31_818", "BG31_920", "BG31_924", "BG32_231",
    "BG32_235", "BG32_236", "BG32_237", "BG32_340", "BG32_821", "BG32_835", "BG32_837", "BG32_860",
    "BG33_319", "BG33_825", "BG33_830", "BG34_145", "BG34_170", "BG34_500", "BG34_684", "BG34_865",
    "BG35_123", "BG35_150", "BG35_341", "BG35_882", "BG35_883", "BG36_098", "BG36_099", "BG36_100",
    "BG36_110", "BG36_112", "BG36_114", "BG36_115", "BG36_180", "BG36_181", "BG36_201", "BG36_240",
    "BG36_300", "BG36_308", "BG36_311", "BG36_312", "BG36_320", "BG36_330", "BG36_332", "BG36_341",
    "BG36_342", "BG36_343", "BG36_345", "BG36_346", "BG36_354", "BG36_356", "BG36_360", "BG36_366",
    "BG36_369", "BG36_370", "BG36_503", "BG36_508", "BG36_511", "BG36_520", "BG36_621", "BG36_700",
    "BG36_701", "BG36_763", "BG36_764", "BGDUO31_201", "BGDUO31_202", "BGDUO31_205", "BGDUO31_209",
    "BGDUO33_140", "BGDUO_100", "BGDUO_104", "BGDUO_107", "BGDUO_108", "BGDUO_109", "BGDUO_114", "BGDUO_115",
    "BGDUO_118", "BGDUO_119", "BGDUO_120", "BGDUO_121", "BGS_020", "BGS_034", "BGS_115", "BGS_116", "BGS_119",
    "BGS_123", "BGS_131", "BG_BOT_911", "BG_DEEP_015", "BG_LOE_077",
];

/// Données imprimées d'un serviteur (pour les invocations).
#[derive(Clone, Debug)]
pub struct CardBase {
    pub atk: i32,
    pub hp: i32,
    pub tier: i32,
    pub races: u16,
    pub flags: u32,
}

const F_TAUNT: u32 = 1;
const F_DS: u32 = 2;
const F_REBORN: u32 = 4;
const F_VENOM: u32 = 8;
const F_POISON: u32 = 16;
const F_WINDFURY: u32 = 32;
const F_DR: u32 = 64;
const F_RALLY: u32 = 128;
const F_POOL: u32 = 256;
const F_STEALTH: u32 = 512;
const F_MEGA_WF: u32 = 1024;
/// Serviteur exclusif au mode Duo (absent du pool en solo)
pub const F_DUO: u32 = 2048;
const F_RESILIENT: u32 = 4096;

pub struct Effects {
    protos: HashMap<String, Minion>,
    table: HashMap<&'static str, Fx>,
    pub golden_to_base: HashMap<String, String>,
    pub cards: HashMap<String, CardBase>,
    sdn: HashMap<&'static str, [i32; 4]>,
    /// Serviteurs du pool à râle d'agonie (pour Ghastcoiler)
    dr_pool: Vec<String>,
    /// Effets de combat lus dans le texte des cartes non codées
    texts: HashMap<String, crate::bg::cardtext::CombatText>,
    /// Cartes dont le texte n'agit qu'en taverne : sans effet en combat
    shop_only: std::collections::HashSet<String>,
}

impl Default for Effects {
    fn default() -> Self {
        Self::new()
    }
}

impl Effects {
    pub fn new() -> Self {
        let mut fx = Effects {
            protos: HashMap::new(),
            table: TABLE.iter().copied().chain(NO_COMBAT_EFFECT.iter().map(|id| (*id, Neutral))).collect(),
            golden_to_base: defaults::GOLDEN.iter().map(|(g, b)| (g.to_string(), b.to_string())).collect(),
            cards: HashMap::new(),
            sdn: defaults::SDN.iter().copied().collect(),
            dr_pool: Vec::new(),
            texts: HashMap::new(),
            shop_only: Default::default(),
        };
        for (id, atk, hp, tier, races, flags) in defaults::MINIONS {
            let races = super::engine::race_bits(&races.split(',').collect::<Vec<_>>());
            fx.cards.insert(id.to_string(), CardBase { atk: *atk, hp: *hp, tier: *tier, races, flags: *flags });
            if flags & F_POOL != 0 && flags & F_DR != 0 {
                fx.dr_pool.push(id.to_string());
            }
        }
        fx.dr_pool.sort();
        fx.build_protos();
        fx
    }

    /// Lit dans les textes l'effet de combat des cartes que le simulateur ne connaît pas
    /// (râle d'agonie, début du combat : invocations, stats, dégâts).
    pub fn load_texts<'t>(&mut self, cards: impl Iterator<Item = (&'t str, &'t str)>) {
        let mut texts = HashMap::new();
        let mut shop_only = std::collections::HashSet::new();
        for (id, text) in cards {
            if self.table.contains_key(id) || self.golden_to_base.contains_key(id) {
                continue;
            }
            if let Some(t) = crate::bg::cardtext::parse_combat(text, self.sdn_of(id)) {
                texts.insert(id.to_string(), t);
            } else if !text.is_empty() && !crate::bg::cardtext::combat_relevant(text) {
                shop_only.insert(id.to_string());
            }
        }
        self.texts = texts;
        self.shop_only = shop_only;
        self.build_protos();
    }

    /// Effet de combat lu dans le texte d'une carte (version normale).
    pub fn combat_text(&self, id: &str) -> Option<&crate::bg::cardtext::CombatText> {
        self.texts.get(self.base_id(id))
    }

    /// Prépare une fois pour toutes un exemplaire de chaque carte (invocations rapides).
    fn build_protos(&mut self) {
        let ids: Vec<String> = self.cards.keys().cloned().collect();
        let protos = ids.iter().map(|id| (id.clone(), self.make_uncached(id))).collect();
        self.protos = protos;
    }

    /// Copie préparée d'un camp (évite de refaire les recherches à chaque combat).
    pub fn prepare_side(&self, s: &Side) -> Side {
        let prep = |m: &Minion| if m.prepared { m.clone() } else { self.prepare(m.clone()) };
        Side {
            board: s.board.iter().map(prep).collect(),
            hand: s.hand.iter().map(prep).collect(),
            relay: s.relay.as_ref().map(|r| Box::new(self.prepare_side(r))),
            ..s.clone()
        }
    }

    pub fn base_id<'b>(&'b self, id: &'b str) -> &'b str {
        if let Some(b) = self.golden_to_base.get(id) {
            return b;
        }
        id.strip_suffix("_G").unwrap_or(id)
    }

    pub fn fx_of(&self, id: &str) -> Fx {
        let base = self.base_id(id);
        match self.table.get(base) {
            Some(f) => *f,
            None if self.texts.contains_key(base) => Text,
            None if self.shop_only.contains(base) => Neutral,
            None => Unknown,
        }
    }

    pub fn is_golden_id(&self, id: &str) -> bool {
        id.ends_with("_G") || id.starts_with("TB_BaconUps") || self.golden_to_base.contains_key(id)
    }

    pub fn sdn_of(&self, id: &str) -> [i32; 4] {
        self.sdn.get(id).copied().unwrap_or([0; 4])
    }

    /// Serviteur aléatoire du pool d'un niveau donné.
    pub fn random_pool_minion(&self, tier: i32, rng: &mut rand::rngs::SmallRng) -> Option<String> {
        let ids: Vec<&String> = self.cards.iter().filter(|(_, c)| c.flags & F_POOL != 0 && c.tier == tier).map(|(id, _)| id).collect();
        use rand::seq::SliceRandom;
        ids.choose(rng).map(|s| s.to_string())
    }

    /// Serviteur aléatoire du pool d'un type, jusqu'à un niveau donné.
    pub fn random_pool_race(&self, races: u16, max_tier: i32, rng: &mut rand::rngs::SmallRng) -> Option<String> {
        use rand::seq::SliceRandom;
        let mut ids: Vec<&String> = self.cards.iter().filter(|(_, c)| c.flags & F_POOL != 0 && c.tier <= max_tier && c.races & races != 0).map(|(id, _)| id).collect();
        ids.sort();
        ids.choose(rng).map(|s| s.to_string())
    }

    /// Serviteurs du pool solo (cartes normales, jetons et dorées exclus).
    pub fn pool_minions(&self) -> impl Iterator<Item = (&str, &CardBase)> {
        self.cards
            .iter()
            .filter(|(id, c)| c.flags & F_POOL != 0 && c.flags & F_DUO == 0 && !id.starts_with("BGDUO") && !self.golden_to_base.contains_key(*id))
            .map(|(id, c)| (id.as_str(), c))
    }

    /// Serviteurs chronodistordus (taverne distordue) d'un niveau : 3 pour la mineure, 5 pour la majeure.
    pub fn timewarped(&self, tier: i32) -> Vec<String> {
        let mut v: Vec<String> = self
            .cards
            .iter()
            .filter(|(id, c)| (id.contains("_Giant_") || id.contains("PreMadeChamp")) && c.tier == tier && c.atk + c.hp > 0 && !self.golden_to_base.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        v.sort();
        v
    }

    pub fn has_cleave(&self, id: &str) -> bool {
        self.fx_of(id) == BladeCollector
    }

    /// Vrai si la carte a un effet pris en compte en combat (ou n'en a pas besoin).
    pub fn is_modeled(&self, id: &str) -> bool {
        self.fx_of(id) != Unknown
    }

    /// Pouvoir héroïque : `Some(true)` simulé, `Some(false)` sans effet en combat, `None` inconnu.
    pub fn hero_power_modeled(&self, id: &str) -> Option<bool> {
        match hero_fx(id) {
            HeroFx::Unknown => None,
            HeroFx::Neutral => Some(false),
            _ => Some(true),
        }
    }

    /// Complète un serviteur : effet, valeurs par défaut, mots-clés liés à l'effet.
    pub fn prepare(&self, mut m: Minion) -> Minion {
        m.prepared = true;
        m.fx = self.fx_of(&m.card_id);
        if m.sdn == [0; 4] {
            if let Some(v) = self.sdn.get(&*m.card_id) {
                m.sdn = *v;
            }
        }
        let flags = self.cards.get(&*m.card_id).map_or(0, |c| c.flags);
        m.has_dr = flags & F_DR != 0 || is_deathrattle(m.fx) || self.combat_text(&m.card_id).is_some_and(|t| t.when == crate::bg::cardtext::When::Deathrattle);
        m.rally = m.rally || flags & F_RALLY != 0 || is_rally(m.fx);
        if m.fx == BladeCollector {
            m.cleave = true;
        }
        if m.fx == RelentlessDeflector {
            m.taunt = m.divine_shield;
        }
        if m.fx == StalwartKodo && m.uses == 0 {
            m.uses = if m.sdn[0] > 0 { m.sdn[0] } else { 3 };
        }
        if m.windfury == 0 {
            m.windfury = 1;
        }
        m
    }

    /// Serviteur neuf d'après les données de la carte.
    pub fn make(&self, id: &str) -> Minion {
        match self.protos.get(id) {
            Some(m) => m.clone(),
            None => self.make_uncached(id),
        }
    }

    fn make_uncached(&self, id: &str) -> Minion {
        let mut m = Minion::new(id, 0, 0);
        if let Some(c) = self.cards.get(id) {
            m.atk = c.atk;
            m.hp = c.hp;
            m.tier = c.tier;
            m.races = c.races;
            m.taunt = c.flags & F_TAUNT != 0;
            m.divine_shield = c.flags & F_DS != 0;
            m.reborn = c.flags & F_REBORN != 0;
            m.venomous = c.flags & F_VENOM != 0;
            m.poisonous = c.flags & F_POISON != 0;
            m.stealth = c.flags & F_STEALTH != 0;
            m.resilient = c.flags & F_RESILIENT != 0;
            m.windfury = if c.flags & F_MEGA_WF != 0 {
                4
            } else if c.flags & F_WINDFURY != 0 {
                2
            } else {
                1
            };
        }
        m.golden = self.is_golden_id(id);
        self.prepare(m)
    }

    fn token(&self, id: &str, atk: i32, hp: i32) -> Minion {
        let mut m = self.make(id);
        m.atk = atk;
        m.hp = hp;
        m
    }

    /// Données de la base de cartes (prioritaires sur les données embarquées).
    pub fn load_cards(&mut self, golden_to_base: &HashMap<String, String>, cards: impl Iterator<Item = (String, CardBase)>) {
        for (g, b) in golden_to_base {
            self.golden_to_base.insert(g.clone(), b.clone());
        }
        for (id, mut c) in cards {
            // HearthstoneJSON ne marque pas les exclusivités Duo : on garde celles des données du
            // jeu, ainsi que l'appartenance au pool si la base téléchargée l'omet.
            c.flags |= self.cards.get(&id).map_or(0, |o| o.flags & (F_DUO | F_POOL));
            self.cards.insert(id, c);
        }
        self.build_protos();
    }
}

fn is_deathrattle(fx: Fx) -> bool {
    matches!(
        fx,
        HarmlessBonehead
            | CadaverCaretaker
            | CordPuller
            | BuzzingVermin
            | TurquoiseSkitterer
            | UnderrotSpawn
            | ScarletSkull
            | Mummifier
            | HandlessForsaken
            | TastyLobster
            | Leeroy
            | EternalSummoner
            | ShowyCyclist
            | ShipMasterEudora
            | SewerLord
            | SewerRat
            | Ghastcoiler
            | Goldrinn
            | TimewarpedGoldrinn
            | Nadina
            | Plaguerunner
            | SanguineChampion
            | StitchedSalvager
            | Manasaber
            | AutoAssembler
            | UnderrotInfestor
            | Ucha
            | ThreeLilQuilboar
            | LandUpheaver
            | RavagingScorpid
    )
}

fn is_rally(fx: Fx) -> bool {
    matches!(
        fx,
        MonstrousMacaw
            | GlimGuardian
            | TuskedCamper
            | FlitteringBat
            | Bonker
            | SindoreiStraightShot
            | HeroicUnderdog
            | HoardingHyena
            | WolfPup
            | SanguineRefiner
            | RazorfenVineweaver
            | BileSpitter
            | LastOneStanding
            | CrimsonVindicator
            | ObsidianRavager
            | JailbirdJuggernaut
            | HeroicBroodmother
    )
}

/// Valeur {i} d'un serviteur, avec repli si elle vaut 0.
fn v(m: &Minion, i: usize, fallback: i32) -> i32 {
    if m.sdn[i] != 0 {
        m.sdn[i]
    } else {
        fallback
    }
}

/// Serviteurs vivants à effet actif d'un camp, copiés sur la pile (pas d'allocation).
pub struct Snap {
    items: [(u32, Fx); 8],
    len: usize,
}

impl IntoIterator for Snap {
    type Item = (u32, Fx);
    type IntoIter = std::iter::Take<std::array::IntoIter<(u32, Fx), 8>>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(self.len)
    }
}

fn snapshot(c: &Combat, side: usize) -> Snap {
    let mut s = Snap { items: [(0, Unknown); 8], len: 0 };
    for m in c.boards[side].iter() {
        if m.alive() && !matches!(m.fx, Unknown | Neutral | Beetle) && s.len < 8 {
            s.items[s.len] = (m.uid, m.fx);
            s.len += 1;
        }
    }
    s
}

/// Types présents sur un board (sans « ALL »).
fn present_races(c: &Combat, side: usize) -> Vec<&'static str> {
    let bits = c.boards[side].iter().fold(0u16, |a, m| a | m.races);
    super::engine::RACES.iter().enumerate().filter(|(i, r)| bits & (1 << i) != 0 && **r != "ALL").map(|(_, r)| *r).collect()
}

/// Bénédiction de Goldrinn, `n` fois : les Bêtes ont +1/+1 pour la partie, y compris celles à venir.
fn goldrinn_blessing(c: &mut Combat, side: usize, n: i32) {
    c.sides[side].beast_aura.0 += n;
    c.sides[side].beast_aura.1 += n;
    buff_all(c, side, |x| x.is_race("BEAST"), n, n);
}

fn buff_all(c: &mut Combat, side: usize, f: impl Fn(&Minion) -> bool, atk: i32, hp: i32) {
    for uid in c.alive_where(side, f) {
        c.buff(side, uid, atk, hp);
    }
}

fn pos_right_of(c: &Combat, side: usize, uid: u32) -> usize {
    c.idx(side, uid).map_or(c.boards[side].len(), |i| i + 1)
}

// =============================================================================
// Début du combat
// =============================================================================

pub fn start_of_combat(c: &mut Combat, first: usize) {
    for side in [first, 1 - first] {
        // Cartes de la main
        let hand: Vec<Minion> = c.sides[side].hand.clone();
        for h in hand.iter().filter(|h| h.fx == FlightyScout) {
            let mut copy = c.fx.make(&h.card_id);
            copy.atk = h.atk * h.g();
            copy.hp = h.hp * h.g();
            let end = c.boards[side].len();
            c.summon(side, copy, end);
        }
        for (uid, fx) in snapshot(c, side) {
            let Some(m) = c.get(side, uid).cloned() else { continue };
            if !m.alive() {
                continue;
            }
            match fx {
                DiremuckForager => {
                    for _ in 0..m.g() {
                        let best = c.sides[side]
                            .hand
                            .iter()
                            .enumerate()
                            .filter(|(_, h)| h.is_race("MURLOC"))
                            .max_by_key(|(_, h)| h.atk)
                            .map(|(i, _)| i);
                        if let Some(i) = best {
                            let h = c.sides[side].hand.remove(i);
                            let pos = pos_right_of(c, side, uid);
                            c.summon(side, h, pos);
                        }
                    }
                }
                CostumeEnthusiast => {
                    let best = c.sides[side].hand.iter().map(|h| h.atk).max().unwrap_or(0);
                    c.buff(side, uid, best * m.g(), 0);
                }
                ChoralMrrrglr => {
                    let (a, h) = c.sides[side].hand.iter().fold((0, 0), |(a, h), x| (a + x.atk, h + x.hp));
                    c.buff(side, uid, a * m.g(), h * m.g());
                }
                AmberGuardian => {
                    let (a, h) = (v(&m, 0, 2), v(&m, 1, 2));
                    let mut cands = c.alive_where(side, |x| x.is_race("DRAGON") && x.uid != uid);
                    use rand::seq::SliceRandom;
                    cands.shuffle(c.rng);
                    for t in cands.into_iter().take(m.g() as usize) {
                        c.buff(side, t, a, h);
                        c.give_divine_shield(side, t);
                    }
                }
                HummingBird => {
                    let k = m.g();
                    c.sides[side].beast_aura.0 += k;
                    buff_all(c, side, |x| x.is_race("BEAST"), k, 0);
                }
                ElectricSynthesizer => {
                    let k = m.g();
                    buff_all(c, side, |x| x.is_race("DRAGON") && x.uid != uid, k, k);
                }
                BoomInABox => {
                    let dmg = v(&m, 0, 3);
                    for _ in 0..m.g() {
                        for s in [side, 1 - side] {
                            for t in c.alive_where(s, |x| x.uid != uid) {
                                c.damage(Some((side, uid)), s, t, dmg);
                            }
                        }
                    }
                }
                RunicArcanist => {
                    let ring = c.fx.sdn.get("BG28_168").copied().unwrap_or([1, 1, 0, 0]);
                    for _ in 0..(2 * m.g()) {
                        buff_all(c, side, |_| true, ring[0], ring[1]);
                    }
                }
                Hopebringer => buff_all(c, side, |_| true, v(&m, 0, 4), v(&m, 1, 3)),
                FireforgedEvoker => buff_all(c, side, |x| x.is_race("DRAGON"), v(&m, 0, 2 * m.g()), v(&m, 1, 2 * m.g())),
                UltravioletAscendant => {
                    buff_all(c, side, |x| x.is_race("ELEMENTAL") && x.uid != uid, v(&m, 0, 1), v(&m, 1, 1))
                }
                HeroicBroodmother => {
                    for _ in 0..m.g() {
                        if c.get(side, uid).is_some_and(|x| x.alive()) && !c.boards[1 - side].is_empty() {
                            c.attack(side, uid, None);
                        }
                    }
                }
                StitchedSalvager => {
                    let Some(i) = c.idx(side, uid) else { continue };
                    let mut victims = Vec::new();
                    if i > 0 {
                        victims.push(c.boards[side][i - 1].uid);
                    }
                    if m.golden && i + 1 < c.boards[side].len() {
                        victims.push(c.boards[side][i + 1].uid);
                    }
                    for vu in victims {
                        if let Some(vm) = c.get(side, vu).cloned() {
                            if vm.fx != StitchedSalvager {
                                if let Some(s) = c.get_mut(side, uid) {
                                    s.stash.push(vm);
                                }
                            }
                            c.destroy(side, vu);
                        }
                    }
                }
                Text => {
                    let pos = c.idx(side, uid).unwrap_or(0);
                    text_effect(c, side, &m, pos + 1, crate::bg::cardtext::When::StartOfCombat);
                }
                _ => {}
            }
        }
    }
}

/// Donne des stats à la Divinité : à son sceau tant qu'elle dort, à elle-même une fois réveillée.
pub fn buff_deity(c: &mut Combat, side: usize, atk: i32, hp: i32) {
    if c.sides[side].deity_awake {
        let id = c.boards[side].iter().find(|m| super::engine::is_deity(&m.card_id) && m.alive()).map(|m| m.uid);
        if let Some(id) = id {
            c.buff(side, id, atk, hp);
        }
    } else if let Some(d) = c.sides[side].deity.as_mut() {
        d.atk += atk;
        d.hp += hp;
    }
}

/// Conceptrice de prototypes : un automate ancestral dès qu'il y a de la place (une fois par combat).
pub fn minions_when_space(c: &mut Combat) {
    for side in 0..2 {
        if c.boards[side].is_empty() {
            continue;
        }
        let designers: Vec<(u32, bool)> = c.boards[side].iter().filter(|m| m.fx == PrototypeDesigner && m.uses == 0 && m.alive()).map(|m| (m.uid, m.golden)).collect();
        for (uid, golden) in designers {
            if c.boards[side].len() >= super::engine::MAX_BOARD {
                break;
            }
            if let Some(x) = c.get_mut(side, uid) {
                x.uses = 1;
            }
            let bot = c.fx.make(if golden { "BG_TTN_401_G" } else { "BG_TTN_401" });
            let pos = pos_right_of(c, side, uid);
            c.summon(side, bot, pos);
        }
    }
}

/// Un allié a perdu son Bouclier divin.
pub fn on_shield_lost(c: &mut Combat, side: usize) {
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned() else { continue };
        if fx == HammerAce && f.uses == 0 && f.alive() {
            if let Some(x) = c.get_mut(side, uid) {
                x.uses = 1;
            }
            buff_all(c, side, |_| true, v(&f, 0, 2), v(&f, 1, 2));
        }
    }
}

/// Un serviteur est attaqué.
pub fn on_attacked(c: &mut Combat, side: usize, uid: u32) {
    let Some(m) = c.get(side, uid).cloned() else { return };
    if m.fx == DefenseMechanism {
        let mut others: Vec<u32> = c.boards[side].iter().filter(|x| x.uid != uid && x.alive() && !x.divine_shield).map(|x| x.uid).collect();
        for _ in 0..m.g() {
            if others.is_empty() {
                break;
            }
            let i = rand::Rng::gen_range(&mut *c.rng, 0..others.len());
            let t = others.swap_remove(i);
            c.give_divine_shield(side, t);
        }
    }
}

// =============================================================================
// Attaques
// =============================================================================

/// Ralliement : déclenché quand ce serviteur attaque, avant les dégâts.
pub fn rally(c: &mut Combat, side: usize, a: u32, t: u32) {
    let Some(m) = c.get(side, a).cloned() else { return };
    let enemy = 1 - side;
    if m.fx == MonstrousMacaw {
        // Râle d'agonie le plus à gauche (sauf le sien), une fois (deux si doré)
        let left = c.boards[side].iter().enumerate().find(|(_, x)| x.alive() && x.has_dr && x.uid != a).map(|(i, x)| (i, x.clone()));
        if let Some((i, dr)) = left {
            for _ in 0..m.g() {
                deathrattle(c, side, &dr, i + 1);
            }
        }
        return;
    }
    match m.fx {
        GlimGuardian => c.buff(side, a, v(&m, 0, 1), 0),
        TuskedCamper => c.play_gems(side, a, m.g()),
        FlitteringBat => {
            let (at, hp) = (v(&m, 0, 1), v(&m, 1, 1));
            for _ in 0..m.g() {
                let pos = pos_right_of(c, side, a);
                let bat = c.fx.token("BG36_200t", at, hp);
                c.summon(side, bat, pos);
            }
        }
        Bonker => {
            let n = if m.golden { v(&m, 0, 2) } else { 1 };
            for u in c.alive_where(side, |x| x.uid != a) {
                c.play_gems(side, u, n);
            }
        }
        SindoreiStraightShot => {
            if let Some(x) = c.get_mut(enemy, t) {
                x.reborn = false;
                x.taunt = false;
            }
        }
        HeroicUnderdog => {
            let ta = c.get(enemy, t).map_or(0, |x| x.atk);
            c.buff(side, a, ta * m.g(), 0);
        }
        HoardingHyena => {
            let id = if m.golden { "BG36_202_G" } else { "BG36_202" };
            let lobster = c.fx.make(id);
            let pos = pos_right_of(c, side, a);
            c.summon(side, lobster, pos);
        }
        WolfPup => buff_all(c, side, |x| x.uid != a, v(&m, 0, 4), v(&m, 1, 1)),
        SanguineRefiner => {
            c.sides[side].gem.0 += v(&m, 0, 1);
            c.sides[side].gem.1 += v(&m, 1, 1);
        }
        RazorfenVineweaver => c.play_gems(side, a, v(&m, 0, 1)),
        BileSpitter => {
            use rand::seq::SliceRandom;
            let mut cands = c.alive_where(side, |x| x.is_race("MURLOC") && x.uid != a && !x.venomous);
            cands.shuffle(c.rng);
            for u in cands.into_iter().take(m.g() as usize) {
                if let Some(x) = c.get_mut(side, u) {
                    x.venomous = true;
                }
            }
        }
        LastOneStanding => {
            for _ in 0..m.g() {
                let races: Vec<&'static str> = present_races(c, side);
                for r in races {
                    if let Some(u) = c.random_where(side, |x| x.is_race(r)) {
                        c.buff(side, u, v(&m, 0, 1), v(&m, 1, 1));
                    }
                }
            }
        }
        CrimsonVindicator => {
            let b = c.fx.sdn.get("BG36_246").copied().unwrap_or([3, 2, 0, 0]);
            for _ in 0..m.g() {
                buff_all(c, side, |_| true, b[0], b[1]);
                buff_all(c, side, |x| x.is_race("DRAGON"), b[0], b[1]);
                buff_all(c, side, |x| x.divine_shield, b[0], b[1]);
            }
        }
        ObsidianRavager => {
            let dmg = m.atk;
            let Some(i) = c.idx(enemy, t) else { return };
            let mut victims = vec![t];
            let left = (i > 0).then(|| c.boards[enemy][i - 1].uid);
            let right = c.boards[enemy].get(i + 1).map(|x| x.uid);
            if m.golden {
                victims.extend(left.into_iter().chain(right));
            } else {
                let adj: Vec<u32> = left.into_iter().chain(right).collect();
                use rand::seq::SliceRandom;
                if let Some(x) = adj.choose(c.rng) {
                    victims.push(*x);
                }
            }
            for u in victims {
                c.damage(Some((side, a)), enemy, u, dmg);
            }
        }
        JailbirdJuggernaut => {
            let mut golem = Minion::new("BG36_333_golem", m.atk * m.g(), m.hp * m.g());
            golem.tier = 1;
            let pos = pos_right_of(c, side, a);
            if let Some(g) = c.summon(side, golem, pos) {
                c.attack(side, g, Some(t));
            }
        }
        HeroicBroodmother => c.give_divine_shield(side, a),
        _ => {}
    }
}

/// « Quand un allié attaque » (avant les dégâts).
pub fn on_friendly_attack(c: &mut Combat, side: usize, a: u32, _t: u32) {
    let Some(att) = c.get(side, a).cloned() else { return };
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned() else { continue };
        match fx {
            ProdigiousTusker if uid != a => c.play_gems(side, a, f.g()),
            RoaringRecruiter if uid != a && att.is_race("DRAGON") => c.buff(side, a, v(&f, 0, 2), v(&f, 1, 2)),
            CageGnawer if att.is_race("BEAST") => buff_all(c, side, |x| x.is_race("BEAST"), v(&f, 0, 1), v(&f, 1, 1)),
            TimewarpedCageGnawer if uid != a && att.is_race("BEAST") => goldrinn_blessing(c, side, f.g()),
            BloodsnoutWarlord if att.is_race("QUILBOAR") => {
                for u in c.alive(side) {
                    c.play_gems(side, u, v(&f, 0, 1));
                }
            }
            _ => {}
        }
    }
}

/// Après une attaque (dégâts et morts résolus).
pub fn after_attack(c: &mut Combat, side: usize, a: u32, killed: bool, excess: i32, t_pos: Option<usize>) {
    let enemy = 1 - side;
    let att = c.get(side, a).cloned();
    if let Some(m) = att.as_ref().filter(|m| m.alive()) {
        match m.fx {
            WildfireElemental if killed && excess > 0 => {
                if let Some(p) = t_pos {
                    let left = (p > 0).then(|| c.boards[enemy].get(p - 1).map(|x| x.uid)).flatten();
                    let right = c.boards[enemy].get(p).map(|x| x.uid);
                    let adj: Vec<u32> = left.into_iter().chain(right).collect();
                    let targets: Vec<u32> = if m.golden {
                        adj
                    } else {
                        use rand::seq::SliceRandom;
                        adj.choose(c.rng).copied().into_iter().collect()
                    };
                    for u in targets {
                        c.damage(Some((side, a)), enemy, u, excess);
                    }
                }
            }
            Devolitionist => {
                let target = c.boards[enemy].iter().filter(|x| x.alive()).max_by_key(|x| x.hp).map(|x| x.uid);
                if let Some(u) = target {
                    c.damage(Some((side, a)), enemy, u, m.atk * m.g());
                }
            }
            _ => {}
        }
    }
    let was_rally = att.as_ref().is_some_and(|m| m.rally);
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned() else { continue };
        match fx {
            RavagingScorpid => {
                let (ba, bh) = (v(&f, 2, 1), v(&f, 3, 1));
                c.sides[side].beetle_bonus.0 += ba;
                c.sides[side].beetle_bonus.1 += bh;
                buff_all(c, side, |x| x.fx == Beetle, ba, bh);
            }
            Deathstrider if was_rally => {
                let left = c.boards[side].iter().find(|x| x.alive() && x.has_dr).cloned();
                if let Some(d) = left {
                    let pos = c.idx(side, d.uid).map_or(0, |i| i + 1);
                    for _ in 0..f.g() {
                        deathrattle(c, side, &d, pos);
                    }
                }
            }
            _ => {}
        }
    }
}

// =============================================================================
// Morts
// =============================================================================

pub fn on_friendly_death(c: &mut Combat, side: usize, dead: &Minion) {
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned() else { continue };
        match fx {
            RotHideGnoll => c.buff(side, uid, f.g(), 0),
            TimewarpedHyena if uid != dead.uid && dead.is_race("BEAST") => c.buff(side, uid, v(&f, 0, 2), v(&f, 1, 3)),
            EternalKnight if dead.fx == EternalKnight => c.buff(side, uid, f.g(), f.g()),
            _ => {}
        }
        // Vengeance
        let need = match fx {
            RelentlessDeflector => v(&f, 0, 3),
            EternalTycoon => v(&f, 0, 5),
            RuthlessOverseer => v(&f, 0, 3),
            VindictivePreacher => v(&f, 0, 3),
            // Mission : « Encore {0} » morts alliées, une seule fois
            CryptStalker if f.uses == 0 => v(&f, 0, 4),
            _ => continue,
        };
        let Some(m) = c.get_mut(side, uid) else { continue };
        m.avenge += 1;
        if m.avenge < need {
            continue;
        }
        m.avenge = 0;
        match fx {
            RelentlessDeflector => c.give_divine_shield(side, uid),
            RuthlessOverseer => {
                let target = c.boards[1 - side].iter().filter(|x| x.alive()).max_by_key(|x| x.hp).map(|x| x.uid);
                if let Some(t) = target {
                    c.damage(Some((side, uid)), 1 - side, t, f.atk);
                }
            }
            VindictivePreacher => buff_deity(c, side, v(&f, 1, 2) * f.g(), v(&f, 2, 2) * f.g()),
            CryptStalker => {
                let a = v(&f, 1, 1);
                c.sides[side].undead_atk += a;
                buff_all(c, side, |x| x.is_race("UNDEAD"), a, 0);
                if let Some(x) = c.get_mut(side, uid) {
                    x.uses = 1;
                }
            }
            EternalTycoon => {
                let id = if f.golden { "BG25_008_G" } else { "BG25_008" };
                let knight = c.fx.make(id);
                let pos = pos_right_of(c, side, uid);
                if let Some(k) = c.summon(side, knight, pos) {
                    if !c.boards[1 - side].is_empty() {
                        c.attack(side, k, None);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Déclenchements supplémentaires des râles d'agonie (Titus Rivendare).
pub fn extra_deathrattles(c: &Combat, side: usize) -> i32 {
    c.boards[side].iter().filter(|m| m.alive() && m.fx == Titus).map(|m| m.g()).max().unwrap_or(0)
}

/// Râle d'agonie. Renvoie vrai si le serviteur en avait un.
pub fn deathrattle(c: &mut Combat, side: usize, m: &Minion, pos: usize) -> bool {
    // Râles d'agonie conférés (Cauchemar chronodistordu)
    let mut given = false;
    for s in m.stash.iter().filter(|s| s.card_id.starts_with("BG37_Giant_822")) {
        let x = c.fx.make(&s.card_id);
        c.summon(side, x, pos);
        given = true;
    }
    // Invocation de terre (Bru'kan) : un Élémentaire 1/1
    for _ in m.stash.iter().filter(|s| &*s.card_id == "BG22_HERO_001p_t1et") {
        summon_n(c, side, pos, "BG22_HERO_001p_t1et", 1, 1, 1);
        given = true;
    }
    own_deathrattle(c, side, m, pos) || given
}

fn own_deathrattle(c: &mut Combat, side: usize, m: &Minion, pos: usize) -> bool {
    let g = m.g();
    match m.fx {
        HarmlessBonehead => summon_n(c, side, pos, "BG_ICC_026t", 1, 1, 2 * g),
        FloatingSacrifice => buff_deity(c, side, v(m, 0, 2) * g, v(m, 1, 1) * g),
        // Rejeton de N'Zoth chronodistordu : ses meilleures stats vont à la Divinité
        TimewarpedNzothSpawn => {
            let (sa, sh) = c.sides[side].start.iter().find(|(u, _, _)| *u == m.uid).map_or((m.atk, 1), |(_, a, h)| (*a, *h));
            buff_deity(c, side, m.atk.max(sa) * g, sh.max(1) * g);
        }
        // Basse-branchie chronodistordu : le serviteur de la main aux PV les plus élevés arrive
        // avec Bouclier divin (la main adverse est inconnue)
        // Goule chronodistordue : déclenche le râle d'un voisin (pas d'une autre goule)
        TimewarpedGhoul => {
            for _ in 0..g {
                let near: Vec<(usize, Minion)> = [pos.checked_sub(1), Some(pos)]
                    .into_iter()
                    .flatten()
                    .filter_map(|i| c.boards[side].get(i).map(|x| (i, x.clone())))
                    .filter(|(_, x)| x.alive() && x.has_dr && x.fx != TimewarpedGhoul)
                    .collect();
                let Some((i, n)) = near.choose(c.rng).cloned() else { break };
                own_deathrattle(c, side, &n, i + 1);
            }
        }
        // Réplicateur chronodistordu : défausse les 2 cartes les plus à droite de la main
        TimewarpedReplicator => {
            let h = &mut c.sides[side].hand;
            if h.len() >= 2 {
                h.truncate(h.len() - 2);
                let x = c.fx.make(&m.card_id);
                c.summon(side, x, pos);
            }
        }
        TimewarpedBassgill => {
            for k in 0..g as usize {
                let best = c.sides[side].hand.iter().enumerate().max_by_key(|(_, h)| h.hp).map(|(i, _)| i);
                let Some(i) = best else { break };
                let mut h = c.sides[side].hand.remove(i);
                h.divine_shield = true;
                c.summon(side, h, pos + k);
            }
        }
        // Cauchemar chronodistordu : un autre Mort-vivant allié gagne « Râle d'agonie : invoque
        // un cauchemar chronodistordu » (marqueur dans sa réserve)
        TimewarpedNightmare => {
            let undead: Vec<u32> = c.boards[side].iter().filter(|x| x.alive() && x.uid != m.uid && x.is_race("UNDEAD")).map(|x| x.uid).collect();
            if !undead.is_empty() {
                let t = undead[rand::Rng::gen_range(&mut *c.rng, 0..undead.len())];
                let id = if m.golden { "BG37_Giant_822_G" } else { "BG37_Giant_822" };
                if let Some(x) = c.get_mut(side, t) {
                    x.stash.push(Minion::new(id, 0, 0));
                }
            }
        }
        Manasaber => {
            for i in 0..2 * g {
                let mut t = c.fx.token("BG26_800t", 0, 1);
                t.taunt = true;
                c.summon(side, t, pos + i as usize);
            }
        }
        AutoAssembler => {
            let t = c.fx.make(if m.golden { "BG_TTN_401_G" } else { "BG_TTN_401" });
            c.summon(side, t, pos);
        }
        UnderrotInfestor => summon_n(c, side, pos, "BG37_051t", m.atk.max(1), 1, 2 * g),
        Ucha => summon_n(c, side, pos, "BG37_330t", v(m, 0, 2 * g), v(m, 1, 2 * g), 1),
        ThreeLilQuilboar => {
            for u in c.alive_where(side, |x| x.is_race("QUILBOAR")) {
                c.play_gems(side, u, 3 * g);
            }
        }
        LandUpheaver => {
            for _ in 0..g {
                buff_all(c, side, |x| x.is_race("ELEMENTAL"), v(m, 0, 2), v(m, 1, 2));
            }
        }
        CadaverCaretaker => summon_n(c, side, pos, "BG_ICC_026t", 1, 1, 3 * g),
        CordPuller => {
            let id = if m.golden { "TB_BaconUps_032t" } else { "BG_BOT_312t" };
            summon_n(c, side, pos, id, g, g, 1)
        }
        BuzzingVermin | RavagingScorpid => summon_n(c, side, pos, "BG28_603t", v(m, 0, 2), v(m, 1, 2), g),
        TurquoiseSkitterer => {
            let (ba, bh) = (v(m, 2, 1), v(m, 3, 1));
            c.sides[side].beetle_bonus.0 += ba;
            c.sides[side].beetle_bonus.1 += bh;
            buff_all(c, side, |x| x.fx == Beetle, ba, bh);
            summon_n(c, side, pos, "BG28_603t", v(m, 0, 2), v(m, 1, 2), g)
        }
        UnderrotSpawn => {
            summon_n(c, side, pos, "BGFYM_002t", 0, 2, g);
            buff_all(c, side, |_| true, v(m, 0, 1), 0);
        }
        ScarletSkull => {
            if let Some(u) = c.random_where(side, |x| x.is_race("UNDEAD")) {
                c.buff(side, u, g, 2 * g);
            }
        }
        Mummifier => {
            for _ in 0..g {
                if let Some(u) = c.random_where(side, |x| x.is_race("UNDEAD") && !x.reborn) {
                    if let Some(x) = c.get_mut(side, u) {
                        x.reborn = true;
                    }
                }
            }
        }
        HandlessForsaken => summon_n(c, side, pos, "BG25_010t", 2, 1, g),
        TastyLobster => {
            if let Some(u) = c.random_where(side, |x| x.is_race("BEAST")) {
                c.buff(side, u, v(m, 0, 2), v(m, 1, 1));
            }
        }
        Leeroy => {
            if let Some((s, i)) = m.killed_by.and_then(|u| c.find(u)) {
                let u = c.boards[s][i].uid;
                c.destroy(s, u);
            }
        }
        EternalSummoner => {
            let id = if m.golden { "BG25_008_G" } else { "BG25_008" };
            let k = c.fx.make(id);
            c.summon(side, k, pos);
        }
        ShowyCyclist => buff_all(c, side, |x| x.is_race("NAGA"), v(m, 1, 1), v(m, 3, 1)),
        ShipMasterEudora => {
            for _ in 0..g {
                buff_all(c, side, |_| true, v(m, 0, 1), v(m, 1, 1));
            }
        }
        SewerLord => {
            let id = if m.golden { "BG19_010_G" } else { "BG19_010" };
            for i in 0..2 {
                let rat = c.fx.make(id);
                c.summon(side, rat, pos + i);
            }
        }
        SewerRat => {
            let id = if m.golden { "BG19_010_Gt" } else { "BG19_010t" };
            let turtle = c.fx.make(id);
            c.summon(side, turtle, pos);
        }
        Ghastcoiler => {
            let n = v(m, 0, 2 * g);
            for i in 0..n {
                if c.fx.dr_pool.is_empty() {
                    break;
                }
                let k = rand::Rng::gen_range(&mut *c.rng, 0..c.fx.dr_pool.len());
                let id = c.fx.dr_pool[k].clone();
                let x = c.fx.make(&id);
                c.summon(side, x, pos + i as usize);
            }
        }
        TimewarpedGoldrinn => goldrinn_blessing(c, side, 2 * g),
        Goldrinn => {
            let (a, h) = (v(m, 0, 3), v(m, 1, 3));
            c.sides[side].beast_aura.0 += a;
            c.sides[side].beast_aura.1 += h;
            buff_all(c, side, |x| x.is_race("BEAST"), a, h);
        }
        Nadina => {
            use rand::seq::SliceRandom;
            let mut cands = c.alive_where(side, |x| x.is_race("DRAGON") && !x.divine_shield);
            cands.shuffle(c.rng);
            for u in cands.into_iter().take(3 * g as usize) {
                c.give_divine_shield(side, u);
            }
        }
        Plaguerunner => {
            let a = v(m, 0, 1);
            c.sides[side].undead_atk += a;
            buff_all(c, side, |x| x.is_race("UNDEAD"), a, 0);
        }
        SanguineChampion => {
            c.sides[side].gem.0 += v(m, 0, 1);
            c.sides[side].gem.1 += v(m, 1, 1);
        }
        StitchedSalvager => {
            for (i, copy) in m.stash.iter().enumerate() {
                let mut x = copy.clone();
                x.dead = false;
                c.summon(side, x, pos + i);
            }
        }
        Text => {
            if !text_effect(c, side, m, pos, crate::bg::cardtext::When::Deathrattle) {
                return m.has_dr;
            }
        }
        _ => return m.has_dr,
    }
    true
}

/// Effet de combat lu dans le texte d'une carte non codée.
fn text_effect(c: &mut Combat, side: usize, m: &Minion, pos: usize, when: crate::bg::cardtext::When) -> bool {
    use crate::bg::cardtext::Target;
    let Some(t) = c.fx.combat_text(&m.card_id).cloned().filter(|t| t.when == when) else { return false };
    let g = m.g();
    if let Some((n, a, h)) = t.summon {
        for i in 0..(n * g).max(0) {
            let token = if a > 0 {
                Some(c.fx.token(&format!("{}t", c.fx.base_id(&m.card_id)), a * g, h * g))
            } else if t.summon_race != 0 {
                let tier = c.sides[side].tier.clamp(1, 6);
                c.fx.random_pool_race(t.summon_race, tier, c.rng).map(|id| c.fx.make(&id))
            } else {
                c.fx.random_pool_minion(t.summon_tier.max(1), c.rng).map(|id| c.fx.make(&id))
            };
            if let Some(tok) = token {
                c.summon(side, tok, pos + i as usize);
            }
        }
    }
    if let Some((a, h, target)) = t.buff {
        let (a, h) = (a * g, h * g);
        match target {
            Target::All | Target::Shop => buff_all(c, side, |_| true, a, h),
            Target::Race(r) => buff_all(c, side, |x| x.races & (r | (1 << 11)) != 0, a, h),
            Target::Myself => {
                if let Some(me) = c.get(side, m.uid).filter(|x| x.alive()).map(|x| x.uid) {
                    c.buff(side, me, a, h);
                }
            }
            Target::One | Target::Adjacent => {
                for _ in 0..if target == Target::Adjacent { 2 } else { 1 } {
                    if let Some(u) = c.random_where(side, |x| x.alive()) {
                        c.buff(side, u, a, h);
                    }
                }
            }
        }
    }
    if let Some((dmg, all)) = t.damage {
        let foes = if all { c.alive(1 - side) } else { c.random_where(1 - side, |x| x.alive()).into_iter().collect() };
        for u in foes {
            c.damage(Some((side, m.uid)), 1 - side, u, dmg * g);
        }
    }
    true
}

fn summon_n(c: &mut Combat, side: usize, pos: usize, id: &str, atk: i32, hp: i32, n: i32) {
    for i in 0..n.max(0) {
        let t = c.fx.token(id, atk, hp);
        c.summon(side, t, pos + i as usize);
    }
}

/// Falling Sky Golem : +{0}/+{1} par râle d'agonie déclenché.
pub fn on_deathrattle_triggered(c: &mut Combat, side: usize) {
    for (uid, fx) in snapshot(c, side) {
        if fx == FallingSkyGolem {
            let f = c.get(side, uid).cloned().unwrap();
            c.buff(side, uid, v(&f, 0, 1), v(&f, 1, 1));
        }
    }
}

pub fn after_reborn(c: &mut Combat, side: usize, reborn: u32) {
    let ratk = c.get(side, reborn).map_or(0, |x| x.atk);
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned() else { continue };
        match fx {
            BarrierBanshee => {
                c.give_divine_shield(side, uid);
                c.buff(side, uid, v(&f, 0, 2), v(&f, 1, 2));
            }
            SnazzyPhantom => {
                let target = c.boards[side].iter().rev().find(|x| x.alive() && x.is_race("UNDEAD")).map(|x| x.uid);
                if let Some(u) = target {
                    let k = ratk * f.g();
                    c.buff(side, u, k, k);
                }
            }
            _ => {}
        }
    }
}

// =============================================================================
// Invocations, dégâts, stats
// =============================================================================

pub fn on_summon(c: &mut Combat, side: usize, s: u32) {
    hero_on_summon(c, side, s);
    let Some(new) = c.get(side, s).cloned() else { return };
    for (uid, fx) in snapshot(c, side) {
        if uid == s {
            continue;
        }
        let Some(f) = c.get(side, uid).cloned() else { continue };
        match fx {
            LurkingLeviathan if new.is_race("BEAST") => {
                let a = v(&f, 1, 1);
                c.buff(side, s, a, 0);
                if let Some(x) = c.get_mut(side, uid) {
                    x.sdn[1] = a + 1;
                }
            }
            FuriousAbomination => c.buff(side, s, 3 * f.g(), 3 * f.g()),
            DeflectOBot if new.is_race("MECHANICAL") => {
                c.buff(side, uid, v(&f, 0, 2), 0);
                c.give_divine_shield(side, uid);
            }
            CorruptedTormentor if new.is_race("ABERRATION") => c.buff(side, s, v(&f, 0, 1), 0),
            EmergingEyestalk if new.is_race("ABERRATION") && !super::engine::is_deity(&new.card_id) => {
                c.buff(side, uid, v(&f, 0, 1), v(&f, 1, 1));
                buff_deity(c, side, v(&f, 0, 1), v(&f, 1, 1));
            }
            StalwartKodo if f.uses > 0 => {
                let k = if f.golden { 3 } else { 2 };
                c.buff(side, s, f.atk * k, f.hp * k);
                if let Some(x) = c.get_mut(side, uid) {
                    x.uses -= 1;
                }
            }
            _ => {}
        }
    }
    // Banana Slamma en dernier : il double l'attaque finale
    for (uid, fx) in snapshot(c, side) {
        if fx == BananaSlamma && uid != s && new.is_race("BEAST") {
            let g = c.get(side, uid).map_or(1, |x| x.g());
            if let Some(x) = c.get_mut(side, s) {
                x.atk *= g + 1;
            }
        }
    }
}

/// Un serviteur a subi des dégâts (Bouclier divin non compris).
pub fn on_damage_taken(c: &mut Combat, side: usize, uid: u32) {
    let Some(m) = c.get(side, uid).cloned() else { return };
    // Grouillant chronodistordu : +1 ATQ aux Morts-vivants pour la partie
    if m.fx == TimewarpedCrawler {
        let a = m.g();
        c.sides[side].undead_atk += a;
        buff_all(c, side, |x| x.is_race("UNDEAD"), a, 0);
    }
}

pub fn on_damage_dealt(c: &mut Combat, side: usize, src: u32, _amount: i32) {
    let is_demon = c.get(side, src).is_some_and(|x| x.is_race("DEMON"));
    if !is_demon {
        return;
    }
    for (uid, fx) in snapshot(c, side) {
        if fx == DevoutHellcaller && uid != src {
            let f = c.get(side, uid).cloned().unwrap();
            c.buff(side, uid, v(&f, 0, 2), v(&f, 1, 2));
        }
    }
}

pub fn on_stats_changed(c: &mut Combat, side: usize, uid: u32) {
    let Some(m) = c.get_mut(side, uid) else { return };
    if m.fx == ScarletSurvivor && m.uses == 0 && m.atk >= v(m, 0, 5) {
        m.uses = 1;
        m.divine_shield = true;
    }
}

pub fn on_shield_changed(m: &mut Minion) {
    if m.fx == RelentlessDeflector {
        m.taunt = m.divine_shield;
    }
}

pub fn on_gem_played(c: &mut Combat, side: usize, uid: u32) {
    let Some(m) = c.get(side, uid).cloned() else { return };
    if m.fx == GeomagusRoogug {
        if let Some(other) = c.random_where(side, |x| x.uid != uid) {
            c.play_gems(side, other, m.g());
        }
    }
}

// =============================================================================
// Pouvoirs héroïques
// =============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeroFx {
    #[default]
    Neutral,
    Unknown,
    Wingmen,
    AllWillBurn,
    SwattingInsects,
    WaxWarband,
    FragrantPhylactery,
    SproutItOut,
    FrostwolfFervor,
    StormpikeStrength,
    Tentacular,
    Broodmother,
    EmbraceYourRage,
    /// Bru'kan : l'élément du tour
    Earth,
    Fire,
    Water,
    Lightning,
}

/// Pouvoirs héroïques dont l'effet agit pendant le combat. Ceux qui ne sont pas listés n'agissent
/// qu'en taverne (leurs effets sont déjà visibles dans les stats du board), sauf ceux de
/// `HERO_POWERS_NOT_SIMULATED`, signalés comme non simulés.
pub fn hero_fx(id: &str) -> HeroFx {
    use HeroFx::*;
    match id {
        "TB_BaconShop_HP_069" => Wingmen,
        "TB_BaconShop_HP_061" => AllWillBurn,
        "TB_BaconShop_HP_086" => SwattingInsects,
        "TB_BaconShop_HP_037a" => WaxWarband,
        "BG20_HERO_282p" => FragrantPhylactery,
        "TB_BaconShop_HP_107" => SproutItOut,
        "BG22_HERO_002p" => FrostwolfFervor,
        "BG22_HERO_003p" => StormpikeStrength,
        "BG23_HERO_201p" => Tentacular,
        "BG22_HERO_305p" => Broodmother,
        "TB_BaconShop_HP_103" => EmbraceYourRage,
        "BG22_HERO_001p_t1" => Earth,
        "BG22_HERO_001p_t2" => Fire,
        "BG22_HERO_001p_t3" => Water,
        "BG22_HERO_001p_t4" => Lightning,
        _ if HERO_POWERS_NOT_SIMULATED.contains(&id) => Unknown,
        _ => Neutral,
    }
}

/// Pouvoirs à effet de combat pas encore simulés (choix faits en taverne qu'on ne voit pas dans le log).
const HERO_POWERS_NOT_SIMULATED: &[&str] = &[
    "BG22_HERO_000p_Alt", // Lock and Load : serviteur tiré sur l'ennemi
    "BG22_HERO_001p",     // Embrace the Elements : élément choisi
    "BG25_HERO_103p",     // Rapid Reanimation : serviteur choisi
    "TB_BaconShop_HP_105", // Avatar of N'Zoth : le poisson récupère les râles
    "BG21_HERO_030p",     // Pilot the Shredder
];

pub fn hero_start_of_combat(c: &mut Combat, first: usize) {
    for side in [first, 1 - first] {
        let sdn = c.sides[side].hp_sdn;
        match c.sides[side].hero {
            HeroFx::Wingmen => {
                let ends: Vec<u32> = {
                    let b = &c.boards[side];
                    let mut e: Vec<u32> = b.first().map(|m| m.uid).into_iter().chain(b.last().map(|m| m.uid)).collect();
                    e.dedup();
                    e
                };
                for u in ends {
                    c.buff(side, u, 2, 1);
                    if c.get(side, u).is_some_and(|m| m.alive()) && !c.boards[1 - side].is_empty() {
                        c.attack(side, u, None);
                    }
                }
            }
            HeroFx::AllWillBurn => {
                for s in 0..2 {
                    buff_all(c, s, |_| true, 2, 0);
                }
            }
            HeroFx::SwattingInsects => {
                if let Some(u) = c.boards[side].first().map(|m| m.uid) {
                    if let Some(m) = c.get_mut(side, u) {
                        m.windfury = m.windfury.max(2);
                        m.divine_shield = true;
                        m.taunt = true;
                    }
                }
            }
            HeroFx::WaxWarband => {
                let k = if sdn[2] > 0 { sdn[2] } else { 1 };
                for r in present_races(c, side) {
                    if let Some(u) = c.random_where(side, |x| x.is_race(r)) {
                        c.buff(side, u, k, k);
                    }
                }
            }
            HeroFx::FragrantPhylactery => {
                let low = c.boards[side].iter().filter(|m| m.alive()).min_by_key(|m| m.atk).map(|m| m.uid);
                if let Some(u) = low {
                    if let Some(m) = c.get_mut(side, u) {
                        m.has_dr = true;
                        m.stash.push(Minion::new("BG20_HERO_282p_marker", 0, 0));
                    }
                }
            }
            HeroFx::Earth => {
                let mut b = c.alive(side);
                b.shuffle(c.rng);
                for u in b.into_iter().take(4) {
                    if let Some(x) = c.get_mut(side, u) {
                        x.has_dr = true;
                        x.stash.push(Minion::new("BG22_HERO_001p_t1et", 0, 0));
                    }
                }
            }
            HeroFx::Fire => {
                if let Some(x) = c.boards[side].first_mut() {
                    x.atk *= 2;
                }
            }
            HeroFx::Water => {
                if let Some(x) = c.boards[side].last_mut() {
                    x.taunt = true;
                    x.divine_shield = true;
                    on_shield_changed(x);
                }
            }
            HeroFx::Lightning => {
                let mut b = c.alive(1 - side);
                b.shuffle(c.rng);
                for u in b.into_iter().take(5) {
                    c.damage(None, 1 - side, u, 1);
                }
            }
            HeroFx::EmbraceYourRage => {
                let tier = c.sides[side].tier;
                if let Some(id) = c.fx.random_pool_minion(tier, c.rng) {
                    let m = c.fx.make(&id);
                    let end = c.boards[side].len();
                    c.summon(side, m, end);
                }
            }
            _ => {}
        }
    }
}

/// Effets « quand vous avez de la place en combat » (une fois par combat).
pub fn hero_when_space(c: &mut Combat) {
    for side in 0..2 {
        let st = &c.sides[side];
        // Plateau vide : le combat est fini pour ce camp, on n'invoque plus rien.
        if st.space_done || c.boards[side].len() >= super::engine::MAX_BOARD || c.boards[side].is_empty() {
            continue;
        }
        let unlocked = st.turn == 0 || st.turn >= 7;
        let copy = match st.hero {
            HeroFx::FrostwolfFervor if unlocked => c.boards[side].iter().filter(|m| m.alive()).max_by_key(|m| m.atk).cloned(),
            HeroFx::StormpikeStrength if unlocked => c.boards[side].iter().filter(|m| m.alive()).max_by_key(|m| m.hp).cloned(),
            HeroFx::Tentacular => {
                let n = if st.hp_sdn[0] > 0 { st.hp_sdn[0] } else { 2 };
                let mut t = c.fx.make("BG23_HERO_201pt");
                t.atk = n;
                t.hp = n;
                t.taunt = true;
                Some(t)
            }
            _ => None,
        };
        if let Some(mut m) = copy {
            c.sides[side].space_done = true;
            m.dead = false;
            let end = c.boards[side].len();
            c.summon(side, m, end);
        }
    }
}

pub fn hero_on_friendly_death(c: &mut Combat, side: usize, dead: &Minion) {
    // Phylactère : le serviteur marqué donne ses stats aux autres
    if dead.stash.iter().any(|m| &*m.card_id == "BG20_HERO_282p_marker") {
        buff_all(c, side, |_| true, dead.atk, dead.hp.max(1));
    }
    if c.sides[side].hero == HeroFx::Broodmother {
        c.sides[side].hp_avenge += 1;
        if c.sides[side].hp_avenge >= 4 {
            c.sides[side].hp_avenge = 0;
            let n = c.sides[side].hp_sdn[0].max(1);
            c.sides[side].hp_sdn[0] += 1;
            let mut whelp = c.fx.make("BG22_HERO_305t");
            whelp.atk = n;
            whelp.hp = n;
            let end = c.boards[side].len();
            if let Some(w) = c.summon(side, whelp, end) {
                if !c.boards[1 - side].is_empty() {
                    c.attack(side, w, None);
                }
            }
        }
    }
}

/// Pousse-toi de là ! (Sprout It Out) : +1/+2 et Provocation aux serviteurs invoqués en combat.
pub fn hero_on_summon(c: &mut Combat, side: usize, uid: u32) {
    if c.sides[side].hero == HeroFx::SproutItOut {
        c.buff(side, uid, 1, 2);
        if let Some(m) = c.get_mut(side, uid) {
            m.taunt = true;
        }
    }
}

/// Une invocation impossible faute de place.
pub fn on_overflow(c: &mut Combat, side: usize) {
    for (uid, fx) in snapshot(c, side) {
        let Some(f) = c.get(side, uid).cloned().filter(|x| x.alive()) else { continue };
        match fx {
            CatacombCrasher => buff_all(c, side, |_| true, v(&f, 0, 1), v(&f, 1, 1)),
            SaroniteColossus => {
                let top = c.boards[side].iter().filter(|x| x.alive()).max_by_key(|x| x.hp).map(|x| x.uid);
                if let Some(t) = top {
                    c.buff(side, t, v(&f, 0, 2), v(&f, 1, 2));
                }
            }
            _ => {}
        }
    }
}
