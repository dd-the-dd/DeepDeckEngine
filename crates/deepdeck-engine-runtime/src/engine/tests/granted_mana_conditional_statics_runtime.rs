//! Granted mana abilities beside static abilities that apply only under a
//! condition ("During your turn, ... he's a 3/4 Ninja creature", "As long as
//! you control six or more lands, ..."): the grant and the condition are both
//! read as they stand (CR 604.1, 611.3a), and the game always goes on.
use super::*;

const HAMLET: &str = "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.";
const KAITO: &str = "Ninjutsu {1}{U}{B} ({1}{U}{B}, Return an unblocked attacker you control to hand: Put this card onto the battlefield from your hand tapped and attacking.)\nDuring your turn, as long as Kaito has one or more loyalty counters on him, he's a 3/4 Ninja creature and has hexproof.\n+1: You get an emblem with \"Ninjas you control get +1/+1.\"\n0: Surveil 2. Then draw a card for each opponent who lost life this turn.\n−2: Tap target creature. Put two stun counters on it.";
const ANY: [&str; 5] = ["B", "G", "R", "U", "W"];

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace(' ', "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: type_line.contains("Creature").then(|| "2".to_string()),
        toughness: type_line.contains("Creature").then(|| "2".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: (!mana_cost.is_empty()).then(|| mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(compilation.engine_status, "executable", "{name}");
    compilation.card
}

/// Petrified Hamlet once its trigger resolved with `name` chosen.
fn hamlet_naming(name: &str) -> CardDefinition {
    let mut definition = compiled("Petrified Hamlet", "Land", "", HAMLET);
    stored_choice_binding::bind_stored_choice(&mut definition, "chosenCardName", name);
    definition
}

fn lantern() -> CardDefinition {
    compiled(
        "Chromatic Lantern",
        "Artifact",
        "{3}",
        "Lands you control have \"{T}: Add one mana of any color.\"\n{T}: Add one mana of any color.",
    )
}

fn rite() -> CardDefinition {
    compiled(
        "Cryptolith Rite",
        "Enchantment",
        "{1}{G}",
        "Creatures you control have \"{T}: Add one mana of any color.\"",
    )
}

fn urborg() -> CardDefinition {
    compiled(
        "Urborg, Tomb of Yawgmoth",
        "Legendary Land",
        "",
        "Each land is a Swamp in addition to its other land types.",
    )
}

fn kaito() -> CardDefinition {
    compiled(
        "Kaito, Bane of Nightmares",
        "Legendary Planeswalker — Kaito",
        "{2}{U}{B}",
        KAITO,
    )
}

fn island() -> CardDefinition {
    compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)")
}

fn relic() -> CardDefinition {
    compiled(
        "Rusted Relic",
        "Artifact",
        "{4}",
        "Metalcraft — This artifact is a 5/5 Golem artifact creature as long as you control three or more artifacts.",
    )
}

fn arixmethes() -> CardDefinition {
    compiled(
        "Arixmethes, Slumbering Isle",
        "Legendary Creature — Kraken",
        "{2}{G}{U}",
        "Arixmethes enters tapped with five slumber counters on it.\nAs long as Arixmethes has a slumber counter on it, it's a land. (It's not a creature.)\nWhenever you cast a spell, you may remove a slumber counter from Arixmethes.\n{T}: Add {G}{U}.",
    )
}

fn board(first: Vec<CardDefinition>, second: Vec<CardDefinition>) -> GameEngine {
    let mut engine = test_engine(2);
    for (player, cards) in [first, second].into_iter().enumerate() {
        let owner = format!("player-{player}");
        engine.state.players[player].hand.clear();
        engine.state.players[player].battlefield = cards
            .into_iter()
            .enumerate()
            .map(|(index, definition)| {
                let walker = definition.type_line.contains("Planeswalker");
                let mut card = test_instance(&format!("p{player}-{index}"), definition, &owner);
                card.summoning_sick = false;
                if walker {
                    card.counters.insert("loyalty".to_string(), 4);
                }
                card
            })
            .collect();
    }
    engine.state.step = GameStep::PrecombatMain;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn permanent(engine: &GameEngine, id: &str) -> CardInstance {
    let (player, card) = engine.permanent_position(id).unwrap();
    engine.state.players[player].battlefield[card].clone()
}

/// The symbols each mana ability of the permanent can add, sorted.
fn mana(engine: &GameEngine, id: &str) -> Vec<String> {
    let mut symbols = engine
        .try_checked_mana_activation_plan(&permanent(engine, id), None, true, true)
        .unwrap_or_else(|error| panic!("{id}: {}", error.message()))
        .into_payment_sources()
        .into_iter()
        .map(|choice| choice.symbols.concat())
        .collect::<Vec<_>>();
    symbols.sort();
    symbols.dedup();
    symbols
}

/// Every player's legal actions and the mana projection, on each player's turn.
fn lists_are_computed(engine: &mut GameEngine) {
    legal_actions_are_listed(engine);
    mana_projection_context::ManaProjectionContext::new(engine)
        .unwrap_or_else(|error| panic!("{}", error.into_engine_error().message()));
}

fn legal_actions_are_listed(engine: &mut GameEngine) {
    for active in 0..2 {
        engine.state.active_player = active;
        for player in 0..2 {
            engine.state.priority_player = Some(player);
            engine
                .try_legal_priority_actions(player)
                .unwrap_or_else(|error| {
                    panic!("turn {active}, player {player}: {}", error.message())
                });
        }
    }
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
}

/// The recorded match: Kaito resolves while Petrified Hamlet, which gives
/// the lands of the chosen name a mana ability, is in play. The next list
/// of legal actions ended the game with an Engine error.
#[test]
fn a_game_goes_on_when_kaito_arrives_beside_a_granting_land() {
    let mut engine = board(
        vec![hamlet_naming("Island"), island()],
        vec![island(), island(), kaito()],
    );
    engine.state.players[1].hand = vec![test_instance(
        "relic",
        compiled("Bauble", "Artifact", "{2}", "{T}: Add {C}."),
        "player-1",
    )];
    engine.admit_explicit_test_fixture_objects().unwrap();
    lists_are_computed(&mut engine);
    for active in 0..2 {
        engine.state.active_player = active;
        let walker = permanent(&engine, "p1-2");
        assert_eq!(
            engine.permanent_is_creature(&walker),
            active == 1,
            "a creature on their controller's turn only (turn {active})"
        );
        assert_eq!(
            engine.permanent_has_keyword(&walker, "hexproof"),
            active == 1
        );
        assert_eq!(mana(&engine, "p0-0"), ["C"]);
        for land in ["p0-1", "p1-0", "p1-1"] {
            assert_eq!(mana(&engine, land), ["C", "U"], "{land}, turn {active}");
        }
    }
    // With no loyalty counter, Kaito is no creature on any turn.
    engine.state.active_player = 1;
    engine.state.players[1].battlefield[2].counters.clear();
    assert!(!engine.permanent_is_creature(&permanent(&engine, "p1-2")));
    lists_are_computed(&mut engine);
}

/// A grant to lands and a land-type addition reach the same objects whether
/// or not Kaito is a creature; a grant to creatures reaches Kaito while they
/// are one.
#[test]
fn every_grant_shape_reads_kaito_as_they_stand() {
    let mut engine = board(vec![lantern(), island(), kaito(), urborg()], vec![island()]);
    lists_are_computed(&mut engine);
    for active in 0..2 {
        engine.state.active_player = active;
        assert_eq!(mana(&engine, "p0-1"), ANY);
        assert_eq!(mana(&engine, "p0-3"), ANY);
        assert_eq!(mana(&engine, "p1-0"), ["B", "U"], "Urborg's Swamp");
        assert!(mana(&engine, "p0-2").is_empty(), "Kaito is no land");
    }

    let mut engine = board(vec![rite(), kaito(), island()], vec![kaito()]);
    lists_are_computed(&mut engine);
    assert_eq!(mana(&engine, "p0-1"), ANY, "a creature on this turn");
    assert!(mana(&engine, "p1-0").is_empty());
    engine.state.active_player = 1;
    assert!(
        mana(&engine, "p0-1").is_empty(),
        "no creature on their turn"
    );
    assert!(
        mana(&engine, "p1-0").is_empty(),
        "the Rite is the other player's"
    );
}

/// Conditions over the turn, a tapped permanent and counters, on other cards.
#[test]
fn other_conditional_type_changes_stand_beside_a_grant() {
    let warden = compiled(
        "Warden of the Wall",
        "Artifact",
        "{3}",
        "This artifact enters tapped.\n{T}: Add {C}.\nDuring turns other than yours, this artifact is a 2/3 Gargoyle artifact creature with flying.",
    );
    let operative = compiled(
        "Futurist Operative",
        "Creature — Human Ninja",
        "{3}{U}",
        "As long as this creature is tapped, it's a Human Citizen with base power and toughness 1/1 and can't be blocked.\n{2}{U}: Untap this creature.",
    );
    let mut engine = board(
        vec![
            rite(),
            warden,
            operative,
            arixmethes(),
            hamlet_naming("Island"),
            island(),
        ],
        vec![],
    );
    engine.state.players[0].battlefield[3]
        .counters
        .insert("slumber".to_string(), 1);
    legal_actions_are_listed(&mut engine);
    assert_eq!(mana(&engine, "p0-1"), ["C"]);
    assert_eq!(mana(&engine, "p0-2"), ANY);
    assert_eq!(mana(&engine, "p0-3"), ["GU"], "a land that is no creature");
    engine.state.active_player = 1;
    assert_eq!(mana(&engine, "p0-1"), ["B", "C", "G", "R", "U", "W"]);
    engine.state.active_player = 0;
    engine.state.players[0].battlefield[2].tapped = true;
    engine.state.players[0].battlefield[3].counters.clear();
    assert!(engine.permanent_is_creature(&permanent(&engine, "p0-3")));
    assert_eq!(mana(&engine, "p0-3"), ["B", "G", "GU", "R", "U", "W"]);
    legal_actions_are_listed(&mut engine);
}

/// A condition that counts permanents of a type counts what they are now:
/// a sleeping Arixmethes is the sixth land of The World Tree (CR 613.1d).
#[test]
fn a_conditional_grant_counts_effective_types() {
    let tree = compiled(
        "The World Tree",
        "Land",
        "",
        "This land enters tapped.\n{T}: Add {G}.\nAs long as you control six or more lands, lands you control have \"{T}: Add one mana of any color.\"\n{W}{W}{U}{U}{B}{B}{R}{R}{G}{G}, {T}, Sacrifice this land: Search your library for any number of God cards, put them onto the battlefield, then shuffle.",
    );
    let mut engine = board(
        vec![
            tree,
            island(),
            island(),
            island(),
            island(),
            arixmethes(),
            kaito(),
        ],
        vec![island()],
    );
    assert_eq!(mana(&engine, "p0-1"), ["U"], "five lands and a Kraken");
    legal_actions_are_listed(&mut engine);
    engine.state.players[0].battlefield[5]
        .counters
        .insert("slumber".to_string(), 5);
    assert_eq!(mana(&engine, "p0-1"), ANY, "six lands");
    assert_eq!(
        mana(&engine, "p1-0"),
        ["U"],
        "only their controller's lands"
    );
    legal_actions_are_listed(&mut engine);
}

/// Rusted Relic is a creature with three artifacts, beside a grant to
/// creatures and one to lands.
#[test]
fn a_counting_condition_on_a_type_change_stands_beside_a_grant() {
    let mut engine = board(vec![rite(), lantern(), relic(), island()], vec![]);
    assert!(mana(&engine, "p0-2").is_empty(), "two artifacts");
    lists_are_computed(&mut engine);
    engine.state.players[0]
        .battlefield
        .push(test_instance("third", relic(), "player-0"));
    engine.state.players[0].battlefield[4].summoning_sick = false;
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-2"), ANY, "metalcraft: a Golem creature");
    assert_eq!(mana(&engine, "p0-3"), ANY);
    lists_are_computed(&mut engine);
}

/// The recorded board: ten Tron permanents, two Hamlets that name them, and
/// Kaito on the other side. The payment search stays as short as without
/// them, whoever's turn it is.
#[test]
fn a_large_granting_board_pays_beside_kaito() {
    let tower = || {
        compiled(
            "Urza's Tower",
            "Land — Urza's Tower",
            "",
            "{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
        )
    };
    let nexus = || {
        compiled(
            "Planar Nexus",
            "Land",
            "",
            "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
        )
    };
    let glimmerpost = compiled(
        "Glimmerpost",
        "Land — Locus",
        "",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
    );
    let lands = vec![
        tower(),
        tower(),
        nexus(),
        nexus(),
        hamlet_naming("Urza's Tower"),
        hamlet_naming("Glimmerpost"),
        glimmerpost,
        island(),
        island(),
    ];
    let mut engine = board(lands, vec![island(), island(), kaito()]);
    engine.state.players[0].hand = [
        ("{7}", "seven"),
        ("{4}{U}{U}", "six"),
        ("{20}{U}", "twenty"),
    ]
    .into_iter()
    .map(|(cost, id)| {
        test_instance(
            id,
            compiled(id, "Artifact", cost, "{T}: Add {C}."),
            "player-0",
        )
    })
    .collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine.state.active_player = 1;
    assert!(
        engine.permanent_types_are_fixed(),
        "no payment changes Kaito"
    );
    lists_are_computed(&mut engine);
    let castable = engine
        .try_legal_priority_actions(0)
        .unwrap()
        .into_iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .filter_map(|action| action.card_instance_id)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        castable,
        ["seven", "six"]
            .map(ToOwned::to_owned)
            .into_iter()
            .collect()
    );
}
