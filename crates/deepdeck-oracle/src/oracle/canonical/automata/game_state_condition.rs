//! Player and game-state atoms of the condition language.
//!
//! ```text
//! GameStateAtom := PhaseAtom | DesignationAtom | NoHolderAtom
//!                | PerformedActionAtom | RingBearerAtom | TributeAtom
//! PhaseAtom     := ("it's" | "it is" | "it isn't") ["not"]
//!                  ("your" | "a") Phase "phase"
//!                | ("it's" | "it is" | "it isn't") ["not"]
//!                  "the" "first" "turn" "of" "the" "game"
//! Phase         := "main" | "combat"
//! DesignationAtom := Holder HAVE ["not"] "the" "initiative"
//! Holder        := "you" | shared quantified player head (`an opponent`,
//!                  `a player`, `no player`, `each opponent`)
//! NoHolderAtom  := "there" ("is" | "'s") "no" "monarch"
//! PerformedActionAtom := Perfect Action ("or" Action)* "this" "turn"
//! Perfect       := "you've" | "you have" | "you haven't" | "you have not"
//!                | "you didn't" | "you did not"
//! Action        := SCRY | SURVEIL
//!                | ROLL ("a" "die" | "a" N | COUNT "dice")
//!                | ACTIVATE "a" "loyalty" "ability" ["of" PERMANENT-QUERY]
//! RingBearerAtom := "you" CHOOSE "a" "creature" ["other" "than" SOURCE]
//!                   "as" "your" "Ring-bearer"
//! TributeAtom   := "tribute" ("was" ["not"] | "wasn't") "paid"
//! SuperlativeAtom := "you" ("have" POSSESSION | "control" PERMANENT-QUERY)
//!                    with "the" "most" before the measure
//!                    ["or" "are" "tied" "for" ["the"] "most" [MEASURE]]
//! ```
//!
//! Each atom is a typed proposition: the phase is a turn-structure fact
//! (CR 500.1, 505.1, 506.1), the initiative and the monarch are per-player
//! designations (CR 724.1, 725.1), the performed actions are the player's
//! recorded actions this turn (CR 701.22 scry, 701.25 surveil, 706.2 die
//! rolls, 606.3 loyalty abilities), and the Ring-bearer is the creature the
//! player's latest temptation chose (CR 701.54a). The parent condition
//! reader composes them with every other atom; a phrase that only starts
//! like one of them is left to the other readers untouched.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    ConditionAtom, ConditionComparison, ConditionContext, ConditionFamily, ConditionNumber,
    ConditionPlayerSubject, CountThreshold, NumericComparisonOperator, ObjectKind, ObjectPredicate,
    PlayerDesignation, PlayerDesignationNode, PlayerPopulation, PlayerQuantifier,
    PlayerStateMeasure, ThresholdOperator, VerbForm, VerbLemma, is_verb_form,
    quantified_player_head, recognize_compared_possession, recognize_count_threshold,
    recognize_object_query, recognize_source_reference,
};

/// A phase of a turn a condition names (CR 500.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TurnPhase {
    /// CR 505.1: the precombat and the postcombat main phase.
    Main,
    /// CR 506.1: the combat phase, from its beginning step to its end step.
    Combat,
}

/// A state of the game read by the condition language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum GameStateConditionNode {
    /// `it's [not] your main phase`: the current phase is `phase` of the
    /// controller's turn; `held` is false for the negated form.
    ControllerPhase { phase: TurnPhase, held: bool },
    /// `it's [not] a main phase`, `it's a combat phase`: the current phase
    /// is `phase` of any player's turn (CR 500.1, 505.1, 506.1).
    Phase { phase: TurnPhase, held: bool },
    /// `it's [not] the first turn of the game` (CR 103.8, 500.1): the
    /// current turn is the game's first.
    FirstTurnOfGame { held: bool },
    /// `you chose a creature [other than SOURCE] as your Ring-bearer`: the
    /// controller's latest temptation chose a Ring-bearer (CR 701.54a),
    /// other than the ability's source when `excludes_source`.
    RingBearerChosen { excludes_source: bool },
    /// `tribute was|wasn't paid` (CR 702.104b): whether the opponent chosen
    /// as the source entered put its tribute counters on it.
    TributePaid { held: bool },
    /// `you've done all four this turn`: the controller performed every
    /// named action of the triggering event's union this turn.
    AllEventActionsPerformed { actions: Vec<&'static str> },
}

