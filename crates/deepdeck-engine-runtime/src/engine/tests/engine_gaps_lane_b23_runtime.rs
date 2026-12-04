//! Runtime proofs of the batch 23 engine-gap primitives:
//!
//! - a search prohibition (`Players can't search libraries`, CR 701.23)
//!   empties the search's selection and records no search, while the rest
//!   of the program still happens;
//! - a named permanent set (`those creatures` of a batch trigger, `each of
//!   them` of a bound selection) is read when its action happens and skips
//!   members that left the battlefield (CR 400.7);
//! - a non-target collection compared with the source (`with power less
//!   than Lena's power`) binds the source's value before its domain runs
//!   (CR 608.2h);
//! - card-zone observers in exile (suspend) and the command zone
//!   (eminence) publish their printed triggered rules (CR 113.6).
//!
//! The parser side is pinned by the parser fixture
//! `engine-gaps-batch23.json`.
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    parsed_rules_with_cost(name, type_line, None, oracle_text)
}

/// The card's own mana cost declares a spell face's X (CR 107.3, 601.2b).
fn parsed_rules_with_cost(
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    oracle_text: &str,
) -> Vec<Value> {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: mana_cost.map(str::to_string),
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .collect()
}

fn executable_rule(name: &str, type_line: &str, oracle_text: &str, ability: usize) -> Value {
    let rule = parsed_rules(name, type_line, oracle_text)[ability].clone();
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn stack_object(id: &str, card: CardInstance, kind: &str) -> StackObject {
    StackObject {
        id: id.to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(kind.to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn creature(id: &str, power: &str) -> CardInstance {
    let mut definition = test_definition(id, "Creature \u{2014} Soldier");
    definition.power = Some(power.to_string());
    definition.toughness = Some(power.to_string());
    test_instance(id, definition, "player-0")
}

fn current_power(engine: &GameEngine, id: &str) -> i32 {
    GameEngine::effective_power_toughness(&engine.state)[id].current_power
}

fn has_keyword(engine: &GameEngine, instance_id: &str, keyword: &str) -> bool {
    let (player, index) = engine
        .permanent_position(instance_id)
        .expect("the permanent is on the battlefield");
    let permanent = engine.state.players[player].battlefield[index].clone();
    engine.permanent_has_keyword(&permanent, keyword)
}

/// Every real card of the lane compiles to rules the runtime executes:
/// none is approximated by an unsupported or partially read rule.
#[test]
fn the_engine_gap_cards_compile_to_executable_rules() {
    let cards = [
        (
            "Mindlock Orb",
            "Artifact",
            "Players can't search libraries.",
        ),
        (
            "Shadow of Doubt",
            "Instant",
            "({U/B} can be paid with either {U} or {B}.)\nPlayers can't search libraries this turn.\nDraw a card.",
        ),
        (
            "Simoon",
            "Instant",
            "Simoon deals 1 damage to each creature target opponent controls.",
        ),
        (
            "Corpse Augur",
            "Creature \u{2014} Zombie Wizard",
            "When this creature dies, you draw X cards and you lose X life, where X is the number of creature cards in target player's graveyard.",
        ),
        (
            "Lightmine Field",
            "Enchantment",
            "Whenever one or more creatures attack, this enchantment deals damage to each of those creatures equal to the number of attacking creatures.",
        ),
        (
            "Champions from Beyond",
            "Enchantment",
            "When this enchantment enters, create X 1/1 colorless Hero creature tokens.\nLight Party \u{2014} Whenever you attack with four or more creatures, scry 2, then draw a card.\nFull Party \u{2014} Whenever you attack with eight or more creatures, those creatures get +4/+4 until end of turn.",
        ),
        (
            "Lena, Selfless Champion",
            "Legendary Creature \u{2014} Human Knight",
            "When Lena enters, create a 1/1 white Soldier creature token for each nontoken creature you control.\nSacrifice Lena: Creatures you control with power less than Lena's power gain indestructible until end of turn.",
        ),
        (
            "Sigardian Zealot",
            "Creature \u{2014} Human Cleric",
            "At the beginning of combat on your turn, choose any number of creatures with different powers. Each of them gets +X/+X and gains vigilance until end of turn, where X is this creature's power.",
        ),
        (
            "Edgar Markov",
            "Legendary Creature \u{2014} Vampire Knight",
            "Eminence \u{2014} Whenever you cast another Vampire spell, if Edgar is in the command zone or on the battlefield, create a 1/1 black Vampire creature token.\nFirst strike, haste\nWhenever Edgar attacks, put a +1/+1 counter on each Vampire you control.",
        ),
        (
            "Deep-Sea Kraken",
            "Creature \u{2014} Kraken",
            "This creature can't be blocked.\nSuspend 9\u{2014}{2}{U} (Rather than cast this card from your hand, you may pay {2}{U} and exile it with nine time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost. It has haste.)\nWhenever an opponent casts a spell, if this card is suspended, remove a time counter from it.",
        ),
    ];
    for (name, type_line, oracle_text) in cards {
        // Champions from Beyond's {X} comes from its mana cost.
        let mana_cost = (name == "Champions from Beyond").then_some("{X}{W}{W}");
        for rule in parsed_rules_with_cost(name, type_line, mana_cost, oracle_text) {
            assert!(rule_is_executable(&rule), "{name}: {rule:#}");
        }
    }
}

const SEARCH_FOR_LAND: &str =
    "Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.";

/// Finds the first card the search offers, when it offers any.
struct TakeFirstCard;
impl DecisionProvider for TakeFirstCard {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
    fn choose_card_instance_ids(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        match request.choice.as_ref() {
            Some(DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            }) => Ok(candidate_card_instance_ids
                .iter()
                .take(1)
                .cloned()
                .collect()),
            _ => Ok(Vec::new()),
        }
    }
}

fn search_for_land(engine: &mut GameEngine) -> Result<(), EngineError> {
    let spell = executable_rule("Test Search", "Sorcery", SEARCH_FOR_LAND, 0);
    let source = test_instance("search", test_definition("search", "Sorcery"), "player-0");
    let object = stack_object("stack:search", source, "spellAbility");
    execute_effects_at_resolution_start(
        engine,
        &spell["effects"],
        &object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut TakeFirstCard,
    )
}

/// The searcher finds nothing under Mindlock Orb and no search is
/// recorded; the library is still shuffled and the spell still resolves.
#[test]
fn a_search_prohibition_finds_nothing_but_keeps_the_rest_of_the_program() {
    let orb_rules = parsed_rules(
        "Mindlock Orb",
        "Artifact",
        "Players can't search libraries.",
    );
    let mut engine = test_engine(2);
    let mut orb = test_instance("orb", test_definition("orb", "Artifact"), "player-1");
    orb.definition.rules = orb_rules;
    engine.state.players[1].battlefield.push(orb);
    let battlefield_before = engine.state.players[0].battlefield.len();
    let library_before = engine.state.players[0].library.len();

    search_for_land(&mut engine).expect("the prohibited search still resolves");

    assert_eq!(
        engine.state.players[0].battlefield.len(),
        battlefield_before
    );
    assert_eq!(engine.state.players[0].library.len(), library_before);
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearchProhibited")
    );
}

/// Near miss: without the prohibition the same program finds the land.
#[test]
fn an_unprohibited_search_finds_its_card() {
    let mut engine = test_engine(2);
    let battlefield_before = engine.state.players[0].battlefield.len();
    search_for_land(&mut engine).expect("the search resolves");
    assert_eq!(
        engine.state.players[0].battlefield.len(),
        battlefield_before + 1
    );
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearchProhibited")
    );
}

const SEARCH_GRAVEYARD_AND_LIBRARY: &str = "Search your graveyard and/or library for a creature card and put it onto the battlefield. If you search your library this way, shuffle.";

/// Runs the graveyard-and/or-library search with the first option (`Search
/// your library`) and the first offered card, under Mindlock Orb.
fn prohibited_graveyard_and_library_search(graveyard_creature: bool) -> GameEngine {
    let spell = executable_rule("Test Search", "Sorcery", SEARCH_GRAVEYARD_AND_LIBRARY, 0);
    let mut engine = test_engine(2);
    let mut orb = test_instance("orb", test_definition("orb", "Artifact"), "player-1");
    orb.definition.rules = parsed_rules(
        "Mindlock Orb",
        "Artifact",
        "Players can't search libraries.",
    );
    engine.state.players[1].battlefield.push(orb);
    engine.state.players[0].library.insert(
        0,
        test_instance(
            "library-bear",
            test_definition("library-bear", "Creature \u{2014} Bear"),
            "player-0",
        ),
    );
    if graveyard_creature {
        engine.state.players[0].graveyard.push(test_instance(
            "graveyard-bear",
            test_definition("graveyard-bear", "Creature \u{2014} Bear"),
            "player-0",
        ));
    }
    let source = test_instance("search", test_definition("search", "Sorcery"), "player-0");
    let object = stack_object("stack:search", source, "spellAbility");
    execute_effects_at_resolution_start(
        &mut engine,
        &spell["effects"],
        &object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut TakeFirstCard,
    )
    .expect("the prohibited search still resolves");
    engine
}

/// CR 701.23: a prohibition forbids only the library search. A search of
/// the graveyard and/or library still finds a graveyard card, never the
/// library's card, and records no library search.
#[test]
fn a_search_prohibition_still_lets_other_searched_zones_be_searched() {
    let engine = prohibited_graveyard_and_library_search(true);
    let on_battlefield = |id: &str| {
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == id)
    };
    assert!(
        on_battlefield("graveyard-bear"),
        "the graveyard is searched"
    );
    assert!(!on_battlefield("library-bear"), "the library is not");
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "library-bear")
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearchProhibited")
    );
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearched")
    );
}

