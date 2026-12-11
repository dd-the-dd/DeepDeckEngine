//! Legal-priority performance boards: an Aluren/Acererak combo board and a
//! large modal-spell board (Kozilek's Command). The golden digests pin the
//! exact legal action list (ids, order and payloads) so per-call caching can
//! never change a result; the ignored benchmark times repeated calls.

use super::super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

fn compiled(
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

fn empty_engine() -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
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

fn island() -> CardDefinition {
    compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)", None)
}
fn mountain() -> CardDefinition {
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
fn aluren_board() -> GameEngine {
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
fn modal_board() -> GameEngine {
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

fn digest(actions: &[LegalAction]) -> (usize, String) {
    let text = serde_json::to_string(actions).unwrap();
    // FNV-1a: stable across toolchains, unlike `DefaultHasher`.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    (actions.len(), format!("{hash:016x}"))
}

// Digests recorded with the pre-optimization engine (commit a8dd974f).
const ALUREN_DIGEST: (usize, &str) = (24, "344a00b0edd38a41");
const MODAL_DIGEST: (usize, &str) = (397, "3b797aa07920727b");
const ATRAXA_DIGEST: (usize, &str) = (16, "b0ba856053892b4f");

fn assert_digest(actions: &[LegalAction], expected: (usize, &str), board: &str) {
    assert_eq!(
        digest(actions),
        (expected.0, expected.1.to_string()),
        "{board}"
    );
}

/// Atraxa alone on the Aluren board: an unpayable cost whose W and B can
/// only come from one Lotus Petal, beside free Aluren/Omniscience routes.
fn atraxa_board() -> GameEngine {
    let mut engine = aluren_board();
    engine.state.players[0]
        .hand
        .retain(|card| card.definition.name == "Atraxa, Grand Unifier");
    engine
}

#[test]
fn performance_boards_keep_their_exact_legal_priority_actions() {
    let atraxa = atraxa_board().try_legal_priority_actions(0).unwrap();
    assert_digest(&atraxa, ATRAXA_DIGEST, "atraxa");
    let modal = modal_board().try_legal_priority_actions(0).unwrap();
    assert_digest(&modal, MODAL_DIGEST, "modal");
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
        ("aluren", aluren_board(), ALUREN_DIGEST),
        ("modal", modal_board(), MODAL_DIGEST),
        ("atraxa", atraxa_board(), ATRAXA_DIGEST),
    ] {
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
