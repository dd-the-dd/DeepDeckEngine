//! The one condition language (CR 603.4, 608.2c, 611.3a, 118.12).
//!
//! Every condition parent (`as long as`, a sentence `If`, an intervening
//! `if`, `unless`, and the `if ..., ` envelopes of family parents) reads its
//! Boolean program through the same atom reader
//! (`recognize_condition_atom`), subject first. Atoms belong to a small set
//! of families:
//!
//! ```text
//! Compare(Num, op, Num, player subject)   counts, life, X, power, ...
//! ObjectSatisfies(BindingRef, Pred)       the source, a target, a bound card
//!   ObjectZone(BindingRef, zones)         `is still on the battlefield`
//!   ObjectControl(BindingRef)             `you controlled that permanent`
//! EventHistory(Pattern, scope)            this-turn / last-turn event counts
//! CastFact                                kicked, cast, cast from a zone
//! ActionOutcome                           `if you can't`, `if you don't`
//! TurnOwnership                           `it's [not] your|their turn`
//! PlayerDesignation(holder)               enduring story, completed dungeon,
//!                                         the monarch, the starting player
//! ```
//!
//! A parent declares which families its evaluation moment can resolve
//! (`ConditionScope`); an atom outside that allow-list is an explicit
//! failure, never an approximation.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    BooleanConditionNode, ChoiceBinding, ConditionContext, ConditionObjectReference,
    ConditionPlayerSubject, ControlledCountDirection, ControlledPermanentCountConditionNode,
    CountThreshold, LocalObjectReference, LocalPlayerReference, NumericAtom,
    NumericComparisonOperator, NumericExpression, ObjectKind, ObjectPredicate,
    PermanentEffectReference, PlayerStateMeasure, ThresholdOperator,
    recognize_card_type_union_selector, recognize_condition_atom, recognize_numeric_atom,
    recognize_object_query,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// A Boolean program over the one atom grammar.
pub(in crate::oracle::canonical) type ConditionNode = BooleanConditionNode<ConditionAtom>;

/// The families of the condition language. A parent's scope is an
/// allow-list over these families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionFamily {
    Compare,
    ObjectSatisfies,
    EventHistory,
    CastFact,
    ActionOutcome,
    TurnOwnership,
    PlayerDesignation,
}

/// The evaluation moment of a condition parent, which decides the atom
/// families it can resolve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionScope {
    /// `as long as`, activation and entry restrictions (CR 611.3a): a state
    /// evaluated continuously, without a cast record or a previous action.
    Static,
    /// A sentence `If` of an effect program (CR 608.2c): every family.
    Program,
    /// The intervening `if` of a triggered ability (CR 603.4): no earlier
    /// action of the program exists yet.
    TriggerGuard,
    /// `unless CONDITION`: a state condition (a payment is another branch).
    Unless,
    /// A family parent's `if ..., ` envelope that composes exactly one family.
    Only(ConditionFamily),
}

impl ConditionScope {
    /// Whether the scope resolves `atom`: its family, or a cast record the
    /// source permanent keeps (the mana spent to cast it, CR 601.2h), which
    /// a continuously evaluated or `unless` condition can still read.
    pub(in crate::oracle::canonical) fn allows_atom(self, atom: &ConditionAtom) -> bool {
        // The objects an earlier action affected exist only in a program.
        if atom.reads_action_result() {
            return self == Self::Program;
        }
        // The resolving ability's own record exists only while it resolves;
        // the mana its earlier resolutions added is already read as the
        // triggered ability is put on the stack (CR 603.4).
        if atom.reads_ability_history() {
            return self == Self::Program
                || (self == Self::TriggerGuard && atom.reads_only_trigger_guard_ability_history());
        }
        // A spell's ordinal is read on the spell a cast event observed;
        // only a parent that binds that event can resolve it. The source's
        // own ordinal is also a record the spell keeps (a permanent it
        // became, or the spell being cast, whose ordinal is the next one),
        // which a cast-time permission reads as a state.
        if let ConditionAtom::SpellCastOrdinal(node) = atom {
            return matches!(self, Self::Program | Self::TriggerGuard)
                || (matches!(node.spell, CastSpellReference::Source(_)) && self == Self::Static);
        }
        self.allows(atom.family())
            || (matches!(self, Self::Static | Self::Unless) && atom.is_source_cast_record())
    }

    pub(in crate::oracle::canonical) fn allows(self, family: ConditionFamily) -> bool {
        match self {
            Self::Program => true,
            Self::TriggerGuard => family != ConditionFamily::ActionOutcome,
            Self::Static | Self::Unless => !matches!(
                family,
                ConditionFamily::ActionOutcome | ConditionFamily::CastFact
            ),
            Self::Only(only) => family == only,
        }
    }

    pub(in crate::oracle::canonical) fn refusal(self) -> &'static str {
        match self {
            Self::Program => "a condition of the effect program",
            Self::TriggerGuard => {
                "an intervening-if condition (no earlier action of the program exists yet)"
            }
            Self::Static => "a continuously evaluated state condition",
            Self::Unless => "an `unless` state condition",
            Self::Only(_) => "the one condition family this parent composes",
        }
    }
}

/// One atom of the condition language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionAtom {
    /// `Compare(Num, op, Num)` read for one player subject.
    Compare(ConditionComparison),
    /// `ObjectSatisfies(BindingRef, Pred)`: a referenced object tested with
    /// the shared object predicate.
    ObjectSatisfies(ReferencedObjectConditionNode),
    /// `EventHistory(Pattern, scope)` compared with a count.
    EventHistory(EventHistoryNode),
    /// A fact recorded when the source spell was cast.
    CastFact(CastFactNode),
    /// The outcome of an earlier action or optional payment of the program.
    ActionOutcome(ActionOutcomeNode),
    /// `it's [not] your turn`.
    TurnOwnership(ControllerTurnPropositionNode),
    /// `it's [not] their turn`, `it's an opponent's turn`: the turn of a
    /// player other than the controller (CR 102.1, 500.1).
    PlayerTurn(PlayerTurnNode),
    /// A designation a player holds (CR 309.7, enduring story, CR 724 the
    /// monarch, CR 103.1 the starting player).
    PlayerDesignation(PlayerDesignationNode),
    /// The zone a referenced object is in (`this creature is on the
    /// battlefield`, CR 400.1): typed zones, never an object predicate.
    ObjectZone(ObjectZoneConditionNode),
    /// `you control|controlled it`, `you didn't control that permanent`:
    /// the referenced object's controller is the ability's controller (CR
    /// 108.4), read as last known information once it left (CR 608.2h).
    ObjectControl(ObjectControlConditionNode),
    /// A choice the caster made for the ability's own source as it was cast
    /// (`the gift was promised`, `its surge cost was paid`, `this spell was
    /// cast using teamwork`), kept by the permanent it became.
    CastChoice(CastChoiceNode),
    /// `it's the second creature spell you cast this turn`: the position of
    /// the spell a cast event observed among its caster's spells of a query
    /// this turn (CR 601.2i), fixed when it was cast.
    SpellCastOrdinal(SpellCastOrdinalNode),
    /// `the top card of your library is a Goblin card` (CR 401.1, 404.1):
    /// the shared card predicate over the top card of one player's ordered
    /// zone. An empty zone has no top card, so the atom is false.
    TopCard(TopCardConditionNode),
    /// `red is the most common color among all permanents or is tied for
    /// most common`: a color's rank among the colors of a permanent query
    /// (CR 105.1), compared with every other color.
    MostCommonColor(MostCommonColorNode),
    /// A state of the game a player-condition reader owns
    /// (`game_state_condition.rs`): the current phase of a player's turn,
    /// the Ring-bearer a temptation chose.
    GameState(super::GameStateConditionNode),
}

impl ConditionAtom {
    pub(in crate::oracle::canonical) fn family(&self) -> ConditionFamily {
        match self {
            Self::Compare(_) => ConditionFamily::Compare,
            Self::ObjectSatisfies(_) | Self::ObjectZone(_) | Self::ObjectControl(_) => {
                ConditionFamily::ObjectSatisfies
            }
            Self::EventHistory(_) | Self::SpellCastOrdinal(_) => ConditionFamily::EventHistory,
            Self::CastFact(_) | Self::CastChoice(_) => ConditionFamily::CastFact,
            Self::TopCard(_) => ConditionFamily::ObjectSatisfies,
            Self::MostCommonColor(_) => ConditionFamily::Compare,
            Self::ActionOutcome(_) => ConditionFamily::ActionOutcome,
            Self::TurnOwnership(_) | Self::PlayerTurn(_) => ConditionFamily::TurnOwnership,
            Self::PlayerDesignation(_) => ConditionFamily::PlayerDesignation,
            Self::GameState(node) => node.family(),
        }
    }

    /// Kicker status is chosen as the spell is cast (CR 702.33d); targets in
    /// a branch it governs are required only if the spell was kicked.
    pub(in crate::oracle::canonical) fn depends_on_cast_choice(&self) -> bool {
        // A promised gift, a paid teamwork or alternative cost is chosen as
        // the spell is cast (CR 601.2b-f) like kicker.
        matches!(
            self,
            Self::CastFact(CastFactNode {
                fact: CastFact::Kicked,
                ..
            }) | Self::CastChoice(_)
        )
    }

    /// Whether the atom counts the controller's permanents other than the
    /// ability's own source (`another`, `other`).
    pub(in crate::oracle::canonical) fn excludes_source(&self) -> bool {
        let excludes = |number: &ConditionNumber| {
            matches!(
                number,
                ConditionNumber::Player(PlayerStateMeasure::ControlledPermanents {
                    exclude_source: true,
                    ..
                })
            )
        };
        match self {
            Self::Compare(comparison) => excludes(&comparison.left) || excludes(&comparison.right),
            _ => false,
        }
    }

    /// A cast fact the source keeps after it resolved: the mana spent to
    /// cast the ability's own source.
    pub(in crate::oracle::canonical) fn is_source_cast_record(&self) -> bool {
        // The permanent a spell became keeps whether it was cast, whether
        // from a hand, the mana spent and the choices made as it was cast
        // (CR 601.2a, 601.2h): an entry replacement (`enters with a counter
        // if you cast it from your hand`) and a continuous condition read
        // that record of the source itself.
        matches!(
            self,
            Self::CastFact(CastFactNode {
                spell: CastSpellReference::Source(_),
                fact: CastFact::ManaSpent { .. }
                    | CastFact::Cast {
                        zone: None | Some(SourceCastZone::Hand),
                        ..
                    },
            }) | Self::CastChoice(_)
        )
    }

    /// Whether the atom reads the result of the instruction before it.
    pub(in crate::oracle::canonical) fn reads_previous_action(&self) -> bool {
        matches!(
            self,
            Self::ActionOutcome(ActionOutcomeNode::PreviousActionImpossible)
        )
    }

    /// Whether the atom reads the resolving ability's own record (its
    /// resolutions or activations this turn).
    pub(in crate::oracle::canonical) fn reads_ability_history(&self) -> bool {
        matches!(
            self,
            Self::Compare(ConditionComparison { left, right, .. })
                if [left, right].into_iter().any(|number| matches!(
                    number,
                    ConditionNumber::Expression(expression)
                        if super::reads_ability_history(expression)
                ))
        )
    }

    /// Whether every ability record the atom reads is one a triggered
    /// ability being put on the stack already reads (`if you haven't added
    /// mana with this ability this turn`).
    pub(in crate::oracle::canonical) fn reads_only_trigger_guard_ability_history(&self) -> bool {
        matches!(
            self,
            Self::Compare(ConditionComparison { left, right, .. })
                if [left, right].into_iter().all(|number| match number {
                    ConditionNumber::Expression(expression) => {
                        !super::reads_ability_history(expression)
                            || super::reads_trigger_guard_ability_history(expression)
                    }
                    _ => true,
                })
        )
    }

