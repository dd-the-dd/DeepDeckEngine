//! Player-state propositions of conditions and their player subject.
//!
//! A condition such as `an opponent has eight or more cards in their
//! graveyard` composes three independent parts: a player subject (`you`, or a
//! quantified population such as `an opponent`, `each player`, `no opponent`;
//! CR 102.2-102.3), a verb frame owned by that subject (`controls`, `has`,
//! `has cast`, `has drawn`), and a typed amount over one reusable measure of
//! that player's state (controlled permanents through the shared object query,
//! life total, player counters, cards in one of their zones, spells cast or
//! cards drawn this turn). Every parent that reads a condition program
//! (`as long as`, sentence `if`, intervening `if`, activation restrictions,
//! entry exceptions) reaches these atoms through the one condition atom
//! reader, which types each proposition as `Compare(measure, op, value)` of
//! its player subject; no parent recombines a subject with a measure on its
//! own.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    ObjectKind, ObjectPredicate, recognize_counter_name, recognize_object_query,
    recognize_search_card_selector,
};
use crate::oracle::counter_name::CounterName;

/// How a fixed count threshold compares with the measured amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ThresholdOperator {
    AtLeast,
    AtMost,
    /// `exactly N`: the measured amount equals the value.
    Exactly,
}

/// `N or more`, `at least N`, `a`/`an` (at least one), `no` (at most zero),
/// `N or fewer|less`, `at most N`, `exactly N`: one bounded comparison with
/// a fixed value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CountThreshold {
    pub operator: ThresholdOperator,
    pub value: i64,
}

impl CountThreshold {
    pub(in crate::oracle::canonical) const fn at_least(value: i64) -> Self {
        Self {
            operator: ThresholdOperator::AtLeast,
            value,
        }
    }

    /// True when exactly one object satisfies the threshold's lower bound,
    /// so the following noun is singular (`a card`, `one card`).
    fn singular(self) -> bool {
        self.value == 1
            && matches!(
                self.operator,
                ThresholdOperator::AtLeast | ThresholdOperator::Exactly
            )
    }
}

/// The quantifier of a player population (CR 102.2 opponents, CR 102.1 players).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerQuantifier {
    /// `an opponent`, `a player`, `any player`: at least one member.
    Some,
    /// `each opponent`, `each player`: every member.
    Every,
    /// `no opponent`, `no player`: no member.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerPopulation {
    /// The opponents of the ability's controller.
    Opponents,
    /// Every player still in the game.
    Players,
}

/// The player a player-state proposition is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionPlayerSubject {
    /// `you`: the ability's controller.
    Controller,
    Quantified {
        quantifier: PlayerQuantifier,
        population: PlayerPopulation,
    },
    /// `your opponents` taken together (CR 102.3): one measure summed over
    /// every opponent of the controller, not a per-player quantifier.
    OpponentsTogether,
    /// `that player`: the one player the binding environment names (the
    /// player the triggering event records, CR 603.2), never guessed.
    EventPlayer,
    /// `defending player` in a static combat restriction: the defending
    /// player of the combat the restriction is checked for (CR 506.2,
    /// 508.1c, 509.1b), bound by the runtime at each check.
    DefendingPlayer,
    /// `its controller` (CR 108.4): the controller of one object a condition
    /// resolved through the shared antecedent resolver, read live while it
    /// is that object and as last known information after it left.
    ObjectController(super::PermanentEffectReference),
    /// `attacking player` in a static block restriction: the active player,
    /// who attacks in that turn's combat (CR 506.2). Only the static combat
    /// restriction frame names it.
    AttackingPlayer,
}

impl ConditionPlayerSubject {
    const fn is_controller(self) -> bool {
        matches!(self, Self::Controller)
    }
}

