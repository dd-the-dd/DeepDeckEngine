//! The digital-only (Alchemy) card actions, read as ordinary verbs of the
//! shared effect grammar. Each one is the shared card move
//! (`CardActionNode::Move`) of a hidden card choice; no phrase here names a
//! card and no action has a primitive of its own.
//!
//! ```text
//! Conjure   := "conjure" CREATED DESTINATION
//! CREATED   := COUNT ("card" | "cards") "named" NAME
//!            | COUNT "random" ("card" | "cards") "from" SPELLBOOK
//!            | COUNT ("card" | "cards") "of" "your" "choice" "from" SPELLBOOK
//!            | COUNT ("duplicate" | "duplicates") "of" ["each" "of"] OBJECTS
//! Draft     := "draft" ("a" | "one") "card" "from" SPELLBOOK
//! Seek      := "seek" CARD-PHRASE
//! SPELLBOOK := NAME's "spellbook"            (the ability's own card)
//!            | "this" NOUN's "spellbook"     (the ability's own card)
//!            | "the" NAME ("spellbook" | "Spellbook")
//! ```
//!
//! - `conjure` creates new cards (never tokens) outside the game, owned by
//!   the conjuring player, and the shared move brings them into the
//!   destination the shared card-move destination reader names (CR 400.11:
//!   a card outside the game is no game object until an effect brings it
//!   in). A named card is identified by the card catalog; a duplicate is a
//!   new card with the copiable values of each object the shared card
//!   operand (or a permanent target list) names: no counters, no status.
//! - `draft` is a conjure from a spellbook whose card the drafting player
//!   chooses among three cards of that spellbook offered at random, into
//!   that player's hand. `a card of your choice from` offers the whole
//!   spellbook, `a random card from` chooses at random.
//! - `seek` is the hidden choice at random of the shared card noun phrase
//!   (quantity and object query) among the cards of the seeking player's
//!   library, moved into that player's hand. A library with no matching
//!   card is a legal no-op (CR 609.3).
//!
//! The created or sought cards are the move's observed collection: `that
//! card` / `it` after the action name them through the existing
//! action-result reference. A performer subject (`each player seeks ...`,
//! `its controller conjures ...`) reaches the same frames through the
//! performer's person shift, and the engine runs the primitives as that
//! player's (`effect_performer.rs`).
use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::card_catalog::{CatalogCardIdentity, ordinary_card_identity};
use crate::oracle::syntax::{NameLinkKind, NameResolutionFailure, ResolvedNameLink};

/// The longest card name read after `named` (CR 201.2), in tokens.
const MAX_CONJURED_NAME_TOKENS: usize = 20;

/// The longest name of a named spellbook (`the Three Pigs spellbook`).
const MAX_SPELLBOOK_NAME_TOKENS: usize = 6;

/// The number of spellbook cards a draft offers (the Alchemy definition of
/// `draft`: three cards of the spellbook are revealed at random).
pub(in crate::oracle::canonical) const DRAFT_OFFERED_CARDS: i64 = 3;

/// Whose spellbook an action reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellbookNode {
    /// `NAME's spellbook` / `this NOUN's spellbook`: the spellbook of the
    /// ability's own card.
    Source,
    /// `the NAME spellbook`: a spellbook named by itself, not by a card.
    Named(String),
}

/// How the created cards are selected among a spellbook's cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellbookSelection {
    /// `a random card from SPELLBOOK`: chosen at random.
    Random,
    /// `draft a card from SPELLBOOK`: the player chooses one of
    /// `DRAFT_OFFERED_CARDS` cards of the spellbook offered at random.
    Draft,
    /// `a card of your choice from SPELLBOOK`: the player chooses among
    /// every card of the spellbook.
    Chosen,
}

/// What a created card is (`HiddenCardSourceNode::Created`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CreatedCardSourceNode {
    /// `a card named NAME` (CR 201.2): the catalog's card of that exact name.
    Named(String),
    /// `a duplicate of OBJECTS`: one new card per object, with that object's
    /// copiable values (CR 707.2) and nothing else.
    Duplicate(Box<CardOperandNode>),
    /// A card of a spellbook, selected by the policy.
    Spellbook {
        book: SpellbookNode,
        selection: SpellbookSelection,
    },
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.advance_to(cursor.position() + 1)
}

