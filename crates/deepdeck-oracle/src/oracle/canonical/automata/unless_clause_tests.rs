use super::*;
use crate::oracle::canonical::automata::{
    BooleanConditionNode, CastChoice, ConditionAtom, EffectRecognitionContext, EffectSequenceNode,
    ResourcePaymentNode, recognize_effect_sequence_with_context,
};
use crate::oracle::syntax::recognize_entities;

fn sequence_in(
    text: &str,
    context: &EffectRecognitionContext,
) -> MachineResult<EffectSequenceNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("unless-clause-test", &tokens);
    recognize_effect_sequence_with_context(&mut cursor, &[], None, context)
}

fn sequence(text: &str) -> MachineResult<EffectSequenceNode> {
    sequence_in(
        text,
        &EffectRecognitionContext::default().with_unless_frames(),
    )
}

fn frame(text: &str) -> UnlessFrameNode {
    let parsed = sequence(text).unwrap_or_else(|failure| panic!("{text}: {failure:?}"));
    let [frame] = parsed.unless.as_slice() else {
        panic!("{text}: one unless frame, got {:?}", parsed.unless);
    };
    frame.clone()
}

#[test]
fn each_payer_binds_its_reference_and_conjugates_the_cost() {
    let controller_of = |effect_index| {
        UnlessPayerNode::ControllerOf(TargetBinding {
            effect_index,
            slot_index: 0,
        })
    };
    for (text, payer) in [
        // `you`: imperative payment by the ability controller.
        (
            "sacrifice this creature unless you pay {1}.",
            UnlessPayerNode::Controller,
        ),
        (
            "sacrifice this creature unless you discard a card.",
            UnlessPayerNode::Controller,
        ),
        // `its controller`: the guarded action's single target, third person.
        (
            "counter target spell unless its controller pays {2}.",
            controller_of(0),
        ),
        (
            "tap target creature unless its controller pays 2 life.",
            controller_of(0),
        ),
        (
            "destroy target artifact unless its controller sacrifices a creature of their choice.",
            controller_of(0),
        ),
    ] {
        let UnlessClauseNode::Payment { payer: parsed, .. } = frame(text).clause else {
            panic!("{text}: a payment clause");
        };
        assert_eq!(parsed, payer, "{text}");
    }
    let UnlessClauseNode::Payment { cost, .. } =
        frame("return target creature to its owner's hand unless its controller pays {1}.").clause
    else {
        panic!("a payment clause");
    };
    assert!(matches!(
        cost,
        ResolutionCostNode::Payment(ResourcePaymentNode::Mana(_))
    ));
}

#[test]
fn the_frame_guards_the_actions_after_the_last_then_of_its_sentence() {
    // CR 118.12 guards the clause the exception follows, not an earlier step.
    for (text, first, end) in [
        ("sacrifice this creature unless you pay {1}.", 0, 1),
        (
            "draw a card, then sacrifice this creature unless you discard a card.",
            1,
            2,
        ),
        (
            "draw two cards. Then discard two cards unless you discard an artifact card.",
            1,
            2,
        ),
    ] {
        let frame = frame(text);
        assert_eq!(
            (frame.first_effect, frame.end_effect),
            (first, end),
            "{text}"
        );
    }
}

#[test]
fn a_you_control_condition_is_the_shared_boolean_atom() {
    let UnlessClauseNode::Condition(BooleanConditionNode::Atom(atom)) =
        frame("you lose 2 life unless you control an artifact.").clause
    else {
        panic!("a condition clause");
    };
    assert!(matches!(atom, ConditionAtom::Compare(_)));
}

