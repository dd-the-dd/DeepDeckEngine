//! `as long as CONDITION` (CR 611.3a), and the readers of the condition
//! language's player and history atoms.
//!
//! The static parent owns `as long as` and the clause boundary (a comma
//! before the body, or the sentence end after it); it reads the Boolean
//! program through the one atom reader (`recognize_condition_atom`) with the
//! static allow-list. The readers below are the shared children of that one
//! grammar for the subjects `you`, a player population, an object quantity,
//! and `there`. Every atom is a reusable proposition that the engine
//! evaluates generically, not a card recipe.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    CastChoice, CastChoiceNode, ClauseAction, ClauseAmount, ClauseAmountPolicy, ClauseFrame,
    ClauseModality, ClauseSubject, ClauseSubjectPolicy, ClauseTense, ConditionAtom,
    ConditionComparison, ConditionContext, ConditionNode, ConditionNumber, ConditionPlayerSubject,
    ConditionScope, ControlledCountDirection, CountThreshold, EventActorScope, EventHistoryNode,
    EventHistoryPattern, HistoryAggregate, HistoryCastMode, HistoryDestination, HistoryEvent,
    HistoryMeasure, HistoryPlayer, HistoryQualifiers, HistoryScope, LIFE_LEMMAS, NumericAtom,
    NumericComparisonOperator, ObjectControllerScope, ObjectKind, ObjectPredicate, PlayerCardZone,
    PlayerDesignation, PlayerDesignationNode, PlayerStateConditionNode, PlayerStateMeasure,
    SourceCastZone, TargetPlayerLifeAction, ThresholdOperator,
    recognize_boolean_condition_list_before_separator, recognize_clause, recognize_condition_atom,
    recognize_count_threshold, recognize_numeric_atom, recognize_object_query,
    recognize_player_possession_proposition, recognize_search_card_selector, threshold_comparison,
};
use super::{ClauseArguments, VerbForm, VerbLemma, Voice, is_verb_form, lookup_verb};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

pub(in crate::oracle::canonical) type StaticConditionNode = ConditionNode;

/// What the ability's subject allows `it` to mean.
#[derive(Clone, Copy)]
pub(in crate::oracle::canonical) struct StaticConditionContext<'a> {
    /// True when the static ability's subject is its own source, so that `it`
    /// and `this CARD` denote the permanent the condition is evaluated on.
    pub source_subject: bool,
    pub name_links: &'a [ResolvedNameLink],
    pub name_failure: Option<&'a NameResolutionFailure>,
}

/// What a static ability's source and subject let a condition name.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::oracle::canonical) struct StaticConditionSubject {
    /// How the source is attached (`enchanted creature`, `equipped
    /// creature`, CR 301.5a, 303.4a), from the source face.
    pub source_attachment: Option<super::AttachedObjectRole>,
    /// The ability's subject is the permanent the source is attached to, so
    /// `it` / `its` denote that permanent (`Enchanted creature gets +2/+2 as
    /// long as it's black`).
    pub attached_subject: bool,
    /// The ability's subject distributes over a collection (`Each land
    /// gets +2/+2 as long as it's a creature`, CR 611.3a): `it` denotes
    /// each affected permanent in turn, never the source.
    pub distributed_subject: bool,
}

/// Reads the Boolean program after `as long as`. The clause terminator (`,` or
/// the sentence end) stays with the parent.
pub(in crate::oracle::canonical) fn recognize_static_condition(
    cursor: &mut OracleTokenCursor<'_>,
    context: StaticConditionContext<'_>,
) -> MachineResult<StaticConditionNode> {
    recognize_static_condition_for(cursor, context, StaticConditionSubject::default())
}

/// `recognize_static_condition` for a parent that knows its source's
/// attachment and whether its subject is the attached permanent.
pub(in crate::oracle::canonical) fn recognize_static_condition_for(
    cursor: &mut OracleTokenCursor<'_>,
    context: StaticConditionContext<'_>,
    subject: StaticConditionSubject,
) -> MachineResult<StaticConditionNode> {
    cursor.enter("condition.static.boolean-program");
    let mut context = ConditionContext::standalone(
        ConditionScope::Static,
        context.name_links,
        context.name_failure,
        context.source_subject,
    );
    context.source_attachment = subject.source_attachment;
    context.subject_object = match (subject.attached_subject, subject.source_attachment) {
        (true, Some(role)) => Some(super::ConditionObjectReference::Permanent(
            super::PermanentEffectReference::Attached(role),
        )),
        _ if subject.distributed_subject => {
            Some(super::ConditionObjectReference::DistributedSubject)
        }
        _ => None,
    };
    recognize_boolean_condition_list_before_separator(cursor, |cursor| {
        recognize_condition_atom(cursor, &context)
    })
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Whether the word at `offset` is the contraction `BASE'TAIL` (`it's`,
/// `isn't`, `doesn't`), with either apostrophe: the one contraction test of
/// the condition readers.
pub(in crate::oracle::canonical) fn contraction_is(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    base: &str,
    tail: &str,
) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        let raw = raw.replace('\u{2019}', "'").to_ascii_lowercase();
        raw == format!("{base}'{tail}")
    })
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

/// `N or more` / `N or fewer` / `a` / `an`: a fixed bounded count comparison.
pub(in crate::oracle::canonical) fn recognize_count_comparison(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(i64, ControlledCountDirection, bool)> {
    cursor.enter("condition.static.count.threshold");
    if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
        let article = cursor.peek().expect("article was checked").to_string();
        cursor.consume(&article)?;
        return Ok((1, ControlledCountDirection::OrMore, true));
    }
    let threshold = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) => value,
        NumericAtom::VariableX => {
            return Err(cursor.fail("a fixed nonnegative count threshold"));
        }
    };
    cursor.require(threshold >= 0, "a fixed nonnegative count threshold")?;
    cursor.enter("condition.static.count.direction");
    cursor.consume("or")?;
    let direction = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("more") => ControlledCountDirection::OrMore,
        Some("fewer") => ControlledCountDirection::OrFewer,
        _ => return Err(cursor.fail("`more` or `fewer`")),
    };
    let word = cursor.peek().expect("direction was checked").to_string();
    cursor.consume(&word)?;
    Ok((threshold, direction, false))
}

/// `there are N or more CARDS in your graveyard` / `there's a CARD in your
/// graveyard`: a count over the controller's graveyard through the shared
/// card selector (a bare `cards` counts every card).
pub(in crate::oracle::canonical) fn recognize_graveyard_count_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.static.graveyard-count.existential");
    if contraction_is(cursor, 0, "there", "s") {
        consume_current(cursor)?;
    } else {
        cursor.consume("there")?;
        cursor.enter("condition.static.graveyard-count.copula");
        let copula = cursor
            .peek()
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| cursor.fail("`is` or `are`"))?;
        cursor.require(
            copula == "is" || copula == "are",
            "`is` or `are` after `there`",
        )?;
        cursor.consume(&copula)?;
    }
    // `no` (none, CR 609.3-style absence), `exactly N`, `fewer|more than N`
    // and `at least|most N` read through the shared operand threshold (an
    // integer count: `fewer than six` is at most five); `a`, `N or
    // more|fewer` keep the original reader. The counted noun agrees with
    // the written number (`exactly one`, `more than one creature card`).
    if shared_threshold_determiner_starts(cursor) {
        let threshold = recognize_count_threshold(cursor, false)?;
        let position = cursor.position();
        let singular = position.checked_sub(1).is_some_and(|previous| {
            cursor
                .token_slice(previous, position)
                .first()
                .is_some_and(|token| token.raw.eq_ignore_ascii_case("one") || token.raw == "1")
        });
        return recognize_player_zone_count_tail(cursor, threshold, singular);
    }
    let (threshold, singular) = {
        let (value, direction, singular) = recognize_count_comparison(cursor)?;
        let operator = match direction {
            ControlledCountDirection::OrMore => ThresholdOperator::AtLeast,
            ControlledCountDirection::OrFewer => ThresholdOperator::AtMost,
        };
        (CountThreshold { operator, value }, singular)
    };
    recognize_player_zone_count_tail(cursor, threshold, singular)
}

/// The determiners the shared operand threshold owns at a graveyard or hand
/// count: `no`, `exactly`, `fewer|less|more|greater than` and `at
/// least|most`.
fn shared_threshold_determiner_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "no")
        || word_is(cursor, 0, "exactly")
        || ((word_is(cursor, 0, "fewer")
            || word_is(cursor, 0, "less")
            || word_is(cursor, 0, "more")
            || word_is(cursor, 0, "greater"))
            && word_is(cursor, 1, "than"))
        || (word_is(cursor, 0, "at") && (word_is(cursor, 1, "least") || word_is(cursor, 1, "most")))
}

/// `CARDS in your graveyard|hand` after a count threshold.
fn recognize_player_zone_count_tail(
    cursor: &mut OracleTokenCursor<'_>,
    threshold: CountThreshold,
    singular: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.static.graveyard-count.cards");
    let predicate = recognize_search_card_selector(cursor, !singular)?;
    // `there are N or more CARDS exiled with SOURCE`: the cards the
    // source's linked abilities exiled (CR 607.2a).
    if super::card_location_starts(cursor) {
        return super::linked_exile_count_atom(cursor, predicate, threshold);
    }
    cursor.enter("condition.static.graveyard-count.zone");
    cursor.consume("in")?;
    cursor.consume("your")?;
    let zone = if word_is(cursor, 0, "hand") {
        PlayerCardZone::Hand
    } else if word_is(cursor, 0, "graveyard") {
        PlayerCardZone::Graveyard
    } else {
        return Err(cursor.fail("`graveyard` or `hand`"));
    };
    consume_current(cursor)?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        ConditionPlayerSubject::Controller,
        PlayerStateMeasure::CardsInZone { zone, predicate },
        threshold,
    )))
}

/// `you've drawn N or more cards this turn`, `you've cast N or more spells
/// this turn`, `you have N or more life`, `you have an enduring story`,
/// `you've completed a dungeon`, `you haven't completed NAME`.
pub(in crate::oracle::canonical) fn recognize_controller_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.static.controller-history.subject");
    if contraction_is(cursor, 0, "you", "ve") {
        consume_current(cursor)?;
    } else if word_is(cursor, 0, "you") && contraction_is(cursor, 1, "haven", "t") {
        cursor.consume("you")?;
        consume_current(cursor)?;
        cursor.enter("condition.static.controller-history.negated-verb");
        // `you haven't VERBED ... this turn`: the negated perfect of a
        // recorded action, read like `you didn't VERB`.
        if history_verb_at(cursor, 0, VerbForm::PastParticiple).is_some() {
            let verb = history_verb_at(cursor, 0, VerbForm::PastParticiple)
                .expect("the participle was checked");
            consume_current(cursor)?;
            let (pattern, threshold, _) =
                recognize_history_object(cursor, HistoryPlayer::Controller, verb)?;
            let scope = recognize_history_scope(cursor)?;
            return negated_history_node(cursor, pattern, scope, threshold);
        }
        return recognize_completed_dungeon_atom(cursor, false);
    } else {
        cursor.consume("you")?;
        cursor.consume("have")?;
    }
    cursor.enter("condition.static.controller-history.verb");
    // `you've been dealt [N or more] [noncombat] damage this turn`: the
    // perfect passive of the recorded damage event (CR 120.3).
    if word_is(cursor, 0, "been")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Deal, VerbForm::PastParticiple))
    {
        consume_current(cursor)?;
        consume_current(cursor)?;
        return recognize_dealt_damage_history(cursor, HistoryPlayer::Controller);
    }
    // `you've cast ...`: the possession reader keeps the counts it states;
    // any other cast phrase (`another spell`, a filtered count, `from your
    // hand`) is the same recorded action read by the shared history reader.
    if word_is(cursor, 0, "cast") {
        let subject = ConditionPlayerSubject::Controller;
        let mut possession = cursor.clone();
        if let Ok(proposition) = recognize_player_possession_proposition(&mut possession, subject) {
            *cursor = possession;
            return Ok(super::player_state_atom(PlayerStateConditionNode {
                subject,
                proposition,
            }));
        }
        return recognize_history_predicate(
            cursor,
            HistoryPlayer::Controller,
            VerbForm::PastParticiple,
        );
    }
    if word_is(cursor, 0, "drawn")
        || word_is(cursor, 0, "no")
        || word_is(cursor, 0, "at")
        || word_is(cursor, 0, "exactly")
        || ((word_is(cursor, 0, "fewer") || word_is(cursor, 0, "more"))
            && word_is(cursor, 1, "than"))
        || cursor.peek().is_some_and(|raw| {
            !raw.eq_ignore_ascii_case("an")
                && !raw.eq_ignore_ascii_case("a")
                && (raw.parse::<i64>().is_ok() || parse_number_word(raw).is_some())
        })
    {
        let subject = ConditionPlayerSubject::Controller;
        return recognize_player_possession_proposition(cursor, subject).map(|proposition| {
            super::player_state_atom(PlayerStateConditionNode {
                subject,
                proposition,
            })
        });
    }
    if word_is(cursor, 0, "completed") {
        return recognize_completed_dungeon_atom(cursor, true);
    }
    // `you've committed a crime this turn` (CR 700.13): the recorded crime
    // of the controller, read like any other recorded action.
    if word_is(cursor, 0, "committed") && word_is(cursor, 1, "a") && word_is(cursor, 2, "crime") {
        cursor.enter("condition.static.controller-history.crime");
        cursor.consume_phrase(&["committed", "a", "crime"])?;
        let scope = recognize_history_scope(cursor)?;
        return Ok(history_node(
            plain_pattern(
                HistoryEvent::CrimeCommitted,
                HistoryPlayer::Controller,
                None,
                HistoryMeasure::Occurrences,
            ),
            scope,
            HistoryAggregate::Total,
            CountThreshold::at_least(1),
        ));
    }
    // `you've attacked this turn`, `you've searched your library this turn`:
    // the perfect of a recorded action is the same player history.
    if history_verb_at(cursor, 0, VerbForm::PastParticiple).is_some() {
        return recognize_history_predicate(
            cursor,
            HistoryPlayer::Controller,
            VerbForm::PastParticiple,
        );
    }
    // `you have a card in hand`, `you have an artifact card in your
    // graveyard`: an article possession the designations below do not name.
    if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
        let subject = ConditionPlayerSubject::Controller;
        let mut possession = cursor.clone();
        if let Ok(proposition) = recognize_player_possession_proposition(&mut possession, subject) {
            *cursor = possession;
            return Ok(super::player_state_atom(PlayerStateConditionNode {
                subject,
                proposition,
            }));
        }
    }
    cursor.enter("condition.static.controller-history.designation");
    // CR 702.131c: `you have the city's blessing`.
    if word_is(cursor, 0, "the") && contraction_is(cursor, 1, "city", "s") {
        cursor.consume("the")?;
        consume_current(cursor)?;
        cursor.consume("blessing")?;
        return Ok(ConditionAtom::PlayerDesignation(PlayerDesignationNode {
            designation: PlayerDesignation::CityBlessing,
            held: true,
            subject: ConditionPlayerSubject::Controller,
        }));
    }
    cursor.consume("an")?;
    cursor.consume("enduring")?;
    cursor.consume("story")?;
    Ok(ConditionAtom::PlayerDesignation(PlayerDesignationNode {
        designation: PlayerDesignation::EnduringStory,
        held: true,
        subject: ConditionPlayerSubject::Controller,
    }))
}