    /// Whether the atom counts the objects an earlier action affected
    /// (`a land card was milled this way`), which only the program lowering
    /// binds.
    pub(in crate::oracle::canonical) fn reads_action_result(&self) -> bool {
        matches!(
            self,
            Self::Compare(ConditionComparison { left, right, .. })
                if matches!(left, ConditionNumber::ActionResultObjects(_))
                    || matches!(right, ConditionNumber::ActionResultObjects(_))
        )
    }
}

/// Whether any atom of the program satisfies `test`.
pub(in crate::oracle::canonical) fn condition_any(
    condition: &ConditionNode,
    test: &impl Fn(&ConditionAtom) -> bool,
) -> bool {
    match condition {
        BooleanConditionNode::Atom(atom) => test(atom),
        BooleanConditionNode::And(operands) | BooleanConditionNode::Or(operands) => {
            operands.iter().any(|operand| condition_any(operand, test))
        }
        BooleanConditionNode::Not(operand) => condition_any(operand, test),
    }
}

/// `Compare(left, operator, right)` where every player measure is read for
/// `subject`: the controller, or each member of a quantified population.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ConditionComparison {
    pub subject: ConditionPlayerSubject,
    pub left: ConditionNumber,
    pub operator: NumericComparisonOperator,
    pub right: ConditionNumber,
}

impl ConditionComparison {
    /// `subject` has `measure` within `threshold`.
    pub(in crate::oracle::canonical) fn measured(
        subject: ConditionPlayerSubject,
        measure: PlayerStateMeasure,
        threshold: CountThreshold,
    ) -> Self {
        let (operator, value) = threshold_comparison(threshold);
        Self {
            subject,
            left: ConditionNumber::Player(measure),
            operator,
            right: ConditionNumber::Integer(value),
        }
    }
}

/// The comparison a fixed threshold states.
pub(in crate::oracle::canonical) fn threshold_comparison(
    threshold: CountThreshold,
) -> (NumericComparisonOperator, i64) {
    match threshold.operator {
        ThresholdOperator::AtLeast => (
            NumericComparisonOperator::GreaterThanOrEqual,
            threshold.value,
        ),
        ThresholdOperator::AtMost => (NumericComparisonOperator::LessThanOrEqual, threshold.value),
        ThresholdOperator::Exactly => (NumericComparisonOperator::Equal, threshold.value),
    }
}

/// `greater than A or B`, `less than A or B`: a coordinated right operand
/// of a strict comparison. The left side is compared with each disjunct
/// (`the amount of mana spent ... is greater than this creature's power or
/// this creature's toughness`, CR 702.191a), so `L > A or L > B` is `L >
/// least(A, B)` and `L < A or L < B` is `L < greatest(A, B)`; neither needs
/// a Boolean branch of its own.
///
/// The disjunct is read transactionally by the shared numeric expression
/// grammar and must close the condition (`,`, `.`, `;` or the end): an
/// `or` that opens another proposition (`or you control ...`, `or X is
/// ...`) stays with the parent's Boolean list. `equal to A or B` and the
/// non-strict relations are not this operand and are left untouched.
pub(in crate::oracle::canonical) fn coordinated_strict_comparison_operand(
    cursor: &mut OracleTokenCursor<'_>,
    operator: NumericComparisonOperator,
    first: NumericExpression,
) -> NumericExpression {
    let strict = matches!(
        operator,
        NumericComparisonOperator::GreaterThan | NumericComparisonOperator::LessThan
    );
    if !strict
        || !cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
    {
        return first;
    }
    let mut trial = cursor.clone();
    trial.enter("condition.comparison.coordinated-operand");
    if trial.consume("or").is_err() {
        return first;
    }
    let Ok(second) = super::recognize_numeric_expression(&mut trial, None) else {
        return first;
    };
    if !trial
        .peek()
        .is_none_or(|raw| matches!(raw, "," | "." | ";"))
    {
        return first;
    }
    *cursor = trial;
    let operands = vec![first, second];
    NumericExpression::Quantity(Box::new(
        if operator == NumericComparisonOperator::GreaterThan {
            super::NumericQuantity::Least(operands)
        } else {
            super::NumericQuantity::Greatest(operands)
        },
    ))
}

/// One operand of a comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionNumber {
    Integer(i64),
    /// The shared numeric expression grammar (`X`, `that creature's power`).
    Expression(NumericExpression),
    /// A measure of the comparison's player subject.
    Player(PlayerStateMeasure),
    /// The greatest value of a measure among the opponents of the subject.
    GreatestOpponent(PlayerStateMeasure),
    /// The least value of a measure among the opponents of the subject.
    LeastOpponent(PlayerStateMeasure),
    /// A measure of the ability's controller whatever the comparison's
    /// subject (`that player controls more lands than you`).
    ControllerMeasure(PlayerStateMeasure),
    /// The objects the action before the condition affected, restated by
    /// verb and noun (`a land card was milled this way`, CR 608.2c). Only a
    /// program position binds it; elsewhere it is an explicit failure.
    ActionResultObjects(super::ActionResultReferenceNode),
    /// The tokens the creation an earlier step of the program wrote created
    /// (`If you didn't create a token this way`, CR 111.1, 608.2c): none
    /// when that creation was not performed (a declined or gated
    /// instruction creates nothing). The program lowering binds the
    /// creation (`bind_created_token_readers`).
    CreatedTokens,
}

/// The object an object condition tests, with its predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ReferencedObjectConditionNode {
    pub object: ConditionObjectReference,
    pub predicate: ObjectPredicate,
}

/// The typed event of a history pattern. Each kind is one recorded game
/// event; the pattern's fields say whose and which object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryEvent {
    /// CR 601.2i: a spell became cast.
    SpellCast,
    /// CR 121.1.
    CardDrawn,
    /// CR 119.3.
    LifeGained,
    LifeLost,
    /// CR 120.3: damage dealt to the player (the event's player).
    DamageDealtToPlayer,
    /// CR 120.3: damage dealt to a permanent (the event's object; the
    /// record has no player).
    DamageDealtToPermanent,
    /// CR 508.1a: a creature was declared as an attacker.
    AttackerDeclared,
    /// CR 700.4.
    PermanentDied,
    /// CR 603.6c.
    PermanentLeftBattlefield,
    /// CR 603.6a.
    PermanentEntered,
    /// CR 701.23.
    LibrarySearched,
    /// CR 119.3: a life gain or a life loss (`gained or lost life`).
    LifeChanged,
    /// CR 701.21: the sacrifice record keeps the permanent's type line.
    PermanentSacrificed,
    /// CR 701.9.
    CardDiscarded,
    /// CR 702.29: cycling a card.
    CardCycled,
    /// CR 111.1: the creation record keeps the token's type line.
    TokenCreated,
    /// CR 122.1: counters put on a permanent; the event's player is the
    /// permanent's controller, the actor a related player.
    CountersPlaced,
    /// CR 305.1.
    LandPlayed,
    /// Cards put into a graveyard from anywhere (one arrival record per
    /// move, with each card's type line). Descending reads this record.
    CardsPutIntoGraveyard,
    /// CR 506.1: a combat phase began (`the first combat phase of the turn`
    /// is the turn's first such record).
    CombatPhaseStarted,
    /// CR 700.13: a player committed a crime.
    CrimeCommitted,
    /// A card left a graveyard (CR 400.7): one record per card, whose
    /// player is the graveyard's owner and whose object is the card.
    CardLeftGraveyard,
    /// CR 406.1: a card (never a token, CR 111.7) was put into exile, one
    /// record per card, whose player is the card's owner.
    CardPutIntoExile,
    /// CR 701.6: a spell was countered. The record keeps the spell's caster
    /// (the pattern's player) and the controller of the spell or ability
    /// that countered it.
    SpellCountered,
}

/// The casting mode a cast record keeps (`a spell was warped`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryCastMode {
    Warp,
}

/// The zone a departing permanent was put into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryDestination {
    Hand,
}

/// Qualifiers of a history pattern beyond its player and object: each one
/// is an exact recorded field of the event, never inferred.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct HistoryQualifiers {
    /// `another`: the event object is not the ability's source.
    pub exclude_source: bool,
    /// The counter kind of a counter placement.
    pub counter: Option<crate::oracle::counter_name::CounterName>,
    /// The control relation of the permanent that received counters (the
    /// pattern's player is then the player who put them).
    pub recipient_controller: Option<HistoryPlayer>,
    /// The casting mode of a cast record.
    pub cast_mode: Option<HistoryCastMode>,
    /// The pattern's player reads a departing card's owner (`put into your
    /// graveyard`, CR 404.2), not the permanent's controller.
    pub zone_owner: bool,
    /// The recorded destination of a departure.
    pub destination: Option<HistoryDestination>,
    /// The zone a recorded spell was cast from (`cast a spell from your
    /// hand`, CR 601.2a).
    pub cast_zone: Option<SourceCastZone>,
    /// Whether recorded damage was combat damage (`dealt noncombat damage`,
    /// CR 510.2 combat damage).
    pub combat_damage: Option<bool>,
    /// The control relation of the damage source as it dealt the damage
    /// (`by a source that was under your control`, CR 702.76a): the
    /// recorded `sourceControllerId`, never the damaged player.
    pub source_controller: Option<HistoryPlayer>,
    /// The damage source was a commander as it dealt the damage (CR
    /// 702.173a); the record keeps that status.
    pub source_commander: bool,
    /// The event object is the ability's own source (`damage was dealt to
    /// it this turn`, `a counter was put on CARDNAME this turn`).
    pub object_is_source: bool,
    /// The controller of the spell or ability that countered the spell
    /// (`countered by a spell or ability an opponent controlled`, CR
    /// 701.6): the recorded `counterSourceControllerId`.
    pub counterer_controller: Option<HistoryPlayer>,
}

/// The player relation of the event's player (the actor, the recipient of
/// damage, or the controller of a permanent that moved).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryPlayer {
    Any,
    Controller,
    Opponent,
}

/// What a history pattern counts per matching event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryMeasure {
    /// One per event.
    Occurrences,
    /// The event's amount (life, damage).
    Amount,
    /// The cards of one arrival record that satisfy the object predicate.
    Cards,
    /// The number of objects one record states (the counters a placement
    /// put, CR 122.1).
    Count,
    /// The power an attacker had as it was declared (`attacked with
    /// creatures with total power 6 or greater`, CR 508.1).
    Power,
    /// The mana value a spell had as it was cast, its announced X included
    /// (`the total mana value of spells you've cast this turn`, CR 202.3e).
    ManaValue,
}

/// The turn a history pattern reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryScope {
    ThisTurn,
    /// The turn immediately before the current one (`last turn`).
    LastTurn,
    /// The current combat phase (`this combat`, CR 506.1): the records since
    /// the latest combat phase of this turn began.
    ThisCombat,
    /// Every record of the current game (`this game`): the history a player
    /// accumulates from the game's first turn (CR 103.8 ends the pregame).
    ThisGame,
}

/// How the per-event measure is aggregated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HistoryAggregate {
    /// Summed over every matching event.
    Total,
    /// Summed per player, then the greatest per-player sum (`a player cast
    /// two or more spells`: one player did).
    GreatestPerPlayer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EventHistoryPattern {
    pub event: HistoryEvent,
    pub player: HistoryPlayer,
    /// The event object's predicate; `None` for every object of the event.
    pub object: Option<ObjectPredicate>,
    pub measure: HistoryMeasure,
    pub qualifiers: HistoryQualifiers,
}

/// `EventHistory(Pattern, scope)` compared with a fixed count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EventHistoryNode {
    pub pattern: EventHistoryPattern,
    pub scope: HistoryScope,
    pub aggregate: HistoryAggregate,
    pub operator: NumericComparisonOperator,
    pub threshold: i64,
}

