use deepdeck_oracle::oracle::{
    OracleCardParseRequest, OracleCardParseResult, RecognizerProvenance, parse_oracle_card,
};

fn parse(oracle_text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Grammar Probe".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{B/P}".to_string()),
        oracle_text: Some(oracle_text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

#[test]
fn malformed_family_members_fail_in_the_committed_child() {
    // A matching glossary is retained as a validated rules marker.
    let valid = parse("({B/P} can be paid with either {B} or 2 life.)");
    assert_eq!(valid.status, "canonical");
    assert_eq!(valid.abilities.len(), 1);
    assert_eq!(valid.abilities[0].recognizer, RecognizerProvenance::Native);
    assert_eq!(
        valid.abilities[0].rule.as_ref().unwrap()["kind"],
        "rulesMarker"
    );
    // CR 207.2: a reminder-only line has no rules meaning. When the committed
    // child rejects the color mismatch, the line is dropped as reminder text
    // instead of being retained as a validated marker.
    let mismatch = parse("({B/P} can be paid with either {U} or 2 life.)");
    assert!(mismatch.abilities.is_empty(), "{:#?}", mismatch.abilities);

    let bad_reference = parse(
        "Choose target card in a graveyard other than a basic land card. Search its owner's graveyard, hand, and library for any number of cards with the same name as this card and exile them. Then that player shuffles.",
    );
    assert_eq!(bad_reference.status, "unsupported");
    assert_eq!(
        bad_reference.abilities[0].recognizer,
        RecognizerProvenance::Native
    );
    assert_eq!(
        bad_reference.abilities[0].diagnostics[0].state.as_deref(),
        Some("same-name-search.target-reference")
    );
}
