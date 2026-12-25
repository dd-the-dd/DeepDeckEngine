//! The turn an extra-turn action creates (CR 500.7), as a bound result of
//! that action. `that turn` in `During that turn, ...` (a lifetime) and
//! `At the beginning of that turn's end step, ...` (a delayed step timing)
//! names the extra turn an earlier action of the same program created.
//!
//! Readers lower the symbolic reference `{"kind": "createdTurn", "binding":
//! CREATED_TURN_BINDING}`. Once the whole program is lowered, the one
//! earlier `grantExtraTurn` records the turn it creates under that binding
//! (`bindTurn`); the runtime then resolves the reference to that turn's
//! identity. Without exactly one earlier extra turn the reader has no
//! antecedent and the program fails explicitly.

use super::super::*;

/// The program-scoped binding of the turn an extra-turn action created.
pub(in crate::oracle::canonical) const CREATED_TURN_BINDING: &str = "createdTurn";

/// The symbolic reference a reader of `that turn` lowers.
pub(in crate::oracle::canonical) fn created_turn_reference() -> Value {
    json!({"kind": "createdTurn", "binding": CREATED_TURN_BINDING})
}

fn reads_created_turn(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(reads_created_turn),
        Value::Object(map) => {
            (map.get("kind").and_then(Value::as_str) == Some("createdTurn")
                && map.get("binding").and_then(Value::as_str) == Some(CREATED_TURN_BINDING))
                || map.values().any(reads_created_turn)
        }
        _ => false,
    }
}

fn extra_turn_grants(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.iter().map(extra_turn_grants).sum(),
        Value::Object(map) => {
            usize::from(map.get("kind").and_then(Value::as_str) == Some("grantExtraTurn"))
                + map.values().map(extra_turn_grants).sum::<usize>()
        }
        _ => 0,
    }
}

/// Binds every reader of `that turn` to the one extra turn an earlier
/// top-level action of the program created (CR 500.7, 608.2c). Two earlier
/// extra turns, one nested in a branch that may not happen, or none at all
/// leave the reference without a unique antecedent: an explicit failure.
pub(in crate::oracle::canonical) fn bind_created_turn_readers(
    effects: &mut [Value],
) -> Result<(), &'static str> {
    const NO_ANTECEDENT: &str =
        "exactly one earlier extra turn of the same program as the antecedent of `that turn`";
    for reader in 0..effects.len() {
        if !reads_created_turn(&effects[reader]) {
            continue;
        }
        let earlier = &effects[..reader];
        if extra_turn_grants(&Value::Array(earlier.to_vec())) != 1 {
            return Err(NO_ANTECEDENT);
        }
        let Some(producer) = earlier
            .iter()
            .position(|effect| effect["kind"].as_str() == Some("grantExtraTurn"))
        else {
            return Err(NO_ANTECEDENT);
        };
        match effects[producer].get("bindTurn").and_then(Value::as_str) {
            Some(CREATED_TURN_BINDING) => {}
            Some(_) => return Err(NO_ANTECEDENT),
            None => effects[producer]["bindTurn"] = json!(CREATED_TURN_BINDING),
        }
    }
    Ok(())
}
