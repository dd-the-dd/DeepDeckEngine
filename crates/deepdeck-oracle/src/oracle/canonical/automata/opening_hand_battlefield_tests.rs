use crate::oracle::syntax::{
    NameLinkKind, ResolvedNameLink, recognize_entities, resolve_counter_name_spans,
};

use super::super::LocalObjectReference;
use super::{OracleTokenCursor, PregameActionNode, recognize_opening_hand_frame};

const EXACT: &str =
    "If this card is in your opening hand, you may begin the game with it on the battlefield.";

fn current_name_link(
    tokens: &[crate::oracle::model::RecognizedEntity],
    first_word: &str,
    canonical_name: &str,
) -> ResolvedNameLink {
    let token_start = tokens
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case(first_word))
        .expect("linked name begins in the token stream");
    let token_end = tokens[token_start..]
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case("is"))
        .map(|offset| token_start + offset)
        .expect("linked name ends before the source-state verb");
    ResolvedNameLink {
        kind: NameLinkKind::CurrentCard,
        canonical_name: canonical_name.to_string(),
        raw: tokens[token_start..token_end]
            .iter()
            .map(|token| token.raw.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        token_start,
        token_end,
        span_start: tokens[token_start].span_start,
        span_end: tokens[token_end - 1].span_end,
    }
}

#[test]
fn this_card_and_its_pronoun_share_one_source_binding() {
    let tokens = recognize_entities(EXACT);
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let node = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect("the generic this-card form parses");

    assert_eq!(
        node.condition_source,
        Some(LocalObjectReference::SourceSelf)
    );
    assert_eq!(node.object, LocalObjectReference::SourceSelf);
    assert_eq!(node.action, PregameActionNode::BeginOnBattlefield);
    assert_eq!(node.outcome_start, None);
    assert_eq!(cursor.position(), tokens.len());
}

#[test]
fn linked_card_name_and_gendered_pronoun_reuse_the_reference_machine() {
    let text = "If Quicksilver, Brash Blur is in your opening hand, you may begin the game with him on the battlefield.";
    let tokens = recognize_entities(text);
    let links = [current_name_link(
        &tokens,
        "Quicksilver",
        "Quicksilver, Brash Blur",
    )];
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let node = recognize_opening_hand_frame(&mut cursor, &links, None)
        .expect("a linked current-card name and pronoun parse");

    assert_eq!(
        node.condition_source,
        Some(LocalObjectReference::SourceSelf)
    );
    assert_eq!(node.object, LocalObjectReference::SourceSelf);
}

#[test]
fn unsupported_destination_fails_at_the_local_zone_state() {
    let tokens = recognize_entities(
        "If this card is in your opening hand, you may begin the game with it in your graveyard.",
    );
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let failure = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect_err("a different relation and destination must not be approximated");

    assert_eq!(failure.state, "pregame.opening-hand.destination-relation");
    assert_eq!(failure.actual.as_deref(), Some("in"));
}

#[test]
fn a_revealed_card_from_the_opening_hand_stops_at_its_outcome_program() {
    let tokens = recognize_entities(
        "You may reveal this card from your opening hand. If you do, at the beginning of the first upkeep, each opponent mills seven cards.",
    );
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let node = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect("the reveal frame reads up to its `If you do` program");

    assert_eq!(node.condition_source, None);
    assert_eq!(node.action, PregameActionNode::Reveal);
    assert_eq!(node.object, LocalObjectReference::SourceSelf);
    assert!(node.origin_written);
    assert_eq!(node.outcome_start, Some(cursor.position()));
    assert_eq!(cursor.peek(), Some("at"));
}

#[test]
fn a_conditional_exile_binds_its_pronoun_to_the_opening_hand_card() {
    let tokens = recognize_entities(
        "If this card is in your opening hand, you may exile it. If you do, draw a card.",
    );
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let node = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect("the conditional exile frame reads");

    assert_eq!(
        node.condition_source,
        Some(LocalObjectReference::SourceSelf)
    );
    assert_eq!(node.action, PregameActionNode::Exile);
    assert_eq!(node.object, LocalObjectReference::SourceSelf);
    assert!(!node.origin_written);
}

#[test]
fn a_reveal_from_the_hand_during_the_game_is_no_pregame_action() {
    let tokens =
        recognize_entities("You may reveal this card from your hand. If you do, draw a card.");
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let failure = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect_err("a hand that is not the opening hand is refused");

    assert_eq!(failure.state, "pregame.opening-hand.origin-qualifier");
    assert_eq!(failure.actual.as_deref(), Some("hand"));
}

#[test]
fn the_starting_player_condition_and_the_entering_counters_are_read() {
    let mut tokens = recognize_entities(
        "If this card is in your opening hand and you're not the starting player, you may begin the game with it on the battlefield with a luck counter on it. If you do, exile a card from your hand.",
    );
    resolve_counter_name_spans(&mut tokens);
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let node = recognize_opening_hand_frame(&mut cursor, &[], None).expect("the frame is read");

    assert!(node.not_starting_player);
    assert_eq!(node.action, PregameActionNode::BeginOnBattlefield);
    let counters = node.entering_counters.expect("the counters are read");
    assert_eq!(counters.counter.as_str(), "luck");
    assert!(node.outcome_start.is_some());
}

#[test]
fn another_conjoined_opening_hand_condition_fails_at_its_own_state() {
    let tokens = recognize_entities(
        "If this card is in your opening hand and you're the starting player, you may reveal it. If you do, draw a card.",
    );
    let mut cursor = OracleTokenCursor::new("opening-hand-battlefield-test", &tokens);

    let failure = recognize_opening_hand_frame(&mut cursor, &[], None)
        .expect_err("another conjoined condition is not approximated");

    assert_eq!(failure.state, "pregame.opening-hand.starting-player");
    assert_eq!(failure.actual.as_deref(), Some("the"));
}
