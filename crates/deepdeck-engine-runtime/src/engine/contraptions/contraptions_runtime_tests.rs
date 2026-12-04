//! Runtime proofs of the Contraption sub-game (Unstable): the deck built
//! from the deck list, assembling onto a chosen sprocket, the CRANK! counter
//! cycling through the three sprockets, and crank abilities triggering only
//! for the Contraptions of the current sprocket that their controller
//! cranks. The real-card rows compile the printed Oracle text and execute
//! the compiled rules.
use super::*;
use crate::oracle::{OracleCardParseRequest, parse_oracle_card};

/// Takes the option at a fixed index of every decision (the last one when
/// fewer are offered).
struct OptionAt(usize);

impl DecisionProvider for OptionAt {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(self.0.min(request.options.len().saturating_sub(1)))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{0}".to_string(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    }
}

fn instance(id: &str, definition: CardDefinition, controller: &str) -> CardInstance {
    let mut card = card_instance(controller, &definition, 0);
    card.instance_id = id.to_string();
    card.controller = controller.to_string();
    card
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn gain_life(amount: i64) -> Value {
    json!({
        "kind": "gainLife",
        "player": controller(),
        "amount": { "kind": "integer", "value": amount },
    })
}

fn crank_rule(effects: Value) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "contraptionCranked", "contraption": { "kind": "self" } },
        "effects": effects,
    })
}

/// A Contraption whose crank ability gains 1 life.
fn contraption(id: &str) -> CardDefinition {
    let mut card = definition(id, "Artifact \u{2014} Contraption");
    card.rules.push(crank_rule(json!([gain_life(1)])));
    card
}

/// Player 0's deck list holds `contraptions` beside twelve basic lands.
fn engine_with_contraptions(contraptions: Vec<CardDefinition>) -> GameEngine {
    let filler = definition("filler", "Basic Land \u{2014} Plains");
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| {
                    let mut cards = vec![filler.clone(); 12];
                    if index == 0 {
                        cards.extend(contraptions.iter().cloned());
                    }
                    PlayerDeck {
                        id: format!("player-{index}"),
                        name: format!("Player {index}"),
                        starting_life: 20,
                        cards,
                    }
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2017,
    )
    .expect("contraption test setup is valid")
}

fn stack_object(id: &str, card: CardInstance) -> StackObject {
    StackObject {
        id: id.to_string(),
        controller: card.controller.clone(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn execute(engine: &mut GameEngine, effects: Value, object: &StackObject, option: usize) {
    engine
        .execute_effects(
            &effects,
            object,
            &mut BTreeMap::new(),
            &mut object.decisions.clone(),
            &mut OptionAt(option),
        )
        .expect("the Contraption primitives resolve");
}

fn assemble(count: i64) -> Value {
    json!([{
        "kind": "assembleContraptions",
        "player": controller(),
        "count": { "kind": "integer", "value": count },
    }])
}

fn stacked_sources(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.card.instance_id.clone())
        .collect()
}

fn battlefield_contraptions(engine: &GameEngine) -> Vec<String> {
    engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| is_contraption_card(&card.definition))
        .map(|card| card.instance_id.clone())
        .collect()
}

fn compile(name: &str, type_line: &str, oracle_text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle_text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("contraption-runtime-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// Contraptions form a shuffled supplementary deck of their owner, never
/// part of the library; an Attraction or another artifact is not one.
#[test]
fn contraption_cards_form_the_contraption_deck_and_not_the_library() {
    let engine = engine_with_contraptions(vec![
        contraption("insufferable-syphon"),
        contraption("faerie-aerie"),
    ]);
    assert_eq!(engine.contraption_deck("player-0").len(), 2);
    assert!(engine.contraption_deck("player-1").is_empty());
    assert!(
        engine.state.players[0]
            .library
            .iter()
            .all(|card| !is_contraption_card(&card.definition))
    );
    assert_eq!(engine.state.players[0].library.len(), 12);
    assert!(!is_contraption_card(&definition(
        "attraction",
        "Artifact \u{2014} Attraction"
    )));
    assert!(!is_contraption_card(&definition(
        "creature",
        "Artifact Creature \u{2014} Construct"
    )));
}

/// Assembling moves the top card of the assembler's Contraption deck onto
/// the battlefield under their control, assigned to the sprocket they
/// choose, and publishes one `contraptionAssembled` event per Contraption;
/// an empty deck assembles nothing.
#[test]
fn assembling_assigns_the_chosen_sprocket_and_stops_at_an_empty_deck() {
    let mut engine = engine_with_contraptions(vec![contraption("only-contraption")]);
    let mut watcher = definition("assemble-watcher", "Creature \u{2014} Goblin Rigger");
    watcher.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "contraptionAssembled", "player": controller() },
        "effects": [gain_life(1)],
    })];
    assert!(watcher.rules.iter().all(rule_is_executable));
    engine.state.players[0].battlefield = vec![instance("assemble-watcher", watcher, "player-0")];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let effects = assemble(2);
    assert!(effects.as_array().unwrap().iter().all(effect_supported));
    let spell = instance(
        "work-a-double",
        definition("work-a-double", "Sorcery"),
        "player-0",
    );
    // The option at index 1 is sprocket 2.
    execute(
        &mut engine,
        effects,
        &stack_object("stack:assemble", spell),
        1,
    );

    assert!(engine.contraption_deck("player-0").is_empty());
    let assembled = battlefield_contraptions(&engine);
    assert_eq!(assembled.len(), 1, "two requested, one card left");
    assert_eq!(engine.contraption_sprocket(&assembled[0]), Some(2));
    assert_eq!(
        engine.state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == assembled[0])
            .map(|card| card.controller.as_str()),
        Some("player-0")
    );
    let events = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "contraptionAssembled")
        .count();
    assert_eq!(events, 1);
    assert_eq!(
        stacked_sources(&engine),
        vec!["assemble-watcher".to_string()]
    );
}

