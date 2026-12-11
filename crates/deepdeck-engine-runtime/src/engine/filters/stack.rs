use super::super::*;

pub(in crate::engine) fn matches_stack_filter(card: &CardDefinition, filter: &Value) -> bool {
    match value_kind(filter) {
        Some("subtypeContains") => matches_card_filter(card, filter),
        Some("cardTypeContains") => filter["value"]
            .as_str()
            .is_some_and(|value| has_card_type(card, value)),
        Some("colorContains") => filter["value"].as_str().is_some_and(|color| {
            color_name_to_symbol(color)
                .is_some_and(|symbol| card_color_symbols(card).contains(symbol))
        }),
        Some("isLegendary") => card
            .type_line
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("Legendary")),
        // CR 903.3: a commander card is a commander on the stack too.
        Some("isCommander") => card.is_commander,
        Some("isBasic") => card
            .type_line
            .split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("Basic")),
        Some("compare") => {
            let left = match value_kind(&filter["left"]) {
                Some("manaValueOf") => mana_value(card),
                Some("powerOf") => parse_stat(&card.power),
                Some("toughnessOf") => parse_stat(&card.toughness),
                Some("colorCountOf") => card_color_symbols(card).len() as i32,
                _ => return false,
            };
            let right = integer_value(&filter["right"]).unwrap_or(0);
            match filter["operator"].as_str() {
                Some(">=") => left >= right,
                Some(">") => left > right,
                Some("<=") => left <= right,
                Some("<") => left < right,
                Some("==") => left == right,
                _ => false,
            }
        }
        Some("or") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .any(|value| matches_stack_filter(card, value))
        }),
        Some("and") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .all(|value| matches_stack_filter(card, value))
        }),
        Some("not") => !matches_stack_filter(card, &filter["operand"]),
        None => filter.is_null(),
        _ => false,
    }
}

pub(in crate::engine) fn matches_stack_item_filter(object: &StackObject, filter: &Value) -> bool {
    match value_kind(filter) {
        Some("isSpell") => stack_object_is_spell(object),
        Some("isActivatedAbility") => object.ability_kind.as_deref() == Some("activatedAbility"),
        Some("isTriggeredAbility") => object.ability_kind.as_deref() == Some("triggeredAbility"),
        Some("isColorless") => card_color_symbols(&object.card.definition).is_empty(),
        // The spell's characteristics (`an Aura spell`, CR 109.3): the card
        // the stack object represents.
        Some("cardTypeContains" | "subtypeContains" | "colorContains") => {
            matches_stack_filter(&object.card.definition, filter)
        }
        Some("not") => !matches_stack_item_filter(object, &filter["operand"]),
        Some("or") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .any(|operand| matches_stack_item_filter(object, operand))
        }),
        Some("and") => filter["operands"].as_array().is_some_and(|operands| {
            operands
                .iter()
                .all(|operand| matches_stack_item_filter(object, operand))
        }),
        Some("compare") => {
            let right = integer_value(&filter["right"]).unwrap_or(0).max(0) as usize;
            match filter["operator"].as_str() {
                Some(">=") => object.targets.len() >= right,
                Some(">") => object.targets.len() > right,
                Some("<=") => object.targets.len() <= right,
                Some("<") => object.targets.len() < right,
                Some("==") => object.targets.len() == right,
                _ => false,
            }
        }
        None => filter.is_null(),
        _ => false,
    }
}