/// Near miss: with no graveyard match the prohibited search finds nothing.
#[test]
fn a_search_prohibition_with_no_other_zone_match_finds_nothing() {
    let engine = prohibited_graveyard_and_library_search(false);
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .any(|card| card.instance_id == "library-bear")
    );
    assert!(
        !engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "library-bear")
    );
}

const FULL_PARTY: &str = "Whenever you attack with eight or more creatures, those creatures get +4/+4 until end of turn.";

fn full_party_trigger(members: Option<Value>) -> StackObject {
    let source = test_instance(
        "champions",
        test_definition("champions", "Enchantment"),
        "player-0",
    );
    let mut trigger = stack_object("stack:full-party", source, "triggeredAbility");
    if let Some(members) = members {
        trigger
            .decisions
            .insert("triggeringPermanentIds".to_string(), members);
    }
    trigger
}

/// `those creatures` reads the event's matched set when the trigger
/// resolves: a member that left the battlefield is skipped, a creature the
/// event did not match is unaffected.
#[test]
fn a_batch_event_set_affects_only_its_members_still_on_the_battlefield() {
    let rule = executable_rule("Test Party", "Enchantment", FULL_PARTY, 0);
    let mut engine = test_engine(2);
    for id in ["first", "second", "bystander"] {
        engine.state.players[0].battlefield.push(creature(id, "2"));
    }
    let trigger = full_party_trigger(Some(json!(["first", "second", "left"])));
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &trigger,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(1),
    )
    .expect("the departed member is skipped, not an error");
    assert_eq!(current_power(&engine, "first"), 6);
    assert_eq!(current_power(&engine, "second"), 6);
    assert_eq!(current_power(&engine, "bystander"), 2);
}