/// `completed a dungeon` or `completed NAME` (CR 309.7). A named Dungeon is
/// read up to the condition's end; it is compared with completed Dungeons.
fn recognize_completed_dungeon_atom(
    cursor: &mut OracleTokenCursor<'_>,
    completed: bool,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.static.completed-dungeon");
    cursor.consume("completed")?;
    let designation = |dungeon| {
        ConditionAtom::PlayerDesignation(PlayerDesignationNode {
            designation: PlayerDesignation::CompletedDungeon { dungeon },
            held: completed,
            subject: ConditionPlayerSubject::Controller,
        })
    };
    if word_is(cursor, 0, "a") && word_is(cursor, 1, "dungeon") {
        cursor.consume("a")?;
        cursor.consume("dungeon")?;
        return Ok(designation(None));
    }
    cursor.enter("condition.static.completed-dungeon.name");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw.starts_with(|character: char| character.is_ascii_uppercase())),
        "`a dungeon` or a capitalized Dungeon name",
    )?;
    let mut words = Vec::new();
    while let Some(raw) = cursor.peek() {
        let name_word = raw.chars().all(|character| {
            character.is_alphanumeric() || character == '\'' || character == '\u{2019}'
        }) && (raw.starts_with(|character: char| character.is_ascii_uppercase())
            || matches!(raw, "of" | "the"));
        if !name_word {
            break;
        }
        words.push(raw.to_string());
        cursor.advance_to(cursor.position() + 1)?;
    }
    Ok(designation(Some(words.join(" "))))
}

/// The player subject of a comparative possession and its token length.
fn comparative_subject_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, ConditionPlayerSubject)> {
    if word_is(cursor, 0, "you") {
        Some((1, ConditionPlayerSubject::Controller))
    } else if word_is(cursor, 0, "an") && word_is(cursor, 1, "opponent") {
        Some((
            2,
            ConditionPlayerSubject::Quantified {
                quantifier: super::PlayerQuantifier::Some,
                population: super::PlayerPopulation::Opponents,
            },
        ))
    } else if super::condition_player_reference_starts(cursor) {
        // `that player` / `defending player`: resolved by the binding
        // environment when the atom is read.
        Some((2, ConditionPlayerSubject::EventPlayer))
    } else {
        None
    }
}

/// True at `PLAYER has|have more|fewer|less MEASURE than PLAYER`.
pub(in crate::oracle::canonical) fn player_comparative_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let Some((length, _)) = comparative_subject_at(cursor) else {
        return false;
    };
    (word_is(cursor, length, "has") || word_is(cursor, length, "have"))
        && (word_is(cursor, length + 1, "more")
            || word_is(cursor, length + 1, "fewer")
            || word_is(cursor, length + 1, "less"))
        && !word_is(cursor, length + 2, "than")
}

/// `life`, `cards in hand`, `cards in your|their hand|graveyard`: a measure
/// of each compared player.
fn recognize_comparative_measure(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateMeasure> {
    cursor.enter("condition.player.comparative.measure");
    if word_is(cursor, 0, "life") {
        cursor.consume("life")?;
        return Ok(PlayerStateMeasure::Life);
    }
    cursor.consume("cards")?;
    cursor.consume("in")?;
    if word_is(cursor, 0, "your") || word_is(cursor, 0, "their") {
        consume_current(cursor)?;
    }
    let zone = if word_is(cursor, 0, "hand") {
        PlayerCardZone::Hand
    } else if word_is(cursor, 0, "graveyard") {
        PlayerCardZone::Graveyard
    } else {
        return Err(cursor.fail("`hand` or `graveyard`"));
    };
    consume_current(cursor)?;
    Ok(PlayerStateMeasure::CardsInZone {
        zone,
        predicate: ObjectPredicate::ObjectKind(ObjectKind::Card),
    })
}

/// `an opponent has more cards in hand than you`, `you have more life than
/// each opponent`, `you have less life than an opponent`, `that player has
/// more cards in hand than you`: one measure of two players compared. The
/// quantified player is the comparison's subject; the controller's own
/// measure is read whatever that subject (`ControllerMeasure`).
pub(in crate::oracle::canonical) fn recognize_player_comparative_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player.comparative.subject");
    let (length, subject) =
        comparative_subject_at(cursor).ok_or_else(|| cursor.fail("a player subject"))?;
    let subject = if subject == ConditionPlayerSubject::EventPlayer {
        super::recognize_condition_player_subject(cursor)?
    } else {
        for _ in 0..length {
            consume_current(cursor)?;
        }
        subject
    };
    cursor.enter("condition.player.comparative.verb");
    consume_current(cursor)?;
    let operator = if word_is(cursor, 0, "more") {
        NumericComparisonOperator::GreaterThan
    } else {
        NumericComparisonOperator::LessThan
    };
    consume_current(cursor)?;
    let measure = recognize_comparative_measure(cursor)?;
    cursor.enter("condition.player.comparative.than");
    cursor.consume("than")?;
    let more = operator == NumericComparisonOperator::GreaterThan;
    Ok(ConditionAtom::Compare(recognize_comparison_against(
        cursor, subject, more, measure,
    )?))
}

/// After `than`: the other side of a two-player comparison of one measure
/// (CR 102.2-102.3), shared by every comparative atom (`you control more
/// QUERY than ...`, `you have less life than ...`, `that player controls
/// more QUERY than you`). The comparison's subject names the player whose
/// `Player(measure)` is read; the controller's own measure is
/// `ControllerMeasure` whatever that subject.
///
/// Some opponent exceeds a value iff the greatest opponent value does;
/// every opponent does iff the least one does. `each other player` than the
/// triggering event's player names that player's opponents; after any other
/// subject it fails explicitly.
pub(in crate::oracle::canonical) fn recognize_comparison_against(
    cursor: &mut OracleTokenCursor<'_>,
    subject: ConditionPlayerSubject,
    more: bool,
    measure: PlayerStateMeasure,
) -> MachineResult<ConditionComparison> {
    cursor.enter("condition.comparison.other-player");
    let operator = if more {
        NumericComparisonOperator::GreaterThan
    } else {
        NumericComparisonOperator::LessThan
    };
    let controller = || ConditionNumber::ControllerMeasure(measure.clone());
    let player = || ConditionNumber::Player(measure.clone());
    let greatest = || ConditionNumber::GreatestOpponent(measure.clone());
    let least = || ConditionNumber::LeastOpponent(measure.clone());
    let compared = |subject, left, right| ConditionComparison {
        subject,
        left,
        operator,
        right,
    };
    match subject {
        ConditionPlayerSubject::Controller => {
            if word_is(cursor, 0, "each") && word_is(cursor, 1, "other") {
                cursor.enter("condition.comparison.each-other-player");
                return Err(cursor.fail(
                    "`each opponent`, `an opponent` or one bound player; every player but one has no extremum",
                ));
            }
            if word_is(cursor, 0, "each") {
                cursor.consume_phrase(&["each", "opponent"])?;
                let others = if more { greatest() } else { least() };
                return Ok(compared(
                    ConditionPlayerSubject::Controller,
                    controller(),
                    others,
                ));
            }
            if word_is(cursor, 0, "an") {
                cursor.consume_phrase(&["an", "opponent"])?;
                // Fewer than some opponent: the greatest opponent value
                // exceeds the controller's, the same atom as `an opponent
                // controls more ... than you`.
                return Ok(if more {
                    compared(ConditionPlayerSubject::Controller, controller(), least())
                } else {
                    ConditionComparison {
                        subject: ConditionPlayerSubject::Controller,
                        left: greatest(),
                        operator: NumericComparisonOperator::GreaterThan,
                        right: controller(),
                    }
                });
            }
            if word_is(cursor, 0, "attacking") && word_is(cursor, 1, "player") {
                // CR 506.2: the active player is the attacking player of
                // the combat a block restriction is checked for.
                cursor.enter("condition.comparison.attacking-player");
                let environment = super::installed_binding_environment(cursor);
                cursor.require(
                    environment.frame.combat_defending_player,
                    "`attacking player` inside a static combat restriction",
                )?;
                cursor.consume_phrase(&["attacking", "player"])?;
                return Ok(compared(
                    ConditionPlayerSubject::AttackingPlayer,
                    controller(),
                    player(),
                ));
            }
            if super::condition_player_reference_starts(cursor) {
                let other = super::recognize_condition_player_subject(cursor)?;
                return Ok(compared(other, controller(), player()));
            }
            Err(cursor.fail("`each opponent`, `an opponent`, or a bound player"))
        }
        ConditionPlayerSubject::Quantified {
            quantifier: super::PlayerQuantifier::Some,
            population: super::PlayerPopulation::Opponents,
        } => {
            cursor.consume("you")?;
            let opponent = if more { greatest() } else { least() };
            Ok(compared(
                ConditionPlayerSubject::Controller,
                opponent,
                controller(),
            ))
        }
        // `that player has more life than each other player` (CR 102.2):
        // every player but that one is one of its opponents, so its measure
        // is compared with their extreme value.
        ConditionPlayerSubject::EventPlayer if word_is(cursor, 0, "each") => {
            cursor.consume_phrase(&["each", "other", "player"])?;
            let others = if more { greatest() } else { least() };
            Ok(compared(
                ConditionPlayerSubject::EventPlayer,
                player(),
                others,
            ))
        }
        bound @ (ConditionPlayerSubject::EventPlayer
        | ConditionPlayerSubject::DefendingPlayer
        | ConditionPlayerSubject::ObjectController(_)) => {
            cursor.consume("you")?;
            Ok(compared(bound, player(), controller()))
        }
        _ => Err(cursor.fail("a comparison between the controller and another player")),
    }
}

/// `an opponent controls more|fewer ...` or `you control more|fewer ...`: a
/// comparison of two controlled-permanent counts rather than a fixed bound.
pub(in crate::oracle::canonical) fn opponent_count_comparison_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let comparative = |offset| word_is(cursor, offset, "more") || word_is(cursor, offset, "fewer");
    (word_is(cursor, 0, "an") && word_is(cursor, 1, "opponent") && word_is(cursor, 2, "controls"))
        && comparative(3)
        || (word_is(cursor, 0, "you") && word_is(cursor, 1, "control") && comparative(2))
}

/// `an opponent controls more|fewer QUERY than you`, `you control more|fewer
/// QUERY than an opponent|each opponent|defending player|attacking player`:
/// two counts of the shared object query, compared by the shared other-side
/// reader (`recognize_comparison_against`).
pub(in crate::oracle::canonical) fn recognize_opponent_count_comparison_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.static.count-comparison.subject");
    let opponent_subject = word_is(cursor, 0, "an");
    if opponent_subject {
        cursor.consume("an")?;
        cursor.consume("opponent")?;
        cursor.consume("controls")?;
    } else {
        cursor.consume("you")?;
        cursor.consume("control")?;
    }
    cursor.enter("condition.static.count-comparison.direction");
    let more = word_is(cursor, 0, "more");
    consume_current(cursor)?;
    cursor.enter("condition.static.count-comparison.query");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none(),
        "a permanent query without its own controller relation",
    )?;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent),
        "a predicate valid for a battlefield permanent",
    )?;
    cursor.enter("condition.static.count-comparison.than");
    cursor.consume("than")?;
    let subject = if opponent_subject {
        ConditionPlayerSubject::Quantified {
            quantifier: super::PlayerQuantifier::Some,
            population: super::PlayerPopulation::Opponents,
        }
    } else {
        ConditionPlayerSubject::Controller
    };
    let measure = PlayerStateMeasure::ControlledPermanents {
        predicate: query.predicate,
        exclude_source: false,
    };
    Ok(ConditionAtom::Compare(recognize_comparison_against(
        cursor, subject, more, measure,
    )?))
}

fn life_history_frame() -> ClauseFrame<'static> {
    ClauseFrame {
        subject: ClauseSubjectPolicy::PlayerScope,
        modality: ClauseModality::Indicative,
        tense: ClauseTense::PastThisTurn,
        voice: Voice::Active,
        arguments: vec![ClauseArguments::Life(ClauseAmountPolicy::Threshold)],
        lemmas: LIFE_LEMMAS,
    }
}