/// `that player` / `defending player` / `its controller` as the subject of
/// a condition: the one mapping from the binding environment's player
/// reference to a condition subject. A player the program declared (`target
/// player`) and an owner relation have no condition lowering yet and fail
/// explicitly instead of being read as another player.
pub(in crate::oracle::canonical) fn recognize_condition_player_subject(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionPlayerSubject> {
    let environment = super::installed_binding_environment(cursor);
    match super::recognize_condition_player_reference(cursor, &environment)? {
        super::BoundPlayerReference::EventPlayer => Ok(ConditionPlayerSubject::EventPlayer),
        super::BoundPlayerReference::DefendingPlayer => Ok(ConditionPlayerSubject::DefendingPlayer),
        super::BoundPlayerReference::ObjectRelation {
            relation: super::ObjectPlayerRelation::Controller,
            object,
        } => Ok(ConditionPlayerSubject::ObjectController(object)),
        _ => {
            cursor.enter("condition.bound-player.binding");
            Err(cursor.fail(
                "the player the triggering event records or an object's controller; a declared player is not read by a condition",
            ))
        }
    }
}

/// A zone holding the cards of one player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerCardZone {
    Hand,
    Graveyard,
    /// CR 401.1.
    Library,
}

/// One measured fact about the subject player, compared with a threshold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerStateMeasure {
    /// Permanents the player controls matching the shared object query;
    /// `exclude_source` for `another`/`other` (CR 201.5).
    ControlledPermanents {
        predicate: ObjectPredicate,
        exclude_source: bool,
    },
    /// The player's life total (CR 119.1).
    Life,
    /// Counters of one kind on the player (CR 122.1, e.g. poison).
    PlayerCounters(CounterName),
    /// Cards in one of the player's zones matching the shared card selector.
    CardsInZone {
        zone: PlayerCardZone,
        predicate: ObjectPredicate,
    },
    /// Spells the player cast this turn matching the shared spell query;
    /// `None` counts every spell.
    SpellsCastThisTurn(Option<ObjectPredicate>),
    /// Cards the player drew this turn.
    CardsDrawnThisTurn,
    /// The size of the player's party (CR 700.8): up to one each of
    /// Cleric, Rogue, Warrior and Wizard among the creatures they control.
    PartySize,
    /// The recorded actions of the player this turn, counted together
    /// (`you've scried or surveilled this turn`, `you've rolled three or
    /// more dice this turn`): one count per scry, surveil, die or loyalty
    /// activation (`game_state_condition.rs`).
    ActionsPerformedThisTurn(Vec<super::PerformedPlayerAction>),
    /// The damage the ability's source dealt to the player this turn (`it
    /// has dealt 10 or more damage to that player this turn`, CR 120.1):
    /// the sum of the source's damage records to that player.
    DamageDealtBySourceThisTurn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerStateProposition {
    pub measure: PlayerStateMeasure,
    pub threshold: CountThreshold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerStateConditionNode {
    pub subject: ConditionPlayerSubject,
    pub proposition: PlayerStateProposition,
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

fn quantified_subject_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(PlayerQuantifier, PlayerPopulation)> {
    let population = if word_is(cursor, 1, "opponent") {
        PlayerPopulation::Opponents
    } else if word_is(cursor, 1, "player") {
        PlayerPopulation::Players
    } else {
        return None;
    };
    let quantifier = match cursor.peek()?.to_ascii_lowercase().as_str() {
        "an" if population == PlayerPopulation::Opponents => PlayerQuantifier::Some,
        "a" if population == PlayerPopulation::Players => PlayerQuantifier::Some,
        "any" => PlayerQuantifier::Some,
        "each" => PlayerQuantifier::Every,
        "no" => PlayerQuantifier::None,
        _ => return None,
    };
    Some((quantifier, population))
}

/// The shared quantified player head at the cursor (`an opponent`, `a
/// player`, `any player`, `each opponent`, `no player`), two tokens long.
/// Parents that read another verb after it (an `unless` payer) reuse this
/// one grammar instead of their own word list.
pub(in crate::oracle::canonical) fn quantified_player_head(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(PlayerQuantifier, PlayerPopulation)> {
    quantified_subject_at(cursor)
}

/// True at `your opponents control`, the collective subject of a summed count.
pub(in crate::oracle::canonical) fn collective_opponents_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "your") && word_is(cursor, 1, "opponents") && word_is(cursor, 2, "control")
}

/// `your opponents control N QUERY`: permanents controlled by any opponent,
/// counted together.
pub(in crate::oracle::canonical) fn recognize_collective_opponents_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateConditionNode> {
    cursor.enter("condition.player.collective-subject");
    cursor.consume_phrase(&["your", "opponents", "control"])?;
    Ok(PlayerStateConditionNode {
        subject: ConditionPlayerSubject::OpponentsTogether,
        proposition: recognize_controlled_permanents_proposition(cursor)?,
    })
}

/// True at a quantified player subject followed by a verb this reader owns:
/// `an opponent controls`, `each player has`, `no opponent controls`. Other
/// verbs (`an opponent lost life`, `a player cast`) stay with their readers.
pub(in crate::oracle::canonical) fn quantified_player_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    quantified_subject_at(cursor).is_some()
        && (word_is(cursor, 2, "controls") || word_is(cursor, 2, "has"))
}

