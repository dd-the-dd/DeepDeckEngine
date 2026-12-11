//! Runtime evaluation of the bound-object condition atoms of batch 27: the
//! restated death of one departed target (`departedToGraveyard`, CR 700.4,
//! 608.2h), the damage a live permanent was dealt this turn (CR 120.1) and
//! the punctuated land subtypes of the Urza's lands (CR 205.3i).
use super::*;

fn departure_stack(target: &str) -> StackObject {
    StackObject {
        id: "stack:bound-object".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "bound-object-source",
            test_definition("bound-object-source", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "target-0".to_string(),
            TargetRef::Permanent {
                instance_id: target.to_string(),
            },
        )]),
    }
}

fn engine_with_target(id: &str) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield.push(test_instance(
        id,
        test_definition(id, "Creature - Test"),
        "player-1",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Saw in Half, Kaervek's Purge (`Destroy target creature. If that creature
/// dies this way, ...`): the target died when its departure put it into a
/// graveyard. An exile replacement, a bounce, or a target that stayed on
/// the battlefield (regeneration, indestructible) did not die.
#[test]
fn a_departed_target_died_only_when_its_departure_reached_a_graveyard() {
    let died = json!({
        "kind": "departedObjectMatches",
        "object": { "kind": "chosenTarget", "id": "target-0" },
        "where": { "kind": "departedToGraveyard" },
    });
    assert!(event_history::departed_object_condition_supported(&died));
    let holds = |engine: &GameEngine| {
        let stack = departure_stack("doomed");
        engine.runtime_condition_value(&died, &stack, &BTreeMap::new(), &BTreeMap::new())
    };

    let mut stayed = engine_with_target("doomed");
    assert!(!holds(&stayed), "a permanent still on the battlefield");
    stayed
        .move_permanent_to_graveyard("doomed", "destroyed")
        .expect("the creature is destroyed");
    assert!(holds(&stayed), "destroyed into its owner's graveyard");

    let mut exiled = engine_with_target("doomed");
    exiled
        .exile_permanent("doomed")
        .expect("the creature is exiled");
    assert!(!holds(&exiled), "an exile is not a death");

    let mut bounced = engine_with_target("doomed");
    bounced
        .return_permanent_to_hand("doomed")
        .expect("the creature is bounced");
    assert!(!holds(&bounced), "a return to hand is not a death");
}

/// Faller's Faithful on a live target, and every `was dealt damage this
/// turn` filter: a damage record names the damaged permanent as the event's
/// card (`damage_execution.rs`), so the history is read from it.
#[test]
fn a_live_permanent_was_dealt_damage_this_turn_by_its_damage_record() {
    let mut engine = engine_with_target("bruised");
    let filter = json!({ "kind": "wasDealtDamageThisTurn" });
    let permanent = |engine: &GameEngine| {
        let (player, index) = engine
            .permanent_position("bruised")
            .expect("on battlefield");
        engine.state.players[player].battlefield[index].clone()
    };
    let untouched = permanent(&engine);
    assert!(!engine.permanent_matches_target_filter(&untouched, &filter, "player-0"));
    engine.record_event(
        "damageDealt",
        None,
        Some("bruised".to_string()),
        json!({ "amount": 2, "combat": false, "source": "bound-object-source" }),
    );
    let dealt = permanent(&engine);
    assert!(engine.permanent_matches_target_filter(&dealt, &filter, "player-0"));
    // A zero-amount record is no damage (CR 120.8).
    let mut quiet = engine_with_target("quiet");
    quiet.record_event(
        "damageDealt",
        None,
        Some("quiet".to_string()),
        json!({ "amount": 0, "combat": false, "source": "bound-object-source" }),
    );
    let (player, index) = quiet.permanent_position("quiet").expect("on battlefield");
    let untouched = quiet.state.players[player].battlefield[index].clone();
    assert!(!quiet.permanent_matches_target_filter(&untouched, &filter, "player-0"));
}

/// Urza's Tower (`If you control an Urza's Mine and an Urza's
/// Power-Plant`): the punctuated subtypes are whole type-line words, with
/// either apostrophe; a part of one (`Power`, `Plant`) is no subtype of its
/// own, and the tron count reads every Urza's land.
#[test]
fn punctuated_land_subtypes_are_whole_type_line_words() {
    let mine = "Land \u{2014} Urza\u{2019}s Mine";
    let plant = "Land \u{2014} Urza's Power-Plant";
    let tower = "Land \u{2014} Urza's Tower";
    for type_line in [mine, plant, tower] {
        assert!(type_line_contains(type_line, "Urza's"), "{type_line}");
        assert!(
            type_line_contains(type_line, "Urza\u{2019}s"),
            "{type_line}"
        );
    }
    assert!(type_line_contains(plant, "Power-Plant"));
    assert!(!type_line_contains(mine, "Power-Plant"));
    assert!(!type_line_contains(plant, "Plant-Power"));
    assert!(type_line_contains(mine, "Mine"));
    assert!(!type_line_contains(tower, "Mine"));

    let mut engine = test_engine(2);
    for (id, type_line) in [("mine", mine), ("plant", plant), ("tower", tower)] {
        engine.state.players[0].battlefield.push(test_instance(
            id,
            test_definition(id, type_line),
            "player-0",
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let urza = |subtype: &str| {
        json!({
            "kind": "and",
            "operands": [
                { "kind": "subtypeContains", "value": "Urza\u{2019}s" },
                { "kind": "subtypeContains", "value": subtype },
            ],
        })
    };
    let count = |filter: &Value| {
        engine.state.players[0]
            .battlefield
            .iter()
            .filter(|permanent| engine.permanent_matches_effective_filter(permanent, filter))
            .count()
    };
    assert_eq!(count(&urza("Mine")), 1);
    assert_eq!(count(&urza("Power-Plant")), 1);
    assert_eq!(count(&urza("Tower")), 1);
    assert_eq!(
        count(&json!({ "kind": "subtypeContains", "value": "Urza's" })),
        3
    );
}
