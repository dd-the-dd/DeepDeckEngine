//! `If that spell is countered this way, exile it instead of putting it into
//! its owner's graveyard.` after a counter action of the same program,
//! guarded or not by an `unless` frame. The sentence adds no action: it
//! replaces the destination of the countered spell (CR 614.1a, 701.6a), so it
//! is a rider of the counter action the sentence just closed holds.
use super::super::{MachineResult, OracleTokenCursor};
use super::{CounterDestinationReplacement, LocalEffectNode, TargetSelector};

const RIDER_HEAD: [&str; 7] = ["if", "that", "spell", "is", "countered", "this", "way"];
const RIDER_BODY: [&str; 8] = [
    "exile", "it", "instead", "of", "putting", "it", "into", "its",
];

/// Whether the whole condition and its `exile it instead` consequence start
/// here. Another consequence (`put it on top of ...`) is not this rider.
pub(in crate::oracle::canonical) fn counter_destination_rider_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    RIDER_HEAD
        .iter()
        .chain([&","])
        .chain(RIDER_BODY.iter().take(3))
        .enumerate()
        .all(|(offset, expected)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
        })
}

/// Reads the rider up to its final period, which the enclosing sequence
/// consumes, and records the destination on the one counter action it amends.
pub(in crate::oracle::canonical) fn recognize_counter_destination_rider(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("sequence.counter-destination-rider.antecedent");
    let Some(LocalEffectNode::CounterSpell(counter)) = antecedent else {
        return Err(cursor.fail("a counter action in the preceding sentence"));
    };
    let spell_target = matches!(
        counter.target.slots.as_slice(),
        [slot] if slot.cardinality.maximum == 1
            && matches!(
                slot.selector,
                TargetSelector::Object(_) | TargetSelector::ControlledObject { .. }
            )
    );
    cursor.require(
        spell_target && counter.destination.is_none(),
        "one declared spell for the `that spell` antecedent",
    )?;
    cursor.consume_phrase(&RIDER_HEAD)?;
    cursor.enter("sequence.counter-destination-rider.separator");
    cursor.consume(",")?;
    cursor.enter("sequence.counter-destination-rider.replaced-destination");
    cursor.consume_phrase(&RIDER_BODY)?;
    cursor.enter("sequence.counter-destination-rider.owner");
    let possessor = cursor.consume_type("possessivePlayerRoleWord")?;
    cursor.require(
        possessor
            .raw
            .replace('\u{2019}', "'")
            .eq_ignore_ascii_case("owner's"),
        "the possessive owner reference",
    )?;
    cursor.enter("sequence.counter-destination-rider.zone");
    cursor.consume("graveyard")?;
    counter.destination = Some(CounterDestinationReplacement::Exile);
    Ok(())
}

#[cfg(test)]
#[path = "counter_destination_rider_tests.rs"]
mod tests;