/// Reads a quantified player subject and its proposition.
pub(in crate::oracle::canonical) fn recognize_quantified_player_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateConditionNode> {
    cursor.enter("condition.player.subject");
    let (quantifier, population) =
        quantified_subject_at(cursor).ok_or_else(|| cursor.fail("a quantified player subject"))?;
    consume_current(cursor)?;
    consume_current(cursor)?;
    let subject = ConditionPlayerSubject::Quantified {
        quantifier,
        population,
    };
    cursor.enter("condition.player.verb");
    let proposition = if word_is(cursor, 0, "controls") {
        cursor.consume("controls")?;
        recognize_controlled_permanents_proposition(cursor)?
    } else {
        cursor.consume("has")?;
        recognize_player_possession_proposition(cursor, subject)?
    };
    Ok(PlayerStateConditionNode {
        subject,
        proposition,
    })
}

/// After `has`/`have` (and `you've`): a history verb (`cast`, `drawn`) or a
/// possessed amount (life, counters, cards in a zone). The subject decides
/// the possessive agreement of the zone (`your` or `their`).
pub(in crate::oracle::canonical) fn recognize_player_possession_proposition(
    cursor: &mut OracleTokenCursor<'_>,
    subject: ConditionPlayerSubject,
) -> MachineResult<PlayerStateProposition> {
    cursor.enter("condition.player.possession");
    if word_is(cursor, 0, "cast") {
        cursor.consume("cast")?;
        return recognize_spells_cast_proposition(cursor);
    }
    if word_is(cursor, 0, "drawn") {
        cursor.consume("drawn")?;
        cursor.enter("condition.player.drawn.amount");
        let threshold = recognize_count_threshold(cursor, true)?;
        cursor.enter("condition.player.drawn.noun");
        // `more than one card`: the noun agrees with the stated number, not
        // with the bound the threshold keeps.
        cursor.require(
            word_is(cursor, 0, "card") || word_is(cursor, 0, "cards"),
            "`card` or `cards` after a drawn amount",
        )?;
        consume_current(cursor)?;
        cursor.enter("condition.player.drawn.duration");
        cursor.consume_phrase(&["this", "turn"])?;
        return Ok(PlayerStateProposition {
            measure: PlayerStateMeasure::CardsDrawnThisTurn,
            threshold,
        });
    }
    cursor.enter("condition.player.possession.amount");
    let numeric_amount =
        !(word_is(cursor, 0, "a") || word_is(cursor, 0, "an") || word_is(cursor, 0, "no"));
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.player.possession.noun");
    if word_is(cursor, 0, "life") {
        cursor.enter("condition.player.life.amount");
        cursor.require(numeric_amount, "a numeric life threshold")?;
        cursor.consume("life")?;
        return Ok(PlayerStateProposition {
            measure: PlayerStateMeasure::Life,
            threshold,
        });
    }
    let counter_noun =
        |offset| word_is(cursor, offset, "counter") || word_is(cursor, offset, "counters");
    let lexical_counter = cursor.peek_token().is_some_and(|token| {
        matches!(
            token.token_type.as_str(),
            "counterNamePart" | "counterValue"
        )
    });
    if lexical_counter || counter_noun(1) {
        cursor.enter("condition.player.counters.name");
        // A counter word the lexicon does not classify (`poison`) is still
        // an opaque one-word counter name when `counter(s)` follows it.
        let counter = if lexical_counter {
            recognize_counter_name(cursor)?
        } else {
            let raw = cursor.peek().expect("the counter noun follows").to_string();
            consume_current(cursor)?;
            CounterName::from_parts([raw.as_str()])
                .ok_or_else(|| cursor.fail("a non-empty counter name"))?
        };
        cursor.enter("condition.player.counters.noun");
        cursor.consume(if threshold.singular() {
            "counter"
        } else {
            "counters"
        })?;
        cursor.enter("condition.player.counters.relation");
        cursor.require(
            !word_is(cursor, 0, "on"),
            "counters on the player, not on an object",
        )?;
        return Ok(PlayerStateProposition {
            measure: PlayerStateMeasure::PlayerCounters(counter),
            threshold,
        });
    }
    let predicate = recognize_search_card_selector(cursor, !threshold.singular())?;
    cursor.enter("condition.player.cards.zone");
    cursor.consume("in")?;
    if word_is(cursor, 0, "your") || word_is(cursor, 0, "their") {
        cursor.enter("condition.player.cards.possessive");
        cursor.require(
            word_is(cursor, 0, "your") == subject.is_controller(),
            "the zone possessive that agrees with the condition's player subject",
        )?;
        consume_current(cursor)?;
    } else {
        cursor.enter("condition.player.cards.bare-zone");
        cursor.require(
            word_is(cursor, 0, "hand"),
            "`hand` without a possessive, or a possessive zone",
        )?;
    }
    cursor.enter("condition.player.cards.zone-noun");
    let zone = if word_is(cursor, 0, "hand") {
        PlayerCardZone::Hand
    } else if word_is(cursor, 0, "graveyard") {
        PlayerCardZone::Graveyard
    } else {
        return Err(cursor.fail("`hand` or `graveyard`"));
    };
    consume_current(cursor)?;
    Ok(PlayerStateProposition {
        measure: PlayerStateMeasure::CardsInZone { zone, predicate },
        threshold,
    })
}

