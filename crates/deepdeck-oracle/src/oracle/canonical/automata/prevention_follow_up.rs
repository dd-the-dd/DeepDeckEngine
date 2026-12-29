//! The instructions a prevention effect adds to the damage it prevents (CR
//! 615.5): `prevent that damage and PROGRAM`, `prevent that damage,
//! PROGRAM` or `prevent that damage. PROGRAM`.
//!
//! ```text
//! FollowUp := ("and" | ",") Program | "." [Program]
//! ```
//!
//! The program is the shared instruction program. It reads the replaced
//! damage event: `that many` is the damage that would have been dealt, and
//! `damage prevented this way` the part this effect prevented. The two
//! differ when the damage can't be prevented: the additional instructions
//! still happen (CR 615.12). `it` is the ability's own object when that
//! object is the event's one recipient.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectProgramNode, EffectRecognitionContext, EventNumericBinding, LocalObjectReference,
    recognize_effect_program_with_context,
};

/// Reads the rest of the ability after its prevention. `Ok(None)` when the
/// period closes the ability.
pub(in crate::oracle::canonical) fn recognize_prevention_follow_up(
    cursor: &mut OracleTokenCursor<'_>,
    recipient_is_source: bool,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<Option<EffectProgramNode>> {
    let same_sentence = cursor
        .peek()
        .filter(|raw| *raw == "," || raw.eq_ignore_ascii_case("and"))
        .map(str::to_owned);
    if let Some(connector) = same_sentence {
        cursor.enter("replacement.damage-prevention.follow-up.connector");
        cursor.consume(&connector)?;
    } else {
        cursor.enter("replacement.damage-event.terminator");
        cursor.consume(".")?;
        if cursor.peek().is_none() {
            return Ok(None);
        }
    }
    cursor.enter("replacement.damage-prevention.follow-up.program");
    let mut context = EffectRecognitionContext::default()
        .with_sentence_conditionals()
        .with_unless_frames();
    if recipient_is_source {
        context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
    }
    let enclosing = cursor.event_numeric_binding();
    cursor.set_event_numeric_binding(Some(EventNumericBinding::ReplacedDamage));
    let program = recognize_effect_program_with_context(cursor, name_links, name_failure, &context);
    cursor.set_event_numeric_binding(enclosing);
    program.map(Some)
}

/// Whether `damage prevented this way` has a producer: the cursor reads the
/// follow-up of a prevention. Elsewhere its readers keep their own
/// diagnostics.
pub(in crate::oracle::canonical) fn prevented_damage_available(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor.event_numeric_binding() == Some(EventNumericBinding::ReplacedDamage)
}

#[cfg(test)]
#[path = "prevention_follow_up_tests.rs"]
mod tests;
