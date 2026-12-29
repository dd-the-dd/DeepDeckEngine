use super::*;
use crate::oracle::syntax::recognize_entities;

fn expanded(text: &str) -> Option<String> {
    let expansion = expand_restated_search_process(&recognize_entities(text))?;
    assert!(
        expansion
            .tokens
            .iter()
            .enumerate()
            .all(|(index, token)| token.index == index)
    );
    Some(
        expansion
            .tokens
            .iter()
            .map(|token| token.raw.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

const SEARCH: &str = "Search your library for an instant card with mana value 3, reveal it, and put it into your hand.";

#[test]
fn the_search_is_written_out_once_per_restated_value() {
    let search = |value: &str| {
        format!(
            "search your library for an instant card with mana value {value} , reveal it , and put it into your hand ."
        )
    };
    let two = expanded(&format!(
        "{SEARCH} Then repeat this process for instant cards with mana values 2 and 1. Then shuffle."
    ));
    assert_eq!(
        two.as_deref(),
        Some(
            format!(
                "{} then {} then {} then shuffle .",
                search("3"),
                search("2"),
                search("1")
            )
            .as_str()
        )
    );
    let one = expanded(&format!(
        "{SEARCH} Repeat this process for instant cards with mana value 5. Then shuffle."
    ));
    assert_eq!(
        one.as_deref(),
        Some(format!("{} {} then shuffle .", search("3"), search("5")).as_str())
    );
}

#[test]
fn another_restatement_is_not_claimed() {
    for text in [
        // Another noun than the one searched for.
        format!("{SEARCH} Then repeat this process for sorcery cards with mana values 2 and 1."),
        // Another quality.
        format!("{SEARCH} Then repeat this process for instant cards with power 2."),
        // Values without their conjunction.
        format!("{SEARCH} Then repeat this process for instant cards with mana values 2, 1."),
        format!("{SEARCH} Then repeat this process for instant cards with mana values 2 or 1."),
        // A plain repetition belongs to the shared reader.
        format!("{SEARCH} Then repeat this process."),
        // A bound on the value is not one value.
        "Search your library for an instant card with mana value 3 or less, reveal it, and put it into your hand. Then repeat this process for instant cards with mana value 2.".to_string(),
        // Another first instruction.
        "Draw a card. Then repeat this process for instant cards with mana value 2.".to_string(),
    ] {
        assert_eq!(expanded(&text), None, "{text}");
    }
}