/// `[N or more | a | no] QUERY` after `controls`: the shared permanent query.
pub(in crate::oracle::canonical) fn recognize_controlled_permanents_proposition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateProposition> {
    cursor.enter("condition.player.controls.amount");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.player.controls.query");
    let query = recognize_object_query(cursor)?;
    cursor.require(
        query.controller.is_none(),
        "a permanent query without its own controller relation",
    )?;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent),
        "a predicate valid for a battlefield permanent",
    )?;
    Ok(PlayerStateProposition {
        measure: PlayerStateMeasure::ControlledPermanents {
            predicate: query.predicate,
            exclude_source: false,
        },
        threshold,
    })
}

/// `cast a QUERY spell this turn` / `cast N or more spells this turn`. A
/// filtered count has no evaluator yet; a filtered presence and an unfiltered
/// count are distinct supported propositions.
pub(in crate::oracle::canonical) fn recognize_spells_cast_proposition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateProposition> {
    cursor.enter("condition.player.cast.amount");
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.player.cast.query");
    let query = super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
        .into_spell_cast_query(cursor)?;
    cursor.require(
        query.caster.is_none(),
        "one caster relation, supplied by the condition's player subject",
    )?;
    cursor.require(
        query.predicate.is_in_domain(ObjectKind::Spell),
        "an explicit spell-domain query",
    )?;
    let predicate = (query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Spell))
        .then_some(query.predicate);
    cursor.enter("condition.player.cast.filtered-count");
    cursor.require(
        predicate.is_none() || threshold == CountThreshold::at_least(1),
        "an unfiltered spell count, or the presence of one filtered spell",
    )?;
    cursor.enter("condition.player.cast.duration");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(PlayerStateProposition {
        measure: PlayerStateMeasure::SpellsCastThisTurn(predicate),
        threshold,
    })
}

/// The width of a simple-past cast verb of a player subject at `offset`
/// (`cast`, `didn't cast`, `did not cast`) and whether it is negated.
/// Lexical lookahead only.
pub(in crate::oracle::canonical) fn past_cast_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, bool)> {
    let didnt = cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case("didn't"));
    if word_is(cursor, offset, "cast") {
        Some((1, false))
    } else if didnt && word_is(cursor, offset + 1, "cast") {
        Some((2, true))
    } else if word_is(cursor, offset, "did")
        && word_is(cursor, offset + 1, "not")
        && word_is(cursor, offset + 2, "cast")
    {
        Some((3, true))
    } else {
        None
    }
}

