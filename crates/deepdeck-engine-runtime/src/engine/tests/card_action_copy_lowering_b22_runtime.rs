//! Real Oracle text -> primitive IR -> engine behavior for batch 22 card
//! actions: a copy of a card this program exiled, cast without paying its
//! mana cost (CR 707.12, 707.10a); one copy of each card of an object set;
//! a copy of a triggered ability on the stack (CR 707.10); and a reveal
//! that stops on the first card sharing a creature type with its source.
use super::*;

fn parsed_rules(type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Card Action Copy Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn rule_of_kind(rules: &[Value], kind: &str) -> Value {
    rules
        .iter()
        .find(|rule| rule["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("a {kind} rule in {rules:#?}"))
        .clone()
}

fn stack_for(source: &CardInstance, rule: &Value) -> StackObject {
    StackObject {
        id: format!("stack:{}", source.instance_id),
        controller: "player-0".to_string(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// A card whose resolution gains its controller `life`.
fn life_card(id: &str, type_line: &str, life: i64) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": life },
        }],
    })];
    test_instance(id, definition, "player-0")
}

/// Accepts every permission and casts whenever a cast is offered; every
/// other request takes its first option that declines nothing.
struct AcceptAndCast;

impl DecisionProvider for AcceptAndCast {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if let Some(cast) = request
            .options
            .iter()
            .position(|action| action.kind == ActionKind::CastSpell)
        {
            return Ok(cast);
        }
        if request.options.is_empty() {
            return Err(EngineError::new(format!("{} offers no option", request.id)));
        }
        let declines = |action: &LegalAction| {
            action
                .decisions
                .values()
                .any(|value| *value == json!(["Decline"]) || *value == json!(false))
        };
        Ok(request
            .options
            .iter()
            .position(|action| !declines(action))
            .unwrap_or(0))
    }
}

fn effects_of_kind<'a>(value: &'a Value, kind: &str, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(kind) {
                found.push(value);
            }
            map.values()
                .for_each(|child| effects_of_kind(child, kind, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| effects_of_kind(child, kind, found)),
        _ => {}
    }
}

