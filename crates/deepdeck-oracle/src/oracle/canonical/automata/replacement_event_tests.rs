use super::*;

/// The ability's entities as the pipeline recognizes them, catalog token
/// names (`Treasure`) included.
fn read(text: &str) -> ChildOutcome<EventReplacementNode> {
    let tokens = crate::oracle::pipeline::recognize_entities_with_named_tokens(text);
    let mut cursor = OracleTokenCursor::new("event-replacement-test", &tokens);
    try_recognize_event_replacement(&mut cursor, &[], None)
}

#[test]
fn a_replaced_draw_reads_its_exception_and_program() {
    for (text, except_first_in_draw_step, count) in [
        (
            "If you would draw a card, draw two cards instead.",
            false,
            2,
        ),
        (
            "If you would draw a card except the first one you draw in each of your draw steps, draw two cards instead.",
            true,
            2,
        ),
        (
            "If you would draw a card, draw three cards instead.",
            false,
            3,
        ),
    ] {
        let ChildOutcome::Matched(node) = read(text) else {
            panic!("{text}");
        };
        assert_eq!(
            node.event,
            ReplacedEventNode::Draw {
                player: ReplacedEventPlayer::Controller,
                except_first_in_draw_step,
            },
            "{text}"
        );
        assert_eq!(
            node.program,
            ReplacementProgramNode::Draw { count },
            "{text}"
        );
    }
}

#[test]
fn an_unsupported_draw_program_or_condition_fails_after_the_event() {
    for (text, state) in [
        (
            "If you would draw a card except the first, draw two cards instead.",
            "replacement.event.draw.exception",
        ),
        // `while` is read for a replaced draw only.
        (
            "If you would lose the game while you have no cards in hand, instead you gain 1 life.",
            "replacement.event.while",
        ),
    ] {
        match read(text) {
            ChildOutcome::Committed(failure) => assert_eq!(failure.state, state, "{text}"),
            _ => panic!("expected a committed failure: {text}"),
        }
    }
    // `draw a card instead` is no draw-count replacement (that program
    // needs more draws than the one replaced): it is the general postposed
    // `PROGRAM instead`, which skips the replaced draw (CR 614.11) and
    // performs its own draw in its place.
    let text = "If you would draw a card, draw a card instead.";
    let ChildOutcome::Matched(node) = read(text) else {
        panic!("expected a postposed-instead program: {text}");
    };
    assert_eq!(node.program, ReplacementProgramNode::SkipDraw, "{text}");
    // The optional program is read as an ordinary effect program; a source
    // noun it cannot resolve here fails inside that program body, after the
    // replaced event committed.
    let text = "If you would draw a card, you may put a study counter on this enchantment instead.";
    match read(text) {
        ChildOutcome::Committed(failure) => assert!(
            failure
                .trace
                .iter()
                .any(|transition| transition.state == "replacement.program.body"),
            "{text}: {failure:?}"
        ),
        _ => panic!("expected a committed failure: {text}"),
    }
}

#[test]
fn other_replaced_events_and_subjects_are_left_to_their_readers() {
    for text in [
        "If a creature an opponent controls would die, exile it instead.",
        "If you would gain life, you gain that much life plus 1 instead.",
        "If this creature would die, exile it instead.",
    ] {
        assert!(matches!(read(text), ChildOutcome::NoMatch(_)), "{text}");
    }
}

#[test]
fn a_draw_count_event_other_than_one_card_fails_after_the_event() {
    // `two or more cards` is a draw-count event this frame does not read:
    // the committed draw event keeps its own diagnostic.
    match read(
        "If an opponent would draw two or more cards, instead you and that player each draw a card.",
    ) {
        ChildOutcome::Committed(failure) => {
            assert_eq!(failure.state, "replacement.event.draw.object");
        }
        _ => panic!("expected a committed draw-event failure"),
    }
}

#[test]
fn a_skipped_draw_reads_each_player_and_its_restated_subject() {
    for (text, player, except_first_in_draw_step, body) in [
        (
            "If an opponent would draw a card except the first one they draw in each of their draw steps, instead that player skips that draw and you draw a card.",
            ReplacedEventPlayer::Opponent,
            true,
            true,
        ),
        (
            "If a player would draw a card, that player skips that draw instead.",
            ReplacedEventPlayer::Any,
            false,
            false,
        ),
        (
            "If an opponent would draw a card except the first one they draw in each of their draw steps, instead you create a Treasure token.",
            ReplacedEventPlayer::Opponent,
            true,
            true,
        ),
        (
            "If you would draw a card, instead you skip that draw.",
            ReplacedEventPlayer::Controller,
            false,
            false,
        ),
    ] {
        let node = match read(text) {
            ChildOutcome::Matched(node) => node,
            ChildOutcome::NoMatch(failure) | ChildOutcome::Committed(failure) => {
                panic!("{text}: {} at {}", failure.state, failure.token_index)
            }
        };
        assert_eq!(
            node.event,
            ReplacedEventNode::Draw {
                player,
                except_first_in_draw_step,
            },
            "{text}"
        );
        assert_eq!(node.program, ReplacementProgramNode::SkipDraw, "{text}");
        assert_eq!(node.body.is_some(), body, "{text}");
    }
}

