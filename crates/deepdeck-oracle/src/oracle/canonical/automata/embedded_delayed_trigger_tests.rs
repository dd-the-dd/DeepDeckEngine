use crate::oracle::syntax::recognize_entities;

use super::super::{EffectSequenceNode, recognize_effect_sequence};
use super::{
    CreatedRuleLifetime, DelayedTriggerEventNode, EffectCreatedRuleNode, GenericTriggerEventNode,
    ObjectDeparture, OracleTokenCursor, effect_created_rule_starts,
};

fn parse(text: &str) -> Result<EffectSequenceNode, String> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("test.created-rule", &tokens);
    recognize_effect_sequence(&mut cursor, &[], None).map_err(|failure| failure.state.to_string())
}

fn only_rule(text: &str) -> (usize, usize, EffectCreatedRuleNode) {
    let sequence = parse(text).unwrap_or_else(|state| panic!("{text}: {state}"));
    let [frame] = sequence.delayed.as_slice() else {
        panic!("{text}: one created rule, got {:?}", sequence.delayed);
    };
    (frame.first_effect, frame.end_effect, frame.rule.clone())
}

#[test]
fn a_bound_object_departure_governs_the_rest_of_its_sentence() {
    for (text, departure) in [
        (
            "Choose target creature an opponent controls. When that creature dies this turn, you gain 3 life. Target creature you control fights that creature.",
            ObjectDeparture::Dies,
        ),
        // Unseen combination: another departure verb and another action.
        (
            "Target creature gets +2/+2 until end of turn. When that creature leaves the battlefield this turn, draw a card.",
            ObjectDeparture::LeavesBattlefield,
        ),
    ] {
        let (first, end, rule) = only_rule(text);
        assert_eq!((first, end), (1, 2), "{text}");
        let EffectCreatedRuleNode::Trigger(trigger) = rule else {
            panic!("{text}: a delayed trigger");
        };
        assert_eq!(trigger.lifetime, CreatedRuleLifetime::ThisTurn);
        assert!(
            matches!(
                trigger.event,
                DelayedTriggerEventNode::BoundObjectDeparture { departure: read, .. } if read == departure
            ),
            "{text}"
        );
    }
}

#[test]
fn a_departure_without_a_stated_duration_waits_for_that_departure() {
    // CR 603.7c: no stated duration; the trigger lasts until its object's
    // one departure.
    let (first, end, rule) = only_rule(
        "Target creature gets +1/+1 until end of turn. When that creature dies, you gain 3 life.",
    );
    assert_eq!((first, end), (1, 2));
    let EffectCreatedRuleNode::Trigger(trigger) = rule else {
        panic!("a delayed trigger");
    };
    assert_eq!(trigger.lifetime, CreatedRuleLifetime::Unstated);
    assert!(matches!(
        trigger.event,
        DelayedTriggerEventNode::BoundObjectDeparture {
            departure: ObjectDeparture::Dies,
            ..
        }
    ));
}

#[test]
fn a_followed_object_event_reads_the_source_subject_frames() {
    for (text, lifetime, repeats) in [
        (
            "Choose target creature you control. Whenever that creature deals combat damage to a player or planeswalker this turn, draw that many cards.",
            CreatedRuleLifetime::ThisTurn,
            true,
        ),
        (
            "Choose target creature. Whenever that creature is dealt damage this turn, it deals that much damage to each other creature and each player.",
            CreatedRuleLifetime::ThisTurn,
            true,
        ),
        (
            "Target creature gains trample until end of turn. When that creature becomes blocked this turn, draw a card.",
            CreatedRuleLifetime::ThisTurn,
            false,
        ),
        // No stated duration: while the object is the same object.
        (
            "Put a +1/+1 counter on target land. Whenever that land becomes tapped, you gain 1 life.",
            CreatedRuleLifetime::Unstated,
            true,
        ),
        // Unseen combination: a preposed lifetime over a followed attacker.
        (
            "Tap target creature. Until your next turn, whenever that creature attacks, draw a card.",
            CreatedRuleLifetime::UntilYourNextTurn,
            true,
        ),
    ] {
        let (_, _, rule) = only_rule(text);
        let EffectCreatedRuleNode::Trigger(trigger) = rule else {
            panic!("{text}: a created trigger");
        };
        assert_eq!(trigger.lifetime, lifetime, "{text}");
        assert_eq!(trigger.repeats, repeats, "{text}");
        assert!(
            matches!(
                trigger.event,
                DelayedTriggerEventNode::FollowedObjectEvent { .. }
            ),
            "{text}: {:?}",
            trigger.event
        );
    }
}

#[test]
fn the_next_spell_trigger_reads_its_own_cast_record() {
    for text in [
        "When you next cast an instant or sorcery spell this turn, copy that spell. You may choose new targets for the copy.",
        "When you cast your next instant or sorcery spell this turn, copy that spell.",
    ] {
        let (first, end, rule) = only_rule(text);
        assert_eq!((first, end), (0, 1), "{text}");
        assert!(
            matches!(
                rule,
                EffectCreatedRuleNode::Trigger(ref trigger)
                    if matches!(trigger.event, DelayedTriggerEventNode::NextSpellCast { .. })
            ),
            "{text}"
        );
    }
}