impl GameStateConditionNode {
    pub(in crate::oracle::canonical) fn family(&self) -> ConditionFamily {
        match self {
            Self::ControllerPhase { .. } | Self::Phase { .. } | Self::FirstTurnOfGame { .. } => {
                ConditionFamily::TurnOwnership
            }
            Self::RingBearerChosen { .. }
            | Self::TributePaid { .. }
            | Self::AllEventActionsPerformed { .. } => ConditionFamily::EventHistory,
        }
    }
}

/// An action a player performs that the game records per player and turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PerformedPlayerAction {
    /// CR 701.22: scry N with N at least 1.
    Scry,
    /// CR 701.25: surveil N with N at least 1.
    Surveil,
    /// CR 706.2: one die rolled, each die counted; `result` restricts it to
    /// a die that showed that result (`rolled a 6`).
    DieRoll { result: Option<i64> },
    /// CR 606.3: one loyalty ability activated, of a permanent matching the
    /// shared permanent query when one is stated.
    LoyaltyActivation { source: Option<ObjectPredicate> },
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    lemma: VerbLemma,
    form: VerbForm,
) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| is_verb_form(raw, lemma, form))
}

/// Consumes the `count` words a lookahead already proved.
fn consume_words(cursor: &mut OracleTokenCursor<'_>, count: usize) -> MachineResult<()> {
    cursor.advance_to(cursor.position() + count)
}

/// Reads a player or game-state atom when the cursor is at one, and leaves
/// the cursor untouched (`Ok(None)`) otherwise. A recognized head commits:
/// an unsupported continuation after it is an explicit failure.
pub(in crate::oracle::canonical) fn try_recognize_game_state_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    if let Some((width, held)) = tribute_atom_at(cursor) {
        cursor.enter("condition.game-state.tribute");
        consume_words(cursor, width)?;
        return Ok(Some(ConditionAtom::GameState(
            GameStateConditionNode::TributePaid { held },
        )));
    }
    if let Some(width) = phase_atom_width(cursor) {
        return recognize_phase_atom(cursor, width).map(Some);
    }
    if let Some((width, subject, negated)) = initiative_holder_at(cursor) {
        return recognize_initiative_atom(cursor, width, subject, negated).map(Some);
    }
    if no_monarch_width(cursor).is_some() {
        return recognize_no_monarch_atom(cursor).map(Some);
    }
    if let Some(perfect) = performed_action_perfect_at(cursor) {
        return recognize_performed_action_atom(cursor, perfect).map(Some);
    }
    if super::contraction_is(cursor, 0, "you", "ve")
        && word_is(cursor, 1, "done")
        && word_is(cursor, 2, "all")
    {
        return recognize_all_event_actions_atom(cursor).map(Some);
    }
    if ring_bearer_atom_starts(cursor) {
        return recognize_ring_bearer_atom(cursor, context).map(Some);
    }
    if superlative_atom_starts(cursor) {
        return recognize_superlative_atom(cursor).map(Some);
    }
    Ok(None)
}

/// `you've done all N this turn`: N restates the number of named actions the
/// triggering event's union offers.
fn recognize_all_event_actions_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.all-event-actions");
    consume_words(cursor, 3)?;
    let count = cursor.peek().and_then(parse_number_word);
    let actions = cursor
        .binding_environment()
        .map(|environment| environment.frame.event_named_actions.clone())
        .unwrap_or_default();
    cursor.require(
        actions.len() > 1 && count == i64::try_from(actions.len()).ok(),
        "the number of named actions in the triggering event's union",
    )?;
    consume_words(cursor, 1)?;
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(ConditionAtom::GameState(
        GameStateConditionNode::AllEventActionsPerformed { actions },
    ))
}

/// `tribute was paid`, `tribute wasn't paid`: the words read and whether the
/// tribute was paid.
fn tribute_atom_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    if !word_is(cursor, 0, "tribute") {
        return None;
    }
    let (verb, held) = if super::contraction_is(cursor, 1, "wasn", "t") {
        (2, false)
    } else if word_is(cursor, 1, "was") && word_is(cursor, 2, "not") {
        (3, false)
    } else if word_is(cursor, 1, "was") {
        (2, true)
    } else {
        return None;
    };
    word_is(cursor, verb, "paid").then_some((verb + 1, held))
}

