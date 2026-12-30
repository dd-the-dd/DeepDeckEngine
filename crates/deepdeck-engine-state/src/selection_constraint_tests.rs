use std::collections::BTreeMap;

use super::SelectionConstraint;
use crate::{
    DecisionChoice, DecisionKind, EngineDecisionRequest, validate_decision_card_instance_ids,
};

fn ids(cards: &[&str]) -> Vec<String> {
    cards.iter().map(ToString::to_string).collect()
}

fn lists(values: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    values
        .iter()
        .map(|(id, values)| (id.to_string(), ids(values)))
        .collect()
}

#[test]
fn a_set_is_read_as_a_whole() {
    let names = SelectionConstraint::DistinctValues {
        property: "name".to_string(),
        values: [("a1", "A"), ("a2", "A"), ("b", "B")]
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .into(),
    };
    assert!(names.admits(&ids(&[])));
    assert!(names.admits(&ids(&["a1", "b"])));
    assert!(!names.admits(&ids(&["a1", "a2"])));
    assert!(!names.admits(&ids(&["a1", "unread"])), "never assumed");

    let costs = [("one", 1), ("two", 2), ("four", 4)]
        .map(|(id, value)| (id.to_string(), value))
        .into();
    let at_most = SelectionConstraint::TotalAtMost {
        property: "manaValue".to_string(),
        value: 4,
        values: costs,
    };
    assert!(at_most.admits(&ids(&["one", "two"])));
    assert!(!at_most.admits(&ids(&["one", "four"])));
    assert!(!at_most.may_be_completed(&ids(&["one", "four"])));

    let shared = |only_between_cards| SelectionConstraint::SharedValue {
        property: "landType".to_string(),
        only_between_cards,
        values: lists(&[
            ("dual", &["Island", "Swamp"]),
            ("swamp", &["Swamp"]),
            ("plains", &["Plains"]),
            ("none", &[]),
        ]),
    };
    assert!(shared(true).admits(&ids(&["dual", "swamp"])));
    assert!(!shared(true).admits(&ids(&["dual", "plains"])));
    assert!(shared(true).admits(&ids(&["none"])));
    assert!(!shared(false).admits(&ids(&["none"])));

    let colors = SelectionConstraint::OneValueEach {
        property: "color".to_string(),
        values: lists(&[("gold", &["W", "U"]), ("white", &["W"]), ("white2", &["W"])]),
    };
    assert!(colors.admits(&ids(&["gold", "white"])), "gold as blue");
    assert!(!colors.admits(&ids(&["white", "white2"])));

    let types = SelectionConstraint::DistinctValueCountAtLeast {
        property: "cardType".to_string(),
        value: 2,
        values: lists(&[("both", &["Artifact", "Creature"]), ("land", &["Land"])]),
    };
    assert!(types.admits(&ids(&["both"])));
    assert!(!types.admits(&ids(&["land"])));
    assert!(types.may_be_completed(&ids(&["land"])));
}

/// The client is told the constraint, and an answer that breaks it is
/// refused with the reason before the effect reads it.
#[test]
fn a_decision_states_its_constraints_and_refuses_an_illegal_set() {
    let request = EngineDecisionRequest {
        decided_by_player_id: None,
        id: "resolution:stack:1:searchedCards".to_string(),
        kind: DecisionKind::ResolutionChoice,
        player_id: "player-0".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: Some(DecisionChoice::CardSelection {
            decision_id: "searchedCards".to_string(),
            candidate_card_instance_ids: ids(&["a1", "a2", "b"]),
            minimum: 0,
            maximum: 3,
            prompt: "Search".to_string(),
            set_constraints: vec![SelectionConstraint::DistinctValues {
                property: "name".to_string(),
                values: [("a1", "A"), ("a2", "A"), ("b", "B")]
                    .map(|(id, name)| (id.to_string(), name.to_string()))
                    .into(),
            }],
        }),
        options: Vec::new(),
    };
    let sent = serde_json::to_value(&request).expect("serializable");
    let constraint = &sent["choice"]["setConstraints"][0];
    assert_eq!(constraint["kind"], "distinctValues");
    assert_eq!(constraint["values"]["a2"], "A");
    assert!(validate_decision_card_instance_ids(&request, &ids(&["a1", "b"])).is_ok());
    let refusal = validate_decision_card_instance_ids(&request, &ids(&["a1", "a2"]))
        .expect_err("two cards of one name");
    assert!(
        refusal.to_string().contains("must differ in name"),
        "{refusal}"
    );
}