/// `that player cast a spell this turn`, `that player didn't cast a
/// creature spell this turn` (CR 601.2i): the simple past of the cast
/// history the possessive form (`has cast`) reads; the negation is the
/// complementary threshold of the same count.
pub(in crate::oracle::canonical) fn recognize_past_cast_proposition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateProposition> {
    cursor.enter("condition.player.past-cast");
    let (width, negated) = past_cast_verb_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`cast`, `didn't cast` or `did not cast`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    let mut proposition = recognize_spells_cast_proposition(cursor)?;
    if negated {
        cursor.enter("condition.player.past-cast.negation");
        proposition.threshold = match proposition.threshold {
            CountThreshold {
                operator: ThresholdOperator::AtLeast,
                value,
            } if value >= 1 => CountThreshold {
                operator: ThresholdOperator::AtMost,
                value: value - 1,
            },
            _ => {
                return Err(
                    cursor.fail("a lower-bounded spell count whose negation is one bounded count")
                );
            }
        };
    }
    Ok(proposition)
}

/// Reads a fixed count threshold. `allow_article` admits `a`/`an` as at
/// least one; `no` is at most zero. A declared variable is not a threshold.
pub(in crate::oracle::canonical) fn recognize_count_threshold(
    cursor: &mut OracleTokenCursor<'_>,
    allow_article: bool,
) -> MachineResult<CountThreshold> {
    cursor.enter("condition.threshold.start");
    if allow_article && (word_is(cursor, 0, "a") || word_is(cursor, 0, "an")) {
        consume_current(cursor)?;
        return Ok(CountThreshold::at_least(1));
    }
    if word_is(cursor, 0, "no") {
        cursor.consume("no")?;
        return Ok(CountThreshold {
            operator: ThresholdOperator::AtMost,
            value: 0,
        });
    }
    // `fewer than N` is at most N - 1, `more than N` at least N + 1.
    if (word_is(cursor, 0, "fewer")
        || word_is(cursor, 0, "less")
        || word_is(cursor, 0, "more")
        || word_is(cursor, 0, "greater"))
        && word_is(cursor, 1, "than")
    {
        let upper = word_is(cursor, 0, "fewer") || word_is(cursor, 0, "less");
        consume_current(cursor)?;
        cursor.consume("than")?;
        let value = recognize_threshold_value(cursor)?;
        return Ok(if upper {
            cursor.require(value >= 1, "a positive bound after `fewer than`")?;
            CountThreshold {
                operator: ThresholdOperator::AtMost,
                value: value - 1,
            }
        } else {
            CountThreshold::at_least(value + 1)
        });
    }
    if word_is(cursor, 0, "exactly") {
        cursor.consume("exactly")?;
        let value = recognize_threshold_value(cursor)?;
        return Ok(CountThreshold {
            operator: ThresholdOperator::Exactly,
            value,
        });
    }
    if word_is(cursor, 0, "at") {
        cursor.consume("at")?;
        cursor.enter("condition.threshold.bound");
        let operator = if word_is(cursor, 0, "least") {
            ThresholdOperator::AtLeast
        } else if word_is(cursor, 0, "most") {
            ThresholdOperator::AtMost
        } else {
            return Err(cursor.fail("`least` or `most` after `at`"));
        };
        consume_current(cursor)?;
        let value = recognize_threshold_value(cursor)?;
        return Ok(CountThreshold { operator, value });
    }
    let value = recognize_threshold_value(cursor)?;
    cursor.enter("condition.threshold.direction");
    cursor.consume("or")?;
    let operator = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("more" | "greater" | "higher") => ThresholdOperator::AtLeast,
        Some("fewer" | "less" | "lower") => ThresholdOperator::AtMost,
        _ => return Err(cursor.fail("`more`, `greater`, `fewer` or `less`")),
    };
    consume_current(cursor)?;
    Ok(CountThreshold { operator, value })
}