/// `exile a sorcery card at random from your graveyard. Copy it. You may
/// cast the copy without paying its mana cost.`: the pronoun names the card
/// the exile observed; its copy is created in exile and cast for free, and
/// it ceases to exist when it leaves the stack.
#[test]
fn a_copy_of_the_card_this_program_exiled_is_cast_without_paying_its_cost() {
    let rules = parsed_rules(
        "Artifact",
        "At the beginning of your end step, exile a sorcery card at random from your graveyard. Copy it. You may cast the copy without paying its mana cost.",
    );
    let trigger = rule_of_kind(&rules, "triggeredAbility");
    let mut copies = Vec::new();
    effects_of_kind(&trigger, "createCardCopy", &mut copies);
    assert_eq!(copies.len(), 1, "{trigger:#}");

    let mut engine = test_engine(2);
    let crucible = test_instance(
        "crucible",
        test_definition("crucible", "Artifact"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(crucible.clone());
    engine.state.players[0].graveyard = vec![life_card("lone-sorcery", "Sorcery", 3)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let life_before = engine.state.players[0].life;

    execute_effects_at_resolution_start(
        &mut engine,
        &trigger["effects"],
        &stack_for(&crucible, &trigger),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut AcceptAndCast,
    )
    .expect("the copy trigger resolves");
    assert_eq!(engine.state.stack.len(), 1, "the copy was cast");
    assert!(is_spell_copy(&engine.state.stack[0].card));
    engine
        .resolve_top_stack(&mut AcceptAndCast)
        .expect("the cast copy resolves");
    assert_eq!(engine.state.players[0].life, life_before + 3);
    let exile = &engine.state.players[0].exile;
    assert_eq!(exile.len(), 1, "{exile:?}");
    assert_eq!(exile[0].instance_id, "lone-sorcery");
}

/// `copy each card exiled with this ...`: one copy of each card of the
/// object set that is still in exile (CR 400.7); a bound card that is no
/// longer in exile is not copied. Every copy is cast for free.
#[test]
fn one_copy_of_each_exiled_card_of_an_object_set_is_created_and_cast() {
    let rules = parsed_rules(
        "Enchantment",
        "Whenever you cast your first instant or sorcery spell each turn, exile an instant or sorcery card at random from your graveyard. Then copy each card exiled with this enchantment. You may cast any number of the copies without paying their mana costs.",
    );
    let trigger = rule_of_kind(&rules, "triggeredAbility");
    let mut copies = Vec::new();
    effects_of_kind(&trigger, "createCardCopy", &mut copies);
    assert!(
        copies.len() == 1 && copies[0].get("cards").is_some(),
        "the plural linked exile is copied as one object set: {trigger:#}"
    );

    let mut engine = test_engine(2);
    let source = test_instance(
        "bombardment",
        test_definition("bombardment", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(source.clone());
    engine.state.players[0].exile = vec![
        life_card("exiled-a", "Instant", 1),
        life_card("exiled-b", "Sorcery", 2),
    ];
    engine.state.players[0].graveyard = vec![life_card("left-exile", "Instant", 5)];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let controller = json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    let effects = json!([
        {
            "kind": "createCardCopy",
            "cards": { "kind": "boundObjects", "binding": "exiledCards" },
            "fromZone": "exile",
            "player": controller,
            "to": "exile",
            "bind": "cardCopy:0",
        },
        {
            "kind": "castAnyNumber",
            "player": controller,
            "cards": { "kind": "boundObjects", "binding": "cardCopy:0" },
            "sourceZone": "exile",
            "where": { "kind": "canBeCastAsSpell" },
            "timing": { "kind": "duringResolution" },
            "withoutPayingManaCost": true,
            "alternativeCostsAllowed": false,
            "additionalCostsApply": true,
            "variableManaValue": { "kind": "integer", "value": 0 },
            "bind": "castCards:0",
        },
    ]);
    for effect in effects.as_array().into_iter().flatten() {
        assert!(effect_supported(effect), "{effect}");
    }
    // A copy needs exactly one of `card` and `cards`.
    let mut both = effects[0].clone();
    both["card"] = json!({ "kind": "boundObject", "binding": "exiledCards" });
    assert!(!effect_supported(&both), "{both}");

    let rule = json!({ "kind": "triggeredAbility", "effects": effects });
    let mut bindings = BTreeMap::from([(
        "exiledCards".to_string(),
        RuntimeBinding::Objects(vec![
            "exiled-a".to_string(),
            "exiled-b".to_string(),
            "left-exile".to_string(),
        ]),
    )]);
    let life_before = engine.state.players[0].life;
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &stack_for(&source, &rule),
        &mut bindings,
        &mut BTreeMap::new(),
        &mut AcceptAndCast,
    )
    .expect("the copies are created and cast");
    let Some(RuntimeBinding::Objects(copy_ids)) = bindings.get("cardCopy:0") else {
        panic!("the copy binds the created copies");
    };
    assert_eq!(copy_ids.len(), 2, "only the cards in exile are copied");
    assert_eq!(engine.state.stack.len(), 2, "both copies were cast");
    assert!(
        engine
            .state
            .stack
            .iter()
            .all(|object| is_spell_copy(&object.card))
    );
    engine
        .resolve_top_stack(&mut AcceptAndCast)
        .expect("the first copy resolves");
    engine
        .resolve_top_stack(&mut AcceptAndCast)
        .expect("the second copy resolves");
    assert_eq!(engine.state.players[0].life, life_before + 3);
    let exile = &engine.state.players[0].exile;
    assert_eq!(exile.len(), 2, "the copies ceased to exist: {exile:?}");
}

/// `Copy target triggered ability you control.` (CR 707.10): the copy of a
/// triggered ability is a new stack object controlled by the copier; both
/// the copy and the original resolve.
#[test]
fn a_copy_of_a_triggered_ability_resolves_beside_the_original() {
    let rules = parsed_rules(
        "Artifact",
        "{2}, {T}: Copy target triggered ability you control. You may choose new targets for the copy.",
    );
    let activated = rule_of_kind(&rules, "activatedAbility");
    let mut copies = Vec::new();
    effects_of_kind(&activated, "copyStackItem", &mut copies);
    assert_eq!(copies.len(), 1, "{activated:#}");

    let mut engine = test_engine(2);
    let resonator = test_instance(
        "resonator",
        test_definition("resonator", "Artifact"),
        "player-0",
    );
    let trigger_source = test_instance(
        "life-source",
        test_definition("life-source", "Enchantment"),
        "player-0",
    );
    engine.state.players[0].battlefield = vec![resonator.clone(), trigger_source.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let triggered = json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 2 },
        }],
    });
    engine
        .state
        .stack
        .push(stack_for(&trigger_source, &triggered));
    let mut activation = stack_for(&resonator, &activated);
    activation.targets.insert(
        "targetStackObject".to_string(),
        TargetRef::StackObject {
            stack_id: "stack:life-source".to_string(),
        },
    );
    let life_before = engine.state.players[0].life;
    execute_effects_at_resolution_start(
        &mut engine,
        &activated["effects"],
        &activation,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut AcceptAndCast,
    )
    .expect("the copy ability resolves");
    assert_eq!(
        engine.state.stack.len(),
        2,
        "the triggered ability was copied"
    );
    let copy = engine.state.stack.last().expect("the copy is on top");
    assert_ne!(copy.id, "stack:life-source");
    assert_eq!(copy.ability_kind.as_deref(), Some("triggeredAbility"));
    assert_eq!(copy.controller, "player-0");
    engine
        .resolve_top_stack(&mut AcceptAndCast)
        .expect("the copy resolves");
    engine
        .resolve_top_stack(&mut AcceptAndCast)
        .expect("the original resolves");
    assert_eq!(engine.state.players[0].life, life_before + 4);
}