/// `EventHistory(Pattern, scope)` counted instead of compared: a numeric
/// expression (`for each spell you've cast this turn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EventHistoryCountNode {
    pub pattern: EventHistoryPattern,
    pub scope: HistoryScope,
    pub aggregate: HistoryAggregate,
}

/// The zone a spell was cast from (CR 601.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SourceCastZone {
    Hand,
    Graveyard,
    Exile,
}

/// How much mana was spent to cast a spell (CR 601.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ManaSpentAmount {
    /// Each listed mana was spent at least its count of times (`{R}{R}`,
    /// `{R}{G}`, `at least three red mana`), in `ManaSpentAmount::SYMBOLS`
    /// order.
    Symbols([u8; 6]),
    /// The total mana spent compared with a fixed value (`five or more
    /// mana`, `no mana`).
    Total {
        operator: NumericComparisonOperator,
        value: i64,
    },
    /// At least this much mana of one color, whichever color it is (`at
    /// least three mana of the same color`, CR 105.1, 601.2h).
    SameColor(u8),
    /// At least one mana a permanent of this subtype produced (`mana from a
    /// Treasure`, CR 106.3).
    ProducedBy(&'static str),
    /// The colored mana spent, all five colors together, compared with a
    /// fixed value (`no colored mana`, `two or more colored mana`; colorless
    /// is not a color, CR 105.1).
    Colored {
        operator: NumericComparisonOperator,
        value: i64,
    },
}

impl ManaSpentAmount {
    /// The mana a cast record distinguishes: the five colors and colorless.
    pub(in crate::oracle::canonical) const SYMBOLS: [&'static str; 6] =
        ["W", "U", "B", "R", "G", "C"];
}

/// The spell a cast fact is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastSpellReference {
    /// The ability's own source (`this spell`, `it` denoting the source).
    Source(LocalObjectReference),
    /// The spell a cast event observed (`that spell`, `it` after `Whenever
    /// you cast a spell`).
    EventSpell,
    /// The permanent a triggering event observed (`it` after `Whenever a
    /// creature enters`): the cast record the permanent keeps of the spell
    /// it was (CR 601.2a, 400.7 keeps it only for that permanent).
    /// `by_controller` reads `you cast it`: the spell's controller cast it
    /// (CR 601.2a) and the resolving spell put it onto the battlefield under
    /// that player's control (CR 608.3a), so the caster is the player who
    /// controls the permanent the record belongs to; `it was cast` reads the
    /// record alone. Only a permanent remembers whether it was cast from a
    /// hand; any other origin is not kept for it.
    ObservedPermanent {
        object: PermanentEffectReference,
        by_controller: bool,
    },
    /// A singular target the program declared (`Counter target spell if no
    /// mana was spent to cast it`): the cast record of the targeted spell,
    /// or of the permanent a targeted spell became (CR 601.2h), read while
    /// the program resolves.
    DeclaredTarget(super::TargetBinding),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastFact {
    /// CR 702.33d.
    Kicked,
    /// CR 601.2h: the mana spent to cast the spell; `negated` reads
    /// `wasn't spent`.
    ManaSpent {
        amount: ManaSpentAmount,
        negated: bool,
    },
    /// The source was cast; from `zone` when present. `negated` is the
    /// negated record: `anywhere other than ZONE`, `wasn't cast`, `you
    /// didn't cast it [from ZONE]` (CR 601.2a).
    Cast {
        zone: Option<SourceCastZone>,
        negated: bool,
    },
    /// `you cast this spell during your main phase` (Addendum): the spell
    /// was cast while its caster was the active player in a main phase.
    CastDuringMainPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastFactNode {
    pub spell: CastSpellReference,
    pub fact: CastFact,
}

/// The casting mode of an alternative cost a casting keyword grants (CR
/// 118.9): the runtime records the mode it was cast with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AlternativeCastMode {
    /// CR 702.117a.
    Surge,
    /// CR 702.137a.
    Spectacle,
    /// CR 702.119a.
    Emerge,
    /// Sneak.
    Sneak,
    /// CR 702.188a.
    WebSlinging,
    /// CR 702.76a.
    Prowl,
    /// CR 702.173a.
    Freerunning,
}

impl AlternativeCastMode {
    /// The keyword word (`surge`, `web-slinging`) that names the mode.
    pub(in crate::oracle::canonical) fn from_word(raw: &str) -> Option<Self> {
        let raw = raw.to_ascii_lowercase();
        Some(match raw.as_str() {
            "surge" => Self::Surge,
            "spectacle" => Self::Spectacle,
            "emerge" => Self::Emerge,
            "sneak" => Self::Sneak,
            "web-slinging" => Self::WebSlinging,
            "prowl" => Self::Prowl,
            "freerunning" => Self::Freerunning,
            _ => return None,
        })
    }

    /// The `alternativeCostMode` the casting keyword lowering declares.
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Surge => "surge",
            Self::Spectacle => "spectacle",
            Self::Emerge => "emerge",
            Self::Sneak => "sneak",
            Self::WebSlinging => "webSlinging",
            Self::Prowl => "prowl",
            Self::Freerunning => "freerunning",
        }
    }
}

/// One choice made for a spell as it was cast (CR 601.2b-f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastChoice {
    /// CR 702.174a: an opponent was promised the gift.
    GiftPromised,
    /// CR 702.194: the teamwork cost was paid.
    Teamwork,
    /// The alternative cost of a casting keyword was paid.
    AlternativeMode(AlternativeCastMode),
    /// A printed alternative mana cost was paid (`the {1}{B} cost was
    /// paid`): the exact symbols the shared mana-cost reader preserves.
    AlternativeManaCost(String),
    /// CR 702.138c: the spell was cast with its escape permission, and the
    /// permanent it became escaped.
    Escaped,
    /// `you revealed a Dragon card or controlled a Dragon as you cast this
    /// spell` (CR 601.2): facts fixed when the spell became cast, any one of
    /// which holds. The permanent the spell became keeps them.
    AsCast(Vec<CastTimeFact>),
    /// `this spell's additional cost was paid`, `a Dragon was beheld`
    /// (CR 601.2b, 601.2f, 701.4a): the spell's optional additional cost
    /// was announced as paid. `beheld` is the quality the condition
    /// restates; card composition binds it to the same face's optional
    /// behold cost of that quality, never to another cost.
    AdditionalCostPaid { beheld: Option<ObjectPredicate> },
}

/// One fact of the caster fixed as a spell became cast (CR 601.2i).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastTimeFact {
    /// `revealed a CARD-QUERY`: the spell's optional reveal additional cost
    /// was paid with a card of the query (CR 601.2b, 601.2h).
    Revealed(ObjectPredicate),
    /// `controlled a PERMANENT-QUERY`: the controller comparison held as
    /// the spell became cast, not when it resolves.
    State(ConditionComparison),
}

/// `CastChoice(choice)` of the ability's own source; `negated` reads
/// `wasn't promised`, `wasn't paid`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CastChoiceNode {
    pub choice: CastChoice,
    pub negated: bool,
}

/// The period whose cast records a spell's ordinal counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastHistoryPeriod {
    /// `this turn`: the caster's spells of the spell's own turn.
    Turn,
    /// `this game`: every spell the caster cast during the game.
    Game,
}

/// The spell's position among the spells of one query its caster cast in
/// one period (`the second creature spell you cast this turn`, `the first
/// spell you've cast this game`), fixed when it became cast (CR 601.2i).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellCastOrdinalNode {
    /// The spell a cast event observed, or the ability's own source (`this
    /// spell`, `it` naming the source): the record that spell or the
    /// permanent it became keeps.
    pub spell: CastSpellReference,
    pub ordinal: i64,
    /// The spell query; `None` counts every spell.
    pub predicate: Option<ObjectPredicate>,
    pub period: CastHistoryPeriod,
}

/// An ordered zone whose top card a condition reads (CR 401.1, 404.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TopCardZone {
    Library,
    Graveyard,
}

impl TopCardZone {
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Graveyard => "graveyard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TopCardConditionNode {
    /// The player whose zone it is.
    pub player: ConditionPlayerSubject,
    pub zone: TopCardZone,
    /// The shared card predicate the top card satisfies.
    pub predicate: ObjectPredicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct MostCommonColorNode {
    pub color: super::CardColor,
    /// The permanents whose colors are counted.
    pub predicate: ObjectPredicate,
    /// `or is tied for most common`: a tie with another color still holds.
    pub tie_allowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ActionOutcomeNode {
    /// `If you can't` (CR 609.3): the instruction just before the condition
    /// could not be performed.
    PreviousActionImpossible,
    /// `if you don't`: the optional payment the parent bound was not paid.
    CostNotPaid { payment: ChoiceBinding },
    /// `If you do` / `If you don't` (CR 608.2c) after an optional
    /// instruction of the program (`you may reveal it`): whether it was
    /// actually performed. Only the program lowering resolves it; a guard
    /// that kept the instruction from being offered makes `you do` false.
    OptionalInstruction { performed: bool },
    /// `If you don't put the card onto the battlefield` (CR 608.2c): the
    /// restated instruction of the optional the previous sentence guards
    /// did not happen, whether it was declined or never offered because
    /// the guard failed. Only the program lowering resolves it.
    RestatedDeclinedInstruction,
    /// `If you search your library this way` (CR 608.2c, 701.23a): an
    /// earlier instruction of the program performed the restated action.
    /// The program lowering binds the nearest producer recording it.
    Performed(super::PerformedActionNode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerDesignation {
    EnduringStory,
    /// CR 702.131c: the city's blessing.
    CityBlessing,
    /// CR 309.7: `dungeon` names one Dungeon, or any Dungeon when absent.
    CompletedDungeon {
        dungeon: Option<String>,
    },
    /// CR 724.1: `the monarch`, a designation one player at most holds.
    Monarch,
    /// CR 103.1: the player who took the game's first turn. It is a fact
    /// of the game, so its present and past forms state the same thing.
    StartingPlayer,
    /// CR 725.1: `the initiative`, a designation one player at most holds.
    Initiative,
}

impl PlayerDesignation {
    /// Whether the designation is recorded for one player of the game
    /// (any player can be asked), rather than for the controller only.
    pub(in crate::oracle::canonical) const fn is_per_player(&self) -> bool {
        matches!(
            self,
            Self::Monarch | Self::StartingPlayer | Self::Initiative
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerDesignationNode {
    pub designation: PlayerDesignation,
    /// False for `you haven't completed ...`.
    pub held: bool,
    /// The player asked: the controller, a quantified population or the
    /// player the triggering event records.
    pub subject: ConditionPlayerSubject,
}

/// The turn of a player other than the controller (`it's not their turn`,
/// `it's an opponent's turn`). `is_turn` is false for the negated form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerTurnNode {
    pub player: ConditionPlayerSubject,
    pub is_turn: bool,
}

/// A zone of the game (CR 400.1) as an object condition names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ConditionZone {
    Battlefield,
    Graveyard,
    Exile,
    Hand,
    Library,
    Stack,
    Command,
}

impl ConditionZone {
    /// The zone a prepositional phrase names at `offset` (`on the
    /// battlefield`, `in your graveyard`, `in exile`, `in the command
    /// zone`), with its width. A personal zone is the referenced card's own
    /// (its owner's, CR 400.3): only `your` and `a` name it.
    pub(in crate::oracle::canonical) fn at(
        cursor: &OracleTokenCursor<'_>,
        offset: usize,
    ) -> Option<(Self, usize)> {
        let word = |at: usize, expected: &str| {
            cursor
                .peek_ahead(offset + at)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
        };
        if word(0, "on") && word(1, "the") && word(2, "battlefield") {
            return Some((Self::Battlefield, 3));
        }
        if word(0, "on") && word(1, "the") && word(2, "stack") {
            return Some((Self::Stack, 3));
        }
        if !word(0, "in") {
            return None;
        }
        if word(1, "exile") {
            return Some((Self::Exile, 2));
        }
        if word(1, "the") && word(2, "command") && word(3, "zone") {
            return Some((Self::Command, 4));
        }
        if word(1, "your") || word(1, "a") {
            let zone = if word(2, "graveyard") {
                Self::Graveyard
            } else if word(2, "hand") {
                Self::Hand
            } else if word(2, "library") {
                Self::Library
            } else {
                return None;
            };
            return Some((zone, 3));
        }
        None
    }

    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Battlefield => "battlefield",
            Self::Graveyard => "graveyard",
            Self::Exile => "exile",
            Self::Hand => "hand",
            Self::Library => "library",
            Self::Stack => "stack",
            Self::Command => "commandZone",
        }
    }
}

/// `OBJECT is [not] [still] in ZONE [or ZONE]`: the referenced object is in
/// one of the zones (CR 400.1). The object is resolved like every object
/// condition subject; the zones are a typed disjunction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectZoneConditionNode {
    pub object: ConditionObjectReference,
    pub zones: Vec<ConditionZone>,
    pub negated: bool,
}

/// `you [didn't] control[led] OBJECT`: whether the ability's controller is
/// the referenced object's controller (its last known controller once it
/// left the battlefield).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectControlConditionNode {
    pub object: ConditionObjectReference,
    pub negated: bool,
}

/// Typed turn-ownership proposition `it's [not] your turn`. The enclosing
/// `if` / `unless` introducer owns polarity; this child owns only the clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ControllerTurnPropositionNode {
    /// True when the proposition asserts that it is the controller's turn.
    pub is_controller_turn: bool,
}

