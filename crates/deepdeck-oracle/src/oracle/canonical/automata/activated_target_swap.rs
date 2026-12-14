//! A targeted swap between a permanent and a card of its controller's
//! graveyard (CR 115.1, 608.2b, 701.21a):
//!
//! ```text
//! Swap    := Costs ":" "choose" "target" KIND "a" "player" "controls"
//!            "and" "target" KIND' "card" "in" "that" "player's" "graveyard" "."
//!            "if" "both" "targets" "are" "still" "legal" "as" "this"
//!            "ability" "resolves" ","
//!            "that" "player" "simultaneously" "sacrifices" "the" KIND
//!            "and" "returns" "the" KIND' "card" "to" "the" "battlefield" "."
//! ```
//!
//! `KIND` and `KIND'` are read by the shared search-card selector; the
//! definite restatements (`the artifact`, `the artifact card`) must repeat
//! them word for word, so each names its own declared target. `that player`
//! is the controller of the permanent target, the only player the text
//! introduces (`a player controls`).
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ActivationCostSequenceNode, ObjectPredicate, recognize_activation_cost_sequence,
    recognize_search_card_selector,
};
use crate::oracle::syntax::recognize_oracle_entities;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActivatedTargetSwapNode {
    pub costs: ActivationCostSequenceNode,
    /// The permanent its controller sacrifices.
    pub permanent: ObjectPredicate,
    /// The card of that player's graveyard returned to the battlefield.
    pub card: ObjectPredicate,
}

const MAX_KIND_WORDS: usize = 4;

fn at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// The words of a card kind up to (not including) one of `stops`.
fn kind_words(cursor: &mut OracleTokenCursor<'_>, stops: &[&str]) -> MachineResult<Vec<String>> {
    let mut words = Vec::new();
    while let Some(raw) = cursor.peek().map(str::to_string) {
        if stops.iter().any(|stop| raw.eq_ignore_ascii_case(stop)) {
            break;
        }
        cursor.require(
            words.len() < MAX_KIND_WORDS && !matches!(raw.as_str(), "." | "," | ":"),
            "a short card kind",
        )?;
        cursor.consume(&raw)?;
        words.push(raw.to_ascii_lowercase());
    }
    cursor.require(!words.is_empty(), "a card kind")?;
    Ok(words)
}

/// The predicate of `WORDS card`, read by the shared search-card selector.
fn kind_predicate(
    cursor: &OracleTokenCursor<'_>,
    words: &[String],
) -> MachineResult<ObjectPredicate> {
    let synthetic = recognize_oracle_entities(&format!("{} card", words.join(" ")));
    let mut kind = OracleTokenCursor::new("activation.target-swap.kind", &synthetic);
    let predicate = recognize_search_card_selector(&mut kind, false)
        .and_then(|predicate| kind.finish().map(|()| predicate))
        .map_err(|child| cursor.fail(&format!("a card kind ({})", child.expected)))?;
    Ok(predicate)
}

/// The definite restatement `the WORDS` of a declared kind.
fn restated(cursor: &mut OracleTokenCursor<'_>, words: &[String]) -> MachineResult<()> {
    cursor.consume("the")?;
    for word in words {
        cursor.consume(word)?;
    }
    Ok(())
}

/// Claims `COSTS: Choose target ... simultaneously ...`.
pub(in crate::oracle::canonical) fn activated_target_swap_starts(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> bool {
    let Some(separator) = tokens.iter().position(|token| token.raw == ":") else {
        return false;
    };
    let word = |index: usize, expected: &str| {
        tokens
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    word(separator + 1, "choose")
        && word(separator + 2, "target")
        && tokens
            .iter()
            .skip(separator)
            .any(|token| token.raw.eq_ignore_ascii_case("simultaneously"))
}

pub(in crate::oracle::canonical) fn recognize_activated_target_swap(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ActivatedTargetSwapNode> {
    cursor.enter("activation.target-swap.costs");
    let costs = recognize_activation_cost_sequence(cursor)?;
    cursor.consume(":")?;
    cursor.enter("activation.target-swap.permanent");
    cursor.consume_phrase(&["choose", "target"])?;
    let permanent_words = kind_words(cursor, &["a", "and"])?;
    let permanent = kind_predicate(cursor, &permanent_words)?;
    cursor.enter("activation.target-swap.controller");
    cursor.consume_phrase(&["a", "player", "controls"])?;
    cursor.enter("activation.target-swap.card");
    cursor.consume_phrase(&["and", "target"])?;
    let card_words = kind_words(cursor, &["card"])?;
    let card = kind_predicate(cursor, &card_words)?;
    cursor.consume_phrase(&["card", "in", "that", "player's", "graveyard", "."])?;
    cursor.enter("activation.target-swap.condition");
    cursor.consume_phrase(&[
        "if", "both", "targets", "are", "still", "legal", "as", "this", "ability", "resolves", ",",
    ])?;
    cursor.enter("activation.target-swap.performer");
    cursor.consume_phrase(&["that", "player", "simultaneously", "sacrifices"])?;
    cursor.enter("activation.target-swap.sacrificed");
    restated(cursor, &permanent_words)?;
    cursor.enter("activation.target-swap.returned");
    cursor.consume_phrase(&["and", "returns"])?;
    restated(cursor, &card_words)?;
    cursor.require(at(cursor, 0, "card"), "the restated card noun")?;
    cursor.consume_phrase(&["card", "to", "the", "battlefield", "."])?;
    cursor.enter("activation.target-swap.complete");
    cursor.finish()?;
    Ok(ActivatedTargetSwapNode {
        costs,
        permanent,
        card,
    })
}