/// `reveal cards from the top of your library until you reveal a creature
/// card that shares a creature type with this creature`: a creature card of
/// another type and a noncreature card are passed over; the reveal stops on
/// the first card sharing a creature type, which goes to the hand, and the
/// passed-over cards go to the bottom.
#[test]
fn a_reveal_stops_on_the_first_creature_card_sharing_a_creature_type() {
    let rules = parsed_rules(
        "Creature \u{2014} Elf Warrior",
        "When this creature enters, reveal cards from the top of your library until you reveal a creature card that shares a creature type with this creature. Put that card into your hand and the rest on the bottom of your library in a random order.",
    );
    let trigger = rule_of_kind(&rules, "triggeredAbility");

    let mut engine = test_engine(2);
    let mut elf_definition = test_definition("elf-source", "Creature \u{2014} Elf Warrior");
    elf_definition.rules = rules.clone();
    let source = test_instance("elf-source", elf_definition, "player-0");
    engine.state.players[0].battlefield.push(source.clone());
    // The library top is its last element.
    engine.state.players[0].library = vec![
        test_instance(
            "lower-elf",
            test_definition("lower-elf", "Creature \u{2014} Elf"),
            "player-0",
        ),
        test_instance(
            "shaman-elf",
            test_definition("shaman-elf", "Creature \u{2014} Elf Shaman"),
            "player-0",
        ),
        test_instance(
            "top-instant",
            test_definition("top-instant", "Instant"),
            "player-0",
        ),
        test_instance(
            "top-goblin",
            test_definition("top-goblin", "Creature \u{2014} Goblin"),
            "player-0",
        ),
    ];
    engine.state.players[0].hand.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");

    execute_effects_at_resolution_start(
        &mut engine,
        &trigger["effects"],
        &stack_for(&source, &trigger),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut AcceptAndCast,
    )
    .expect("the reveal resolves");
    let hand = &engine.state.players[0].hand;
    assert_eq!(hand.len(), 1, "{hand:?}");
    assert_eq!(hand[0].instance_id, "shaman-elf");
    let library = &engine.state.players[0].library;
    assert_eq!(library.len(), 3, "{library:?}");
    // The untouched card stays on top; the passed-over cards are under it.
    assert_eq!(
        library.last().map(|card| card.instance_id.as_str()),
        Some("lower-elf")
    );
    let mut bottom = library[..2]
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<Vec<_>>();
    bottom.sort_unstable();
    assert_eq!(bottom, ["top-goblin", "top-instant"]);
}
