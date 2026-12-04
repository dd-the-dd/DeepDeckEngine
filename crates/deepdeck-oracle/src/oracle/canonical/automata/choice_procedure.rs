//! Player choice procedures: a vote among named options (CR 701.38) and the
//! turn-order frame that names the first voter (`Starting with you, ...`).
//!
//! A vote is the action of a player population (`each player [secretly]
//! votes for OPTION or OPTION`): each voter chooses one written option in
//! turn order, and the program binds the tally of every option under one
//! definite binding (`VOTE_BINDING`). Later sentences read that tally through
//! three independent numeric quantities (`VoteQuantity`): the votes of one
//! option (`for each death vote`, `the number of profit votes`), the most
//! votes any other option received, and the number of options tied for the
//! most votes. The vote conditions (`If grace gets more votes`, `If chaos
//! gets more votes or the vote is tied`) are ordinary numeric comparisons
//! over those quantities, so the Boolean connectives and `Otherwise` compose
//! with them unchanged. A reader without an earlier vote of the same program
//! is refused at card composition (`validate_vote_tally_readers`).
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ConditionAtom, ConditionComparison, ConditionNumber, ConditionPlayerSubject, ConditionScope,
    NumericComparisonOperator, NumericExpression, NumericQuantity, VerbAgreement, VerbLemma,
};

/// The definite binding of the program's vote (CR 701.38a): its options
/// (`BIND:options`) and the tally of each option (`BIND:option:OPTION`).
pub(in crate::oracle::canonical) const VOTE_BINDING: &str = "choiceProcedure:vote";

/// `vote for OPTION, OPTION or OPTION` (CR 701.38a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct VoteNode {
    /// The written options, lowercase, in written order, pairwise distinct.
    pub options: Vec<String>,
    /// `secretly votes ..., then those votes are revealed` (CR 701.38d
    /// secret council): no vote is public before every vote is cast.
    pub secret: bool,
}

/// One quantity of the program's latest vote tally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum VoteQuantity {
    /// `for each OPTION vote`, `the number of OPTION votes`.
    OptionVotes(String),
    /// The most votes any option other than this one received: `OPTION gets
    /// more votes` holds when the option's votes exceed it.
    GreatestOtherOptionVotes(String),
    /// The number of options tied for the most votes: `the vote is tied`
    /// holds when it is at least two (CR 701.38a).
    OptionsWithMostVotes,
}

/// The player a turn-order frame starts with (CR 701.38a: `starting with a
/// specified player and proceeding in turn order`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TurnOrderStart {
    /// `Starting with you`: the ability's controller.
    Controller,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.advance_to(cursor.position() + 1)
}

/// Words that open an object or player phrase, never a named option: `votes
/// for a creature`, `votes for target player`, `votes for another player`.
const NON_OPTION_WORDS: &[&str] = &[
    "a",
    "an",
    "the",
    "another",
    "target",
    "each",
    "any",
    "up",
    "one",
    "two",
    "three",
    "this",
    "that",
    "it",
    "them",
    "you",
    "your",
    "their",
    "player",
    "players",
    "opponent",
    "card",
    "creature",
    "permanent",
    "vote",
    "votes",
    "or",
    "and",
    "then",
];

/// A written option: one lowercase word that opens no object phrase.
fn option_word(raw: &str) -> Option<String> {
    let word = raw.to_ascii_lowercase();
    (word
        .chars()
        .all(|character| character.is_ascii_alphabetic())
        && !word.is_empty()
        && !NON_OPTION_WORDS.contains(&word.as_str()))
    .then_some(word)
}

/// The width of `[secretly] votes` at the cursor, else `None`.
fn vote_verb_width(cursor: &OracleTokenCursor<'_>, agreement: VerbAgreement) -> Option<usize> {
    let secret = usize::from(word_at(cursor, 0, "secretly"));
    let mut verb = cursor.clone();
    (verb.advance_to(verb.position() + secret).is_ok()
        && super::lemma_at(&verb, VerbLemma::Vote, agreement))
    .then_some(secret + 1)
}