/// `you have the most ...`, `you control the most ...`.
fn superlative_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "you")
        && (word_is(cursor, 1, "have") || word_is(cursor, 1, "control"))
        && word_is(cursor, 2, "the")
        && word_is(cursor, 3, "most")
}

/// The measure a superlative compares: a possession after `have`, the
/// permanents of the shared object query after `control`.
fn recognize_superlative_measure(
    cursor: &mut OracleTokenCursor<'_>,
    possession: bool,
) -> MachineResult<PlayerStateMeasure> {
    if possession {
        return recognize_compared_possession(cursor);
    }
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a permanent query without its own controller relation or source exclusion",
    )?;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent),
        "a predicate valid for a battlefield permanent",
    )?;
    Ok(PlayerStateMeasure::ControlledPermanents {
        predicate: query.predicate,
        exclude_source: false,
    })
}

/// `you have the most life [or are tied for most life]`: the controller's
/// measure compared with the greatest of every other player (CR 102.3; the
/// engine's other players are the controller's opponents). `the most` alone
/// is strictly greater; a tie admits equality.
fn recognize_superlative_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.superlative");
    cursor.consume("you")?;
    let possession = word_is(cursor, 0, "have");
    consume_words(cursor, 1)?;
    cursor.consume_phrase(&["the", "most"])?;
    cursor.enter("condition.game-state.superlative.measure");
    let measure = recognize_superlative_measure(cursor, possession)?;
    let tied = super::recognize_superlative_tie(cursor, Some("are"))?;
    if tied {
        cursor.enter("condition.game-state.superlative.tie");
        cursor.consume("most")?;
        // `tied for most life` may restate the measure; it must be the same.
        if cursor
            .peek()
            .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":" | "and" | "or"))
        {
            cursor.enter("condition.game-state.superlative.tie.measure");
            let restated = recognize_superlative_measure(cursor, possession)?;
            cursor.enter("condition.game-state.superlative.tie.measure");
            cursor.require(
                restated == measure,
                "the same measure after `tied for most`",
            )?;
        }
    }
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Player(measure.clone()),
        operator: if tied {
            NumericComparisonOperator::GreaterThanOrEqual
        } else {
            NumericComparisonOperator::GreaterThan
        },
        right: ConditionNumber::GreatestOpponent(measure),
    }))
}

/// The width of `it's [not]`, `it is [not]` or `it isn't` before a turn
/// structure predicate and whether it negates.
fn turn_structure_copula_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, bool)> {
    let (mut width, mut negated) = if super::contraction_is(cursor, 0, "it", "s") {
        (1, false)
    } else if word_is(cursor, 0, "it") && word_is(cursor, 1, "is") {
        (2, false)
    } else if word_is(cursor, 0, "it") && super::contraction_is(cursor, 1, "isn", "t") {
        (2, true)
    } else {
        return None;
    };
    if !negated && word_is(cursor, width, "not") {
        width += 1;
        negated = true;
    }
    Some((width, negated))
}

/// The width of the copula before `your|a|an main|combat phase` or `the
/// first turn of the game`.
fn phase_atom_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let (offset, _) = turn_structure_copula_at(cursor)?;
    let phase = (word_is(cursor, offset, "your")
        || word_is(cursor, offset, "a")
        || word_is(cursor, offset, "an"))
        && (word_is(cursor, offset + 1, "main") || word_is(cursor, offset + 1, "combat"))
        && word_is(cursor, offset + 2, "phase");
    (phase || first_turn_of_game_at(cursor, offset)).then_some(offset)
}

/// `the first turn of the game` at `offset`.
fn first_turn_of_game_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    ["the", "first", "turn", "of", "the", "game"]
        .iter()
        .enumerate()
        .all(|(index, word)| word_is(cursor, offset + index, word))
}