/// `PLAYER gained|lost [N or more] life this turn`: the past interpretation
/// of the shared life clause, as an event history over the life events of
/// that player relation.
pub(in crate::oracle::canonical) fn try_recognize_life_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    let Some(clause) = recognize_clause(cursor, &life_history_frame()).into_result()? else {
        return Ok(None);
    };
    cursor.enter("condition.static.life-history");
    let ClauseAction::LifeTotalChange { direction, amount } = clause.action else {
        return Err(cursor.fail("a life-total change"));
    };
    let ClauseSubject::Scope {
        actor,
        one_or_more: false,
    } = clause.subject
    else {
        return Err(cursor.fail("a singular player scope for a life history"));
    };
    let player = match actor {
        EventActorScope::Controller => HistoryPlayer::Controller,
        EventActorScope::Opponent => HistoryPlayer::Opponent,
        EventActorScope::AnyPlayer => HistoryPlayer::Any,
    };
    let threshold = match amount {
        ClauseAmount::Unspecified => 1,
        ClauseAmount::Count {
            value,
            direction: ControlledCountDirection::OrMore,
        } if value >= 1 => value,
        _ => {
            return Err(cursor.fail("life, or `N or more life` with N of at least one"));
        }
    };
    cursor.enter("condition.static.life-history.per-player");
    // A quantified other player who lost N life: one player's sum, not the
    // sum over the population (`an opponent lost 3 or more life this turn`).
    let aggregate = if threshold > 1 && player != HistoryPlayer::Controller {
        HistoryAggregate::GreatestPerPlayer
    } else {
        HistoryAggregate::Total
    };
    Ok(Some(ConditionAtom::EventHistory(EventHistoryNode {
        pattern: EventHistoryPattern {
            event: match direction {
                TargetPlayerLifeAction::Gain => HistoryEvent::LifeGained,
                TargetPlayerLifeAction::Lose => HistoryEvent::LifeLost,
            },
            player,
            object: None,
            measure: HistoryMeasure::Amount,
            qualifiers: HistoryQualifiers::default(),
        },
        scope: HistoryScope::ThisTurn,
        aggregate,
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        threshold,
    })))
}

/// The player subject of a history clause and its token length.
fn history_actor_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, HistoryPlayer)> {
    if word_is(cursor, 0, "you") {
        Some((1, HistoryPlayer::Controller))
    } else if word_is(cursor, 0, "an") && word_is(cursor, 1, "opponent") {
        Some((2, HistoryPlayer::Opponent))
    } else if word_is(cursor, 0, "a") && word_is(cursor, 1, "player") {
        Some((2, HistoryPlayer::Any))
    } else {
        None
    }
}

/// A recorded player action of the history lexicon. The verb only selects
/// the recorded event and the argument frame of its object; the subject,
/// the amount, the shared object query and the turn are shared children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActorHistoryVerb {
    Cast,
    Search,
    Attack,
    Sacrifice,
    Discard,
    Draw,
    Cycle,
    Create,
    Put,
    Play,
    Descend,
    Gain,
    Lose,
}

/// The lemmas of the shared verb lexicon that name a recorded player action.
const ACTOR_HISTORY_LEMMAS: &[(VerbLemma, ActorHistoryVerb)] = &[
    (VerbLemma::Cast, ActorHistoryVerb::Cast),
    (VerbLemma::Search, ActorHistoryVerb::Search),
    (VerbLemma::Attack, ActorHistoryVerb::Attack),
    (VerbLemma::Sacrifice, ActorHistoryVerb::Sacrifice),
    (VerbLemma::Discard, ActorHistoryVerb::Discard),
    (VerbLemma::Draw, ActorHistoryVerb::Draw),
    (VerbLemma::Cycle, ActorHistoryVerb::Cycle),
    (VerbLemma::Create, ActorHistoryVerb::Create),
    (VerbLemma::Put, ActorHistoryVerb::Put),
    (VerbLemma::Gain, ActorHistoryVerb::Gain),
    (VerbLemma::Lose, ActorHistoryVerb::Lose),
    // Event-only lexicon rows: playing a land (CR 305.1) and descending (a
    // permanent card put into that player's graveyard from anywhere).
    (VerbLemma::Play, ActorHistoryVerb::Play),
    (VerbLemma::Descend, ActorHistoryVerb::Descend),
];

/// The history verb at `offset` in `form`: the simple past after a subject,
/// the past participle after a perfect `have`, the base after `didn't`.
fn history_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    form: VerbForm,
) -> Option<ActorHistoryVerb> {
    let raw = cursor.peek_ahead(offset)?;
    let lemmas = ACTOR_HISTORY_LEMMAS
        .iter()
        .map(|(lemma, _)| *lemma)
        .collect::<Vec<_>>();
    let (entry, forms) = lookup_verb(raw, &lemmas)?;
    if !forms.contains(&form) {
        return None;
    }
    ACTOR_HISTORY_LEMMAS
        .iter()
        .find(|(lemma, _)| *lemma == entry.lemma)
        .map(|(_, verb)| *verb)
}

/// The width of a past negation (`didn't`, `did not`) at `offset`.
fn past_negation_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> usize {
    if contraction_is(cursor, offset, "didn", "t") {
        1
    } else if word_is(cursor, offset, "did") && word_is(cursor, offset + 1, "not") {
        2
    } else {
        0
    }
}

/// The event a causative `had OBJECTS VERB` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CausativeHistory {
    /// `had OBJECTS enter the battlefield` (CR 603.6a).
    Entered,
    /// `had CARDS put into their graveyard from anywhere`.
    PutIntoGraveyard,
}

/// Locates the infinitive of a causative history after `had` without reading
/// the object phrase between them: its offset and the reported event.
fn causative_history_at(
    cursor: &OracleTokenCursor<'_>,
    from: usize,
) -> Option<(usize, CausativeHistory)> {
    (from + 1..from + 14).find_map(|offset| {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "," | "." | ";") {
            return None;
        }
        if is_verb_form(raw, VerbLemma::Enter, VerbForm::Base)
            && word_is(cursor, offset + 1, "the")
            && word_is(cursor, offset + 2, "battlefield")
        {
            return Some((offset, CausativeHistory::Entered));
        }
        if is_verb_form(raw, VerbLemma::Put, VerbForm::PastParticiple)
            && word_is(cursor, offset + 1, "into")
        {
            return Some((offset, CausativeHistory::PutIntoGraveyard));
        }
        None
    })
}

/// True at `PLAYER VERBED ...` (simple past of a recorded action), `PLAYER
/// didn't VERB ...`, `PLAYER had OBJECTS enter|put ...` or `PLAYER was|were
/// dealt damage`.
pub(in crate::oracle::canonical) fn actor_event_history_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let Some((length, _)) = history_actor_at(cursor) else {
        return false;
    };
    let negation = past_negation_width(cursor, length);
    if negation > 0 {
        return history_verb_at(cursor, length + negation, VerbForm::Base).is_some();
    }
    let past = history_verb_at(cursor, length, VerbForm::Past).is_some();
    let causative =
        word_is(cursor, length, "had") && causative_history_at(cursor, length + 1).is_some();
    let dealt = (word_is(cursor, length, "was") || word_is(cursor, length, "were"))
        && cursor
            .peek_ahead(length + 1)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Deal, VerbForm::PastParticiple));
    past || causative || dealt
}

/// `this turn`, `last turn`, `this combat` or `this game`. A result of this
/// program (`this way`) is an action result, never a turn history: mixing
/// both scopes fails here.
pub(in crate::oracle::canonical) fn recognize_history_scope(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<HistoryScope> {
    cursor.enter("condition.history.scope");
    if word_is(cursor, 0, "this") && word_is(cursor, 1, "combat") {
        cursor.consume_phrase(&["this", "combat"])?;
        return Ok(HistoryScope::ThisCombat);
    }
    if word_is(cursor, 0, "this") && word_is(cursor, 1, "game") {
        cursor.consume_phrase(&["this", "game"])?;
        return Ok(HistoryScope::ThisGame);
    }
    let scope = if word_is(cursor, 0, "this") && word_is(cursor, 1, "turn") {
        HistoryScope::ThisTurn
    } else if word_is(cursor, 0, "last") {
        HistoryScope::LastTurn
    } else {
        return Err(cursor.fail("`this turn`, `last turn`, `this combat` or `this game`"));
    };
    consume_current(cursor)?;
    cursor.consume("turn")?;
    Ok(scope)
}

/// How a threshold over a player relation aggregates: `a player cast two or
/// more spells` is one player's count; `an opponent ...` likewise. An upper
/// bound over a population (`an opponent cast fewer ...`) needs the least
/// per-player count and is refused.
fn history_aggregate(
    cursor: &mut OracleTokenCursor<'_>,
    player: HistoryPlayer,
    threshold: CountThreshold,
) -> MachineResult<HistoryAggregate> {
    if player == HistoryPlayer::Controller {
        return Ok(HistoryAggregate::Total);
    }
    cursor.enter("condition.history.aggregate");
    match threshold.operator {
        ThresholdOperator::AtLeast if threshold.value <= 1 => Ok(HistoryAggregate::Total),
        ThresholdOperator::AtLeast => Ok(HistoryAggregate::GreatestPerPlayer),
        ThresholdOperator::AtMost | ThresholdOperator::Exactly => Err(cursor.fail(
            "a lower bound for a player population's history (an upper or exact bound needs every per-player count)",
        )),
    }
}

pub(in crate::oracle::canonical) fn history_node(
    pattern: EventHistoryPattern,
    scope: HistoryScope,
    aggregate: HistoryAggregate,
    threshold: CountThreshold,
) -> ConditionAtom {
    let (operator, threshold) = match threshold_comparison(threshold) {
        // No event happened: the count is zero.
        (NumericComparisonOperator::LessThanOrEqual, 0) => (NumericComparisonOperator::Equal, 0),
        comparison => comparison,
    };
    ConditionAtom::EventHistory(EventHistoryNode {
        pattern,
        scope,
        aggregate,
        operator,
        threshold,
    })
}

/// `PLAYER didn't VERB ...`: the complement of the stated lower bound over
/// the subject's own total (`didn't cast a spell` is zero spells). A
/// population's negation would need every per-player count; it is refused.
fn negated_history_node(
    cursor: &OracleTokenCursor<'_>,
    pattern: EventHistoryPattern,
    scope: HistoryScope,
    threshold: CountThreshold,
) -> MachineResult<ConditionAtom> {
    cursor.require(
        pattern.player == HistoryPlayer::Controller,
        "a negated history of the controller (a population's negation needs every per-player count)",
    )?;
    let (operator, value) = match threshold.operator {
        ThresholdOperator::AtLeast if threshold.value == 1 => (NumericComparisonOperator::Equal, 0),
        ThresholdOperator::AtLeast => (NumericComparisonOperator::LessThan, threshold.value),
        ThresholdOperator::AtMost => (NumericComparisonOperator::GreaterThan, threshold.value),
        ThresholdOperator::Exactly => {
            return Err(cursor.fail("a lower or upper bound under `didn't`, not an exact count"));
        }
    };
    Ok(ConditionAtom::EventHistory(EventHistoryNode {
        pattern,
        scope,
        aggregate: HistoryAggregate::Total,
        operator,
        threshold: value,
    }))
}

/// The predicate, unless it only restates the event object's domain.
fn object_filter(predicate: ObjectPredicate, domain: ObjectKind) -> Option<ObjectPredicate> {
    (predicate != ObjectPredicate::ObjectKind(domain)).then_some(predicate)
}

/// The predicate without the atom every object of the event already has
/// (`a token` of a token creation, `a land` of a land play). A predicate
/// that does not state the atom is refused by the caller.
fn without_restated_atom(
    predicate: ObjectPredicate,
    restated: &ObjectPredicate,
) -> Option<Option<ObjectPredicate>> {
    match predicate {
        predicate if &predicate == restated => Some(None),
        ObjectPredicate::Intersection(operands) if operands.contains(restated) => {
            let mut rest = operands
                .into_iter()
                .filter(|operand| operand != restated)
                .collect::<Vec<_>>();
            Some(Some(match rest.len() {
                1 => rest.remove(0),
                _ => ObjectPredicate::Intersection(rest),
            }))
        }
        _ => None,
    }
}

/// A history pattern without qualifiers.
fn plain_pattern(
    event: HistoryEvent,
    player: HistoryPlayer,
    object: Option<ObjectPredicate>,
    measure: HistoryMeasure,
) -> EventHistoryPattern {
    EventHistoryPattern {
        event,
        player,
        object,
        measure,
        qualifiers: HistoryQualifiers::default(),
    }
}

/// The amount of a counted object phrase: the shared threshold, or
/// `another` (at least one object other than the ability's source).
fn recognize_history_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(CountThreshold, bool)> {
    if word_is(cursor, 0, "another") {
        cursor.consume("another")?;
        return Ok((CountThreshold::at_least(1), true));
    }
    Ok((recognize_count_threshold(cursor, true)?, false))
}

/// `a card`, `two or more nonland cards`: the shared card selector, whose
/// noun agrees with the amount in number.
fn recognize_counted_cards(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectPredicate> {
    let mut singular = cursor.clone();
    if let Ok(predicate) = recognize_search_card_selector(&mut singular, false) {
        *cursor = singular;
        return Ok(predicate);
    }
    recognize_search_card_selector(cursor, true)
}

/// A counted permanent query of a recorded departure or entry: no control
/// relation of its own, valid for a battlefield permanent.
fn recognize_counted_permanents(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::ObjectQueryNode> {
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a counted permanent without its own controller relation or `other`",
    )?;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent),
        "a predicate valid for a battlefield permanent",
    )?;
    Ok(query)
}

