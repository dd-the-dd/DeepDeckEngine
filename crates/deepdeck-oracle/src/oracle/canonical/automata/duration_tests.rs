use crate::oracle::syntax::recognize_entities;

use super::super::{EffectDurationNode, LocalPlayerReference};
use super::{OracleTokenCursor, recognize_effect_duration};

#[test]
fn current_and_next_turn_durations_are_distinct_typed_values() {
    for (text, expected) in [
        ("this turn", EffectDurationNode::UntilEndOfCurrentTurn),
        (
            "until end of turn",
            EffectDurationNode::UntilEndOfCurrentTurn,
        ),
        (
            "until your next turn",
            EffectDurationNode::UntilNextTurn {
                player: LocalPlayerReference::Controller,
            },
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
        assert_eq!(
            recognize_effect_duration(&mut cursor).expect("duration parses"),
            expected
        );
        assert_eq!(cursor.position(), tokens.len());
    }
}

/// The indefinite duration is read where a clause ends without one, at any
/// position: a cursor at position 0 on the sentence's period is the clause
/// end of an empty prefix, and a supplied preposed duration wins.
#[test]
fn a_clause_end_at_position_zero_is_the_indefinite_duration() {
    let tokens = recognize_entities(".");
    let mut cursor = OracleTokenCursor::new("duration-position-zero", &tokens);
    assert_eq!(
        super::recognize_trailing_or_supplied_duration(&mut cursor, None),
        Ok(EffectDurationNode::Indefinite)
    );
    let mut cursor = OracleTokenCursor::new("duration-position-zero", &tokens);
    assert_eq!(
        super::recognize_trailing_or_supplied_duration(
            &mut cursor,
            Some(&EffectDurationNode::UntilEndOfCurrentTurn)
        ),
        Ok(EffectDurationNode::UntilEndOfCurrentTurn)
    );
}

/// `for as long as STATE` is an effect duration over the source's watched
/// state (CR 611.2b); `this artifact` is the current-object reference.
#[test]
fn source_state_windows_are_effect_durations() {
    for (text, expected) in [
        (
            "for as long as this artifact remains tapped",
            EffectDurationNode::WhileSourceTapped,
        ),
        (
            "for as long as you control this creature",
            EffectDurationNode::WhileSourceControlled,
        ),
        (
            "for as long as this creature remains on the battlefield",
            EffectDurationNode::WhileSourceOnBattlefield,
        ),
        // The departure of the source bounds a continuous effect the same
        // way (CR 611.2b).
        (
            "until this creature leaves the battlefield",
            EffectDurationNode::WhileSourceOnBattlefield,
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
        assert_eq!(
            recognize_effect_duration(&mut cursor),
            Ok(expected),
            "{text}"
        );
        assert_eq!(cursor.position(), tokens.len(), "{text}");
    }
}

/// A counter on the affected object is a watched window (CR 611.2b, 122.1):
/// the written object is an anaphor (`it`, `that NOUN`) and the counter name
/// is the shared opaque counter reader's.
#[test]
fn affected_object_counter_windows_are_effect_durations() {
    for (text, counter) in [
        ("for as long as it has a flood counter on it", "flood"),
        (
            "for as long as that creature has a bounty counter on it",
            "bounty",
        ),
        (
            "for as long as that land has a blaze counter on it",
            "blaze",
        ),
    ] {
        let mut tokens = recognize_entities(text);
        crate::oracle::syntax::resolve_counter_name_spans(&mut tokens);
        let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
        assert_eq!(
            recognize_effect_duration(&mut cursor),
            Ok(EffectDurationNode::WhileAffectedObjectHasCounter(
                crate::oracle::counter_name::CounterName::from_parts([counter])
                    .expect("a counter name")
            )),
            "{text}"
        );
        assert_eq!(cursor.position(), tokens.len(), "{text}");
    }
}

/// Near misses: another state of another object is not a watched window, a
/// counter elsewhere than on the watched object is not this window, and
/// `until your next combat` is neither `until end of turn`, `until your next
/// turn` nor `until your next upkeep`.
#[test]
fn other_watched_objects_and_upkeep_windows_fail_with_their_own_state() {
    let tokens = recognize_entities("for as long as that creature remains tapped");
    let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
    let failure = recognize_effect_duration(&mut cursor).expect_err("another object's state");
    assert_eq!(failure.state, "duration.while-condition.subject");

    let mut tokens = recognize_entities("for as long as it has a flood counter on this land");
    crate::oracle::syntax::resolve_counter_name_spans(&mut tokens);
    let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
    let failure = recognize_effect_duration(&mut cursor).expect_err("a counter on another object");
    assert_eq!(failure.state, "duration.while-affected-object.location");

    let tokens = recognize_entities("until your next combat");
    let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
    let failure = recognize_effect_duration(&mut cursor).expect_err("a next-combat window");
    assert_eq!(failure.state, "duration.until-end-of-turn.unit");
}

/// A preposed duration excludes a second trailing `for as long as`.
#[test]
fn a_supplied_duration_rejects_a_trailing_watched_window() {
    let tokens = recognize_entities("for as long as this artifact remains tapped");
    let mut cursor = OracleTokenCursor::new("duration-test", &tokens);
    assert!(
        super::recognize_trailing_or_supplied_duration(
            &mut cursor,
            Some(&EffectDurationNode::UntilEndOfCurrentTurn)
        )
        .is_err()
    );
}
