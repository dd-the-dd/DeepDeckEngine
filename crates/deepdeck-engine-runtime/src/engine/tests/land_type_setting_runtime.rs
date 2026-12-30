//! "Nonbasic lands are Mountains" beside statics that grant mana abilities
//! (CR 305.7, 613.1): a land whose subtype was set loses the static
//! abilities of its rules text in layer 4, so its own grant never applies,
//! while a grant from another permanent (layer 6) still reaches it.
use super::*;

const HAMLET: &str = "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.";
const BLOOD_MOON: &str = "Nonbasic lands are Mountains.";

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
    assert!(
        !definition
            .rules
            .iter()
            .any(|rule| rule_contains_kind(rule, "chosenCardName")),
        "the chosen name is bound"
    );
    definition
}

fn tower() -> CardDefinition {
    compiled(
        "Urza's Tower",
        "Land — Urza's Tower",
        "",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
    )
}

fn board(tron: Vec<CardDefinition>, red: Vec<CardDefinition>) -> GameEngine {
    let mut engine = test_engine(2);
    for (player, cards) in [tron, red].into_iter().enumerate() {
        let owner = format!("player-{player}");
        engine.state.players[player].hand.clear();
        engine.state.players[player].battlefield = cards
            .into_iter()
            .enumerate()
            .map(|(index, definition)| {
                let mut card = test_instance(&format!("p{player}-{index}"), definition, &owner);
                card.summoning_sick = false;
                card
            })
            .collect();
    }
    engine.state.step = GameStep::PrecombatMain;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// The symbols each mana ability of the permanent can add, sorted.
fn mana(engine: &GameEngine, id: &str) -> Vec<String> {
    let permanent = engine
        .state
        .players
        .iter()
        .flat_map(|player| &player.battlefield)
        .find(|card| card.instance_id == id)
        .unwrap();
    let mut symbols = engine
        .try_checked_mana_activation_plan(permanent, None, true, true)
        .unwrap_or_else(|error| panic!("{id}: {}", error.message()))
        .into_payment_sources()
        .into_iter()
        .map(|choice| choice.symbols.concat())
        .collect::<Vec<_>>();
    symbols.sort();
    symbols.dedup();
    symbols
}

fn lists_are_computed(engine: &mut GameEngine) {
    for player in 0..2 {
        engine.state.active_player = player;
        engine.state.priority_player = Some(player);
        engine
            .try_legal_priority_actions(player)
            .unwrap_or_else(|error| panic!("player {player}: {}", error.message()));
        mana_projection_context::ManaProjectionContext::new(engine)
            .unwrap_or_else(|error| panic!("{}", error.into_engine_error().message()));
    }
}

fn magus() -> CardDefinition {
    compiled(
        "Magus of the Moon",
        "Creature — Human Wizard",
        "{2}{R}",
        BLOOD_MOON,
    )
}

/// The recorded match: Magus of the Moon resolves against Petrified Hamlet,
/// Tron lands, Disruptor Flute and an artifact deck's mana. The next list
/// of legal actions ended the game with an Engine error.
#[test]
fn a_game_goes_on_when_nonbasic_lands_become_mountains_beside_a_granting_land() {
    let plant = compiled(
        "Urza's Power Plant",
        "Land — Urza's Power-Plant",
        "",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C} instead.",
    );
    let nexus = compiled(
        "Planar Nexus",
        "Land",
        "",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.",
    );
    let mountain = || compiled("Mountain", "Basic Land — Mountain", "", "({T}: Add {R}.)");
    let monolith = compiled(
        "Basalt Monolith",
        "Artifact",
        "{3}",
        "This artifact doesn't untap during your untap step.\n{T}: Add {C}{C}{C}.\n{3}: Untap this artifact.",
    );
    let mut engine = board(
        vec![hamlet_naming("Urza's Tower"), plant, tower(), nexus],
        vec![mountain(), mountain()],
    );
    engine.state.players[0].hand = vec![test_instance("monolith", monolith, "player-0")];
    engine.state.players[1].hand = vec![test_instance(
        "blood-moon",
        compiled("Blood Moon", "Enchantment", "{2}{R}", BLOOD_MOON),
        "player-1",
    )];
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-0"), ["C"]);
    lists_are_computed(&mut engine);

    let mut moon = test_instance("magus", magus(), "player-1");
    moon.summoning_sick = false;
    engine.state.players[1].battlefield.push(moon);
    engine.admit_explicit_test_fixture_objects().unwrap();
    for land in ["p0-0", "p0-1", "p0-2", "p0-3"] {
        assert_eq!(mana(&engine, land), ["R"], "{land} is a Mountain");
    }
    lists_are_computed(&mut engine);

    // A second one changes nothing more.
    engine.state.players[1].battlefield.push(test_instance(
        "second",
        compiled("Blood Moon", "Enchantment", "{2}{R}", BLOOD_MOON),
        "player-1",
    ));
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-0"), ["R"]);
    lists_are_computed(&mut engine);

    // Once both are gone, every land has its abilities again.
    engine.state.players[1].battlefield.truncate(2);
    assert_eq!(mana(&engine, "p0-0"), ["C"]);
    // The Hamlet grants {C}; Planar Nexus is a Mine and a Power-Plant.
    assert_eq!(mana(&engine, "p0-2"), ["C", "CCC"]);
    lists_are_computed(&mut engine);
}

