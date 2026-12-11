use super::super::*;
use crate::oracle::attraction_face;
use crate::oracle::syntax::AbilityInput;

/// A `Visit —` or `Prize —` paragraph of an Attraction face (CR 702.159).
/// The same words on any other face keep their ordinary reading.
pub(in crate::oracle::canonical) fn claims_attraction_label_family(
    input: &AbilityInput<'_>,
) -> bool {
    attraction_face(input.face_type_line) && attraction_label(input.tokens).is_some()
}

/// CR 702.159a: `Visit — EFFECT` is `Whenever you roll to visit your
/// Attractions, if the result is equal to a number that is lit up on this
/// Attraction, EFFECT`. The event and its intervening lit-number condition
/// are one typed event of the Attraction domain; the body is the shared
/// triggered body.
///
/// CR 702.159b: `Prize — EFFECT` is the action list a `claim the prize`
/// instruction of the same Attraction's visit ability performs. It is part
/// of that resolving ability: a target or mode choice would have to be made
/// when the visit ability is put on the stack, which this rule does not
/// carry, so such a prize fails explicitly.
pub(in crate::oracle::canonical) fn parse_attraction_label(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("attraction-ability", input.tokens);
    let node = recognize_attraction_labeled_ability(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    )?;
    let lowered = match &node.body {
        TriggerBodyNode::Program(program) => lower_effect_program(&mut cursor, program)?,
        TriggerBodyNode::Modal(modal) => lower_effect_sequence_modal(&mut cursor, modal)?,
    };
    cursor.require(
        !lowered.effects.is_empty(),
        "at least one executable action",
    )?;
    let decisions = lowered.decisions;
    let effects = lowered.effects;
    let rule = match node.label {
        AttractionLabel::Visit => {
            let mut rule = json!({
                "kind": "triggeredAbility",
                "source": self_ref(),
                "event": { "kind": "attractionVisited", "attraction": self_ref() },
                "effects": effects,
            });
            if !decisions.is_empty() {
                rule["declaration"] =
                    json!({ "kind": "castingDeclaration", "decisions": decisions });
            }
            rule
        }
        AttractionLabel::Prize => {
            cursor.enter("attraction.prize.declaration");
            cursor.require(
                decisions.is_empty(),
                "a prize without targets or modes: its choices would belong to the visit ability's declaration (CR 702.159b)",
            )?;
            json!({
                "kind": "attractionPrize",
                "source": self_ref(),
                "effects": effects,
            })
        }
    };
    Ok(draft(
        rule,
        &[
            "Read the Attraction paragraph label and its em dash on an Attraction face",
            "Delegate the paragraph body to the shared container body slot",
            "Lower the visit event or the prize action list to reusable primitive IR",
        ],
    ))
}
