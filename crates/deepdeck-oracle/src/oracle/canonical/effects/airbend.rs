//! Airbend (CR 701.65): what the keyword action adds to the exile it is.
//!
//! The exile itself is the ordinary one of its operand (a declared target, a
//! bound reference, a collection, a spell on the stack) and records the cards
//! it moved. For each of them, while it remains exiled, its owner may cast it
//! for {2} rather than its mana cost (CR 701.65a, 118.9, 108.3); then the
//! player airbent, provided at least one object was exiled (CR 701.65b).
use super::super::*;

/// The catalog identity of the completed action.
const AIRBEND: &str = "airbend";

/// The effects that follow an airbending exile whose moved cards are named by
/// each reference of `exiled` (`boundObject` or `boundObjects`).
pub(in crate::oracle::canonical) fn airbended_card_effects(exiled: &[Value]) -> Vec<Value> {
    let mut effects = exiled
        .iter()
        .map(|cards| {
            json!({"kind":"grantPermission",
                "player":{"kind":"ownerOf", "object":{"kind":"permittedCard"}},
                "action":{"kind":"cast", "card":cards,
                    "normalTimingApplies":true, "normalCostsApply":true,
                    "alternativeManaCost":"{2}"},
                "duration":{"kind":"whileInExile"}})
        })
        .collect::<Vec<_>>();
    let sets = exiled
        .iter()
        .map(|cards| json!({"kind":"boundObjects", "binding":cards["binding"]}))
        .collect::<Vec<_>>();
    let performed_on = match sets.as_slice() {
        [cards] => cards.clone(),
        _ => json!({"kind":"union", "sets":sets}),
    };
    effects.push(json!({"kind":"emitAbilitySignal",
        "abilityId":AIRBEND, "player":controller(), "performedOn":performed_on}));
    effects
}