/// `you attacked [with N CREATURES] this turn`, `an opponent searched their
/// library this turn`, `a player cast two or more spells last turn`, `you
/// sacrificed a Food this turn`, `you didn't play a land this turn`, `you had
/// a land enter the battlefield under your control this turn`, `an opponent
/// was dealt damage this turn`: the player relation, a recorded action, an
/// optional counted object and the turn.
pub(in crate::oracle::canonical) fn recognize_actor_event_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.actor");
    let (length, player) =
        history_actor_at(cursor).ok_or_else(|| cursor.fail("a player subject"))?;
    for _ in 0..length {
        consume_current(cursor)?;
    }
    let negation = past_negation_width(cursor, 0);
    if negation > 0 {
        cursor.enter("condition.history.negation");
        for _ in 0..negation {
            consume_current(cursor)?;
        }
        return recognize_history_predicate(cursor, player, VerbForm::Base);
    }
    if word_is(cursor, 0, "had") && causative_history_at(cursor, 1).is_some() {
        return recognize_causative_history(cursor, player);
    }
    recognize_history_predicate(cursor, player, VerbForm::Past)
}

/// `PLAYER had OBJECTS enter the battlefield [under their control]` and
/// `PLAYER had CARDS put into their graveyard from anywhere` (the causative
/// `have` of a recorded zone change, CR 603.6a, 400.7): the player is the
/// controller of the entering permanents, or the owner of the graveyard.
fn recognize_causative_history(
    cursor: &mut OracleTokenCursor<'_>,
    player: HistoryPlayer,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.causative");
    let (offset, event) =
        causative_history_at(cursor, 1).ok_or_else(|| cursor.fail("`had OBJECTS VERB`"))?;
    let verb_position = cursor.position() + offset;
    cursor.consume("had")?;
    cursor.enter("condition.history.causative.amount");
    let (threshold, exclude_source) = recognize_history_amount(cursor)?;
    cursor.require(
        cursor.position() < verb_position,
        "a counted object phrase before the verb",
    )?;
    cursor.enter("condition.history.causative.objects");
    let possessive = if player == HistoryPlayer::Controller {
        "your"
    } else {
        "their"
    };
    let pattern = match event {
        CausativeHistory::Entered => {
            let query = cursor.bounded(verb_position, recognize_counted_permanents)?;
            if predicate_reads_object_state(&query.predicate) {
                return Err(cursor.engine_gap(
                    crate::oracle::canonical::engine_gap::EngineGap::EventHistoryState,
                    "a characteristic the entry record keeps (a face-down, tapped, designation or counter state is not recorded)",
                ));
            }
            cursor.enter("condition.history.causative.enter");
            consume_current(cursor)?;
            cursor.consume_phrase(&["the", "battlefield"])?;
            if word_is(cursor, 0, "under") {
                cursor.enter("condition.history.causative.control");
                cursor.consume("under")?;
                cursor.require(
                    word_is(cursor, 0, possessive),
                    "the control possessive that agrees with the history's player subject",
                )?;
                consume_current(cursor)?;
                cursor.consume("control")?;
            }
            EventHistoryPattern {
                event: HistoryEvent::PermanentEntered,
                player,
                object: object_filter(query.predicate, ObjectKind::Permanent),
                measure: HistoryMeasure::Occurrences,
                qualifiers: HistoryQualifiers {
                    exclude_source,
                    ..HistoryQualifiers::default()
                },
            }
        }
        CausativeHistory::PutIntoGraveyard => {
            cursor.require(!exclude_source, "counted cards without `another`")?;
            let predicate = cursor.bounded(verb_position, recognize_counted_cards)?;
            cursor.enter("condition.history.causative.put");
            consume_current(cursor)?;
            cursor.consume("into")?;
            cursor.require(
                word_is(cursor, 0, possessive),
                "the graveyard possessive that agrees with the history's player subject",
            )?;
            consume_current(cursor)?;
            cursor.consume("graveyard")?;
            cursor.enter("condition.history.causative.origin");
            cursor.consume_phrase(&["from", "anywhere"])?;
            plain_pattern(
                HistoryEvent::CardsPutIntoGraveyard,
                player,
                object_filter(predicate, ObjectKind::Card),
                HistoryMeasure::Cards,
            )
        }
    };
    let aggregate = history_aggregate(cursor, player, threshold)?;
    let scope = recognize_history_scope(cursor)?;
    Ok(history_node(pattern, scope, aggregate, threshold))
}

/// The verb phrase of a player-subject history after its subject (and after
/// a perfect `have`, whose participle has the same surface, or `didn't`,
/// whose verb is the base form and negates the history).
fn recognize_history_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    player: HistoryPlayer,
    form: VerbForm,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.verb");
    let negated = form == VerbForm::Base;
    if !negated && (word_is(cursor, 0, "was") || word_is(cursor, 0, "were")) {
        consume_current(cursor)?;
        consume_current(cursor)?;
        return recognize_dealt_damage_history(cursor, player);
    }
    let verb = history_verb_at(cursor, 0, form)
        .ok_or_else(|| cursor.fail("a recorded action in the simple past"))?;
    consume_current(cursor)?;
    let (pattern, threshold, aggregate_allowed) = recognize_history_object(cursor, player, verb)?;
    let scope = recognize_history_scope(cursor)?;
    if negated {
        return negated_history_node(cursor, pattern, scope, threshold);
    }
    let aggregate = if aggregate_allowed {
        history_aggregate(cursor, player, threshold)?
    } else {
        HistoryAggregate::Total
    };
    Ok(history_node(pattern, scope, aggregate, threshold))
}

