//! The digital-only (Alchemy) card actions read as ordinary verbs of the
//! shared effect grammar. Each one builds a node of an existing family from
//! the shared readers; no phrase here names a card.
//!
//! ```text
//! Conjure := "conjure" COUNT ("card" | "cards") "named" NAME DESTINATION
//!          | "conjure" "a" "duplicate" "of" ["each" "of"] PERMANENTS DESTINATION
//! Seek    := "seek" CARD-PHRASE
//! ```
//!
//! - `conjure` creates new cards (never tokens) and puts them into a zone of
//!   the conjuring player. A named card is identified by the card catalog;
//!   a duplicate is a new card with the copiable values of each object the
//!   shared permanent operand names (no counters, no status). The
//!   destination is the shared card-move destination reader.
//! - `seek` is composed from existing concepts: the shared card noun phrase
//!   (quantity and object query), a choice at random from the seeking
//!   player's library and a move into that player's hand. It is the ordinary
//!   hidden-choice card move, so `that card` / `it` after it name the sought
//!   card through the existing action-result reference, and a library with
//!   no matching card is a legal no-op (CR 609.3).
//!
//! A performer subject (`each player seeks ...`, `its owner seeks ...`)
//! reaches the same frames through the performer's person shift.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::card_catalog::{CatalogCardIdentity, ordinary_card_identity};
use crate::oracle::canonical::machine::intern_state;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The longest card name read after `named` (CR 201.2), in tokens.
const MAX_CONJURED_NAME_TOKENS: usize = 20;

/// Where conjured cards are put: one zone of the conjuring player (the
/// performer), with the shared library position and battlefield entry
/// status. Every other entry modifier is refused by the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ConjureDestination {
    pub zone: CardZoneName,
    /// `on top of` / `on the bottom of` / `ORDINAL from the top`; `None` for
    /// a library is an unspecified position.
    pub position: Option<LibraryPosition>,
    /// `onto the battlefield tapped`.
    pub tapped: bool,
}

/// `conjure COUNT card(s) named NAME DESTINATION`: the conjured card's exact
/// catalog name (interned once; names are bounded by the catalog) and its
/// destination. The count is the keyword action's quantity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ConjuredCards {
    pub name: &'static str,
    pub destination: ConjureDestination,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.advance_to(cursor.position() + 1)
}

/// The digital card action whose verb is at the cursor: `conjure` or
/// `seek` in the base form (an imperative, or a performer's predicate after
/// the person shift). `None` leaves the clause to every other frame.
pub(in crate::oracle::canonical) fn recognize_digital_card_action(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> Option<MachineResult<LocalEffectNode>> {
    let word = cursor.peek()?.to_owned();
    if is_verb_form(&word, VerbLemma::Conjure, VerbForm::Base) {
        return Some(recognize_conjure(cursor, name_links, name_failure, context));
    }
    if is_verb_form(&word, VerbLemma::Seek, VerbForm::Base) {
        return Some(recognize_seek(cursor));
    }
    None
}

/// `conjure ...`: a named card or a duplicate of objects.
fn recognize_conjure(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.conjure");
    consume_current(cursor)?;
    if word_at(cursor, 1, "duplicate") || word_at(cursor, 1, "duplicates") {
        return recognize_conjured_duplicate(cursor, name_links, name_failure, context);
    }
    cursor.enter("effect.conjure.count");
    let (count, singular) = recognize_conjured_count(cursor)?;
    cursor.enter("effect.conjure.card-noun");
    cursor.consume(if singular { "card" } else { "cards" })?;
    cursor.enter("effect.conjure.named");
    cursor.consume("named")?;
    let name = recognize_conjured_card_name(cursor, name_links)?;
    let destination = recognize_conjure_destination(cursor)?;
    Ok(LocalEffectNode::ControllerKeywordAction(
        ControllerKeywordActionNode {
            action: ControllerKeywordAction::Conjure(ConjuredCards { name, destination }),
            quantity: Some(count),
            times: None,
        },
    ))
}

/// `a|an` (one card) or the shared numeric expression (`two`, `X`,
/// `that many`). Whether the noun that follows is singular.
fn recognize_conjured_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(NumericExpression, bool)> {
    if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        consume_current(cursor)?;
        return Ok((NumericExpression::from(1), true));
    }
    let count = recognize_numeric_expression(cursor, None)?;
    cursor.require(
        !matches!(
            &count,
            NumericExpression::Atom(NumericAtom::Integer(value)) if *value < 1
        ),
        "a positive number of conjured cards",
    )?;
    let singular = count == NumericExpression::from(1);
    Ok((count, singular))
}

