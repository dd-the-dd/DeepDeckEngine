//! A card action inside a created departure trigger reads the enclosing
//! binding environment (CR 603.7c, 608.2h): `a number of cards equal to its
//! power` is the dead creature's last known power, and `choose a card
//! exiled this way. Until the end of your next turn, you may play that card`
//! stays inside the created trigger's scope.
use super::*;

const END_BLAZE_TEXT: &str = "End-Blaze Epiphany deals X damage to target creature. When that creature dies this turn, exile a number of cards from the top of your library equal to its power, then choose a card exiled this way. Until the end of your next turn, you may play that card.";

fn parsed_rule(name: &str, type_line: &str, mana_cost: &str, text: &str) -> Value {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("card-action-bindings-b29-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("runtime parser thread starts")
        .join()
        .expect("runtime parser thread completes");
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("a canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

/// The id of the one declared target the spell's effects read.
fn declared_target_id(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some("chosenTarget")
                && let Some(id) = map.get("id").and_then(Value::as_str)
            {
                return Some(id.to_string());
            }
            map.values().find_map(declared_target_id)
        }
        Value::Array(items) => items.iter().find_map(declared_target_id),
        _ => None,
    }
}

/// X=3 on a creature whose power is 4 only while it is on the battlefield
/// (printed 2, +2 modifier): the departure trigger exiles four cards, the
/// last known power, and permits one of them until the end of its
/// controller's next turn.
#[test]
fn end_blaze_exiles_the_departed_creatures_last_known_power_and_permits_one_card() {
    let rule = parsed_rule("End-Blaze Epiphany", "Instant", "{X}{R}", END_BLAZE_TEXT);
    let effects = rule["effects"].clone();
    let target_id = declared_target_id(&effects).expect("the spell declares its target");
    let rendered = effects.to_string();
    assert!(
        rendered.contains("\"triggeringPermanent\""),
        "the power is read from the departed event object: {rendered}"
    );

    let mut engine = test_engine(2);
    let mut victim = test_instance(
        "blaze-victim",
        test_definition("blaze-victim", "Creature"),
        "player-1",
    );
    victim.power_modifier = 2;
    victim.toughness_modifier = 3;
    engine.state.players[1].battlefield.push(victim);
    let library_before = engine.state.players[0].library.len();
    assert!(library_before >= 4, "four cards to exile");
    let exile_before = engine.state.players[0].exile.len();

    let stack = StackObject {
        id: "stack:end-blaze".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "end-blaze-spell",
            test_definition("end-blaze-spell", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::from([("xValue".to_string(), Value::from(3))]),
        targets: BTreeMap::from([(
            target_id,
            TargetRef::Permanent {
                instance_id: "blaze-victim".to_string(),
            },
        )]),
    };
    let mut decisions = stack.decisions.clone();
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &stack,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut RandomAi::seeded(29),
    )
    .expect("the spell resolves");
    assert_eq!(
        engine.state.players[0].exile.len(),
        exile_before,
        "nothing is exiled before the creature dies"
    );

    let expires = engine
        .next_turn_number_for_player("player-0")
        .expect("the controller has a next turn");
    engine
        .move_permanent_to_graveyard("blaze-victim", "destroyed")
        .expect("the creature dies");
    assert_eq!(engine.state.stack.len(), 1, "the departure trigger waits");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(29))
        .expect("the departure trigger resolves");

    let exiled: Vec<String> = engine.state.players[0].exile[exile_before..]
        .iter()
        .map(|card| card.instance_id.clone())
        .collect();
    assert_eq!(exiled.len(), 4, "last known power 4, not the printed 2");
    assert_eq!(engine.state.players[0].library.len(), library_before - 4);

    let permissions: Vec<Value> = engine
        .state
        .permissions
        .iter()
        .filter(|permission| {
            permission["cardInstanceId"]
                .as_str()
                .is_some_and(|id| exiled.iter().any(|exiled| exiled == id))
        })
        .cloned()
        .collect();
    let [permission] = permissions.as_slice() else {
        panic!("exactly the chosen card is playable: {permissions:#?}");
    };
    assert_eq!(permission["playerId"].as_str(), Some("player-0"));
    assert_eq!(
        permission["expiresAfterTurn"].as_u64(),
        Some(u64::from(expires)),
        "until the end of the controller's next turn"
    );
    assert!(engine.card_permission_in_scope(permission, "player-0", None));
    engine.state.turn_number = expires;
    assert!(
        engine.card_permission_in_scope(permission, "player-0", None),
        "still playable during the next turn"
    );
    engine.state.turn_number = expires + 1;
    assert!(
        !engine.card_permission_in_scope(permission, "player-0", None),
        "no longer playable after the next turn"
    );
}

/// A combination no production code names: a created departure trigger
/// whose life amount is the departed creature's last known toughness.
#[test]
fn departure_life_gain_reads_the_last_known_toughness() {
    let rule = parsed_rule(
        "Toughness Vigil",
        "Instant",
        "{1}{W}",
        "Target creature gets +1/+1 until end of turn. When that creature dies this turn, you gain life equal to its toughness.",
    );
    let rendered = rule.to_string();
    assert!(rendered.contains("\"toughnessOf\""), "{rendered}");
    assert!(rendered.contains("\"triggeringPermanent\""), "{rendered}");
}