/// The digital card action of `lemma` at the cursor (the verb in the base
/// form: an imperative, or a performer's predicate after the person shift).
pub(in crate::oracle::canonical) fn recognize_digital_card_action(
    cursor: &mut OracleTokenCursor<'_>,
    lemma: VerbLemma,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    match lemma {
        VerbLemma::Conjure => recognize_conjure(cursor, name_links, name_failure, context),
        VerbLemma::Seek => recognize_seek(cursor),
        VerbLemma::Draft => recognize_draft(cursor, name_links),
        _ => Err(cursor.fail("a digital card action verb (`conjure`, `draft`, `seek`)")),
    }
}

/// The verb at the cursor in the base form of `lemma`, consumed.
fn consume_verb(cursor: &mut OracleTokenCursor<'_>, lemma: VerbLemma) -> MachineResult<()> {
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| is_verb_form(raw, lemma, VerbForm::Base)),
        verb_entry(lemma).surface(VerbForm::Base),
    )?;
    consume_current(cursor)
}

/// The predicate of a card created outside the game: a card named NAME is
/// exactly that name (CR 201.2); any other created card is a card.
fn created_card_predicate(source: &CreatedCardSourceNode) -> ObjectPredicate {
    match source {
        CreatedCardSourceNode::Named(name) => {
            ObjectPredicate::Relation(ObjectRelation::Named(name.clone()))
        }
        CreatedCardSourceNode::Duplicate(_) | CreatedCardSourceNode::Spellbook { .. } => {
            ObjectPredicate::ObjectKind(ObjectKind::Card)
        }
    }
}

/// The shared move of `count` created cards into `destination`.
fn created_cards_move(
    count: NumericExpression,
    source: CreatedCardSourceNode,
    destination: CardMoveDestinationNode,
) -> LocalEffectNode {
    let random = matches!(
        source,
        CreatedCardSourceNode::Spellbook {
            selection: SpellbookSelection::Random,
            ..
        }
    );
    LocalEffectNode::CardAction(CardActionNode::Move {
        cards: CardOperandNode::HiddenChoice(HiddenCardChoiceNode {
            quantity: CardSelectionQuantityNode::Exactly(count),
            predicate: created_card_predicate(&source),
            source: HiddenCardSourceNode::Created(source),
            random,
        }),
        destination,
    })
}

/// `conjure ...`: named cards, spellbook cards or duplicates of objects.
fn recognize_conjure(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.conjure");
    consume_verb(cursor, VerbLemma::Conjure)?;
    cursor.enter("effect.conjure.count");
    let (count, singular) = recognize_created_count(cursor)?;
    let source = if word_at(cursor, 0, "duplicate") || word_at(cursor, 0, "duplicates") {
        recognize_duplicate_source(cursor, singular, name_links, name_failure, context)?
    } else if word_at(cursor, 0, "random") {
        cursor.enter("effect.conjure.random");
        consume_current(cursor)?;
        consume_card_noun(cursor, singular)?;
        cursor.enter("effect.conjure.random.source");
        // A random card of the whole card pool (`a random creature card
        // with mana value X`) is no spellbook: no catalog query is read here.
        cursor.require(
            word_at(cursor, 0, "from"),
            "`from` a spellbook (a random card of the whole card pool is not supported)",
        )?;
        consume_current(cursor)?;
        CreatedCardSourceNode::Spellbook {
            book: recognize_spellbook(cursor, name_links)?,
            selection: SpellbookSelection::Random,
        }
    } else {
        consume_card_noun(cursor, singular)?;
        if word_at(cursor, 0, "of") {
            cursor.enter("effect.conjure.chosen");
            cursor.consume_phrase(&["of", "your", "choice", "from"])?;
            CreatedCardSourceNode::Spellbook {
                book: recognize_spellbook(cursor, name_links)?,
                selection: SpellbookSelection::Chosen,
            }
        } else {
            cursor.enter("effect.conjure.named");
            cursor.consume("named")?;
            CreatedCardSourceNode::Named(recognize_conjured_card_name(cursor, name_links)?)
        }
    };
    let destination = recognize_created_destination(cursor, &count)?;
    Ok(created_cards_move(count, source, destination))
}

