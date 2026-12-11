use super::*;

fn pending_objects(verb: &str, filter: Value, last_known: bool) -> Value {
    let mut pending = json!({
        "kind": PENDING_OBJECTS,
        "reader": 1,
        "verb": verb,
        "where": filter,
    });
    if last_known {
        pending["lastKnown"] = json!(true);
    }
    pending
}

fn definition(value: Value) -> Value {
    json!({ "kind": "bind", "id": "whereX", "value": value })
}

fn consumer() -> Value {
    json!({
        "kind": "modifyPowerToughness",
        "object": { "kind": "chosenTarget", "id": "targetPermanent" },
        "power": { "kind": "boundValue", "id": "whereX" },
        "toughness": { "kind": "boundValue", "id": "whereX" },
    })
}

fn reveal_chosen() -> Value {
    json!({
        "kind": "revealCards",
        "cards": { "kind": "decisionResult", "decisionId": "chosenZoneCards" },
    })
}

fn destroy_all_creatures() -> Value {
    json!({
        "kind": "destroyPermanent",
        "permanent": {
            "kind": "eachPermanent",
            "where": { "kind": "cardTypeContains", "value": "Creature" },
        },
    })
}

#[test]
fn a_revealed_count_reads_the_stable_set_the_reveal_names() {
    let effects = vec![
        reveal_chosen(),
        definition(pending_objects("revealed", Value::Null, false)),
        consumer(),
    ];
    let bound = bind_instruction_list(&effects);
    assert_eq!(
        bound[1]["value"],
        json!({
            "kind": "countObjects",
            "objects": { "kind": "decisionResult", "decisionId": "chosenZoneCards" },
        })
    );
    assert_eq!(bound[0], effects[0], "the reveal is unchanged");
}

#[test]
fn a_restated_noun_filters_the_revealed_set() {
    let filter = json!({ "kind": "colorContains", "value": "Green" });
    let effects = vec![
        reveal_chosen(),
        definition(pending_objects("revealed", filter.clone(), false)),
        consumer(),
    ];
    let bound = bind_instruction_list(&effects);
    assert_eq!(bound[1]["value"]["objects"]["kind"], "filterObjects");
    assert_eq!(bound[1]["value"]["objects"]["where"], filter);
}

#[test]
fn a_definition_written_before_its_producer_is_evaluated_before_its_consumer() {
    // `Destroy all creatures, then create an X/X ... where X is the number
    // of creatures destroyed this way`.
    let filter = json!({ "kind": "cardTypeContains", "value": "Creature" });
    let create = json!({
        "kind": "createTokens",
        "quantity": { "kind": "integer", "value": 1 },
        "token": { "power": { "kind": "boundValue", "id": "whereX" } },
    });
    let effects = vec![
        definition(pending_objects("destroyed", filter.clone(), true)),
        destroy_all_creatures(),
        create.clone(),
    ];
    let bound = bind_instruction_list(&effects);
    assert_eq!(value_kind(&bound[0]), Some("destroyPermanent"));
    let binding = bound[0]["bind"]
        .as_str()
        .expect("the destruction records its objects");
    assert_eq!(
        bound[1]["value"],
        json!({ "kind": "countBoundObjectsLastKnown", "binding": binding, "where": filter })
    );
    assert_eq!(bound[2], create);
}

#[test]
fn an_existing_producer_binding_is_reused() {
    let mut destroy = destroy_all_creatures();
    destroy["bind"] = json!("destroyedCreatures");
    let effects = vec![
        destroy,
        definition(pending_objects("destroyed", Value::Null, false)),
        consumer(),
    ];
    let bound = bind_instruction_list(&effects);
    assert_eq!(
        bound[1]["value"]["objects"],
        json!({ "kind": "boundObjects", "binding": "destroyedCreatures" })
    );
}

#[test]
fn excess_damage_reads_the_damage_action_that_records_it() {
    let damage = json!({
        "kind": "dealDamage",
        "amount": { "kind": "integer", "value": 5 },
        "recipient": { "kind": "chosenTarget", "id": "targetPermanent" },
        "source": { "kind": "self" },
    });
    let effects = vec![
        damage,
        definition(json!({ "kind": PENDING_QUANTITY, "quantity": "excessDamage", "reader": 1 })),
        consumer(),
    ];
    let bound = bind_instruction_list(&effects);
    let binding = bound[0]["bindExcessAs"].as_str().expect("excess recorded");
    assert_eq!(
        bound[1]["value"],
        json!({ "kind": "boundValue", "id": binding })
    );
}

