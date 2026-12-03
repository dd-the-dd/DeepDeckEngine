//! Outcome-connector action results: the producer amount an `If you do` /
//! `When you do` body restates, and a restated result absorbed into the
//! optional instruction that produced it (CR 608.2c, 603.12).
use super::*;

fn pending_that_many() -> Value {
    json!({
        "kind": ACTION_RESULT_QUANTITY,
        "reader": PRIOR_STEP_RESULT_OFFSET,
        "quantity": "objectCount",
    })
}

fn draw(count: Value) -> Value {
    json!({ "kind": "drawCards", "player": controller(), "count": count })
}

#[test]
fn that_many_reads_the_chosen_payment_amount_of_the_producer() {
    // `you may pay any amount of life. If you do, draw that many cards.`
    let mut producer = vec![
        json!({
            "kind": "chooseNumber",
            "id": "effect0:chosenNumber",
            "player": controller(),
            "minimum": integer(0),
            "bind": "effect0:chosenNumber:paid",
        }),
        json!({ "kind": "payCost", "player": controller(), "cost": {} }),
    ];
    let mut body = vec![draw(pending_that_many())];
    resolve_prior_step_quantity_readers(&mut producer, &mut [], &mut body, None)
        .expect("the chosen amount is the producer's one recorded quantity");
    assert_eq!(
        body[0]["count"],
        json!({ "kind": "boundValue", "id": "effect0:chosenNumber:paid" })
    );
}

#[test]
fn that_many_counts_the_objects_an_optional_producer_affected() {
    // `Then you may discard up to two cards. If you do, draw that many.`
    let mut producer = vec![json!({
        "kind": "optionalEffects",
        "player": controller(),
        "effects": [{ "kind": "discardCards", "player": controller(), "count": integer(2) }],
    })];
    let mut body = vec![draw(pending_that_many())];
    resolve_prior_step_quantity_readers(&mut producer, &mut [], &mut body, None)
        .expect("the discard records the discarded cards");
    assert_eq!(
        producer[0]["effects"][0]["bind"],
        json!("outcomeProducerAmount:0.0")
    );
    assert_eq!(
        body[0]["count"],
        json!({
            "kind": "countObjects",
            "objects": { "kind": "boundObjects", "binding": "outcomeProducerAmount:0.0" },
        })
    );
}

#[test]
fn that_many_after_a_reflexive_result_counts_the_restated_noun() {
    // `When you discard one or more cards this way, tap up to that many ...`
    let mut producer = vec![json!({
        "kind": "discardCards",
        "player": controller(),
        "count": integer(2),
        "bind": "discarded",
    })];
    let mut body = vec![draw(pending_that_many())];
    let result = ReflexiveResultNode {
        verb: ActionResultVerb::Discarded,
        predicate: ObjectPredicate::ObjectKind(ObjectKind::Card),
        one_or_more: true,
    };
    resolve_prior_step_quantity_readers(&mut producer, &mut [], &mut body, Some(&result))
        .expect("the reflexive event restates the discard");
    assert_eq!(
        body[0]["count"],
        json!({
            "kind": "countObjects",
            "objects": { "kind": "boundObjects", "binding": "discarded" },
        })
    );
}

#[test]
fn that_many_without_a_recording_producer_fails() {
    // `you may untap it. If you do, draw that many cards.`: an untap
    // records no amount, so the reader is refused instead of counting zero.
    let mut producer = vec![json!({ "kind": "untapPermanent", "permanent": { "kind": "self" } })];
    let mut body = vec![draw(pending_that_many())];
    assert!(resolve_prior_step_quantity_readers(&mut producer, &mut [], &mut body, None).is_err());
}

fn pending_revealed_instant(operator: &str, value: i64) -> Value {
    json!({
        "kind": "compare",
        "left": {
            "kind": ACTION_RESULT_OBJECTS,
            "verb": "revealed",
            "where": { "kind": "cardType", "value": "Instant" },
        },
        "operator": operator,
        "right": { "kind": "integer", "value": value },
    })
}

fn optional_reveal() -> Value {
    json!({
        "kind": "optionalEffects",
        "player": controller(),
        "effects": [{
            "kind": "revealCards",
            "cards": { "kind": "boundObjects", "binding": "lookedCards" },
        }],
    })
}

#[test]
fn an_existential_result_condition_is_absorbed_into_its_optional_reveal() {
    // `You may reveal that card. If an instant card is revealed this way,
    // transform this creature.`
    let transform = json!({ "kind": "transformPermanent", "permanent": { "kind": "self" } });
    let mut effects = vec![
        optional_reveal(),
        json!({
            "kind": "conditional",
            "condition": pending_revealed_instant(">=", 1),
            "then": [transform.clone()],
            "else": [],
        }),
    ];
    absorb_optional_result_conditions(&mut effects).expect("the reveal restates the condition");
    assert_eq!(effects.len(), 1);
    let absorbed = &effects[0]["effects"][1];
    assert_eq!(absorbed["kind"], "conditional");
    assert_eq!(
        absorbed["condition"]["left"],
        json!({
            "kind": "countObjects",
            "objects": {
                "kind": "filterObjects",
                "objects": { "kind": "boundObjects", "binding": "lookedCards" },
                "where": { "kind": "cardType", "value": "Instant" },
            },
        })
    );
    assert_eq!(absorbed["then"], json!([transform]));
}

