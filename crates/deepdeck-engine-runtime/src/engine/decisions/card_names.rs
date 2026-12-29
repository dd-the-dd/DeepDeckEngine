//! A card name a player states instead of picking an offered one (CR 201.4).

use super::super::*;

/// The most characters a stated card name may have.
const LONGEST_CARD_NAME: usize = 256;

/// How the id of a choice among offered names only (a spellbook) ends.
pub(in crate::engine) const OFFERED_ONLY: &str = ":offered";

/// The name `stated` answers a card-name decision with, or why it does not.
///
/// The options are only the names the player can see; any other real card may
/// be named (CR 201.4). `definition` reads a card by name: `Ok(None)` when no
/// card has it, `Err` when nothing here can tell, and the name is then taken
/// as stated. A card found must pass the filter of the choice ("choose a
/// nonland card name"). The answer never depends on whether the card is in
/// this game, which the player may not know.
pub fn stated_card_name(
    request: &EngineDecisionRequest,
    stated: &str,
    definition: impl FnOnce(&str) -> Result<Option<CardDefinition>, String>,
) -> Result<String, EngineError> {
    let Some(DecisionChoice::CardNameSelection {
        decision_id,
        suggestions,
        ..
    }) = request.choice.as_ref()
    else {
        return Err(EngineError::new(format!(
            "decision {} is not a card-name selection",
            request.id
        )));
    };
    let stated = stated.trim();
    if stated.is_empty()
        || stated.chars().count() > LONGEST_CARD_NAME
        || stated.chars().any(char::is_control)
    {
        return Err(EngineError::new(
            "cardName must contain 1 to 256 printable characters",
        ));
    }
    if let Some(offered) = suggestions
        .iter()
        .find(|name| name.eq_ignore_ascii_case(stated))
    {
        return Ok(offered.clone());
    }
    if decision_id.ends_with(OFFERED_ONLY) {
        return Err(EngineError::new(format!(
            "{stated} is not one of the offered names"
        )));
    }
    // An ability another card granted is not in the source's rules: any real
    // card then answers.
    let filter = request
        .source_card
        .as_ref()
        .and_then(|card| card_name_choice(&card.definition.rules, decision_id))
        .and_then(|choice| choice.get("where"))
        .filter(|filter| !filter.is_null());
    match definition(stated) {
        Ok(Some(card)) if filter.is_none_or(|filter| matches_card_filter(&card, filter)) => {
            Ok(stated.to_string())
        }
        Ok(Some(_)) => Err(EngineError::new(format!(
            "{stated} is not a card this choice may name"
        ))),
        Ok(None) => Err(EngineError::new(format!("no card is named {stated}"))),
        Err(_) => Ok(stated.to_string()),
    }
}

/// The `chooseCardName` of a card's rules that makes this decision.
fn card_name_choice<'a>(rules: &'a [Value], decision_id: &str) -> Option<&'a Value> {
    fn find<'a>(node: &'a Value, decision_id: &str) -> Option<&'a Value> {
        if value_kind(node) == Some("chooseCardName") && node["id"].as_str() == Some(decision_id) {
            return Some(node);
        }
        match node {
            Value::Array(values) => values.iter().find_map(|value| find(value, decision_id)),
            Value::Object(fields) => fields.values().find_map(|value| find(value, decision_id)),
            _ => None,
        }
    }
    rules.iter().find_map(|rule| find(rule, decision_id))
}

#[cfg(test)]
#[path = "card_names_tests.rs"]
mod tests;
