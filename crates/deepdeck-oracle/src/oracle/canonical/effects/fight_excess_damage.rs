//! `the creature an opponent controls` of a fight (CR 701.14, 608.2c): which
//! fighter the definite description names, read from the declared targets.
//!
//! The runtime records the excess damage dealt to the second fighter
//! (`bindExcessToSecondAs`), so the description is accepted only when the
//! second fighter is the one target an opponent controls and the first is a
//! creature the ability's controller controls. Any other fight leaves the
//! description without a proven referent.
use super::super::*;

pub(in crate::oracle::canonical) fn second_fighter_is_the_opponents(
    fight: &Value,
    decisions: &[Value],
) -> bool {
    let first_is_yours = fight["first"] == self_ref()
        || declared_controller(&fight["first"], decisions) == Some(controller());
    first_is_yours
        && declared_controller(&fight["second"], decisions)
            == Some(json!({ "kind": "opponentsOf", "player": controller() }))
}

/// The controller the target declaration of `fighter` requires.
fn declared_controller(fighter: &Value, decisions: &[Value]) -> Option<Value> {
    if fighter["kind"] != "chosenTarget" {
        return None;
    }
    let id = fighter["id"].as_str()?;
    decisions
        .iter()
        .find(|decision| decision["id"].as_str() == Some(id))
        .and_then(|decision| decision["candidates"].get("controller"))
        .cloned()
}

#[cfg(test)]
#[path = "fight_excess_damage_tests.rs"]
mod tests;
