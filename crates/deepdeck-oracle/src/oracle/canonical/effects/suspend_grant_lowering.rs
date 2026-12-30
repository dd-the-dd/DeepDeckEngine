//! Suspend given to the card an instruction just exiled with time counters
//! (CR 702.62b): `Exile target creature and put two time counters on it. If
//! it doesn't have suspend, it gains suspend.`, `exile it with three time
//! counters on it and it gains suspend`.
//!
//! The runtime marks the exiled card as it puts the counters on it, so the
//! grant belongs to the lowered exile itself: a card move into exile carries
//! `gainsSuspend`, and a permanent exiled then given counters is the one
//! `suspendPermanent` primitive. Any other preceding instruction is refused.
use super::*;

const TIME: &str = "time";

/// Gives suspend to the card the last lowered instruction exiled. Returns
/// false, leaving `effects` unchanged, when that instruction does not exile
/// one card face up with time counters.
pub(super) fn grant_suspend_to_exiled_card(effects: &mut Vec<Value>) -> bool {
    if let [.., exile, counters] = effects.as_slice()
        && exile["kind"] == "exilePermanent"
        && exile.get("bind").is_none()
        && counters["kind"] == "putCounters"
        && counters["counter"] == TIME
        && counters["permanent"] == exile["permanent"]
        && exile["permanent"]["kind"] == "chosenTarget"
        && counters["count"]["kind"] == "integer"
        && counters["count"]["value"]
            .as_i64()
            .is_some_and(|count| count > 0)
    {
        let suspended = json!({
            "kind": "suspendPermanent",
            "permanent": exile["permanent"].clone(),
            "timeCounters": counters["count"].clone(),
        });
        effects.truncate(effects.len() - 2);
        effects.push(suspended);
        return true;
    }
    let Some(exile) = effects.last_mut() else {
        return false;
    };
    let suspends = exile["kind"] == "moveCards"
        && exile["to"]["kind"] == "exile"
        && exile["to"]["faceDown"] == false
        && exile["to"]["enterWithCounters"]
            .as_array()
            .is_some_and(|counters| counters.iter().any(|counter| counter["counter"] == TIME))
        && exile["cards"]["kind"] == "triggeringCard";
    if suspends {
        exile["to"]["gainsSuspend"] = json!(true);
    }
    suspends
}