/// True when the written token at `offset` ends a card name: a sentence or
/// clause boundary, a destination preposition, a coordination, or a comma
/// that is not followed by an epithet (`Ragavan, Nimble Pilferer`).
fn name_boundary_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let Some(raw) = cursor.peek_ahead(offset) else {
        return true;
    };
    let capitalized = |at: usize| {
        cursor
            .peek_ahead(at)
            .is_some_and(|raw| raw.chars().next().is_some_and(char::is_uppercase))
    };
    match raw.to_ascii_lowercase().as_str() {
        "." | ";" | ":" | "(" | ")" | "\"" | "\u{201c}" | "\u{201d}" => true,
        "into" | "onto" | "and" | "or" => true,
        "on" => word_at(cursor, offset + 1, "top") || word_at(cursor, offset + 1, "the"),
        "," => {
            !(capitalized(offset + 1)
                || (word_at(cursor, offset + 1, "the") && capitalized(offset + 2)))
        }
        _ => false,
    }
}

/// The written name of tokens `[start, end)`: words joined by spaces, a
/// comma attached to the word before it, the typographic apostrophe read as
/// the ASCII one of catalog names.
fn written_name(cursor: &OracleTokenCursor<'_>, start: usize, end: usize) -> String {
    let mut name = String::new();
    for token in cursor.token_slice(start, end) {
        if token.raw == "," {
            name.push(',');
            continue;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(&token.raw.replace('\u{2019}', "'"));
    }
    name
}

/// The card name after `named` (CR 201.2), its end token and its source.
/// Read in order: a name link of the name resolver starting here (the
/// current card, a face, or a catalog name), the longest catalog name when
/// the catalog is available, else the written name up to its boundary. The
/// catalog decides the identity: a name it does not know fails here. Without
/// a catalog the name is kept as written; the engine resolves its identity
/// when the card is conjured and fails explicitly if it is absent.
fn recognize_conjured_card_name(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> MachineResult<&'static str> {
    cursor.enter("effect.conjure.card-name");
    let start = cursor.position();
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw.chars().next().is_some_and(char::is_uppercase)),
        "a capitalized card name (CR 201.2)",
    )?;
    let mut written_end = start;
    while written_end - start < MAX_CONJURED_NAME_TOKENS
        && !name_boundary_at(cursor, written_end - start)
    {
        written_end += 1;
    }
    let linked = name_links
        .iter()
        .filter(|link| link.token_start == start)
        .max_by_key(|link| link.token_end)
        .map(|link| (link.canonical_name.clone(), link.token_end));
    // The catalog's longest exact name, which may contain a coordination or
    // a destination word (`Fire and Ice`) that the written reading stops at.
    let available = start + cursor.token_slice(start, usize::MAX).len();
    let catalog_longest = (start + 1..=(start + MAX_CONJURED_NAME_TOKENS).min(available))
        .rev()
        .filter(|end| {
            !cursor
                    .token_slice(start, *end)
                    .iter()
                    .any(|token| matches!(token.raw.as_str(), "." | ";"))
        })
        .find_map(|end| {
            let name = written_name(cursor, start, end);
            (ordinary_card_identity(&name) == CatalogCardIdentity::Known).then_some((name, end))
        });
    let written = (written_end > start).then(|| (written_name(cursor, start, written_end), written_end));
    let (name, end) = [linked, catalog_longest, written]
        .into_iter()
        .flatten()
        .max_by_key(|(_, end)| *end)
        .ok_or_else(|| cursor.fail("a card name (CR 201.2)"))?;
    cursor.enter("effect.conjure.card-name.catalog-identity");
    cursor.require(
        ordinary_card_identity(&name) != CatalogCardIdentity::Unknown,
        "a card name the card catalog identifies (CR 201.2)",
    )?;
    cursor.advance_to(end)?;
    Ok(intern_state(name))
}