/// `card` after a singular count, `cards` after any other.
fn consume_card_noun(cursor: &mut OracleTokenCursor<'_>, singular: bool) -> MachineResult<()> {
    cursor.enter("effect.conjure.card-noun");
    cursor.consume(if singular { "card" } else { "cards" })
}

/// `a|an` (one card) or the shared numeric expression (`two`, `X`, `that
/// many`), and whether the noun that follows is singular.
fn recognize_created_count(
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
        "a positive number of created cards",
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
        "into" | "onto" | "and" | "or" | "at" | "with" => true,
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

/// The card name after `named` (CR 201.2) and its end token. Read in
/// order: a name link of the name resolver starting here (the current card,
/// a face, or a catalog name), the longest catalog name when the catalog is
/// available, else the written name up to its boundary; the longest wins.
/// The catalog decides the identity: a name it does not know fails here
/// (`effect.conjure.card-name.catalog-identity`). Without a catalog of
/// ordinary cards the name is kept as written; the engine resolves its
/// identity when the card is conjured and fails explicitly if it is absent.
fn recognize_conjured_card_name(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> MachineResult<String> {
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
    // The catalog's longest exact name, which may contain a coordination
    // or a destination word (`Fire and Ice`) that the written reading stops
    // at. A name never crosses a sentence boundary.
    let available = start + cursor.token_slice(start, usize::MAX).len();
    let catalog_longest = (start + 1..=(start + MAX_CONJURED_NAME_TOKENS).min(available))
        .rev()
        .filter(|end| {
            !cursor
                .token_slice(start, *end)
                .iter()
                .any(|token| matches!(token.raw.as_str(), "." | ";" | "(" | ")"))
        })
        .find_map(|end| {
            let name = written_name(cursor, start, end);
            (ordinary_card_identity(&name) == CatalogCardIdentity::Known).then_some((name, end))
        });
    let written =
        (written_end > start).then(|| (written_name(cursor, start, written_end), written_end));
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
    Ok(name)
}

/// The end of the ability's own card name written in the possessive
/// (`Razor Demon's`, `Giant Secrets's`) at the cursor: the name resolver
/// links the name and leaves the possessive suffix outside the link's span.
fn possessive_own_name_end(
    cursor: &OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> Option<usize> {
    let position = cursor.position();
    let link = name_links
        .iter()
        .chain(cursor.source_names())
        .filter(|link| {
            link.token_start == position
                && matches!(
                    link.kind,
                    NameLinkKind::CurrentCard | NameLinkKind::CurrentFace
                )
        })
        .max_by_key(|link| link.token_end)?;
    let last = cursor
        .token_slice(link.token_end.checked_sub(1)?, link.token_end)
        .first()?;
    let suffix = last.raw.to_ascii_lowercase().replace('\u{2019}', "'");
    (link.token_end > position && link.span_end < last.span_end && suffix.ends_with("'s"))
        .then_some(link.token_end)
}

/// `NAME's spellbook` (the ability's own card), `this NOUN's spellbook`, or
/// `the NAME spellbook`. Another card's spellbook fails here.
fn recognize_spellbook(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> MachineResult<SpellbookNode> {
    cursor.enter("effect.spellbook.owner");
    let book = if word_at(cursor, 0, "this")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| possessive_nominal(raw).is_some())
    {
        cursor.advance_to(cursor.position() + 2)?;
        SpellbookNode::Source
    } else if let Some(end) = possessive_own_name_end(cursor, name_links) {
        cursor.advance_to(end)?;
        SpellbookNode::Source
    } else if word_at(cursor, 0, "the") {
        let start = cursor.position() + 1;
        let end = (1..=MAX_SPELLBOOK_NAME_TOKENS)
            .find(|offset| word_at(cursor, *offset, "spellbook"))
            .map(|offset| cursor.position() + offset)
            .ok_or_else(|| cursor.fail("`the NAME spellbook`"))?;
        cursor.require(
            end > start
                && cursor
                    .token_slice(start, end)
                    .iter()
                    .all(|token| token.raw.chars().next().is_some_and(char::is_uppercase)),
            "a capitalized spellbook name",
        )?;
        let name = written_name(cursor, start, end);
        cursor.advance_to(end)?;
        SpellbookNode::Named(name)
    } else {
        return Err(cursor.fail(
            "the ability's own card's spellbook (`NAME's spellbook`, `this NOUN's spellbook`) or `the NAME spellbook`",
        ));
    };
    cursor.enter("effect.spellbook.noun");
    cursor.consume("spellbook")?;
    Ok(book)
}

/// `duplicate(s) of [each of] OBJECTS`: one new card per object with its
/// copiable values. A permanent target list (`each of up to two target
/// nontoken creatures you control`) or the shared card operand (`it`, `that
/// card`, `target creature card in your graveyard`); a missing object fails.
fn recognize_duplicate_source(
    cursor: &mut OracleTokenCursor<'_>,
    singular: bool,
    _name_links: &[ResolvedNameLink],
    _name_failure: Option<&NameResolutionFailure>,
    _context: &EffectRecognitionContext,
) -> MachineResult<CreatedCardSourceNode> {
    cursor.enter("effect.conjure.duplicate");
    cursor.consume(if singular { "duplicate" } else { "duplicates" })?;
    cursor.consume("of")?;
    let each = word_at(cursor, 0, "each") && word_at(cursor, 1, "of");
    if each {
        cursor.consume_phrase(&["each", "of"])?;
    }
    cursor.enter("effect.conjure.duplicate.object");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| !matches!(raw, "." | "," | ";" | "into" | "onto" | "on")),
        "the object a duplicate copies (`a duplicate of OBJECT`)",
    )?;
    // The target list must be the whole object phrase: `target creature
    // card in your graveyard` is a card target, never `target creature`.
    let mut trial = cursor.clone();
    if let Ok(targets) = recognize_target_list(&mut trial)
        && !targets.slots.is_empty()
        && targets
            .slots
            .iter()
            .all(|slot| selector_guarantees_permanent(&slot.selector))
        && trial
            .peek()
            .is_some_and(|raw| matches!(raw, "into" | "onto" | "on"))
    {
        *cursor = trial;
        return Ok(CreatedCardSourceNode::Duplicate(Box::new(
            CardOperandNode::PermanentTargets(targets),
        )));
    }
    cursor.require(!each, "a permanent target list after `each of`")?;
    let operand = recognize_existing_card_operand(cursor)?;
    cursor.require(
        !matches!(
            operand,
            CardOperandNode::CardCopies { .. } | CardOperandNode::HiddenChoice(_)
        ),
        "an existing object to duplicate",
    )?;
    Ok(CreatedCardSourceNode::Duplicate(Box::new(operand)))
}

/// The destination of created cards: the shared card-move destination, in
/// a zone of the creating player (`your hand`, `the battlefield`, `your
/// graveyard`, a position in `your library`). A library placement with no
/// stated position is admitted only before the sentence's own shuffle
/// (`into your library, then shuffle`): the cards are then shuffled in.
/// Several cards put at one library position are ordered by their owner,
/// the creating player (CR 401.4).
fn recognize_created_destination(
    cursor: &mut OracleTokenCursor<'_>,
    count: &NumericExpression,
) -> MachineResult<CardMoveDestinationNode> {
    cursor.enter("effect.conjure.destination");
    let mut node = match try_recognize_card_move_destination(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("`into|onto` a zone of the creating player"));
        }
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    cursor.enter("effect.conjure.destination.owner");
    cursor.require(
        node.owner == CardMoveOwnerNode::Player(LocalPlayerReference::Controller)
            && !node.origin_library,
        "a zone of the creating player (`your hand`, `the battlefield`)",
    )?;
    if node.zone == CardZoneName::Library && node.position.is_none() && !node.shuffle {
        cursor.enter("effect.conjure.destination.library-shuffle");
        cursor.require(
            sentence_shuffles_after(cursor),
            "a library position or the sentence's following shuffle (`then shuffle`)",
        )?;
        node.shuffle = true;
        node.order = Some(CollectionOrder::Random);
        // The written shuffle right after the destination is the one this
        // move already performs (CR 701.24b): it is read here, once, so the
        // sentence does not shuffle that library a second time.
        consume_immediate_shuffle(cursor)?;
    }
    if node.zone == CardZoneName::Library
        && node.position.is_some()
        && node.order.is_none()
        && *count != NumericExpression::from(1)
    {
        node.order = Some(CollectionOrder::Chosen);
    }
    Ok(node)
}