#[test]
fn a_created_replacement_requires_its_closing_instead() {
    let (first, end, rule) = only_rule(
        "Target creature gets -2/-2 until end of turn. If that creature would die this turn, exile it instead.",
    );
    assert_eq!((first, end), (1, 2));
    assert!(matches!(
        rule,
        EffectCreatedRuleNode::Replacement(ref replacement) if replacement.instead
    ));
}

#[test]
fn unbound_unscoped_or_repeating_rules_fail_explicitly() {
    for (text, state) in [
        // No antecedent names `that creature`.
        (
            "When that creature dies this turn, you gain 3 life.",
            "permanent.subject.nominal-anaphor.antecedent",
        ),
        // A followed object is followed only while it stays on the
        // battlefield: its entering names a new object (CR 400.7).
        (
            "Choose target creature. Whenever that creature enters this turn, draw a card.",
            "delayed-trigger.followed-object.subject",
        ),
        // The next spell is consumed by its cast: no repeating form.
        (
            "Whenever you next cast an instant spell this turn, draw a card.",
            "created-rule.repeating-next-spell",
        ),
        // A created trigger over the shared event needs a lifetime.
        (
            "Draw a card. Until end of turn, whenever a creature dies this turn, you gain 1 life.",
            "delayed-trigger.lifetime",
        ),
    ] {
        assert_eq!(parse(text).err().as_deref(), Some(state), "{text}");
    }
}

#[test]
fn outcome_connectors_and_ordinary_conditions_are_not_created_rules() {
    for text in [
        "When you do, draw a card.",
        "If you do, draw a card.",
        "If a creature dealt damage this way would die this turn, exile it instead.",
        "If you control a creature, draw a card.",
    ] {
        let tokens = recognize_entities(text);
        let cursor = OracleTokenCursor::new("test.created-rule", &tokens);
        assert!(!effect_created_rule_starts(&cursor), "{text}");
    }
}

#[test]
fn a_next_damage_shield_reads_the_shared_damage_event() {
    let (first, end, rule) = only_rule(
        "The next time a white source of your choice would deal damage to you this turn, prevent that damage.",
    );
    assert_eq!((first, end), (0, 1));
    let EffectCreatedRuleNode::NextDamage(shield) = rule else {
        panic!("a next-damage shield");
    };
    assert_eq!(shield.lifetime, CreatedRuleLifetime::ThisTurn);
    assert!(shield.event.source.is_some());
    assert_eq!(shield.event.recipients.len(), 1);
    // A source the controller does not choose is another event pattern.
    assert_eq!(
        parse(
            "The next time a white source would deal damage to you this turn, prevent that damage."
        )
        .err()
        .as_deref(),
        Some("replacement.damage-source.choice")
    );
}

#[test]
fn a_created_trigger_reads_its_event_with_the_shared_event_clause() {
    for (text, first, end, lifetime, repeats) in [
        (
            "Whenever a creature dies this turn, you gain 1 life.",
            0,
            1,
            CreatedRuleLifetime::ThisTurn,
            true,
        ),
        (
            "Draw a card. Until end of turn, whenever a creature an opponent controls attacks, draw a card.",
            1,
            2,
            CreatedRuleLifetime::ThisTurn,
            true,
        ),
        (
            "Draw a card. Until your next turn, whenever a creature dies, you gain 1 life.",
            1,
            2,
            CreatedRuleLifetime::UntilYourNextTurn,
            true,
        ),
        // Unseen combination: a one-shot trigger over a subject union.
        (
            "Draw a card. When a creature or planeswalker you control dies this turn, you gain 2 life.",
            1,
            2,
            CreatedRuleLifetime::ThisTurn,
            false,
        ),
    ] {
        let (read_first, read_end, rule) = only_rule(text);
        assert_eq!((read_first, read_end), (first, end), "{text}");
        let EffectCreatedRuleNode::Trigger(trigger) = rule else {
            panic!("{text}: a created trigger");
        };
        assert_eq!(trigger.lifetime, lifetime, "{text}");
        assert_eq!(trigger.repeats, repeats, "{text}");
        assert!(
            matches!(trigger.event, DelayedTriggerEventNode::Event { .. }),
            "{text}"
        );
    }
}

#[test]
fn the_created_trigger_event_is_the_printed_trigger_event() {
    // The same occurrence with and without its lifetime reads one event.
    let (_, _, rule) = only_rule("Whenever a creature you control attacks this turn, draw a card.");
    let EffectCreatedRuleNode::Trigger(trigger) = rule else {
        panic!("a created trigger");
    };
    let DelayedTriggerEventNode::Event { event, condition } = trigger.event else {
        panic!("an occurrence");
    };
    assert!(condition.is_none());
    let tokens = recognize_entities("Whenever a creature you control attacks, draw a card.");
    let mut cursor = OracleTokenCursor::new("test.printed-event", &tokens);
    let super::EventClauseAttempt::Recognized(printed) =
        super::super::read_event_clause(&mut cursor, &[], None, ",")
    else {
        panic!("the printed event reads");
    };
    assert_eq!(event, printed);
    assert!(!matches!(event, GenericTriggerEventNode::Compound(_)));
}

#[test]
fn a_printed_trigger_without_a_lifetime_is_not_a_created_rule() {
    for text in [
        "Whenever a creature dies, draw a card.",
        "Whenever you cast a creature spell, draw a card.",
    ] {
        let tokens = recognize_entities(text);
        let cursor = OracleTokenCursor::new("test.created-rule", &tokens);
        assert!(!effect_created_rule_starts(&cursor), "{text}");
    }
}