/// The argument frame of each recorded action: its counted object (a
/// spell, a permanent, a card, a token, counters on a permanent), and
/// whether a population's lower bound reads one player's count.
fn recognize_history_object(
    cursor: &mut OracleTokenCursor<'_>,
    player: HistoryPlayer,
    verb: ActorHistoryVerb,
) -> MachineResult<(EventHistoryPattern, CountThreshold, bool)> {
    match verb {
        ActorHistoryVerb::Cast => {
            cursor.enter("condition.history.cast.amount");
            // `another spell`: a spell other than the ability's own source.
            let (threshold, exclude_source) = recognize_history_amount(cursor)?;
            cursor.enter("condition.history.cast.query");
            let query =
                super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
                    .into_spell_cast_query(cursor)?;
            cursor.require(
                query.caster.is_none(),
                "one caster relation, supplied by the history's player subject",
            )?;
            cursor.require(
                query.predicate.has_domain(ObjectKind::Spell)
                    && query.predicate.supports_domain(ObjectKind::Spell),
                "an explicit spell-domain query",
            )?;
            // `from your hand`, `from your graveyard`, `from exile`: the zone
            // the cast record keeps (CR 601.2a).
            cursor.enter("condition.history.cast.origin");
            let cast_zone = if word_is(cursor, 0, "from") {
                cursor.consume("from")?;
                let possessive = if player == HistoryPlayer::Controller {
                    "your"
                } else {
                    "their"
                };
                Some(if word_is(cursor, 0, "exile") {
                    cursor.consume("exile")?;
                    SourceCastZone::Exile
                } else {
                    cursor.require(
                        word_is(cursor, 0, possessive),
                        "the zone possessive that agrees with the history's player subject",
                    )?;
                    consume_current(cursor)?;
                    if word_is(cursor, 0, "hand") {
                        cursor.consume("hand")?;
                        SourceCastZone::Hand
                    } else {
                        cursor.consume("graveyard")?;
                        SourceCastZone::Graveyard
                    }
                })
            } else {
                None
            };
            Ok((
                EventHistoryPattern {
                    event: HistoryEvent::SpellCast,
                    player,
                    object: object_filter(query.predicate, ObjectKind::Spell),
                    measure: HistoryMeasure::Occurrences,
                    qualifiers: HistoryQualifiers {
                        exclude_source,
                        cast_zone,
                        ..HistoryQualifiers::default()
                    },
                },
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Search => {
            cursor.enter("condition.history.search.zone");
            let possessive_agrees = if player == HistoryPlayer::Controller {
                word_is(cursor, 0, "your")
            } else {
                word_is(cursor, 0, "their")
            };
            cursor.require(
                possessive_agrees,
                "the library possessive that agrees with the history's player subject",
            )?;
            consume_current(cursor)?;
            cursor.consume("library")?;
            Ok((
                plain_pattern(
                    HistoryEvent::LibrarySearched,
                    player,
                    None,
                    HistoryMeasure::Occurrences,
                ),
                CountThreshold::at_least(1),
                false,
            ))
        }
        ActorHistoryVerb::Attack => {
            cursor.enter("condition.history.attack.with");
            // `attacked with creatures with total power 6 or greater` (CR
            // 508.1): the power each attacker had as it was declared, summed.
            if word_is(cursor, 0, "with")
                && word_is(cursor, 1, "creatures")
                && word_is(cursor, 2, "with")
                && word_is(cursor, 3, "total")
                && word_is(cursor, 4, "power")
            {
                cursor.consume_phrase(&["with", "creatures", "with", "total", "power"])?;
                cursor.enter("condition.history.attack.total-power");
                let threshold = recognize_count_threshold(cursor, false)?;
                cursor.require(
                    player == HistoryPlayer::Controller,
                    "the total power of the controller's attackers",
                )?;
                return Ok((
                    plain_pattern(
                        HistoryEvent::AttackerDeclared,
                        player,
                        None,
                        HistoryMeasure::Power,
                    ),
                    threshold,
                    false,
                ));
            }
            let (object, threshold) = if word_is(cursor, 0, "with") {
                cursor.consume("with")?;
                let threshold = recognize_count_threshold(cursor, true)?;
                cursor.enter("condition.history.attack.attackers");
                let query = recognize_object_query(cursor)?;
                cursor.require(
                    query.controller.is_none() && !query.exclude_source,
                    "attackers without their own controller relation",
                )?;
                cursor.require(
                    query.predicate.supports_domain(ObjectKind::Permanent),
                    "a predicate valid for an attacking permanent",
                )?;
                (
                    object_filter(query.predicate, ObjectKind::Permanent),
                    threshold,
                )
            } else {
                (None, CountThreshold::at_least(1))
            };
            Ok((
                plain_pattern(
                    HistoryEvent::AttackerDeclared,
                    player,
                    object,
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Sacrifice => {
            // CR 701.21: the sacrifice record keeps the permanent's type line.
            cursor.enter("condition.history.sacrifice.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.enter("condition.history.sacrifice.objects");
            let query = recognize_counted_permanents(cursor)?;
            cursor.require(
                type_line_predicate(&query.predicate),
                "a type-line characteristic of a sacrificed permanent (other last-known characteristics are not recorded)",
            )?;
            Ok((
                plain_pattern(
                    HistoryEvent::PermanentSacrificed,
                    player,
                    object_filter(query.predicate, ObjectKind::Permanent),
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Discard | ActorHistoryVerb::Cycle => {
            // CR 701.9, 702.29: one record per card, read on the card.
            cursor.enter("condition.history.card.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.enter("condition.history.card.objects");
            let predicate = recognize_counted_cards(cursor)?;
            let event = if verb == ActorHistoryVerb::Discard {
                HistoryEvent::CardDiscarded
            } else {
                HistoryEvent::CardCycled
            };
            Ok((
                plain_pattern(
                    event,
                    player,
                    object_filter(predicate, ObjectKind::Card),
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Draw => {
            // CR 121.1: one draw record per card.
            cursor.enter("condition.history.draw.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.enter("condition.history.draw.noun");
            cursor.require(
                word_is(cursor, 0, "card") || word_is(cursor, 0, "cards"),
                "`card` or `cards` after a draw amount",
            )?;
            consume_current(cursor)?;
            Ok((
                plain_pattern(
                    HistoryEvent::CardDrawn,
                    player,
                    None,
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Create => {
            // CR 111.1: the creation record keeps the token's type line.
            cursor.enter("condition.history.create.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.enter("condition.history.create.tokens");
            let query = recognize_object_query(cursor)?;
            cursor.require(
                query.controller.is_none() && !query.exclude_source,
                "created tokens without a controller relation",
            )?;
            let object = without_restated_atom(query.predicate, &ObjectPredicate::IsToken)
                .ok_or_else(|| cursor.fail("a token noun after a creation"))?
                .and_then(|predicate| object_filter(predicate, ObjectKind::Permanent));
            cursor.require(
                object.as_ref().is_none_or(type_line_predicate),
                "a type-line characteristic of a created token",
            )?;
            Ok((
                plain_pattern(
                    HistoryEvent::TokenCreated,
                    player,
                    object,
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Play => {
            // CR 305.1: playing a land is its own recorded action.
            cursor.enter("condition.history.play.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.enter("condition.history.play.lands");
            let predicate = recognize_counted_cards_or_permanents(cursor)?;
            let land = ObjectPredicate::CardType(super::ObjectCardType::Land);
            let object = without_restated_atom(predicate, &land)
                .ok_or_else(|| cursor.fail("a land noun after `played`"))?
                .and_then(|predicate| object_filter(predicate, ObjectKind::Permanent))
                .and_then(|predicate| object_filter(predicate, ObjectKind::Card));
            Ok((
                plain_pattern(
                    HistoryEvent::LandPlayed,
                    player,
                    object,
                    HistoryMeasure::Occurrences,
                ),
                threshold,
                true,
            ))
        }
        ActorHistoryVerb::Put => {
            // CR 122.1: `put N [KIND] counters on OBJECT`; the actor is the
            // player who put them, the permanent's controller a filter.
            cursor.enter("condition.history.counters.amount");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.require(
                threshold == CountThreshold::at_least(1),
                "`a`, `one or more` counters (an amount of counters is not a count of placements)",
            )?;
            cursor.enter("condition.history.counters.kind");
            let counter = if word_is(cursor, 0, "counter") || word_is(cursor, 0, "counters") {
                None
            } else {
                Some(super::recognize_counter_name(cursor)?)
            };
            cursor.enter("condition.history.counters.noun");
            cursor.require(
                word_is(cursor, 0, "counter") || word_is(cursor, 0, "counters"),
                "`counter` or `counters`",
            )?;
            consume_current(cursor)?;
            cursor.consume("on")?;
            cursor.enter("condition.history.counters.recipient");
            cursor.require(
                word_is(cursor, 0, "a") || word_is(cursor, 0, "an"),
                "`a`/`an` before the permanent that received counters",
            )?;
            consume_current(cursor)?;
            let query = recognize_object_query(cursor)?;
            cursor.require(
                !query.exclude_source,
                "a permanent receiving counters without `other`",
            )?;
            cursor.require(
                query.predicate.supports_domain(ObjectKind::Permanent)
                    && type_line_predicate_or_domain(&query.predicate),
                "a type-line characteristic of the permanent that received counters",
            )?;
            let recipient_controller = match query.controller {
                None => None,
                Some(ObjectControllerScope::AbilityController) => Some(HistoryPlayer::Controller),
                Some(ObjectControllerScope::OpponentOfAbilityController) => {
                    Some(HistoryPlayer::Opponent)
                }
                Some(_) => {
                    return Err(cursor.fail("a controller relation of the permanent with counters"));
                }
            };
            Ok((
                EventHistoryPattern {
                    event: HistoryEvent::CountersPlaced,
                    player,
                    object: object_filter(query.predicate, ObjectKind::Permanent),
                    measure: HistoryMeasure::Occurrences,
                    qualifiers: HistoryQualifiers {
                        counter,
                        recipient_controller,
                        ..HistoryQualifiers::default()
                    },
                },
                threshold,
                false,
            ))
        }
        ActorHistoryVerb::Descend => {
            // A player descends when a permanent card is put into their
            // graveyard from anywhere: one graveyard arrival of such a card.
            Ok((
                plain_pattern(
                    HistoryEvent::CardsPutIntoGraveyard,
                    player,
                    Some(ObjectPredicate::PermanentCard),
                    HistoryMeasure::Cards,
                ),
                CountThreshold::at_least(1),
                false,
            ))
        }
        ActorHistoryVerb::Gain | ActorHistoryVerb::Lose => {
            // `gained life` alone is the shared life clause's; this reader
            // owns only the coordinated `gained or lost life` (CR 119.3).
            cursor.enter("condition.history.life.coordination");
            cursor.consume("or")?;
            let other = if verb == ActorHistoryVerb::Gain {
                ActorHistoryVerb::Lose
            } else {
                ActorHistoryVerb::Gain
            };
            cursor.require(
                history_verb_at(cursor, 0, VerbForm::Past) == Some(other),
                "`gained or lost` life",
            )?;
            consume_current(cursor)?;
            cursor.consume("life")?;
            Ok((
                plain_pattern(
                    HistoryEvent::LifeChanged,
                    player,
                    None,
                    HistoryMeasure::Amount,
                ),
                CountThreshold::at_least(1),
                false,
            ))
        }
    }
}

/// `a land`, `two or more lands`: a land is played from a card zone, so the
/// noun reads as the shared permanent query (`land`) or card selector.
fn recognize_counted_cards_or_permanents(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectPredicate> {
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a played land without a controller relation",
    )?;
    Ok(query.predicate)
}

/// The verb of an object-quantity history and its position after the
/// counted object phrase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectHistoryVerb {
    Died,
    LeftBattlefield,
    EnteredBattlefield,
    WasCast,
    /// `was cast for its MODE cost`: a cast mode participle (`warped`).
    WasCastWithMode(HistoryCastMode),
    /// `attacked` (CR 508.1a): declared as an attacker.
    Attacked,
    /// `was put into a graveyard from the battlefield|anywhere`.
    PutIntoGraveyard,
    /// `was put into a hand from the battlefield`.
    PutIntoHand,
    /// `left your graveyard`, `left a graveyard` (CR 400.7).
    LeftGraveyard,
    /// `was put into exile` (CR 406.1).
    PutIntoExile,
}

/// Casting-mode participles: the decision the cast record keeps for a
/// spell cast with that mode.
const CAST_MODE_PARTICIPLES: &[(&str, HistoryCastMode)] = &[("warped", HistoryCastMode::Warp)];

/// Finds the history verb that follows the counted object phrase, without
/// reading the phrase.
fn object_history_verb_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, ObjectHistoryVerb)> {
    (1..12).find_map(|offset| {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "," | "." | ";") {
            return None;
        }
        if is_verb_form(raw, VerbLemma::Die, VerbForm::Past) {
            return Some((offset, ObjectHistoryVerb::Died));
        }
        if is_verb_form(raw, VerbLemma::Leave, VerbForm::Past)
            && word_is(cursor, offset + 1, "the")
            && word_is(cursor, offset + 2, "battlefield")
        {
            return Some((offset, ObjectHistoryVerb::LeftBattlefield));
        }
        if is_verb_form(raw, VerbLemma::Leave, VerbForm::Past)
            && (word_is(cursor, offset + 1, "your") || word_is(cursor, offset + 1, "a"))
            && word_is(cursor, offset + 2, "graveyard")
        {
            return Some((offset, ObjectHistoryVerb::LeftGraveyard));
        }
        if is_verb_form(raw, VerbLemma::Enter, VerbForm::Past)
            && word_is(cursor, offset + 1, "the")
            && word_is(cursor, offset + 2, "battlefield")
        {
            return Some((offset, ObjectHistoryVerb::EnteredBattlefield));
        }
        if is_verb_form(raw, VerbLemma::Attack, VerbForm::Past)
            && (word_is(cursor, offset + 1, "this") || word_is(cursor, offset + 1, "last"))
            && word_is(cursor, offset + 2, "turn")
        {
            return Some((offset, ObjectHistoryVerb::Attacked));
        }
        if raw.eq_ignore_ascii_case("was") || raw.eq_ignore_ascii_case("were") {
            let next = cursor.peek_ahead(offset + 1)?;
            if is_verb_form(next, VerbLemma::Cast, VerbForm::PastParticiple) {
                return Some((offset, ObjectHistoryVerb::WasCast));
            }
            if let Some((_, mode)) = CAST_MODE_PARTICIPLES
                .iter()
                .find(|(participle, _)| next.eq_ignore_ascii_case(participle))
            {
                return Some((offset, ObjectHistoryVerb::WasCastWithMode(*mode)));
            }
            // `was returned to your hand from the battlefield`: the same
            // departure record as `was put into` a hand (CR 400.7).
            if is_verb_form(next, VerbLemma::Return, VerbForm::PastParticiple)
                && word_is(cursor, offset + 2, "to")
                && (offset + 3..offset + 6).any(|index| word_is(cursor, index, "hand"))
            {
                return Some((offset, ObjectHistoryVerb::PutIntoHand));
            }
            if is_verb_form(next, VerbLemma::Put, VerbForm::PastParticiple)
                && word_is(cursor, offset + 2, "into")
            {
                // Exile is one zone without an owner (CR 406.1).
                if word_is(cursor, offset + 3, "exile") {
                    return Some((offset, ObjectHistoryVerb::PutIntoExile));
                }
                let zone = (offset + 3..offset + 6).find_map(|index| {
                    let word = cursor.peek_ahead(index)?;
                    ["graveyard", "hand"]
                        .iter()
                        .find(|zone| word.eq_ignore_ascii_case(zone))
                        .copied()
                })?;
                return Some((
                    offset,
                    if zone == "hand" {
                        ObjectHistoryVerb::PutIntoHand
                    } else {
                        ObjectHistoryVerb::PutIntoGraveyard
                    },
                ));
            }
        }
        None
    })
}

/// True at `COUNT OBJECT died|left the battlefield|entered the battlefield|
/// attacked|was cast|was put into a zone`.
pub(in crate::oracle::canonical) fn object_event_history_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let count_word = word_is(cursor, 0, "no")
        || word_is(cursor, 0, "a")
        || word_is(cursor, 0, "an")
        || word_is(cursor, 0, "at")
        || word_is(cursor, 0, "another")
        || cursor
            .peek()
            .is_some_and(|raw| raw.parse::<i64>().is_ok() || parse_number_word(raw).is_some());
    count_word && object_history_verb_at(cursor).is_some()
}

/// Whether the predicate reads a permanent state rather than a definition.
fn predicate_reads_object_state(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::Status(_)
        | ObjectPredicate::Designation(_)
        | ObjectPredicate::HasCounter(_)
        | ObjectPredicate::ChosenCreatureType
        | ObjectPredicate::ChosenColor => true,
        ObjectPredicate::Not(operand) => predicate_reads_object_state(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            operands.iter().any(predicate_reads_object_state)
        }
        _ => false,
    }
}

/// Whether a predicate is evaluable from the recorded type line of an object
/// that left the battlefield (the event keeps its type line, not its other
/// characteristics).
fn type_line_predicate(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::CardType(_)
        | ObjectPredicate::Subtype(_)
        | ObjectPredicate::Supertype(_)
        | ObjectPredicate::ObjectKind(ObjectKind::Permanent) => true,
        ObjectPredicate::Not(operand) => type_line_predicate(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            operands.iter().all(type_line_predicate)
        }
        _ => false,
    }
}

fn type_line_predicate_or_domain(predicate: &ObjectPredicate) -> bool {
    type_line_predicate(predicate)
        || *predicate == ObjectPredicate::ObjectKind(ObjectKind::Permanent)
}

/// `your graveyard` / `a graveyard` / `an opponent's graveyard` after `into`:
/// the owner relation of the zone, if any.
fn recognize_owned_zone(
    cursor: &mut OracleTokenCursor<'_>,
    zone: &str,
) -> MachineResult<Option<HistoryPlayer>> {
    cursor.enter("condition.history.object.zone-owner");
    let owner = if word_is(cursor, 0, "your") {
        consume_current(cursor)?;
        Some(HistoryPlayer::Controller)
    } else if word_is(cursor, 0, "an") && contraction_is(cursor, 1, "opponent", "s") {
        consume_current(cursor)?;
        consume_current(cursor)?;
        Some(HistoryPlayer::Opponent)
    } else if word_is(cursor, 0, "a") {
        consume_current(cursor)?;
        None
    } else {
        return Err(cursor.fail("`your`, `a` or `an opponent's` zone"));
    };
    cursor.enter("condition.history.object.zone");
    cursor.consume(zone)?;
    Ok(owner)
}

/// `a creature died this turn`, `two or more Elves died this turn`, `a
/// permanent left the battlefield under your control this turn`, `no spells
/// were cast last turn`, `a spell was warped this turn`, `no creatures
/// attacked this turn`, `an enchantment was put into your graveyard from the
/// battlefield this turn`, `one or more cards were put into exile this
/// turn`: a counted object phrase of the shared object
/// query, a recorded zone change or cast, an optional control relation and
/// the turn.
pub(in crate::oracle::canonical) fn recognize_object_event_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.object.verb-position");
    // The verb is located before the count is read, so that the object
    // phrase between them is read by one bounded child.
    let (offset, verb) = object_history_verb_at(cursor).ok_or_else(|| {
        cursor.fail("`died`, `left the battlefield`, `entered the battlefield` or `was cast`")
    })?;
    let verb_position = cursor.position() + offset;
    // `from anywhere` names the graveyard arrival of cards, `from the
    // battlefield` a permanent's departure.
    let from_anywhere = verb == ObjectHistoryVerb::PutIntoGraveyard
        && (offset..offset + 10)
            .take_while(|index| {
                cursor
                    .peek_ahead(*index)
                    .is_some_and(|raw| !matches!(raw, "," | "." | ";"))
            })
            .any(|index| word_is(cursor, index, "anywhere"));
    cursor.enter("condition.history.object.amount");
    let (threshold, exclude_source) = recognize_history_amount(cursor)?;
    cursor.require(
        cursor.position() < verb_position,
        "a counted object phrase before the verb",
    )?;
    cursor.enter("condition.history.object.query");
    let spell_verb = matches!(
        verb,
        ObjectHistoryVerb::WasCast | ObjectHistoryVerb::WasCastWithMode(_)
    );
    let (predicate, player, domain) = if spell_verb {
        cursor.require(!exclude_source, "a counted spell without `another`")?;
        let query = cursor.bounded(verb_position, |cursor| {
            super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
                .into_spell_cast_query(cursor)
        })?;
        cursor.require(
            query.caster.is_none(),
            "a spell query without a caster relation (the actor is a separate subject)",
        )?;
        cursor.require(
            query.predicate.has_domain(ObjectKind::Spell)
                && query.predicate.supports_domain(ObjectKind::Spell),
            "an explicit spell-domain query",
        )?;
        (query.predicate, HistoryPlayer::Any, ObjectKind::Spell)
    } else if from_anywhere
        || matches!(
            verb,
            ObjectHistoryVerb::LeftGraveyard | ObjectHistoryVerb::PutIntoExile
        )
    {
        // Cards put into a graveyard from anywhere (the arrival record),
        // cards that left a graveyard or cards put into exile (one record
        // per card).
        cursor.require(!exclude_source, "counted cards without `another`")?;
        let predicate = cursor.bounded(verb_position, recognize_counted_cards)?;
        (predicate, HistoryPlayer::Any, ObjectKind::Card)
    } else {
        // The record keeps the controller as the event happened (CR
        // 603.10a): `a permanent you controlled left the battlefield`.
        let query = cursor.bounded(verb_position, super::recognize_recorded_object_query)?;
        cursor.require(
            !query.exclude_source,
            "a counted object with `another`, not `other`",
        )?;
        cursor.require(
            !exclude_source || verb == ObjectHistoryVerb::EnteredBattlefield,
            "`another` object that entered the battlefield (the source is excluded from an entry record only)",
        )?;
        let player = match query.controller {
            None => HistoryPlayer::Any,
            Some(ObjectControllerScope::AbilityController) => HistoryPlayer::Controller,
            Some(ObjectControllerScope::OpponentOfAbilityController) => HistoryPlayer::Opponent,
            Some(_) => {
                return Err(cursor.fail("a controller relation of the counted permanents"));
            }
        };
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a predicate valid for a battlefield permanent",
        )?;
        if matches!(
            verb,
            ObjectHistoryVerb::EnteredBattlefield | ObjectHistoryVerb::Attacked
        ) && predicate_reads_object_state(&query.predicate)
        {
            return Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::EventHistoryState,
                "a characteristic the entry record keeps (a face-down, tapped, designation or counter state is not recorded)",
            ));
        }
        if !matches!(
            verb,
            ObjectHistoryVerb::EnteredBattlefield | ObjectHistoryVerb::Attacked
        ) {
            cursor.require(
                type_line_predicate(&query.predicate),
                "a type-line characteristic of a permanent that left the battlefield (other last-known characteristics are not recorded)",
            )?;
        }
        (query.predicate, player, ObjectKind::Permanent)
    };
    cursor.enter("condition.history.object.verb");
    let mut qualifiers = HistoryQualifiers {
        exclude_source,
        ..HistoryQualifiers::default()
    };
    let mut measure = HistoryMeasure::Occurrences;
    let mut player = player;
    let event = match verb {
        ObjectHistoryVerb::Died => {
            consume_current(cursor)?;
            HistoryEvent::PermanentDied
        }
        ObjectHistoryVerb::LeftBattlefield | ObjectHistoryVerb::EnteredBattlefield => {
            consume_current(cursor)?;
            cursor.consume("the")?;
            cursor.consume("battlefield")?;
            if verb == ObjectHistoryVerb::LeftBattlefield {
                HistoryEvent::PermanentLeftBattlefield
            } else {
                HistoryEvent::PermanentEntered
            }
        }
        ObjectHistoryVerb::Attacked => {
            consume_current(cursor)?;
            HistoryEvent::AttackerDeclared
        }
        ObjectHistoryVerb::LeftGraveyard => {
            // CR 404.2, 400.7: the record's player owns the graveyard the
            // card left.
            consume_current(cursor)?;
            player = recognize_owned_zone(cursor, "graveyard")?.unwrap_or(HistoryPlayer::Any);
            HistoryEvent::CardLeftGraveyard
        }
        ObjectHistoryVerb::PutIntoExile => {
            // `was put into exile`: from any zone, whoever owns the card.
            consume_current(cursor)?;
            consume_current(cursor)?;
            cursor.consume_phrase(&["into", "exile"])?;
            HistoryEvent::CardPutIntoExile
        }
        ObjectHistoryVerb::WasCast => {
            consume_current(cursor)?;
            consume_current(cursor)?;
            HistoryEvent::SpellCast
        }
        ObjectHistoryVerb::WasCastWithMode(mode) => {
            consume_current(cursor)?;
            consume_current(cursor)?;
            qualifiers.cast_mode = Some(mode);
            HistoryEvent::SpellCast
        }
        ObjectHistoryVerb::PutIntoGraveyard | ObjectHistoryVerb::PutIntoHand => {
            // CR 700.4: a permanent put into a graveyard from the
            // battlefield died; a card put there from anywhere arrived.
            consume_current(cursor)?;
            consume_current(cursor)?;
            if word_is(cursor, 0, "to") {
                cursor.consume("to")?;
            } else {
                cursor.consume("into")?;
            }
            let zone = if verb == ObjectHistoryVerb::PutIntoHand {
                "hand"
            } else {
                "graveyard"
            };
            let owner = recognize_owned_zone(cursor, zone)?;
            cursor.enter("condition.history.object.origin");
            cursor.consume("from")?;
            if from_anywhere {
                cursor.consume("anywhere")?;
                // The arrival record's player is the graveyard's owner.
                player = owner.unwrap_or(HistoryPlayer::Any);
                measure = HistoryMeasure::Cards;
                HistoryEvent::CardsPutIntoGraveyard
            } else {
                cursor.consume_phrase(&["the", "battlefield"])?;
                cursor.require(
                    player == HistoryPlayer::Any || owner.is_none(),
                    "one player relation: the counted permanents' controller or the zone's owner",
                )?;
                if let Some(owner) = owner {
                    // CR 404.2: a card goes to its owner's zone.
                    player = owner;
                    qualifiers.zone_owner = true;
                }
                if verb == ObjectHistoryVerb::PutIntoHand {
                    qualifiers.destination = Some(HistoryDestination::Hand);
                    HistoryEvent::PermanentLeftBattlefield
                } else {
                    HistoryEvent::PermanentDied
                }
            }
        }
    };
    cursor.enter("condition.history.object.control");
    let player = if word_is(cursor, 0, "under") {
        // A death record keeps the controller the permanent had (CR
        // 700.4): `a creature died under your control`.
        cursor.require(
            player == HistoryPlayer::Any
                && !qualifiers.zone_owner
                && matches!(
                    event,
                    HistoryEvent::PermanentLeftBattlefield
                        | HistoryEvent::PermanentEntered
                        | HistoryEvent::PermanentDied
                ),
            "one control relation of a permanent that moved",
        )?;
        cursor.consume("under")?;
        let relation = if word_is(cursor, 0, "your") {
            cursor.consume("your")?;
            HistoryPlayer::Controller
        } else {
            cursor.consume("an")?;
            cursor.require(
                contraction_is(cursor, 0, "opponent", "s"),
                "`your control` or `an opponent's control`",
            )?;
            consume_current(cursor)?;
            HistoryPlayer::Opponent
        };
        cursor.consume("control")?;
        relation
    } else {
        player
    };
    // The control relation filters the counted objects; it quantifies no
    // player, so every bound counts the events in total.
    let scope = recognize_history_scope(cursor)?;
    Ok(history_node(
        EventHistoryPattern {
            event,
            player,
            object: object_filter(predicate, domain),
            measure,
            qualifiers,
        },
        scope,
        HistoryAggregate::Total,
        threshold,
    ))
}

// ---------------------------------------------------------------------------
// Cast records, designations, turn ordinals and static state.
//
// These atoms are claimed before the subject dispatch of the one atom reader
// (`read_condition_atom`): each recognizes only its own lexical frame and
// otherwise returns `None` without consuming, so no other reader loses a
// phrase it owns.

/// The pre-dispatch atoms of the condition language:
///
/// ```text
/// CastChoice    := "the" "gift" COPULA "promised"
///                | "the" MANA "cost" COPULA "paid"
///                | SOURCE-GENITIVE KEYWORD "cost" COPULA "paid"
///                | SOURCE "was" "cast" "using" KEYWORD
/// Ordinal       := "it's" "the" ORDINAL SPELL-QUERY "you" "cast" "this" "turn"
///                | "it's" "the" ORDINAL "combat" "phase" "of" "the" "turn"
/// PlayerState   := "you" "have" "a" "full" "party" | "you" "have" "max" "speed"
///                | "you" "control" "your" "commander"
///                | "you" "have" "at" "least" N "life" "more" "than"
///                  "your" "starting" "life" "total"
///                | ("your" | "a") ZONE "has" THRESHOLD CARDS "in" "it"
///                | PLAYER ("has" | "have") "been" "dealt" DAMAGE "this" "turn"
/// TopCard       := "the" "top" "card" "of" "your" ZONE "is" CARD-PREDICATE
/// ColorRank     := COLOR "is" "the" "most" "common" "color" "among" "all"
///                  "permanents" ["or" "is" "tied" "for" "most" "common"]
/// ```
pub(in crate::oracle::canonical) fn try_recognize_history_static_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<Option<ConditionAtom>> {
    if let Some(atom) = super::try_recognize_game_state_atom(cursor, context)? {
        return Ok(Some(atom));
    }
    // The resolving ability's activation payment (`ability_history.rs`).
    if super::activation_payment_condition_starts(cursor) {
        return super::recognize_activation_payment_condition(cursor).map(Some);
    }
    if word_is(cursor, 0, "the") && word_is(cursor, 1, "gift") && past_copula_at(cursor, 2) {
        return recognize_gift_atom(cursor).map(Some);
    }
    if alternative_mana_cost_atom_starts(cursor) {
        return recognize_alternative_mana_cost_atom(cursor).map(Some);
    }
    if let Some(subject) = keyword_cost_subject_at(cursor, context) {
        return recognize_keyword_cost_atom(cursor, context, subject).map(Some);
    }
    if cast_using_atom_starts(cursor, context) {
        return recognize_cast_using_atom(cursor, context).map(Some);
    }
    if contraction_is(cursor, 0, "it", "s")
        && word_is(cursor, 1, "the")
        && cursor
            .peek_ahead(2)
            .and_then(super::super::parse_ordinal_word)
            .is_some()
        && word_is(cursor, 3, "combat")
        && word_is(cursor, 4, "phase")
    {
        return recognize_combat_phase_ordinal_atom(cursor).map(Some);
    }
    // The spell-countered history: `a creature spell you cast this turn was
    // countered by a spell or ability an opponent controlled`.
    if let Some(copula) = countered_spell_copula_offset(cursor) {
        return recognize_countered_spell_history_atom(cursor, copula).map(Some);
    }
    // The spell's cast ordinal: `it's the second creature spell you cast
    // this turn`, `this spell is the first spell you've cast this game`.
    // The copula routes to the ordinal of the cast record, never to an
    // object predicate (`the first spell` is not a characteristic).
    if let Some(shape) = spell_ordinal_shape(cursor) {
        return recognize_spell_cast_ordinal_atom(cursor, context, shape).map(Some);
    }
    if word_is(cursor, 0, "you") && word_is(cursor, 1, "have") {
        if word_is(cursor, 2, "a") && word_is(cursor, 3, "full") && word_is(cursor, 4, "party") {
            return recognize_full_party_atom(cursor).map(Some);
        }
        if word_is(cursor, 2, "max") && word_is(cursor, 3, "speed") {
            return recognize_max_speed_atom(cursor).map(Some);
        }
        if life_beyond_starting_atom_starts(cursor) {
            return recognize_life_beyond_starting_atom(cursor).map(Some);
        }
        if let Some(outcome) = recognize_unspent_mana_atom(cursor) {
            return outcome.map(Some);
        }
    }
    if word_is(cursor, 0, "you")
        && word_is(cursor, 1, "control")
        && word_is(cursor, 2, "your")
        && (word_is(cursor, 3, "commander") || word_is(cursor, 3, "commanders"))
    {
        return recognize_controls_your_commander_atom(cursor).map(Some);
    }
    if zone_card_count_atom_starts(cursor) {
        return recognize_zone_card_count_atom(cursor).map(Some);
    }
    if top_card_atom_starts(cursor) {
        return recognize_top_card_atom(cursor).map(Some);
    }
    if most_common_color_atom_starts(cursor) {
        return recognize_most_common_color_atom(cursor).map(Some);
    }
    if let Some((width, player)) = history_actor_at(cursor)
        && (word_is(cursor, width, "has") || word_is(cursor, width, "have"))
        && word_is(cursor, width + 1, "been")
        && cursor
            .peek_ahead(width + 2)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Deal, VerbForm::PastParticiple))
    {
        cursor.enter("condition.history.damage.perfect");
        for _ in 0..width + 3 {
            consume_current(cursor)?;
        }
        return recognize_dealt_damage_history(cursor, player).map(Some);
    }
    Ok(None)
}

/// `was`, `wasn't` or `was not` at `offset`.
fn past_copula_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_is(cursor, offset, "was") || contraction_is(cursor, offset, "wasn", "t")
}

/// Consumes `was`, `wasn't` or `was not`; true when it negates.
fn recognize_past_copula(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<bool> {
    cursor.enter("condition.cast-choice.copula");
    if contraction_is(cursor, 0, "wasn", "t") {
        consume_current(cursor)?;
        return Ok(true);
    }
    cursor.consume("was")?;
    if word_is(cursor, 0, "not") {
        cursor.consume("not")?;
        return Ok(true);
    }
    Ok(false)
}

fn cast_choice_atom(choice: CastChoice, negated: bool) -> ConditionAtom {
    ConditionAtom::CastChoice(CastChoiceNode { choice, negated })
}

/// `the gift was|wasn't promised` (CR 702.174a): the gift of the ability's
/// own source.
fn recognize_gift_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-choice.gift");
    cursor.consume_phrase(&["the", "gift"])?;
    let negated = recognize_past_copula(cursor)?;
    cursor.enter("condition.cast-choice.gift.verb");
    cursor.consume("promised")?;
    Ok(cast_choice_atom(CastChoice::GiftPromised, negated))
}

fn is_mana_symbol_raw(raw: &str) -> bool {
    raw.starts_with('{') && raw.ends_with('}') && raw.len() > 2
}

/// Lexical lookahead for `the MANA cost was|wasn't paid`.
fn alternative_mana_cost_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !word_is(cursor, 0, "the") || !cursor.peek_ahead(1).is_some_and(is_mana_symbol_raw) {
        return false;
    }
    let mut offset = 1;
    while cursor.peek_ahead(offset).is_some_and(is_mana_symbol_raw) {
        offset += 1;
    }
    word_is(cursor, offset, "cost") && past_copula_at(cursor, offset + 1)
}

/// `the {1}{B} cost was paid` (CR 118.9): the printed alternative mana cost
/// the shared mana-cost reader preserves, compared with the one the caster
/// paid for the ability's own source.
fn recognize_alternative_mana_cost_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-choice.mana-cost");
    cursor.consume("the")?;
    let cost = super::recognize_mana_cost(cursor)?;
    cursor.require(
        cost.fixed_runtime_mana_value().is_ok(),
        "a fixed alternative mana cost",
    )?;
    cursor.enter("condition.cast-choice.mana-cost.noun");
    cursor.consume("cost")?;
    let negated = recognize_past_copula(cursor)?;
    cursor.enter("condition.cast-choice.mana-cost.verb");
    cursor.consume("paid")?;
    Ok(cast_choice_atom(
        CastChoice::AlternativeManaCost(cost.as_oracle_cost()),
        negated,
    ))
}

/// The genitive that names the source before a cost noun: a pronoun (`its`,
/// `his`, `her`), `this NOUN's`, or a linked name in the genitive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CostSubject {
    Pronoun,
    /// The width of the genitive source reference.
    Source(usize),
}

impl CostSubject {
    const fn width(self) -> usize {
        match self {
            Self::Pronoun => 1,
            Self::Source(width) => width,
        }
    }
}

/// The stem of a genitive word (`spell's` is `spell`), if it is one.
fn genitive_stem(raw: &str) -> Option<String> {
    let raw = raw.replace('\u{2019}', "'");
    raw.strip_suffix("'s").map(str::to_string)
}

/// `this NOUN's` where NOUN names an object domain or a card type.
fn this_genitive_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    use crate::oracle::characteristic_vocabulary::{
        AcceptedForms, lookup_card_type, lookup_object_domain,
    };
    if !word_is(cursor, 0, "this") {
        return None;
    }
    let stem = genitive_stem(cursor.peek_ahead(1)?)?;
    (lookup_card_type(&stem, AcceptedForms::SingularOnly).is_some()
        || lookup_object_domain(&stem, AcceptedForms::SingularOnly).is_some())
    .then_some(2)
}

/// The width of a linked source name in the genitive (`Rix Maadi
/// Reveler's`): the shared source reference ending on a genitive token.
fn named_genitive_width(
    cursor: &OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> Option<usize> {
    if word_is(cursor, 0, "this") {
        return None;
    }
    let mut trial = cursor.clone();
    super::recognize_source_reference(&mut trial, context.name_links, context.name_failure).ok()?;
    let end = trial.position();
    let genitive = end > cursor.position()
        && cursor
            .token_slice(end - 1, end)
            .first()
            .is_some_and(|token| genitive_stem(&token.raw).is_some());
    genitive.then(|| end - cursor.position())
}

/// True at `SUBJECT KEYWORD cost was|wasn't paid`.
fn keyword_cost_subject_at(
    cursor: &OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> Option<CostSubject> {
    let subject = if ["its", "his", "her"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun))
    {
        CostSubject::Pronoun
    } else if let Some(width) = this_genitive_width(cursor) {
        CostSubject::Source(width)
    } else {
        CostSubject::Source(named_genitive_width(cursor, context)?)
    };
    let width = subject.width();
    (cursor.peek_ahead(width).is_some()
        && word_is(cursor, width + 1, "cost")
        && past_copula_at(cursor, width + 2))
    .then_some(subject)
}

/// `its surge cost was paid`, `this spell's spectacle cost wasn't paid`
/// (CR 118.9): the alternative cost of a casting keyword paid for the
/// ability's own source. `additional cost` is the announced optional
/// additional cost; another cost the runtime does not record by its keyword
/// (a madness or prowl cost) fails here.
fn recognize_keyword_cost_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    subject: CostSubject,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-choice.keyword-cost.subject");
    match subject {
        CostSubject::Pronoun => {
            consume_current(cursor)?;
            let object = super::resolve_object_anaphor(cursor, context)?;
            cursor.enter("condition.cast-choice.keyword-cost.source-pronoun");
            cursor.require(
                object == super::ConditionObjectReference::SOURCE,
                "a pronoun that denotes the ability's own source",
            )?;
        }
        CostSubject::Source(width) => {
            for _ in 0..width {
                consume_current(cursor)?;
            }
        }
    }
    // `this spell's additional cost was paid` (CR 601.2b): the announced
    // optional additional cost, bound to its cost by card composition.
    if word_is(cursor, 0, "additional") {
        cursor.enter("condition.cast-choice.additional-cost");
        cursor.consume_phrase(&["additional", "cost"])?;
        let negated = recognize_past_copula(cursor)?;
        cursor.enter("condition.cast-choice.additional-cost.verb");
        cursor.consume("paid")?;
        return Ok(cast_choice_atom(
            CastChoice::AdditionalCostPaid { beheld: None },
            negated,
        ));
    }
    cursor.enter("condition.cast-choice.keyword-cost.keyword");
    let mode = cursor
        .peek()
        .and_then(super::AlternativeCastMode::from_word)
        .ok_or_else(|| {
            cursor.fail(
                "a casting keyword whose paid alternative cost the cast record keeps (surge, spectacle, emerge, sneak, web-slinging)",
            )
        })?;
    consume_current(cursor)?;
    cursor.consume("cost")?;
    let negated = recognize_past_copula(cursor)?;
    cursor.enter("condition.cast-choice.keyword-cost.verb");
    cursor.consume("paid")?;
    Ok(cast_choice_atom(CastChoice::AlternativeMode(mode), negated))
}

/// True at `SOURCE was cast using`.
fn cast_using_atom_starts(cursor: &OracleTokenCursor<'_>, context: &ConditionContext<'_>) -> bool {
    if !super::source_reference_starts_at(
        cursor.position(),
        cursor.peek(),
        context.name_links,
        context.name_failure,
    ) {
        return false;
    }
    let mut trial = cursor.clone();
    super::recognize_source_reference(&mut trial, context.name_links, context.name_failure).is_ok()
        && word_is(&trial, 0, "was")
        && word_is(&trial, 1, "cast")
        && word_is(&trial, 2, "using")
}

/// `this spell was cast using teamwork` (CR 702.194), `... using
/// web-slinging`: how the ability's own source was cast.
fn recognize_cast_using_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-choice.using.subject");
    super::recognize_source_reference(cursor, context.name_links, context.name_failure)?;
    cursor.consume_phrase(&["was", "cast", "using"])?;
    cursor.enter("condition.cast-choice.using.keyword");
    let choice = if word_is(cursor, 0, "teamwork") {
        CastChoice::Teamwork
    } else {
        CastChoice::AlternativeMode(
            cursor
                .peek()
                .and_then(super::AlternativeCastMode::from_word)
                .ok_or_else(|| {
                    cursor.fail("a casting keyword the cast record keeps (teamwork, web-slinging)")
                })?,
        )
    };
    consume_current(cursor)?;
    Ok(cast_choice_atom(choice, false))
}

/// `it's the first combat phase of the turn` (CR 506.1): the turn's
/// combat-phase records counted up to the current one.
fn recognize_combat_phase_ordinal_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.ordinal.combat-phase");
    consume_current(cursor)?;
    cursor.consume("the")?;
    let ordinal = cursor
        .peek()
        .and_then(super::super::parse_ordinal_word)
        .ok_or_else(|| cursor.fail("an ordinal"))?;
    consume_current(cursor)?;
    cursor.consume_phrase(&["combat", "phase", "of", "the", "turn"])?;
    Ok(ConditionAtom::EventHistory(EventHistoryNode {
        pattern: plain_pattern(
            HistoryEvent::CombatPhaseStarted,
            HistoryPlayer::Any,
            None,
            HistoryMeasure::Occurrences,
        ),
        scope: HistoryScope::ThisTurn,
        aggregate: HistoryAggregate::Total,
        operator: NumericComparisonOperator::Equal,
        threshold: ordinal,
    }))
}

/// The subject of a spell-cast ordinal: `it's` / `it is|was` (a pronoun,
/// resolved below) or `this spell is|was` (the ability's own source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SpellOrdinalSubject {
    /// The width of the subject with its copula.
    width: usize,
    pronoun: bool,
}

fn spell_ordinal_subject_at(cursor: &OracleTokenCursor<'_>) -> Option<SpellOrdinalSubject> {
    let copula = |offset| word_is(cursor, offset, "is") || word_is(cursor, offset, "was");
    if contraction_is(cursor, 0, "it", "s") {
        Some(SpellOrdinalSubject {
            width: 1,
            pronoun: true,
        })
    } else if word_is(cursor, 0, "it") && copula(1) {
        Some(SpellOrdinalSubject {
            width: 2,
            pronoun: true,
        })
    } else if word_is(cursor, 0, "this") && word_is(cursor, 1, "spell") && copula(2) {
        Some(SpellOrdinalSubject {
            width: 3,
            pronoun: false,
        })
    } else {
        None
    }
}

/// The width of the caster's cast verb at `offset`: `you cast`, `you've
/// cast`, `you have cast`.
fn controller_cast_verb_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if (word_is(cursor, offset, "you") || contraction_is(cursor, offset, "you", "ve"))
        && word_is(cursor, offset + 1, "cast")
    {
        Some(2)
    } else if word_is(cursor, offset, "you")
        && word_is(cursor, offset + 1, "have")
        && word_is(cursor, offset + 2, "cast")
    {
        Some(3)
    } else {
        None
    }
}

/// `this turn` or `this game` at `offset`: the period a cast ordinal counts.
fn cast_history_period_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<super::CastHistoryPeriod> {
    if !word_is(cursor, offset, "this") {
        return None;
    }
    if word_is(cursor, offset + 1, "turn") {
        Some(super::CastHistoryPeriod::Turn)
    } else if word_is(cursor, offset + 1, "game") {
        Some(super::CastHistoryPeriod::Game)
    } else {
        None
    }
}

/// The lexical shape of `SUBJECT the ORDINAL SPELL-QUERY you['ve] cast this
/// turn|game`: the subject, and the offset of the caster `you` after the
/// query's head noun, before the clause ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SpellOrdinalShape {
    subject: SpellOrdinalSubject,
    you: usize,
    verb_width: usize,
}

fn spell_ordinal_shape(cursor: &OracleTokenCursor<'_>) -> Option<SpellOrdinalShape> {
    let subject = spell_ordinal_subject_at(cursor)?;
    if !word_is(cursor, subject.width, "the")
        || cursor
            .peek_ahead(subject.width + 1)
            .and_then(super::super::parse_ordinal_word)
            .is_none()
    {
        return None;
    }
    let query = subject.width + 2;
    (query + 1..query + 10)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":"))
        })
        .find_map(|offset| {
            let verb_width = controller_cast_verb_width(cursor, offset)?;
            (word_is(cursor, offset - 1, "spell")
                && cast_history_period_at(cursor, offset + verb_width).is_some())
            .then_some(SpellOrdinalShape {
                subject,
                you: offset,
                verb_width,
            })
        })
}

/// `it's the second creature spell you cast this turn` (Vengevine), `this
/// spell is the first spell you've cast this game` (CR 601.2i): the spell's
/// position among its caster's spells of the shared spell query in one
/// period, counted on the cast records up to its own. The spell is the one
/// a cast event observed, or the ability's own source (`this spell`, `it`
/// whose antecedent is the source): a permanent keeps the record of the
/// spell it was, and a spell being cast has the next position.
fn recognize_spell_cast_ordinal_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    shape: SpellOrdinalShape,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.ordinal.spell.subject");
    let you = cursor.position() + shape.you;
    let event_spell = context
        .program
        .is_some_and(|program| program.effects.frame.event_spell)
        || cursor
            .binding_environment()
            .is_some_and(|environment| environment.frame.event_spell);
    let spell = if shape.subject.pronoun && event_spell {
        super::CastSpellReference::EventSpell
    } else if shape.subject.pronoun {
        cursor.enter("condition.ordinal.spell.antecedent");
        let object = super::resolve_object_anaphor(&mut cursor.clone(), context)?;
        cursor.require(
            object == super::ConditionObjectReference::SOURCE,
            "a cast event that records the spell `it` names, or `it` naming the ability's own source",
        )?;
        super::CastSpellReference::Source(super::LocalObjectReference::SourceSelf)
    } else {
        super::CastSpellReference::Source(super::LocalObjectReference::SourceSelf)
    };
    for _ in 0..shape.subject.width {
        consume_current(cursor)?;
    }
    cursor.consume("the")?;
    cursor.enter("condition.ordinal.spell.ordinal");
    let ordinal = cursor
        .peek()
        .and_then(super::super::parse_ordinal_word)
        .ok_or_else(|| cursor.fail("an ordinal"))?;
    consume_current(cursor)?;
    cursor.enter("condition.ordinal.spell.query");
    let query = cursor.bounded(you, |cursor| {
        super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
            .into_spell_cast_query(cursor)
    })?;
    cursor.require(
        query.caster.is_none()
            && query.predicate.has_domain(ObjectKind::Spell)
            && query.predicate.supports_domain(ObjectKind::Spell),
        "an explicit spell-domain query whose caster is the history's subject",
    )?;
    cursor.enter("condition.ordinal.spell.history");
    for _ in 0..shape.verb_width {
        consume_current(cursor)?;
    }
    let period = cursor.require_value(
        cast_history_period_at(cursor, 0),
        "`this turn` or `this game`",
    )?;
    consume_current(cursor)?;
    consume_current(cursor)?;
    Ok(ConditionAtom::SpellCastOrdinal(
        super::SpellCastOrdinalNode {
            spell,
            ordinal,
            predicate: object_filter(query.predicate, ObjectKind::Spell),
            period,
        },
    ))
}

/// The offset of `was countered` after `a|an SPELL-QUERY ...`, before the
/// clause ends. Lexical lookahead only.
fn countered_spell_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !(word_is(cursor, 0, "a") || word_is(cursor, 0, "an")) {
        return None;
    }
    (2..16)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":"))
        })
        .find(|offset| {
            word_is(cursor, *offset, "was")
                && cursor.peek_ahead(offset + 1).is_some_and(|raw| {
                    is_verb_form(raw, VerbLemma::Counter, VerbForm::PastParticiple)
                })
        })
        .filter(|copula| (1..*copula).any(|offset| word_is(cursor, offset, "spell")))
}