/// CR 305.7: setting a land's subtype removes no ability another effect
/// grants it, and a basic land keeps the grant and its own type.
#[test]
fn a_grant_from_a_nonland_reaches_lands_whose_type_was_set() {
    let lantern = compiled(
        "Chromatic Lantern",
        "Artifact",
        "{3}",
        "Lands you control have \"{T}: Add one mana of any color.\"\n{T}: Add one mana of any color.",
    );
    let forest = compiled("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)");
    let mut engine = board(vec![lantern, tower(), forest], vec![magus(), tower()]);
    assert_eq!(mana(&engine, "p0-1"), ["B", "G", "R", "U", "W"]);
    assert_eq!(mana(&engine, "p0-2"), ["B", "G", "R", "U", "W"]);
    assert_eq!(mana(&engine, "p1-1"), ["R"]);
    lists_are_computed(&mut engine);
}

/// CR 613.8a: a land's own type-adding static depends on the change that
/// removes it, so it no longer applies to any land.
#[test]
fn a_land_that_became_a_mountain_stops_adding_types() {
    let yavimaya = compiled(
        "Yavimaya, Cradle of Growth",
        "Legendary Land",
        "",
        "Each land is a Forest in addition to its other land types.",
    );
    let island = compiled("Island", "Basic Land — Island", "", "({T}: Add {U}.)");
    let mut engine = board(vec![yavimaya, island], vec![]);
    assert_eq!(mana(&engine, "p0-0"), ["G"]);
    assert_eq!(mana(&engine, "p0-1"), ["G", "U"]);
    engine.state.players[1].battlefield = vec![test_instance("magus", magus(), "player-1")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-0"), ["R"]);
    assert_eq!(mana(&engine, "p0-1"), ["U"]);
    lists_are_computed(&mut engine);
}

/// Conditions and counts read the land types a land has now, not the ones
/// it prints (CR 305.6-305.7).
#[test]
fn conditions_and_counts_read_effective_land_types() {
    let plant = compiled(
        "Urza's Power Plant",
        "Land — Urza's Power-Plant",
        "",
        "{T}: Add {C}. If you control an Urza's Mine and an Urza's Tower, add {C}{C} instead.",
    );
    let nexus = compiled(
        "Planar Nexus",
        "Land",
        "",
        "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.",
    );
    let cloudpost = compiled(
        "Cloudpost",
        "Land — Locus",
        "",
        "This land enters tapped.\n{T}: Add {C} for each Locus on the battlefield.",
    );
    let coffers = compiled(
        "Cabal Coffers",
        "Land",
        "",
        "{2}, {T}: Add {B} for each Swamp you control.",
    );
    let urborg = compiled(
        "Urborg, Tomb of Yawgmoth",
        "Legendary Land",
        "",
        "Each land is a Swamp in addition to its other land types.",
    );
    let mut engine = board(vec![plant.clone(), cloudpost.clone(), tower()], vec![]);
    assert_eq!(mana(&engine, "p0-0"), ["C"]);
    assert_eq!(mana(&engine, "p0-1"), ["C"]);
    // The Nexus is a Mine, a Power-Plant, a Tower and a Locus.
    let nexus = test_instance("nexus", nexus, "player-0");
    engine.state.players[0].battlefield.push(nexus);
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-0"), ["CC"]);
    assert_eq!(mana(&engine, "p0-1"), ["CC"]);
    assert_eq!(mana(&engine, "p0-2"), ["CCC"]);
    lists_are_computed(&mut engine);

    let mut engine = board(vec![coffers, urborg, tower()], vec![tower()]);
    assert_eq!(mana(&engine, "p0-0"), ["B", "BBB"]);
    engine.state.players[1]
        .battlefield
        .push(test_instance("magus", magus(), "player-1"));
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert_eq!(mana(&engine, "p0-0"), ["R"]);
    lists_are_computed(&mut engine);
}

const NEXUS: &str = "This land is every nonbasic land type. (Nonbasic land types include Cave, Desert, Gate, Lair, Locus, Mine, Power-Plant, Sphere, Tower, and Urza's.)\n{T}: Add {C}.\n{1}, {T}: Add one mana of any color.";

/// CR 604.3: "This land is every nonbasic land type" defines a
/// characteristic, so a search or a count reads those types in every zone;
/// it gives no basic land type, and a set type replaces them in play.
#[test]
fn a_land_of_every_nonbasic_type_has_them_in_every_zone() {
    let nexus = || compiled("Planar Nexus", "Land", "", NEXUS);
    let is = |subtype: &str| json!({ "kind": "subtypeContains", "value": subtype });
    let printed = nexus();
    for subtype in [
        "Cave",
        "Desert",
        "Gate",
        "Lair",
        "Locus",
        "Mine",
        "Power-Plant",
        "Sphere",
        "Tower",
        "Town",
        "Urza's",
    ] {
        assert!(matches_card_filter(&printed, &is(subtype)), "{subtype}");
    }
    for subtype in ["Forest", "Island", "Mountain", "Plains", "Swamp", "Elf"] {
        assert!(!matches_card_filter(&printed, &is(subtype)), "{subtype}");
    }
    assert!(!matches_card_filter(&tower(), &is("Locus")));

    let mut engine = board(vec![nexus()], vec![]);
    let locus = |engine: &GameEngine| {
        let permanent = &engine.state.players[0].battlefield[0];
        engine.permanent_matches_effective_filter(permanent, &is("Locus"))
    };
    assert!(locus(&engine));
    engine.state.players[1]
        .battlefield
        .push(test_instance("magus", magus(), "player-1"));
    engine.admit_explicit_test_fixture_objects().unwrap();
    assert!(!locus(&engine), "a Mountain and nothing else");
}

/// Glimmerpost counts itself, a Planar Nexus on either side and no other land.
#[test]
fn life_for_each_locus_counts_a_land_of_every_nonbasic_type() {
    let glimmerpost = compiled(
        "Glimmerpost",
        "Land \u{2014} Locus",
        "",
        "When this land enters, you gain 1 life for each Locus on the battlefield.\n{T}: Add {C}.",
    );
    let nexus = || compiled("Planar Nexus", "Land", "", NEXUS);
    let mut engine = board(vec![nexus(), tower()], vec![nexus()]);
    engine.state.players[0]
        .hand
        .push(test_instance("post", glimmerpost, "player-0"));
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    let before = engine.state.players[0].life;
    let play = engine
        .try_legal_priority_actions(0)
        .unwrap()
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("post"))
        .expect("the land can be played");
    engine
        .apply_priority_action(&play, &mut EmeritusDecisionProvider)
        .expect("the land is played");
    engine
        .commit_pending_triggered_targets(&mut EmeritusDecisionProvider)
        .unwrap();
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .unwrap();
    }
    assert_eq!(engine.state.players[0].life, before + 3);
}

