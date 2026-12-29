//! Companion (CR 702.139a): a keyword that functions outside the game and
//! grants the companion special action (CR 116.2g) when its condition is
//! fulfilled by the starting deck (CR 702.139b).
//!
//! ```text
//! Companion := "companion" "—" CONDITION "." [ "(" REMINDER ")" ]
//! CONDITION := "each" CARD-QUERY DECK RELATIVE-PREDICATE
//!            | "each" CARD-QUERY DECK "has" "a" "different" "name"
//!            | "no" CARD-QUERY DECK RELATIVE-PREDICATE
//!            | "your" "starting" "deck" "contains" "only" CARD-QUERY
//!            | "your" "starting" "deck" "contains" "at" "least" N "cards"
//!              "more" "than" "the" "minimum" "deck" "size"
//! DECK      := "in" "your" "starting" "deck"
//! REMINDER  := "if" "this" "card" "is" "your" "chosen" "companion" ","
//!              "you" "may" "put" "it" "into" "your" "hand" "from" "outside"
//!              "the" "game" "for" MANA-COST "as" "a" "sorcery" "."
//! ```
//!
//! `CARD-QUERY` is the shared object query and `RELATIVE-PREDICATE` the
//! shared verb phrase of a relative clause (`has an odd mana value`, `is a
//! Cat or Beast card`): the condition composes them and owns no predicate of
//! its own. A predicate they cannot read fails in their own states.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ManaCostNode, NumericAtom, ObjectKind, ObjectPredicate, recognize_mana_cost,
    recognize_numeric_atom, recognize_object_query, recognize_relative_predicate,
};

/// What the starting deck must fulfill (CR 702.139a-b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CompanionCondition {
    /// Every starting-deck card matching `scope` (every card when `None`)
    /// satisfies `requirement`.
    EveryStartingDeckCard {
        scope: Option<ObjectPredicate>,
        requirement: ObjectPredicate,
    },
    /// The deck has at least this many cards more than the minimum size.
    MinimumDeckSizeExtra(i64),
    /// No two starting-deck cards matching `scope` have the same name
    /// (`each nonland card in your starting deck has a different name`): a
    /// relation among the deck's cards, not a predicate of one card.
    DistinctNames { scope: ObjectPredicate },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CompanionKeywordNode {
    pub condition: CompanionCondition,
    /// The reminder's printed cost; `None` without a reminder, where the
    /// special action's cost is {3} (CR 116.2g).
    pub acquisition: Option<ManaCostNode>,
}

fn at_word(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_words(cursor: &mut OracleTokenCursor<'_>, words: &[&str]) -> MachineResult<()> {
    for word in words {
        cursor.require(at_word(cursor, 0, word), "the companion condition wording")?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    Ok(())
}

pub(in crate::oracle::canonical) fn companion_keyword_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    at_word(cursor, 0, "companion") && cursor.peek_ahead(1) == Some("\u{2014}")
}

/// The offset of `in your starting deck` after the cursor, before the end of
/// the sentence.
fn starting_deck_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| *raw != ".")
        .find(|(offset, _)| {
            at_word(cursor, *offset, "in")
                && at_word(cursor, offset + 1, "your")
                && at_word(cursor, offset + 2, "starting")
                && at_word(cursor, offset + 3, "deck")
        })
        .map(|(offset, _)| offset)
}

fn sentence_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .find(|(_, raw)| *raw == ".")
        .map(|(offset, _)| cursor.position() + offset)
}

/// A card query without a player relation: the starting deck is the only
/// population it ranges over (CR 702.139b).
fn recognize_card_query(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
) -> MachineResult<ObjectPredicate> {
    let query = cursor.bounded(end, recognize_object_query)?;
    cursor.require(
        query.controller.is_none()
            && !query.exclude_source
            && query.predicate.has_explicit_domain(ObjectKind::Card)
            && query.predicate.supports_domain(ObjectKind::Card),
        "a card query of the starting deck without a player relation",
    )?;
    Ok(query.predicate)
}