/// The controller relation of `a spell or ability PLAYER controlled|controls`.
fn recognize_counterer_controller(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<HistoryPlayer> {
    cursor.enter("condition.history.countered.by");
    cursor.consume_phrase(&["by", "a", "spell", "or", "ability"])?;
    cursor.enter("condition.history.countered.by.controller");
    let player = if word_is(cursor, 0, "you") {
        cursor.consume("you")?;
        HistoryPlayer::Controller
    } else {
        cursor.consume_phrase(&["an", "opponent"])?;
        HistoryPlayer::Opponent
    };
    let verb = cursor
        .peek()
        .filter(|raw| {
            raw.eq_ignore_ascii_case("controlled")
                || raw.eq_ignore_ascii_case("controls")
                || raw.eq_ignore_ascii_case("control")
        })
        .ok_or_else(|| cursor.fail("`controlled`"))?
        .to_owned();
    cursor.consume(&verb)?;
    Ok(player)
}

/// `a creature spell you cast this turn was countered [by a spell or ability
/// an opponent controlled]` (CR 701.6): the spell-countered history of the
/// shared spell query, whose cast relation names the caster the record
/// keeps and whose optional agent names the controller of the countering
/// spell or ability. A spell countered this turn was cast this turn (the
/// stack is empty when a step ends, CR 500.2), so the period is the turn.
fn recognize_countered_spell_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
    copula: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.countered.subject");
    let period = (1..copula)
        .find(|offset| word_is(cursor, *offset, "this") && word_is(cursor, offset + 1, "turn"))
        .map(|offset| cursor.position() + offset);
    let copula = cursor.position() + copula;
    consume_current(cursor)?;
    let query_end = period.unwrap_or(copula);
    cursor.enter("condition.history.countered.query");
    let query = cursor.bounded(query_end, |cursor| {
        super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
            .into_spell_cast_query(cursor)
    })?;
    cursor.require(
        query.predicate.has_domain(ObjectKind::Spell)
            && query.predicate.supports_domain(ObjectKind::Spell),
        "an explicit spell-domain query",
    )?;
    let player = match query.caster {
        None => HistoryPlayer::Any,
        Some(super::SpellCasterScope::AbilityController) => HistoryPlayer::Controller,
        Some(super::SpellCasterScope::OpponentOfAbilityController) => HistoryPlayer::Opponent,
        Some(_) => {
            return Err(cursor.fail("a spell cast by you, an opponent or any player"));
        }
    };
    cursor.enter("condition.history.countered.period");
    if period.is_some() {
        cursor.consume_phrase(&["this", "turn"])?;
    }
    cursor.enter("condition.history.countered.copula");
    cursor.consume("was")?;
    consume_current(cursor)?;
    let counterer_controller = if word_is(cursor, 0, "by") {
        Some(recognize_counterer_controller(cursor)?)
    } else {
        None
    };
    if period.is_none() {
        cursor.enter("condition.history.countered.scope");
        cursor.consume_phrase(&["this", "turn"])?;
    }
    Ok(ConditionAtom::EventHistory(EventHistoryNode {
        pattern: EventHistoryPattern {
            event: HistoryEvent::SpellCountered,
            player,
            object: object_filter(query.predicate, ObjectKind::Spell),
            measure: HistoryMeasure::Occurrences,
            qualifiers: HistoryQualifiers {
                counterer_controller,
                ..HistoryQualifiers::default()
            },
        },
        scope: HistoryScope::ThisTurn,
        aggregate: HistoryAggregate::Total,
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        threshold: 1,
    }))
}

