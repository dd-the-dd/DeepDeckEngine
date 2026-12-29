//! Lowers `As SOURCE transforms into FACE, PROGRAM`
//! (`automata/as_transforms.rs`) to one replacement of the source's own
//! transformation: `event: wouldTransform(self)`, whose `replacement` is the
//! program performed as the permanent turns to the face with this rule.
use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

/// `None` when the ability is not such a sentence.
pub(in crate::oracle::canonical) fn try_parse_as_transforms(
    input: &AbilityInput<'_>,
) -> Option<MachineResult<CanonicalRuleDraft>> {
    let mut cursor = OracleTokenCursor::new("as-transforms", input.tokens);
    match try_recognize_as_transforms(&mut cursor, input.name_links, input.name_resolution_failure)
    {
        Ok(None) => None,
        Ok(Some(node)) => Some(lower_as_transforms(&mut cursor, input, &node)),
        Err(failure) => Some(Err(failure)),
    }
}

fn lower_as_transforms(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    node: &AsTransformsNode,
) -> MachineResult<CanonicalRuleDraft> {
    // The rule functions on the face the permanent turned to, so FACE must
    // be the permanent face that prints it.
    cursor.enter("replacement.as-transforms.face");
    cursor.require(
        node.face.eq_ignore_ascii_case(input.face_name)
            && type_line_has_permanent_card_type(input.face_type_line),
        "`transforms into` naming the permanent face that prints this ability",
    )?;
    cursor.enter("replacement.as-transforms.program.lowering");
    let lowered = lower_effect_program(cursor, &node.program)?;
    // Nothing is put on the stack, so nothing is targeted (CR 115.1).
    cursor.require(
        lowered.decisions.is_empty() && !lowered.effects.is_empty(),
        "instructions without targets, performed as the permanent transforms",
    )?;
    Ok(draft(
        json!({
            "kind": "replacementEffect",
            "source": self_ref(),
            "event": { "kind": "wouldTransform", "object": self_ref() },
            "replacement": lowered.effects,
        }),
        &[
            "Recognize the source's own transformation into this face",
            "Read the shared instruction program after it",
            "Perform the program as the permanent transforms",
        ],
    ))
}

#[cfg(test)]
#[path = "as_transforms_tests.rs"]
mod tests;