/// Whether the sentence at the cursor goes on to shuffle (`, then shuffle`,
/// `and shuffle`): the sentence's own later action, read without consuming.
fn sentence_shuffles_after(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if raw == "." || raw == ";" {
            return false;
        }
        if (raw.eq_ignore_ascii_case("then") || raw.eq_ignore_ascii_case("and"))
            && word_at(cursor, offset + 1, "shuffle")
        {
            return true;
        }
        offset += 1;
    }
    false
}

/// `, then shuffle` / `and shuffle` directly after a library destination,
/// ending the clause: the shuffle the shuffled-in placement states.
fn consume_immediate_shuffle(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let comma = usize::from(cursor.peek() == Some(","));
    let connector = cursor.peek_ahead(comma);
    if !connector
        .is_some_and(|raw| raw.eq_ignore_ascii_case("then") || raw.eq_ignore_ascii_case("and"))
        || !word_at(cursor, comma + 1, "shuffle")
        || !cursor
            .peek_ahead(comma + 2)
            .is_none_or(|raw| raw == "." || raw == ";")
    {
        return Ok(());
    }
    cursor.enter("effect.conjure.destination.shuffle");
    if comma == 1 {
        cursor.consume(",")?;
    }
    let connector = cursor.peek().expect("a checked connector").to_string();
    cursor.consume(&connector)?;
    cursor.consume("shuffle")
}

