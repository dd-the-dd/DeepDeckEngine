//! Lowering of the static rules of `automata/permanent_status_rule.rs`:
//!
//! ```text
//! { kind: ignoreHexproof, objects, anyPlayer? }
//! { kind: suppressWard, objects, anyPlayer? }
//! { kind: prohibitTurnFaceUp, objects, condition? }
//! ```
//!
//! Without `anyPlayer` the first two concern the spells and abilities of the
//! source's controller only.
use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// The object query without a `with hexproof` qualifier: ignoring hexproof
/// changes nothing for an object without it, and the qualifier would read a
/// granted keyword the static selector does not evaluate.
fn without_hexproof_qualifier(predicate: &ObjectPredicate) -> ObjectPredicate {
    let ObjectPredicate::Intersection(operands) = predicate else {
        return predicate.clone();
    };
    let mut retained = operands
        .iter()
        .filter(|operand| {
            !matches!(
                operand,
                ObjectPredicate::HasKeyword(GrantedKeyword::Hexproof)
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    match retained.len() {
        0 => predicate.clone(),
        1 => retained.remove(0),
        _ => ObjectPredicate::Intersection(retained),
    }
}

fn static_draft(
    cursor: &OracleTokenCursor<'_>,
    modifiers: Vec<Value>,
    summary: &str,
) -> CanonicalRuleDraft {
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": modifiers,
        }),
        &[
            "Read the affected permanents with the shared object query or attachment reference",
            summary,
            &trace,
        ],
    )
}

pub(in crate::oracle::canonical) fn parse_hexproof_target_permission(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("target-permission", input.tokens);
    let mut node = recognize_hexproof_target_permission(&mut cursor, input)?;
    cursor.enter("target-permission.lowering");
    node.objects.predicate = without_hexproof_qualifier(&node.objects.predicate);
    let objects = lower_static_permanent_query(&cursor, &node.objects)?;
    let modifier = |kind: &str| {
        let mut modifier = json!({ "kind": kind, "objects": objects.clone() });
        if !node.controller_only {
            modifier["anyPlayer"] = json!(true);
        }
        modifier
    };
    let mut modifiers = vec![modifier("ignoreHexproof")];
    if node.silences_ward {
        // `Ward abilities ... don't trigger`: whoever targets them.
        let mut ward = modifier("suppressWard");
        ward["anyPlayer"] = json!(true);
        modifiers.push(ward);
    }
    Ok(static_draft(
        &cursor,
        modifiers,
        "Lower the targeting permission and the silenced ward as separate modifiers",
    ))
}

pub(in crate::oracle::canonical) fn parse_face_up_prohibition(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("face-up-prohibition", input.tokens);
    let type_word = |expected: &str| {
        input
            .face_type_line
            .split(|ch: char| !ch.is_alphanumeric())
            .any(|word| word == expected)
    };
    let role = if type_word("Aura") {
        Some(AttachedObjectRole::Enchanted)
    } else if type_word("Equipment") {
        Some(AttachedObjectRole::Equipped)
    } else {
        None
    };
    let node = recognize_face_up_prohibition(&mut cursor, input, role)?;
    cursor.enter("face-up-prohibition.lowering");
    let objects = match &node.objects {
        FaceUpProhibitionObjects::Attached => {
            json!({ "kind": "attachedPermanent", "attachment": self_ref() })
        }
        FaceUpProhibitionObjects::Query(query) => lower_static_permanent_query(&cursor, query)?,
    };
    let mut modifier = json!({ "kind": "prohibitTurnFaceUp", "objects": objects });
    if node.controller_turn_only {
        modifier["condition"] = json!({ "kind": "duringControllerTurn", "player": controller() });
    }
    Ok(static_draft(
        &cursor,
        vec![modifier],
        "Lower the prohibition to the one modifier every way of turning face up consults",
    ))
}

#[cfg(test)]
#[path = "permanent_status_rule_tests.rs"]
mod tests;
