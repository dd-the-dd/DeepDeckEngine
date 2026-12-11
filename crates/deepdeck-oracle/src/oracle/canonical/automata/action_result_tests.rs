//! Unit tests for the `OBJECTS VERBed this way` child; card-level proofs live
//! in the canonical result-reuse tests.
use super::*;
use crate::oracle::syntax::recognize_entities;

fn read(text: &str) -> MachineResult<ActionResultReferenceNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("action-result-test", &tokens);
    let node = recognize_action_result_reference(&mut cursor)?;
    cursor.finish()?;
    Ok(node)
}

#[test]
fn restated_noun_and_verb_are_typed() {
    let node = read("creature destroyed this way").expect("destroyed result");
    assert_eq!(node.verb, ActionResultVerb::Destroyed);
    let node = read("creature card milled this way").expect("milled result");
    assert_eq!(node.verb, ActionResultVerb::Milled);
    assert!(node.predicate.has_domain(ObjectKind::Card));
}

#[test]
fn other_verbs_and_controlled_nouns_are_refused() {
    // `returned` and `tapped` are restated results (operand tails); a verb
    // with no recorded result is still refused.
    assert!(action_result_reference_starts_text(
        "creature returned this way"
    ));
    assert!(!action_result_reference_starts_text(
        "creature regenerated this way"
    ));
    assert!(read("creature you control destroyed this way").is_err());
}

fn action_result_reference_starts_text(text: &str) -> bool {
    let tokens = recognize_entities(text);
    let cursor = OracleTokenCursor::new("action-result-test", &tokens);
    action_result_reference_starts(&cursor)
}

#[test]
fn discarded_is_a_restated_card_verb() {
    let node = read("nonland card discarded this way").expect("discarded result");
    assert_eq!(node.verb, ActionResultVerb::Discarded);
    assert!(node.verb.preserves_card_characteristics());
    assert!(!ActionResultVerb::Destroyed.preserves_card_characteristics());
}

#[test]
fn quantity_producers_are_typed_by_runtime_kind() {
    assert_eq!(
        ActionResultQuantity::ObjectCount.produced_by("discardHand"),
        Some(ActionResultField::Count)
    );
    assert_eq!(
        ActionResultQuantity::ObjectCount.produced_by("drawCards"),
        Some(ActionResultField::Objects)
    );
    assert_eq!(
        ActionResultQuantity::Amount.produced_by("loseLife"),
        Some(ActionResultField::Integer)
    );
    // `that much` after an action that affects objects counts them
    // (`Sacrifice any number of Mountains. Landslide deals that much
    // damage`); `that many` never reads life lost.
    assert_eq!(
        ActionResultQuantity::Amount.produced_by("mill"),
        Some(ActionResultField::Objects)
    );
    assert_eq!(
        ActionResultQuantity::ObjectCount.produced_by("loseLife"),
        None
    );
    // A selected batch measures `that much`; one fixed permanent (`sacrifice
    // Tellah and it deals that much damage`) never does.
    assert_eq!(
        ActionResultQuantity::Amount.produced_by("sacrificePermanents"),
        Some(ActionResultField::Objects)
    );
    assert_eq!(
        ActionResultQuantity::Amount.produced_by("sacrificePermanent"),
        None
    );
    for quantity in ActionResultQuantity::ALL {
        assert_eq!(
            ActionResultQuantity::from_ir_name(quantity.ir_name()),
            Some(quantity)
        );
    }
}

#[test]
fn restated_destinations_are_part_of_the_participle() {
    let node = read("land card put into their graveyard this way").expect("mill destination");
    assert_eq!(node.verb, ActionResultVerb::PutIntoGraveyard);
    let node = read("creature card put into a graveyard this way").expect("any graveyard");
    assert_eq!(node.verb, ActionResultVerb::PutIntoGraveyard);
    let node = read("creature card put into your graveyard this way").expect("your graveyard");
    assert_eq!(node.verb, ActionResultVerb::PutIntoYourGraveyard);
    let node = read("card put into exile this way").expect("exile destination");
    assert_eq!(node.verb, ActionResultVerb::Exiled);
    let node = read("card drawn this way").expect("drawn result");
    assert_eq!(node.verb, ActionResultVerb::Drawn);
    assert!(node.verb.preserves_card_characteristics());
}

