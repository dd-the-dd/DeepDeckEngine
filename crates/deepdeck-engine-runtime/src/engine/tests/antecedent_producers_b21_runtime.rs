//! Runtime proofs of the antecedent producers registered in batch 21: the
//! permanent a cast spell becomes receives the counters its cast trigger
//! granted (CR 614.1c, 400.7); the token a populate or an outcome body
//! created is the object a following instruction names (CR 111.1, 608.2c);
//! one creation of several written token bodies binds all of them. The
//! parser side is pinned by the parser fixture
//! `antecedent-producers-batch21.json`.
use super::*;

fn compile(name: &str, type_line: &str, oracle_text: &str, ability: usize) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[ability]
        .rule
        .clone()
        .expect("canonical rule");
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

fn battlefield_permanent(engine: &GameEngine, id: &str) -> Option<CardInstance> {
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == id)
        .cloned()
}

/// `Whenever you cast a creature spell, it enters with an additional +1/+1
/// counter on it`: the trigger records the counter on the spell still on
/// the stack, and the permanent that spell becomes enters with it. Another
/// spell, which the trigger did not name, enters without it.
#[test]
fn a_cast_trigger_grants_entry_counters_to_the_permanent_its_spell_becomes() {
    let rule = compile(
        "Test Nursery",
        "Enchantment",
        "Whenever you cast a creature spell, it enters with an additional +1/+1 counter on it.",
        0,
    );
    let mut engine = test_engine(2);
    let bear = test_instance(
        "bear",
        test_definition("bear", "Creature \u{2014} Bear"),
        "player-0",
    );
    let wolf = test_instance(
        "wolf",
        test_definition("wolf", "Creature \u{2014} Wolf"),
        "player-0",
    );
    engine
        .state
        .stack
        .push(stack_object("stack:wolf", wolf, "spellAbility"));
    engine
        .state
        .stack
        .push(stack_object("stack:bear", bear, "spellAbility"));
    let nursery = test_instance(
        "nursery",
        test_definition("nursery", "Enchantment"),
        "player-0",
    );
    let mut trigger = stack_object("stack:nursery-trigger", nursery, "triggeredAbility");
    trigger
        .decisions
        .insert("triggeringStackId".to_string(), json!("stack:bear"));
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &trigger,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the trigger resolves");
    let spell = engine
        .state
        .stack
        .iter()
        .find(|object| object.id == "stack:bear")
        .expect("the cast spell is still on the stack");
    assert_eq!(
        spell.decisions["spellEntryCounters"],
        json!([{ "counter": "+1/+1", "count": 1 }])
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(6))
        .expect("the bear spell resolves");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(6))
        .expect("the wolf spell resolves");
    let bear = battlefield_permanent(&engine, "bear").expect("the bear entered");
    assert_eq!(bear.counters.get("+1/+1").copied(), Some(1));
    let wolf = battlefield_permanent(&engine, "wolf").expect("the wolf entered");
    assert_eq!(
        wolf.counters.get("+1/+1").copied().unwrap_or(0),
        0,
        "a spell the trigger did not name enters without the counter"
    );
}

/// A spell that left the stack before the trigger resolved is no longer
/// the object the event recorded (CR 400.7): nothing is granted.
#[test]
fn a_cast_trigger_grants_nothing_once_its_spell_left_the_stack() {
    let mut engine = test_engine(2);
    let nursery = test_instance(
        "nursery",
        test_definition("nursery", "Enchantment"),
        "player-0",
    );
    let mut trigger = stack_object("stack:nursery-trigger", nursery, "triggeredAbility");
    trigger
        .decisions
        .insert("triggeringStackId".to_string(), json!("stack:gone"));
    let grant = json!({
        "kind": "addTriggeringSpellEntryCounters",
        "counter": "+1/+1",
        "count": { "kind": "integer", "value": 2 },
    });
    assert!(effect_supported(&grant));
    assert!(!effect_supported(&json!({
        "kind": "addTriggeringSpellEntryCounters",
        "counter": "",
        "count": { "kind": "integer", "value": 2 },
    })));
    execute_effects_at_resolution_start(
        &mut engine,
        &json!([grant]),
        &trigger,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("a departed spell is a rules no-op");
    assert!(engine.state.stack.is_empty());
}

/// `Populate. That token gains flying until end of turn.`: the copy the
/// populate created is the token the next instruction names, not the
/// creature token it copied.
#[test]
fn a_populated_token_is_the_object_the_next_instruction_names() {
    let rule = compile(
        "Test Populous Wings",
        "Sorcery",
        "Populate. That token gains flying until end of turn.",
        0,
    );
    let mut engine = test_engine(2);
    let mut definition = test_definition("soldier", "Token Creature \u{2014} Soldier");
    definition.is_token = true;
    engine.state.players[0]
        .battlefield
        .push(test_instance("soldier", definition, "player-0"));
    let source = test_instance("wings", test_definition("wings", "Sorcery"), "player-0");
    let mut bindings = BTreeMap::new();
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object("stack:wings", source, "spellAbility"),
        &mut bindings,
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the program resolves");
    let Some(RuntimeBinding::Objects(created)) = bindings.get("createdTokens") else {
        panic!("the populated token is bound: {bindings:?}");
    };
    let [created] = created.as_slice() else {
        panic!("populate creates exactly one token: {created:?}");
    };
    assert_ne!(created, "soldier");
    let copy = battlefield_permanent(&engine, created).expect("the copy entered");
    assert!(engine.permanent_has_keyword(&copy, "flying"));
    let original = battlefield_permanent(&engine, "soldier").expect("the original stays");
    assert!(!engine.permanent_has_keyword(&original, "flying"));
}

/// One creation of several written bodies binds every token it created
/// (`bindJoin`), so `those tokens` names all of them (CR 111.1).
#[test]
fn several_written_token_bodies_join_one_created_token_binding() {
    let rule = compile(
        "Test Mixed Muster",
        "Sorcery",
        "Create a 1/1 white Soldier creature token and a 2/2 green Bear creature token. Those tokens gain haste until end of turn.",
        0,
    );
    let mut engine = test_engine(2);
    let source = test_instance("muster", test_definition("muster", "Sorcery"), "player-0");
    let mut bindings = BTreeMap::new();
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object("stack:muster", source, "spellAbility"),
        &mut bindings,
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the program resolves");
    let Some(RuntimeBinding::Objects(created)) = bindings.get("createdTokens") else {
        panic!("the created tokens are bound: {bindings:?}");
    };
    assert_eq!(created.len(), 2, "both written tokens are bound");
    for id in created {
        let token = battlefield_permanent(&engine, id).expect("the token entered");
        assert!(engine.permanent_has_keyword(&token, "haste"), "{id}");
    }
}