/// Lexical lookahead: `[secretly] votes` after a player population.
pub(in crate::oracle::canonical) fn vote_action_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    vote_verb_width(cursor, VerbAgreement::ThirdPersonSingular).is_some()
}

/// `[secretly] votes for OPTION[, OPTION] or OPTION[, then those votes are
/// revealed]` (CR 701.38a). A vote for objects or players (`votes for a
/// nonland permanent you don't control`) is another procedure and fails
/// explicitly here instead of reading its noun as an option.
pub(in crate::oracle::canonical) fn recognize_vote_action(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<VoteNode> {
    cursor.enter("effect.vote.verb");
    let secret = word_at(cursor, 0, "secretly");
    if secret {
        cursor.consume("secretly")?;
    }
    super::consume_lemma(cursor, VerbLemma::Vote, VerbAgreement::ThirdPersonSingular)?;
    cursor.consume("for")?;
    cursor.enter("effect.vote.options");
    let mut options = Vec::new();
    loop {
        let option = cursor.require_value(
            cursor.peek().and_then(option_word),
            "a named vote option (`votes for OPTION or OPTION`)",
        )?;
        cursor.require(!options.contains(&option), "pairwise distinct vote options")?;
        options.push(option);
        consume_current(cursor)?;
        if word_at(cursor, 0, ",") && cursor.peek_ahead(1).and_then(option_word).is_some() {
            cursor.consume(",")?;
            continue;
        }
        // `OPTION or OPTION`, and the serial comma `OPTION, OPTION, or
        // OPTION`; `or` always closes the list with its last option.
        if word_at(cursor, 0, ",") && word_at(cursor, 1, "or") {
            cursor.consume(",")?;
        }
        if word_at(cursor, 0, "or") {
            cursor.consume("or")?;
            let last = cursor.require_value(
                cursor.peek().and_then(option_word),
                "a named vote option after `or`",
            )?;
            cursor.require(!options.contains(&last), "pairwise distinct vote options")?;
            options.push(last);
            consume_current(cursor)?;
        }
        break;
    }
    cursor.require(
        options.len() >= 2,
        "at least two named vote options (`votes for OPTION or OPTION`)",
    )?;
    if secret {
        // CR 701.38d: the secret votes become public together.
        cursor.enter("effect.vote.secret-reveal");
        cursor.consume_phrase(&[",", "then", "those", "votes", "are", "revealed"])?;
    }
    cursor.enter("effect.vote.complete");
    Ok(VoteNode { options, secret })
}

fn vote_quantity(quantity: VoteQuantity) -> NumericExpression {
    NumericExpression::Quantity(Box::new(NumericQuantity::Vote(quantity)))
}

/// The width of `OPTION vote|votes` at the cursor.
fn vote_tally_unit_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (cursor.peek().and_then(option_word).is_some()
        && (word_at(cursor, 1, "vote") || word_at(cursor, 1, "votes")))
    .then_some(2)
}

/// Lexical lookahead for a counted vote unit (`death vote`, `profit votes`).
pub(in crate::oracle::canonical) fn vote_tally_unit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    vote_tally_unit_width(cursor).is_some()
}

/// `for each OPTION vote`, `the number of OPTION votes` (CR 701.38a): the
/// votes the option received in the program's vote. Composition proves the
/// option is one of an earlier vote's.
pub(in crate::oracle::canonical) fn recognize_vote_tally_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.vote-tally.option");
    let option = cursor.require_value(
        cursor.peek().and_then(option_word),
        "a named vote option before `vote`",
    )?;
    consume_current(cursor)?;
    cursor.enter("numeric.vote-tally.noun");
    if word_at(cursor, 0, "votes") {
        cursor.consume("votes")?;
    } else {
        cursor.consume("vote")?;
    }
    Ok(vote_quantity(VoteQuantity::OptionVotes(option)))
}

/// The written shape of a vote condition at the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VoteConditionShape {
    /// `OPTION gets ...`.
    Option,
    /// `the vote is tied`.
    Tied,
}