fn recognize_phase_atom(
    cursor: &mut OracleTokenCursor<'_>,
    width: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.phase");
    let (_, negated) = turn_structure_copula_at(cursor)
        .ok_or_else(|| cursor.fail("`it's`, `it is` or `it isn't`"))?;
    consume_words(cursor, width)?;
    if first_turn_of_game_at(cursor, 0) {
        consume_words(cursor, 6)?;
        return Ok(ConditionAtom::GameState(
            GameStateConditionNode::FirstTurnOfGame { held: !negated },
        ));
    }
    // `your` names the controller's turn; `a main phase` any player's.
    let controller = word_is(cursor, 0, "your");
    consume_words(cursor, 1)?;
    let phase = if word_is(cursor, 0, "main") {
        TurnPhase::Main
    } else {
        TurnPhase::Combat
    };
    consume_words(cursor, 1)?;
    cursor.consume("phase")?;
    Ok(ConditionAtom::GameState(if controller {
        GameStateConditionNode::ControllerPhase {
            phase,
            held: !negated,
        }
    } else {
        GameStateConditionNode::Phase {
            phase,
            held: !negated,
        }
    }))
}

/// `HOLDER has|have [not] the initiative`, `HOLDER doesn't|don't have the
/// initiative`: the width of the holder and its verb, the holder and
/// whether the verb negates.
fn initiative_holder_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, ConditionPlayerSubject, bool)> {
    let (subject_width, subject) = if word_is(cursor, 0, "you") {
        (1, ConditionPlayerSubject::Controller)
    } else {
        let (quantifier, population) = quantified_player_head(cursor)?;
        (
            2,
            ConditionPlayerSubject::Quantified {
                quantifier,
                population,
            },
        )
    };
    let (verb_width, negated) =
        if word_is(cursor, subject_width, "has") || word_is(cursor, subject_width, "have") {
            if word_is(cursor, subject_width + 1, "not") {
                (2, true)
            } else {
                (1, false)
            }
        } else if (super::contraction_is(cursor, subject_width, "doesn", "t")
            || super::contraction_is(cursor, subject_width, "don", "t"))
            && word_is(cursor, subject_width + 1, "have")
        {
            (2, true)
        } else if word_is(cursor, subject_width, "does") || word_is(cursor, subject_width, "do") {
            if !(word_is(cursor, subject_width + 1, "not")
                && word_is(cursor, subject_width + 2, "have"))
            {
                return None;
            }
            (3, true)
        } else {
            return None;
        };
    let width = subject_width + verb_width;
    (word_is(cursor, width, "the") && word_is(cursor, width + 1, "initiative"))
        .then_some((width, subject, negated))
}

fn recognize_initiative_atom(
    cursor: &mut OracleTokenCursor<'_>,
    width: usize,
    subject: ConditionPlayerSubject,
    negated: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.initiative");
    // `no player doesn't have ...` would double the negation of a quantifier.
    cursor.require(
        !(negated
            && matches!(
                subject,
                ConditionPlayerSubject::Quantified {
                    quantifier: PlayerQuantifier::None,
                    ..
                }
            )),
        "a holder that is not both quantified with `no` and negated",
    )?;
    consume_words(cursor, width)?;
    cursor.consume_phrase(&["the", "initiative"])?;
    Ok(ConditionAtom::PlayerDesignation(PlayerDesignationNode {
        designation: PlayerDesignation::Initiative,
        held: !negated,
        subject,
    }))
}

/// `there is no monarch`, `there's no monarch`.
fn no_monarch_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let width = if super::contraction_is(cursor, 0, "there", "s") {
        1
    } else if word_is(cursor, 0, "there") && word_is(cursor, 1, "is") {
        2
    } else {
        return None;
    };
    (word_is(cursor, width, "no") && word_is(cursor, width + 1, "monarch")).then_some(width)
}

/// CR 724.1: no player is the monarch, the per-player designation under the
/// `no player` quantifier.
fn recognize_no_monarch_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.no-monarch");
    let width = no_monarch_width(cursor).ok_or_else(|| cursor.fail("`there is no monarch`"))?;
    consume_words(cursor, width)?;
    cursor.consume_phrase(&["no", "monarch"])?;
    Ok(ConditionAtom::PlayerDesignation(PlayerDesignationNode {
        designation: PlayerDesignation::Monarch,
        held: true,
        subject: ConditionPlayerSubject::Quantified {
            quantifier: PlayerQuantifier::None,
            population: PlayerPopulation::Players,
        },
    }))
}

/// The tense of a performed-action condition of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PerformedActionPerfect {
    /// Tokens of the subject and its auxiliary.
    width: usize,
    /// The verb form the actions take after the auxiliary.
    form: VerbForm,
    negated: bool,
}