#[test]
fn an_exile_origin_is_an_adjunct_but_a_returned_owner_is_not_read() {
    // `exiled from their hand` is the typed origin adjunct of an exile; `to
    // your hand` (an owner filter of returned cards) is still not read.
    let node = read("card exiled from their hand this way").expect("origin adjunct");
    assert_eq!(node.verb, ActionResultVerb::Exiled);
    assert_eq!(node.adjuncts.origin, Some(ResultOriginZone::Hand));
    assert!(!node.adjuncts.origin_is_controllers);
    let node = read("cards exiled from your graveyard this way").expect("your origin");
    assert_eq!(node.adjuncts.origin, Some(ResultOriginZone::Graveyard));
    assert!(node.adjuncts.origin_is_controllers);
    // An origin belongs only to an exile.
    assert!(!action_result_reference_starts_text(
        "card discarded from their hand this way"
    ));
    assert!(!action_result_reference_starts_text(
        "card returned to your hand this way"
    ));
    assert!(action_result_reference_starts_text(
        "permanent returned to its owner's hand this way"
    ));
}

#[test]
fn put_into_your_graveyard_restates_only_the_controller_s_mill() {
    let controller = serde_json::json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    let own = serde_json::json!({ "kind": "mill", "player": controller, "count": 2 });
    let other = serde_json::json!({
        "kind": "mill",
        "player": { "kind": "chosenTargets", "id": "target" },
        "count": 2,
    });
    assert!(ActionResultVerb::PutIntoYourGraveyard.records_result(&own));
    assert!(!ActionResultVerb::PutIntoYourGraveyard.records_result(&other));
    assert!(ActionResultVerb::PutIntoGraveyard.records_result(&other));
}

#[test]
fn a_relative_characteristic_restricts_the_restated_noun() {
    let node = read("card exiled this way that's a creature card").expect("relative tail");
    assert_eq!(node.verb, ActionResultVerb::Exiled);
    assert!(matches!(node.predicate, ObjectPredicate::Intersection(_)));
    // The relative names no controller of its own.
    assert!(read("card exiled this way that's a creature you control").is_err());
}

#[test]
fn past_controller_performer_and_death_tails_are_typed_adjuncts() {
    let node =
        read("creatures you controlled that were destroyed this way").expect("past controller");
    assert_eq!(node.verb, ActionResultVerb::Destroyed);
    assert_eq!(
        node.adjuncts.last_controller,
        Some(ResultPlayer::Controller)
    );
    let node = read("creatures you controlled that died this way").expect("death");
    assert_eq!(node.verb, ActionResultVerb::Died);
    let node = read("cards they exiled this way").expect("performer");
    assert_eq!(node.adjuncts.performer, Some(ResultPlayer::ActingPlayer));
    let node = read("cards you drew this way").expect("drew");
    assert_eq!(node.verb, ActionResultVerb::Drawn);
    assert_eq!(node.adjuncts.performer, Some(ResultPlayer::Controller));
    let node = read("creature that was sacrificed this way").expect("passive relative");
    assert_eq!(node.verb, ActionResultVerb::Sacrificed);
    assert!(node.adjuncts.is_empty());
}

#[test]
fn incomplete_tails_are_refused() {
    // A past controller needs its relative clause; `this way` must close.
    assert!(read("creatures you controlled destroyed this way").is_err());
    assert!(!action_result_reference_starts_text(
        "creatures you controlled that were destroyed"
    ));
    assert!(!action_result_reference_starts_text("creature that died"));
}

#[test]
fn a_bare_result_consumer_refuses_every_adjunct() {
    for text in [
        "card exiled from their hand this way",
        "creatures you controlled that were destroyed this way",
        "creature that died this way",
        "cards they exiled this way",
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("action-result-test", &tokens);
        let node = recognize_action_result_reference(&mut cursor).expect(text);
        assert!(
            require_no_result_adjuncts(&mut cursor, &node).is_err(),
            "{text}"
        );
    }
    let tokens = recognize_entities("creature destroyed this way");
    let mut cursor = OracleTokenCursor::new("action-result-test", &tokens);
    let node = recognize_action_result_reference(&mut cursor).expect("bare");
    assert!(require_no_result_adjuncts(&mut cursor, &node).is_ok());
}