fn recognize_threshold_value(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    cursor.enter("condition.threshold.value");
    let value = cursor
        .peek()
        .filter(|raw| !raw.eq_ignore_ascii_case("a") && !raw.eq_ignore_ascii_case("an"))
        .and_then(|raw| {
            raw.parse::<i64>()
                .ok()
                .or_else(|| parse_number_word(raw))
                // `exactly zero cards in hand`: the empty count.
                .or_else(|| raw.eq_ignore_ascii_case("zero").then_some(0))
        })
        .ok_or_else(|| cursor.fail("a fixed nonnegative threshold"))?;
    cursor.require(value >= 0, "a fixed nonnegative threshold")?;
    consume_current(cursor)?;
    Ok(value)
}

/// The players a comparative measure is compared with: `than you` (the
/// ability's controller) or `than each other player` (every other player
/// of the game, CR 102.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ComparedPlayers {
    Controller,
    EachOtherPlayer,
}

/// `controls more QUERY than PLAYERS`, `has less life than PLAYERS`: one
/// measure of the subject compared with the same measure of other players,
/// a dynamic threshold rather than a fixed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ComparativeProposition {
    pub measure: PlayerStateMeasure,
    pub operator: super::NumericComparisonOperator,
    pub other: ComparedPlayers,
}

/// Lexical lookahead at a player verb (`controls`, `control`, `has`,
/// `have`) followed by a comparative (`more`, `fewer`, `less`) that is not
/// a fixed threshold (`more than three`).
pub(in crate::oracle::canonical) fn comparative_proposition_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    ["controls", "control", "has", "have"]
        .iter()
        .any(|verb| word_is(cursor, offset, verb))
        && ["more", "fewer", "less"]
            .iter()
            .any(|comparative| word_is(cursor, offset + 1, comparative))
        && !word_is(cursor, offset + 2, "than")
}

/// Reads `VERB more|fewer|less MEASURE than (you | each other player)`.
/// `controls` measures permanents of the shared object query; `has`
/// measures life or cards in a zone of the subject.
pub(in crate::oracle::canonical) fn recognize_comparative_proposition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ComparativeProposition> {
    cursor.enter("condition.player.comparative-proposition.verb");
    let possession = word_is(cursor, 0, "has") || word_is(cursor, 0, "have");
    cursor.require(
        possession || word_is(cursor, 0, "controls") || word_is(cursor, 0, "control"),
        "`controls` or `has` before a comparative",
    )?;
    consume_current(cursor)?;
    cursor.enter("condition.player.comparative-proposition.direction");
    let operator = if word_is(cursor, 0, "more") {
        super::NumericComparisonOperator::GreaterThan
    } else if word_is(cursor, 0, "fewer") || word_is(cursor, 0, "less") {
        super::NumericComparisonOperator::LessThan
    } else {
        return Err(cursor.fail("`more`, `fewer` or `less`"));
    };
    consume_current(cursor)?;
    cursor.enter("condition.player.comparative-proposition.measure");
    let measure = if possession {
        recognize_comparative_possession(cursor)?
    } else {
        let query = recognize_object_query(cursor)?;
        cursor.require(
            query.controller.is_none(),
            "a permanent query without its own controller relation",
        )?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a predicate valid for a battlefield permanent",
        )?;
        PlayerStateMeasure::ControlledPermanents {
            predicate: query.predicate,
            exclude_source: false,
        }
    };
    cursor.enter("condition.player.comparative-proposition.than");
    cursor.consume("than")?;
    cursor.enter("condition.player.comparative-proposition.other");
    let other = if word_is(cursor, 0, "you") {
        cursor.consume("you")?;
        consume_elided_auxiliary(cursor)?;
        ComparedPlayers::Controller
    } else {
        cursor.consume_phrase(&["each", "other", "player"])?;
        ComparedPlayers::EachOtherPlayer
    };
    Ok(ComparativeProposition {
        measure,
        operator,
        other,
    })
}