#[test]
fn a_negated_result_condition_is_not_absorbed() {
    // `If no instant card is revealed this way`: declining reveals nothing,
    // so the condition would hold; the absorption refuses it.
    let mut effects = vec![
        optional_reveal(),
        json!({
            "kind": "conditional",
            "condition": pending_revealed_instant("==", 0),
            "then": [{ "kind": "drawCards", "player": controller(), "count": integer(1) }],
            "else": [],
        }),
    ];
    assert!(absorb_optional_result_conditions(&mut effects).is_err());
}

#[test]
fn a_result_condition_without_a_preceding_optional_fails() {
    let mut effects = vec![json!({
        "kind": "conditional",
        "condition": pending_revealed_instant(">=", 1),
        "then": [{ "kind": "drawCards", "player": controller(), "count": integer(1) }],
        "else": [],
    })];
    assert!(absorb_optional_result_conditions(&mut effects).is_err());
}

fn member_loop(effects: Vec<Value>) -> Value {
    json!({
        "kind": "forEachPlayer",
        "players": {"kind": "eachPlayer"},
        "bind": "quantifiedPlayer",
        "effects": effects,
    })
}

fn member() -> Value {
    json!({ "kind": "boundValue", "id": "quantifiedPlayer" })
}

#[test]
fn a_member_step_that_many_reads_each_members_own_record() {
    // `Each player discards their hand, then draws that many cards.`
    let mut actions = vec![
        vec![member_loop(vec![
            json!({ "kind": "discardHand", "player": member() }),
        ])],
        vec![member_loop(vec![draw(pending_that_many())])],
    ];
    bind_member_step_quantities(&mut actions, None).expect("member record");
    let record = "quantified:memberResult1.0";
    assert_eq!(
        actions[0][0]["recordMemberValues"],
        json!([{ "as": record, "value": {
            "kind": "boundValue", "id": "outcomeProducerAmount:0",
        }}])
    );
    assert_eq!(
        actions[0][0]["effects"][0]["bindCountAs"],
        json!("outcomeProducerAmount:0")
    );
    assert_eq!(
        actions[1][0]["effects"][0]["count"],
        json!({ "kind": "recordedMemberValue", "record": record, "player": member() })
    );
}

#[test]
fn a_greatest_member_result_reads_the_restated_verb_of_every_member() {
    // `... then draws cards equal to the greatest number of cards a player
    // discarded this way.`
    let greatest = json!({
        "kind": ACTION_RESULT_QUANTITY,
        "reader": PRIOR_STEP_RESULT_OFFSET,
        "quantity": "greatestPerPlayer",
        "verb": "discarded",
        "where": null,
    });
    let mut actions = vec![
        vec![member_loop(vec![
            json!({ "kind": "discardHand", "player": member() }),
        ])],
        vec![member_loop(vec![draw(greatest)])],
    ];
    bind_member_step_quantities(&mut actions, Some("s")).expect("member record");
    assert_eq!(
        actions[0][0]["recordMemberValues"][0]["value"],
        json!({ "kind": "countObjects", "objects": {
            "kind": "boundObjects", "binding": "outcomeProducerAmount:0",
        }})
    );
    assert_eq!(
        actions[1][0]["effects"][0]["count"],
        json!({ "kind": "greatestRecordedMemberValue", "record": "s:memberResult1.0" })
    );
}

#[test]
fn a_member_step_reader_refuses_a_procedure_or_a_simultaneous_consumer() {
    // A sacrifice procedure (choices, then one batch) has no member result.
    let mut procedure = vec![
        vec![
            member_loop(vec![json!({ "kind": "chooseObjects", "player": member() })]),
            json!({ "kind": "sacrificePermanents", "player": {"kind": "eachPlayer"} }),
        ],
        vec![member_loop(vec![draw(pending_that_many())])],
    ];
    assert!(bind_member_step_quantities(&mut procedure, None).is_err());
    // A simultaneous loss names no member whose own result it restates.
    let mut batch = vec![
        vec![member_loop(vec![
            json!({ "kind": "discardHand", "player": member() }),
        ])],
        vec![json!({
            "kind": "loseLife",
            "player": {"kind": "eachPlayer"},
            "amount": pending_that_many(),
        })],
    ];
    assert!(bind_member_step_quantities(&mut batch, None).is_err());
}