/// The hand of the acting player.
fn acting_player_hand() -> CardMoveDestinationNode {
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
        origin: None,
        until: None,
        alternatives: Vec::new(),
    }
}

/// `draft a card from SPELLBOOK`: one card of the spellbook, chosen among
/// three offered at random, put into the drafting player's hand.
fn recognize_draft(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.draft");
    consume_verb(cursor, VerbLemma::Draft)?;
    cursor.enter("effect.draft.card");
    cursor.require(
        word_at(cursor, 0, "a") || word_at(cursor, 0, "one"),
        "one drafted card (`draft a card from`)",
    )?;
    consume_current(cursor)?;
    cursor.consume_phrase(&["card", "from"])?;
    let book = recognize_spellbook(cursor, name_links)?;
    Ok(created_cards_move(
        NumericExpression::from(1),
        CreatedCardSourceNode::Spellbook {
            book,
            selection: SpellbookSelection::Draft,
        },
        acting_player_hand(),
    ))
}

/// `seek N CARD-PHRASE`: N cards matching the shared card query are put at
/// random from the seeking player's library into their hand. The quantity
/// is the phrase's own chosen count; a player relation (`you control`), a
/// source exclusion or another source (`from among the top ten cards of your
/// library`) fails here.
fn recognize_seek(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<LocalEffectNode> {
    cursor.enter("effect.seek");
    consume_verb(cursor, VerbLemma::Seek)?;
    cursor.enter("effect.seek.cards");
    // The sought cards are chosen while the seek resolves, from a library
    // where they keep their printed characteristics (CR 109.3): their
    // comparisons read what a library search's do.
    let phrase = recognize_object_noun_phrase(
        cursor,
        ObjectNounPhraseExpectation {
            context: ObjectQueryContext::CARD_RESOLUTION,
            ..ObjectNounPhraseExpectation::in_domains(&[ObjectKind::Card])
        },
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
        destination: acting_player_hand(),
    }))
}