#[test]
fn a_source_entry_reads_its_cost_and_both_outcomes() {
    for (text, optional) in [
        (
            "If this land would enter, sacrifice a Swamp instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.",
            false,
        ),
        (
            "If this artifact would enter, you may discard a land card instead. If you do, put this artifact onto the battlefield. If you don't, put it into its owner's graveyard.",
            true,
        ),
        (
            "If this land would enter the battlefield, sacrifice an untapped Island instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.",
            false,
        ),
    ] {
        let ChildOutcome::Matched(node) = read(text) else {
            panic!("{text}");
        };
        assert_eq!(node.event, ReplacedEventNode::SourceEntry, "{text}");
        assert!(
            matches!(node.program, ReplacementProgramNode::EntryCost { optional: read_optional, .. } if read_optional == optional),
            "{text}"
        );
    }
}

#[test]
fn a_source_entry_without_its_cost_frame_fails_at_its_own_state() {
    for (text, state) in [
        (
            // No announcement binds X in an entry cost.
            "If this land would enter, sacrifice X untapped lands instead. If you do, put this land onto the battlefield. If you don't, put it into its owner's graveyard.",
            "cost.resolution.object-set.quantity",
        ),
        (
            // A preposed `instead` program is not a cost alternative.
            "If this land would enter, instead sacrifice each other land you control, then put this land onto the battlefield.",
            "replacement.program.entry-cost",
        ),
        (
            "If this land would enter, sacrifice a Swamp instead. If you do, put this land onto the battlefield.",
            "replacement.program.entry-cost.declined",
        ),
    ] {
        match read(text) {
            ChildOutcome::Committed(failure) => assert_eq!(failure.state, state, "{text}"),
            _ => panic!("expected a committed failure: {text}"),
        }
    }
}

#[test]
fn a_replaced_draw_reads_its_while_condition() {
    for text in [
        "If you would draw a card while your library has no cards in it, you win the game instead.",
        "If you would draw a card while you have no cards in hand, instead you draw two cards and you lose 1 life.",
    ] {
        let ChildOutcome::Matched(node) = read(text) else {
            panic!("expected a conditional draw replacement: {text}");
        };
        assert!(node.condition.is_some(), "{text}");
        assert_eq!(node.program, ReplacementProgramNode::SkipDraw, "{text}");
        assert!(node.body.is_some(), "{text}");
    }
    // Without `while`, no condition is read.
    let ChildOutcome::Matched(node) = read("If you would draw a card, draw two cards instead.")
    else {
        panic!("expected a draw-count replacement");
    };
    assert!(node.condition.is_none());
}

#[test]
fn a_replaced_game_loss_performs_its_program_instead() {
    for (text, player) in [
        (
            "If you would lose the game, instead exile this creature and your life total becomes equal to your starting life total.",
            ReplacedEventPlayer::Controller,
        ),
        (
            "If an opponent would lose the game, instead you gain 1 life.",
            ReplacedEventPlayer::Opponent,
        ),
    ] {
        let ChildOutcome::Matched(node) = read(text) else {
            panic!("expected a game-loss replacement: {text}");
        };
        assert_eq!(node.event, ReplacedEventNode::LoseGame { player }, "{text}");
        assert_eq!(
            node.program,
            ReplacementProgramNode::PerformInstead,
            "{text}"
        );
        assert!(node.body.is_some() && node.condition.is_none(), "{text}");
    }
    // A game loss replaced by nothing names no program.
    match read("If you would lose the game, instead.") {
        ChildOutcome::Committed(_) => {}
        _ => panic!("expected a committed game-loss failure"),
    }
}

#[test]
fn a_replaced_turn_beginning_offers_a_skip_then_performs_its_program() {
    let text = "If you would begin your turn while this artifact is tapped, you may skip that turn instead. If you do, untap this artifact.";
    let ChildOutcome::Matched(node) = read(text) else {
        panic!("expected a turn-beginning replacement");
    };
    assert_eq!(node.event, ReplacedEventNode::BeginTurn);
    assert_eq!(node.program, ReplacementProgramNode::PerformInstead);
    assert!(node.optional && node.condition.is_some() && node.body.is_some());
    // A skip that states no program is not approximated.
    assert!(matches!(
        read(
            "If you would begin your turn while this artifact is tapped, you may skip that turn instead."
        ),
        ChildOutcome::Committed(_)
    ));
}
