//! A card query of a library action compared with a number this resolution
//! bound earlier (`discover X, where X is its toughness`, CR 701.57a,
//! 608.2h): the number is determined once, as the action begins, so the
//! bound right operand of each comparison in the action's stop query
//! (`stopWhere`) and spell limit (`spellWhere`) becomes that integer before
//! the shared static card filters read the query. A bound number whose
//! producer did not run is an explicit error, never a comparison read as
//! false or zero.
use super::super::*;

/// The effect fields whose card query a static card filter evaluates.
const BOUND_QUERY_FIELDS: [&str; 2] = ["stopWhere", "spellWhere"];

fn reads_bound_number(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some("boundValue")
                || map.values().any(reads_bound_number)
        }
        Value::Array(items) => items.iter().any(reads_bound_number),
        _ => false,
    }
}

impl GameEngine {
    fn bind_filter_comparisons(
        &self,
        filter: &mut Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if value_kind(filter) == Some("compare")
            && value_kind(&filter["right"]) == Some("boundValue")
        {
            let number = self
                .runtime_numeric_expression(&filter["right"], stack_object, bindings, decisions)
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "card query compares with bound number {} before its producer ran",
                        filter["right"]["id"]
                    ))
                })?;
            filter["right"] = json!({ "kind": "integer", "value": number });
            return Ok(());
        }
        match filter {
            Value::Object(map) => {
                for nested in map.values_mut() {
                    self.bind_filter_comparisons(nested, stack_object, bindings, decisions)?;
                }
            }
            Value::Array(items) => {
                for nested in items {
                    self.bind_filter_comparisons(nested, stack_object, bindings, decisions)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The effect with each bound comparison operand of its card queries
    /// read; unchanged (borrowed) when no query reads a bound number.
    pub(in crate::engine) fn materialize_bound_filter_operands<'a>(
        &self,
        effect: std::borrow::Cow<'a, Value>,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<std::borrow::Cow<'a, Value>, EngineError> {
        if !BOUND_QUERY_FIELDS
            .iter()
            .any(|field| effect.get(*field).is_some_and(reads_bound_number))
        {
            return Ok(effect);
        }
        let mut effect = effect.into_owned();
        for field in BOUND_QUERY_FIELDS {
            if let Some(filter) = effect.get_mut(field) {
                self.bind_filter_comparisons(filter, stack_object, bindings, decisions)?;
            }
        }
        Ok(std::borrow::Cow::Owned(effect))
    }
}