/// The reminder a seek owns (`(To seek a card, put one at random from your
/// library into your hand.)`), when `effect` is a seek, possibly performed
/// by another player; `None` for any other effect. The reminder restates
/// the definition the seek frame already compiled and adds nothing.
pub(in crate::oracle::canonical) fn recognize_digital_card_action_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    effect: &LocalEffectNode,
) -> Option<MachineResult<()>> {
    let effect = match effect {
        LocalEffectNode::Performed(performed) => performed.effect.as_ref(),
        effect => effect,
    };
    let LocalEffectNode::CardAction(CardActionNode::Move {
        cards: CardOperandNode::HiddenChoice(choice),
        destination,
    }) = effect
    else {
        return None;
    };
    let sought = choice.random
        && matches!(
            choice.source,
            HiddenCardSourceNode::Zone {
                zone: CardZoneName::Library,
                ..
            }
        )
        && destination.zone == CardZoneName::Hand;
    sought.then(|| recognize_seek_reminder(cursor))
}

/// `(To seek a card, put one at random from your library into your hand.)`
fn recognize_seek_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("reminder.seek.open");
    cursor.consume("(")?;
    cursor.enter("reminder.seek.definiendum");
    cursor.consume_phrase(&["to", "seek", "a", "card", ","])?;
    cursor.enter("reminder.seek.definition");
    cursor.consume_phrase(&[
        "put", "one", "at", "random", "from", "your", "library", "into", "your", "hand", ".",
    ])?;
    cursor.enter("reminder.seek.close");
    cursor.consume(")")
}

/// One change a lifetime-scoped card clause states. Each payload is the
/// node of the shared predicate frame that reads the same verb after a
/// permanent subject; the card subject is this frame's own, so the payload
/// keeps no subject (`()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PerpetualCardChangeNode {
    /// `get(s) +N/+N [and gain(s) ...]` (layer 7c).
    Stats(TemporaryPowerToughnessNode<()>),
    /// `gain(s) KEYWORDS|"ABILITY"` (layer 6).
    Grant(TemporaryKeywordGrantNode<()>),
    /// `become(s) TYPES`, `has base power and toughness N/N`, `loses ...`
    /// (layers 4-7b).
    Characteristics(BecomeTypesNode<()>),
    /// `incorporate(s) MANA` (Alchemy): the mana symbols are added to the
    /// card's mana cost, which also changes its color and mana value.
    Incorporate(ManaCostNode),
}

/// `CARDS perpetually CHANGE {(","|"and"|", and") [perpetually] CHANGE}`:
/// changes of cards in any zone with the card-identity lifetime the
/// adverb states (`duration.rs`). The cards are the shared card operand
/// (a chosen, sought, conjured or declared card, or every matching card of
/// named zones); the changes are fixed per card when the effect begins
/// (CR 611.2c) and follow each card across zone changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PerpetualCardChangeSetNode {
    pub cards: CardOperandNode,
    pub changes: Vec<PerpetualCardChangeNode>,
    pub lifetime: EffectDurationNode,
}

/// The outcome of the card-subject lifetime frame: it claims a clause only
/// once a card subject and a lifetime adverb are read; after that commit
/// point every failure is the frame's own.
pub(in crate::oracle::canonical) enum PerpetualCardChangeAttempt {
    NotClaimed,
    Recognized(PerpetualCardChangeSetNode),
    FailedCommitted(super::super::MachineFailure),
}

/// The surfaces of the `incorporate` verb in either finite number. The
/// verb lexicon has no entry for this digital-only verb yet; the frame reads
/// it only in the predicate slot after a lifetime adverb.
fn incorporate_verb_at(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "incorporates") || word_at(cursor, 0, "incorporate")
}

/// Whether a predicate this frame reads stands at the cursor.
fn perpetual_predicate_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    lifetime_predicate_starts(cursor) || incorporate_verb_at(cursor)
}

