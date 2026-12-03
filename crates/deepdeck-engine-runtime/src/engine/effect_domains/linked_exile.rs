//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::*;

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

fn supports_known_effect(effect: &Value) -> bool {
    match value_kind(effect) {
        Some("exileLinkedTokens") => true,
        _ => false,
    }
}

/// The linked-exile collection a count reads (CR 607.2a): `cards exiled with
/// SOURCE`, or a card filter over it (`creature cards exiled with it`).
/// `None` for any other count.
fn linked_exile_count_operand(expression: &Value) -> Option<Option<&Value>> {
    if value_kind(expression) != Some("countObjects") {
        return None;
    }
    let objects = &expression["objects"];
    match value_kind(objects) {
        Some("cardsExiledWithSource") => Some(None),
        Some("filterObjects")
            if value_kind(&objects["objects"]) == Some("cardsExiledWithSource") =>
        {
            Some(Some(&objects["where"]))
        }
        _ => None,
    }
}

impl GameEngine {
    /// The number of cards exiled with `source` (CR 607.2a) that satisfy the
    /// count's card filter, read where no resolving stack object names the
    /// source (a static ability's modifier or characteristic-defining
    /// value, CR 604.3, 611.3a): the source object itself is the link. The
    /// outer `None` leaves any other expression to its own evaluator; an
    /// absent source is an undefined count, never zero.
    pub(in crate::engine) fn linked_exile_count_with_source(
        &self,
        expression: &Value,
        source: Option<&CardInstance>,
    ) -> Option<Option<i32>> {
        let filter = linked_exile_count_operand(expression)?;
        let Some(source) = source else {
            return Some(None);
        };
        let count = self
            .cards_exiled_with(source)
            .into_iter()
            .filter(|card| {
                filter.is_none_or(|filter| matches_card_filter(&card.definition, filter))
            })
            .count();
        Some(i32::try_from(count).ok())
    }

    pub(super) fn execute_linked_exile_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.execute_linked_exile_domain_known(effect, stack_object, bindings, decisions, provider)
            .map(|()| true)
    }

    fn execute_linked_exile_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(effect) {
            Some("exileLinkedTokens") => {
                let token_ids = stack_object.decisions["linkedTokenIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                for token_id in token_ids {
                    if self.permanent_position(&token_id).is_some() {
                        self.exile_permanent(&token_id)?;
                    }
                }
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(())
    }
}
