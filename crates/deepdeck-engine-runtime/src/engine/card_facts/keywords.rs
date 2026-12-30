use super::super::*;

/// Printed keyword count of an object off the battlefield (a spell).
pub(in crate::engine) fn keyword_count(card: &CardDefinition, keyword: &str) -> usize {
    object_predicate::DefinitionView::new(card)
        .keyword_rules()
        .map(|rule| count_rule_keyword(rule, keyword))
        .sum()
}

/// Printed keyword of an object off the battlefield: band gates are read at
/// rest. A permanent's readers are `permanent_printed_has_keyword` and the
/// effective `permanent_has_effective_keyword`.
pub(in crate::engine) fn has_keyword(card: &CardDefinition, keyword: &str) -> bool {
    object_predicate::DefinitionView::new(card).has_keyword(keyword)
}

/// Printed keyword of a permanent, behind its band gates. Characteristic
/// readers that must not recurse into the effective layer use it.
pub(in crate::engine) fn permanent_printed_has_keyword(
    permanent: &CardInstance,
    keyword: &str,
) -> bool {
    object_predicate::DefinitionView::for_permanent(permanent).has_keyword(keyword)
}

pub(in crate::engine) fn stored_decision_value<'a>(
    card: &'a CardDefinition,
    decision_id: &str,
) -> Option<&'a str> {
    card.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("storedDecisionValue")
            && rule["decisionId"].as_str() == Some(decision_id))
        .then(|| rule["value"].as_str())
        .flatten()
    })
}

pub(in crate::engine) fn ward_costs<'a>(rules: impl IntoIterator<Item = &'a Value>) -> Vec<Value> {
    rules
        .into_iter()
        .filter_map(|rule| match value_kind(rule) {
            Some("keywordAbility") => {
                ward_ability_supported(&rule["ability"]).then(|| rule["ability"]["cost"].clone())
            }
            Some("keywordAbilityGroup") => rule["abilities"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|ability| ward_ability_supported(ability))
                .map(|ability| ability["cost"].clone()),
            _ => None,
        })
        .collect()
}

pub(in crate::engine) fn mana_options_from_value(value: &Value) -> Vec<Vec<String>> {
    if let Some(mana) = value.as_str() {
        let symbols = parse_mana_symbols(mana);
        return (!symbols.is_empty())
            .then_some(symbols)
            .into_iter()
            .collect();
    }
    match value_kind(value) {
        Some("chooseOne") => value["options"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(mana_options_from_value)
            .collect(),
        Some("chooseColor") => ["W", "U", "B", "R", "G"]
            .iter()
            .map(|symbol| {
                vec![
                    symbol.to_string();
                    value["amount"]
                        .as_u64()
                        .and_then(|amount| usize::try_from(amount).ok())
                        .unwrap_or(1)
                ]
            })
            .collect(),
        Some("chooseColors") => {
            let amount = integer_value(&value["amount"])
                .and_then(|amount| usize::try_from(amount).ok())
                .unwrap_or(1);
            if amount > 2 {
                return super::super::mana_distribution::color_combinations(amount);
            }
            let mut options = vec![Vec::new()];
            for _ in 0..amount {
                options = options
                    .into_iter()
                    .flat_map(|prefix| {
                        ["W", "U", "B", "R", "G"].into_iter().map(move |symbol| {
                            let mut option = prefix.clone();
                            option.push(symbol.to_string());
                            option
                        })
                    })
                    .collect();
            }
            options
        }
        _ => Vec::new(),
    }
}

pub(in crate::engine) fn basic_land_mana(card: &CardDefinition) -> Vec<Vec<String>> {
    [
        ("Plains", "W"),
        ("Island", "U"),
        ("Swamp", "B"),
        ("Mountain", "R"),
        ("Forest", "G"),
        ("Wastes", "C"),
    ]
    .iter()
    .filter(|(subtype, _)| has_card_subtype(card, subtype))
    .map(|(_, symbol)| vec![symbol.to_string()])
    .collect()
}