fn performed_action_perfect_at(cursor: &OracleTokenCursor<'_>) -> Option<PerformedActionPerfect> {
    let perfect = |width, form, negated| PerformedActionPerfect {
        width,
        form,
        negated,
    };
    let perfect = if super::contraction_is(cursor, 0, "you", "ve") {
        perfect(1, VerbForm::PastParticiple, false)
    } else if word_is(cursor, 0, "you") && super::contraction_is(cursor, 1, "haven", "t") {
        perfect(2, VerbForm::PastParticiple, true)
    } else if word_is(cursor, 0, "you") && word_is(cursor, 1, "have") {
        if word_is(cursor, 2, "not") {
            perfect(3, VerbForm::PastParticiple, true)
        } else {
            perfect(2, VerbForm::PastParticiple, false)
        }
    } else if word_is(cursor, 0, "you") && super::contraction_is(cursor, 1, "didn", "t") {
        perfect(2, VerbForm::Base, true)
    } else if word_is(cursor, 0, "you") && word_is(cursor, 1, "did") && word_is(cursor, 2, "not") {
        perfect(3, VerbForm::Base, true)
    } else {
        return None;
    };
    performed_action_head_width(cursor, perfect.width, perfect.form).map(|_| perfect)
}

/// The width of one performed action's head at `offset` (the verb and the
/// tokens that identify the action), or `None` when it is not one.
fn performed_action_head_width(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    form: VerbForm,
) -> Option<usize> {
    if verb_at(cursor, offset, VerbLemma::Scry, form)
        || verb_at(cursor, offset, VerbLemma::Surveil, form)
    {
        return Some(1);
    }
    if verb_at(cursor, offset, VerbLemma::Roll, form) {
        // `a die`, `a 6`, `N or more dice`, `one or more dice`.
        let next = cursor.peek_ahead(offset + 1)?;
        let numeric = |raw: &str| raw.parse::<i64>().is_ok() || parse_number_word(raw).is_some();
        let die_count = (numeric(next) || next.eq_ignore_ascii_case("a"))
            && (word_is(cursor, offset + 2, "die")
                || word_is(cursor, offset + 2, "dice")
                || (word_is(cursor, offset + 2, "or")
                    && (word_is(cursor, offset + 3, "more")
                        || word_is(cursor, offset + 3, "fewer"))
                    && word_is(cursor, offset + 4, "dice")));
        let die_result = (next.eq_ignore_ascii_case("a") || next.eq_ignore_ascii_case("an"))
            && cursor
                .peek_ahead(offset + 2)
                .is_some_and(|raw| raw.parse::<i64>().is_ok());
        return (die_count || die_result).then_some(1);
    }
    (verb_at(cursor, offset, VerbLemma::Activate, form)
        && word_is(cursor, offset + 1, "a")
        && word_is(cursor, offset + 2, "loyalty")
        && word_is(cursor, offset + 3, "ability"))
    .then_some(4)
}

fn recognize_performed_action_atom(
    cursor: &mut OracleTokenCursor<'_>,
    perfect: PerformedActionPerfect,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.performed-action");
    consume_words(cursor, perfect.width)?;
    let (first, threshold) = recognize_performed_action(cursor, perfect.form)?;
    let mut actions = vec![first];
    // `scried or surveilled`: one disjunction of recorded actions, counted
    // together. A count stated on one coordinated action would not apply
    // to the others, so coordination keeps the one-occurrence threshold.
    while word_is(cursor, 0, "or") {
        cursor.enter("condition.game-state.performed-action.coordinate");
        cursor.require(
            threshold == CountThreshold::at_least(1),
            "coordinated actions without a stated count",
        )?;
        cursor.consume("or")?;
        let (action, coordinated) = recognize_performed_action(cursor, perfect.form)?;
        cursor.enter("condition.game-state.performed-action.coordinate");
        cursor.require(
            coordinated == CountThreshold::at_least(1),
            "coordinated actions without a stated count",
        )?;
        cursor.require(!actions.contains(&action), "distinct coordinated actions")?;
        actions.push(action);
    }
    cursor.enter("condition.game-state.performed-action.scope");
    cursor.consume_phrase(&["this", "turn"])?;
    let threshold = if perfect.negated {
        cursor.require(
            threshold == CountThreshold::at_least(1),
            "a negated action without a stated count",
        )?;
        CountThreshold {
            operator: ThresholdOperator::AtMost,
            value: 0,
        }
    } else {
        threshold
    };
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        ConditionPlayerSubject::Controller,
        PlayerStateMeasure::ActionsPerformedThisTurn(actions),
        threshold,
    )))
}