/// `you have a full party` (CR 700.8): a party of four.
fn recognize_full_party_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player.party");
    cursor.consume_phrase(&["you", "have", "a", "full", "party"])?;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Player(PlayerStateMeasure::PartySize),
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        right: ConditionNumber::Integer(4),
    }))
}

/// `you have max speed`: a speed of four or more (Start your engines!).
fn recognize_max_speed_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player.max-speed");
    cursor.consume_phrase(&["you", "have", "max", "speed"])?;
    let speed = crate::oracle::counter_name::CounterName::from_parts(["speed"])
        .ok_or_else(|| cursor.fail("the speed counter name"))?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        ConditionPlayerSubject::Controller,
        PlayerStateMeasure::PlayerCounters(speed),
        CountThreshold::at_least(4),
    )))
}

/// `you have six or more unspent [COLOR] mana` (CR 106.4): the mana in the
/// controller's pool compared with a fixed threshold. `None` when the
/// counted noun is not unspent mana.
fn recognize_unspent_mana_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<MachineResult<ConditionAtom>> {
    let mut trial = cursor.clone();
    trial.consume_phrase(&["you", "have"]).ok()?;
    let threshold = recognize_count_threshold(&mut trial, false).ok()?;
    if !super::unspent_mana_count::unspent_mana_count_starts(&trial) {
        return None;
    }
    let symbol = match super::unspent_mana_count::recognize_unspent_mana_pool(&mut trial) {
        Ok(symbol) => symbol,
        Err(failure) => return Some(Err(failure)),
    };
    *cursor = trial;
    let (operator, value) = threshold_comparison(threshold);
    Some(Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::Quantity(Box::new(
            super::NumericQuantity::UnspentMana { symbol },
        ))),
        operator,
        right: ConditionNumber::Integer(value),
    })))
}