/// `life`, `cards in hand`, `cards in their hand|graveyard`: a measure a
/// comparative possession reads for every compared player.
pub(in crate::oracle::canonical) fn recognize_comparative_possession(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateMeasure> {
    if word_is(cursor, 0, "life") {
        cursor.consume("life")?;
        return Ok(PlayerStateMeasure::Life);
    }
    cursor.consume("cards")?;
    cursor.consume("in")?;
    if word_is(cursor, 0, "their") {
        cursor.consume("their")?;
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

/// `than you do`: the auxiliary restating the compared verb by ellipsis
/// (`has more life than you do` is `than you have`). It adds no meaning and
/// is consumed only directly after `than you`.
fn consume_elided_auxiliary(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if word_is(cursor, 0, "do") {
        cursor.enter("condition.player.comparative-proposition.elided-auxiliary");
        cursor.consume("do")?;
    }
    Ok(())
}

/// One measure of a player compared with the same measure of the ability's
/// controller, with an optional fixed margin (CR 102.1): `more life than
/// you`, `at least two more cards in hand than you do`, `at least two fewer
/// creature cards in their graveyard than you do`. It reads `member OPERATOR
/// controller + margin`: `more` is `>` with margin 0, `fewer`/`less` is `<`
/// with margin 0, `at least N more` is `>=` with margin N and `at least N
/// fewer` is `<=` with margin -N. The member is the player a relative
/// predicate restricts (a population member or a target candidate); the
/// compared player is always `you`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ControllerComparison {
    pub measure: PlayerStateMeasure,
    pub operator: super::NumericComparisonOperator,
    pub margin: i64,
}

/// Lexical lookahead at `offset`: a player verb (`controls`, `control`,
/// `has`, `have`) followed by `more|fewer|less` (not a fixed `more than N`)
/// or by `at least N more|fewer|less`. Dispatch hint only.
pub(in crate::oracle::canonical) fn controller_comparison_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    ["controls", "control", "has", "have"]
        .iter()
        .any(|verb| word_is(cursor, offset, verb))
        && controller_comparison_body_starts(cursor, offset + 1)
}

/// The comparison after its verb (or after `with`) at `offset`:
/// `more|fewer|less` not followed by `than`, or `at least N more|fewer|less`.
pub(in crate::oracle::canonical) fn controller_comparison_body_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    let direction = |at: usize| {
        ["more", "fewer", "less"]
            .iter()
            .any(|word| word_is(cursor, at, word))
    };
    (direction(offset) && !word_is(cursor, offset + 1, "than"))
        || (word_is(cursor, offset, "at")
            && word_is(cursor, offset + 1, "least")
            && cursor
                .peek_ahead(offset + 2)
                .is_some_and(|raw| raw.parse::<i64>().is_ok() || parse_number_word(raw).is_some())
            && direction(offset + 3))
}

/// Reads `VERB [at least N] more|fewer|less MEASURE than you [do]` (see
/// [`ControllerComparison`]). `controls` measures the permanents of the
/// shared object query; `has` measures life or the cards of the shared card
/// selector in the member's hand or graveyard. Another compared player
/// (`than each other player`, `than they do`) is not this comparison and
/// fails at `than`'s complement.
pub(in crate::oracle::canonical) fn recognize_controller_comparison(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ControllerComparison> {
    cursor.enter("condition.player.controller-comparison.verb");
    let possession = word_is(cursor, 0, "has") || word_is(cursor, 0, "have");
    cursor.require(
        possession || word_is(cursor, 0, "controls") || word_is(cursor, 0, "control"),
        "`controls` or `has` before a comparison with you",
    )?;
    consume_current(cursor)?;
    recognize_controller_comparison_body(cursor, possession)
}

/// The comparison after its verb, or after `with` (`opponents with more
/// life than you`, a possession): see [`recognize_controller_comparison`].
pub(in crate::oracle::canonical) fn recognize_controller_comparison_body(
    cursor: &mut OracleTokenCursor<'_>,
    possession: bool,
) -> MachineResult<ControllerComparison> {
    cursor.enter("condition.player.controller-comparison.margin");
    let margin = if word_is(cursor, 0, "at") {
        cursor.consume_phrase(&["at", "least"])?;
        let value = recognize_threshold_value(cursor)?;
        cursor.require(value > 0, "a positive margin after `at least`")?;
        Some(value)
    } else {
        None
    };
    cursor.enter("condition.player.controller-comparison.direction");
    let greater = if word_is(cursor, 0, "more") {
        true
    } else if word_is(cursor, 0, "fewer") || word_is(cursor, 0, "less") {
        false
    } else {
        return Err(cursor.fail("`more`, `fewer` or `less`"));
    };
    consume_current(cursor)?;
    cursor.enter("condition.player.controller-comparison.measure");
    let measure = if possession {
        recognize_compared_possession(cursor)?
    } else {
        let query = recognize_object_query(cursor)?;
        cursor.require(
            query.controller.is_none() && !query.exclude_source,
            "a permanent query without its own controller relation or source exclusion",
        )?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a predicate valid for a battlefield permanent",
        )?;
        PlayerStateMeasure::ControlledPermanents {
            predicate: query.predicate,
            exclude_source: false,
        }
    };
    cursor.enter("condition.player.controller-comparison.than");
    cursor.consume("than")?;
    cursor.enter("condition.player.controller-comparison.other");
    cursor.consume("you")?;
    consume_elided_auxiliary(cursor)?;
    use super::NumericComparisonOperator as Operator;
    let (operator, margin) = match (greater, margin) {
        (true, None) => (Operator::GreaterThan, 0),
        (false, None) => (Operator::LessThan, 0),
        (true, Some(margin)) => (Operator::GreaterThanOrEqual, margin),
        (false, Some(margin)) => (Operator::LessThanOrEqual, -margin),
    };
    Ok(ControllerComparison {
        measure,
        operator,
        margin,
    })
}