/// `CARD-QUERY cards in|from ZONES`: a bare plural card noun phrase with a
/// zone denotes every matching card of those zones, the same collection as
/// with the universal determiner (`all`). It is read by the shared zone
/// collection over a view of the tokens with that determiner written; the
/// view's tokens after the inserted determiner keep their order, so the end
/// position maps back by one. `None` consumes nothing.
fn read_bare_plural_zone_cards(cursor: &mut OracleTokenCursor<'_>) -> Option<CardOperandNode> {
    let start = cursor.position();
    let first = cursor.peek_token()?.clone();
    if [
        "all", "each", "a", "an", "the", "target", "that", "those", "it", "they",
    ]
    .iter()
    .any(|word| first.raw.eq_ignore_ascii_case(word))
    {
        return None;
    }
    let mut view = cursor.token_slice(0, start).to_vec();
    let mut determiner = first.clone();
    determiner.raw = "all".to_string();
    determiner.span_end = determiner.span_start;
    view.push(determiner);
    view.extend(cursor.token_slice(start, usize::MAX).iter().cloned());
    let mut trial = cursor.with_tokens(&view);
    match try_recognize_card_zone_collection(&mut trial) {
        CollectionOperandAttempt::Recognized(fragment) if fragment.node.quantity.is_none() => {
            let end = fragment.end_position.checked_sub(1)?;
            cursor.enter("perpetual-card-change.cards.bare-plural-zone");
            cursor.advance_to(end).ok()?;
            Some(CardOperandNode::ZoneCollection(fragment.node))
        }
        _ => None,
    }
}

/// Reads one change after its verb position. The shared stat, grant and
/// characteristic frames read the predicate with the lifetime as their
/// supplied duration; the subject they would read is already this frame's.
fn read_perpetual_card_change(
    cursor: &mut OracleTokenCursor<'_>,
    lifetime: &EffectDurationNode,
) -> MachineResult<PerpetualCardChangeNode> {
    cursor.enter("perpetual-card-change.predicate");
    if incorporate_verb_at(cursor) {
        cursor.enter("perpetual-card-change.incorporate");
        consume_current(cursor)?;
        let cost = recognize_mana_cost(cursor)?;
        cursor.enter("perpetual-card-change.incorporate.fixed");
        cursor.require(
            cost.fixed_runtime_mana_value().is_ok(),
            "fixed whole mana symbols to incorporate into the mana cost",
        )?;
        return Ok(PerpetualCardChangeNode::Incorporate(cost));
    }
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a perpetual change verb"))?
        .to_string();
    let singular = [
        VerbLemma::Get,
        VerbLemma::Gain,
        VerbLemma::Become,
        VerbLemma::Lose,
        VerbLemma::Have,
    ]
    .iter()
    .any(|lemma| is_verb_form(&raw, *lemma, VerbForm::ThirdPersonSingular));
    let (agreement, number) = if singular {
        (
            VerbAgreement::ThirdPersonSingular,
            TypeChangeNumber::Singular,
        )
    } else {
        (VerbAgreement::Base, TypeChangeNumber::Plural)
    };
    let get = is_verb_form(&raw, VerbLemma::Get, agreement.form());
    if get || super::temporary_power_toughness::granted_stats_coordination_starts(cursor) {
        let fragment =
            super::temporary_power_toughness::recognize_temporary_power_toughness_subject(
                cursor,
                |_| Ok(()),
                Some(lifetime),
            )?;
        cursor.require(
            fragment.node.alternative.is_none(),
            "one stat change of a card (a choice of two is unsupported)",
        )?;
        return Ok(PerpetualCardChangeNode::Stats(fragment.node));
    }
    if super::become_types::characteristic_change_verb_starts(cursor, agreement, number) {
        let fragment = super::become_types::recognize_become_types_subject(
            cursor,
            |_| Ok(()),
            |cursor| Err(cursor.fail("no copy effect on a card outside the battlefield")),
            Some(lifetime),
            agreement,
            number,
        )?;
        return Ok(PerpetualCardChangeNode::Characteristics(fragment.node));
    }
    if is_verb_form(&raw, VerbLemma::Gain, agreement.form())
        || is_verb_form(&raw, VerbLemma::Have, agreement.form())
    {
        let grant = super::keyword_grant::recognize_temporary_keyword_grant_subject(
            cursor,
            |_| Ok(()),
            false,
            Some(lifetime),
        )?;
        return Ok(PerpetualCardChangeNode::Grant(grant));
    }
    Err(cursor.fail(
        "a change a lifetime scopes: `gets`, `gains`, `becomes`, `has`, `loses` or `incorporates`",
    ))
}