/// One action and the count it states (`rolled three or more dice`).
fn recognize_performed_action(
    cursor: &mut OracleTokenCursor<'_>,
    form: VerbForm,
) -> MachineResult<(PerformedPlayerAction, CountThreshold)> {
    cursor.enter("condition.game-state.performed-action.verb");
    if verb_at(cursor, 0, VerbLemma::Scry, form) {
        consume_words(cursor, 1)?;
        return Ok((PerformedPlayerAction::Scry, CountThreshold::at_least(1)));
    }
    if verb_at(cursor, 0, VerbLemma::Surveil, form) {
        consume_words(cursor, 1)?;
        return Ok((PerformedPlayerAction::Surveil, CountThreshold::at_least(1)));
    }
    if verb_at(cursor, 0, VerbLemma::Roll, form) {
        consume_words(cursor, 1)?;
        cursor.enter("condition.game-state.performed-action.die");
        if (word_is(cursor, 0, "a") || word_is(cursor, 0, "an"))
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.parse::<i64>().is_ok())
        {
            consume_words(cursor, 1)?;
            let result = cursor
                .peek()
                .and_then(|raw| raw.parse::<i64>().ok())
                .ok_or_else(|| cursor.fail("a die result"))?;
            cursor.require(result >= 1, "a positive die result")?;
            consume_words(cursor, 1)?;
            return Ok((
                PerformedPlayerAction::DieRoll {
                    result: Some(result),
                },
                CountThreshold::at_least(1),
            ));
        }
        let threshold = recognize_count_threshold(cursor, true)?;
        cursor.require(
            threshold.operator == ThresholdOperator::AtLeast && threshold.value >= 1,
            "a lower bound of dice rolled",
        )?;
        if word_is(cursor, 0, "die") {
            cursor.require(threshold.value == 1, "`a die`")?;
            cursor.consume("die")?;
        } else {
            cursor.consume("dice")?;
        }
        return Ok((PerformedPlayerAction::DieRoll { result: None }, threshold));
    }
    cursor.enter("condition.game-state.performed-action.loyalty");
    cursor.require(
        verb_at(cursor, 0, VerbLemma::Activate, form),
        "`scry`, `surveil`, `roll` or `activate` in the condition's tense",
    )?;
    consume_words(cursor, 1)?;
    cursor.consume_phrase(&["a", "loyalty", "ability"])?;
    let source = if word_is(cursor, 0, "of") {
        cursor.consume("of")?;
        cursor.enter("condition.game-state.performed-action.loyalty-source");
        let query = recognize_object_query(cursor)?;
        cursor.require(
            query.controller.is_none() && !query.exclude_source,
            "a loyalty-ability source without its own controller relation or `other`",
        )?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a permanent predicate for the loyalty ability's source",
        )?;
        Some(query.predicate)
    } else {
        None
    };
    Ok((
        PerformedPlayerAction::LoyaltyActivation { source },
        CountThreshold::at_least(1),
    ))
}

/// `you chose a creature ... as your Ring-bearer`.
fn ring_bearer_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "you")
        && verb_at(cursor, 1, VerbLemma::Choose, VerbForm::Past)
        && word_is(cursor, 2, "a")
        && word_is(cursor, 3, "creature")
        && (word_is(cursor, 4, "as") || (word_is(cursor, 4, "other") && word_is(cursor, 5, "than")))
}

fn recognize_ring_bearer_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.game-state.ring-bearer");
    consume_words(cursor, 2)?;
    cursor.consume_phrase(&["a", "creature"])?;
    let excludes_source = if word_is(cursor, 0, "other") {
        cursor.consume_phrase(&["other", "than"])?;
        cursor.enter("condition.game-state.ring-bearer.source");
        recognize_source_reference(cursor, context.name_links, context.name_failure)?;
        true
    } else {
        false
    };
    cursor.enter("condition.game-state.ring-bearer.designation");
    cursor.consume_phrase(&["as", "your"])?;
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("Ring-bearer")),
        "`Ring-bearer`",
    )?;
    consume_words(cursor, 1)?;
    Ok(ConditionAtom::GameState(
        GameStateConditionNode::RingBearerChosen { excludes_source },
    ))
}