impl ControlledPermanentCountConditionNode {
    /// The count query as a comparison atom of the controller.
    pub(in crate::oracle::canonical) fn into_atom(self) -> ConditionAtom {
        debug_assert_eq!(self.player, LocalPlayerReference::Controller);
        ConditionAtom::Compare(ConditionComparison {
            subject: ConditionPlayerSubject::Controller,
            left: ConditionNumber::Player(PlayerStateMeasure::ControlledPermanents {
                predicate: self.predicate,
                exclude_source: self.exclude_source,
            }),
            operator: match self.direction {
                ControlledCountDirection::OrMore => NumericComparisonOperator::GreaterThanOrEqual,
                ControlledCountDirection::OrFewer => NumericComparisonOperator::LessThanOrEqual,
            },
            right: ConditionNumber::Integer(self.threshold),
        })
    }
}

/// Width of the existential introducer `there is|are` / `there's`.
pub(in crate::oracle::canonical) fn existential_introducer_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let contracted = cursor
        .peek()
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case("there's"));
    if contracted {
        Some(1)
    } else if word(0, "there") && (word(1, "is") || word(1, "are")) {
        Some(2)
    } else {
        None
    }
}

/// Lexical lookahead for `there are THRESHOLD MEASURE among COLLECTION`: the
/// threshold is at most four words (`at least four`, `four or more`) and is
/// followed by a distinct-value measure. A plain object count keeps its own
/// existential reader.
pub(in crate::oracle::canonical) fn distinct_measure_atom_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let Some(width) = existential_introducer_width(cursor) else {
        return false;
    };
    (width + 1..width + 5).any(|offset| {
        let mut trial = cursor.clone();
        trial.advance_to(trial.position() + offset).is_ok()
            && super::distinct_measure_among_starts(&trial)
    })
}

/// `there are N or more card types among cards in your graveyard` (CR
/// 205.2a, Delirium), `there are five colors among permanents you control`:
/// `Compare(CountDistinct(measure, collection), op, N)` over the shared
/// counting child, read by every condition parent through the one atom
/// reader. The collection names its own player relations.
pub(in crate::oracle::canonical) fn recognize_distinct_measure_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.distinct-measure.existential");
    let width = existential_introducer_width(cursor)
        .ok_or_else(|| cursor.fail("`there is`, `there are` or `there's`"))?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("condition.distinct-measure.threshold");
    let threshold = super::recognize_count_threshold(cursor, false)?;
    cursor.enter("condition.distinct-measure.measure");
    let measure = super::recognize_distinct_measure_among(cursor)?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(measure),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// Offset of `have total` after a collection subject, before the clause ends.
fn collection_total_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (1..10)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("have"))
                && cursor
                    .peek_ahead(offset + 1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("total"))
        })
}

/// Lexical lookahead for `COLLECTION have total PROPERTY THRESHOLD`.
pub(in crate::oracle::canonical) fn collection_total_atom_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    collection_total_offset(cursor).is_some()
}

/// `creatures you control have total power 8 or greater` (Formidable):
/// `Compare(Sum(property, COLLECTION), op, N)`. The collection is the shared
/// battlefield collection bounded before `have`; the aggregate is the same
/// typed property aggregate `the greatest power among` reads, so the lowering
/// decides which (property, relation) pairs the engine can sum.
pub(in crate::oracle::canonical) fn recognize_collection_total_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.collection-total.collection");
    let offset = collection_total_offset(cursor)
        .ok_or_else(|| cursor.fail("a collection followed by `have total`"))?;
    let end = cursor.position() + offset;
    let query = cursor.bounded(end, super::recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.denotes_battlefield_permanents(),
        "a summed collection of battlefield permanents without a source exclusion",
    )?;
    cursor.require(
        query.controller == Some(super::ObjectControllerScope::AbilityController),
        "a summed collection controlled by you",
    )?;
    cursor.enter("condition.collection-total.property");
    cursor.consume_phrase(&["have", "total"])?;
    let property = super::recognize_selector_numeric_property(cursor)?;
    cursor.enter("condition.collection-total.threshold");
    let threshold = super::recognize_count_threshold(cursor, false)?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(NumericExpression::GreatestPropertyAmong {
            property,
            predicate: query.predicate,
            aggregate: super::PropertyAggregate::Sum,
        }),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// What a `VERBed this way` phrase restates (CR 608.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RestatedResult {
    /// The objects an earlier action of that verb affected, which its
    /// runtime action records (`a land card was milled this way`).
    Action(super::ActionResultVerb),
    /// `dies|died this way` (CR 700.4): the deaths an earlier removal
    /// caused. A destroy or sacrifice records the permanents it removed;
    /// which of them died is read from their departures (`departedTo
    /// graveyard`), so an exile replacement keeps a destruction without a
    /// death (CR 614.1). Never read as `destroyed`.
    Death,
}

impl RestatedResult {
    /// The restated verb a producer's record answers: a death is the
    /// `Died` reading of a removal's result.
    pub(in crate::oracle::canonical) const fn verb(self) -> super::ActionResultVerb {
        match self {
            Self::Action(verb) => verb,
            Self::Death => super::ActionResultVerb::Died,
        }
    }
}

/// The one reader of the restated verb of `VERBed this way` at `offset`,
/// shared by every condition form that restates an earlier action: the
/// passive `is|are|was|were PARTICIPLE this way` (`a land card was milled
/// this way`, `a creature was dealt damage this way`) and the intransitive
/// `dies|die|died this way`. Returns what it restates and its width through
/// `this way`. Lexical lookahead only; it proves no producer.
pub(in crate::oracle::canonical) fn restated_result_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(RestatedResult, usize)> {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let this_way = |at: usize| word(at, "this") && word(at + 1, "way");
    if ["is", "are", "was", "were"]
        .iter()
        .any(|copula| word(offset, copula))
        && let Some((verb, width)) = super::action_result_participle_at(cursor, offset + 1)
        && this_way(offset + 1 + width)
    {
        return Some((RestatedResult::Action(verb), 3 + width));
    }
    // `enters|entered this way` (CR 110.2): the intransitive restatement of
    // a card move onto the battlefield.
    if ["enters", "enter", "entered"]
        .iter()
        .any(|verb| word(offset, verb))
        && this_way(offset + 1)
    {
        return Some((
            RestatedResult::Action(super::ActionResultVerb::PutOntoBattlefield),
            3,
        ));
    }
    (["dies", "die", "died"]
        .iter()
        .any(|verb| word(offset, verb))
        && this_way(offset + 1))
    .then_some((RestatedResult::Death, 3))
}

/// Offset of the restated verb (`is|are|was|were VERBed this way`, `dies
/// this way`) after a counted noun phrase, before the clause ends.
fn action_result_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (1..10)
        .take_while(|offset| {
            cursor.peek_ahead(offset - 1).is_some_and(|raw| {
                !matches!(raw, "." | ";" | ":")
                    && (raw != "," || coordinated_characteristic_comma(cursor, offset - 1))
            })
        })
        .find(|offset| restated_result_at(cursor, *offset).is_some())
}

/// A comma inside the counted noun phrase between two negated
/// characteristics (`a noncreature, nonland card`, CR 205.4b), which the
/// shared object query reads; any other comma closes the condition.
pub(in crate::oracle::canonical) fn coordinated_characteristic_comma(
    cursor: &OracleTokenCursor<'_>,
    comma: usize,
) -> bool {
    let negated = |offset: usize| {
        cursor.peek_ahead(offset).is_some_and(|raw| {
            let lower = raw.to_ascii_lowercase();
            lower.len() > 3 && lower.starts_with("non") && !lower.starts_with("none")
        })
    };
    comma > 0 && negated(comma - 1) && negated(comma + 1)
}

/// `that NOUN is|was destroyed this way` (CR 701.8a, 608.2c): the one object
/// an earlier destroy instruction of the program named, among the objects
/// that instruction destroyed. A destruction records what it destroyed,
/// wherever the permanent went, so the restated result answers it; the
/// death of the referenced object (`dies this way`) is another fact.
fn restated_destroyed_object_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && action_result_copula_offset(cursor)
            .and_then(|offset| restated_result_at(cursor, offset))
            .is_some_and(|(restated, _)| restated.verb() == super::ActionResultVerb::Destroyed)
}

/// Lexical lookahead for `QUANTITY NOUN is|was VERBed this way`.
pub(in crate::oracle::canonical) fn action_result_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if restated_destroyed_object_starts(cursor) {
        return true;
    }
    // A counted noun phrase, not a referenced object (`that creature dies
    // this way` is the referenced object's own history).
    !cursor.peek().is_some_and(|raw| {
        ["that", "it", "its", "those", "they"]
            .iter()
            .any(|reference| raw.eq_ignore_ascii_case(reference))
    }) && action_result_copula_offset(cursor).is_some()
}

/// The copula of a linked-exile presence `offset` tokens ahead and its
/// width: `is`, `are`, `has been`, `have been` before `exiled with`.
fn linked_exile_copula_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let width = if word(offset, "is") || word(offset, "are") {
        1
    } else if (word(offset, "has") || word(offset, "have")) && word(offset + 1, "been") {
        2
    } else {
        return None;
    };
    (word(offset + width, "exiled") && word(offset + width + 1, "with")).then_some(width)
}

/// The offset of the copula of `QUANTITY CARD(S) is|are|has been|have been
/// exiled with SOURCE`, within the clause and after a card noun. Lexical
/// lookahead only.
fn linked_exile_presence_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let card_noun = |at: usize| {
        cursor.peek_ahead(at).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("card") || raw.eq_ignore_ascii_case("cards")
        })
    };
    (1..10)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| linked_exile_copula_at(cursor, *offset).is_some())
        .filter(|offset| (0..*offset).any(card_noun))
}

/// True at `a card is exiled with this land`, `three or more cards have
/// been exiled with this artifact`.
pub(in crate::oracle::canonical) fn linked_exile_presence_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    linked_exile_presence_copula_offset(cursor).is_some()
}

