//! A payment or a move for each card of an observed collection.
//!
//! ```text
//! MemberPayment := "for" "each" "of" CardCollectionReference ","
//!                  "pay" AMOUNT "life" "or" "put" "the" "card" LibraryPlacement
//! ```
//!
//! The controller decides card by card (CR 608.2c, 608.2d): paying the cost
//! (CR 119.4) leaves the card where it is, anything else moves it. The
//! collection, the cost and the placement are the shared children; this
//! frame owns only the distribution and the alternative.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// `For each of CARDS, pay N life or put the card on END of your library`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CardMemberPaymentNode {
    pub cards: CardCollectionReferenceNode,
    pub payment: PayLifeCostNode,
    /// Where an unpaid card goes in its owner's (the controller's) library.
    pub position: LibraryPosition,
}

fn words_at(cursor: &OracleTokenCursor<'_>, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(offset, word)| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

/// Reads the whole frame, or consumes nothing: every other `for each of`
/// stays with the sequence's own iteration introducers.
pub(in crate::oracle::canonical) fn try_recognize_card_member_payment(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<CardMemberPaymentNode> {
    if !words_at(cursor, &["for", "each", "of"]) {
        return None;
    }
    let mut trial = cursor.clone();
    let node = recognize_card_member_payment(&mut trial).ok()?;
    *cursor = trial;
    Some(node)
}

fn recognize_card_member_payment(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardMemberPaymentNode> {
    cursor.enter("card-member-payment.introducer");
    cursor.consume_phrase(&["for", "each", "of"])?;
    let cards = match try_recognize_card_collection_reference(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
        CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("a plural reference to observed cards"));
        }
    };
    cursor.require(
        cards == CardCollectionReferenceNode::Antecedent,
        "`those cards` or `them` as the cards each decided on",
    )?;
    cursor.enter("card-member-payment.separator");
    cursor.consume(",")?;
    cursor.enter("card-member-payment.payment");
    let payment = recognize_pay_life_cost(cursor)?;
    cursor.enter("card-member-payment.alternative");
    cursor.consume_phrase(&["or", "put", "the", "card"])?;
    let destination = recognize_card_move_destination_choice(cursor)?;
    cursor.enter("card-member-payment.placement");
    let position = destination.position;
    cursor.require(
        destination.zone == CardZoneName::Library
            && destination.owner == CardMoveOwnerNode::Player(LocalPlayerReference::Controller)
            && !destination.shuffle
            && destination.origin.is_none(),
        "the top or bottom of your library",
    )?;
    match position {
        Some(position @ (LibraryPosition::Top | LibraryPosition::Bottom)) => {
            Ok(CardMemberPaymentNode {
                cards,
                payment,
                position,
            })
        }
        _ => Err(cursor.fail("the top or bottom of your library")),
    }
}

#[cfg(test)]
#[path = "card_member_payment_tests.rs"]
mod tests;