/// The destination of conjured cards: the shared card-move destination,
/// restricted to a zone of the conjuring player with no entry modifier
/// other than `tapped` and no other library placement than a position.
fn recognize_conjure_destination(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConjureDestination> {
    cursor.enter("effect.conjure.destination");
    let node = match try_recognize_card_move_destination(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("`into|onto` a zone of the conjuring player"));
        }
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    cursor.enter("effect.conjure.destination.owner");
    cursor.require(
        node.owner == CardMoveOwnerNode::Player(LocalPlayerReference::Controller),
        "a zone of the conjuring player (`your hand`, `the battlefield`)",
    )?;
    cursor.enter("effect.conjure.destination.entry");
    cursor.require(
        !node.face_down
            && !node.transformed
            && !node.shuffle
            && !node.origin_library
            && node.order.is_none()
            && node.entering_counters.is_none()
            && node.attached_to.is_none()
            && node.attacking.is_none(),
        "a conjured card's zone, position and `tapped` entry only",
    )?;
    Ok(ConjureDestination {
        zone: node.zone,
        position: node.position,
        tapped: node.tapped,
    })
}

/// `conjure a duplicate of [each of] PERMANENTS DESTINATION`: one new card
/// with the copiable values of each object the shared permanent operand
/// names (declared targets, a bound reference, a collection). `each of`
/// introduces a plural target list. A duplicate of a card in another zone
/// (`target creature card in your graveyard`) is not a permanent operand and
/// fails here, as does a missing object.
fn recognize_conjured_duplicate(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.conjure.duplicate");
    cursor.require(
        word_at(cursor, 0, "a") || word_at(cursor, 0, "an"),
        "one duplicate of each object (`a duplicate of`)",
    )?;
    consume_current(cursor)?;
    cursor.consume_phrase(&["duplicate", "of"])?;
    let each = word_at(cursor, 0, "each") && word_at(cursor, 1, "of");
    if each {
        cursor.consume_phrase(&["each", "of"])?;
    }
    cursor.enter("effect.conjure.duplicate.object");
    let targets = recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    cursor.require(
        !each || matches!(targets, PermanentOperandNode::Targets(_)),
        "declared targets after `each of`",
    )?;
    let destination = recognize_conjure_destination(cursor)?;
    Ok(LocalEffectNode::PermanentKeywordAction(
        PermanentKeywordActionNode {
            action: PermanentKeywordAction::ConjureDuplicate(destination),
            targets,
            quantity: None,
        },
    ))
}

/// The hand of the seeking player.
fn seeking_player_hand() -> CardMoveDestinationNode {
    CardMoveDestinationNode {
        zone: CardZoneName::Hand,
        owner: CardMoveOwnerNode::Player(LocalPlayerReference::Controller),
        position: None,
        order: None,
        tapped: false,
        entering_counters: None,
        face_down: false,
        transformed: false,
        shuffle: false,
        attached_to: None,
        origin_library: false,
        attacking: None,
    }
}

/// `seek N CARD-PHRASE`: N cards matching the shared card query are put at
/// random from the seeking player's library into their hand. The quantity is
/// the phrase's own chosen count; a player relation (`you control`), a
/// source exclusion or another source (`from among the top ten cards of your
/// library`, a different selection) fails here.
fn recognize_seek(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.seek");
    consume_current(cursor)?;
    cursor.enter("effect.seek.cards");
    let phrase = recognize_object_noun_phrase(
        cursor,
        ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card]),
    )?;
    let quantity = match &phrase.determiner {
        Some(ObjectDeterminer::Chosen {
            quantity: ChosenObjectQuantity::Exactly(count),
            another: false,
        }) => count.clone(),
        _ => return Err(cursor.fail("a number of sought cards (`a`, `N`, `X`)")),
    };
    cursor.require(
        !phrase.exclude_source && phrase.domain == Some(ObjectKind::Card),
        "a card query without a source exclusion",
    )?;
    cursor.require(
        phrase.query.relations().is_empty(),
        "no player relation on the sought cards (they are in the seeking player's library)",
    )?;
    cursor.enter("effect.seek.source");
    cursor.require(
        !word_at(cursor, 0, "from"),
        "the seeking player's whole library (a narrower source is another selection)",
    )?;
    Ok(LocalEffectNode::CardAction(CardActionNode::Move {
        cards: CardOperandNode::HiddenChoice(HiddenCardChoiceNode {
            quantity: CardSelectionQuantityNode::Exactly(quantity),
            predicate: phrase.query.predicate().clone(),
            source: HiddenCardSourceNode::Zone {
                zone: CardZoneName::Library,
                owner: CardZoneOwnerNode::Player(LocalPlayerReference::Controller),
            },
            random: true,
        }),
        destination: seeking_player_hand(),
    }))
}

#[cfg(test)]
#[path = "digital_card_action_tests.rs"]
mod tests;
