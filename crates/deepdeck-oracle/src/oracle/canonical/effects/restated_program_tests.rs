use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};
use serde_json::Value;

fn parse(text: &str) -> OracleCardParseResult {
    let request = OracleCardParseRequest {
        card_name: "Restated Probe".to_string(),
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

fn spell_effects(text: &str) -> Vec<Value> {
    let parsed = parse(text);
    assert_eq!(parsed.status, "canonical", "{text}: {parsed:#?}");
    parsed
        .abilities
        .iter()
        .filter_map(|ability| ability.rule.as_ref())
        .find(|rule| rule["kind"] == "spellAbility")
        .and_then(|rule| rule["effects"].as_array().cloned())
        .expect("a spell ability")
}

fn of_kind<'a>(effects: &'a [Value], kind: &str) -> Vec<&'a Value> {
    effects
        .iter()
        .filter(|effect| effect["kind"] == kind)
        .collect()
}

#[test]
fn a_restated_search_is_the_written_out_program() {
    let restated = spell_effects(
        "Search your library for an instant card with mana value 3, reveal it, and put it into your hand. Then repeat this process for instant cards with mana values 2 and 1. Then shuffle.",
    );
    let written_out = spell_effects(
        "Search your library for an instant card with mana value 3, reveal it, and put it into your hand. Then search your library for an instant card with mana value 2, reveal it, and put it into your hand. Then search your library for an instant card with mana value 1, reveal it, and put it into your hand. Then shuffle.",
    );
    assert_eq!(restated, written_out);
    assert_eq!(of_kind(&restated, "chooseCards").len(), 3);
    assert_eq!(of_kind(&restated, "shuffleZone").len(), 1);
}

const LOOK: &str = "Look at the top X cards of your library, where X is the number of lands you control. Put one of those cards into your hand.";
const REST: &str = "Put the rest on the bottom of your library in a random order.";

#[test]
fn a_replaced_number_changes_only_the_count_of_the_one_choice() {
    let effects = spell_effects(&format!(
        "Kicker {{1}}{{U}}\n{LOOK} If this spell was kicked, put two of those cards into your hand instead. {REST}"
    ));
    let choices = of_kind(&effects, "chooseCards");
    assert_eq!(choices.len(), 1);
    let count = &choices[0]["count"];
    assert_eq!(count["kind"], "minimum");
    let replaced = &count["operands"][0];
    assert_eq!(replaced["kind"], "conditionalValue");
    assert_eq!(replaced["condition"]["kind"], "wasKicked");
    assert_eq!(replaced["ifTrue"]["value"], 2);
    assert_eq!(replaced["ifFalse"]["value"], 1);
    // The cards taken, then one remainder.
    assert_eq!(of_kind(&effects, "moveCards").len(), 2);
    assert_eq!(of_kind(&effects, "conditional").len(), 0);
}

#[test]
fn a_replacement_of_something_else_is_refused() {
    for sentence in [
        // Another destination than the replaced one.
        "If this spell was kicked, put two of those cards onto the battlefield instead.",
        // An additional instruction, not a replacement.
        "If this spell was kicked, put two of those cards into your hand.",
        // A condition the shared reader does not know.
        "If you are feeling lucky, put two of those cards into your hand instead.",
    ] {
        let text = format!("Kicker {{1}}{{U}}\n{LOOK} {sentence} {REST}");
        let parsed = parse(&text);
        let replaced = parsed.abilities.iter().any(|ability| {
            ability
                .rule
                .as_ref()
                .is_some_and(|rule| rule.to_string().contains("conditionalValue"))
        });
        assert!(!replaced, "{text}");
    }
}