/// `unless it escaped` (Escape creatures, CR 702.138): the pronoun of a
/// cast record names the ability's source when nothing else is its
/// antecedent, so the condition is the shared cast-choice atom.
#[test]
fn an_escape_cast_record_is_an_unless_condition() {
    let UnlessClauseNode::Condition(BooleanConditionNode::Atom(atom)) =
        frame("sacrifice this creature unless it escaped.").clause
    else {
        panic!("a condition clause");
    };
    assert!(
        matches!(
            &atom,
            ConditionAtom::CastChoice(choice)
                if choice.choice == CastChoice::Escaped && !choice.negated
        ),
        "{atom:?}"
    );
}

#[test]
fn any_state_condition_of_the_one_language_composes_after_unless() {
    // Unprinted combinations: turn ownership and a this-turn history are
    // `unless` conditions through the same atom reader as `if`.
    for text in [
        "you lose 2 life unless it's your turn.",
        "you lose 2 life unless you gained life this turn.",
        "you lose 4 life unless you attacked this turn.",
    ] {
        let UnlessClauseNode::Condition(BooleanConditionNode::Atom(atom)) = frame(text).clause
        else {
            panic!("{text}: a condition clause");
        };
        assert!(
            matches!(
                atom,
                ConditionAtom::TurnOwnership(_) | ConditionAtom::EventHistory(_)
            ),
            "{text}"
        );
    }
}

#[test]
fn a_you_payment_is_not_read_as_a_condition() {
    // Near miss: `you` followed by a payment action stays the payer branch.
    assert!(matches!(
        frame("sacrifice this creature unless you pay {1}.").clause,
        UnlessClauseNode::Payment {
            payer: UnlessPayerNode::Controller,
            ..
        }
    ));
}

#[test]
fn a_parent_without_shared_lowering_keeps_rejecting_unless() {
    let failure = sequence_in(
        "sacrifice this creature unless you pay {1}.",
        &EffectRecognitionContext::default(),
    )
    .unwrap_err();
    assert_eq!(failure.state, "sequence.connector-or-end");
}

#[test]
fn unsupported_payers_scopes_and_costs_fail_at_their_own_state() {
    for (text, state) in [
        (
            "sacrifice this enchantment unless any player pays {3}.",
            "sequence.unless.payer.indefinite-player",
        ),
        // An indefinite payer with a payment is a payer clause, refused at
        // the payer, never read as a state condition.
        (
            "sacrifice this enchantment unless an opponent pays {1}.",
            "sequence.unless.payer.indefinite-player",
        ),
        (
            "sacrifice this enchantment unless a player sacrifices a creature.",
            "sequence.unless.payer.indefinite-player",
        ),
        // `its` needs a target declared by the guarded action: the shared
        // performer grammar names the missing antecedent.
        (
            "sacrifice this creature unless its controller pays {1}.",
            "player-subject.object-relation.antecedent",
        ),
        // An owner pays nothing the frame lowers.
        (
            "destroy target artifact unless its owner pays {2}.",
            "sequence.unless.payer.binding",
        ),
        // A state condition is read by the one condition language; a bare
        // `it` there has no antecedent the unless frame proves. (`it
        // escaped` is a cast record of the source, read below.)
        (
            "sacrifice this creature unless it's attacking.",
            "condition.sentence.object.antecedent",
        ),
        // `you control` names the ability controller, not this payer.
        (
            "destroy target artifact unless its controller sacrifices a creature you control.",
            "sequence.unless.payer-relative-objects",
        ),
        // No resolution cost program for several sacrificed permanents.
        (
            "sacrifice this creature unless you sacrifice two lands.",
            "cost.resolution.sacrifice.quantity",
        ),
        // The exception closes its sentence.
        (
            "sacrifice this creature unless you pay {1}, then draw a card.",
            "sequence.unless.sentence-end",
        ),
    ] {
        let failure = sequence(text).unwrap_err();
        assert_eq!(failure.state, state, "{text}: {failure:?}");
    }
    // `for each` after the payment scales it by the shared count (CR 118.12),
    // so it is no unclosed suffix.
    let scaled =
        sequence("sacrifice this creature unless you pay {G} for each creature you control.")
            .expect("scaled payment");
    assert!(matches!(
        &scaled.unless[0].clause,
        UnlessClauseNode::Payment {
            cost: ResolutionCostNode::ScaledMana { .. },
            ..
        }
    ));
}

