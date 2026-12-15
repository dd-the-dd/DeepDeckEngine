//! Numeric facts about the ability controller's game state, as a shared
//! numeric child (for example a postposed `where X is` definition).
//!
//! ```text
//! PlayerFact := "the" "amount" "of" "life" LifeClause[past, gapped amount]
//!             | "your" "life" "total"
//!             | "your" "starting" "life" "total"
//! ```
//!
//! `the amount of life you gained this turn` is the relative clause of the
//! shared life clause whose amount slot the head noun fills.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ClauseAction, ClauseAmountPolicy, ClauseFrame, ClauseModality, ClauseSubject,
    ClauseSubjectPolicy, ClauseTense, EventActorScope, LIFE_LEMMAS, LocalPlayerReference,
    NumericExpression, PlayerNumericFact, TargetPlayerLifeAction, clause_starts, recognize_clause,
};
use super::{ClauseArguments, Voice};

const AMOUNT_OF_LIFE: &[&str] = &["the", "amount", "of", "life"];
const LIFE_TOTAL: &[&str] = &["your", "life", "total"];
/// CR 103.4: the life total a player began the game with.
const STARTING_LIFE_TOTAL: &[&str] = &["your", "starting", "life", "total"];
/// `half your life`: a player's life is their life total (CR 119.1).
const LIFE: &[&str] = &["your", "life"];
/// CR 702.179: the player's speed.
const SPEED: &[&str] = &["your", "speed"];

fn phrase_starts(cursor: &OracleTokenCursor<'_>, phrase: &[&str]) -> bool {
    phrase.iter().enumerate().all(|(i, word)| {
        cursor
            .peek_ahead(i)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

fn relative_life_frame() -> ClauseFrame<'static> {
    ClauseFrame {
        subject: ClauseSubjectPolicy::PlayerScope,
        modality: ClauseModality::Indicative,
        tense: ClauseTense::PastThisTurn,
        voice: Voice::Active,
        arguments: vec![ClauseArguments::Life(ClauseAmountPolicy::Gapped)],
        lemmas: LIFE_LEMMAS,
    }
}

fn amount_of_life_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !phrase_starts(cursor, AMOUNT_OF_LIFE) {
        return false;
    }
    let mut relative = cursor.clone();
    relative
        .advance_to(relative.position() + AMOUNT_OF_LIFE.len())
        .is_ok()
        && clause_starts(&relative, &relative_life_frame())
}

pub(in crate::oracle::canonical) fn player_numeric_fact_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    amount_of_life_starts(cursor)
        || phrase_starts(cursor, LIFE)
        || phrase_starts(cursor, STARTING_LIFE_TOTAL)
        || phrase_starts(cursor, SPEED)
}

pub(in crate::oracle::canonical) fn recognize_player_numeric_fact(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.player-fact.start");
    let fact = if phrase_starts(cursor, AMOUNT_OF_LIFE) {
        cursor.consume_phrase(AMOUNT_OF_LIFE)?;
        cursor.enter("numeric.player-fact.relative-life-clause");
        let clause = recognize_clause(cursor, &relative_life_frame())
            .into_result()?
            .ok_or_else(|| cursor.fail("a past life clause after `the amount of life`"))?;
        let ClauseAction::LifeTotalChange { direction, .. } = clause.action else {
            return Err(cursor.fail("a life-total change"));
        };
        cursor.require(
            clause.subject
                == ClauseSubject::Scope {
                    actor: EventActorScope::Controller,
                    one_or_more: false,
                }
                && direction == TargetPlayerLifeAction::Gain,
            "a recorded life amount (`the amount of life you gained this turn`)",
        )?;
        PlayerNumericFact::LifeGainedThisTurn
    } else if phrase_starts(cursor, STARTING_LIFE_TOTAL) {
        cursor.consume_phrase(STARTING_LIFE_TOTAL)?;
        PlayerNumericFact::StartingLifeTotal
    } else if phrase_starts(cursor, LIFE_TOTAL) {
        cursor.consume_phrase(LIFE_TOTAL)?;
        PlayerNumericFact::LifeTotal
    } else if phrase_starts(cursor, SPEED) {
        cursor.consume_phrase(SPEED)?;
        PlayerNumericFact::Speed
    } else {
        cursor.consume_phrase(LIFE)?;
        PlayerNumericFact::LifeTotal
    };
    cursor.enter("numeric.player-fact.complete");
    Ok(NumericExpression::PlayerFact {
        player: LocalPlayerReference::Controller,
        fact,
    })
}

/// CR 700.8: a player's party is up to one each of Cleric, Rogue, Warrior
/// and Wizard among the creatures they control, chosen as large as possible.
/// `creature(s) in your party` is therefore a countable of the shared
/// `for each` / `the number of` child that denotes the party size, a player
/// fact, not a zone collection.
///
/// ```text
/// PartyCountable := ("creature" | "creatures") "in" "your" "party"
/// ```
pub(in crate::oracle::canonical) fn party_countable_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("creature") || raw.eq_ignore_ascii_case("creatures")
    }) && ["in", "your", "party"].iter().enumerate().all(|(i, word)| {
        cursor
            .peek_ahead(1 + i)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

pub(in crate::oracle::canonical) fn recognize_party_countable(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.party.noun");
    let noun = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        noun.eq_ignore_ascii_case("creature") || noun.eq_ignore_ascii_case("creatures"),
        "`creature` or `creatures` before `in your party`",
    )?;
    cursor.consume(&noun)?;
    cursor.enter("numeric.party.holder");
    cursor.consume_phrase(&["in", "your", "party"])?;
    Ok(NumericExpression::PlayerFact {
        player: LocalPlayerReference::Controller,
        fact: PlayerNumericFact::PartySize,
    })
}

/// The party reminder (CR 700.8), read only by an owner whose amount is the
/// party size. It restates the definition and has no rules meaning.
pub(in crate::oracle::canonical) const PARTY_REMINDER: &[&str] = &[
    "(", "your", "party", "consists", "of", "up", "to", "one", "each", "of", "cleric", ",",
    "rogue", ",", "warrior", ",", "and", "wizard", ".", ")",
];
