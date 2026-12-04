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

/// Puts `spell` on the stack as `caster`'s cast spell and publishes its
/// cast triggers; returns the instance ids of the triggered sources.
fn cast_and_publish(engine: &mut GameEngine, caster: &str, spell: CardDefinition) -> Vec<String> {
    let before = engine.state.stack.len();
    engine.state.stack.push(StackObject {
        id: format!("stack:{}", spell.id),
        controller: caster.to_string(),
        card: test_instance(&spell.id, spell.clone(), caster),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine.record_event(
        "spellCast",
        Some(caster.to_string()),
        Some(spell.id.clone()),
        json!({"typeLine": spell.type_line, "cardName": spell.name}),
    );
    engine.enqueue_spell_cast_triggers(caster, &spell, &BTreeMap::new());
    engine.state.stack[before + 1..]
        .iter()
        .map(|object| object.card.instance_id.clone())
        .collect()
}

const EDGAR_MARKOV: &str = "Eminence \u{2014} Whenever you cast another Vampire spell, if Edgar Markov is in the command zone or on the battlefield, create a 1/1 black Vampire creature token.\nFirst strike, haste\nWhenever Edgar Markov attacks, put a +1/+1 counter on each Vampire you control.";

fn edgar() -> CardInstance {
    let mut edgar = test_instance(
        "edgar",
        test_definition("edgar", "Legendary Creature \u{2014} Vampire Knight"),
        "player-0",
    );
    edgar.definition.name = "Edgar Markov".to_string();
    edgar.definition.rules = parsed_rules(
        "Edgar Markov",
        "Legendary Creature \u{2014} Vampire Knight",
        EDGAR_MARKOV,
    );
    edgar
}

fn vampire_tokens(engine: &GameEngine) -> usize {
    engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.type_line.contains("Vampire") && card.definition.is_token)
        .count()
}

/// Edgar Markov's eminence (CR 113.6, 903.3): from the command zone his
/// owner's Vampire spell triggers it exactly once and the trigger creates
/// the token; on the battlefield the same cast triggers it once too (the
/// battlefield publication, not a second command-zone one); a non-Vampire
/// spell triggers nothing.
#[test]
fn an_eminence_trigger_fires_once_from_the_command_zone_and_resolves() {
    let vampire = test_definition("bloodline", "Creature \u{2014} Vampire");
    let mut engine = test_engine(2);
    engine.state.players[0].command_zone.push(edgar());
    assert_eq!(
        cast_and_publish(&mut engine, "player-0", vampire.clone()),
        vec!["edgar".to_string()]
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(3))
        .expect("the eminence trigger resolves");
    assert_eq!(vampire_tokens(&engine), 1);

    let mut engine = test_engine(2);
    engine.state.players[0].command_zone.push(edgar());
    let human = test_definition("villager", "Creature \u{2014} Human");
    assert!(cast_and_publish(&mut engine, "player-0", human).is_empty());
    assert!(
        cast_and_publish(&mut engine, "player-1", vampire.clone()).is_empty(),
        "an opponent's Vampire spell is not `you cast`"
    );

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(edgar());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert_eq!(
        cast_and_publish(&mut engine, "player-0", vampire),
        vec!["edgar".to_string()],
        "the battlefield incarnation triggers once"
    );
}

const DEEP_SEA_KRAKEN: &str = "This creature can't be blocked.\nSuspend 9\u{2014}{2}{U} (Rather than cast this card from your hand, you may pay {2}{U} and exile it with nine time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost. It has haste.)\nWhenever an opponent casts a spell, if this card is suspended, remove a time counter from it.";

/// Deep-Sea Kraken suspended in exile (CR 702.62b, 113.6k): an opponent's
/// spell triggers its exile rule exactly once (the suspended-card cast
/// publication skips a rule the card-zone observers read, so it is never
/// published twice) and the trigger removes one time counter. The owner's
/// own spell triggers nothing.
#[test]
fn a_suspended_card_trigger_fires_once_from_exile_and_resolves() {
    let rules = parsed_rules(
        "Deep-Sea Kraken",
        "Creature \u{2014} Kraken",
        DEEP_SEA_KRAKEN,
    );
    assert!(
        rules
            .iter()
            .any(|rule| { crate::engine::zone_of_function::card_zone_trigger_rule(rule, "exile") }),
        "the cast observer functions in exile"
    );
    let suspended = || {
        let mut kraken = creature("kraken", "6");
        kraken.definition.rules = rules.clone();
        kraken.counters.insert("time".to_string(), 3);
        kraken.flags.insert("suspended".to_string(), true);
        kraken
    };
    let spell = test_definition("opt", "Instant");
    let mut engine = test_engine(2);
    engine.state.players[0].exile.push(suspended());
    assert_eq!(
        cast_and_publish(&mut engine, "player-1", spell.clone()),
        vec!["kraken".to_string()],
        "one publication of the exile rule"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(4))
        .expect("the time counter is removed");
    assert_eq!(
        engine.state.players[0].exile[0].counters.get("time"),
        Some(&2)
    );

    let mut engine = test_engine(2);
    engine.state.players[0].exile.push(suspended());
    assert!(
        cast_and_publish(&mut engine, "player-0", spell).is_empty(),
        "its owner's spell is not an opponent's"
    );
}

/// Dáin Ironfoot's Axe: `create a colorless Equipment artifact token named
/// Axe with "Equipped creature gets +1/+0" and equip {2}.` The created
/// token has the printed equip ability of its definition (CR 111.4,
/// 702.6a): its controller pays {2} at sorcery speed to attach it, and the
/// equipped creature gets +1/+0.
#[test]
fn a_created_equipment_token_equips_for_its_printed_cost() {
    let rule = executable_rule(
        "Axe Smith",
        "Creature \u{2014} Dwarf",
        "When this creature enters, create a colorless Equipment artifact token named Axe with \"Equipped creature gets +1/+0\" and equip {2}.",
        0,
    );
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = vec![creature("bearer", "2")];
    for index in 0..2 {
        engine.state.players[0].battlefield.push(mana_source(
            &format!("mountain-{index}"),
            "Basic Land \u{2014} Mountain",
            "{R}",
            None,
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object("stack:smith", creature("smith", "1"), "triggeredAbility"),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(5),
    )
    .expect("the token is created");
    let axe = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.name == "Axe")
        .expect("the Axe token")
        .instance_id
        .clone();
    let equip = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.card_instance_id.as_deref() == Some(axe.as_str())
                && action.decisions.get("equip") == Some(&Value::Bool(true))
        })
        .expect("two lands pay the token's equip {2}");
    engine
        .apply_priority_action(&equip, &mut RandomAi::seeded(5))
        .expect("equip is activated");
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|card| card.instance_id.starts_with("mountain"))
            .all(|land| land.tapped),
        "equip {{2}} was paid"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(5))
        .expect("equip resolves");
    let attached = engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == axe)
        .and_then(|card| card.attached_to.clone());
    assert_eq!(attached.as_deref(), Some("bearer"));
    assert_eq!(current_power(&engine, "bearer"), 3);
}

