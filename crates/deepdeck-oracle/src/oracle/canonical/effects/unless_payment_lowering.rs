//! Payers and alternative payments of `unless` frames (CR 118.12). The
//! frame parent (`apply_unless_frames`) owns the guarded range; this module
//! names the payer the guarded actions or the binding environment proved and
//! builds the payment steps, one optional payment per written alternative.
use super::*;

/// The decision-id namespace of the payments this module builds. The id is the
/// typed marker that tells a later outcome (`If they do`) which `tryPayCost`
/// is an `unless` payment, so no consumer infers it from the lowered JSON.
const UNLESS_PAYMENT_DECISION_PREFIX: &str = "unlessPayment";

/// True for the decision id of a payment built by [`unless_payment_steps`].
pub(in crate::oracle::canonical) fn is_unless_payment_decision(id: &str) -> bool {
    id.strip_prefix(UNLESS_PAYMENT_DECISION_PREFIX)
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The player every guarded step acts on: the player slot of the lowered
/// primitives (`player`, or the `recipient` of damage). `they` / `that
/// player` name it only when every guarded step names the same one player
/// other than the controller.
pub(super) fn acting_unless_payer(
    cursor: &mut OracleTokenCursor<'_>,
    guarded: &[Value],
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.unless.payer.acting-player");
    let slot = |effect: &Value| {
        let field = if effect["kind"] == "dealDamage" {
            "recipient"
        } else {
            "player"
        };
        effect[field].clone()
    };
    let player = guarded
        .first()
        .map(slot)
        .filter(Value::is_object)
        .filter(|player| *player != controller())
        .filter(|player| guarded.iter().all(|effect| slot(effect) == *player));
    player.ok_or_else(|| {
        EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.fail("guarded steps whose player slot names the one player `they` names"),
        )
    })
}

/// A payer the binding environment names (the event's player, the
/// controller of the event's object or of the attached permanent), read on
/// resolution by the shared bound-player lowering.
pub(super) fn bound_unless_payer(
    cursor: &mut OracleTokenCursor<'_>,
    reference: BoundPlayerReference,
    targets: &[(TargetBinding, String)],
    players: &[(PlayerTargetBinding, String)],
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.unless.payer.bound");
    bound_player_reference_value(reference, targets, players).ok_or_else(|| {
        EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.fail("a bound payer the program can name on resolution"),
        )
    })
}

/// `unless PAYER COST or COST ...`: the payer may pay each written payment
/// in turn (CR 118.12); paying one skips the rest and the guarded actions.
/// Paying none performs `unpaid`. The first payment keeps the frame's
/// established decision id; each alternative extends it.
pub(super) fn unless_payment_steps(
    first_effect: usize,
    player: &Value,
    costs: Vec<Value>,
    unpaid: Vec<Value>,
) -> Vec<Value> {
    costs
        .into_iter()
        .enumerate()
        .rev()
        .fold(unpaid, |unpaid, (index, cost)| {
            let id = if index == 0 {
                format!("{UNLESS_PAYMENT_DECISION_PREFIX}{first_effect}")
            } else {
                format!("{UNLESS_PAYMENT_DECISION_PREFIX}{first_effect}:alternative{index}")
            };
            vec![
                json!({ "kind": "tryPayCost", "id": id, "player": player, "cost": cost }),
                json!({
                    "kind": "conditional",
                    "condition": {
                        "kind": "costWasPaid",
                        "decisionId": id,
                        "value": false,
                        "required": true,
                    },
                    "then": unpaid,
                    "else": [],
                }),
            ]
        })
}

/// `unless any player pays COST` (CR 118.12, 101.4): the payment is offered
/// to each member of the population in APNAP order. The first who pays ends
/// the offer; the guarded actions happen when nobody pays. `controller` of
/// the offered payment is the player it is offered to.
pub(super) fn offered_unless_payment(
    population: PlayerPopulation,
    cost: Value,
    unpaid: Vec<Value>,
) -> Value {
    json!({
        "kind": "offerAction",
        "players": lower_player_set_reference(match population {
            PlayerPopulation::Players => PlayerSetReferenceNode::EachPlayer,
            PlayerPopulation::Opponents => PlayerSetReferenceNode::OpponentsOfAbilityController,
        }),
        "action": { "kind": "payCost", "player": controller(), "cost": cost },
        "onDeclined": unpaid,
    })
}

/// The lowered costs of one payment and its written alternatives.
pub(super) fn lower_unless_costs(
    cursor: &mut OracleTokenCursor<'_>,
    cost: &ResolutionCostNode,
    alternatives: &[ResolutionCostNode],
) -> Result<Vec<Value>, EffectSequenceLoweringFailure> {
    std::iter::once(cost)
        .chain(alternatives)
        .map(|cost| lower_unless_cost(cursor, cost))
        .collect()
}

#[cfg(test)]
#[path = "unless_payment_lowering_tests.rs"]
mod tests;