/// The assembling permanent of `it assembles a Contraption` is the source;
/// any other assembler, or a player who isn't its controller, is refused.
#[test]
fn a_permanent_assembles_for_its_controller_only() {
    let effect = json!({
        "kind": "assembleContraptions",
        "player": controller(),
        "count": { "kind": "integer", "value": 1 },
        "assembler": { "kind": "self" },
    });
    assert!(effect_supported(&effect));
    let mut wrong_player = effect.clone();
    wrong_player["player"] = json!({ "kind": "eachPlayer" });
    assert!(!effect_supported(&wrong_player));
    let mut extra = effect.clone();
    extra["sprocket"] = json!(1);
    assert!(!effect_supported(&extra));
}

/// The CRANK! counter moves none -> 1 -> 2 -> 3 -> 1 at the beginning of
/// each of its player's precombat main phases; a player outside the
/// Contraption sub-game has no counter.
#[test]
fn the_crank_counter_cycles_through_the_three_sprockets() {
    let mut engine = engine_with_contraptions(vec![contraption("deck-contraption")]);
    engine.state.active_player = 0;
    let mut sprockets = Vec::new();
    for _ in 0..4 {
        engine
            .crank_turn_based_action(&mut OptionAt(0))
            .expect("the turn-based crank resolves");
        sprockets.push(engine.crank_counter("player-0"));
    }
    assert_eq!(sprockets, vec![Some(1), Some(2), Some(3), Some(1)]);
    engine.state.active_player = 1;
    engine
        .crank_turn_based_action(&mut OptionAt(0))
        .expect("no Contraption sub-game for player 1");
    assert_eq!(engine.crank_counter("player-1"), None);
}

/// Only the Contraptions assigned to the sprocket the counter moved to are
/// offered; the ones their controller cranks trigger their own crank
/// abilities, and declining cranks nothing.
#[test]
fn crank_abilities_trigger_only_for_the_current_sprocket() {
    let mut engine = engine_with_contraptions(Vec::new());
    engine.state.active_player = 0;
    engine.state.players[0].battlefield = vec![
        instance("on-sprocket-1", contraption("on-sprocket-1"), "player-0"),
        instance("on-sprocket-2", contraption("on-sprocket-2"), "player-0"),
        instance("opponent-on-1", contraption("opponent-on-1"), "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    for (id, sprocket) in [
        ("on-sprocket-1", 1),
        ("on-sprocket-2", 2),
        ("opponent-on-1", 1),
    ] {
        engine
            .state
            .command_zone_variants
            .contraption_sprockets
            .insert(id.to_string(), sprocket);
    }
    engine.state.stack.clear();

    // Sprocket 1, crank everything offered (the first option).
    engine
        .crank_turn_based_action(&mut OptionAt(0))
        .expect("the turn-based crank resolves");
    assert_eq!(stacked_sources(&engine), vec!["on-sprocket-1".to_string()]);

    // Sprocket 2, decline (the last option is the empty selection).
    engine.state.stack.clear();
    engine
        .crank_turn_based_action(&mut OptionAt(usize::MAX))
        .expect("the turn-based crank resolves");
    assert!(stacked_sources(&engine).is_empty());
    assert_eq!(engine.crank_counter("player-0"), Some(2));
    let cranked = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "contraptionCranked")
        .count();
    assert_eq!(cranked, 1);
}

