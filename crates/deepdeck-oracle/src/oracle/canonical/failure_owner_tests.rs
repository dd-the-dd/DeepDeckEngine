use super::*;
use crate::oracle::canonical::engine_gap::EngineGap;
use crate::oracle::syntax::recognize_entities;

fn sink_failure(
    text: &str,
    consumed: &[&str],
    frame: Option<&'static str>,
    sink: &'static str,
) -> (Vec<RecognizedEntity>, MachineFailure) {
    let tokens = recognize_entities(text);
    let failure = {
        let mut cursor = OracleTokenCursor::new("test.failure-owner", &tokens);
        for word in consumed {
            cursor.consume(word).expect("the probe prefix is present");
        }
        if let Some(frame) = frame {
            cursor.enter(frame);
        }
        cursor.enter(sink);
        cursor.fail("the child's own expectation")
    };
    (tokens, failure)
}

#[test]
fn clause_heads_name_their_deepest_component() {
    for (text, component) in [
        ("You may pay {1}.", "subject.you.may.verb.pay"),
        ("When that creature dies, draw a card.", "introducer.when"),
        (
            "That creature perpetually gains flying.",
            "subject.reference.verb.gain",
        ),
        (
            "Creatures your opponents control get -1/-1 until end of turn.",
            "subject.object.verb.get",
        ),
        ("the top card of your library.", "subject.definite.no-verb"),
        ("Look at the top card of your library.", "verb-unknown.look"),
        (
            "Switch target creature's power and toughness.",
            "verb.switch",
        ),
        (
            "Players can't cast spells.",
            "subject.player.cannot.verb.cast",
        ),
        (
            "Target opponent reveals their hand.",
            "subject.target.verb.reveal",
        ),
    ] {
        let tokens = recognize_entities(text);
        assert_eq!(
            diagnose_clause_head(&tokens, 0).component,
            component,
            "{text}"
        );
    }
}

#[test]
fn a_relative_clause_verb_is_not_the_main_verb() {
    // Sibling of the table above: `you cast` and `you control` are relative
    // clauses inside the subject; the main verb is the one after them.
    let tokens = recognize_entities("Red spells you cast cost {1} less to cast.");
    let head = diagnose_clause_head(&tokens, 0);
    assert_eq!(head.component, "subject.object.verb-unknown.cost");
    assert_eq!(head.verb_index, Some(4));
}

#[test]
fn every_sink_is_owned_and_keeps_its_child_evidence() {
    let cases: [(&str, &[&str], Option<&'static str>, &'static str, &str); 7] = [
        (
            "Look at the top card of your library.",
            &[],
            None,
            "effect.start",
            "effect.clause/verb-unknown.look",
        ),
        (
            "discard your hand",
            &["discard"],
            Some("effect.test-discard.count"),
            "numeric.atom.start",
            "effect.test-discard.count/numeric.object-phrase",
        ),
        (
            "destroy each opponent",
            &["destroy", "each"],
            Some("effect.test-destroy.object"),
            "selector.predicate.start",
            "effect.test-destroy.object/object-predicate.player-noun",
        ),
        (
            "target creature becomes red",
            &["target", "creature"],
            Some("effect.test-target.subject"),
            "target-list.complete",
            "effect.test-target.subject/target-list.verb",
        ),
        (
            "you commit a crime",
            &["you"],
            None,
            "event.ordinal-card-drawn.action",
            "event.clause/subject.you.verb-unknown.commit",
        ),
        (
            "Zarkulon deals 3 damage",
            &[],
            Some("effect.test-damage.source"),
            "reference.source.unresolved-name",
            "effect.test-damage.source/source-name.unlinked-name",
        ),
        (
            "destroy target creature unless you pay 1 life",
            &["destroy", "target", "creature"],
            Some("effect.test-destroy.complete"),
            "sequence.connector-or-end",
            "effect.test-destroy.complete/modifier.unless",
        ),
    ];
    for (text, consumed, frame, sink, owner) in cases {
        let (tokens, failure) = sink_failure(text, consumed, frame, sink);
        let owned = assign_failure_owner(failure.clone(), &tokens);
        assert_eq!(owned.owner, Some(owner), "{text}");
        assert!(!is_sink_state(owner), "{text}: an owner is never a sink");
        // The child's precise evidence is unchanged; only the owner is added.
        assert_eq!(
            MachineFailure {
                owner: None,
                ..owned
            },
            failure,
            "{text}"
        );
    }
}