/// `life`, or `[CARD-QUALIFIERS] cards in [their] hand|graveyard`: the
/// possessed measure a comparison with you reads for both players. The cards
/// are the shared card selector's (`creature cards`).
pub(in crate::oracle::canonical) fn recognize_compared_possession(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerStateMeasure> {
    if word_is(cursor, 0, "life") {
        cursor.consume("life")?;
        return Ok(PlayerStateMeasure::Life);
    }
    let predicate = recognize_search_card_selector(cursor, true)?;
    cursor.enter("condition.player.controller-comparison.zone");
    cursor.consume("in")?;
    if word_is(cursor, 0, "their") {
        cursor.consume("their")?;
    }
    let zone = if word_is(cursor, 0, "hand") {
        PlayerCardZone::Hand
    } else if word_is(cursor, 0, "graveyard") {
        PlayerCardZone::Graveyard
    } else {
        return Err(cursor.fail("`hand` or `graveyard`"));
    };
    consume_current(cursor)?;
    Ok(PlayerStateMeasure::CardsInZone { zone, predicate })
}

/// True at `a player has|controls more|fewer ... than each other player`.
pub(in crate::oracle::canonical) fn extremum_comparative_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "a")
        && word_is(cursor, 1, "player")
        && comparative_proposition_starts(cursor, 2)
}

/// `a player has more life than each other player`: some player's measure
/// exceeds every other player's, which holds exactly when one single player
/// has the greatest measure (the least for `fewer`/`less`). The atom
/// compares the number of players at that extremum with one.
pub(in crate::oracle::canonical) fn recognize_extremum_comparative_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::ConditionAtom> {
    cursor.enter("condition.player.extremum-comparative.subject");
    cursor.consume_phrase(&["a", "player"])?;
    let proposition = recognize_comparative_proposition(cursor)?;
    cursor.enter("condition.player.extremum-comparative.other");
    cursor.require(
        proposition.other == ComparedPlayers::EachOtherPlayer,
        "`than each other player` after a quantified player subject",
    )?;
    let extremum = if proposition.operator == super::NumericComparisonOperator::GreaterThan {
        super::PlayerExtremum::Greatest
    } else {
        super::PlayerExtremum::Least
    };
    Ok(super::ConditionAtom::Compare(super::ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: super::ConditionNumber::Expression(super::NumericExpression::Quantity(Box::new(
            super::NumericQuantity::PlayersAtExtremum {
                measure: proposition.measure,
                extremum,
            },
        ))),
        operator: super::NumericComparisonOperator::Equal,
        right: super::ConditionNumber::Integer(1),
    }))
}

#[cfg(test)]
#[path = "player_condition_tests.rs"]
mod tests;
