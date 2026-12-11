use super::*;

#[test]
fn grouped_tap_memory_contains_only_permanents_matching_the_event_filter() {
    let mut source_definition = test_definition("tap-watcher", "Enchantment");
    source_definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": {
            "kind": "controlledPermanentsTapped",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        },
        "effects": [{
            "kind": "drawCards",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": 1 },
        }],
    })];
    assert!(source_definition.rules.iter().all(rule_is_executable));

    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance("tap-watcher", source_definition, "player-0"),
        test_instance(
            "group-creature",
            test_definition("group-creature", "Creature — Hero"),
            "player-0",
        ),
        test_instance(
            "group-artifact",
            test_definition("group-artifact", "Artifact"),
            "player-0",
        ),
    ];
    let stack_object = StackObject {
        id: "stack:group-tap".to_string(),
        controller: "player-0".to_string(),
        card: engine.state.players[0].battlefield[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effect(
            &json!({
                "kind": "tapPermanents",
                "where": {
                    "kind": "or",
                    "operands": [
                        { "kind": "cardTypeContains", "value": "Creature" },
                        { "kind": "cardTypeContains", "value": "Artifact" },
                    ],
                },
            }),
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the group tap effect resolves as one event batch");

    let trigger = engine.state.stack.last().expect("one grouped trigger");
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(trigger.decisions["triggeringPermanentCount"], 1);
    assert_eq!(
        trigger.decisions["triggeringPermanentIds"],
        json!(["group-creature"])
    );
}