#[test]
fn the_nearest_producer_decides_and_an_unstable_reveal_stays_pending() {
    // The nearest reveal re-reads the library's top cards: no stable set,
    // and an older stable reveal is never used in its place.
    let unstable = json!({
        "kind": "revealCards",
        "cards": { "kind": "libraryTopCards", "count": 3 },
    });
    let effects = vec![
        reveal_chosen(),
        unstable,
        definition(pending_objects("revealed", Value::Null, false)),
        consumer(),
    ];
    let bound = bind_instruction_list(&effects);
    assert_eq!(bound[2]["value"]["kind"], PENDING_OBJECTS);
}

#[test]
fn a_reader_without_producer_or_with_an_unbound_verb_stays_pending() {
    let no_producer = vec![
        definition(pending_objects("revealed", Value::Null, false)),
        consumer(),
    ];
    assert_eq!(
        bind_instruction_list(&no_producer)[0]["value"]["kind"],
        PENDING_OBJECTS
    );
    let milled = vec![
        json!({ "kind": "mill", "count": { "kind": "integer", "value": 3 } }),
        definition(pending_objects("milled", Value::Null, false)),
        consumer(),
    ];
    assert_eq!(
        bind_instruction_list(&milled)[1]["value"]["kind"],
        PENDING_OBJECTS
    );
    let life_lost = vec![
        json!({ "kind": "loseLife", "amount": { "kind": "integer", "value": 3 } }),
        definition(json!({ "kind": PENDING_QUANTITY, "quantity": "lifeLost", "reader": 1 })),
        consumer(),
    ];
    assert_eq!(
        bind_instruction_list(&life_lost)[1]["value"]["kind"],
        PENDING_QUANTITY
    );
}

#[test]
fn a_rule_is_bound_in_every_instruction_list_and_untouched_without_readers() {
    let rule = json!({
        "kind": "activatedAbility",
        "effects": [{
            "kind": "optionalEffects",
            "effects": [
                reveal_chosen(),
                definition(pending_objects("revealed", Value::Null, false)),
                consumer(),
            ],
        }],
    });
    let bound = bind_rule(&rule);
    assert_eq!(
        bound["effects"][0]["effects"][1]["value"]["kind"],
        "countObjects"
    );
    let plain = json!({ "kind": "spellAbility", "effects": [consumer()] });
    assert!(matches!(bind_rule(&plain), Cow::Borrowed(_)));
}

fn excess_branch(producer: Value) -> Value {
    json!({
        "kind": "spellAbility",
        "effects": [
            producer,
            {
                "kind": "conditional",
                "condition": { "kind": "compare", "left": { "kind": "integer", "value": 1 }, "operator": ">", "right": { "kind": "integer", "value": 0 } },
                "then": [
                    definition(json!({ "kind": PENDING_QUANTITY, "quantity": "excessDamage", "reader": 1 })),
                    consumer(),
                ],
                "else": [],
            },
        ],
    })
}

#[test]
fn a_conditional_branch_reads_the_recorded_excess_before_its_conditional() {
    // `If excess damage was dealt this way, ..., where X is that excess
    // damage`: the branch reads the binding the damage already records.
    let rule = excess_branch(json!({
        "kind": "dealDamage",
        "bindExcessAs": "actionResult:0",
        "amount": { "kind": "integer", "value": 3 },
        "recipient": { "kind": "chosenTarget", "id": "targetPermanent" },
    }));
    let bound = bind_rule(&rule);
    assert_eq!(
        bound["effects"][1]["then"][0]["value"],
        json!({ "kind": "boundValue", "id": "actionResult:0" })
    );
    // A producer that records nothing is not rewritten from inside the
    // branch: the reader stays pending and the rule keeps refusing.
    let unrecorded = excess_branch(json!({
        "kind": "dealDamage",
        "amount": { "kind": "integer", "value": 3 },
        "recipient": { "kind": "chosenTarget", "id": "targetPermanent" },
    }));
    let bound = bind_rule(&unrecorded);
    assert_eq!(
        bound["effects"][1]["then"][0]["value"]["kind"],
        PENDING_QUANTITY
    );
}
