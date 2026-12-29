use super::*;
use crate::oracle::syntax::recognize_entities;

fn read(text: &str) -> (Option<CardMemberPaymentNode>, usize) {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("card-member-payment-test", &tokens);
    let node = try_recognize_card_member_payment(&mut cursor);
    (node, cursor.position())
}

#[test]
fn each_referenced_card_is_paid_for_or_placed() {
    for (text, amount, position) in [
        (
            "For each of those cards, pay 4 life or put the card on top of your library.",
            4,
            LibraryPosition::Top,
        ),
        (
            "For each of them, pay 1 life or put the card on the bottom of your library.",
            1,
            LibraryPosition::Bottom,
        ),
    ] {
        assert_eq!(
            read(text).0,
            Some(CardMemberPaymentNode {
                cards: CardCollectionReferenceNode::Antecedent,
                payment: PayLifeCostNode::fixed(amount),
                position,
            }),
            "{text}"
        );
    }
}

/// Another iteration, cost or destination stays with its own reader.
#[test]
fn another_frame_consumes_nothing() {
    for text in [
        "For each of those creatures, put a +1/+1 counter on it.",
        "For each of those cards, pay 4 life.",
        "For each of those cards, pay 4 life or put the card into your hand.",
        "For each of those cards, put the card on top of your library.",
    ] {
        assert_eq!(read(text), (None, 0), "{text}");
    }
}
