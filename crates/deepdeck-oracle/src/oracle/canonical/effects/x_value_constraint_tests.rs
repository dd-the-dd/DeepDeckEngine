use super::*;
use crate::oracle::syntax::recognize_entities;

fn final_sentence(text: &str) -> Option<(usize, MachineResult<XValueConstraint>)> {
    final_x_value_constraint_sentence(&recognize_entities(text))
}

#[test]
fn only_a_final_top_level_sentence_is_a_constraint() {
    let text = "Draw X cards. X can't be 0.";
    let (start, reading) = final_sentence(text).expect("a final constraint sentence");
    assert_eq!(&text[start..], "X can't be 0.");
    assert_eq!(
        reading.expect("a readable bound"),
        XValueConstraint::NonZero
    );
    let (start, reading) =
        final_sentence("X can't be greater than the number of players in the game.")
            .expect("a paragraph that is only the sentence");
    assert_eq!(start, 0);
    assert!(matches!(reading, Ok(XValueConstraint::AtMost(_))));
    // Followed by more rules, inside a bullet, or not at a sentence start:
    // the ordinary parser keeps the whole ability.
    for text in [
        "Draw X cards. X can't be 0. Activate only as a sorcery.",
        "Choose one \u{2014}\n\u{2022} Draw X cards. X can't be 0.",
        "This ability can't be copied and X can't be 0.",
    ] {
        assert!(final_sentence(text).is_none(), "{text}");
    }
}

#[test]
fn an_unread_bound_fails_explicitly() {
    let (_, reading) = final_sentence("Draw X cards. X can't be greater than the moon.")
        .expect("a constraint sentence");
    assert!(reading.is_err());
    let (_, reading) =
        final_sentence("Draw X cards. X can't be greater than X.").expect("a constraint sentence");
    assert!(reading.is_err(), "a circular bound");
}

#[test]
fn the_bound_amends_only_an_announced_x() {
    let mut spell = json!({ "kind": "spellAbility", "effects": [] });
    apply_x_value_constraint(&mut spell, &XValueConstraint::NonZero, true).expect("cast X");
    assert_eq!(
        spell["declaration"]["decisions"][0],
        json!({ "id": "xValue", "kind": "chooseNumber", "minimum": 1 })
    );
    let mut without_x = json!({ "kind": "spellAbility", "effects": [] });
    assert!(apply_x_value_constraint(&mut without_x, &XValueConstraint::NonZero, false).is_err());
    let mut trigger = json!({ "kind": "triggeredAbility", "effects": [] });
    assert!(apply_x_value_constraint(&mut trigger, &XValueConstraint::NonZero, true).is_err());
    let mut activation = json!({
        "kind": "activatedAbility",
        "declaration": { "kind": "castingDeclaration", "decisions": [x_value()] },
    });
    apply_x_value_constraint(&mut activation, &XValueConstraint::NonZero, false)
        .expect("declared X");
    assert_eq!(
        activation["declaration"]["decisions"][0]["minimum"],
        json!(1)
    );
}
