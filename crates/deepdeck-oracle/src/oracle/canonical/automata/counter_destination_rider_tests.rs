//! `If that spell is countered this way, exile it instead ...` amends the
//! counter action before it in a program, under `unless` and in a mode.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(text: &str) -> OracleCardParseResult {
    let request = OracleCardParseRequest {
        card_name: "Counter Probe".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{1}{U}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes")
}

const RIDER: &str = "If that spell is countered this way, exile it instead of putting it into its owner's graveyard.";

#[test]
fn the_destination_rider_amends_a_counter_in_every_program() {
    for text in [
        format!("Counter target spell unless its controller pays {{3}}. {RIDER}"),
        format!("Counter target spell. {RIDER} Draw a card."),
        format!(
            "Choose one \u{2014}\n\u{2022} Counter target artifact or enchantment spell. {RIDER}\n\u{2022} Counter target activated or triggered ability."
        ),
    ] {
        let parsed = parse(&text);
        assert_eq!(parsed.status, "canonical", "{text}: {parsed:#?}");
        let rules = serde_json::to_string(
            &parsed
                .abilities
                .iter()
                .map(|ability| &ability.rule)
                .collect::<Vec<_>>(),
        )
        .expect("rules serialize");
        assert_eq!(rules.matches("\"exileInstead\":true").count(), 1, "{text}");
    }
}

#[test]
fn the_destination_rider_needs_one_countered_spell() {
    for text in [
        format!("Draw a card. {RIDER}"),
        format!("Counter up to two target spells. {RIDER}"),
        "Counter target spell unless its controller pays {3}. If that spell is countered this way, exile it instead of putting it into its owner's hand.".to_string(),
    ] {
        assert_ne!(parse(&text).status, "canonical", "{text}");
    }
}
