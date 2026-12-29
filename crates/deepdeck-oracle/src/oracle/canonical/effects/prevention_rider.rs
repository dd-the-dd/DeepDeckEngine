//! Lowers the additional effect of a damage prevention (CR 615.5) into the
//! `rider` of the prevention's replacement program.
use super::super::*;

/// `rider: { effects, perSource?, requiresPrevention? }`. The rider is part
/// of a replacement effect: it declares nothing of its own (CR 115.1); only
/// its reflexive ability may declare targets, as it triggers (CR 603.12).
pub(in crate::oracle::canonical) fn lower_prevention_rider(
    cursor: &mut OracleTokenCursor<'_>,
    rider: &PreventionRiderNode,
) -> MachineResult<Value> {
    cursor.enter("replacement.damage-prevention.rider.lowering");
    let mut lowered = lower_effect_program(cursor, &rider.program)?;
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one instruction after the prevention",
    )?;
    // CR 609.3: the damage may exceed the counters left; as many as there are
    // is removed.
    for effect in lowered
        .effects
        .iter_mut()
        .filter(|effect| effect["kind"] == "removeCounters")
    {
        effect["shortfall"] = json!(REMOVE_AVAILABLE_COUNTERS);
    }
    let effects = if rider.gate == PreventionRiderGate::WhenPrevented {
        vec![reflexive_trigger(&controller(), lowered)]
    } else {
        cursor.enter("replacement.damage-prevention.rider.declarations");
        cursor.require(
            lowered.decisions.is_empty(),
            "a prevention's additional effect without targets or declarations",
        )?;
        lowered.effects
    };
    let mut value = json!({ "effects": effects });
    if rider.per_source {
        value["perSource"] = json!(true);
    }
    if rider.gate != PreventionRiderGate::Applied {
        value["requiresPrevention"] = json!(true);
    }
    Ok(value)
}