/// The coordinator before a further change of the same cards (`and`, `,`,
/// `, and`), with the lifetime adverb optionally restated before its verb.
/// Consumes it only when a change verb follows; anything else (`and target
/// creature ...`, the sentence end) stays with the sequence.
fn consume_change_coordinator(
    cursor: &mut OracleTokenCursor<'_>,
    lifetime: &EffectDurationNode,
) -> MachineResult<bool> {
    let mut trial = cursor.clone();
    let mut coordinated = false;
    if word_at(&trial, 0, ",") {
        consume_current(&mut trial)?;
        coordinated = true;
    }
    if word_at(&trial, 0, "and") {
        consume_current(&mut trial)?;
        coordinated = true;
    }
    if !coordinated {
        return Ok(false);
    }
    if lifetime_adverb_starts(&trial) {
        recognize_lifetime_adverb(&mut trial, Some(lifetime))?;
    }
    if !perpetual_predicate_starts(&trial) {
        return Ok(false);
    }
    *cursor = trial;
    Ok(true)
}

/// Reads `CARDS perpetually CHANGE ...` (see `PerpetualCardChangeSetNode`).
/// `read_cards` is the caller's shared card operand; a bare plural zone
/// collection is read when it makes no claim. `supplied_duration` is a
/// sentence-level window, which a lifetime adverb never joins.
pub(in crate::oracle::canonical) fn try_recognize_perpetual_card_change(
    cursor: &mut OracleTokenCursor<'_>,
    supplied_duration: Option<&EffectDurationNode>,
    read_cards: impl FnOnce(&mut OracleTokenCursor<'_>) -> MachineResult<CardOperandNode>,
) -> PerpetualCardChangeAttempt {
    // Only a sentence that states a lifetime adverb can be this frame's.
    let adverb_ahead = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| *raw != "." && *raw != ";")
        .any(|(offset, _)| lifetime_adverb_at(cursor, offset).is_some());
    if !adverb_ahead {
        return PerpetualCardChangeAttempt::NotClaimed;
    }
    let mut trial = cursor.clone();
    trial.enter("perpetual-card-change.cards");
    let mut operand = trial.clone();
    let cards = match read_cards(&mut operand) {
        Ok(cards) if lifetime_adverb_starts(&operand) => {
            trial = operand;
            cards
        }
        _ => match read_bare_plural_zone_cards(&mut trial) {
            Some(cards) if lifetime_adverb_starts(&trial) => cards,
            _ => return PerpetualCardChangeAttempt::NotClaimed,
        },
    };
    // Committed: a card subject and a lifetime adverb are read.
    match finish_perpetual_card_change(&mut trial, supplied_duration, cards) {
        Ok(node) => {
            *cursor = trial;
            PerpetualCardChangeAttempt::Recognized(node)
        }
        Err(failure) => PerpetualCardChangeAttempt::FailedCommitted(failure),
    }
}

fn finish_perpetual_card_change(
    cursor: &mut OracleTokenCursor<'_>,
    supplied_duration: Option<&EffectDurationNode>,
    cards: CardOperandNode,
) -> MachineResult<PerpetualCardChangeSetNode> {
    cursor.enter("perpetual-card-change.lifetime");
    cursor.require(
        supplied_duration.is_none(),
        "no lifetime adverb under a sentence-level duration",
    )?;
    let lifetime = recognize_lifetime_adverb(cursor, None)?;
    let mut changes = Vec::new();
    loop {
        changes.push(read_perpetual_card_change(cursor, &lifetime)?);
        cursor.enter("perpetual-card-change.coordinator");
        if !consume_change_coordinator(cursor, &lifetime)? {
            break;
        }
    }
    cursor.enter("perpetual-card-change.complete");
    Ok(PerpetualCardChangeSetNode {
        cards,
        changes,
        lifetime,
    })
}