/// `QUANTITY CARD(S) is|are|has been|have been exiled with SOURCE` (CR
/// 607.2a): the count of the cards the source's linked abilities exiled,
/// compared with the written threshold (`a card` is at least one). The
/// counted noun is the shared card selector; the source is the shared
/// linked-exile location tail. The count is the one numeric quantity
/// `LinkedExileCards` that `there are N CARDS exiled with SOURCE` and the
/// numeric operands also read.
pub(in crate::oracle::canonical) fn recognize_linked_exile_presence_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.linked-exile.threshold");
    let copula_offset = linked_exile_presence_copula_offset(cursor)
        .ok_or_else(|| cursor.fail("a card count before `exiled with`"))?;
    let copula = cursor.position() + copula_offset;
    let article = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"));
    let threshold = super::recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.linked-exile.cards");
    let predicate = cursor.bounded(copula, |cursor| {
        super::recognize_search_card_selector(cursor, !article)
    })?;
    cursor.enter("condition.linked-exile.copula");
    let width = linked_exile_copula_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`is`, `are`, `has been` or `have been`"))?;
    for _ in 0..width {
        let word = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&word)?;
    }
    linked_exile_count_atom(cursor, predicate, threshold)
}

/// `exiled with SOURCE` after a counted card noun: the linked-exile count
/// compared with its threshold (shared by the presence atom and `there
/// are N CARDS exiled with SOURCE`).
pub(in crate::oracle::canonical) fn linked_exile_count_atom(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: ObjectPredicate,
    threshold: CountThreshold,
) -> MachineResult<ConditionAtom> {
    let super::CardLocationNode::LinkedExile = super::recognize_card_location(cursor)?;
    cursor.enter("condition.linked-exile.card-domain");
    cursor.require(
        predicate.is_in_domain(ObjectKind::Card),
        "a card predicate for the cards exiled with the source",
    )?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(NumericExpression::Quantity(Box::new(
            super::NumericQuantity::LinkedExileCards { predicate },
        ))),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// `if a land card was milled this way`, `if no cards were discarded this
/// way`, `if at least one Zombie card is milled this way` (CR 608.2c):
/// `Compare(count(OBJECTS affected by the preceding action), op, N)`. The
/// atom names only the restated verb and noun; the program lowering binds
/// the preceding action of that verb, or fails when it is not one.
pub(in crate::oracle::canonical) fn recognize_action_result_condition_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.action-result.quantity");
    let offset = action_result_copula_offset(cursor)
        .ok_or_else(|| cursor.fail("an object phrase followed by `is|was VERBed this way`"))?;
    let copula = cursor.position() + offset;
    // `two cards that share a color`: a bare cardinal counts the members of
    // a group the noun's sharing clause states (read below); any other
    // count is the shared threshold grammar.
    let bare_group = cursor
        .peek()
        .filter(|raw| !raw.eq_ignore_ascii_case("a") && !raw.eq_ignore_ascii_case("an"))
        .and_then(super::super::parse_number_word)
        .filter(|_| {
            cursor
                .peek_ahead(1)
                .is_some_and(|next| !next.eq_ignore_ascii_case("or"))
        });
    // `another NOUN` (CR 109.1): at least one restated object other than
    // the ability's source.
    let another = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("another"));
    let restated_object = restated_destroyed_object_starts(cursor);
    let threshold = match bare_group {
        None if restated_object => {
            cursor.enter("condition.action-result.restated-object");
            cursor.consume("that")?;
            CountThreshold::at_least(1)
        }
        Some(size) => {
            let raw = cursor.peek().unwrap_or_default().to_owned();
            cursor.consume(&raw)?;
            CountThreshold::at_least(size)
        }
        None if another => {
            cursor.enter("condition.action-result.another");
            cursor.consume("another")?;
            CountThreshold::at_least(1)
        }
        None => super::recognize_count_threshold(cursor, true)?,
    };
    cursor.enter("condition.action-result.objects");
    let query = cursor.bounded(copula, super::recognize_object_collection)?;
    cursor.require(
        !query.exclude_source && query.controller.is_none() && query.predicate.has_nominal_head(),
        "a nominal object phrase without a controller relation",
    )?;
    let (predicate, sharing) = action_result_sharing_group(cursor, query.predicate, bare_group)?;
    cursor.enter("condition.action-result.verb");
    let (restated, width) = restated_result_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`is|was VERBed this way` or `dies this way`"))?;
    let verb = restated.verb();
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    // `no two cards that share a color`, `exactly two ...`: only a lower
    // bound on the largest group is read.
    cursor.require(
        sharing.is_none() || matches!(threshold.operator, ThresholdOperator::AtLeast),
        "`at least` a number of restated objects that share a characteristic",
    )?;
    let (operator, value) = threshold_comparison(threshold);
    cursor.require(
        !another || sharing.is_none(),
        "`another` before a restated result without a sharing group",
    )?;
    let mut reference = super::ActionResultReferenceNode::new(predicate, verb);
    reference.sharing = sharing;
    reference.exclude_source = another;
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::ActionResultObjects(reference),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// The sharing group of a restated result (`cards that share a color`, CR
/// 105.2, 205.3): the noun without its set constraint and the shared
/// characteristic, whose largest group of equal values the threshold
/// counts. A bare cardinal (`two cards ...`) is read only with such a
/// group, as at least that many members; a threshold other than `at least`
/// over a group, or any other set constraint, fails explicitly.
fn action_result_sharing_group(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: ObjectPredicate,
    bare_group: Option<i64>,
) -> MachineResult<(ObjectPredicate, Option<super::SharedCharacteristic>)> {
    if !predicate.contains_set_constraint() {
        if bare_group.is_some() {
            cursor.enter("condition.action-result.sharing-group.bare-count");
            return Err(cursor.fail(
                "`at least`, `or more` or an article before a restated result without a sharing group",
            ));
        }
        return Ok((predicate, None));
    }
    cursor.enter("condition.action-result.sharing-group");
    let Some((rest, constraints)) = predicate.split_set_constraints() else {
        return Err(cursor.fail("a restated noun whose set constraint qualifies the whole noun"));
    };
    let [super::ObjectQualifier::SharedValue(characteristic)] = constraints.as_slice() else {
        return Err(cursor.fail("one shared characteristic among the restated objects"));
    };
    Ok((rest, Some(*characteristic)))
}

/// Where a counted object phrase is stated to be, after its copula.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LocatedQuantityTail {
    /// `on the battlefield`: permanents of every player (CR 110.1).
    Battlefield,
    /// `in your graveyard`, `in your hand`: the controller's card zone.
    ControllerZone(super::PlayerCardZone),
    /// A registered permanent status (`attacking`, `tapped`): battlefield
    /// permanents in that state.
    Status(ObjectPredicate),
}

/// The tail of a located quantity at `offset`, with its width. A status is
/// claimed only when the clause ends after it (`attacking you` names a
/// relation this tail does not read).
fn located_quantity_tail_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(LocatedQuantityTail, usize)> {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(0, "on") && word(1, "the") && word(2, "battlefield") {
        return Some((LocatedQuantityTail::Battlefield, 3));
    }
    if word(0, "in") && word(1, "your") {
        if word(2, "graveyard") {
            return Some((
                LocatedQuantityTail::ControllerZone(super::PlayerCardZone::Graveyard),
                3,
            ));
        }
        if word(2, "hand") {
            return Some((
                LocatedQuantityTail::ControllerZone(super::PlayerCardZone::Hand),
                3,
            ));
        }
        return None;
    }
    let status = cursor
        .peek_ahead(offset)
        .and_then(super::lookup_status_predicate)?;
    let ends = cursor.peek_ahead(offset + 1).is_none_or(|raw| {
        matches!(
            raw.to_ascii_lowercase().as_str(),
            "," | "." | ";" | "and" | "or"
        )
    });
    ends.then_some((LocatedQuantityTail::Status(status), 1))
}

/// The offset of the copula of `QUANTITY OBJECTS is|are TAIL` before the end
/// of the clause. Lexical lookahead only.
fn located_quantity_copula_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let quantity = cursor.peek().is_some_and(|raw| {
        ["a", "an", "another", "no", "at", "exactly", "one"]
            .iter()
            .any(|word| raw.eq_ignore_ascii_case(word))
            || raw.parse::<i64>().is_ok()
            || super::super::parse_number_word(raw).is_some()
    });
    if !quantity {
        return None;
    }
    (1..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            cursor.peek_ahead(*offset).is_some_and(|raw| {
                raw.eq_ignore_ascii_case("is") || raw.eq_ignore_ascii_case("are")
            }) && located_quantity_tail_at(cursor, offset + 1).is_some()
        })
}

/// Lexical lookahead for `QUANTITY OBJECTS is|are on the battlefield|in your
/// ZONE|STATUS`.
pub(in crate::oracle::canonical) fn located_quantity_atom_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    located_quantity_copula_offset(cursor).is_some()
}

/// `no creatures are on the battlefield`, `another creature is on the
/// battlefield`, `seven or more land cards are in your graveyard`, `a
/// Warrior card is in your graveyard`, `three or more creatures are
/// attacking`: `Compare(count(QUERY located there), op, N)`. The object
/// phrase is the shared object query (permanents of every player unless it
/// names a controller) or the shared card selector of the controller's
/// zone; the quantity is the shared threshold (`another` excludes the
/// source).
pub(in crate::oracle::canonical) fn recognize_located_quantity_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.located-quantity.quantity");
    let offset = located_quantity_copula_offset(cursor).ok_or_else(|| {
        cursor.fail("a counted object phrase followed by `is|are` and a location")
    })?;
    let copula = cursor.position() + offset;
    let plural = cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("are"));
    let (tail, tail_width) = located_quantity_tail_at(cursor, offset + 1)
        .ok_or_else(|| cursor.fail("`on the battlefield`, `in your ZONE` or a status"))?;
    let another = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("another"));
    let threshold = if another {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
        CountThreshold::at_least(1)
    } else {
        super::recognize_count_threshold(cursor, true)?
    };
    let atom = match &tail {
        LocatedQuantityTail::ControllerZone(zone) => {
            let zone = *zone;
            cursor.enter("condition.located-quantity.cards");
            cursor.require(!another, "counted cards without `another`")?;
            let predicate = cursor.bounded(copula, |cursor| {
                super::recognize_search_card_selector(cursor, plural)
            })?;
            ConditionAtom::Compare(ConditionComparison::measured(
                ConditionPlayerSubject::Controller,
                PlayerStateMeasure::CardsInZone { zone, predicate },
                threshold,
            ))
        }
        LocatedQuantityTail::Battlefield | LocatedQuantityTail::Status(_) => {
            cursor.enter("condition.located-quantity.permanents");
            let mut query = cursor.bounded(copula, |cursor| {
                super::recognize_query_excluding_source(cursor, recognize_object_query)
            })?;
            cursor.require(
                !(another && query.exclude_source),
                "one source exclusion for one object query",
            )?;
            query.exclude_source |= another;
            let status = match &tail {
                LocatedQuantityTail::Status(status) => Some(status.clone()),
                _ => None,
            };
            battlefield_permanent_count_atom(cursor, query, status, threshold)?
        }
    };
    cursor.enter("condition.located-quantity.location");
    for _ in 0..1 + tail_width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    Ok(atom)
}