/// A trigger whose event recorded no set is refused, never read as empty.
#[test]
fn a_batch_event_set_the_event_never_recorded_is_refused() {
    let rule = executable_rule("Test Party", "Enchantment", FULL_PARTY, 0);
    let mut engine = test_engine(2);
    engine.state.players[0]
        .battlefield
        .push(creature("first", "2"));
    let result = execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &full_party_trigger(None),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(1),
    );
    assert!(result.is_err());
    assert_eq!(current_power(&engine, "first"), 2);
}

/// Lena's threshold is her power when the ability resolves (her last
/// known value after being sacrificed): power 2 is less than 3, power 3
/// and 4 are not.
#[test]
fn a_source_bound_collection_compares_with_the_source_value() {
    let rule = executable_rule(
        "Lena, Selfless Champion",
        "Legendary Creature \u{2014} Human Knight",
        "Sacrifice Lena: Creatures you control with power less than Lena's power gain indestructible until end of turn.",
        0,
    );
    let mut engine = test_engine(2);
    for (id, power) in [("small", "2"), ("equal", "3"), ("large", "4")] {
        engine.state.players[0]
            .battlefield
            .push(creature(id, power));
    }
    let lena = creature("lena", "3");
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object("stack:lena", lena, "activatedAbility"),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(2),
    )
    .expect("the source value is bound");
    assert!(has_keyword(&engine, "small", "indestructible"));
    assert!(!has_keyword(&engine, "equal", "indestructible"));
    assert!(!has_keyword(&engine, "large", "indestructible"));
}

