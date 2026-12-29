use super::*;

fn readings(text: &str) -> Option<Vec<String>> {
    let tokens = recognize_entities(text);
    Some(
        restate_declared_target_vote(&tokens)?
            .readings
            .iter()
            .map(|tokens| {
                tokens
                    .iter()
                    .map(|token| token.raw.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect(),
    )
}

const VOTE: &str = "Starting with you, each player votes for denial or duplication.";

#[test]
fn exclusive_outcomes_about_the_declared_spell_have_two_readings() {
    let readings = readings(&format!(
        "Choose target instant or sorcery spell. {VOTE} If denial gets more votes, counter the spell. If duplication gets more votes or the vote is tied, copy the spell. You may choose new targets for the copy."
    ))
    .expect("a vote about a declared target");
    let head =
        "choose target instant or sorcery spell . each player votes for denial or duplication .";
    let counter = "if denial gets more votes , counter that spell .";
    let copy = "if duplication gets more votes or the vote is tied , copy that spell . you may choose new targets for the copy .";
    assert_eq!(
        readings,
        vec![
            format!("{head} {counter} {copy}"),
            format!("{head} {copy} {counter}")
        ]
    );
}

#[test]
fn outcomes_not_proven_exclusive_keep_their_order() {
    for text in [
        // The same option twice: both sentences may be performed.
        format!(
            "Choose target instant or sorcery spell. {VOTE} If denial gets more votes, counter the spell. If denial gets more votes, copy the spell."
        ),
        // A later instruction performed either way.
        format!(
            "Choose target instant or sorcery spell. {VOTE} If denial gets more votes, counter the spell. If duplication gets more votes, copy the spell. Draw a card."
        ),
    ] {
        assert_eq!(readings(&text).map(|readings| readings.len()), Some(1));
    }
}

#[test]
fn the_spell_of_two_declarations_is_not_resolved() {
    let restated = readings(&format!(
        "Choose target spell. {VOTE} If denial gets more votes, counter the spell. If duplication gets more votes, this spell deals 2 damage to target creature."
    ))
    .expect("a vote after a declaration");
    assert!(
        restated
            .iter()
            .all(|text| text.contains("counter the spell"))
    );
}

#[test]
fn a_leading_vote_or_another_first_player_is_not_claimed() {
    for text in [
        format!("{VOTE} If denial gets more votes, draw a card."),
        "Choose target creature. Starting with an opponent, each player votes for denial or duplication.".to_string(),
        "Choose target creature. Each player votes for denial or duplication.".to_string(),
    ] {
        assert_eq!(readings(&text), None, "{text}");
    }
}