fn harbinger() -> CardDefinition {
    compiled(
        "Harbinger of the Seas",
        "Creature \u{2014} Merfolk Wizard",
        "{1}{U}{U}",
        "Nonbasic lands are Islands.",
    )
}

fn urzas_saga() -> CardDefinition {
    compiled(
        "Urza's Saga",
        "Enchantment Land \u{2014} Urza's Saga",
        "",
        "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI \u{2014} This Saga gains \"{T}: Add {C}.\"\nII \u{2014} This Saga gains \"{2}, {T}: Create a 0/0 colorless Construct artifact creature token with 'This token gets +1/+1 for each artifact you control.'\"\nIII \u{2014} Search your library for an artifact card with mana cost {0} or {1}, put it onto the battlefield, then shuffle.",
    )
}

/// The land once it was played beside those permanents.
fn played(definition: CardDefinition, others: Vec<CardDefinition>) -> GameEngine {
    let mut engine = board(vec![], others);
    engine.state.players[0].hand = vec![test_instance("land", definition, "player-0")];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    let play = engine
        .try_legal_priority_actions(0)
        .unwrap()
        .into_iter()
        .find(|action| action.card_instance_id.as_deref() == Some("land"))
        .expect("the land can be played");
    engine
        .apply_priority_action(&play, &mut EmeritusDecisionProvider)
        .expect("the land is played");
    engine
}