#[test]
fn owned_failures_and_engine_gaps_are_never_rewritten() {
    let tokens = recognize_entities("Whenever this creature becomes untapped, draw a card.");
    let mut cursor = OracleTokenCursor::new("test.failure-owner", &tokens);
    cursor.enter("trigger.source-event.verb-support");
    let gap = cursor.engine_gap(EngineGap::EventMatcher, "a runtime self matcher");
    assert_eq!(gap.state, "engine.gap.event-matcher");
    assert!(gap.is_engine_gap());
    assert!(
        gap.trace
            .iter()
            .any(|transition| transition.state == "trigger.source-event.verb-support"),
        "the frame that found the gap stays in the trace"
    );
    assert_eq!(assign_failure_owner(gap.clone(), &tokens), gap);
    assert_eq!(gap.owner, None);

    cursor.enter("effect.draw-cards.count");
    let grammar = cursor.fail("a count");
    assert_eq!(assign_failure_owner(grammar.clone(), &tokens), grammar);
}

#[test]
fn composed_states_are_interned_once() {
    let first = intern_state("effect.clause/verb-unknown.look".to_string());
    let second = intern_state("effect.clause/verb-unknown.look".to_string());
    assert!(std::ptr::eq(first, second));
}

#[test]
fn a_subject_frame_refusal_past_the_head_replaces_the_sink() {
    // `Equipped creatures you control gain ...`: a subject frame that read
    // past the head before refusing owns the clause's diagnostic; a refusal
    // at the head (or none) keeps the generic `effect.start` sink.
    let tokens = recognize_entities("Equipped creatures you control gain indestructible.");
    let head = {
        let mut cursor = OracleTokenCursor::new("test.failure-owner", &tokens);
        cursor.enter("effect.start");
        cursor
    };
    let refusal_at = |consumed: &[&str], state: &'static str| {
        let mut cursor = OracleTokenCursor::new("test.failure-owner", &tokens);
        for word in consumed {
            cursor.consume(word).expect("the probe prefix is present");
        }
        cursor.enter(state);
        cursor.fail("the frame's own expectation")
    };

    let mut none = DeepestRejection::at(&head);
    none.keep(refusal_at(&[], "permanent.subject.head"));
    let sink = none.into_failure(&head, "a supported effect subject");
    assert_eq!(sink.state, "effect.start");
    assert_eq!(sink.token_index, 0);

    let mut kept = DeepestRejection::at(&head);
    kept.keep(refusal_at(&["Equipped"], "permanent.subject.first"));
    kept.keep(refusal_at(
        &["Equipped", "creatures"],
        "permanent.subject.deepest",
    ));
    // A shallower later refusal never replaces the deepest one.
    kept.keep(refusal_at(&["Equipped"], "permanent.subject.later"));
    let deepest = kept.into_failure(&head, "a supported effect subject");
    assert_eq!(deepest.state, "permanent.subject.deepest");
    assert_eq!(deepest.token_index, 2);
}

/// A child read on a cursor of its own (the optional body after `you may`)
/// numbers its tokens from its own start. Its kept failure is owned by the
/// token its written span names in the whole ability, not by the token with
/// the same index at the start of the ability.
#[test]
fn a_rebased_child_failure_is_owned_by_its_written_token() {
    let tokens =
        recognize_entities("Draw a card. Then you may look at the top card of your library.");
    let body_start = tokens
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case("look"))
        .expect("the optional body");
    let failure = {
        let mut body = OracleTokenCursor::new("optional-sentence-body", &tokens[body_start..]);
        body.enter("effect.start");
        body.fail("a supported effect subject")
    };
    assert_eq!(
        failure.token_index, 0,
        "the body cursor restarts its indices"
    );
    let owned = assign_failure_owner(failure, &tokens);
    assert_eq!(owned.owner, Some("effect.clause/verb-unknown.look"));
}
