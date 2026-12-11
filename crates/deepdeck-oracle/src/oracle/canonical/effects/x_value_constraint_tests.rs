use super::*;
use crate::oracle::syntax::recognize_entities;

fn declarations(text: &str) -> Option<(String, MachineResult<Vec<XValueConstraint>>)> {
    let sentences = x_declaration_sentences(&recognize_entities(text))?;
    Some((
        text_without_x_declarations(text, &sentences.ranges),
        sentences.reading,
    ))
}

#[test]
fn a_top_level_declaration_sentence_is_removed_wherever_it_stands() {
    let (rest, reading) = declarations("Draw X cards. X can't be 0.").expect("a final bound");
    assert_eq!(rest, "Draw X cards.");
    assert_eq!(
        reading.expect("a readable bound"),
        vec![XValueConstraint::NonZero]
    );
    // Followed by another rule of the same ability.
    let (rest, reading) = declarations("Draw X cards. X can't be 0. Activate only as a sorcery.")
        .expect("a non-final bound");
    assert_eq!(rest, "Draw X cards. Activate only as a sorcery.");
    assert_eq!(
        reading.expect("a readable bound"),
        vec![XValueConstraint::NonZero]
    );
    let (rest, reading) =
        declarations("X can't be greater than the number of players in the game.")
            .expect("a paragraph that is only the sentence");
    assert!(rest.is_empty());
    assert!(matches!(
        reading.as_deref(),
        Ok([XValueConstraint::AtMost(_)])
    ));
}

#[test]
fn a_definition_sentence_declares_the_value_of_x() {
    let (rest, reading) = declarations(
        "Put X +1/+1 counters on target creature. X is the number of cards in your hand.",
    )
    .expect("a definition sentence");
    assert_eq!(rest, "Put X +1/+1 counters on target creature.");
    assert!(matches!(
        reading.as_deref(),
        Ok([XValueConstraint::Defined(_)])
    ));
    // A definition that reads X itself is not a value.
    let (_, reading) = declarations("Draw X cards. X is X plus one.").expect("a sentence");
    assert!(reading.is_err(), "a circular definition");
}

#[test]
fn modal_declarations_apply_once_only_when_every_mode_repeats_them() {
    let (rest, reading) = declarations(
        "Choose one \u{2014}\n\u{2022} Prevent the next X damage that would be dealt to target creature this turn. Spend only white mana on X.\n\u{2022} Target creature gets +X/+0 until end of turn. Spend only white mana on X.",
    )
    .expect("a declaration every mode repeats");
    assert!(!rest.contains("Spend only"), "{rest}");
    assert!(matches!(
        reading.as_deref(),
        Ok([XValueConstraint::ManaType(_)])
    ));
    // One mode only: the ordinary parser keeps (and reports) the whole text.
    assert!(
        declarations(
            "Choose one \u{2014}\n\u{2022} Draw X cards. X can't be 0.\n\u{2022} Discard a card."
        )
        .is_none()
    );
}

#[test]
fn other_placements_are_left_to_the_ordinary_parser() {
    for text in [
        "This ability can't be copied and X can't be 0.",
        "Spend only white mana on X.",
        "Target creature gains \"{X}: Draw X cards. X can't be 0.\"",
    ] {
        assert!(declarations(text).is_none(), "{text}");
    }
}

#[test]
fn an_unread_declaration_fails_explicitly() {
    let (_, reading) = declarations("Draw X cards. X can't be greater than the moon.")
        .expect("a constraint sentence");
    assert!(reading.is_err());
    let (_, reading) =
        declarations("Draw X cards. X can't be greater than X.").expect("a constraint sentence");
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

fn x_activation() -> Value {
    json!({
        "kind": "activatedAbility",
        "costs": [
            { "kind": "payMana", "manaCost": "{X}" },
            { "kind": "tap", "object": { "kind": "self" } },
        ],
        "declaration": { "kind": "castingDeclaration", "decisions": [x_value()] },
    })
}

#[test]
fn a_definition_replaces_the_chosen_x_of_an_activation_paying_x() {
    let value = NumericExpression::Atom(NumericAtom::Integer(2));
    let lowered = lower_numeric_expression(&value).expect("an executable literal");
    let definition = XValueConstraint::Defined(value);
    let mut activation = x_activation();
    apply_x_value_constraint(&mut activation, &definition, false).expect("an {X} activation");
    assert_eq!(activation["activationXValue"], lowered);
    assert_eq!(activation["declaration"]["decisions"], json!([]));
    // A second definition, a bounded choice, or no {X} cost fails.
    assert!(apply_x_value_constraint(&mut activation, &definition, false).is_err());
    let mut bounded = x_activation();
    apply_x_value_constraint(&mut bounded, &XValueConstraint::NonZero, false).expect("bound");
    assert!(apply_x_value_constraint(&mut bounded, &definition, false).is_err());
    let mut spell = json!({ "kind": "spellAbility", "effects": [] });
    assert!(apply_x_value_constraint(&mut spell, &definition, true).is_err());
}
