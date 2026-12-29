//! `If X is N or more, SOURCE deals AMOUNT damage divided as you choose among
//! them instead.` replaces the divided amount and declares nothing new.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(text: &str) -> OracleCardParseResult {
    let request = OracleCardParseRequest {
        card_name: "Division Probe".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{X}{R}{R}".to_string()),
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

const DIVIDED: &str = "Division Probe deals X damage divided as you choose among up to two target creatures and/or planeswalkers.";

#[test]
fn a_threshold_on_x_replaces_the_divided_amount_of_one_declaration() {
    for rider in [
        "If X is 6 or more, Division Probe deals twice X damage divided as you choose among them instead.",
        "If X is 6 or greater, it deals twice X damage divided as you choose among them instead.",
    ] {
        let text = format!("{DIVIDED} {rider}");
        let parsed = parse(&text);
        assert_eq!(parsed.status, "canonical", "{text}: {parsed:#?}");
        let rule = parsed.abilities[0].rule.as_ref().expect("one rule");
        let decisions = rule["declaration"]["decisions"]
            .as_array()
            .expect("the declaration");
        assert_eq!(decisions.len(), 2, "one target slot and one division");
        let quantity = &decisions[1]["quantity"];
        assert_eq!(quantity["kind"], "conditionalValue");
        assert_eq!(quantity["condition"]["operator"], ">=");
        assert_eq!(quantity["condition"]["left"]["decisionId"], "xValue");
        assert_eq!(quantity["condition"]["right"]["value"], 6);
        assert_eq!(quantity["ifTrue"]["kind"], "multiply");
        assert_eq!(quantity["ifFalse"]["decisionId"], "xValue");
        assert_eq!(rule["effects"].as_array().map(Vec::len), Some(1));
    }
}

#[test]
fn a_condition_that_may_change_or_another_antecedent_is_refused() {
    for text in [
        // The life total may differ between the announcement and resolution.
        format!(
            "{DIVIDED} If you have 5 or less life, Division Probe deals twice X damage divided as you choose among them instead."
        ),
        // Nothing divided to replace.
        "Draw a card. If X is 6 or more, Division Probe deals twice X damage divided as you choose among them instead.".to_string(),
        "Division Probe deals X damage to target creature. If X is 6 or more, Division Probe deals twice X damage divided as you choose among them instead.".to_string(),
        // A literal amount is not the announced X.
        "Division Probe deals 4 damage divided as you choose among up to two target creatures. If X is 6 or more, Division Probe deals twice X damage divided as you choose among them instead.".to_string(),
    ] {
        assert_ne!(parse(&text).status, "canonical", "{text}");
    }
}
