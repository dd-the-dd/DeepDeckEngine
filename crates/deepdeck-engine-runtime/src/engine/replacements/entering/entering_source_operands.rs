//! Comparison operands an entry choice reads from the entering object.
//!
//! `You may have this creature enter as a copy of any creature on the
//! battlefield with mana value less than or equal to the amount of mana spent
//! to cast this creature`: the candidates are compared with the entering
//! object's own cast record (CR 601.2h), which the stack resolution recorded
//! on it before its entry replacements apply (CR 614.12). Each such operand
//! becomes its integer before the candidates are enumerated; an operand
//! without a record is an error, never zero.
use super::super::super::*;

impl GameEngine {
    /// `filter` with every `manaSpentToCast` of the entering object (`self`)
    /// replaced by its integer.
    pub(super) fn entering_source_bound_filter(
        &self,
        card: &CardInstance,
        filter: &Value,
    ) -> Result<Value, EngineError> {
        let mut bound = filter.clone();
        self.bind_entering_cast_record(card, &mut bound)?;
        Ok(bound)
    }

    fn bind_entering_cast_record(
        &self,
        card: &CardInstance,
        value: &mut Value,
    ) -> Result<(), EngineError> {
        if value_kind(value) == Some("manaSpentToCast")
            && value_kind(&value["spell"]) == Some("self")
        {
            let amount = self
                .mana_spent_to_cast(value, Some(card), &BTreeMap::new())
                .ok_or_else(|| {
                    EngineError::new("entering copy choice: no cast record of the entering object")
                })?;
            *value = json!({ "kind": "integer", "value": amount });
            return Ok(());
        }
        match value {
            Value::Array(items) => {
                for item in items {
                    self.bind_entering_cast_record(card, item)?;
                }
            }
            Value::Object(fields) => {
                for field in fields.values_mut() {
                    self.bind_entering_cast_record(card, field)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "entering_source_operands_tests.rs"]
mod tests;
