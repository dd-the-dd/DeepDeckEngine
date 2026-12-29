//! `As SOURCE transforms into FACE, PROGRAM` (CR 614.1c read for a
//! transformation, 701.27): what happens as the permanent turns to the face
//! that prints the ability.
//!
//! ```text
//! AsTransforms := "as" SOURCE "transforms" "into" FACE "," Program
//! ```
//!
//! The source and the named face are the children of the `transforms into`
//! trigger event, the program is the shared instruction program. Unlike that
//! trigger, nothing is put on the stack: no player can respond between the
//! transformation and the program.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectProgramNode, EffectRecognitionContext, LocalObjectReference,
    recognize_effect_program_with_context, recognize_source_reference, recognize_transformed_into,
    transformed_into_starts,
};

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct AsTransformsNode {
    /// The canonical name of the face the source turns to.
    pub face: String,
    pub program: EffectProgramNode,
}

/// `Ok(None)` when the ability does not open with `As SOURCE transforms
/// into`; the frame commits on that prefix.
pub(in crate::oracle::canonical) fn try_recognize_as_transforms(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<Option<AsTransformsNode>> {
    let checkpoint = cursor.checkpoint();
    cursor.enter("replacement.as-transforms.claim");
    let claimed = cursor.consume("as").is_ok()
        && matches!(
            recognize_source_reference(cursor, name_links, name_failure),
            Ok(LocalObjectReference::SourceSelf)
        )
        && transformed_into_starts(cursor);
    if !claimed {
        cursor.rollback(checkpoint);
        return Ok(None);
    }
    let face = recognize_transformed_into(cursor, name_links)?;
    cursor.enter("replacement.as-transforms.separator");
    cursor.consume(",")?;
    cursor.enter("replacement.as-transforms.program");
    let context = EffectRecognitionContext::default()
        .with_sentence_conditionals()
        .with_source_event_subject(LocalObjectReference::SourceSelf);
    let program =
        recognize_effect_program_with_context(cursor, name_links, name_failure, &context)?;
    cursor.enter("replacement.as-transforms.complete");
    cursor.finish()?;
    Ok(Some(AsTransformsNode { face, program }))
}