fn vote_condition_shape(cursor: &OracleTokenCursor<'_>) -> Option<VoteConditionShape> {
    if word_at(cursor, 0, "the")
        && word_at(cursor, 1, "vote")
        && word_at(cursor, 2, "is")
        && word_at(cursor, 3, "tied")
    {
        return Some(VoteConditionShape::Tied);
    }
    let gets_votes = word_at(cursor, 1, "gets")
        && ((word_at(cursor, 2, "more") && word_at(cursor, 3, "votes"))
            || (word_at(cursor, 2, "the")
                && word_at(cursor, 3, "most")
                && word_at(cursor, 4, "votes")));
    (cursor.peek().and_then(option_word).is_some() && gets_votes)
        .then_some(VoteConditionShape::Option)
}

/// Lexical lookahead for a vote condition (`grace gets more votes`, `the
/// vote is tied`).
pub(in crate::oracle::canonical) fn vote_condition_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    vote_condition_shape(cursor).is_some()
}

/// A vote outcome at an effect-program condition (CR 701.38a): `OPTION gets
/// more votes`, `OPTION gets the most votes [or is tied for the most
/// votes]` and `the vote is tied`. Each is one comparison over the program's
/// vote tally. `Ok(None)` when no vote condition starts here; once claimed,
/// any scope but the program's is an explicit failure.
pub(in crate::oracle::canonical) fn try_recognize_vote_condition(
    cursor: &mut OracleTokenCursor<'_>,
    scope: ConditionScope,
) -> MachineResult<Option<ConditionAtom>> {
    let Some(shape) = vote_condition_shape(cursor) else {
        return Ok(None);
    };
    cursor.enter("condition.vote");
    cursor.require(
        scope == ConditionScope::Program,
        "the effect program whose vote the condition reads",
    )?;
    let (left, operator, right) = match shape {
        VoteConditionShape::Tied => {
            cursor.consume_phrase(&["the", "vote", "is", "tied"])?;
            (
                vote_quantity(VoteQuantity::OptionsWithMostVotes),
                NumericComparisonOperator::GreaterThanOrEqual,
                ConditionNumber::Integer(2),
            )
        }
        VoteConditionShape::Option => {
            let option =
                cursor.require_value(cursor.peek().and_then(option_word), "a named vote option")?;
            consume_current(cursor)?;
            cursor.consume("gets")?;
            cursor.enter("condition.vote.comparison");
            let operator = if word_at(cursor, 0, "more") {
                cursor.consume_phrase(&["more", "votes"])?;
                NumericComparisonOperator::GreaterThan
            } else {
                cursor.consume_phrase(&["the", "most", "votes"])?;
                // `or is tied for the most votes`: the option shares the
                // greatest tally (CR 701.38a).
                if word_at(cursor, 0, "or")
                    && word_at(cursor, 1, "is")
                    && word_at(cursor, 2, "tied")
                {
                    cursor.consume_phrase(&["or", "is", "tied", "for", "the", "most", "votes"])?;
                    NumericComparisonOperator::GreaterThanOrEqual
                } else {
                    NumericComparisonOperator::GreaterThan
                }
            };
            (
                vote_quantity(VoteQuantity::OptionVotes(option.clone())),
                operator,
                ConditionNumber::Expression(vote_quantity(VoteQuantity::GreatestOtherOptionVotes(
                    option,
                ))),
            )
        }
    };
    Ok(Some(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(left),
        operator,
        right,
    })))
}

/// Lexical lookahead: a sentence opening with `Starting with ...`.
pub(in crate::oracle::canonical) fn turn_order_frame_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "starting") && word_at(cursor, 1, "with")
}

/// `Starting with you,`: the first player of the population's turn-order
/// procedure. Any other starting player fails explicitly.
pub(in crate::oracle::canonical) fn recognize_turn_order_start(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TurnOrderStart> {
    cursor.enter("program.turn-order.start");
    cursor.consume_phrase(&["starting", "with"])?;
    cursor.enter("program.turn-order.player");
    cursor.consume("you")?;
    cursor.consume(",")?;
    Ok(TurnOrderStart::Controller)
}