/// `Compare(count(QUERY [STATUS] on the battlefield), op, N)`: the one
/// permanent count of a located quantity, written `N OBJECTS are on the
/// battlefield` or existentially `there are N OBJECTS on the battlefield`.
/// The counted query reads permanents of every player unless it names the
/// controller or the opponents.
pub(in crate::oracle::canonical) fn battlefield_permanent_count_atom(
    cursor: &mut OracleTokenCursor<'_>,
    query: super::ObjectQueryNode,
    status: Option<ObjectPredicate>,
    threshold: CountThreshold,
) -> MachineResult<ConditionAtom> {
    cursor.require(
        matches!(
            query.controller,
            None | Some(super::ObjectControllerScope::AbilityController)
                | Some(super::ObjectControllerScope::OpponentOfAbilityController)
        ),
        "permanents of every player, of the controller or of the opponents",
    )?;
    cursor.require(
        query.denotes_battlefield_permanents(),
        "a selector that establishes the permanent domain",
    )?;
    let predicate = match status {
        Some(status) => ObjectPredicate::Intersection(vec![query.predicate, status]),
        None => query.predicate,
    };
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(NumericExpression::PermanentCount(Box::new(
            super::PermanentCountNode {
                predicate,
                controller: query.controller,
                exclude_source: query.exclude_source,
                measure: super::PermanentCountMeasure::Objects,
            },
        ))),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// The state a quantified object phrase is said to be in, after its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuantifiedStateVerb {
    /// `is|are` before a relative verb phrase of the shared object query:
    /// `is attacking you`, `are blocking it`, `are attached to it`.
    Relative,
    /// `has|have` before a possessed characteristic: `has flying`, `has a
    /// -1/-1 counter on it`.
    Possession,
}

/// The quantifiers that open a quantified state atom (`a`, `an`,
/// `another`, `no`, `at least N`, `exactly N`, `one or more`, `N or
/// more`). `each`/`all` state a universal, which no count reads here.
fn quantifier_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_some_and(|raw| {
        ["a", "an", "another", "no", "at", "exactly", "one"]
            .iter()
            .any(|word| raw.eq_ignore_ascii_case(word))
            || raw.parse::<i64>().is_ok()
            || super::super::parse_number_word(raw).is_some()
    })
}

/// The state verb of a quantified object phrase at `offset`: a relative
/// verb phrase the shared object query reads after its present copula, or
/// a possession the shared possessed-characteristic reader reads.
fn quantified_state_verb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<QuantifiedStateVerb> {
    let mut trial = cursor.clone();
    trial.advance_to(cursor.position() + offset).ok()?;
    let word = |expected: &str| {
        trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if (word("is") || word("are")) && super::relative_predicate_starts(&trial) {
        return Some(QuantifiedStateVerb::Relative);
    }
    if word("has") || word("have") {
        let mut possessed = trial.clone();
        possessed.advance_to(trial.position() + 1).ok()?;
        return super::possessed_characteristic_starts(&possessed)
            .then_some(QuantifiedStateVerb::Possession);
    }
    None
}

/// The offset and kind of the state verb of `QUANTITY OBJECTS VERB ...`
/// before the end of the clause. Lexical lookahead only.
fn quantified_state_offset(cursor: &OracleTokenCursor<'_>) -> Option<(usize, QuantifiedStateVerb)> {
    if !quantifier_starts(cursor) {
        return None;
    }
    (1..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find_map(|offset| quantified_state_verb_at(cursor, offset).map(|verb| (offset, verb)))
}

/// Whether the relation of the state names the source's attached permanent
/// as its anchor (`attached to enchanted creature`, `blocking equipped
/// creature`) before the end of the clause. The shared anchor reader takes
/// that phrase for a query of every enchanted creature, which would count
/// against any such creature; the atom refuses it instead of reading it so.
fn attached_permanent_anchor_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (0..12)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .any(|offset| {
            ["to", "by", "blocking", "attacking"]
                .iter()
                .any(|relation| word(offset, relation))
                && (word(offset + 1, "enchanted") || word(offset + 1, "equipped"))
        })
}

/// Lexical lookahead for a quantified state atom: `QUANTITY OBJECTS is|are
/// RELATIVE` or `QUANTITY OBJECTS has|have POSSESSION`.
pub(in crate::oracle::canonical) fn quantified_state_atom_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    quantified_state_offset(cursor).is_some()
}

/// `a creature is attacking you`, `two or more creatures are blocking it`,
/// `two or more Equipment are attached to it`, `at least one creature is
/// blocking this creature`, `a creature has a -1/-1 counter on it`, `a
/// creature you control has flying` (CR 109.4, 506.4, 509.1, 301.5): the
/// one existential/quantified atom of the condition language,
/// `Compare(count(QUERY and STATE), op, N)`. QUERY is the shared object
/// query of battlefield permanents (every player's unless it names a
/// controller), the shared card selector of the controller's zone (`a
/// creature card in your graveyard has flying`, CR 400.1), or the objects
/// an earlier action affected (`a card discarded this way has flying`, CR
/// 608.2c); STATE is the shared relative verb phrase or possessed
/// characteristic, so a combination of a known query and a known state
/// needs no new production. A bound anchor inside STATE (`it`, `that
/// creature`) resolves through the condition's binding scope
/// (`with_condition_reference_scope`): the program's proven antecedents, or
/// the object the parent's subject names; an anchor without one is a
/// committed diagnostic, never the source by default.
pub(in crate::oracle::canonical) fn recognize_quantified_state_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.quantified-state.quantity");
    let (offset, verb) = quantified_state_offset(cursor).ok_or_else(|| {
        cursor.fail("a quantified object phrase followed by a relative or possessed state")
    })?;
    let state_verb = cursor.position() + offset;
    let another = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("another"));
    let threshold = if another {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
        CountThreshold::at_least(1)
    } else {
        super::recognize_count_threshold(cursor, true)?
    };
    if let Some((domain, tail_width)) = quantified_state_domain_at(cursor, state_verb) {
        cursor.require(!another, "counted cards or results without `another`")?;
        return recognize_quantified_state_of_domain(
            cursor, context, verb, threshold, state_verb, &domain, tail_width,
        );
    }
    cursor.enter("condition.quantified-state.objects");
    let mut query = cursor.bounded(state_verb, |cursor| {
        super::recognize_query_excluding_source(cursor, recognize_object_query)
    })?;
    cursor.require(
        !(another && query.exclude_source),
        "one source exclusion for one object query",
    )?;
    query.exclude_source |= another;
    cursor.require(
        matches!(
            query.controller,
            None | Some(super::ObjectControllerScope::AbilityController)
                | Some(super::ObjectControllerScope::OpponentOfAbilityController)
        ),
        "permanents of every player, of the controller or of the opponents",
    )?;
    cursor.require(
        query.denotes_battlefield_permanents(),
        "a selector that establishes the permanent domain",
    )?;
    cursor.enter("condition.quantified-state.attached-anchor");
    cursor.require(
        !attached_permanent_anchor_follows(cursor),
        "a relation anchor the shared query reads as one object; `enchanted|equipped creature` after a relation names the attached permanent, not a query",
    )?;
    let state = recognize_quantified_state(cursor, context, verb)?;
    cursor.enter("condition.quantified-state.domain");
    cursor.require(
        state.supports_domain(ObjectKind::Permanent),
        "a state a battlefield permanent can be in",
    )?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(NumericExpression::PermanentCount(Box::new(
            super::PermanentCountNode {
                predicate: ObjectPredicate::Intersection(vec![query.predicate, state]),
                controller: query.controller,
                exclude_source: query.exclude_source,
                measure: super::PermanentCountMeasure::Objects,
            },
        ))),
        operator,
        right: ConditionNumber::Integer(value),
    }))
}

/// A quantified object phrase whose objects are not battlefield permanents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuantifiedStateDomain {
    /// `CARDS in your graveyard|hand`.
    ControllerZone(super::PlayerCardZone),
    /// `OBJECTS VERBed this way`: what an earlier action affected.
    ActionResult(super::ActionResultVerb),
}

/// The location or restated participle closing the object phrase right
/// before the state verb at `state_verb`, with its width. Lexical only.
fn quantified_state_domain_at(
    cursor: &OracleTokenCursor<'_>,
    state_verb: usize,
) -> Option<(QuantifiedStateDomain, usize)> {
    let length = state_verb.checked_sub(cursor.position())?;
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if let Some(at) = length.checked_sub(3)
        && word(at, "in")
        && word(at + 1, "your")
    {
        let zone = if word(at + 2, "graveyard") {
            super::PlayerCardZone::Graveyard
        } else if word(at + 2, "hand") {
            super::PlayerCardZone::Hand
        } else {
            return None;
        };
        return Some((QuantifiedStateDomain::ControllerZone(zone), 3));
    }
    let way = length.checked_sub(2)?;
    if !(word(way, "this") && word(way + 1, "way")) {
        return None;
    }
    (1..way).find_map(|at| {
        super::action_result_participle_at(cursor, at)
            .filter(|(_, width)| at + width == way)
            .map(|(verb, width)| (QuantifiedStateDomain::ActionResult(verb), width + 2))
    })
}

/// The object phrase, its location or participle, and the state of a
/// quantified atom over the controller's cards in a zone or over the result
/// of an earlier action. The state joins the counted predicate, exactly as
/// the `with` qualifier of `a creature card with flying is in your
/// graveyard` does.
fn recognize_quantified_state_of_domain(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    verb: QuantifiedStateVerb,
    threshold: CountThreshold,
    state_verb: usize,
    domain: &QuantifiedStateDomain,
    tail_width: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.quantified-state.domain-objects");
    let plural = cursor
        .token_slice(state_verb, state_verb + 1)
        .first()
        .is_some_and(|token| ["are", "have"].contains(&token.raw.to_ascii_lowercase().as_str()));
    let end = state_verb - tail_width;
    let predicate = cursor.bounded(end, |cursor| match domain {
        QuantifiedStateDomain::ControllerZone(_) => {
            super::recognize_search_card_selector(cursor, plural)
        }
        QuantifiedStateDomain::ActionResult(_) => {
            let query = super::recognize_object_collection(cursor)?;
            cursor.require(
                !query.exclude_source
                    && query.controller.is_none()
                    && query.predicate.has_nominal_head()
                    && !query.predicate.contains_set_constraint(),
                "a nominal object phrase without a controller relation or set constraint",
            )?;
            Ok(query.predicate)
        }
    })?;
    cursor.advance_to(state_verb)?;
    let state = recognize_quantified_state(cursor, context, verb)?;
    cursor.enter("condition.quantified-state.domain-state");
    let object_kind = if predicate.supports_domain(ObjectKind::Card) {
        ObjectKind::Card
    } else {
        ObjectKind::Permanent
    };
    cursor.require(
        state.supports_domain(object_kind),
        "a state the counted cards or objects can be in",
    )?;
    let predicate = ObjectPredicate::Intersection(vec![predicate, state]);
    Ok(ConditionAtom::Compare(match domain {
        QuantifiedStateDomain::ControllerZone(zone) => ConditionComparison::measured(
            ConditionPlayerSubject::Controller,
            PlayerStateMeasure::CardsInZone {
                zone: *zone,
                predicate,
            },
            threshold,
        ),
        QuantifiedStateDomain::ActionResult(verb) => {
            let (operator, value) = threshold_comparison(threshold);
            ConditionComparison {
                subject: ConditionPlayerSubject::Controller,
                left: ConditionNumber::ActionResultObjects(super::ActionResultReferenceNode::new(
                    predicate, *verb,
                )),
                operator,
                right: ConditionNumber::Integer(value),
            }
        }
    }))
}

/// The state after a quantified object phrase: a relative verb phrase or a
/// possessed characteristic of the shared object query.
fn recognize_quantified_state(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    verb: QuantifiedStateVerb,
) -> MachineResult<ObjectPredicate> {
    cursor.enter("condition.quantified-state.state");
    super::with_condition_reference_scope(cursor, context, |cursor| match verb {
        QuantifiedStateVerb::Relative => super::recognize_relative_predicate(cursor),
        QuantifiedStateVerb::Possession => {
            let raw = cursor.peek().unwrap_or_default().to_owned();
            cursor.consume(&raw)?;
            super::recognize_possessed_characteristic(cursor)
        }
    })
}

