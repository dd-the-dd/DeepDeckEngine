use serde_json::json;

use super::*;

fn creature() -> Value {
    json!({ "kind": "cardTypeContains", "value": "Creature" })
}

fn attacking_you() -> Value {
    json!({ "kind": "attackingPlayer", "player": "abilityController" })
}

fn selector(filter: Value) -> Value {
    json!({ "kind": "permanents", "where": filter })
}

#[test]
fn a_source_bound_player_relation_is_a_related_static_selector() {
    let objects = selector(json!({ "kind": "and", "operands": [creature(), attacking_you()] }));
    assert!(is_related_static_selector(&objects));
    assert!(related_static_selector_supported(&objects));
}

#[test]
fn a_blocking_relation_to_the_source_is_admitted_with_a_controller_scope() {
    let mut objects = selector(json!({
        "kind": "and",
        "operands": [
            creature(),
            { "kind": "blocking", "object": { "kind": "self" } },
        ],
    }));
    objects["controller"] = json!({
        "kind": "opponentsOf",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    assert!(related_static_selector_supported(&objects));
}

#[test]
fn a_printed_selector_keeps_the_ordinary_static_matcher() {
    let objects = selector(creature());
    assert!(!is_related_static_selector(&objects));
    assert!(!related_static_selector_supported(&objects));
}

#[test]
fn an_ownership_relation_refuses_as_a_source_anchor() {
    let objects = selector(json!({
        "kind": "and",
        "operands": [
            creature(),
            { "kind": "ownedBy", "player": { "kind": "you" } },
        ],
    }));
    assert!(!related_static_selector_supported(&objects));
}

#[test]
fn a_selector_history_or_unknown_controller_refuses() {
    let mut with_history = selector(attacking_you());
    with_history["history"] = json!({ "kind": "enteredThisTurn" });
    assert!(!related_static_selector_supported(&with_history));

    let mut with_target_controller = selector(attacking_you());
    with_target_controller["controller"] = json!({
        "kind": "controllerOf",
        "object": { "kind": "chosenTarget", "id": "target" },
    });
    assert!(!related_static_selector_supported(&with_target_controller));
}

#[test]
fn an_unprepared_relation_anchor_refuses() {
    // A resolving ability's target is not bound by a static source.
    let objects = selector(json!({
        "kind": "blocking",
        "object": { "kind": "chosenTarget", "id": "target" },
    }));
    assert!(!related_source_filter_supported(&objects["where"]));
    assert!(!related_static_selector_supported(&objects));
}
