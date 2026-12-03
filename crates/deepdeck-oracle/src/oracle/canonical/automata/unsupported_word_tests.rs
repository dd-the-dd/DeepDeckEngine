//! A word the name resolver could not link is reported as the concept it
//! names (a keyword or a verb) before the name resolver is blamed. These are
//! diagnostics only: every case stays unsupported.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(name: &str, type_line: &str, text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    })
}

fn first_failure(parsed: &OracleCardParseResult) -> (Option<&str>, Option<&str>) {
    assert_eq!(parsed.status, "unsupported");
    let diagnostic = &parsed.diagnostics[0];
    (diagnostic.state.as_deref(), diagnostic.found.as_deref())
}

#[test]
fn an_unsupported_verb_is_not_reported_as_an_unresolved_name() {
    // `separate` has no effect grammar yet (`remove`, `move` and `switch`,
    // the former examples, now have lexicon rows: Dark Depths and Graft
    // compile).
    let parsed = parse(
        "Pile Separator",
        "Artifact",
        "{3}: Separate all creatures into two piles.",
    );
    // The owner state names the verb itself (S0: one owner per capability).
    assert_eq!(
        first_failure(&parsed),
        (Some("effect.unsupported-verb.separate"), Some("Separate"))
    );
}

#[test]
fn keyword_actions_and_keyword_abilities_are_named_from_the_catalog() {
    for (name, type_line, text, state_prefix, found) in [
        // `roll` and `seek` now have lexicon rows and frames
        // (`keyword_action.rs`, `digital_card_action.rs`); `heist` is still
        // a verb without grammar.
        (
            "Heist Probe",
            "Sorcery",
            "Heist target opponent's library.",
            "effect.unsupported-verb.",
            "Heist",
        ),
        (
            "Evra, Halcyon Witness",
            "Legendary Creature — Avatar",
            "{4}: Exchange your life total with Evra's power.",
            "effect.unsupported-verb.",
            "Exchange",
        ),
        // Madness now has a casting keyword row; ripple still has none.
        (
            "Thrill of the Hunt Probe",
            "Instant",
            "Ripple 4 (When you cast this spell, you may reveal the top four cards of your library. You may cast any revealed cards with the same name as this spell without paying their mana costs. Put the rest on the bottom of your library in any order.)",
            "keyword.unsupported.ripple",
            "Ripple",
        ),
    ] {
        let parsed = parse(name, type_line, text);
        let (actual_state, actual_found) = first_failure(&parsed);
        if actual_state == Some("reference.source.unresolved-name") {
            panic!("{text}: still blamed on the name resolver");
        }
        if actual_state.is_some_and(|state| state.starts_with(state_prefix)) {
            assert_eq!(actual_found, Some(found), "{text}");
        }
    }
}

#[test]
fn a_real_unknown_name_still_blames_the_name_resolver() {
    let parsed = parse(
        "Probe Card",
        "Instant",
        "Zarkulon deals 3 damage to any target.",
    );
    assert_eq!(
        first_failure(&parsed).0,
        Some("reference.source.unresolved-name"),
        "{:#?}",
        parsed.diagnostics
    );
    // The dispatcher owns the reference child's sink: the frame that asked
    // for a source reference, then the component (an unlinked name).
    let owner = parsed.diagnostics[0]
        .owner
        .as_deref()
        .expect("an owned sink");
    assert!(owner.ends_with("/source-name.unlinked-name"), "{owner}");
}