/// Shadow of Doubt: `Players can't search libraries this turn.` The
/// resolved spell installs a prohibition the search check reads like a
/// static one (CR 611.2a, 701.23), and it ends with the turn.
#[test]
fn a_this_turn_search_prohibition_reaches_the_search_check() {
    let rules = parsed_rules(
        "Shadow of Doubt",
        "Instant",
        "({U/B} can be paid with either {U} or {B}.)\nPlayers can't search libraries this turn.\nDraw a card.",
    );
    let prohibition = rules
        .iter()
        .find(|rule| rule.to_string().contains("searchLibraries"))
        .expect("the prohibition rule")
        .clone();
    let mut engine = test_engine(2);
    let shadow = test_instance("shadow", test_definition("shadow", "Instant"), "player-1");
    execute_effects_at_resolution_start(
        &mut engine,
        &prohibition["effects"],
        &stack_object("stack:shadow", shadow, "spellAbility"),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(6),
    )
    .expect("the prohibition is installed");
    assert!(engine.player_action_prohibited("player-0", "searchLibraries"));
    let battlefield_before = engine.state.players[0].battlefield.len();
    search_for_land(&mut engine).expect("the prohibited search still resolves");
    assert_eq!(
        engine.state.players[0].battlefield.len(),
        battlefield_before
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "librarySearchProhibited")
    );

    engine.state.turn_number += 1;
    assert!(
        !engine.player_action_prohibited("player-0", "searchLibraries"),
        "the prohibition ended with its turn"
    );
    search_for_land(&mut engine).expect("the search resolves");
    assert_eq!(
        engine.state.players[0].battlefield.len(),
        battlefield_before + 1
    );
}

/// Lena's threshold is her last known power (CR 608.2h), which includes
/// continuous effects: with `Legendary creatures you control get +2/+0`
/// a 3-power Lena sacrificed as the cost compares with 5, so the 4-power
/// creature gains indestructible and the 5-power one does not.
#[test]
fn a_source_bound_collection_reads_the_sacrificed_sources_last_known_power() {
    let lena_text = "Sacrifice Lena: Creatures you control with power less than Lena's power gain indestructible until end of turn.";
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    let mut lena = creature("lena", "3");
    lena.definition.name = "Lena, Selfless Champion".to_string();
    lena.definition.type_line = "Legendary Creature \u{2014} Human Knight".to_string();
    lena.definition.rules = parsed_rules(
        "Lena, Selfless Champion",
        "Legendary Creature \u{2014} Human Knight",
        lena_text,
    );
    let mut banner = test_instance(
        "banner",
        test_definition("banner", "Enchantment"),
        "player-0",
    );
    banner.definition.rules = parsed_rules(
        "Banner Probe",
        "Enchantment",
        "Legendary creatures you control get +2/+0.",
    );
    engine.state.players[0].battlefield = vec![lena, banner];
    for (id, power) in [("small", "2"), ("middle", "4"), ("large", "5")] {
        engine.state.players[0]
            .battlefield
            .push(creature(id, power));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    assert_eq!(current_power(&engine, "lena"), 5, "the anthem applies");
    let activation = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("lena")
        })
        .expect("Lena's sacrifice ability is offered");
    engine
        .apply_priority_action(&activation, &mut RandomAi::seeded(7))
        .expect("Lena is sacrificed as the cost");
    assert!(engine.permanent_position("lena").is_none());
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the ability resolves");
    assert!(has_keyword(&engine, "small", "indestructible"));
    assert!(has_keyword(&engine, "middle", "indestructible"));
    assert!(!has_keyword(&engine, "large", "indestructible"));
}