/// `they` / `that player` name the one player of the guarded clause: the
/// player its own player slot names, each member of its quantified subject,
/// or the controller of the one countered spell (CR 118.12).
#[test]
fn the_guarded_clause_names_the_payer_it_acts_on() {
    for (text, payer) in [
        // Compulsive Research: the player of the guarded discard.
        (
            "Target player draws three cards. Then that player discards two cards unless they discard a land card.",
            UnlessPayerNode::ActingPlayer,
        ),
        // Hag of Ceaseless Torment: `that player` is each opponent in turn.
        (
            "each opponent loses 3 life unless that player sacrifices a nonland permanent or discards a card.",
            UnlessPayerNode::QuantifiedPlayer,
        ),
        // Hope-Ender Coatl: the countered spell's controller.
        (
            "counter target spell an opponent controls unless they pay {1}.",
            UnlessPayerNode::ControllerOf(TargetBinding {
                effect_index: 0,
                slot_index: 0,
            }),
        ),
    ] {
        let UnlessClauseNode::Payment { payer: parsed, .. } = frame(text).clause else {
            panic!("{text}: a payment clause");
        };
        assert_eq!(parsed, payer, "{text}");
    }
}

/// `unless PAYER COST or COST` (CR 118.12): each alternative is a whole
/// payment of the same payer; an alternative may elide the payment verb.
#[test]
fn alternative_payments_are_whole_payments_of_the_same_payer() {
    for (text, alternatives) in [
        // Torment of Venom without its `another` (refused below): two
        // written verbs.
        (
            "Put three -1/-1 counters on target creature. Its controller loses 3 life unless they sacrifice a nonland permanent of their choice or discard a card.",
            1,
        ),
        // Erosion's payment on a declared target (unprinted combination):
        // `pays {1} or 1 life` elides `pays`.
        (
            "destroy target land unless its controller pays {1} or 1 life.",
            1,
        ),
        // Fear My Authority's payment by the controller.
        (
            "sacrifice this creature unless you discard a card or pay 3 life.",
            1,
        ),
    ] {
        let UnlessClauseNode::Payment {
            alternatives: parsed,
            ..
        } = frame(text).clause
        else {
            panic!("{text}: a payment clause");
        };
        assert_eq!(parsed.len(), alternatives, "{text}: {parsed:?}");
    }
    let UnlessClauseNode::Payment { alternatives, .. } =
        frame("destroy target land unless its controller pays {1} or 1 life.").clause
    else {
        panic!("a payment clause");
    };
    assert!(matches!(
        alternatives.as_slice(),
        [ResolutionCostNode::Payment(ResourcePaymentNode::Life(_))]
    ));
}

#[test]
fn unproved_payers_and_alternatives_stay_explicit_failures() {
    for (text, state) in [
        // No acting player: the controller loses life.
        (
            "you lose 2 life unless they pay {1}.",
            "sequence.unless.payer.quantified-player",
        ),
        // `that player` without an event player or a guarded player.
        (
            "sacrifice this creature unless that player pays {1}.",
            "sequence.unless.payer.bound-player",
        ),
        // An effect verb after `or` is no alternative payment.
        (
            "sacrifice this creature unless you discard a card or draw a card.",
            "sequence.unless.payment-action",
        ),
        // Torment of Venom: `another` names the target creature, not the
        // source the cost lowering would exclude (CR 608.2c).
        (
            "Put three -1/-1 counters on target creature. Its controller loses 3 life unless they sacrifice another nonland permanent of their choice or discard a card.",
            "sequence.unless.payment-other-antecedent",
        ),
    ] {
        let failure = sequence(text).unwrap_err();
        assert_eq!(failure.state, state, "{text}: {failure:?}");
    }
}
