use super::super::*;

/// A definition predicate. A battlefield permanent passes
/// `DefinitionView::for_permanent` so its band-gated printed abilities are read.
pub(in crate::engine) fn matches_card_filter<'a>(
    card: impl Into<object_predicate::DefinitionView<'a>>,
    filter: &Value,
) -> bool {
    object_predicate::matches_object_predicate(card.into(), filter)
}

pub(in crate::engine) fn matches_card_filter_with_decisions<'a>(
    view: impl Into<object_predicate::DefinitionView<'a>>,
    filter: &Value,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    let view = view.into();
    let card = view.definition();
    match value_kind(filter) {
        Some("manaValueParity") => filter["parity"]
            .as_str()
            .or_else(|| {
                filter["parity"]["decisionId"]
                    .as_str()
                    .and_then(|decision_id| decisions.get(decision_id))
                    .and_then(Value::as_str)
            })
            .is_some_and(|parity| match parity {
                "odd" => mana_value(card) % 2 != 0,
                "even" => mana_value(card) % 2 == 0,
                _ => false,
            }),
        Some("chosenCreatureType") => filter["decisionId"]
            .as_str()
            .and_then(|decision_id| decisions.get(decision_id))
            .and_then(|value| {
                value.as_str().or_else(|| {
                    value
                        .as_array()
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                })
            })
            .is_some_and(|chosen_type| {
                view.has_keyword("changeling") || has_card_subtype(card, chosen_type)
            }),
        Some("compare")
            if matches!(
                value_kind(&filter["right"]),
                Some("sourceCastXValue" | "decisionResult")
            ) =>
        {
            let left = match value_kind(&filter["left"]) {
                Some("manaValueOf") => mana_value(card),
                Some("powerOf") => card
                    .power
                    .as_deref()
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(0),
                Some("toughnessOf") => card
                    .toughness
                    .as_deref()
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(0),
                Some("colorCountOf") => card_color_symbols(card).len() as i32,
                _ => return false,
            };
            let decision_id = if value_kind(&filter["right"]) == Some("sourceCastXValue") {
                Some("xValue")
            } else {
                filter["right"]["decisionId"].as_str()
            };
            let Some(right) = decisions
                .get(decision_id.unwrap_or_default())
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
            else {
                return false;
            };
            match filter["operator"].as_str() {
                Some(">=") => left >= right,
                Some(">") => left > right,
                Some("<=") => left <= right,
                Some("<") => left < right,
                Some("==") => left == right,
                _ => false,
            }
        }
        Some("or") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .any(|value| matches_card_filter_with_decisions(view, value, decisions))
        }),
        Some("and") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .all(|value| matches_card_filter_with_decisions(view, value, decisions))
        }),
        Some("not") => !matches_card_filter_with_decisions(view, &filter["operand"], decisions),
        _ => matches_card_filter(view, filter),
    }
}

pub(in crate::engine) fn spell_cast_event_matches_filter(
    event: &GameEvent,
    filter: &Value,
) -> bool {
    if filter.is_null() {
        return true;
    }
    match value_kind(filter) {
        Some("and") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .all(|value| spell_cast_event_matches_filter(event, value))
        }),
        Some("or") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .any(|value| spell_cast_event_matches_filter(event, value))
        }),
        Some("not") => !spell_cast_event_matches_filter(event, &filter["operand"]),
        Some("cardTypeContains" | "subtypeContains" | "typeLineContains") => filter["value"]
            .as_str()
            .zip(event.detail["typeLine"].as_str())
            .is_some_and(|(value, type_line)| type_line_contains(type_line, value)),
        Some("nameEquals") => filter["value"]
            .as_str()
            .zip(event.detail["cardName"].as_str())
            .is_some_and(|(value, name)| name.eq_ignore_ascii_case(value)),
        Some("isLegendary") => event.detail["typeLine"]
            .as_str()
            .is_some_and(|type_line| type_line.starts_with("Legendary ")),
        // CR 107.3: `{X}` in the recorded printed mana cost.
        Some("manaCostContainsX") => event.detail["manaCost"]
            .as_str()
            .is_some_and(|cost| parse_mana_symbols(cost).iter().any(|symbol| symbol == "X")),
        // CR 105.2: the recorded colors compared with a literal count.
        Some("compare") if value_kind(&filter["left"]) == Some("colorCountOf") => {
            let Some(left) = event.detail["colors"].as_array().map(Vec::len) else {
                return false;
            };
            let Some(right) =
                integer_value(&filter["right"]).and_then(|value| usize::try_from(value).ok())
            else {
                return false;
            };
            match filter["operator"].as_str() {
                Some(">=") => left >= right,
                Some(">") => left > right,
                Some("<=") => left <= right,
                Some("<") => left < right,
                Some("==") => left == right,
                _ => false,
            }
        }
        _ => false,
    }
}

/// CR 122.1: the number of counters on an object (of the named kind, or of
/// every kind) lies within the atom's bounds; at least one by default.
pub(in crate::engine) fn counter_presence_matches(
    counters: &BTreeMap<String, i32>,
    filter: &Value,
) -> bool {
    let count = filter["counter"].as_str().map_or_else(
        || {
            counters
                .values()
                .filter(|count| **count > 0)
                .map(|count| i64::from(*count))
                .sum()
        },
        |counter| i64::from(counters.get(counter).copied().unwrap_or(0).max(0)),
    );
    let minimum = integer_value(&filter["minimum"]).map_or(1, i64::from);
    count >= minimum
        && integer_value(&filter["maximum"]).is_none_or(|maximum| count <= i64::from(maximum))
}
