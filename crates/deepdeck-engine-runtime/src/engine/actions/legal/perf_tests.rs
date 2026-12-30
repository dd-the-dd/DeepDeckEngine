//! Legal-priority performance boards: an Aluren/Acererak combo board, a
//! large modal-spell board (Kozilek's Command), a 21-permanent land board,
//! a Dune Bullies board of life-paying mana sources and a Volcanic Salvo
//! board of 92 target declarations. The golden digests pin the exact legal
//! action list (ids, order and payloads) so per-call caching can never
//! change a result; the benchmark, which runs only with
//! `DEEPDECK_PERF_BENCH=1`, times repeated calls.

#[path = "many_permanents_tests.rs"]
mod many_permanents_tests;
#[path = "recorded_board_tests.rs"]
mod recorded_board_tests;

use super::super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

pub(super) fn compiled(
    name: &str,
    type_line: &str,
    mana: &str,
    text: &str,
    pt: Option<&str>,
) -> CardDefinition {
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: pt.map(|value| value.split('/').next().unwrap().to_string()),
        toughness: pt.map(|value| value.split('/').nth(1).unwrap().to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (!mana.is_empty()).then(|| mana.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

pub(super) fn empty_engine() -> GameEngine {
    empty_engine_for(2)
}

fn empty_engine_for(players: usize) -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..players)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 20],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        1_439_127_443,
    )
    .unwrap();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine
}

pub(super) fn island() -> CardDefinition {
    compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)", None)
}
pub(super) fn mountain() -> CardDefinition {
    compiled(
        "Mountain",
        "Basic Land — Mountain",
        "",
        "({T}: Add {R}.)",
        None,
    )
}