const EMINENCE: &str = "Eminence \u{2014} Whenever you cast another Vampire spell, if Edgar is in the command zone or on the battlefield, create a 1/1 black Vampire creature token.";

/// A commander in its owner's command zone observes a cast with its
/// eminence rule; the same card in the library observes nothing.
#[test]
fn an_eminence_commander_observes_from_the_command_zone_only() {
    let rules = parsed_rules(
        "Edgar Markov",
        "Legendary Creature \u{2014} Vampire Knight",
        EMINENCE,
    );
    assert!(crate::engine::card_zone_observers::command_zone_eminence_rule(&rules[0]));
    let mut engine = test_engine(2);
    let mut edgar = test_instance(
        "edgar",
        test_definition("edgar", "Legendary Creature \u{2014} Vampire Knight"),
        "player-0",
    );
    edgar.definition.rules = rules;
    engine.state.players[0].command_zone.push(edgar.clone());
    let sources = engine.card_zone_observer_sources();
    assert!(
        sources
            .iter()
            .any(|(card, zone)| card.instance_id == "edgar" && *zone == "commandZone")
    );

    engine.state.players[0].command_zone.clear();
    engine.state.players[0].library.push(edgar);
    assert!(
        engine
            .card_zone_observer_sources()
            .iter()
            .all(|(card, _)| card.instance_id != "edgar")
    );
}

/// A suspended card's exile rule is an observer source controlled by its
/// owner; a card in exile without such a rule is not.
#[test]
fn a_suspended_card_observes_from_exile() {
    let rules = parsed_rules(
        "Test Kraken",
        "Creature \u{2014} Kraken",
        "Whenever an opponent casts a spell, if this card is suspended, remove a time counter from it.",
    );
    let mut engine = test_engine(2);
    let mut kraken = creature("kraken", "6");
    kraken.definition.rules = rules;
    kraken.controller = "player-1".to_string();
    engine.state.players[0].exile.push(kraken);
    engine.state.players[0]
        .exile
        .push(creature("plain-exile", "2"));
    let sources = engine.card_zone_observer_sources();
    let kraken = sources
        .iter()
        .find(|(card, _)| card.instance_id == "kraken")
        .expect("the suspended card observes from exile");
    assert_eq!(kraken.1, "exile");
    assert_eq!(kraken.0.controller, "player-0");
    assert!(
        sources
            .iter()
            .all(|(card, _)| card.instance_id != "plain-exile")
    );
}
