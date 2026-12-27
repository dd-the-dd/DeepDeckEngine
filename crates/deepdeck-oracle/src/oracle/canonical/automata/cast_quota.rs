//! Atomic turn quotas compose a player population, amount and spell query.
use super::super::{MachineFailure, OracleTokenCursor};
use super::{
    NumericExpression, PlayerSetReferenceNode, SpellCastQueryNode, recognize_numeric_expression,
    recognize_player_set_reference, recognize_spell_cast_collection,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastQuotaNode {
    pub players: PlayerSetReferenceNode,
    pub maximum: NumericExpression,
    pub spells: SpellCastQueryNode,
}

pub(in crate::oracle::canonical) enum CastQuotaRecognition {
    Parsed(CastQuotaNode),
    NotClaimed,
    UnsupportedEnvelope(MachineFailure),
    Failed(MachineFailure),
}

#[derive(Clone, Copy)]
enum State {
    Players,
    Prohibition,
    Action,
    More,
    Comparison,
    Maximum,
    Spells,
    Period,
    Turn,
    Terminator,
    Complete,
}
#[derive(Default)]
struct Frame {
    players: Option<PlayerSetReferenceNode>,
    maximum: Option<NumericExpression>,
    spells: Option<SpellCastQueryNode>,
    committed: bool,
}

/// `each player who has cast` at the cursor: the history-relative form of
/// a quota. Pure lookahead.
fn additional_cast_quota_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["each", "player", "who", "has", "cast"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// The offset of the first `word` after the cursor, before the sentence end.
fn offset_of(cursor: &OracleTokenCursor<'_>, word: &str) -> Option<usize> {
    (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| *raw != ".")
        .find(|(_, raw)| raw.eq_ignore_ascii_case(word))
        .map(|(offset, _)| offset)
}

/// One spell noun phrase without a caster relation, read up to `end`.
fn bounded_spell_query(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
) -> Result<SpellCastQueryNode, MachineFailure> {
    let query = cursor.bounded(end, |cursor| {
        super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
            .into_spell_cast_query(cursor)
    })?;
    cursor.require(
        query.caster.is_none(),
        "a spell noun without a caster relation; the quota owns its players",
    )?;
    Ok(query)
}

/// `Each player who has cast a SPELL this turn can't cast additional
/// SPELLS.` (CR 101.2, 601.2i): once a player's cast history holds one
/// matching spell this turn, another matching spell is prohibited, which is
/// the quota of one matching spell each turn. The two spell queries must be
/// the same set; a different history filter is another rule and fails.
fn recognize_additional_cast_quota(
    cursor: &mut OracleTokenCursor<'_>,
) -> Result<CastQuotaNode, MachineFailure> {
    cursor.enter("static.cast-quota.history-players");
    cursor.consume_phrase(&["each", "player", "who", "has", "cast"])?;
    cursor.enter("static.cast-quota.history-spell");
    let article = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
        .ok_or_else(|| cursor.fail("`a` or `an` before the cast spell"))?
        .to_owned();
    cursor.consume(&article)?;
    let period = offset_of(cursor, "this")
        .ok_or_else(|| cursor.fail("`this turn` after the cast spell"))?;
    let history = bounded_spell_query(cursor, cursor.position() + period)?;
    cursor.enter("static.cast-quota.history-period");
    cursor.consume_phrase(&["this", "turn"])?;
    cursor.enter("static.cast-quota.prohibition");
    let word = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("cannot"))
        .ok_or_else(|| cursor.fail("can't or cannot"))?
        .to_owned();
    cursor.consume(&word)?;
    cursor.enter("static.cast-quota.action");
    cursor.consume_phrase(&["cast", "additional"])?;
    cursor.enter("static.cast-quota.spells");
    let end = (0..)
        .map_while(|offset| cursor.peek_ahead(offset))
        .position(|raw| raw == ".")
        .ok_or_else(|| cursor.fail("a terminated sentence"))?;
    let spells = bounded_spell_query(cursor, cursor.position() + end)?;
    cursor.enter("static.cast-quota.history-matches");
    cursor.require(
        history.predicate == spells.predicate,
        "the same spell set in the cast history and the prohibition",
    )?;
    cursor.enter("static.cast-quota.terminator");
    cursor.consume(".")?;
    Ok(CastQuotaNode {
        players: PlayerSetReferenceNode::EachPlayer,
        maximum: NumericExpression::Atom(super::NumericAtom::Integer(1)),
        spells,
    })
}

pub(in crate::oracle::canonical) fn try_recognize_cast_quota(
    cursor: &mut OracleTokenCursor<'_>,
) -> CastQuotaRecognition {
    if additional_cast_quota_starts(cursor) {
        let checkpoint = cursor.checkpoint();
        return match recognize_additional_cast_quota(cursor) {
            Ok(node) if cursor.peek().is_none() => CastQuotaRecognition::Parsed(node),
            Ok(_) => {
                let failure =
                    cursor.fail("one complete atomic cast quota without a later sentence");
                cursor.rollback(checkpoint);
                CastQuotaRecognition::UnsupportedEnvelope(failure)
            }
            Err(failure) => CastQuotaRecognition::Failed(failure),
        };
    }
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each") || raw.eq_ignore_ascii_case("your"))
    {
        return CastQuotaRecognition::NotClaimed;
    }
    let checkpoint = cursor.checkpoint();
    let mut state = State::Players;
    let mut memory = Frame::default();
    let result: Result<CastQuotaNode, MachineFailure> = (|| {
        loop {
            state = match state {
                State::Players => {
                    cursor.enter("static.cast-quota.players");
                    memory.players = Some(recognize_player_set_reference(cursor)?);
                    State::Prohibition
                }
                State::Prohibition => {
                    cursor.enter("static.cast-quota.prohibition");
                    let word = cursor
                        .peek()
                        .filter(|raw| {
                            raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("cannot")
                        })
                        .ok_or_else(|| cursor.fail("can't or cannot"))?
                        .to_owned();
                    cursor.consume(&word)?;
                    State::Action
                }
                State::Action => {
                    cursor.enter("static.cast-quota.action");
                    cursor.consume("cast")?;
                    State::More
                }
                State::More => {
                    cursor.enter("static.cast-quota.maximum-operator");
                    cursor.consume("more")?;
                    memory.committed = true;
                    State::Comparison
                }
                State::Comparison => {
                    cursor.enter("static.cast-quota.comparison");
                    cursor.consume("than")?;
                    State::Maximum
                }
                State::Maximum => {
                    cursor.enter("static.cast-quota.maximum");
                    memory.maximum = Some(recognize_numeric_expression(cursor, None)?);
                    State::Spells
                }
                State::Spells => {
                    cursor.enter("static.cast-quota.spells");
                    memory.spells = Some(recognize_spell_cast_collection(cursor)?);
                    State::Period
                }
                State::Period => {
                    cursor.enter("static.cast-quota.period");
                    cursor.consume("each")?;
                    State::Turn
                }
                State::Turn => {
                    cursor.enter("static.cast-quota.turn");
                    cursor.consume("turn")?;
                    State::Terminator
                }
                State::Terminator => {
                    cursor.enter("static.cast-quota.terminator");
                    cursor.consume(".")?;
                    State::Complete
                }
                State::Complete => {
                    return Ok(CastQuotaNode {
                        players: cursor.require_value(memory.players, "a player population")?,
                        maximum: cursor
                            .require_value(memory.maximum.take(), "a maximum expression")?,
                        spells: cursor.require_value(memory.spells.take(), "a spell query")?,
                    });
                }
            }
        }
    })();
    match result {
        Ok(node) => {
            // A successful prefix is not an atomic-family claim. Conditional
            // or multi-sentence continuations belong to a broader parent.
            if cursor.peek().is_some() {
                let failure =
                    cursor.fail("one complete atomic cast quota without a later sentence");
                cursor.rollback(checkpoint);
                CastQuotaRecognition::UnsupportedEnvelope(failure)
            } else {
                CastQuotaRecognition::Parsed(node)
            }
        }
        Err(_failure) if !memory.committed => {
            cursor.rollback(checkpoint);
            CastQuotaRecognition::NotClaimed
        }
        Err(failure) if matches!(state, State::Period | State::Terminator) => {
            cursor.rollback(checkpoint);
            CastQuotaRecognition::UnsupportedEnvelope(failure)
        }
        Err(failure) => CastQuotaRecognition::Failed(failure),
    }
}

#[cfg(test)]
#[path = "cast_quota_tests.rs"]
mod tests;