/// A `whenever you crank a Contraption` observer sees every Contraption its
/// controller cranks; the self form is the Contraption's own ability.
#[test]
fn crank_observers_match_the_acting_player_and_the_contraption_filter() {
    let mut engine = engine_with_contraptions(Vec::new());
    engine.state.active_player = 0;
    let mut watcher = definition("crank-watcher", "Artifact");
    watcher.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "contraptionCranked",
            "player": controller(),
            "where": { "kind": "subtypeContains", "value": "Contraption" },
        },
        "effects": [gain_life(1)],
    })];
    let cranked = instance(
        "plain-contraption",
        definition("plain-contraption", "Artifact \u{2014} Contraption"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![
        instance("crank-watcher", watcher, "player-0"),
        cranked.clone(),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.state.stack.clear();
    engine
        .crank_contraption("player-0", &cranked)
        .expect("the crank resolves");
    assert_eq!(stacked_sources(&engine), vec!["crank-watcher".to_string()]);
}

/// Real cards: each compiled crank ability executes, and the cranked
/// Contraption's printed ability is the one that triggers.
#[test]
fn real_contraption_cards_compile_to_executable_crank_and_assemble_rules() {
    for (name, type_line, text) in [
        (
            "Insufferable Syphon",
            "Artifact \u{2014} Contraption",
            "Whenever you crank this Contraption, target player discards a card.",
        ),
        (
            "Rapid Prototyper",
            "Artifact \u{2014} Contraption",
            "Whenever you crank this Contraption, create an X/X colorless Construct artifact creature token, where X is the number of artifacts you control.",
        ),
        (
            "Widget Contraption",
            "Artifact \u{2014} Contraption",
            "Whenever you crank this Contraption, it assembles a Contraption. (Put the top card of your Contraption deck face up onto one of your sprockets.)",
        ),
        (
            "Steamflogger Temp",
            "Creature \u{2014} Goblin Rigger",
            "{6}, {T}: This creature assembles a Contraption. (Put the top card of your Contraption deck face up onto one of your sprockets.)",
        ),
        (
            "Work a Double",
            "Sorcery",
            "Assemble two Contraptions. (Put the top card of your Contraption deck face up onto one of your sprockets. Then repeat this process.)",
        ),
        // A previously unused combination: the crank event and the
        // optional assemble instruction of the controller.
        (
            "Sibling Contraption",
            "Artifact \u{2014} Contraption",
            "Whenever you crank this Contraption, you may assemble a Contraption.",
        ),
    ] {
        let rules = compile(name, type_line, text);
        assert!(!rules.is_empty(), "{name}");
    }

    // Gift Horse's `the difference between those results` is still a
    // numeric known gap (`contraptions-batch25.json`); a compiled real crank
    // card proves the turn-based crank instead.
    let widget_rules = compile(
        "Widget Contraption",
        "Artifact \u{2014} Contraption",
        "Whenever you crank this Contraption, it assembles a Contraption. (Put the top card of your Contraption deck face up onto one of your sprockets.)",
    );
    let mut card = definition("widget", "Artifact \u{2014} Contraption");
    card.rules = widget_rules;
    let mut engine = engine_with_contraptions(Vec::new());
    engine.state.active_player = 0;
    let widget = instance("widget", card, "player-0");
    engine.state.players[0].battlefield = vec![widget.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .state
        .command_zone_variants
        .contraption_sprockets
        .insert("widget".to_string(), 1);
    engine.state.stack.clear();
    engine
        .crank_turn_based_action(&mut OptionAt(0))
        .expect("the turn-based crank resolves");
    assert_eq!(stacked_sources(&engine), vec!["widget".to_string()]);
}
