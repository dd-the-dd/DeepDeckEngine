//! The permanent a cast spell becomes, named by the trigger of its cast
//! (CR 400.7, 608.3f, 614.1c).
//!
//! A cast record binds the spell on the stack (`that spell`, `it`). The
//! permanent that spell becomes when it resolves is a new object, so no
//! ordinary permanent action of the trigger can reach it; the trigger can
//! only change how that spell enters, through the entry replacement the
//! spell carries while it is still on the stack. This child owns that one
//! frame and reuses the shared counter-name, numeric and `for each` children;
//! the sentence parent owns a postposed `, where X is` definition.
//!
//! ```text
//! CastSpellEntry := Subject "enters" EntryCounters   (shared, one counter kind)
//! EntryCounters  := "with" Quantity ["additional"] CounterName
//!                   ("counter" | "counters") "on" "it" [ForEach]
//! Subject        := "it" | "that" Nominal     (the cast spell's predicate implies Nominal)
//! ```
//!
//! Without a cast record, with a nearer lexical antecedent, or with a
//! nominal the cast spell's predicate does not imply, the frame is not
//! claimed and the shared anaphor readers keep their diagnostics
//! (`CAST_SPELL_PERMANENT_UNCARRIED`).
use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::oracle::counter_name::CounterName;

/// `that creature enters with N additional COUNTER counters on it`: the
/// permanent the triggering spell becomes enters with `count` more `counter`
/// counters (CR 614.1c), recorded on the spell while it is on the stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastSpellEntryCountersNode {
    pub counter: CounterName,
    pub count: NumericExpression,
}

/// The token width of the subject naming the permanent the cast spell
/// becomes, when the installed environment proves it: a cast record binds
/// the spell, no lexical object antecedent is nearer, and a nominal follows
/// from the spell's predicate. `None` otherwise.
fn cast_spell_permanent_subject_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let environment = cursor.binding_environment()?;
    if !environment.frame.event_spell || environment.object.is_some() {
        return None;
    }
    let first = cursor.peek()?;
    if first.eq_ignore_ascii_case("it") {
        return Some(1);
    }
    if !first.eq_ignore_ascii_case("that") {
        return None;
    }
    let noun = cursor.peek_ahead(1)?;
    let (nominal, number) = nominal_number(noun)?;
    let predicate = environment.frame.event_spell_predicate.as_ref()?;
    (number == GrammaticalNumber::Singular
        && selector_names_nominals(&TargetSelector::Object(predicate.clone()), &[nominal]))
    .then_some(2)
}

/// Lexical lookahead for the frame: a proven subject followed by `enters
/// with`. It proves no quantity.
pub(in crate::oracle::canonical) fn cast_spell_entry_counters_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cast_spell_permanent_subject_width(cursor).is_some_and(|width| {
        cursor
            .peek_ahead(width)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("enters"))
            && cursor
                .peek_ahead(width + 1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
    })
}

/// Reads one complete frame. A quantity, counter or multiplier the shared
/// children cannot read fails explicitly; no part of the text is dropped.
pub(in crate::oracle::canonical) fn recognize_cast_spell_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CastSpellEntryCountersNode> {
    cursor.enter("effect.cast-spell-entry.subject");
    let width = cast_spell_permanent_subject_width(cursor)
        .ok_or_else(|| cursor.fail("the permanent the cast spell becomes"))?;
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("effect.cast-spell-entry.verb");
    cursor.consume("enters")?;
    // The shared entering-counter reader (`entry_frame.rs`): an optional
    // `additional`, the counter kind, `on it` and a trailing `for each`.
    let counters = recognize_scaled_entry_counters(cursor)?;
    cursor.enter("effect.cast-spell-entry.counter");
    let [EntryCounterNode { counter, count }] = <[EntryCounterNode; 1]>::try_from(counters)
        .map_err(|_| cursor.fail("one counter kind the cast spell's permanent enters with"))?;
    cursor.enter("effect.cast-spell-entry.complete");
    Ok(CastSpellEntryCountersNode { counter, count })
}
