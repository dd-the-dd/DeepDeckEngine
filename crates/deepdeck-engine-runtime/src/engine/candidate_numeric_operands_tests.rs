//! The amount on the right of a candidate comparison is read for the
//! enumerating player each time candidates are enumerated (CR 601.2c,
//! 608.2b): adding a land changes which candidates qualify.
use super::super::*;

fn definition(id: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id,
        "name": id,
        "typeLine": type_line,
        "manaCost": mana_cost,
        "power": "2",
        "toughness": "2",
        "rules": [],
    }))
    .unwrap()
}

fn engine() -> GameEngine {
    let filler = definition("filler", "Artifact", "");
    GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 4],
                })
                .collect(),
        },
        4417,
    )
    .unwrap()
}

/// `target creature with mana value less than or equal to the number of
/// lands you control`, as the oracle lowers it.
fn creatures_up_to_land_count() -> Value {
    json!({
        "kind": "permanents",
        "where": {
            "kind": "and",
            "operands": [
                { "kind": "cardTypeContains", "value": "Creature" },
                {
                    "kind": "compare",
                    "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                    "operator": "<=",
                    "right": {
                        "kind": "countPermanents",
                        "where": { "kind": "cardTypeContains", "value": "Land" },
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                },
            ],
        },
    })
}

fn candidate_ids(engine: &GameEngine, candidates: &Value) -> BTreeSet<String> {
    engine
        .target_candidates("p0", candidates)
        .expect("a supported candidate domain")
        .into_iter()
        .filter_map(|target| match target {
            TargetRef::Permanent { instance_id } => Some(instance_id),
            _ => None,
        })
        .collect()
}

#[test]
fn controller_relative_threshold_is_read_at_each_enumeration() {
    let mut engine = engine();
    let cheap = card_instance("p1", &definition("cheap", "Creature — Bear", "{1}{G}"), 1);
    let costly = card_instance("p1", &definition("costly", "Creature — Giant", "{4}{R}"), 2);
    let cheap_id = cheap.instance_id.clone();
    let costly_id = costly.instance_id.clone();
    engine.state.players[1].battlefield.extend([cheap, costly]);
    for index in 0..2 {
        engine.state.players[0].battlefield.push(card_instance(
            "p0",
            &definition("forest", "Basic Land — Forest", ""),
            10 + index,
        ));
    }
    let candidates = creatures_up_to_land_count();
    assert_eq!(
        candidate_ids(&engine, &candidates),
        BTreeSet::from([cheap_id.clone()]),
    );
    // The enumerating player's lands, not the candidate's controller's.
    for index in 0..3 {
        engine.state.players[1].battlefield.push(card_instance(
            "p1",
            &definition("mountain", "Basic Land — Mountain", ""),
            20 + index,
        ));
    }
    assert_eq!(
        candidate_ids(&engine, &candidates),
        BTreeSet::from([cheap_id.clone()]),
    );
    for index in 0..3 {
        engine.state.players[0].battlefield.push(card_instance(
            "p0",
            &definition("forest", "Basic Land — Forest", ""),
            30 + index,
        ));
    }
    assert_eq!(
        candidate_ids(&engine, &candidates),
        BTreeSet::from([cheap_id, costly_id]),
    );
}

#[test]
fn only_controller_relative_amounts_are_bound() {
    let engine = engine();
    // A literal, a declared X and a player the binder cannot read are left
    // to their own consumers; nothing is copied.
    for right in [
        json!(3),
        json!({ "kind": "decisionResult", "decisionId": "xValue" }),
        json!({ "kind": "countPermanents", "where": null, "player": { "kind": "triggeringPlayer" } }),
        json!({ "kind": "countPermanents", "where": null, "excludeSource": true }),
    ] {
        let candidates = json!({
            "kind": "permanents",
            "where": {
                "kind": "compare",
                "left": { "kind": "powerOf", "object": { "kind": "candidate" } },
                "operator": ">=",
                "right": right,
            },
        });
        assert!(matches!(
            engine.bind_candidate_amounts(&candidates, "p0"),
            std::borrow::Cow::Borrowed(_)
        ));
    }
    // Arithmetic over a life total is read as one integer.
    let candidates = json!({
        "kind": "union",
        "sets": [{
            "kind": "permanents",
            "where": {
                "kind": "not",
                "operand": {
                    "kind": "compare",
                    "left": { "kind": "powerOf", "object": { "kind": "candidate" } },
                    "operator": ">=",
                    "right": {
                        "kind": "add",
                        "left": 1,
                        "right": { "kind": "lifeTotal", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
                    },
                },
            },
        }],
    });
    let bound = engine.bind_candidate_amounts(&candidates, "p0");
    assert_eq!(bound["sets"][0]["where"]["operand"]["right"], json!(21));
}

fn trigger_stack_object(source: &CardInstance, spell_mana_value: i64) -> StackObject {
    StackObject {
        id: "stack:trigger".into(),
        controller: "p0".into(),
        card: source.clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::from([(
            "triggeringSpellManaValue".to_string(),
            json!(spell_mana_value),
        )]),
        targets: BTreeMap::new(),
    }
}

/// `target creature an opponent controls with mana value less than or
/// equal to that spell's mana value`: the amount the trigger recorded is read
/// for its stack object when targets are declared, and again when they are
/// rechecked on resolution (CR 603.3d, 608.2b). The recorded amount stays
/// fixed; the candidate's own mana value is what each check reads now.
#[test]
fn a_trigger_event_amount_is_read_from_its_stack_object() {
    let mut engine = engine();
    let cheap = card_instance("p1", &definition("cheap", "Creature — Bear", "{1}{G}"), 1);
    let costly = card_instance("p1", &definition("costly", "Creature — Giant", "{4}{R}"), 2);
    let cheap_id = cheap.instance_id.clone();
    engine.state.players[1].battlefield.extend([cheap, costly]);
    let source = card_instance(
        "p0",
        &definition("tyrant", "Creature — Dragon", "{4}{U}{U}"),
        3,
    );
    let rule = json!({
        "kind": "triggeredAbility",
        "declaration": {
            "decisions": [{
                "id": "target",
                "candidates": {
                    "kind": "permanents",
                    "where": {
                        "kind": "and",
                        "operands": [
                            { "kind": "cardTypeContains", "value": "Creature" },
                            {
                                "kind": "compare",
                                "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
                                "operator": "<=",
                                "right": { "kind": "triggeringSpellManaValue" },
                            },
                        ],
                    },
                },
            }],
        },
    });
    let stack = trigger_stack_object(&source, 3);
    let bound =
        engine.bind_trigger_declaration_amounts(&rule, &stack, &BTreeMap::new(), &stack.decisions);
    let candidates = &bound["declaration"]["decisions"][0]["candidates"];
    assert_eq!(candidates["where"]["operands"][1]["right"], json!(3));
    assert_eq!(
        candidate_ids(&engine, candidates),
        BTreeSet::from([cheap_id])
    );

    // On resolution the same stack object reads the same recorded amount.
    let mut recheck = rule["declaration"]["decisions"][0]["candidates"].clone();
    engine.bind_stack_candidate_amounts(&mut recheck, &stack, &BTreeMap::new(), &stack.decisions);
    assert_eq!(recheck["where"]["operands"][1]["right"], json!(3));

    // An amount the stack object never recorded stays unbound and admits no
    // candidate; nothing defaults to zero.
    let empty = StackObject {
        decisions: BTreeMap::new(),
        ..stack
    };
    let mut unbound = rule["declaration"]["decisions"][0]["candidates"].clone();
    engine.bind_stack_candidate_amounts(&mut unbound, &empty, &BTreeMap::new(), &empty.decisions);
    assert_eq!(
        unbound["where"]["operands"][1]["right"],
        json!({ "kind": "triggeringSpellManaValue" })
    );
    // A rule that declares no unbound amount is borrowed unchanged.
    let plain = json!({ "kind": "triggeredAbility", "declaration": { "decisions": [] } });
    assert!(matches!(
        engine.bind_trigger_declaration_amounts(&plain, &empty, &BTreeMap::new(), &empty.decisions),
        std::borrow::Cow::Borrowed(_)
    ));
}