fn recognize_condition(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<CompanionCondition> {
    let end = sentence_end(cursor).ok_or_else(|| cursor.fail("a companion condition sentence"))?;
    if at_word(cursor, 0, "each") || at_word(cursor, 0, "no") {
        cursor.enter("keyword.companion.condition.each-card");
        let negated = at_word(cursor, 0, "no");
        cursor.advance_to(cursor.position() + 1)?;
        let deck = starting_deck_offset(cursor)
            .ok_or_else(|| cursor.fail("`in your starting deck` after the card query"))?;
        let scope = recognize_card_query(cursor, cursor.position() + deck)?;
        consume_words(cursor, &["in", "your", "starting", "deck"])?;
        // `has a different name`: different from every other member of the
        // same deck population (CR 702.139a), the deck-wide distinctness
        // relation rather than a characteristic of one card.
        if !negated
            && ["has", "a", "different", "name"]
                .iter()
                .enumerate()
                .all(|(offset, word)| at_word(cursor, offset, word))
            && cursor.position() + 4 == end
        {
            cursor.enter("keyword.companion.condition.distinct-names");
            consume_words(cursor, &["has", "a", "different", "name"])?;
            return Ok(CompanionCondition::DistinctNames { scope });
        }
        cursor.enter("keyword.companion.condition.requirement");
        let requirement = cursor.bounded(end, recognize_relative_predicate)?;
        let requirement = if negated {
            ObjectPredicate::Not(Box::new(requirement))
        } else {
            requirement
        };
        return Ok(CompanionCondition::EveryStartingDeckCard {
            scope: Some(scope),
            requirement,
        });
    }
    cursor.enter("keyword.companion.condition.deck");
    consume_words(cursor, &["your", "starting", "deck", "contains"])?;
    if at_word(cursor, 0, "only") {
        cursor.enter("keyword.companion.condition.only");
        consume_words(cursor, &["only"])?;
        let requirement = recognize_card_query(cursor, end)?;
        return Ok(CompanionCondition::EveryStartingDeckCard {
            scope: None,
            requirement,
        });
    }
    cursor.enter("keyword.companion.condition.deck-size");
    consume_words(cursor, &["at", "least"])?;
    let extra = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(count) if count > 0 => count,
        _ => return Err(cursor.fail("a fixed number of extra cards")),
    };
    consume_words(
        cursor,
        &["cards", "more", "than", "the", "minimum", "deck", "size"],
    )?;
    Ok(CompanionCondition::MinimumDeckSizeExtra(extra))
}

/// Reads the whole companion line, including its optional reminder.
pub(in crate::oracle::canonical) fn recognize_companion_keyword(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CompanionKeywordNode> {
    cursor.enter("keyword.companion.name");
    cursor.require(companion_keyword_starts(cursor), "`Companion —`")?;
    cursor.advance_to(cursor.position() + 2)?;
    let condition = recognize_condition(cursor)?;
    cursor.enter("keyword.companion.condition.end");
    cursor.consume(".")?;
    let acquisition = if cursor.peek() == Some("(") {
        cursor.enter("keyword.companion.reminder");
        consume_words(
            cursor,
            &[
                "(",
                "if",
                "this",
                "card",
                "is",
                "your",
                "chosen",
                "companion",
                ",",
                "you",
                "may",
                "put",
                "it",
                "into",
                "your",
                "hand",
                "from",
                "outside",
                "the",
                "game",
                "for",
            ],
        )?;
        let cost = recognize_mana_cost(cursor)?;
        cursor.enter("keyword.companion.reminder.timing");
        consume_words(cursor, &["as", "a", "sorcery", ".", ")"])?;
        Some(cost)
    } else {
        None
    };
    cursor.enter("keyword.companion.complete");
    cursor.finish()?;
    Ok(CompanionKeywordNode {
        condition,
        acquisition,
    })
}