/// Reads `if ATOM,` for a family parent that composes exactly one family.
/// The atom is read by the shared reader; the family is the allow-list.
fn recognize_family_envelope(
    cursor: &mut OracleTokenCursor<'_>,
    state: &'static str,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionNode> {
    cursor.enter(state);
    cursor.consume("if")?;
    let atom = recognize_condition_atom(cursor, context)?;
    cursor.enter("condition.envelope.separator");
    cursor.consume(",")?;
    Ok(BooleanConditionNode::Atom(atom))
}

fn family_context(family: ConditionFamily) -> ConditionContext<'static> {
    ConditionContext::standalone(ConditionScope::Only(family), &[], None, false)
}

/// Recognizes `if you control a/an <permanent predicate>,` as the
/// controlled-permanent count comparison shared by every condition parent.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_presence_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionNode> {
    let node = recognize_family_envelope(
        cursor,
        "condition.controlled-permanent-presence.if",
        &family_context(ConditionFamily::Compare),
    )?;
    cursor.enter("condition.controlled-permanent-presence.measure");
    cursor.require(
        controlled_permanent_count(&node).is_some(),
        "a controlled permanent presence condition",
    )?;
    Ok(node)
}

/// The controlled-permanent count of a single comparison atom, if it is one.
pub(in crate::oracle::canonical) fn controlled_permanent_count(
    condition: &ConditionNode,
) -> Option<(&ObjectPredicate, NumericComparisonOperator, i64, bool)> {
    let BooleanConditionNode::Atom(ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left:
            ConditionNumber::Player(PlayerStateMeasure::ControlledPermanents {
                predicate,
                exclude_source,
            }),
        operator,
        right: ConditionNumber::Integer(threshold),
    })) = condition
    else {
        return None;
    };
    Some((predicate, *operator, *threshold, *exclude_source))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlledPermanentPresenceState {
    Player,
    Control,
    Determiner,
    PermanentPredicate,
    Complete,
}

/// Reads `you control a/an/another OBJECT` as a count query (at least one).
/// This query owns neither `if` nor the trailing clause comma: the shared
/// object query returns a comma that does not continue its own list.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_presence_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ControlledPermanentCountConditionNode> {
    controlled_permanent_presence_from(cursor, ControlledPermanentPresenceState::Player)
}

/// Words after which a backward scan for an elided `you control` stops: a
/// subject or a finite verb other than `control` opens another clause.
const ELLIPSIS_CLAUSE_BOUNDARIES: &[&str] = &[
    ",", ".", ";", ":", "if", "unless", "as", "controls", "has", "have", "had", "is", "are", "was",
    "were", "it", "it's", "they", "that", "this", "there", "you've", "you're",
];

/// Coordination ellipsis of a shared subject and verb (`if you control an
/// artifact and an enchantment`, `as long as you control a Forest or a
/// Plains`): true at the determiner of a conjunct directly after `and|or`
/// whose preceding conjunct in the same clause is `you control a|an|another
/// PERMANENT`. Lexical lookbehind only; the conjunct is read by the same
/// presence query, so `you control A and B` is `you control A` and `you
/// control B` (their Boolean connector belongs to the list parent).
pub(in crate::oracle::canonical) fn elided_controlled_presence_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let at = |index: usize| {
        cursor
            .token_slice(index, index + 1)
            .first()
            .map(|token| token.raw.replace('\u{2019}', "'").to_ascii_lowercase())
    };
    let determiner = |raw: Option<String>| matches!(raw.as_deref(), Some("a" | "an" | "another"));
    let position = cursor.position();
    if position < 4
        || !determiner(at(position))
        || !matches!(at(position - 1).as_deref(), Some("and" | "or"))
    {
        return false;
    }
    for index in (1..position - 1).rev() {
        let Some(raw) = at(index) else {
            return false;
        };
        if raw == "control" {
            if !(at(index - 1).as_deref() == Some("you") && determiner(at(index + 1))) {
                return false;
            }
            // The conjunct is only the presence query: a conjunct with its
            // own verb (`and a creature died this turn`) is another atom.
            let mut trial = cursor.clone();
            return controlled_permanent_presence_from(
                &mut trial,
                ControlledPermanentPresenceState::Determiner,
            )
            .is_ok()
                && trial.peek().is_none_or(|raw| {
                    matches!(
                        raw.to_ascii_lowercase().as_str(),
                        "," | "." | ";" | "and" | "or"
                    )
                });
        }
        if ELLIPSIS_CLAUSE_BOUNDARIES.contains(&raw.as_str()) {
            return false;
        }
    }
    false
}

/// Reads `a|an|another PERMANENT-QUERY` after a `control` verb its parent
/// consumed (`you controlled a Dragon as you cast this spell`): the same
/// presence query as `you control a PERMANENT-QUERY`.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_presence_after_verb(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ControlledPermanentCountConditionNode> {
    controlled_permanent_presence_from(cursor, ControlledPermanentPresenceState::Determiner)
}

/// Reads the conjunct whose `you control` was elided (see
/// `elided_controlled_presence_starts`): the presence query from its
/// determiner, the same controller comparison as the stated conjunct.
pub(in crate::oracle::canonical) fn recognize_elided_controlled_presence_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.controlled-permanent-presence.elided");
    cursor.require(
        elided_controlled_presence_starts(cursor),
        "a conjunct after `you control a PERMANENT and|or`",
    )?;
    controlled_permanent_presence_from(cursor, ControlledPermanentPresenceState::Determiner)
        .map(ControlledPermanentCountConditionNode::into_atom)
}

fn controlled_permanent_presence_from(
    cursor: &mut OracleTokenCursor<'_>,
    start: ControlledPermanentPresenceState,
) -> MachineResult<ControlledPermanentCountConditionNode> {
    let mut state = start;
    let mut predicate = None;
    let mut exclude_source = false;
    loop {
        state = match state {
            ControlledPermanentPresenceState::Player => {
                cursor.enter("condition.controlled-permanent-presence.player");
                cursor.consume("you")?;
                ControlledPermanentPresenceState::Control
            }
            ControlledPermanentPresenceState::Control => {
                cursor.enter("condition.controlled-permanent-presence.control");
                cursor.consume("control")?;
                ControlledPermanentPresenceState::Determiner
            }
            ControlledPermanentPresenceState::Determiner => {
                cursor.enter("condition.controlled-permanent-presence.determiner");
                let determiner = cursor.consume_type("quantifierWord")?;
                cursor.require(
                    determiner.raw.eq_ignore_ascii_case("a")
                        || determiner.raw.eq_ignore_ascii_case("an")
                        || determiner.raw.eq_ignore_ascii_case("another"),
                    "`a`, `an` or `another` before a controlled permanent predicate",
                )?;
                // `another` is `a` that is not the ability's own source (CR 201.5).
                exclude_source = determiner.raw.eq_ignore_ascii_case("another");
                ControlledPermanentPresenceState::PermanentPredicate
            }
            ControlledPermanentPresenceState::PermanentPredicate => {
                cursor.enter("condition.controlled-permanent-presence.permanent-predicate");
                let mut query = super::recognize_object_noun_query(
                    cursor,
                    super::ObjectQueryContext::ORDINARY,
                )?;
                // `a red permanent other than Ajani`: the postnominal form of
                // the `another` source exclusion (CR 109.5, 201.5), stated once.
                let postnominal = query.take_source_exclusion();
                cursor.require(
                    !(postnominal && exclude_source),
                    "one source exclusion for one controlled permanent",
                )?;
                exclude_source |= postnominal;
                let query = query.into_object_query(cursor)?;
                cursor.require(
                    query.controller.is_none(),
                    "an unscoped permanent selector after `you control`",
                )?;
                cursor.require(
                    query.predicate.supports_domain(ObjectKind::Permanent),
                    "a predicate valid for a battlefield permanent",
                )?;
                predicate = Some(query.predicate);
                ControlledPermanentPresenceState::Complete
            }
            ControlledPermanentPresenceState::Complete => {
                cursor.enter("condition.controlled-permanent-presence.complete");
                return Ok(ControlledPermanentCountConditionNode {
                    player: LocalPlayerReference::Controller,
                    threshold: 1,
                    direction: ControlledCountDirection::OrMore,
                    predicate: cursor
                        .require_value(predicate, "the controlled permanent predicate")?,
                    exclude_source,
                });
            }
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlledPermanentCountState {
    Player,
    Control,
    ComparatorPrefix,
    Threshold,
    ComparatorConnector,
    ComparatorDirection,
    OptionalOther,
    PermanentPredicate,
    Complete,
}

/// Recognizes the reusable count query `you control N or more/fewer [other]
/// <permanents>`. The surrounding condition owns `if`/`unless` and punctuation.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_count_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ControlledPermanentCountConditionNode> {
    let mut state = ControlledPermanentCountState::Player;
    let mut threshold = None;
    let mut direction = None;
    let mut predicate = None;
    let mut exclude_source = false;
    loop {
        state = match state {
            ControlledPermanentCountState::Player => {
                cursor.enter("condition.controlled-permanent-count.player");
                cursor.consume("you")?;
                ControlledPermanentCountState::Control
            }
            ControlledPermanentCountState::Control => {
                cursor.enter("condition.controlled-permanent-count.control");
                cursor.consume("control")?;
                ControlledPermanentCountState::ComparatorPrefix
            }
            ControlledPermanentCountState::ComparatorPrefix => {
                cursor.enter("condition.controlled-permanent-count.comparator-prefix");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("at"))
                {
                    cursor.consume("at")?;
                    direction = Some(match cursor.peek() {
                        Some(raw) if raw.eq_ignore_ascii_case("least") => {
                            cursor.consume("least")?;
                            ControlledCountDirection::OrMore
                        }
                        Some(raw) if raw.eq_ignore_ascii_case("most") => {
                            cursor.consume("most")?;
                            ControlledCountDirection::OrFewer
                        }
                        _ => return Err(cursor.fail("`least` or `most` after `at`")),
                    });
                }
                ControlledPermanentCountState::Threshold
            }
            ControlledPermanentCountState::Threshold => {
                cursor.enter("condition.controlled-permanent-count.threshold");
                let value = match recognize_numeric_atom(cursor)? {
                    NumericAtom::Integer(value) => value,
                    NumericAtom::VariableX => {
                        return Err(cursor.fail("a fixed nonnegative permanent-count threshold"));
                    }
                };
                cursor.require(value >= 0, "a fixed nonnegative permanent-count threshold")?;
                threshold = Some(value);
                if direction.is_some() {
                    ControlledPermanentCountState::OptionalOther
                } else {
                    ControlledPermanentCountState::ComparatorConnector
                }
            }
            ControlledPermanentCountState::ComparatorConnector => {
                cursor.enter("condition.controlled-permanent-count.comparator-connector");
                cursor.consume("or")?;
                ControlledPermanentCountState::ComparatorDirection
            }
            ControlledPermanentCountState::ComparatorDirection => {
                cursor.enter("condition.controlled-permanent-count.comparator-direction");
                direction = Some(match cursor.peek() {
                    Some(raw) if raw.eq_ignore_ascii_case("more") => {
                        cursor.consume("more")?;
                        ControlledCountDirection::OrMore
                    }
                    Some(raw) if raw.eq_ignore_ascii_case("fewer") => {
                        cursor.consume("fewer")?;
                        ControlledCountDirection::OrFewer
                    }
                    _ => return Err(cursor.fail("`more` or `fewer`")),
                });
                ControlledPermanentCountState::OptionalOther
            }
            ControlledPermanentCountState::OptionalOther => {
                // `other` is read with the query, as its own field.
                cursor.enter("condition.controlled-permanent-count.optional-other");
                ControlledPermanentCountState::PermanentPredicate
            }
            ControlledPermanentCountState::PermanentPredicate => {
                cursor.enter("condition.controlled-permanent-count.permanent-predicate");
                let query =
                    super::recognize_query_excluding_source(cursor, recognize_object_query)?;
                cursor.require(
                    query.controller.is_none(),
                    "an unscoped permanent selector after `you control`",
                )?;
                exclude_source = query.exclude_source;
                // The leading `you control` is this query's control relation.
                let controlled = super::ObjectQueryNode {
                    controller: Some(super::ObjectControllerScope::AbilityController),
                    ..query
                };
                cursor.require(
                    controlled.denotes_battlefield_permanents(),
                    "a selector that establishes the permanent domain",
                )?;
                predicate = Some(controlled.predicate);
                ControlledPermanentCountState::Complete
            }
            ControlledPermanentCountState::Complete => {
                cursor.enter("condition.controlled-permanent-count.complete");
                return Ok(ControlledPermanentCountConditionNode {
                    player: LocalPlayerReference::Controller,
                    threshold: cursor.require_value(threshold, "the count threshold")?,
                    direction: cursor.require_value(direction, "the comparison direction")?,
                    predicate: cursor
                        .require_value(predicate, "the counted permanent predicate")?,
                    exclude_source,
                });
            }
        };
    }
}

/// Player-count query `you have N or more/fewer opponents` (CR 102.3: the
/// opponents of the reference player). The surrounding condition owns
/// `if`/`unless` and punctuation; threshold and direction stay typed values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct OpponentCountConditionNode {
    pub player: LocalPlayerReference,
    pub threshold: i64,
    pub direction: ControlledCountDirection,
}