/// Sultai Aluren (replay batch-110ba952385149ba, seed 1439127443): Aluren
/// and Omniscience out, Acererak loop pieces and interaction in hand.
pub(super) fn aluren_board() -> GameEngine {
    let mut engine = empty_engine();
    let tropical = compiled(
        "Tropical Island",
        "Land — Forest Island",
        "",
        "({T}: Add {G} or {U}.)",
        None,
    );
    let hedge = compiled(
        "Hedge Maze",
        "Land — Forest Island",
        "",
        "({T}: Add {G} or {U}.)\nThis land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
        None,
    );
    let forest = compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)", None);
    let tomb = compiled(
        "Ancient Tomb",
        "Land",
        "",
        "{T}: Add {C}{C}. This land deals 2 damage to you.",
        None,
    );
    let petal = compiled(
        "Lotus Petal",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );
    let aluren = compiled(
        "Aluren",
        "Enchantment",
        "{2}{G}{G}",
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        None,
    );
    let omniscience = compiled(
        "Omniscience",
        "Enchantment",
        "{7}{U}{U}{U}",
        "You may cast spells from your hand without paying their mana costs.",
        None,
    );
    let acererak = compiled(
        "Acererak the Archlich",
        "Legendary Creature — Zombie Wizard",
        "{2}{B}",
        "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature of their choice.",
        Some("5/5"),
    );
    let atraxa = compiled(
        "Atraxa, Grand Unifier",
        "Legendary Creature — Phyrexian Angel",
        "{3}{G}{W}{U}{B}",
        "Flying, vigilance, deathtouch, lifelink\nWhen Atraxa enters, reveal the top ten cards of your library. For each card type, you may put a card of that type from among the revealed cards into your hand. Put the rest on the bottom of your library in a random order.",
        Some("7/7"),
    );
    let force = compiled(
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
        None,
    );
    let brainstorm = compiled(
        "Brainstorm",
        "Instant",
        "{U}",
        "Draw three cards, then put two cards from your hand on top of your library in any order.",
        None,
    );
    let show = compiled(
        "Show and Tell",
        "Sorcery",
        "{2}{U}",
        "Each player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield.",
        None,
    );
    let misty = compiled(
        "Misty Rainforest",
        "Land",
        "",
        "{T}, Pay 1 life, Sacrifice this land: Search your library for a Forest or Island card, put it onto the battlefield, then shuffle.",
        None,
    );
    let torpor = compiled(
        "Torpor Orb",
        "Artifact",
        "{2}",
        "Creatures entering don't cause abilities to trigger.",
        None,
    );
    let hero = compiled(
        "Heartfire Hero",
        "Creature — Mouse Soldier",
        "{R}",
        "Valiant — Whenever this creature becomes the target of a spell or ability you control for the first time each turn, put a +1/+1 counter on it.\nWhen this creature dies, it deals damage equal to its power to each opponent.",
        Some("1/1"),
    );
    let mut serial = 100;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    let battlefield = [
        &aluren,
        &omniscience,
        &tropical,
        &tropical,
        &hedge,
        &forest,
        &tomb,
        &petal,
        &misty,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect::<Vec<_>>();
    let hand = [
        &acererak,
        &atraxa,
        &force,
        &brainstorm,
        &show,
        &force,
        &island(),
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect::<Vec<_>>();
    let opponent = [&mountain(), &mountain(), &mountain(), &torpor, &hero]
        .into_iter()
        .map(|definition| put(definition, "player-1"))
        .collect::<Vec<_>>();
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = hand;
    engine.state.players[1].battlefield = opponent;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Kozilek's Command with many lands, creatures and graveyard cards: the
/// modal declaration space is large (the live log showed 108 declarations).
pub(super) fn modal_board() -> GameEngine {
    let mut engine = empty_engine();
    let command = compiled(
        "Kozilek's Command",
        "Kindred Instant — Eldrazi",
        "{X}{C}{U}",
        "Choose two —\n• Target player creates a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this creature: Add {C}.\"\n• Target player scries X, then draws a card.\n• Exile target creature with mana value X or less.\n• Exile up to two target cards from graveyards.",
        None,
    );
    let wastes = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let bear = compiled(
        "Grizzly Bears",
        "Creature — Bear",
        "{1}{G}",
        "",
        Some("2/2"),
    );
    let hero = compiled(
        "Heartfire Hero",
        "Creature — Mouse Soldier",
        "{R}",
        "Valiant — Whenever this creature becomes the target of a spell or ability you control for the first time each turn, put a +1/+1 counter on it.\nWhen this creature dies, it deals damage equal to its power to each opponent.",
        Some("1/1"),
    );
    let mut serial = 200;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    let mut battlefield = Vec::new();
    for _ in 0..3 {
        battlefield.push(put(&wastes, "player-0"));
        battlefield.push(put(&island(), "player-0"));
    }
    battlefield.push(put(&bear, "player-0"));
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = vec![put(&command, "player-0")];
    engine.state.players[0].graveyard = vec![put(&bear, "player-0"), put(&island(), "player-0")];
    engine.state.players[1].battlefield = vec![
        put(&mountain(), "player-1"),
        put(&mountain(), "player-1"),
        put(&hero, "player-1"),
        put(&bear, "player-1"),
    ];
    engine.state.players[1].graveyard = vec![put(&hero, "player-1"), put(&mountain(), "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Mono-Green Lands against Death and Taxes late in a long game (the
/// benchmark log showed 15-44 s per legal-priority call): 21 permanents,
/// three Ancient Tombs (which force the ordered payment search), Thespian's
/// Stage, Dark Depths, Maze of Ith, Wastelands, Mox Diamond and Sphere of
/// Resistance, facing Thalia's tax.
pub(super) fn land_board() -> GameEngine {
    let mut engine = empty_engine();
    let land = |name: &str, text: &str| compiled(name, "Land", "", text, None);
    let legendary_land = |name: &str, text: &str| compiled(name, "Legendary Land", "", text, None);
    let tomb = land(
        "Ancient Tomb",
        "{T}: Add {C}{C}. This land deals 2 damage to you.",
    );
    let stage = land(
        "Thespian's Stage",
        "{T}: Add {C}.\n{2}, {T}: This land becomes a copy of target land, except it has this ability.",
    );
    let depths = compiled(
        "Dark Depths",
        "Legendary Snow Land",
        "",
        "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
        None,
    );
    let maze = land(
        "Maze of Ith",
        "{T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
    );
    let wasteland = land(
        "Wasteland",
        "{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target nonbasic land.",
    );
    let quarter = land(
        "Ghost Quarter",
        "{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target land. Its controller may search their library for a basic land card, put it onto the battlefield, then shuffle.",
    );
    let yavimaya = legendary_land(
        "Yavimaya, Cradle of Growth",
        "Each land is a Forest in addition to its other land types.",
    );
    let boseiju = legendary_land(
        "Boseiju, Who Endures",
        "{T}: Add {G}.\nChannel — {1}{G}, Discard this card: Destroy target artifact, enchantment, or nonbasic land an opponent controls. That player may search their library for a land card with a basic land type, put it onto the battlefield, then shuffle. This ability costs {1} less to activate for each legendary creature you control.",
    );
    let karakas = legendary_land(
        "Karakas",
        "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
    );
    let otawara = legendary_land(
        "Otawara, Soaring City",
        "{T}: Add {U}.\nChannel — {3}{U}, Discard this card: Return target artifact, creature, enchantment, or planeswalker to its owner's hand. This ability costs {1} less to activate for each legendary creature you control.",
    );
    let forest = compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)", None);
    let mox = compiled(
        "Mox Diamond",
        "Artifact",
        "{0}",
        "If this artifact would enter, you may discard a land card instead. If you do, put this artifact onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add one mana of any color.",
        None,
    );
    let exploration = compiled(
        "Exploration",
        "Enchantment",
        "{G}",
        "You may play an additional land on each of your turns.",
        None,
    );
    let sphere = compiled(
        "Sphere of Resistance",
        "Artifact",
        "{2}",
        "Spells cost {1} more to cast.",
        None,
    );
    let skateboard = compiled(
        "Skateboard",
        "Artifact — Equipment",
        "{1}",
        "When this Equipment enters, tap target permanent.\nEquipped creature gets +1/+0 and has haste.\nEquip {1} ({1}: Attach to target creature you control. Equip only as a sorcery.)",
        None,
    );
    let rotation = compiled(
        "Crop Rotation",
        "Instant",
        "{G}",
        "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle.",
        None,
    );
    let loam = compiled(
        "Life from the Loam",
        "Sorcery",
        "{1}{G}",
        "Return up to three target land cards from your graveyard to your hand.\nDredge 3 (If you would draw a card, you may mill three cards instead. If you do, return this card from your graveyard to your hand.)",
        None,
    );
    let rumble = compiled(
        "Malevolent Rumble",
        "Sorcery",
        "{1}{G}",
        "Reveal the top four cards of your library. You may put a permanent card from among them into your hand. Put the rest into your graveyard. Create a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this token: Add {C}.\"",
        None,
    );
    let thalia = compiled(
        "Thalia, Guardian of Thraben",
        "Legendary Creature — Human Soldier",
        "{1}{W}",
        "First strike\nNoncreature spells cost {1} more to cast.",
        Some("2/1"),
    );
    let plains = compiled("Plains", "Basic Land — Plains", "", "({T}: Add {W}.)", None);
    let scrubland = compiled(
        "Scrubland",
        "Land — Plains Swamp",
        "",
        "({T}: Add {W} or {B}.)",
        None,
    );
    let flats = land(
        "Marsh Flats",
        "{T}, Pay 1 life, Sacrifice this land: Search your library for a Plains or Swamp card, put it onto the battlefield, then shuffle.",
    );
    let mut serial = 300;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    let battlefield = [
        &tomb,
        &tomb,
        &stage,
        &stage,
        &depths,
        &maze,
        &wasteland,
        &wasteland,
        &quarter,
        &yavimaya,
        &boseiju,
        &karakas,
        &otawara,
        &forest,
        &forest,
        &mox,
        &exploration,
        &sphere,
        &sphere,
        &skateboard,
        &tomb,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect::<Vec<_>>();
    let hand = [&rotation, &loam, &rumble, &boseiju, &wasteland]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect::<Vec<_>>();
    let graveyard = [&wasteland, &quarter, &forest, &loam]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect::<Vec<_>>();
    let opponent = [
        &thalia, &plains, &plains, &plains, &karakas, &scrubland, &wasteland, &flats,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-1"))
    .collect::<Vec<_>>();
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = hand;
    engine.state.players[0].graveyard = graveyard;
    engine.state.players[1].battlefield = opponent;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Dune Bullies (benchmark game that failed with "ordered mana payment
/// search exceeded its projection budget"): Thalia taxes The Great Henge to
/// {8}{G}{G}, and four Mana Confluences, Ancient Tomb, City of Traitors and
/// Lotus Petal make at most nine mana. Life-paying producers kept the search
/// from proving the cost unpayable, so it ran out of budget.
pub(super) fn confluence_board() -> GameEngine {
    let mut engine = empty_engine();
    let confluence = compiled(
        "Mana Confluence",
        "Land",
        "",
        "{T}, Pay 1 life: Add one mana of any color.",
        None,
    );
    let tomb = compiled(
        "Ancient Tomb",
        "Land",
        "",
        "{T}: Add {C}{C}. This land deals 2 damage to you.",
        None,
    );
    let city = compiled(
        "City of Traitors",
        "Land",
        "",
        "When you play another land, sacrifice City of Traitors.\n{T}: Add {C}{C}.",
        None,
    );
    let petal = compiled(
        "Lotus Petal",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );
    let henge = compiled(
        "The Great Henge",
        "Legendary Artifact",
        "{7}{G}{G}",
        "This spell costs {X} less to cast, where X is the greatest power among creatures you control.\n{T}: Add {G}{G}. You gain 2 life.\nWhenever a nontoken creature you control enters, put a +1/+1 counter on it and draw a card.",
        None,
    );
    let thalia = compiled(
        "Thalia, Guardian of Thraben",
        "Legendary Creature — Human Soldier",
        "{1}{W}",
        "First strike\nNoncreature spells cost {1} more to cast.",
        Some("2/1"),
    );
    let mut serial = 500;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    engine.state.players[0].battlefield = [
        &confluence,
        &confluence,
        &confluence,
        &confluence,
        &tomb,
        &city,
        &petal,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect();
    engine.state.players[0].hand = vec![put(&henge, "player-0")];
    engine.state.players[1].battlefield = vec![put(&thalia, "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// The Dune Bullies board without The Great Henge.
pub(super) fn confluence_lands_board() -> GameEngine {
    let mut engine = confluence_board();
    engine.state.players[0].hand.clear();
    engine
}

/// Mono-red Blazing Scamp against Final Lands (replay seed 20261212, turn
/// 13): Volcanic Salvo costs {8}{R}{R} beside two 1-power creatures, the
/// board makes six mana, and eleven Zombies give the spell 67 target
/// declarations that each asked for the same unpayable payment.
pub(super) fn salvo_board() -> GameEngine {
    let mut engine = empty_engine();
    let leyline = compiled(
        "Leyline of Resonance",
        "Enchantment",
        "{2}{R}{R}",
        "If this card is in your opening hand, you may begin the game with it on the battlefield.
Whenever you cast an instant or sorcery spell that targets only a single creature you control, copy that spell. You may choose new targets for the copy.",
        None,
    );
    let charger = compiled(
        "Fireblade Charger",
        "Creature — Goblin Warrior",
        "{R}",
        "As long as this creature is equipped, it has haste.
When this creature dies, it deals damage equal to its power to any target.",
        Some("1/1"),
    );
    let scamp = compiled(
        "Cacophony Scamp",
        "Creature — Phyrexian Goblin Warrior",
        "{R}",
        "Whenever this creature deals combat damage to a player, you may sacrifice it. If you do, proliferate. (Choose any number of permanents and/or players, then give each another counter of each kind already there.)
When this creature dies, it deals damage equal to its power to any target.",
        Some("1/1"),
    );
    let needle = compiled(
        "Sandstone Needle",
        "Land",
        "",
        "This land enters tapped with two depletion counters on it.
{T}, Remove a depletion counter from this land: Add {R}{R}. If there are no depletion counters on this land, sacrifice it.",
        None,
    );
    let petal = compiled(
        "Lotus Petal",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );
    let flare = compiled(
        "Flare of Duplication",
        "Instant",
        "{1}{R}{R}",
        "You may sacrifice a nontoken red creature rather than pay this spell's mana cost.
Copy target instant or sorcery spell. You may choose new targets for the copy.",
        None,
    );
    let salvo = compiled(
        "Volcanic Salvo",
        "Sorcery",
        "{10}{R}{R}",
        "This spell costs {X} less to cast, where X is the total power of creatures you control.
Volcanic Salvo deals 6 damage to each of up to two target creatures and/or planeswalkers.",
        None,
    );
    let zombie = compiled("Zombie", "Creature — Zombie", "", "", Some("2/2"));
    let mountain = mountain();
    let mut serial = 700;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        let mut card = card_instance(owner, definition, serial);
        card.summoning_sick = false;
        card
    };
    let mut battlefield = [
        &leyline, &mountain, &charger, &mountain, &scamp, &needle, &petal, &mountain,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect::<Vec<_>>();
    battlefield[5].counters.insert("depletion".to_string(), 2);
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = vec![put(&flare, "player-0"), put(&salvo, "player-0")];
    engine.state.players[1].battlefield = (0..11).map(|_| put(&zombie, "player-1")).collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Dimir Cloudpost against Jund Darklight Hogaak (replay
/// batch-61d75d6de1b54781-0001, turn 7): five mana permanents, two of
/// them `{1}, {T}` filters, and the real Kozilek's Command (`{X}{C}{C}`,
/// "up to X target cards from graveyards") beside eight graveyard cards.
/// The live engine logged 6.8-10 s per legal-priority call here.
pub(super) fn cloudpost_board() -> GameEngine {
    let mut engine = empty_engine();
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let glimmerpost = land(
        "Glimmerpost",
        "Land — Locus",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
    );
    let springs = land(
        "Soporific Springs",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {U}.",
    );
    let nexus = land(
        "Planar Nexus",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    let boulder = compiled(
        "Giant's Boulder",
        "Artifact",
        "{1}",
        "When this artifact enters, scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)\n{1}, {T}: Add one mana of any color.\n{7}, {T}, Sacrifice this artifact: Destroy target permanent.",
        None,
    );
    let karn = compiled(
        "Karn, the Great Creator",
        "Legendary Planeswalker — Karn",
        "{4}",
        "Activated abilities of artifacts your opponents control can't be activated.\n+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.\n−2: You may reveal an artifact card you own from outside the game or choose a face-up artifact card you own in exile. Put that card into your hand.",
        None,
    );
    let command = compiled(
        "Kozilek's Command",
        "Kindred Instant — Eldrazi",
        "{X}{C}{C}",
        "Choose two —\n• Target player creates X 0/1 colorless Eldrazi Spawn creature tokens with \"Sacrifice this token: Add {C}.\"\n• Target player scries X, then draws a card.\n• Exile target creature with mana value X or less.\n• Exile up to X target cards from graveyards.",
        None,
    );
    let force = compiled(
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
        None,
    );
    let dual = |name: &str, types: &str, text: &str| land(name, types, text);
    let theater = dual(
        "Raucous Theater",
        "Land — Swamp Mountain",
        "({T}: Add {B} or {R}.)\nThis land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
    );
    let bayou = dual("Bayou", "Land — Swamp Forest", "({T}: Add {B} or {G}.)");
    let badlands = dual(
        "Badlands",
        "Land — Swamp Mountain",
        "({T}: Add {B} or {R}.)",
    );
    let zombie = compiled("Zombie", "Token Creature — Zombie", "", "", Some("2/2"));
    let catacombs = land(
        "Verdant Catacombs",
        "Land",
        "{T}, Pay 1 life, Sacrifice this land: Search your library for a Swamp or Forest card, put it onto the battlefield, then shuffle.",
    );
    let supplier = compiled(
        "Stitcher's Supplier",
        "Creature — Zombie",
        "{B}",
        "When this creature enters or dies, mill three cards. (Put the top three cards of your library into your graveyard.)",
        Some("1/1"),
    );
    let bridge = compiled(
        "Bridge from Below",
        "Enchantment",
        "{B}{B}{B}",
        "Whenever a nontoken creature is put into your graveyard from the battlefield, if this card is in your graveyard, create a 2/2 black Zombie creature token.\nWhen a creature is put into an opponent's graveyard from the battlefield, if this card is in your graveyard, exile this card.",
        None,
    );
    let vengevine = compiled(
        "Vengevine",
        "Creature — Elemental",
        "{2}{G}{G}",
        "Haste\nWhenever you cast a spell, if it's the second creature spell you cast this turn, you may return this card from your graveyard to the battlefield.",
        Some("4/3"),
    );
    let manipulator = compiled(
        "Dark Matter Manipulator",
        "Creature — Human Warlock",
        "{B}",
        "When this creature enters, mill three cards.\nThis creature gets +2/+0 for every seven cards in your graveyard.",
        Some("1/2"),
    );
    let hogaak = compiled(
        "Hogaak, Arisen Necropolis",
        "Legendary Creature — Avatar",
        "{5}{B/G}{B/G}",
        "You can't spend mana to cast this spell.\nConvoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that creature's color. Each card you exile from your graveyard pays for {1}.)\nYou may cast this card from your graveyard.\nTrample",
        Some("8/8"),
    );
    let phoenix = compiled(
        "Darklight Phoenix",
        "Creature — Phoenix",
        "{3}{B}",
        "Flying, haste\nAt the beginning of combat on your turn, if two or more creatures died this turn, return this card from your graveyard to the battlefield.",
        Some("3/2"),
    );
    let mut serial = 900;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        let mut card = card_instance(owner, definition, serial);
        card.summoning_sick = false;
        card
    };
    engine.state.turn_number = 7;
    engine.state.players[0].life = 14;
    engine.state.players[0].battlefield = [&glimmerpost, &boulder, &springs, &springs, &nexus]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect();
    engine.state.players[0].hand = vec![
        put(&karn, "player-0"),
        put(&karn, "player-0"),
        put(&command, "player-0"),
    ];
    engine.state.players[0].graveyard = vec![put(&force, "player-0")];
    engine.state.players[1].life = 18;
    let mut opponent = [&theater, &bayou, &badlands, &zombie]
        .into_iter()
        .map(|definition| put(definition, "player-1"))
        .collect::<Vec<_>>();
    opponent[0].tapped = true;
    engine.state.players[1].battlefield = opponent;
    engine.state.players[1].hand = vec![
        put(&hogaak, "player-1"),
        put(&hogaak, "player-1"),
        put(&phoenix, "player-1"),
    ];
    engine.state.players[1].graveyard = [
        &catacombs,
        &catacombs,
        &supplier,
        &bridge,
        &catacombs,
        &vengevine,
        &manipulator,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-1"))
    .collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// The same match later (replay batch-762d2824661b4561-0001, turn 9): three
/// `{1}, {T}` filters (Planar Nexus, two Giant's Boulders) beside two
/// colorless sources, with four- and two-mana cards in hand.
pub(super) fn filters_board() -> GameEngine {
    let mut engine = cloudpost_board();
    let ring = compiled(
        "The One Ring",
        "Legendary Artifact",
        "{4}",
        "Indestructible\nWhen The One Ring enters, if you cast it, you gain protection from everything until your next turn.\nAt the beginning of your upkeep, you lose 1 life for each burden counter on The One Ring.\n{T}: Put a burden counter on The One Ring, then draw a card for each burden counter on The One Ring.",
        None,
    );
    let flow = compiled(
        "Flow State",
        "Sorcery",
        "{1}{U}",
        "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. If there is an instant card and a sorcery card in your graveyard, instead put two of them into your hand and the rest on the bottom of your library in any order.",
        None,
    );
    let player = &mut engine.state.players[0];
    // Glimmerpost, Giant's Boulder, Springs, Springs, Planar Nexus: replace
    // the Springs with a second Boulder; Karn and Kozilek's Command become
    // The One Ring and Flow State.
    let boulder = player.battlefield[1].clone();
    let mut second = card_instance("player-0", &boulder.definition, 990);
    second.summoning_sick = false;
    player
        .battlefield
        .retain(|card| card.definition.name != "Soporific Springs");
    player.battlefield.push(second);
    let karn = player.hand[0].clone();
    player.hand = vec![
        karn.clone(),
        card_instance("player-0", &ring, 991),
        card_instance("player-0", &karn.definition, 992),
        card_instance("player-0", &flow, 993),
    ];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Dimir Cloudpost in the opponent's upkeep (replay
/// batch-d2a6c40c29b64d33-0001, frame 28, a turn later): Cloudpost and
/// Planar Nexus make Cloudpost tap for two, so Eldrazi Confluence
/// (`{2}{C}{C}`, choose three, modes may repeat) is castable at instant
/// speed with 774 target declarations. The live engine logged 19-48 s per
/// legal-priority call, at every step.
pub(super) fn eldrazi_confluence_board() -> GameEngine {
    let mut engine = empty_engine();
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let springs = land(
        "Soporific Springs",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {U}.",
    );
    let nexus = land(
        "Planar Nexus",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    let tower = land(
        "Urza's Tower",
        "Land — Urza's Tower",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
    );
    let cloudpost = land(
        "Cloudpost",
        "Land — Locus",
        "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
    );
    // Disruptor Flute's chosen name is not in the replay: a Flash artifact
    // keeps it a nonland permanent to exile.
    let flute = compiled("Disruptor Flute", "Artifact", "{2}", "Flash", None);
    let karn = compiled(
        "Karn, the Great Creator",
        "Legendary Planeswalker — Karn",
        "{4}",
        "Activated abilities of artifacts your opponents control can't be activated.\n+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.\n−2: You may reveal an artifact card you own from outside the game or choose a face-up artifact card you own in exile. Put that card into your hand.",
        None,
    );
    let confluence = compiled(
        "Eldrazi Confluence",
        "Instant",
        "{2}{C}{C}",
        "Choose three. You may choose the same mode more than once.\n• Target creature gets +3/-3 until end of turn.\n• Exile target nonland permanent, then return it to the battlefield tapped under its owner's control.\n• Create a 1/1 colorless Eldrazi Scion creature token with \"Sacrifice this token: Add {C}.\"",
        None,
    );
    let negation = compiled(
        "Force of Negation",
        "Instant",
        "{1}{U}{U}",
        "If it's not your turn, you may exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target noncreature spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
        None,
    );
    let force = compiled(
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
        None,
    );
    let dual = |name: &str, types: &str| land(name, types, "");
    let badlands = dual("Badlands", "Land — Swamp Mountain");
    let bayou = dual("Bayou", "Land — Swamp Forest");
    let theater = land(
        "Raucous Theater",
        "Land — Swamp Mountain",
        "This land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
    );
    let manipulator = compiled(
        "Dark Matter Manipulator",
        "Creature — Human Warlock",
        "{B}",
        "When this creature enters, mill three cards.\nThis creature gets +2/+0 for every seven cards in your graveyard.",
        Some("1/2"),
    );
    let bloodghast = compiled(
        "Bloodghast",
        "Creature — Vampire Spirit",
        "{B}{B}",
        "This creature can't block.\nThis creature has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return this card from your graveyard to the battlefield.",
        Some("2/1"),
    );
    let supplier = compiled(
        "Stitcher's Supplier",
        "Creature — Zombie",
        "{B}",
        "When this creature enters or dies, mill three cards. (Put the top three cards of your library into your graveyard.)",
        Some("1/1"),
    );
    let phoenix = compiled(
        "Darklight Phoenix",
        "Creature — Phoenix",
        "{3}{B}",
        "Flying, haste\nAt the beginning of combat on your turn, if two or more creatures died this turn, return this card from your graveyard to the battlefield.",
        Some("3/2"),
    );
    let mut serial = 1100;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        let mut card = card_instance(owner, definition, serial);
        card.summoning_sick = false;
        card
    };
    engine.state.turn_number = 10;
    engine.state.active_player = 1;
    engine.state.step = GameStep::Upkeep;
    engine.state.players[0].life = 11;
    engine.state.players[0].battlefield = [&springs, &nexus, &flute, &tower, &cloudpost]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect();
    engine.state.players[0].hand = [&karn, &confluence, &negation, &force]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect();
    engine.state.players[1].life = 19;
    engine.state.players[1].battlefield = [
        &badlands,
        &manipulator,
        &bayou,
        &bloodghast,
        &theater,
        &supplier,
        &badlands,
        &bloodghast,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-1"))
    .collect();
    engine.state.players[1].graveyard = vec![put(&phoenix, "player-1"), put(&phoenix, "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// The same match (replay batch-1cb9606f3a534ab1-0001, frame 99, turn 7):
/// Ugin, Eye of the Storms costs {7} beside two Giant's Boulder filters,
/// Petrified Hamlet and a tapped Cloudpost. The live engine spent 23.8 s
/// on its one payment search.
pub(super) fn ugin_board() -> GameEngine {
    let mut engine = empty_engine();
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let springs = land(
        "Soporific Springs",
        "Land",
        "As this land enters, you may pay 3 life. If you don't, it enters tapped.\n{T}: Add {U}.",
    );
    let boulder = compiled(
        "Giant's Boulder",
        "Artifact",
        "{1}",
        "When this artifact enters, scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)\n{1}, {T}: Add one mana of any color.\n{7}, {T}, Sacrifice this artifact: Destroy target permanent.",
        None,
    );
    let hamlet = land(
        "Petrified Hamlet",
        "Land",
        "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.",
    );
    let cloudpost = land(
        "Cloudpost",
        "Land — Locus",
        "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
    );
    let glimmerpost = land(
        "Glimmerpost",
        "Land — Locus",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
    );
    let nexus = land(
        "Planar Nexus",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    let ugin = compiled(
        "Ugin, Eye of the Storms",
        "Legendary Planeswalker — Ugin",
        "{7}",
        "When you cast this spell, exile up to one target permanent that's one or more colors.\nWhenever you cast a colorless spell, exile up to one target permanent that's one or more colors.\n+2: You gain 3 life and draw a card.\n0: Add {C}{C}{C}.\n−11: Search your library for any number of colorless nonland cards, exile them, then shuffle. Until end of turn, you may cast those cards without paying their mana costs.",
        None,
    );
    let force = compiled(
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
        None,
    );
    let flow = compiled(
        "Flow State",
        "Sorcery",
        "{1}{U}",
        "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. If there is an instant card and a sorcery card in your graveyard, instead put two of them into your hand and the rest on the bottom of your library in any order.",
        None,
    );
    let theater = land(
        "Raucous Theater",
        "Land — Swamp Mountain",
        "This land enters tapped.\nWhen this land enters, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
    );
    let badlands = land("Badlands", "Land — Swamp Mountain", "");
    let bayou = land("Bayou", "Land — Swamp Forest", "");
    let bloodghast = compiled(
        "Bloodghast",
        "Creature — Vampire Spirit",
        "{B}{B}",
        "This creature can't block.\nThis creature has haste as long as an opponent has 10 or less life.\nLandfall — Whenever a land you control enters, you may return this card from your graveyard to the battlefield.",
        Some("2/1"),
    );
    let manipulator = compiled(
        "Dark Matter Manipulator",
        "Creature — Human Warlock",
        "{B}",
        "When this creature enters, mill three cards.\nThis creature gets +2/+0 for every seven cards in your graveyard.",
        Some("1/2"),
    );
    let mut serial = 1300;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        let mut card = card_instance(owner, definition, serial);
        card.summoning_sick = false;
        card
    };
    engine.state.turn_number = 7;
    engine.state.players[0].life = 16;
    let mut battlefield = [&springs, &boulder, &island(), &boulder, &hamlet, &cloudpost]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect::<Vec<_>>();
    battlefield[5].tapped = true;
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand = [&glimmerpost, &ugin, &force, &nexus, &flow]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect();
    let mut opponent = [&badlands, &theater, &bayou, &bloodghast, &manipulator]
        .into_iter()
        .map(|definition| put(definition, "player-1"))
        .collect::<Vec<_>>();
    for card in &mut opponent[..3] {
        card.tapped = true;
    }
    engine.state.players[1].life = 18;
    engine.state.players[1].battlefield = opponent;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// A four-player Commander board (replay batch-1104445c68b046e7-0001,
/// frame 59, turn 21): Exotic Orchard, Sunken Hollow, Arcane Signet and
/// Glacial Fortress make four mana, so Reveillark, Final Parting and
/// Unburial Rites (five) are unpayable. The live engine spent 233 s in
/// their payment searches.
pub(super) fn commander_signet_board() -> GameEngine {
    let mut engine = empty_engine_for(4);
    let d_acererak_the_archlich = compiled(
        "Acererak the Archlich",
        "Legendary Creature — Zombie Wizard",
        "{2}{B}",
        "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature of their choice.",
        Some("5/5"),
    );
    let d_arcane_signet = compiled(
        "Arcane Signet",
        "Artifact",
        "{2}",
        "{T}: Add one mana of any color in your commander's color identity.",
        None,
    );
    let d_birds_of_paradise = compiled(
        "Birds of Paradise",
        "Creature — Bird",
        "{G}",
        "Flying\n{T}: Add one mana of any color.",
        Some("0/1"),
    );
    let d_breeding_pool = compiled(
        "Breeding Pool",
        "Land — Forest Island",
        "",
        "({T}: Add {G} or {U}.)\nAs this land enters, you may pay 2 life. If you don't, it enters tapped.",
        None,
    );
    let d_carrion_feeder = compiled(
        "Carrion Feeder",
        "Creature — Zombie",
        "{B}",
        "This creature can't block.\nSacrifice a creature: Put a +1/+1 counter on this creature.",
        Some("1/1"),
    );
    let d_emeria_the_sky_ruin = compiled(
        "Emeria, the Sky Ruin",
        "Land",
        "",
        "This land enters tapped.\nAt the beginning of your upkeep, if you control seven or more Plains, you may return target creature card from your graveyard to the battlefield.\n{T}: Add {W}.",
        None,
    );
    let d_exotic_orchard = compiled(
        "Exotic Orchard",
        "Land",
        "",
        "{T}: Add one mana of any color that a land an opponent controls could produce.",
        None,
    );
    let d_final_parting = compiled(
        "Final Parting",
        "Sorcery",
        "{3}{B}{B}",
        "Search your library for two cards. Put one into your hand and the other into your graveyard. Then shuffle.",
        None,
    );
    let d_forest = compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)", None);
    let d_glacial_fortress = compiled(
        "Glacial Fortress",
        "Land",
        "",
        "This land enters tapped unless you control a Plains or an Island.\n{T}: Add {W} or {U}.",
        None,
    );
    let d_island = compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)", None);
    let d_karmic_justice = compiled(
        "Karmic Justice",
        "Enchantment",
        "{2}{W}",
        "Whenever a spell or ability an opponent controls destroys a noncreature permanent you control, you may destroy target permanent that opponent controls.",
        None,
    );
    let d_lim_dul_s_vault = compiled(
        "Lim-Dûl's Vault",
        "Instant",
        "{U}{B}",
        "Look at the top five cards of your library. As many times as you choose, you may pay 1 life, put those cards on the bottom of your library in any order, then look at the top five cards of your library. Then shuffle and put the last cards you looked at this way on top in any order.",
        None,
    );
    let d_minas_tirith = compiled(
        "Minas Tirith",
        "Legendary Land",
        "",
        "Minas Tirith enters tapped unless you control a legendary creature.\n{T}: Add {W}.\n{1}{W}, {T}: Draw a card. Activate only if you attacked with two or more creatures this turn.",
        None,
    );
    let d_pearl_medallion = compiled(
        "Pearl Medallion",
        "Artifact",
        "{2}",
        "White spells you cast cost {1} less to cast.",
        None,
    );
    let d_plains = compiled("Plains", "Basic Land — Plains", "", "({T}: Add {W}.)", None);
    let d_reveillark = compiled(
        "Reveillark",
        "Creature — Elemental",
        "{4}{W}",
        "Flying\nWhen this creature leaves the battlefield, return up to two target creature cards with power 2 or less from your graveyard to the battlefield.\nEvoke {5}{W} (You may cast this spell for its evoke cost. If you do, it's sacrificed when it enters.)",
        Some("4/3"),
    );
    let d_sea_gate_wreckage = compiled(
        "Sea Gate Wreckage",
        "Land",
        "",
        "{T}: Add {C}. ({C} represents colorless mana.)\n{2}{C}, {T}: Draw a card. Activate only if you have no cards in hand.",
        None,
    );
    let d_sefris_of_the_hidden_ways = compiled(
        "Sefris of the Hidden Ways",
        "Legendary Creature — Human Wizard",
        "{W}{U}{B}",
        "Whenever one or more creature cards are put into your graveyard from anywhere, venture into the dungeon. This ability triggers only once each turn. (To venture into the dungeon, enter the first room or advance to the next room.)\nCreate Undead — Whenever you complete a dungeon, return target creature card from your graveyard to the battlefield.",
        Some("3/3"),
    );
    let d_shriekmaw = compiled(
        "Shriekmaw",
        "Creature — Elemental",
        "{4}{B}",
        "Fear (This creature can't be blocked except by artifact creatures and/or black creatures.)\nWhen this creature enters, destroy target nonartifact, nonblack creature.\nEvoke {1}{B} (You may cast this spell for its evoke cost. If you do, it's sacrificed when it enters.)",
        Some("2/2"),
    );
    let d_sunken_hollow = compiled(
        "Sunken Hollow",
        "Land — Island Swamp",
        "",
        "({T}: Add {U} or {B}.)\nThis land enters tapped unless you control two or more basic lands.",
        None,
    );
    let d_swamp = compiled("Swamp", "Basic Land — Swamp", "", "({T}: Add {B}.)", None);
    let d_unburial_rites = compiled(
        "Unburial Rites",
        "Sorcery",
        "{4}{B}",
        "Return target creature card from your graveyard to the battlefield.\nFlashback {3}{W} (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
        None,
    );
    let d_victimize = compiled(
        "Victimize",
        "Sorcery",
        "{2}{B}",
        "Choose two target creature cards in your graveyard. Sacrifice a creature. If you do, return the chosen cards to the battlefield tapped.",
        None,
    );
    let mut d_goblin = compiled(
        "Goblin Token",
        "Token Creature — Goblin",
        "",
        "",
        Some("1/1"),
    );
    d_goblin.is_token = true;
    let mut d_commander = d_sefris_of_the_hidden_ways.clone();
    d_commander.is_commander = true;
    d_commander
        .rules
        .push(deepdeck_engine_state::color_identity_marker([
            "W", "U", "B",
        ]));
    let mut serial = 1500;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        let mut card = card_instance(owner, definition, serial);
        card.summoning_sick = false;
        card
    };
    engine.state.turn_number = 21;
    engine.state.players[0].life = 37;
    engine.state.players[0].battlefield = [
        &d_exotic_orchard,
        &d_sunken_hollow,
        &d_arcane_signet,
        &d_goblin,
        &d_glacial_fortress,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect();
    engine.state.players[0].hand = [
        &d_victimize,
        &d_lim_dul_s_vault,
        &d_unburial_rites,
        &d_reveillark,
        &d_final_parting,
        &d_acererak_the_archlich,
        &d_swamp,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-0"))
    .collect();
    engine.state.players[0].graveyard = [&d_carrion_feeder, &d_shriekmaw]
        .into_iter()
        .map(|definition| put(definition, "player-0"))
        .collect();
    engine.state.players[0].command_zone = vec![put(&d_commander, "player-0")];
    let mut cards = [
        &d_plains,
        &d_sea_gate_wreckage,
        &d_plains,
        &d_plains,
        &d_emeria_the_sky_ruin,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-1"))
    .collect::<Vec<_>>();
    cards[4].tapped = true;
    engine.state.players[1].battlefield = cards;
    engine.state.players[1].life = 40;
    let mut cards = [
        &d_breeding_pool,
        &d_island,
        &d_plains,
        &d_birds_of_paradise,
        &d_forest,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-2"))
    .collect::<Vec<_>>();
    cards[0].tapped = true;
    cards[1].tapped = true;
    cards[2].tapped = true;
    cards[3].tapped = true;
    engine.state.players[2].battlefield = cards;
    engine.state.players[2].life = 41;
    let mut cards = [
        &d_plains,
        &d_plains,
        &d_pearl_medallion,
        &d_karmic_justice,
        &d_minas_tirith,
        &d_arcane_signet,
    ]
    .into_iter()
    .map(|definition| put(definition, "player-3"))
    .collect::<Vec<_>>();
    cards[0].tapped = true;
    cards[1].tapped = true;
    cards[4].tapped = true;
    engine.state.players[3].battlefield = cards;
    engine.state.players[3].life = 40;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn digest(actions: &[LegalAction]) -> (usize, String) {
    let text = serde_json::to_string(actions).unwrap();
    // FNV-1a: stable across toolchains, unlike `DefaultHasher`.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    (actions.len(), format!("{hash:016x}"))
}

// Digests recorded with the pre-optimization engine (commit a8dd974f); the
// land board's with d4f879fb. The confluence board failed there, and its
// digest equals the one d4f879fb gives the same board without The Great
// Henge. The salvo board's was recorded with ed949c28, the cloudpost and
// filters boards' with 6b80c0ab, the eldrazi_confluence board's with
// 9f17dabc (main after #168-#172, where Eldrazi Confluence became
// payable there), the ugin
// board's with e727b109, where its root bound did not apply (re-recorded
// when Petrified Hamlet's trigger and statics compiled: its mana ability is
// rule 3 instead of rule 1, the actions are otherwise identical), and the
// commander_signet board's before Glacial Fortress, Arcane Signet and
// Exotic Orchard joined that bound. The granted_mana and tower boards' were
// recorded before granted abilities, counted outputs and filters joined it.
// The cloudpost, filters and eldrazi_confluence boards' were re-recorded
// when Planar Nexus's land-type static compiled; with that line removed
// the old digests are unchanged. These, granted_mana, tower and
// commander_signet were re-recorded when payments stopped tapping sources
// they do not need: `giving_up_needless_sources_changes_only_the_payments`.
const ALUREN_DIGEST: (usize, &str) = (24, "344a00b0edd38a41");
const MODAL_DIGEST: (usize, &str) = (397, "3b797aa07920727b");
const ATRAXA_DIGEST: (usize, &str) = (16, "b0ba856053892b4f");
const CONFLUENCE_DIGEST: (usize, &str) = (28, "c739d992188cd270");
const CONFLUENCE_LANDS_DIGEST: (usize, &str) = CONFLUENCE_DIGEST;
const LAND_DIGEST: (usize, &str) = (163, "6eabd50fc38ab20b");
const SALVO_DIGEST: (usize, &str) = (10, "9ea09052f81e4152");
const CLOUDPOST_DIGEST: (usize, &str) = (56, "927431f1e7403d3e");
const FILTERS_DIGEST: (usize, &str) = (19, "683372374c4eb974");
const COMMANDER_SIGNET_DIGEST: (usize, &str) = (15, "3557aa98ff321ba8");
const UGIN_DIGEST: (usize, &str) = (17, "9d47c79f779152d9");
const GRANTED_MANA_DIGEST: (usize, &str) = (9, "ca575d936c9d7e84");
const TOWER_DIGEST: (usize, &str) = (13, "cc08d843f516d45c");
const TRON_UPKEEP_DIGEST: (usize, &str) = (8, "498ad39105f8bcc3");
const TRON_MAIN_DIGEST: (usize, &str) = (27, "15f9a8dbea4e427f");
const ELDRAZI_CONFLUENCE_DIGEST: (usize, &str) = (450, "4f3b752061659a33");

fn assert_digest(actions: &[LegalAction], expected: (usize, &str), board: &str) {
    assert_eq!(
        digest(actions),
        (expected.0, expected.1.to_string()),
        "{board}"
    );
}

/// Atraxa alone on the Aluren board: an unpayable cost whose W and B can
/// only come from one Lotus Petal, beside free Aluren/Omniscience routes.
pub(super) fn atraxa_board() -> GameEngine {
    let mut engine = aluren_board();
    engine.state.players[0]
        .hand
        .retain(|card| card.definition.name == "Atraxa, Grand Unifier");
    engine
}

#[test]
fn performance_boards_keep_their_exact_legal_priority_actions() {
    let boards: [(&str, GameEngine, (usize, &str)); 13] = [
        ("atraxa", atraxa_board(), ATRAXA_DIGEST),
        ("modal", modal_board(), MODAL_DIGEST),
        ("land", land_board(), LAND_DIGEST),
        ("salvo", salvo_board(), SALVO_DIGEST),
        ("cloudpost", cloudpost_board(), CLOUDPOST_DIGEST),
        ("filters", filters_board(), FILTERS_DIGEST),
        (
            "eldrazi_confluence",
            eldrazi_confluence_board(),
            ELDRAZI_CONFLUENCE_DIGEST,
        ),
        ("ugin", ugin_board(), UGIN_DIGEST),
        (
            "commander_signet",
            commander_signet_board(),
            COMMANDER_SIGNET_DIGEST,
        ),
        ("granted_mana", granted_mana_board(), GRANTED_MANA_DIGEST),
        ("tower", tower_board(), TOWER_DIGEST),
        ("tron_upkeep", tron_board(false), TRON_UPKEEP_DIGEST),
        ("tron_main", tron_board(true), TRON_MAIN_DIGEST),
    ];
    // Every board is compared before failing, so one run names them all.
    let changed = boards
        .iter()
        .map(|(name, engine, expected)| {
            let actions = engine.try_legal_priority_actions(0).unwrap();
            (
                *name,
                digest(&actions),
                (expected.0, expected.1.to_string()),
            )
        })
        .filter(|(_, found, expected)| found != expected)
        .collect::<Vec<_>>();
    assert!(changed.is_empty(), "{changed:#?}");
}

/// Without the sources it does not need, a payment is the only thing that
/// changes in the actions a board offers.
#[test]
fn giving_up_needless_sources_changes_only_the_payments() {
    fn without_payments(value: &mut Value) {
        match value {
            Value::Array(values) => values.iter_mut().for_each(without_payments),
            Value::Object(fields) => {
                // An action's id is derived from its decisions.
                fields.retain(|key, _| {
                    !matches!(
                        key.as_str(),
                        "id" | "manaPayment" | "manaPoolPayment" | "paymentSources"
                    )
                });
                fields.values_mut().for_each(without_payments);
            }
            _ => {}
        }
    }
    for (name, engine) in [
        ("cloudpost", cloudpost_board()),
        ("eldrazi_confluence", eldrazi_confluence_board()),
        ("commander_signet", commander_signet_board()),
        ("granted_mana", granted_mana_board()),
        ("tower", tower_board()),
    ] {
        let read = || {
            let mut actions = serde_json::to_value(engine.try_legal_priority_actions(0).unwrap());
            without_payments(actions.as_mut().unwrap());
            actions.unwrap()
        };
        let first_found = mana_payment::with_first_payment_found(read);
        assert_eq!(read(), first_found, "{name}");
    }
}

/// An unpayable cost among life-paying producers is proved unpayable
/// instead of exhausting the ordered search: The Great Henge is simply not
/// castable, and every other action is the one the board offers without it
/// (recorded with the engine before this change, where the full board
/// failed).
#[test]
fn life_paying_producers_prove_an_unpayable_cost() {
    let actions = confluence_board().try_legal_priority_actions(0).unwrap();
    assert!(
        actions
            .iter()
            .all(|action| action.kind != ActionKind::CastSpell),
        "The Great Henge needs ten mana and the board makes nine"
    );
    assert_digest(&actions, CONFLUENCE_DIGEST, "confluence");
    let lands = confluence_lands_board()
        .try_legal_priority_actions(0)
        .unwrap();
    assert_digest(&lands, CONFLUENCE_LANDS_DIGEST, "confluence without Henge");
}

/// Times every board and checks the full Aluren board's digest. Runs only
/// with `DEEPDECK_PERF_BENCH=1`:
/// `cargo test -p deepdeck-engine-runtime --release --lib legal_priority_benchmark -- --nocapture`
/// (`DEEPDECK_LEGAL_PRIORITY_PROFILE=1` adds the per-step breakdown).
#[test]
fn legal_priority_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    let samples = std::env::var("DEEPDECK_LEGAL_PRIORITY_SAMPLES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(5_usize)
        .max(1);
    for (name, engine, expected) in [
        ("confluence", confluence_board(), CONFLUENCE_DIGEST),
        (
            "confluence_lands",
            confluence_lands_board(),
            CONFLUENCE_LANDS_DIGEST,
        ),
        ("salvo", salvo_board(), SALVO_DIGEST),
        ("cloudpost", cloudpost_board(), CLOUDPOST_DIGEST),
        ("filters", filters_board(), FILTERS_DIGEST),
        ("ugin", ugin_board(), UGIN_DIGEST),
        (
            "commander_signet",
            commander_signet_board(),
            COMMANDER_SIGNET_DIGEST,
        ),
        (
            "eldrazi_confluence",
            eldrazi_confluence_board(),
            ELDRAZI_CONFLUENCE_DIGEST,
        ),
        ("land", land_board(), LAND_DIGEST),
        ("granted_mana", granted_mana_board(), GRANTED_MANA_DIGEST),
        ("tower", tower_board(), TOWER_DIGEST),
        ("tron_upkeep", tron_board(false), TRON_UPKEEP_DIGEST),
        ("tron_main", tron_board(true), TRON_MAIN_DIGEST),
        ("aluren", aluren_board(), ALUREN_DIGEST),
        ("modal", modal_board(), MODAL_DIGEST),
        ("atraxa", atraxa_board(), ATRAXA_DIGEST),
    ] {
        if std::env::var("DEEPDECK_PERF_BOARD").is_ok_and(|only| only != name) {
            continue;
        }
        let mut timings = (0..samples)
            .map(|_| {
                let started = Instant::now();
                std::hint::black_box(engine.try_legal_priority_actions(0).unwrap());
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect::<Vec<_>>();
        timings.sort_by(f64::total_cmp);
        let actions = engine.try_legal_priority_actions(0).unwrap();
        assert_digest(&actions, expected, name);
        println!(
            "[legal-priority-bench] board={name} options={} medianMs={:.2} minMs={:.2}",
            actions.len(),
            timings[timings.len() / 2],
            timings[0]
        );
    }
}

/// Eight lands that each tap for one of two colors pay a {3}{W}{W} sorcery:
/// a choice of output makes every land an ordered producer, and the
/// search must still find the payment within its budget.
pub(super) fn dual_lands_board() -> GameEngine {
    let mut engine = empty_engine();
    let green_white = compiled("Meadow Grove", "Land", "", "{T}: Add {G} or {W}.", None);
    let green_blue = compiled("Harbor Grove", "Land", "", "{T}: Add {G} or {U}.", None);
    let sweep = compiled(
        "Clean Sweep",
        "Sorcery",
        "{3}{W}{W}",
        "Destroy all creatures.",
        None,
    );
    let mut serial = 900;
    let mut put = |definition: &CardDefinition| {
        serial += 1;
        card_instance("player-0", definition, serial)
    };
    engine.state.players[0].battlefield = [
        &green_white,
        &green_white,
        &green_white,
        &green_white,
        &green_blue,
        &green_blue,
        &green_blue,
        &green_blue,
    ]
    .into_iter()
    .map(&mut put)
    .collect();
    engine.state.players[0].hand = vec![put(&sweep)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

#[test]
fn two_color_lands_pay_a_two_white_cost_within_the_search_budget() {
    let actions = dual_lands_board().try_legal_priority_actions(0).unwrap();
    assert!(
        actions
            .iter()
            .any(|action| action.kind == ActionKind::CastSpell),
        "four green-or-white lands and four more lands pay {{3}}{{W}}{{W}}"
    );
}

/// Seven basic lands pay a {5}{U}{U} sorcery while the opponent controls a
/// grant of a mana ability to its own creatures with a counter. That grant
/// can never reach the caster's permanents, so their lands still commute and
/// the ordered search stays within its budget instead of trying every
/// activation order of seven producers.
pub(super) fn foreign_mana_grant_board() -> GameEngine {
    let mut engine = empty_engine();
    let island = compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)", None);
    let swamp = compiled("Swamp", "Basic Land — Swamp", "", "({T}: Add {B}.)", None);
    let flood = compiled(
        "Abyssal Lurker",
        "Creature — Eldrazi Octopus",
        "{6}{U}{U}",
        "Flash\nEmerge {5}{U}{U}\nWhen you cast this spell, tap up to four target permanents.",
        Some("5/6"),
    );
    let small = compiled(
        "Reef Scout",
        "Creature — Merfolk",
        "{1}{U}",
        "",
        Some("1/1"),
    );
    let large = compiled(
        "Reef Brute",
        "Creature — Horror",
        "{3}{B}{B}",
        "",
        Some("5/5"),
    );
    let warden = compiled(
        "Grove Warden",
        "Creature — Elf Druid",
        "{2}{G}",
        "Each creature you control with a counter on it has \"{T}: Add {G}.\"",
        Some("2/2"),
    );
    let bear = compiled("Grove Bear", "Creature — Bear", "{1}{G}", "", Some("2/2"));
    let mut serial = 950;
    let mut put = |owner: &str, definition: &CardDefinition| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    engine.state.players[0].battlefield = [
        &island, &island, &island, &island, &swamp, &swamp, &swamp, &small, &large,
    ]
    .into_iter()
    .map(|definition| put("player-0", definition))
    .collect();
    engine.state.players[0].hand = vec![put("player-0", &flood)];
    let mut counted = put("player-1", &bear);
    counted.counters.insert("+1/+1".to_string(), 2);
    engine.state.players[1].battlefield = vec![put("player-1", &warden), counted];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

#[test]
fn an_opponents_mana_grant_leaves_the_casters_lands_commuting() {
    let actions = foreign_mana_grant_board()
        .try_legal_priority_actions(0)
        .unwrap();
    assert!(
        actions
            .iter()
            .any(|action| action.kind == ActionKind::CastSpell),
        "four Islands and three Swamps pay {{5}}{{U}}{{U}}"
    );
}

fn chosen_land_name(definition: &CardDefinition, name: &str) -> CardDefinition {
    let mut definition = definition.clone();
    let mut rules = definition.printed_rules().to_vec();
    rules.push(json!({
        "kind": "storedDecisionValue",
        "decisionId": "chosenCardName",
        "value": name,
    }));
    definition.set_printed_rules(rules);
    // The Engine binds the name into the source's other abilities as it
    // stores it; without that no land has the granted ability.
    stored_choice_binding::bind_stored_choice(&mut definition, "chosenCardName", name);
    definition
}

/// Producers whose abilities were long outside every bound of the ordered
/// search: a granted `{T}: Add {C}` (Petrified Hamlet's chosen name), an
/// output or an activation condition that counts permanents, mana paid into
/// a filter, a sacrifice for two mana, life and storage counters; and beside
/// them abilities that sacrifice a chosen creature, which no payment activates.
fn payment_search_producers() -> Vec<CardDefinition> {
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let artifact = |name: &str, text: &str| compiled(name, "Artifact", "{1}", text, None);
    vec![
        land(
            "Ancient Tomb",
            "Land",
            "{T}: Add {C}{C}. This land deals 2 damage to you.",
        ),
        land(
            "Dwarven Ruins",
            "Land",
            "This land enters tapped.\n{T}: Add {R}.\n{T}, Sacrifice this land: Add {R}{R}.",
        ),
        chosen_land_name(
            &land(
                "Petrified Hamlet",
                "Land",
                "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.",
            ),
            "Dwarven Ruins",
        ),
        land(
            "Hickory Woodlot",
            "Land",
            "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {G}{G}. If there are no depletion counters on this land, sacrifice it.",
        ),
        land(
            "Cloudpost",
            "Land — Locus",
            "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
        ),
        land(
            "Glimmerpost",
            "Land — Locus",
            "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
        ),
        land("Forest", "Basic Land — Forest", "({T}: Add {G}.)"),
        artifact("Gruul Signet", "{1}, {T}: Add {R}{G}."),
        artifact("Giant's Boulder", "{1}, {T}: Add one mana of any color."),
        artifact(
            "Lotus Petal",
            "{T}, Sacrifice this artifact: Add one mana of any color.",
        ),
        artifact(
            "Mox Opal",
            "Metalcraft — {T}: Add one mana of any color. Activate only if you control three or more artifacts.",
        ),
        land(
            "Phyrexian Tower",
            "Legendary Land",
            "{T}: Add {C}.\n{T}, Sacrifice a creature: Add {B}{B}.",
        ),
        artifact("Ashnod's Altar", "Sacrifice a creature: Add {C}{C}."),
        compiled(
            "Dryad Arbor",
            "Land Creature — Forest Dryad",
            "",
            "(This land isn't a spell, it's affected by summoning sickness, and it has \"{T}: Add {G}.\")",
            Some("1/1"),
        ),
    ]
}

/// The bounds, the canonical order and the worlds not searched twice only
/// skip activations that lead to no payment: over many boards, each cost is
/// payable exactly when the search without any of them finds a payment. Both
/// find the same first one, except beside a filter: its cost takes the first
/// units of the pool, so the canonical order may reach the payment with the
/// filter activated at another moment.
#[test]
fn the_pruned_payment_search_finds_what_the_exhaustive_search_finds() {
    let producers = payment_search_producers();
    let costs = [
        "{R}{G}",
        "{1}{R}{G}",
        "{2}{G}{G}",
        "{3}",
        "{5}",
        "{U}{R}",
        "{G/P}{2}{R}",
    ];
    let excluded = CostReservations::new();
    let (mut compared, mut payable, mut exact) = (0, 0, 0);
    let (mut pruned_worlds, mut searched_worlds) = (0, 0);
    let mut pick = 7_usize;
    // The benchmark runs compare more boards than a debug build can afford.
    let boards = if std::env::var_os("DEEPDECK_PERF_BENCH").is_some() {
        60
    } else {
        15
    };
    for board in 0..boards {
        let mut engine = empty_engine();
        let mut cards = Vec::new();
        for slot in 0..3 + board % 2 {
            pick = (pick * 1_103 + 12_289) % 65_537;
            let mut card = card_instance(
                "player-0",
                &producers[pick % producers.len()],
                4_000 + board * 10 + slot,
            );
            card.summoning_sick = false;
            if card.definition.name == "Hickory Woodlot" {
                card.counters
                    .insert("depletion".to_string(), 1 + (pick / 11 % 2) as i32);
            }
            cards.push(card);
        }
        engine.state.players[0].battlefield = cards;
        engine.admit_explicit_test_fixture_objects().unwrap();
        for cost in costs {
            let requirement = parse_mana_requirement(cost).unwrap();
            let search = |pruned: bool, worlds: &mut usize| {
                let mut cache = mana_postcost_ordered::OrderedWorldCache::default();
                let first = *worlds;
                GameEngine::try_plan_ordered_mana_requirement(&requirement, &mut |prefix| {
                    *worlds += 1;
                    // The real budget takes minutes per board in debug.
                    if *worlds - first > 400 {
                        return Err(EngineError::new("the test's search budget"));
                    }
                    let mut state = engine.project_ordered_mana_prefix(
                        0, prefix, &excluded, None, None, None, &mut cache, None,
                    )?;
                    if !pruned {
                        state.closed_production = false;
                        state.order_free = false;
                        for choice in &mut state.choices {
                            choice.commuting_rank = None;
                            choice.symmetry = None;
                        }
                    }
                    Ok(state)
                })
            };
            let names = || {
                engine.state.players[0]
                    .battlefield
                    .iter()
                    .map(|card| card.definition.name.as_str())
                    .collect::<Vec<_>>()
            };
            // A search over its budget proves nothing to compare with.
            let Ok(expected) = search(false, &mut searched_worlds) else {
                continue;
            };
            let found = search(true, &mut pruned_worlds)
                .unwrap_or_else(|error| panic!("{cost} from {:?}: {error}", names()));
            let activations = |payment: Option<ManaPayment>| {
                payment.map(|payment| {
                    payment
                        .activations
                        .iter()
                        .map(|activation| {
                            (activation.source_id.clone(), activation.symbols.clone())
                        })
                        .collect::<Vec<_>>()
                })
            };
            let expected = activations(expected);
            compared += 1;
            payable += usize::from(expected.is_some());
            let found = activations(found);
            assert_eq!(
                found.is_some(),
                expected.is_some(),
                "{cost} from {:?}",
                names()
            );
            let filter = |name: &&str| matches!(*name, "Gruul Signet" | "Giant's Boulder");
            if !names().iter().any(filter) {
                assert_eq!(found, expected, "{cost} from {:?}", names());
                exact += 1;
            }
        }
    }
    assert!(
        compared > boards * 2 && payable > boards * 5 / 6 && exact > boards,
        "{payable} payable and {exact} exact of {compared}"
    );
    assert!(
        pruned_worlds * 4 < searched_worlds,
        "{pruned_worlds} of {searched_worlds}"
    );
}

fn planar_nexus() -> CardDefinition {
    compiled(
        "Planar Nexus",
        "Land",
        "",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
        None,
    )
}

fn eldrazi_scion() -> CardDefinition {
    compiled(
        "Eldrazi Scion Token",
        "Creature — Eldrazi Scion",
        "",
        "Sacrifice this token: Add {C}.",
        Some("1/1"),
    )
}

/// What counting tells of a cost is what the ordered search finds on real
/// worlds, over many boards, tapped and excluded sources included; and it
/// tells most of them.
#[test]
fn counted_mana_answers_as_the_ordered_search_does() {
    let mut producers = payment_search_producers();
    producers.extend([planar_nexus(), eldrazi_scion(), eldrazi_scion()]);
    let costs = [
        "{U}",
        "{U}{U}",
        "{1}{U}{U}",
        "{R}{G}",
        "{2}{G}{G}",
        "{3}",
        "{5}",
        "{7}",
        "{W/U}{2}",
        "{G/P}{2}{R}",
    ];
    let mut pick = 11_usize;
    let mut boards = (0..400)
        .map(|board| {
            let mut engine = empty_engine();
            let mut cards = Vec::new();
            for slot in 0..3 + board % 3 {
                pick = (pick * 1_103 + 12_289) % 65_537;
                let mut card = card_instance(
                    "player-0",
                    &producers[pick % producers.len()],
                    8_000 + board * 10 + slot,
                );
                card.summoning_sick = pick / 7 % 5 == 0;
                card.tapped = pick / 11 % 6 == 0;
                if card.definition.name == "Hickory Woodlot" {
                    card.counters
                        .insert("depletion".to_string(), 1 + (pick / 11 % 2) as i32);
                }
                cards.push(card);
            }
            engine.state.players[0].battlefield = cards;
            engine.state.players[0].life = [20, 2, 1][board % 3];
            engine.admit_explicit_test_fixture_objects().unwrap();
            (format!("board {board}"), engine, 0)
        })
        .collect::<Vec<_>>();
    boards.extend(recorded_states());
    let (mut told, mut silent, mut payable) = (0, 0, 0);
    for (index, (name, engine, player)) in boards.iter().enumerate() {
        let battlefield = &engine.state.players[*player].battlefield;
        let excluded = battlefield
            .iter()
            .take(index % 2)
            .map(|card| card.instance_id.clone())
            .collect::<CostReservations>();
        let memo = std::cell::RefCell::default();
        for cost in costs {
            let requirement = parse_mana_requirement(cost).unwrap();
            let spending = mana_postcost_ordered::OrderedSpending {
                excluded_sources: &excluded,
                spending_card: None,
                ability_source: None,
                spending_source_zone: None,
            };
            let Some(counted) =
                engine.counted_mana_payment(*player, &requirement, &spending, &memo)
            else {
                silent += 1;
                continue;
            };
            let answer = counted.is_some();
            let mut cache = mana_postcost_ordered::OrderedWorldCache::default();
            let mut worlds = 0;
            let searched =
                GameEngine::try_plan_ordered_mana_requirement(&requirement, &mut |prefix| {
                    worlds += 1;
                    if worlds > 400 {
                        return Err(EngineError::new("the test's search budget"));
                    }
                    engine.project_ordered_mana_prefix(
                        *player, prefix, &excluded, None, None, None, &mut cache, None,
                    )
                });
            // The counted payment is one the game can make, step by step.
            let mut prefix = Vec::new();
            let mut steps = String::new();
            for counted in counted.iter().flat_map(|payment| &payment.activations) {
                let world = engine
                    .project_ordered_mana_prefix(
                        *player, &prefix, &excluded, None, None, None, &mut cache, None,
                    )
                    .unwrap();
                steps += &format!(
                    "\npool {:?} life {} then {} {:?} among {:?}",
                    world.available_mana,
                    world.available_life,
                    counted.source_id,
                    counted.symbols,
                    world
                        .choices
                        .iter()
                        .map(|option| (&option.source_id, &option.choice.symbols))
                        .collect::<Vec<_>>()
                );
                let Some(option) = world.choices.iter().find(|option| {
                    option.source_id == counted.source_id
                        && option.choice.symbols == counted.symbols
                }) else {
                    panic!("{cost} on {name}: no such activation{steps}");
                };
                let mut next = counted.clone();
                next.declaration = Some(Box::new(option.declaration.clone()));
                prefix.push(next);
            }
            // A search over its budget proves nothing to compare with.
            let Ok(searched) = searched else { continue };
            assert_eq!(
                answer,
                searched.is_some(),
                "{cost} on {name}: {:?}{steps}",
                battlefield
                    .iter()
                    .map(|card| (&card.definition.name, card.tapped))
                    .collect::<Vec<_>>()
            );
            told += 1;
            payable += usize::from(answer);
        }
    }
    eprintln!("[counted] {told} told, {payable} payable, {silent} left to the search");
    assert!(
        payable * 5 > told && payable < told && told > silent,
        "{payable} payable of {told} told, {silent} left to the search"
    );
}

/// Three Eldrazi Scions and two Planar Nexus pay {1}{U}{U} only in one order:
/// that it is playable is known without playing any of them (turn 19 of a
/// recorded game: 18 worlds, one second).
#[test]
fn a_spell_is_known_playable_without_simulating_its_payment() {
    let mut engine = empty_engine();
    let insight = compiled("Insight", "Instant", "{1}{U}{U}", "Draw a card.", None);
    let dream = compiled("Dream", "Instant", "{U}{U}{U}", "Draw a card.", None);
    let mut serial = 9_000;
    let mut put = |definition: &CardDefinition| {
        serial += 1;
        let mut card = card_instance("player-0", definition, serial);
        card.summoning_sick = false;
        card
    };
    let (nexus, scion) = (planar_nexus(), eldrazi_scion());
    engine.state.players[0].battlefield = [&nexus, &nexus, &scion, &scion, &scion]
        .into_iter()
        .map(&mut put)
        .collect();
    engine.state.players[0].hand = vec![put(&insight), put(&dream)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    let hand = engine.state.players[0]
        .hand
        .iter()
        .map(|card| card.instance_id.clone())
        .collect::<Vec<_>>();
    let before = mana_postcost_ordered::projected_mana_worlds();
    let (cards, _) = engine.playable_cards(&engine.discovery(), 0).unwrap();
    let in_hand = cards
        .iter()
        .map(|card| &card.card_instance_id)
        .filter(|id| hand.contains(id))
        .collect::<Vec<_>>();
    assert_eq!(in_hand, [&hand[0]]);
    assert_eq!(mana_postcost_ordered::projected_mana_worlds(), before);
    // Opened, the payment is really made.
    let list = engine.try_legal_priority_actions(0).unwrap();
    let cast = list
        .iter()
        .find(|action| action.card_instance_id.as_ref() == Some(&hand[0]))
        .expect("the full list has it");
    assert_eq!(cast.payment_sources.len(), 5);
}

/// Two Ancient Tombs, Dwarven Ruins, Hickory Woodlot and a Petrified Hamlet
/// whose chosen name grants a mana ability, with a green spell in hand and
/// {10}{G/P} on a permanent (batch-65 game, turn 10): twelve seconds for each
/// priority of its player, spent on orders of the same activations.
pub(super) fn granted_mana_board() -> GameEngine {
    let mut engine = empty_engine();
    let producers = payment_search_producers();
    let [tomb, ruins, hamlet, woodlot] = [0, 1, 2, 3].map(|index: usize| &producers[index]);
    let etali = compiled(
        "Etali, Primal Conqueror",
        "Legendary Creature — Elder Dinosaur",
        "{5}{R}{R}",
        "Trample\n{10}{G/P}: Draw a card. Activate only as a sorcery.",
        Some("7/7"),
    );
    let outburst = compiled(
        "Violent Outburst",
        "Instant",
        "{1}{R}{G}",
        "Cascade\nCreatures you control get +1/+0 until end of turn.",
        None,
    );
    let mut serial = 5_000;
    let mut put = |definition: &CardDefinition| {
        serial += 1;
        card_instance("player-0", definition, serial)
    };
    engine.state.players[0].battlefield = [tomb, tomb, ruins, hamlet, woodlot, &etali]
        .into_iter()
        .map(&mut put)
        .collect();
    engine.state.players[0].battlefield[4]
        .counters
        .insert("depletion".to_string(), 1);
    engine.state.players[0].hand = vec![put(&outburst)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Two Urza's Towers and a Planar Nexus (every nonbasic land type), whose
/// outputs count or test the lands their player controls, beside Glimmerpost
/// and Petrified Hamlet, with costs of four and seven in hand: two minutes
/// in a recorded game (turn 12).
pub(super) fn tower_board() -> GameEngine {
    let mut engine = empty_engine();
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let nexus = land(
        "Planar Nexus",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    let tower = land(
        "Urza's Tower",
        "Land — Urza's Tower",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
    );
    let producers = payment_search_producers();
    let hamlet = chosen_land_name(&producers[2], "Urza's Tower");
    let glimmerpost = &producers[5];
    let spell =
        |name: &str, mana: &str| compiled(name, "Artifact", mana, "{T}: Draw a card.", None);
    let four = spell("Four-Mana Engine", "{4}");
    let seven = spell("Seven-Mana Engine", "{7}");
    let nine = spell("Colored Nine-Mana Engine", "{8}{G}");
    let mut serial = 6_000;
    let mut put = |definition: &CardDefinition| {
        serial += 1;
        card_instance("player-0", definition, serial)
    };
    engine.state.players[0].battlefield = [&nexus, &hamlet, &tower, &tower, glimmerpost]
        .into_iter()
        .map(&mut put)
        .collect();
    engine.state.players[0].hand = [&four, &seven, &nine].into_iter().map(&mut put).collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// An Urza deck's upkeep (batch-acb72993d29c47d4-0001, game 2, turn 12):
/// Petrified Hamlet's grant, Urza's Power Plant's conditional output and the
/// mana ability Urza's Saga gained, eight minutes for one list. With `later`,
/// its main phase of turn 15: the Saga left, and Planar Nexus, a Construct, a
/// third Manifold Key and Ancient Tomb joined, 25 minutes for one list. The
/// names chosen for Disruptor Flute and Petrified Hamlet are not in the
/// replay.
pub(super) fn tron_board(later: bool) -> GameEngine {
    let mut engine = empty_engine();
    engine.state.step = if later {
        GameStep::PrecombatMain
    } else {
        GameStep::Upkeep
    };
    let land = |name: &str, type_line: &str, text: &str| compiled(name, type_line, "", text, None);
    let artifact =
        |name: &str, mana: &str, text: &str| compiled(name, "Artifact", mana, text, None);
    let producers = payment_search_producers();
    let tomb = &producers[0];
    let hamlet = chosen_land_name(&producers[2], "Urza's Power Plant");
    let flute = chosen_land_name(
        &artifact(
            "Disruptor Flute",
            "{2}",
            "Flash\nAs this artifact enters, choose a card name.\nSpells with the chosen name cost {3} more to cast.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
        ),
        "Broadside Bombardiers",
    );
    let key = artifact(
        "Manifold Key",
        "{1}",
        "{1}, {T}: Untap another target artifact.\n{3}, {T}: Target creature can't be blocked this turn.",
    );
    let plant = land(
        "Urza's Power Plant",
        "Land — Urza's Power-Plant",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C} instead.",
    );
    let nexus = land(
        "Planar Nexus",
        "Land",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    // Chapter I resolved: the Saga holds the ability it gained.
    let mut saga = land(
        "Urza's Saga",
        "Enchantment Land — Urza's Saga",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI — This Saga gains \"{T}: Add {C}.\"",
    );
    let mut rules = saga.printed_rules().to_vec();
    let gained = rules
        .iter()
        .flat_map(|rule| rule["effects"].as_array().into_iter().flatten())
        .find(|effect| value_kind(effect) == Some("grantAbility"))
        .map(|effect| effect["ability"].clone())
        .expect("chapter I grants an ability");
    assert_eq!(value_kind(&gained), Some("manaAbility"));
    rules.push(gained);
    saga.set_printed_rules(rules);
    let construct = compiled(
        "Construct Token",
        "Artifact Creature — Construct",
        "",
        "This token gets +1/+1 for each artifact you control.",
        Some("0/0"),
    );
    let ring = compiled(
        "The One Ring",
        "Legendary Artifact",
        "{4}",
        "Indestructible\nWhen The One Ring enters, if you cast it, you gain protection from everything until your next turn.\nAt the beginning of your upkeep, you lose 1 life for each burden counter on The One Ring.\n{T}: Put a burden counter on The One Ring, then draw a card for each burden counter on The One Ring.",
        None,
    );
    let monolith = artifact(
        "Basalt Monolith",
        "{3}",
        "This artifact doesn't untap during your untap step.\n{T}: Add {C}{C}{C}.\n{3}: Untap this artifact.",
    );
    let seven = artifact("Seven-Mana Engine", "{7}", "{T}: Draw a card.");
    let mut serial = 7_000;
    let mut put = |definition: &CardDefinition| {
        serial += 1;
        let mut card = card_instance("player-0", definition, serial);
        card.summoning_sick = false;
        card
    };
    let battlefield: &[&CardDefinition] = if later {
        &[
            &flute, &hamlet, &key, &key, &plant, &nexus, &construct, &key, tomb,
        ]
    } else {
        &[&flute, &hamlet, &key, &key, &plant, &saga]
    };
    engine.state.players[0].battlefield = battlefield.iter().map(|card| put(card)).collect();
    if !later {
        engine.state.players[0].battlefield[5]
            .counters
            .insert("lore".to_string(), 1);
    }
    engine.state.players[0].hand = [&ring, &monolith, &seven]
        .into_iter()
        .map(&mut put)
        .collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Whether the player's permanents pay `cost`, and how many worlds the
/// ordered search projected to know it.
fn payment_search_worlds(engine: &GameEngine, cost: &str) -> (bool, usize) {
    let mut worlds = 0;
    let mut cache = mana_postcost_ordered::OrderedWorldCache::default();
    let excluded = CostReservations::new();
    let payment = GameEngine::try_plan_ordered_mana_requirement(
        &parse_mana_requirement(cost).unwrap(),
        &mut |prefix| {
            worlds += 1;
            engine.project_ordered_mana_prefix(
                0, prefix, &excluded, None, None, None, &mut cache, None,
            )
        },
    )
    .unwrap();
    (payment.is_some(), worlds)
}

/// Three lands make three mana in the upkeep; Hamlet, Power Plant, Nexus and
/// Ancient Tomb make six later: Planar Nexus is a Mine and a Tower, so Power
/// Plant makes two.
#[test]
fn gained_and_conditional_mana_keep_the_payment_search_bounded() {
    for (later, most) in [(false, 3), (true, 6)] {
        let engine = tron_board(later);
        for amount in 1..=12 {
            let (payable, worlds) = payment_search_worlds(&engine, &format!("{{{amount}}}"));
            assert_eq!(payable, amount <= most, "{amount} mana, later: {later}");
            // An unpayable cost is refused at the root of each cost tier.
            let bound = if payable { 20 } else { 3 };
            assert!(worlds <= bound, "{amount} mana, later: {later}: {worlds}");
        }
    }
}

#[test]
fn a_granted_mana_ability_keeps_the_payment_search_bounded() {
    let mut engine = granted_mana_board();
    let cost = payment_search_worlds;
    let (payable, worlds) = cost(&engine, "{1}{R}{G}");
    assert!(payable && worlds < 20, "{payable} {worlds}");
    // Nine mana at most from five lands; {G/P} may be paid with life.
    let (payable, worlds) = cost(&engine, "{10}{G/P}");
    assert!(!payable && worlds < 20, "{payable} {worlds}");
    // Without the Woodlot no source makes green: one world per cost tier.
    engine.state.players[0].battlefield[4].tapped = true;
    assert_eq!(cost(&engine, "{1}{R}{G}"), (false, 3));
    assert!(
        engine
            .try_legal_priority_actions(0)
            .unwrap()
            .iter()
            .all(|action| action.kind != ActionKind::CastSpell)
    );
}

/// The recorded game states of `DEEPDECK_PERF_STATES`, a directory of JSON
/// files `{"state": GameState, "player": index}` (cards a view hides
/// removed), with the index of their priority player.
pub(super) fn recorded_states() -> Vec<(String, GameEngine, usize)> {
    let Some(directory) = std::env::var_os("DEEPDECK_PERF_STATES") else {
        return Vec::new();
    };
    let mut files = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect::<Vec<_>>();
    files.sort();
    files
        .into_iter()
        .map(|file| {
            let name = file.file_stem().unwrap().to_string_lossy().into_owned();
            let mut record: Value =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            let player = record["player"].as_u64().unwrap() as usize;
            let mut engine = empty_engine();
            engine.state = serde_json::from_value(record["state"].take())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            (name, engine, player)
        })
        .collect()
}

/// Times the priority player's legal actions in the recorded game states:
/// prints each state's action digest, so two builds can be compared.
#[test]
fn legal_priority_recorded_states() {
    for (name, engine, player) in recorded_states() {
        let started = Instant::now();
        let outcome = engine.try_legal_priority_actions(player);
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        match outcome {
            Ok(actions) => {
                let (count, hash) = digest(&actions);
                println!("[recorded] {name} ms={elapsed:.1} options={count} digest={hash}");
                if std::env::var_os("DEEPDECK_PERF_ACTIONS").is_some() {
                    for action in &actions {
                        println!("[recorded] {name}   {:?} {}", action.kind, action.id);
                    }
                }
            }
            Err(error) => println!("[recorded] {name} ms={elapsed:.1} error={error}"),
        }
    }
}
