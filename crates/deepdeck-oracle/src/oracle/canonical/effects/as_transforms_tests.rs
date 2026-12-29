use serde_json::{Value, json};

use crate::oracle::{
    OracleCardFace, OracleCardParseRequest, OracleCardParseResult, parse_oracle_card,
};

fn face(
    id: &str,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    oracle_text: &str,
) -> OracleCardFace {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "typeLine": type_line,
        "manaCost": mana_cost,
        "oracleText": oracle_text,
    }))
    .expect("a card face")
}

fn parse(back: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Quiet Pupil // Loud Master".to_string(),
        type_line: "Creature \u{2014} Human // Creature \u{2014} Angel".to_string(),
        mana_cost: Some("{2}{B}".to_string()),
        oracle_text: None,
        layout: Some("transform".to_string()),
        faces: vec![
            face(
                "front",
                "Quiet Pupil",
                "Creature \u{2014} Human",
                Some("{2}{B}"),
                "Whenever this creature attacks, transform this creature.",
            ),
            face("back", "Loud Master", "Creature \u{2014} Angel", None, back),
        ],
    })
}

fn back_rule(back: &str) -> Value {
    let parsed = parse(back);
    assert_eq!(
        parsed.status, "canonical",
        "{back}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .last()
        .and_then(|ability| ability.rule.clone())
        .expect("the back face's rule")
}

#[test]
fn an_emblem_is_got_as_the_source_transforms_without_a_trigger() {
    let rule = back_rule(
        "Super Nova \u{2014} As this creature transforms into Loud Master, you get an emblem with \"Whenever a creature dies, target opponent loses 1 life and you gain 1 life.\"",
    );
    assert_eq!(rule["kind"], "replacementEffect");
    assert_eq!(
        rule["event"],
        json!({ "kind": "wouldTransform", "object": { "kind": "self" } })
    );
    let program = rule["replacement"].as_array().expect("a program");
    assert_eq!(program.len(), 1);
    assert_eq!(program[0]["kind"], "createEmblem");
    assert_eq!(program[0]["abilities"][0]["triggerZone"], "command");
}

#[test]
fn a_trigger_on_the_same_event_stays_a_trigger() {
    let rule = back_rule("When this creature transforms into Loud Master, draw a card.");
    assert_eq!(rule["kind"], "triggeredAbility");
}

#[test]
fn the_named_face_must_print_the_ability_and_nothing_is_targeted() {
    for back in [
        "As this creature transforms into Quiet Pupil, draw a card.",
        "As this creature transforms into Loud Master, destroy target creature.",
        "As this creature transforms, draw a card.",
    ] {
        assert_ne!(parse(back).status, "canonical", "{back}");
    }
}