/// Lexical lookahead for `you have at least N life more than your starting
/// life total`.
fn life_beyond_starting_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 2, "at")
        && word_is(cursor, 3, "least")
        && word_is(cursor, 5, "life")
        && word_is(cursor, 6, "more")
        && word_is(cursor, 7, "than")
        && word_is(cursor, 8, "your")
        && word_is(cursor, 9, "starting")
}

/// `you have at least 7 life more than your starting life total`: the
/// controller's life total minus their starting life total (CR 103.4,
/// 119.1) compared with N, over the shared player numeric facts.
fn recognize_life_beyond_starting_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player.life-beyond-starting");
    cursor.consume_phrase(&["you", "have"])?;
    let threshold = recognize_count_threshold(cursor, false)?;
    cursor.require(
        threshold.operator == ThresholdOperator::AtLeast,
        "`at least N life more than` your starting life total",
    )?;
    cursor.consume_phrase(&["life", "more", "than"])?;
    cursor.enter("condition.player.life-beyond-starting.reference");
    let starting = super::recognize_player_numeric_fact(cursor)?;
    cursor.require(
        starting
            == super::NumericExpression::PlayerFact {
                player: super::LocalPlayerReference::Controller,
                fact: super::PlayerNumericFact::StartingLifeTotal,
            },
        "your starting life total",
    )?;
    let life = super::NumericExpression::PlayerFact {
        player: super::LocalPlayerReference::Controller,
        fact: super::PlayerNumericFact::LifeTotal,
    };
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(super::NumericExpression::subtract(life, starting)),
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        right: ConditionNumber::Integer(threshold.value),
    }))
}

/// `you control your commander` (CR 903.3): the controlled-permanent count
/// of the shared `your commander` predicate (the commander designation and
/// the controller's ownership).
fn recognize_controls_your_commander_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.controls-permanent.your-commander");
    cursor.consume_phrase(&["you", "control"])?;
    let predicate = super::recognize_your_commander(cursor)?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        ConditionPlayerSubject::Controller,
        PlayerStateMeasure::ControlledPermanents {
            predicate,
            exclude_source: false,
        },
        CountThreshold::at_least(1),
    )))
}

/// The player subject and zone of `your|a ZONE has`.
fn zone_card_count_subject_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(ConditionPlayerSubject, PlayerCardZone)> {
    let subject = if word_is(cursor, 0, "your") {
        ConditionPlayerSubject::Controller
    } else if word_is(cursor, 0, "a") {
        ConditionPlayerSubject::Quantified {
            quantifier: super::PlayerQuantifier::Some,
            population: super::PlayerPopulation::Players,
        }
    } else {
        return None;
    };
    let zone = if word_is(cursor, 1, "library") {
        PlayerCardZone::Library
    } else if word_is(cursor, 1, "graveyard") {
        PlayerCardZone::Graveyard
    } else if word_is(cursor, 1, "hand") {
        PlayerCardZone::Hand
    } else {
        return None;
    };
    word_is(cursor, 2, "has").then_some((subject, zone))
}

/// Lexical lookahead for `your|a ZONE has ... in it`.
fn zone_card_count_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    zone_card_count_subject_at(cursor).is_some()
        && (3..10)
            .take_while(|offset| {
                cursor
                    .peek_ahead(offset - 1)
                    .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":"))
            })
            .any(|offset| word_is(cursor, offset, "in") && word_is(cursor, offset + 1, "it"))
}

/// `your library has no cards in it`, `a graveyard has twenty or more cards
/// in it` (CR 401.1, 404.1): the cards of the shared card selector in that
/// player's zone, compared with the shared threshold; `a ZONE` is some
/// player's.
fn recognize_zone_card_count_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.player.zone-card-count");
    let (subject, zone) = zone_card_count_subject_at(cursor)
        .ok_or_else(|| cursor.fail("`your|a library|graveyard|hand has`"))?;
    for _ in 0..3 {
        consume_current(cursor)?;
    }
    cursor.enter("condition.player.zone-card-count.threshold");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.player.zone-card-count.cards");
    let singular = threshold.value == 1 && threshold.operator != ThresholdOperator::AtMost;
    let predicate = recognize_search_card_selector(cursor, !singular)?;
    cursor.enter("condition.player.zone-card-count.anaphor");
    cursor.consume_phrase(&["in", "it"])?;
    Ok(ConditionAtom::Compare(ConditionComparison::measured(
        subject,
        PlayerStateMeasure::CardsInZone { zone, predicate },
        threshold,
    )))
}

/// Lexical lookahead for `the top card of your library|graveyard is`.
fn top_card_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "the")
        && word_is(cursor, 1, "top")
        && word_is(cursor, 2, "card")
        && word_is(cursor, 3, "of")
        && word_is(cursor, 4, "your")
        && (word_is(cursor, 5, "library") || word_is(cursor, 5, "graveyard"))
        && word_is(cursor, 6, "is")
}

/// `the top card of your library is a Goblin card`, `... is black`, `the
/// top card of your graveyard is a creature card` (CR 401.1, 404.1): the
/// shared card selector, or a color adjective, over that top card.
fn recognize_top_card_atom(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ConditionAtom> {
    use crate::oracle::characteristic_vocabulary::lookup_card_color;
    cursor.enter("condition.top-card.zone");
    cursor.consume_phrase(&["the", "top", "card", "of", "your"])?;
    let zone = if word_is(cursor, 0, "library") {
        super::TopCardZone::Library
    } else {
        super::TopCardZone::Graveyard
    };
    consume_current(cursor)?;
    cursor.consume("is")?;
    cursor.enter("condition.top-card.predicate");
    let ends_after_one = cursor.peek_ahead(1).is_none_or(|raw| {
        matches!(
            raw.to_ascii_lowercase().as_str(),
            "," | "." | ";" | "and" | "or"
        )
    });
    let predicate = match cursor.peek().and_then(lookup_card_color) {
        Some(color) if ends_after_one => {
            consume_current(cursor)?;
            ObjectPredicate::Color(color)
        }
        _ => {
            cursor.require(
                word_is(cursor, 0, "a") || word_is(cursor, 0, "an"),
                "`a`/`an` before the card noun, or a color",
            )?;
            consume_current(cursor)?;
            recognize_search_card_selector(cursor, false)?
        }
    };
    Ok(ConditionAtom::TopCard(super::TopCardConditionNode {
        player: ConditionPlayerSubject::Controller,
        zone,
        predicate,
    }))
}

/// Lexical lookahead for `COLOR is the most common color`.
fn most_common_color_atom_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
        .is_some()
        && word_is(cursor, 1, "is")
        && word_is(cursor, 2, "the")
        && word_is(cursor, 3, "most")
        && word_is(cursor, 4, "common")
        && word_is(cursor, 5, "color")
}

/// `red is the most common color among all permanents or is tied for most
/// common` (CR 105.1): the color's count among the permanents is at least
/// (or, without the tie, strictly greater than) every other color's.
fn recognize_most_common_color_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.color-rank.color");
    let color = cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
        .ok_or_else(|| cursor.fail("a color"))?;
    consume_current(cursor)?;
    cursor.consume_phrase(&["is", "the", "most", "common", "color", "among"])?;
    cursor.enter("condition.color-rank.collection");
    cursor.consume_phrase(&["all", "permanents"])?;
    cursor.enter("condition.color-rank.tie");
    let tie_allowed = super::recognize_superlative_tie(cursor, Some("is"))?;
    if tie_allowed {
        cursor.consume_phrase(&["most", "common"])?;
    }
    Ok(ConditionAtom::MostCommonColor(super::MostCommonColorNode {
        color,
        predicate: ObjectPredicate::ObjectKind(ObjectKind::Permanent),
        tie_allowed,
    }))
}

/// After `PLAYER was|were dealt` or `PLAYER has|have been dealt`: `[N or
/// more] [combat|noncombat] damage this turn` (CR 120.3). A lower bound
/// over a player population reads one player's total.
fn recognize_dealt_damage_history(
    cursor: &mut OracleTokenCursor<'_>,
    player: HistoryPlayer,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.damage");
    let threshold = if word_is(cursor, 0, "damage")
        || word_is(cursor, 0, "combat")
        || word_is(cursor, 0, "noncombat")
    {
        CountThreshold::at_least(1)
    } else {
        recognize_count_threshold(cursor, false)?
    };
    cursor.enter("condition.history.damage.kind");
    let combat_damage = if word_is(cursor, 0, "combat") {
        consume_current(cursor)?;
        Some(true)
    } else if word_is(cursor, 0, "noncombat") {
        consume_current(cursor)?;
        Some(false)
    } else {
        None
    };
    cursor.consume("damage")?;
    let scope = recognize_history_scope(cursor)?;
    let aggregate = history_aggregate(cursor, player, threshold)?;
    Ok(history_node(
        EventHistoryPattern {
            event: HistoryEvent::DamageDealtToPlayer,
            player,
            object: None,
            measure: HistoryMeasure::Amount,
            qualifiers: HistoryQualifiers {
                combat_damage,
                ..HistoryQualifiers::default()
            },
        },
        scope,
        aggregate,
        threshold,
    ))
}