pub(in crate::oracle::canonical) fn recognize_opponent_count_query(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<OpponentCountConditionNode> {
    cursor.enter("condition.opponent-count.player");
    cursor.consume("you")?;
    cursor.enter("condition.opponent-count.have");
    cursor.consume("have")?;
    cursor.enter("condition.opponent-count.threshold");
    let threshold = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value >= 0 => value,
        _ => return Err(cursor.fail("a fixed nonnegative opponent-count threshold")),
    };
    cursor.enter("condition.opponent-count.comparator-connector");
    cursor.consume("or")?;
    cursor.enter("condition.opponent-count.comparator-direction");
    let direction = match cursor.peek() {
        Some(raw) if raw.eq_ignore_ascii_case("more") => ControlledCountDirection::OrMore,
        Some(raw) if raw.eq_ignore_ascii_case("fewer") => ControlledCountDirection::OrFewer,
        _ => return Err(cursor.fail("`more` or `fewer`")),
    };
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("condition.opponent-count.noun");
    let noun = cursor.peek().ok_or_else(|| cursor.fail("`opponents`"))?;
    cursor.require(
        noun.eq_ignore_ascii_case("opponents")
            || (threshold == 1 && noun.eq_ignore_ascii_case("opponent")),
        "`opponents`",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("condition.opponent-count.complete");
    Ok(OpponentCountConditionNode {
        player: LocalPlayerReference::Controller,
        threshold,
        direction,
    })
}

/// Recognizes `if you control N or more/fewer <permanents>,` through the
/// shared atom reader.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_count_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionNode> {
    let node = recognize_family_envelope(
        cursor,
        "condition.controlled-permanent-count.if",
        &family_context(ConditionFamily::Compare),
    )?;
    cursor.enter("condition.controlled-permanent-count.measure");
    cursor.require(
        controlled_permanent_count(&node).is_some(),
        "a controlled permanent count condition",
    )?;
    Ok(node)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardsExistInZoneConditionState {
    If,
    Existential,
    Copula,
    Determiner,
    Predicate,
    ConnectorOrZone,
    ZoneRelation,
    ZonePossessor,
    Zone,
    Separator,
    Complete,
}

/// Recognizes an existential conjunction over typed card predicates in one
/// player zone, for example `if there is an instant card and a sorcery card
/// in your graveyard,`. Each object phrase is delegated to the shared card
/// selector, while this parent owns Boolean `and` and the zone scope: the
/// result is a conjunction of the shared card-count comparisons.
pub(in crate::oracle::canonical) fn recognize_cards_exist_in_controller_graveyard_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionNode> {
    let mut state = CardsExistInZoneConditionState::If;
    let mut predicates = Vec::new();
    loop {
        state = match state {
            CardsExistInZoneConditionState::If => {
                cursor.enter("condition.zone-card-presence.if");
                cursor.consume("if")?;
                CardsExistInZoneConditionState::Existential
            }
            CardsExistInZoneConditionState::Existential => {
                cursor.enter("condition.zone-card-presence.existential");
                cursor.consume("there")?;
                CardsExistInZoneConditionState::Copula
            }
            CardsExistInZoneConditionState::Copula => {
                cursor.enter("condition.zone-card-presence.copula");
                cursor.consume("is")?;
                CardsExistInZoneConditionState::Determiner
            }
            CardsExistInZoneConditionState::Determiner => {
                cursor.enter("condition.zone-card-presence.determiner");
                let determiner = cursor
                    .peek()
                    .ok_or_else(|| cursor.fail("`a` or `an` before a card predicate"))?
                    .to_string();
                cursor.require(
                    determiner.eq_ignore_ascii_case("a") || determiner.eq_ignore_ascii_case("an"),
                    "`a` or `an` before a card predicate",
                )?;
                cursor.consume(&determiner)?;
                CardsExistInZoneConditionState::Predicate
            }
            CardsExistInZoneConditionState::Predicate => {
                cursor.enter("condition.zone-card-presence.predicate");
                let predicate = recognize_card_type_union_selector(cursor)?;
                cursor.require(
                    predicate.is_in_domain(ObjectKind::Card),
                    "a selector in the card domain",
                )?;
                predicates.push(predicate);
                CardsExistInZoneConditionState::ConnectorOrZone
            }
            CardsExistInZoneConditionState::ConnectorOrZone => {
                cursor.enter("condition.zone-card-presence.connector-or-zone");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                {
                    cursor.consume("and")?;
                    CardsExistInZoneConditionState::Determiner
                } else {
                    CardsExistInZoneConditionState::ZoneRelation
                }
            }
            CardsExistInZoneConditionState::ZoneRelation => {
                cursor.enter("condition.zone-card-presence.zone-relation");
                cursor.consume("in")?;
                CardsExistInZoneConditionState::ZonePossessor
            }
            CardsExistInZoneConditionState::ZonePossessor => {
                cursor.enter("condition.zone-card-presence.zone-possessor");
                cursor.consume("your")?;
                CardsExistInZoneConditionState::Zone
            }
            CardsExistInZoneConditionState::Zone => {
                cursor.enter("condition.zone-card-presence.zone");
                cursor.consume("graveyard")?;
                CardsExistInZoneConditionState::Separator
            }
            CardsExistInZoneConditionState::Separator => {
                cursor.enter("condition.zone-card-presence.separator");
                cursor.consume(",")?;
                CardsExistInZoneConditionState::Complete
            }
            CardsExistInZoneConditionState::Complete => {
                cursor.enter("condition.zone-card-presence.complete");
                cursor.require(!predicates.is_empty(), "one or more card predicates")?;
                // One conjunction per existential list, also of one member,
                // so the lowered program keeps a single shape.
                let atoms = predicates
                    .into_iter()
                    .map(|predicate| {
                        BooleanConditionNode::Atom(ConditionAtom::Compare(
                            ConditionComparison::measured(
                                ConditionPlayerSubject::Controller,
                                PlayerStateMeasure::CardsInZone {
                                    zone: super::PlayerCardZone::Graveyard,
                                    predicate,
                                },
                                CountThreshold::at_least(1),
                            ),
                        ))
                    })
                    .collect::<Vec<_>>();
                return Ok(BooleanConditionNode::And(atoms));
            }
        };
    }
}

/// Recognizes the event-history condition shared by revolt-style text
/// (`if a permanent left the battlefield under your control this turn`)
/// through the shared history reader, without assigning any meaning to a
/// decorative ability-word label.
pub(in crate::oracle::canonical) fn recognize_controlled_permanent_left_battlefield_this_turn_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionNode> {
    cursor.enter("condition.permanent-left-battlefield.if");
    cursor.consume("if")?;
    let atom = recognize_condition_atom(cursor, &family_context(ConditionFamily::EventHistory))?;
    cursor.enter("condition.permanent-left-battlefield.event");
    cursor.require(
        matches!(
            &atom,
            ConditionAtom::EventHistory(EventHistoryNode {
                pattern: EventHistoryPattern {
                    event: HistoryEvent::PermanentLeftBattlefield,
                    ..
                },
                ..
            })
        ),
        "a permanent that left the battlefield",
    )?;
    Ok(BooleanConditionNode::Atom(atom))
}

/// Recognizes `if you don't,` while resolving the omitted payment through the
/// typed binding supplied by its parent sequence.
pub(in crate::oracle::canonical) fn recognize_cost_not_paid_condition(
    cursor: &mut OracleTokenCursor<'_>,
    payment: ChoiceBinding,
) -> MachineResult<ConditionNode> {
    let mut context = family_context(ConditionFamily::ActionOutcome);
    context.payment = Some(payment);
    recognize_family_envelope(cursor, "condition.cost-not-paid.if", &context)
}

/// Recognizes the reusable proposition `it's [not] your turn` without an
/// introducer or separator, so entry, cost and effect parents can compose it.
pub(in crate::oracle::canonical) fn recognize_controller_turn_proposition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ControllerTurnPropositionNode> {
    cursor.enter("condition.controller-turn.subject");
    let subject = cursor.consume_type("referenceWord")?;
    cursor.require(
        subject.raw.eq_ignore_ascii_case("it's") || subject.raw.eq_ignore_ascii_case("it’s"),
        "the current-turn reference `it's`",
    )?;
    cursor.enter("condition.controller-turn.negation");
    let negated = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("not"));
    if negated {
        cursor.consume("not")?;
    }
    cursor.enter("condition.controller-turn.possessor");
    cursor.consume("your")?;
    cursor.enter("condition.controller-turn.turn");
    cursor.consume("turn")?;
    Ok(ControllerTurnPropositionNode {
        is_controller_turn: !negated,
    })
}

/// Recognizes the turn condition `if it's not your turn,` through the shared
/// atom reader.
pub(in crate::oracle::canonical) fn recognize_not_your_turn_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionNode> {
    let node = recognize_family_envelope(
        cursor,
        "condition.not-your-turn.if",
        &family_context(ConditionFamily::TurnOwnership),
    )?;
    cursor.enter("condition.not-your-turn.polarity");
    cursor.require(
        node == BooleanConditionNode::Atom(ConditionAtom::TurnOwnership(
            ControllerTurnPropositionNode {
                is_controller_turn: false,
            },
        )),
        "`it's not your turn`",
    )?;
    Ok(node)
}

/// Recognizes the reusable condition envelope `if this spell was kicked,`.
///
/// The spell reference is read by the shared atom reader with the shared
/// reference automaton, so the condition retains the same binding semantics
/// as an effect source.
pub(in crate::oracle::canonical) fn recognize_kicked_condition(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<ConditionNode> {
    let context = ConditionContext::standalone(
        ConditionScope::Only(ConditionFamily::CastFact),
        name_links,
        name_failure,
        false,
    );
    let node = recognize_family_envelope(cursor, "condition.kicked.if", &context)?;
    cursor.enter("condition.kicked.fact");
    cursor.require(
        matches!(
            node,
            BooleanConditionNode::Atom(ConditionAtom::CastFact(CastFactNode {
                fact: CastFact::Kicked,
                ..
            }))
        ),
        "`was kicked`",
    )?;
    Ok(node)
}

#[cfg(test)]
#[path = "condition_controlled_presence_tests.rs"]
mod controlled_presence_tests;

#[cfg(test)]
#[path = "condition_count_comparative_tests.rs"]
mod count_comparative_tests;
