//! Runtime proofs of `{3}, {T} or {R}, {T}: EFFECT` (CR 602.2b), from the
//! rules real Oracle text parses to.
use super::parsed_card_support::parsed_rules;
use super::*;

#[test]
fn each_printed_cost_pays_for_the_same_effect() {
    let rules = parsed_rules(
        "Granite Shard",
        "Artifact",
        "{3}",
        "{3}, {T} or {R}, {T}: This artifact deals 1 damage to any target.",
    );
    assert_eq!(rules.len(), 2, "one activation per cost: {rules:#?}");
    let mana = |rule: &Value| {
        rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|cost| cost["manaCost"].as_str().map(str::to_string))
    };
    assert_eq!(mana(&rules[0]).as_deref(), Some("{3}"));
    assert_eq!(mana(&rules[1]).as_deref(), Some("{R}"));
    assert_eq!(rules[0]["effects"], rules[1]["effects"]);
    for rule in &rules {
        assert!(
            rule["costs"]
                .as_array()
                .is_some_and(|costs| costs.len() == 2)
        );
        assert!(rule_supported(rule), "{rule:#}");
    }
}
