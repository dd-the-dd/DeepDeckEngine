//! Control-changing actions over the shared permanent operand (CR 108.4,
//! 613.1b): `[you] gain control of OBJECT [DURATION]` and `exchange control of
//! OBJECT` (CR 701.12). The object slot is the same target/reference/collection
//! child used by `tap`, `regenerate` and `goad`; the duration is the shared
//! effect-duration child or the sentence's preposed duration (CR 611.2a).
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectDurationNode, EffectRecognitionContext, PermanentOperandNode, TargetCardinality,
    recognize_contextual_permanent_operand, recognize_play_window_duration,
    source_control_duration_starts,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ControlChange {
    /// The ability controller becomes the controller. `None` is the
    /// indefinite duration of a one-shot control change (CR 611.2a, 613.1b).
    Gain {
        duration: Option<EffectDurationNode>,
    },
    /// Two permanents swap controllers simultaneously (CR 701.12a). The
    /// pair is either the declared targets of `objects` (one slot of exactly
    /// two, or two slots of exactly one each) or `objects` and a `second`
    /// operand of the same verb (`this creature and target creature`). If
    /// either member is not there on resolution, nothing is exchanged
    /// (CR 701.12b).
    Exchange {
        second: Option<PermanentOperandNode>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ControlChangeEffectNode {
    pub change: ControlChange,
    pub objects: PermanentOperandNode,
}

/// True at `gain control of`, `you gain control of` or `exchange control of`.
/// The verb is owned by this child only together with its `control of` object
/// frame; `gain N life` stays with the life reader.
pub(in crate::oracle::canonical) fn control_change_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    let verb = usize::from(is(0, "you"));
    (is(verb, "gain") || (verb == 0 && is(0, "exchange")))
        && is(verb + 1, "control")
        && is(verb + 2, "of")
}

/// Whether the operand alone declares the exchanged pair: one target slot of
/// exactly two permanents, or two target slots of exactly one each.
fn exchange_pair_is_declared(objects: &PermanentOperandNode) -> bool {
    const ONE: TargetCardinality = TargetCardinality {
        minimum: 1,
        maximum: 1,
    };
    const TWO: TargetCardinality = TargetCardinality {
        minimum: 2,
        maximum: 2,
    };
    let PermanentOperandNode::Targets(targets) = objects else {
        return false;
    };
    match targets.slots.as_slice() {
        [slot] => slot.cardinality == TWO,
        [first, second] => {
            first.cardinality == ONE
                && second.cardinality == ONE
                && first.count.is_none()
                && second.count.is_none()
        }
        _ => false,
    }
}

/// Reads one control-changing action. Punctuation and following actions stay
/// with the enclosing sequence; an unsupported object or duration surfaces
/// this child's typed failure.
pub(in crate::oracle::canonical) fn recognize_control_change_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<ControlChangeEffectNode> {
    cursor.enter("effect.control-change.verb");
    let exchange = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("exchange"));
    if exchange {
        cursor.consume("exchange")?;
    } else {
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
        {
            cursor.consume("you")?;
        }
        crate::oracle::canonical::automata::consume_lemma(
            cursor,
            crate::oracle::canonical::automata::VerbLemma::Gain,
            crate::oracle::canonical::automata::VerbAgreement::Base,
        )?;
    }
    cursor.enter("effect.control-change.relation");
    cursor.consume_phrase(&["control", "of"])?;
    cursor.enter("effect.control-change.object");
    let objects =
        recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    if exchange {
        // CR 701.12a: exactly two permanents exchange controllers. The pair
        // is one declared target set, two single target slots, or a single
        // non-target object coordinated with a second operand of the verb.
        cursor.enter("effect.control-change.exchange-pair");
        let second = if exchange_pair_is_declared(&objects) {
            None
        } else {
            cursor.require(
                matches!(
                    objects,
                    PermanentOperandNode::Reference(_) | PermanentOperandNode::BoundReference(_)
                ),
                "a declared pair of targets, or one object coordinated with a second operand",
            )?;
            cursor.enter("effect.control-change.exchange-pair.connector");
            cursor.consume("and")?;
            cursor.enter("effect.control-change.exchange-pair.second");
            let second =
                recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
            // The second member is one object: a single target slot (`up to
            // one` leaves the pair incomplete, so nothing is exchanged) or
            // a reference; a collection or a resolution choice is refused.
            cursor.require(
                match &second {
                    PermanentOperandNode::Targets(targets) => matches!(
                        targets.slots.as_slice(),
                        [slot] if slot.cardinality.maximum == 1 && slot.count.is_none()
                    ),
                    PermanentOperandNode::Reference(_)
                    | PermanentOperandNode::BoundReference(_) => true,
                    PermanentOperandNode::Collection { .. }
                    | PermanentOperandNode::Chosen(_)
                    | PermanentOperandNode::RestatedResult { .. }
                    | PermanentOperandNode::CopiedCardTarget(_)
                    | PermanentOperandNode::CopiedCostPaidObject(_) => false,
                },
                "one object as the second member of the exchanged pair",
            )?;
            Some(second)
        };
        cursor.require(
            context.preposed_duration.is_none(),
            "no duration for an exchange of control",
        )?;
        return Ok(ControlChangeEffectNode {
            change: ControlChange::Exchange { second },
            objects,
        });
    }
    cursor.enter("effect.control-change.duration");
    let trailing = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("until"));
    let while_controlled = source_control_duration_starts(cursor);
    let duration = match (&context.preposed_duration, trailing || while_controlled) {
        (Some(_), true) => {
            return Err(cursor.fail("no second duration after a sentence-level preposed duration"));
        }
        (Some(duration), false) => Some(duration.clone()),
        // CR 611.2b: `for as long as you control SOURCE | SOURCE remains
        // tapped | SOURCE remains on the battlefield`, or the control state
        // and a remains state together (`... you control SOURCE and SOURCE
        // remains tapped`).
        (None, true) if while_controlled => Some(super::recognize_source_state_window(
            cursor,
            name_links,
            name_failure,
        )?),
        // `until the end of your next turn` (CR 611.2a, 514.2) is one of the
        // windows a control change has.
        (None, true) => Some(recognize_play_window_duration(cursor)?),
        (None, false) => None,
    };
    Ok(ControlChangeEffectNode {
        change: ControlChange::Gain { duration },
        objects,
    })
}