fn moons() -> [CardDefinition; 3] {
    let moon = compiled("Blood Moon", "Enchantment", "{2}{R}", BLOOD_MOON);
    [moon, magus(), harbinger()]
}

/// CR 614.12: a land enters as it would exist on the battlefield, so what
/// its lost rules text says about its entry does not apply, and is not
/// made up for later.
#[test]
fn a_land_enters_without_the_replacements_of_the_text_it_loses() {
    let bog = || {
        compiled(
            "Plain Bog",
            "Land",
            "",
            "This land enters tapped.\n{T}: Add {B}.",
        )
    };
    let depths = || {
        compiled(
            "Dark Depths",
            "Legendary Snow Land",
            "",
            "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
        )
    };
    let ice = |engine: &GameEngine| {
        let land = &engine.state.players[0].battlefield[0];
        land.counters.get("ice").copied().unwrap_or(0)
    };
    assert!(played(bog(), vec![]).state.players[0].battlefield[0].tapped);
    assert_eq!(ice(&played(depths(), vec![])), 10);
    for moon in moons() {
        let name = moon.name.clone();
        let engine = played(bog(), vec![moon.clone()]);
        assert!(!engine.state.players[0].battlefield[0].tapped, "{name}");
        let mut engine = played(depths(), vec![moon]);
        assert_eq!(ice(&engine), 0, "{name}");
        engine.state.players[1].battlefield.clear();
        assert_eq!(ice(&engine), 0, "{name} left");
    }
}

/// CR 714.3-714.4: a Saga without a chapter ability gets no lore counter
/// and is not sacrificed.
#[test]
fn a_saga_without_chapters_gets_no_lore_and_is_not_sacrificed() {
    let lore = |engine: &GameEngine| {
        let saga = &engine.state.players[0].battlefield[0];
        saga.counters.get("lore").copied().unwrap_or(0)
    };
    assert_eq!(lore(&played(urzas_saga(), vec![])), 1);
    for moon in moons() {
        let name = moon.name.clone();
        let mut engine = played(urzas_saga(), vec![moon]);
        assert_eq!(lore(&engine), 0, "{name}");
        assert!(engine.state.stack.is_empty(), "{name}");
        engine
            .advance_active_player_sagas(&mut EmeritusDecisionProvider)
            .unwrap();
        assert_eq!(lore(&engine), 0, "{name}");
        assert_eq!(
            engine.put_counters_on_permanent("land", "lore", 3),
            3,
            "{name}"
        );
        assert!(engine.state.stack.is_empty(), "{name}: no chapter");
        assert!(engine.completed_sagas_ready_to_sacrifice().is_empty());
        engine.state.players[1].battlefield.clear();
        assert_eq!(engine.completed_sagas_ready_to_sacrifice(), ["land"]);
    }
}

/// CR 305.7: the land keeps the ability a resolved effect gave it.
#[test]
fn a_saga_keeps_what_its_chapter_gave_it() {
    let mut engine = played(urzas_saga(), vec![]);
    engine
        .commit_pending_triggered_targets(&mut EmeritusDecisionProvider)
        .unwrap();
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("chapter I gives the mana ability");
    assert_eq!(mana(&engine, "land"), ["C"]);
    for (moon, symbol) in moons().into_iter().zip(["R", "R", "U"]) {
        engine.state.players[1].battlefield = vec![test_instance("moon", moon, "player-1")];
        engine.admit_explicit_test_fixture_objects().unwrap();
        assert_eq!(mana(&engine, "land"), ["C", symbol]);
        lists_are_computed(&mut engine);
    }
}
