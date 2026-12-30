use super::super::{MachineResult, OracleTokenCursor, parse_number_word, parse_ordinal_word};
use super::arithmetic_expression::recognize_arithmetic_expression;
use super::{
    EventNumericBinding, NumericAtom, NumericExpression, TargetBinding,
    recognize_source_object_property,
};

/// Resolves Oracle's quantity anaphor (`that many`, `that much`, and the
/// damage nouns `that damage`, `that amount of damage`, `that excess
/// damage`) through one quantity antecedent, in this order (CR 608.2c):
///
/// ```text
/// ThatQuantity := "that" ("many" | "much")
///               | "that" "damage"                 the event's damage amount
///               | "that" "amount" "of" ▸NOUN      (the noun stays the parent's)
///               | "that" "excess" "damage"        the excess damage result
/// Antecedent   := parent binding | event quantity | cost-chosen number
///               | preposed threshold (`if N or more MEASURE, ... that many`)
///               | an earlier action's result
/// ```
///
/// An explicit parent binding wins; otherwise the binding the enclosing
/// triggered ability installed on the cursor applies; then the payer-chosen
/// number of an activation's cost; then the measure of the preposed
/// threshold condition governing the clause; otherwise the nearest earlier
/// action of the enclosing program. Without any it is a failure.
pub(in crate::oracle::canonical) fn recognize_that_many_event_value(
    cursor: &mut OracleTokenCursor<'_>,
    binding: Option<EventNumericBinding>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.event-anaphor.demonstrative");
    cursor.consume("that")?;
    cursor.enter("numeric.event-anaphor.quantity");
    let event = binding.or(cursor.event_numeric_binding());
    // `that excess damage`: the excess-damage result the shared `the
    // excess damage dealt this way` reader restates (CR 120.4a).
    if word_is(cursor, 0, "excess") && word_is(cursor, 1, "damage") {
        cursor.consume_phrase(&["excess", "damage"])?;
        return excess_damage_reader(cursor);
    }
    // `that damage`, `that amount of damage`: the damage the event
    // records (CR 120.1, 603.2). `that amount of` leaves its noun to the
    // parent, as `that much` does.
    let damage_noun = word_is(cursor, 0, "damage");
    let amount_of =
        word_is(cursor, 0, "amount") && word_is(cursor, 1, "of") && word_is(cursor, 2, "damage");
    if damage_noun || amount_of {
        cursor.enter("numeric.event-anaphor.damage");
        cursor.require(
            event == Some(EventNumericBinding::DamageAmount),
            "a damage event that records the amount dealt (`that damage`)",
        )?;
        if damage_noun {
            cursor.consume("damage")?;
        } else {
            cursor.consume_phrase(&["amount", "of"])?;
        }
        return Ok(NumericExpression::EventValue(
            EventNumericBinding::DamageAmount,
        ));
    }
    // `that amount of NOUN` restates a mass quantity as `that much` does;
    // its noun (`life`) stays the parent's.
    let quantity = if word_is(cursor, 0, "amount") && word_is(cursor, 1, "of") {
        cursor.consume_phrase(&["amount", "of"])?;
        "much".to_string()
    } else {
        let quantity = cursor
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("many") || raw.eq_ignore_ascii_case("much"))
            .ok_or_else(|| cursor.fail("many or much"))?
            .to_string();
        cursor.consume(&quantity)?;
        quantity
    };
    cursor.enter("numeric.event-anaphor.resolve");
    match event {
        Some(binding) => Ok(NumericExpression::EventValue(binding)),
        // Without an event quantity the antecedent is the result of an
        // earlier action of the same program (CR 608.2c); the program
        // lowering binds it or fails explicitly.
        // The first action of an activation restates its payer-chosen
        // cost number (`Remove any number of counters: ... that many`).
        None => match super::cost_chosen_amount_anaphor(cursor) {
            Some(amount) => Ok(amount),
            // `if one or more creatures died this turn, you gain that much
            // life`: the measure of the threshold that governs the clause.
            None => match super::preposed_threshold_quantity(cursor) {
                Some(measure) => Ok(measure),
                None => super::action_result_anaphor(cursor, quantity.eq_ignore_ascii_case("much")),
            },
        },
    }
}

/// The program reader of an excess-damage result: the nearest earlier
/// damage action of the program (`ActionResultQuantity::ExcessDamage`). The
/// first action of a program has none.
fn excess_damage_reader(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.excess-damage.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier damage action of this program whose excess damage the phrase restates",
    )?;
    Ok(NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity: super::ActionResultQuantity::ExcessDamage,
    })
}

/// `the number of card types among COLLECTION`: the shared `the number of`
/// aggregate whose measure is card types. A parent that needs exactly this
/// measure (a characteristic-defining P/T) type-checks the aggregate it
/// read; the phrase itself is no separate grammar.
pub(in crate::oracle::canonical) fn recognize_distinct_card_type_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let count = super::recognize_number_of_count(cursor)?;
    cursor.enter("numeric.distinct-card-types.measure");
    cursor.require(
        matches!(count, NumericExpression::CountDistinctCardTypes { .. }),
        "the number of card types among a graveyard collection",
    )?;
    Ok(count)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumericState {
    Start,
    Literal,
    Variable,
    Complete,
}

/// Recognizes one atomic numeric expression without rebuilding source text.
/// Compound arithmetic can call this machine for each operand later.
pub(in crate::oracle::canonical) fn recognize_numeric_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericAtom> {
    let mut state = NumericState::Start;
    let mut value = None;
    loop {
        state = match state {
            NumericState::Start => {
                cursor.enter("numeric.atom.start");
                let token = cursor
                    .peek_token()
                    .ok_or_else(|| cursor.fail("integer, number word, or X"))?;
                if token.raw.eq_ignore_ascii_case("x") {
                    NumericState::Variable
                } else if parse_number_word(&token.raw).is_some() {
                    NumericState::Literal
                } else {
                    return Err(cursor.fail("integer, number word, or X"));
                }
            }
            NumericState::Literal => {
                cursor.enter("numeric.atom.literal");
                // Articles keep their lexical determiner role. In a numeric
                // expression this child resolves their contextual value to
                // one; it must not force the dictionary to classify all `a`
                // tokens as quantities before their parent is known.
                let article = cursor.peek_token().is_some_and(|token| {
                    token.token_type == "quantifierWord"
                        && (token.raw.eq_ignore_ascii_case("a")
                            || token.raw.eq_ignore_ascii_case("an"))
                });
                let token = if article {
                    cursor.consume_type("quantifierWord")?
                } else {
                    cursor.consume_type("quantity")?
                };
                value = Some(NumericAtom::Integer(
                    parse_number_word(&token.raw)
                        .ok_or_else(|| cursor.fail("a supported literal quantity"))?,
                ));
                NumericState::Complete
            }
            NumericState::Variable => {
                cursor.enter("numeric.atom.variable");
                cursor.consume("x")?;
                value = Some(NumericAtom::VariableX);
                NumericState::Complete
            }
            NumericState::Complete => {
                cursor.enter("numeric.atom.complete");
                return cursor.require_value(value, "a populated numeric atom");
            }
        };
    }
}

/// Recognizes one ordinal literal as a reusable numeric child. Sequence
/// constraints (for example, consecutive turns) remain the responsibility of
/// the parent that owns the surrounding list.
pub(in crate::oracle::canonical) fn recognize_ordinal_atom(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<i64> {
    cursor.enter("numeric.ordinal.literal");
    let token = cursor
        .peek_token()
        .ok_or_else(|| cursor.fail("an ordinal literal"))?;
    let value = parse_ordinal_word(&token.raw).ok_or_else(|| cursor.fail("an ordinal literal"))?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumericExpressionState {
    Start,
    Equality,
    ObjectReference,
    Property,
    Complete,
}

/// Named anaphora retain their required nominal type until the parent can
/// validate it against the original target slot. Lexical recognition alone
/// does not establish that a target is an artifact, creature, or permanent.
fn recognize_numeric_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
) -> MachineResult<(TargetBinding, Option<super::ObjectPredicate>)> {
    cursor.enter("numeric.expression.object-reference");
    let reference = super::recognize_typed_target_reference(
        cursor,
        antecedent,
        "numeric.expression.object-reference.nominal",
    )?;
    Ok((
        reference.binding,
        reference
            .required_nominal
            .map(super::TargetNominal::as_predicate),
    ))
}

/// `its PROPERTY` at an operand position: the possessive object property
/// the object-reference state reads, with the property word of the shared
/// selector numeric-property reader.
fn possessive_property_operand_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "its")
        && (super::numeric_property_starts_at(cursor, 1) || super::loyalty_property_at(cursor, 1))
}

/// Recognizes one leaf of the shared arithmetic grammar without reconstructing
/// text. Object anaphora must resolve through parent memory.
pub(in crate::oracle::canonical) fn recognize_numeric_primary_expression(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
) -> MachineResult<NumericExpression> {
    let mut state = NumericExpressionState::Start;
    let mut object = None;
    let mut expression = None;
    loop {
        state = match state {
            NumericExpressionState::Start => {
                cursor.enter("numeric.expression.start");
                if cursor
                    .peek()
                    .is_some_and(|token| token.eq_ignore_ascii_case("this"))
                {
                    expression = Some(recognize_source_object_property(cursor)?);
                    NumericExpressionState::Complete
                } else if super::source_name_possessive_property_starts(cursor) {
                    // `Skanos's power`: the source by its own name.
                    expression = Some(super::recognize_source_name_possessive_property(cursor)?);
                    NumericExpressionState::Complete
                } else if cursor
                    .peek()
                    .is_some_and(|token| token.eq_ignore_ascii_case("equal"))
                {
                    NumericExpressionState::Equality
                } else if possessive_property_operand_starts(cursor) {
                    // `... power plus its toughness`: an object property is
                    // a primary of every operand position, not only the one
                    // after `equal to`; the same antecedent resolution reads
                    // it.
                    NumericExpressionState::ObjectReference
                } else {
                    expression = Some(NumericExpression::Atom(recognize_numeric_atom(cursor)?));
                    NumericExpressionState::Complete
                }
            }
            NumericExpressionState::Equality => {
                cursor.enter("numeric.expression.equality");
                cursor.consume_phrase(&["equal", "to"])?;
                if super::definite_genitive_property_starts(cursor) {
                    // `equal to the artifact's mana value`: the definite
                    // genitive of the antecedent `that artifact's` names.
                    let environment = super::installed_binding_environment(cursor);
                    expression = Some(super::recognize_definite_genitive_property(
                        cursor,
                        &environment,
                    )?);
                    NumericExpressionState::Complete
                } else if super::equal_to_quantity_family_starts(cursor) {
                    // A count, aggregate or cost-object quantity is the
                    // same `equal to` amount every action consumer reads.
                    expression = Some(super::recognize_equal_to_amount_expression(cursor, None)?);
                    NumericExpressionState::Complete
                } else if super::source_name_possessive_property_starts(cursor) {
                    // `equal to Skanos's power`: the same source-name
                    // property the bare primary reads.
                    expression = Some(super::recognize_source_name_possessive_property(cursor)?);
                    NumericExpressionState::Complete
                } else {
                    NumericExpressionState::ObjectReference
                }
            }
            NumericExpressionState::ObjectReference => {
                // Without a parent-supplied target, `that NOUN's PROPERTY`
                // is the genitive the binding environment resolves.
                // A card target a card zone change of the program moved is
                // no permanent slot of the parent: the binding environment
                // reads it as the moved card (`Return target creature card
                // ... You gain life equal to that card's toughness`).
                let moved_card_antecedent = antecedent.is_some_and(|binding| {
                    super::installed_binding_environment(cursor)
                        .card_target
                        .as_ref()
                        .is_some_and(|target| target.binding == binding)
                });
                if (antecedent.is_none() || moved_card_antecedent)
                    && super::bound_object_property_starts(cursor)
                {
                    let environment = super::installed_binding_environment(cursor);
                    expression = Some(super::recognize_registry_genitive_property(
                        cursor,
                        &environment,
                    )?);
                    NumericExpressionState::Complete
                } else if let Some(binding) = antecedent
                    .filter(|_| moved_card_antecedent && possessive_property_operand_starts(cursor))
                {
                    // `Return target creature card ... You gain life equal
                    // to its mana value`: the card that move produced, as
                    // `that card's` reads it.
                    expression = Some(super::recognize_moved_card_possessive_property(
                        cursor, binding,
                    )?);
                    NumericExpressionState::Complete
                } else if antecedent.is_none() && super::source_loyalty_starts(cursor) {
                    // `equal to this planeswalker's loyalty`.
                    expression = Some(recognize_source_object_property(cursor)?);
                    NumericExpressionState::Complete
                } else if (antecedent.is_none()
                    && super::environment_possessive_property_starts(cursor))
                    || super::distributive_member_possessive_starts(cursor)
                {
                    // `its power` without a parent target: the binding
                    // environment's possessive antecedent.
                    let environment = super::installed_binding_environment(cursor);
                    expression = Some(super::recognize_environment_possessive_property(
                        cursor,
                        &environment,
                    )?);
                    NumericExpressionState::Complete
                } else {
                    object = Some(recognize_numeric_object_reference(cursor, antecedent)?);
                    NumericExpressionState::Property
                }
            }
            NumericExpressionState::Property => {
                cursor.enter("numeric.expression.property");
                let (binding, nominal) = cursor
                    .require_value(object.take(), "a resolved object for the numeric property")?;
                if super::loyalty_property_at(cursor, 0) {
                    // `Target planeswalker ... deals damage equal to its
                    // loyalty`: the loyalty counters on the declared
                    // object (CR 306.5b).
                    cursor.consume("loyalty")?;
                    return super::object_loyalty(
                        cursor,
                        super::PermanentEffectReference::Target(binding),
                    );
                }
                let property = super::recognize_selector_numeric_property(cursor)?;
                expression = Some(match nominal {
                    Some(required_nominal) => NumericExpression::QualifiedTargetProperty {
                        object: binding,
                        required_nominal,
                        property,
                    },
                    None => match property {
                        super::SelectorNumericProperty::Power => {
                            NumericExpression::PowerOf(binding)
                        }
                        super::SelectorNumericProperty::ManaValue => {
                            NumericExpression::ManaValueOf(binding)
                        }
                        // Keep the new property typed even without an explicit noun.
                        super::SelectorNumericProperty::Toughness => {
                            NumericExpression::QualifiedTargetProperty {
                                object: binding,
                                required_nominal: super::ObjectPredicate::ObjectKind(
                                    super::ObjectKind::Permanent,
                                ),
                                property,
                            }
                        }
                    },
                });
                NumericExpressionState::Complete
            }
            NumericExpressionState::Complete => {
                cursor.enter("numeric.expression.complete");
                return cursor.require_value(expression, "a populated numeric expression");
            }
        };
    }
}

/// Recognizes one numeric expression through the shared precedence-aware
/// arithmetic machine. Its primary leaves retain the existing typed numeric
/// atoms and object-property references.
pub(in crate::oracle::canonical) fn recognize_numeric_expression(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_expression(cursor, antecedent)
}

/// The postposed `equal to AMOUNT` that states a deferred `a number of`
/// quantity (CR 107.1, [`super::DeferredQuantity`]): read at the position
/// the counting parent's operand continuation reached, after its noun and
/// tails. The amount is the shared definition grammar of every `equal to`
/// frame (counts, aggregates, possessive properties, arithmetic such as
/// `three minus X`); `subject` is the parent's own object, the antecedent
/// of `it` in the amount when the environment names none. Without the
/// phrase the determiner stated no amount, and the read fails here.
pub(in crate::oracle::canonical) fn recognize_postposed_equal_amount(
    cursor: &mut OracleTokenCursor<'_>,
    subject: Option<super::LocalObjectReference>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.postposed-amount.equal-to");
    cursor.require(
        word_is(cursor, 0, "equal") && word_is(cursor, 1, "to"),
        "the postposed `equal to AMOUNT` stating a deferred `a number of` quantity",
    )?;
    cursor.consume_phrase(&["equal", "to"])?;
    cursor.enter("numeric.postposed-amount.value");
    super::recognize_equal_to_amount_expression(cursor, subject)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceCastXExpressionState {
    Start,
    Half,
    OptionalOf,
    Variable,
    Complete,
}

/// Recognizes the value of X retained from casting the current source, either
/// directly or through Oracle's `half [of] X` arithmetic prefix. The parent
/// owns the following noun and any explicit `rounded down` confirmation.
pub(in crate::oracle::canonical) fn recognize_source_cast_x_numeric_expression(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let mut state = SourceCastXExpressionState::Start;
    let mut halved = false;
    loop {
        state = match state {
            SourceCastXExpressionState::Start => {
                cursor.enter("numeric.source-cast-x.start");
                match cursor.peek() {
                    Some(raw) if raw.eq_ignore_ascii_case("half") => {
                        SourceCastXExpressionState::Half
                    }
                    Some(raw) if raw.eq_ignore_ascii_case("x") => {
                        SourceCastXExpressionState::Variable
                    }
                    _ => return Err(cursor.fail("X or `half X` from the source's cast value")),
                }
            }
            SourceCastXExpressionState::Half => {
                cursor.enter("numeric.source-cast-x.half");
                let token = cursor.consume_type("numericOperatorWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("half"),
                    "the `half` operator",
                )?;
                halved = true;
                SourceCastXExpressionState::OptionalOf
            }
            SourceCastXExpressionState::OptionalOf => {
                cursor.enter("numeric.source-cast-x.optional-of");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
                {
                    cursor.consume("of")?;
                }
                SourceCastXExpressionState::Variable
            }
            SourceCastXExpressionState::Variable => {
                cursor.enter("numeric.source-cast-x.variable");
                let token_index = cursor.position();
                let token = cursor
                    .peek_token()
                    .ok_or_else(|| cursor.fail("the source cast X value"))?;
                if token.token_type != "quantity" || !token.raw.eq_ignore_ascii_case("x") {
                    return Err(cursor.fail_with_span(
                        "the source cast X value",
                        token_index,
                        token.span_start,
                        token.span_end,
                        token.raw.clone(),
                    ));
                }
                cursor.advance_to(token_index + 1)?;
                SourceCastXExpressionState::Complete
            }
            SourceCastXExpressionState::Complete => {
                cursor.enter("numeric.source-cast-x.complete");
                let expression = NumericExpression::SourceCastX;
                return if halved {
                    NumericExpression::divide_rounded_down(expression, 2)
                        .ok_or_else(|| cursor.fail("a positive literal divisor"))
                } else {
                    Ok(expression)
                };
            }
        };
    }
}

/// A typed quantity read from a game record or an aggregate of a collection
/// rather than from one object's characteristics (CR 107.1). Each variant is
/// one reusable atom: every quantity, comparison and `where X is` slot reads
/// it through the shared arithmetic grammar, and its lowering names one
/// engine evaluator or fails explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum NumericQuantity {
    /// `the amount of [COLOR] mana spent to cast SPELL` (CR 601.2h): the
    /// spell's cast record, or a permanent's record of its own cast.
    /// `produced_by` counts only the mana a permanent of that subtype
    /// produced (`mana from a Treasure`, CR 106.3), in place of a symbol.
    ManaSpentToCast {
        spell: super::CastSpellReference,
        symbol: Option<&'static str>,
        produced_by: Option<&'static str>,
    },
    /// `time(s) you've cast your commander from the command zone this game`
    /// (CR 903.8): the casts the commander record keeps.
    CommanderCastsFromCommandZone,
    /// Counters on a holder (`for each counter on Kyler`, `the number of
    /// +1/+1 counters on lands you control`, CR 122.1): one kind or every
    /// kind.
    Counters {
        counter: Option<crate::oracle::counter_name::CounterName>,
        holder: CounterHolder,
    },
    /// The number of different values of one characteristic among a card
    /// collection (`different mana value among nonland cards in your
    /// graveyard`, CR 202.3).
    DistinctCardValues {
        measure: DistinctCardMeasure,
        collection: AggregateCollection,
    },
    /// The mana symbols of one color among the mana costs of a card
    /// collection (`black mana symbols in the mana costs of cards in your
    /// graveyard`, CR 202.1): a hybrid or Phyrexian symbol of that color
    /// counts once.
    ManaSymbolsAmongCards {
        color: crate::oracle::characteristic_vocabulary::CardColor,
        collection: AggregateCollection,
    },
    /// The greater of several quantities (`A or B, whichever is greater`).
    Greatest(Vec<NumericExpression>),
    /// The least of several quantities: the threshold of a coordinated
    /// comparison operand (`greater than A or B` holds exactly when the
    /// left side is greater than the least of A and B).
    Least(Vec<NumericExpression>),
    /// The cards in one zone of the player who performs the enclosing
    /// action (`mills half their library`, CR 401.1): the action's lowering
    /// supplies that single player, or the quantity is refused.
    ActingPlayerCards { zone: super::LocalZone },
    /// The members of a restricted player population (`the number of
    /// opponents who control an artifact`, `for each player who lost life
    /// this turn`, CR 102.1-102.3), read by the shared player-set grammar.
    Players(super::PlayerPopulationQueryNode),
    /// How many times the ability being resolved has resolved, or has been
    /// activated, during this turn (`this is the third time this ability has
    /// resolved this turn`, `this ability has been activated four or more
    /// times this turn`). The count includes the current resolution or
    /// activation; only an effect-program position reads it.
    AbilityHistory(AbilityHistoryMeasure),
    /// The sum of one numeric characteristic over a collection (`the total
    /// power of creatures you control`, `the total mana value of permanents
    /// destroyed this way`, CR 107.1): zero over an empty collection.
    PropertyTotal(PropertyTotalNode),
    /// The members of a player population whose measure compares with the
    /// ability controller's (`the number of opponents who control more
    /// lands than you`, `for each opponent who controls fewer creatures
    /// than you`, CR 102.1-102.3).
    PlayersComparedWithController {
        players: super::PlayerSetReferenceNode,
        measure: super::PlayerStateMeasure,
        operator: super::NumericComparisonOperator,
    },
    /// The number of players whose measure is the extremum of every
    /// player's (`a player has more life than each other player` holds
    /// when it is one).
    PlayersAtExtremum {
        measure: super::PlayerStateMeasure,
        extremum: super::PlayerExtremum,
    },
    /// The extremum of one measure across a player population (`the
    /// highest life total among all players`, `the lowest life total among
    /// your opponents`, CR 119.1, 102.2-102.3): a value read from every
    /// member, never a count of members.
    PlayerMeasureExtremum {
        players: super::PlayerSetReferenceNode,
        measure: super::PlayerStateMeasure,
        extremum: super::PlayerExtremum,
    },
    /// One measure of the ability's controller (`the difference` reads the
    /// cards in your hand of the comparison it restates).
    ControllerMeasure(super::PlayerStateMeasure),
    /// `your highest commander tax among your commanders` (CR 903.8): the
    /// greatest tax among the controller's commanders, zero without one.
    HighestCommanderTax,
    /// The number the payer chose while paying a cost of this activation
    /// (`for each storage counter removed this way`, CR 601.2h via 602.2b):
    /// the activation's `costChosenAmount` declaration (`quantity_slot.rs`).
    CostChosenAmount,
    /// How many times the ability's own source was kicked (CR 702.33e), or
    /// whether its one kicker cost `cost` was paid (0 or 1, CR 702.33f):
    /// the spell's cast record, kept by the permanent it became
    /// (`cast_payment_record.rs`).
    KickCount { cost: Option<String> },
    /// How many times the source's repeatable additional cost was paid
    /// (squad, CR 702.157a), kept by the permanent it became.
    AdditionalCostPaymentCount,
    /// One function of one property over the objects of a set (`the
    /// greatest power among creatures target opponent controls`, `the number
    /// of creature types among cards in your graveyard`, `for each of its
    /// colors`, CR 107.1): the shared aggregate over any object set.
    Aggregate(ObjectAggregateNode),
    /// `the difference between A and B` (CR 107.1): the absolute value of
    /// `A - B`, never negative.
    Difference(NumericExpression, NumericExpression),
    /// `cards exiled with SOURCE` (CR 607.2a): the cards the source's linked
    /// abilities exiled that are still in exile, filtered by the card
    /// predicate of the noun (`creature cards exiled with it`). Card
    /// composition pairs the reader with the face's exiling abilities and
    /// refuses a reader without one (`binding.linked-exile.producer`).
    LinkedExileCards { predicate: super::ObjectPredicate },
    /// `for each odd|even result` (CR 706.2): the dice of the latest roll
    /// of the program whose result has that parity, read from the roll's
    /// recorded results (`BIND:1..BIND:count`), never from their total.
    DieResultsOfParity { even: bool },
    /// `time(s) SOURCE attacked this game|this turn` (CR 508.1a): the
    /// attack declarations of the ability's own source as the object it is
    /// now (CR 400.7), counted from the attack records.
    SourceAttackCount { scope: AttackCountScope },
    /// `times that spell was kicked` (CR 702.33e): the kick record of the
    /// spell a cast event observed, as it was cast.
    EventSpellKickCount,
    /// `that spell's power` (CR 208.1): the power of the spell a cast event
    /// observed, as the cast record keeps it (`triggeringSpellPower`).
    EventSpellPower,
    /// `COUNTER counters your opponents have` (CR 122.1): the counters of
    /// one kind the controller's opponents have, summed over the opponents
    /// still in the game.
    OpponentCounters(crate::oracle::counter_name::CounterName),
    /// `a number from A to B chosen at random`: one integer drawn uniformly
    /// from the inclusive range with the engine's seeded generator when the
    /// program binds it. It is no die roll (CR 706.1): it publishes no roll
    /// event. `0 <= minimum <= maximum`; any other range is refused.
    RandomInteger { minimum: i64, maximum: i64 },
    /// `the chosen number`: the number the permanent stored as it entered
    /// (CR 614.12). It exists for as long as the permanent does, so every
    /// ability of the same face reads it as a literal; card composition
    /// binds it and refuses it without its unique entry choice.
    EntryChosenNumber,
    /// `unspent [COLOR] mana you have` (CR 106.4): the mana in the ability
    /// controller's pool, of every type or of the one named by its symbol.
    UnspentMana { symbol: Option<&'static str> },
    /// The number of members of one bound object set (`for each of those
    /// creatures`, `for each of them`, CR 608.2c): every object a plural
    /// target slot declared, the tokens an action created, the objects a
    /// batch event recorded or a collection an earlier action affected, as
    /// the binding environment resolves the set reference. A declared slot
    /// is resolved through the reading action's targets.
    SetMembers(super::PermanentEffectReference),
    /// A definition of X evaluated as the spell is cast or the ability is
    /// activated (`where X is ... as you cast this spell`, CR 601.2b-601.2d,
    /// 602.2b): the value is locked at announcement. Only the declarations
    /// announced with it may read it; no resolving action re-reads the
    /// expression, so this wrapper has no resolution lowering.
    Announced(NumericExpression),
    /// One quantity of the program's latest vote tally (CR 701.38a): the
    /// votes of one option, the most votes of any other option, or the
    /// number of options tied for the most votes (`choice_procedure.rs`).
    Vote(super::VoteQuantity),
    /// A characteristic of an object target the operand itself declares
    /// (`the power of target creature you control`, `target creature's
    /// power`, CR 115.1, 601.2c): the reading action's program declares
    /// the slot and the value is read from the chosen object.
    DeclaredTargetProperty(DeclaredTargetPropertyNode),
    /// The damage one recipient was dealt this turn (`the damage already
    /// dealt to that player this turn`, `the damage dealt to target
    /// opponent this turn`, CR 120.3), totalled from the turn's damage
    /// records of that recipient.
    DamageReceivedThisTurn(DamageReceivedNode),
    /// The objects a casting cost of the spell paid with, restated by its
    /// effect (`the total power of the sacrificed creatures`, `the number
    /// of cards discarded this way`, CR 601.2h, 608.2h): card composition
    /// binds it to the same face's paying cost (`for_each_count.rs`).
    CostPaidSet(super::CostPaidSetNode),
    /// The events of this turn whose player is one player named by its own
    /// identity (`the number of cards target opponent discarded this turn`,
    /// `cards put into their graveyard from anywhere this turn`, CR 404.2,
    /// 701.9), read by `for_each_count.rs`.
    PlayerHistory(PlayerHistoryCountNode),
    /// `the number of colors in your commanders' color identity` (CR 903.4):
    /// zero without a commander.
    CommanderIdentityColors,
}

/// The history of this turn of one player named by its own identity. The
/// pattern's own relative player is unused (`HistoryPlayer::Any`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerHistoryCountNode {
    pub player: super::RelatedPlayer,
    pub pattern: super::EventHistoryPattern,
}

/// `the PROPERTY of target SLOT` / `target NOUN's PROPERTY`: one object
/// target slot a numeric operand declares, read for one characteristic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DeclaredTargetPropertyNode {
    /// The declared slot: exactly one object target, never a player, a
    /// spell or `any target`.
    pub slot: super::TargetSlot,
    pub property: super::SelectorNumericProperty,
    /// The program position of the action whose operand declares it.
    pub binding: usize,
    /// The token index of `target`, so two operands of one action declare
    /// two slots.
    pub site: usize,
}

impl DeclaredTargetPropertyNode {
    fn uses_x(&self) -> bool {
        target_selector_uses_x(&self.slot.selector)
    }
}

/// Whether a declared object selector reads X in its predicate.
fn target_selector_uses_x(selector: &super::TargetSelector) -> bool {
    match selector {
        super::TargetSelector::Object(predicate)
        | super::TargetSelector::ControlledObject { predicate, .. } => {
            super::object_predicate_uses_x(predicate)
        }
        super::TargetSelector::Union(branches) => branches.iter().any(target_selector_uses_x),
        super::TargetSelector::Any
        | super::TargetSelector::Player(_)
        | super::TargetSelector::StackItem(_) => false,
    }
}

/// The recipient of a turn's damage history named by its own identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamageHistoryRecipient {
    /// A player the reading action declares (`target opponent`) or the
    /// binding environment names (`that player`).
    Player(super::RelatedPlayer),
    /// A permanent the binding environment names (`it`, `this creature`,
    /// `that creature`), the damage records of that object.
    Object(super::PermanentEffectReference),
}

/// `the [total] [amount of] [combat|noncombat] damage [already] dealt to
/// RECIPIENT [so far] this turn`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DamageReceivedNode {
    pub recipient: DamageHistoryRecipient,
    /// `combat` / `noncombat` damage only (CR 510.2); `None` for every
    /// damage record.
    pub combat: Option<bool>,
}

impl DamageReceivedNode {
    /// Whether the recipient is a declared target slot of the reading
    /// action (`dealt to it` naming that action's own target).
    fn names_declared_slot(&self) -> bool {
        matches!(
            self.recipient,
            DamageHistoryRecipient::Object(
                super::PermanentEffectReference::Target(_)
                    | super::PermanentEffectReference::TargetSet(_)
            )
        )
    }
}

impl NumericExpression {
    /// The expression an announcement-time definition wraps
    /// (`NumericQuantity::Announced`), or `None` for any other expression.
    pub(in crate::oracle::canonical) fn announced_value(&self) -> Option<&NumericExpression> {
        match self {
            Self::Quantity(quantity) => match quantity.as_ref() {
                NumericQuantity::Announced(inner) => Some(inner),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The period an attack count reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttackCountScope {
    /// `this game`: every attack of the object since it is that object.
    Game,
    /// `this turn`.
    Turn,
}

impl AttackCountScope {
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Turn => "turn",
        }
    }
}

/// `FUNCTION PROPERTY among|of OBJECTS` (CR 107.1, 202.3, 105.2, 205.2a,
/// 205.3, 122.1): one aggregate function of one property over an object
/// set. Every reader of a set (`among`, `of`, `for each ... among`, `its`)
/// produces this one node; the set is any object set the shared readers
/// name, so a new set or property needs no new numeric grammar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ObjectAggregateNode {
    pub function: AggregateFunction,
    pub property: AggregateProperty,
    pub objects: AggregateObjects,
    /// The value is undefined, not zero, over an empty set: a comparison
    /// that reads it is false (`you control the creature with the greatest
    /// power` holds only when you control a creature).
    pub require_members: bool,
}

/// How the values of the members are combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AggregateFunction {
    /// The greatest value (`the greatest|highest PROPERTY among`); zero over
    /// an empty set.
    Greatest,
    /// The least value (`the least|lowest PROPERTY among`); zero over an
    /// empty set.
    Least,
    /// The sum of the values (`the total PROPERTY of`); zero over an empty
    /// set.
    Total,
    /// The number of different values among the members (`the number of
    /// colors among`, `for each kind of counter on`); a member with several
    /// values (a multicolored permanent) contributes each of them.
    Distinct,
    /// The number of members that have the most common value (`the
    /// greatest number of creatures you control that have a creature type
    /// in common`); zero over an empty set.
    MostCommon,
}

impl AggregateFunction {
    /// Whether the function counts values, so a value-set property (colors,
    /// card types) is readable; an extremum or a total needs a number.
    pub(in crate::oracle::canonical) const fn reads_any_property(self) -> bool {
        matches!(self, Self::Distinct | Self::MostCommon)
    }

    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Greatest => "greatest",
            Self::Least => "least",
            Self::Total => "total",
            Self::Distinct => "distinct",
            Self::MostCommon => "mostCommon",
        }
    }
}

/// The property an aggregate reads on each member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AggregateProperty {
    /// CR 208.1.
    Power,
    /// CR 208.1.
    Toughness,
    /// CR 202.3.
    ManaValue,
    /// CR 105.2: an object's colors (colorless is no color).
    Colors,
    /// CR 205.2a: the card types; subtypes and supertypes are not card types.
    CardTypes,
    /// CR 205.3m: the creature types (a changeling has every one).
    CreatureTypes,
    /// CR 205.3i, 305.6: the basic land types.
    BasicLandTypes,
    /// CR 122.1: the kinds of counters on an object.
    CounterKinds,
    /// CR 201.2: the names.
    Names,
}

impl AggregateProperty {
    /// Whether the property is one number per member, which every function
    /// reads; the other properties are value sets only `Distinct` counts.
    pub(in crate::oracle::canonical) const fn is_numeric(self) -> bool {
        matches!(self, Self::Power | Self::Toughness | Self::ManaValue)
    }

    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::Toughness => "toughness",
            Self::ManaValue => "manaValue",
            Self::Colors => "colors",
            Self::CardTypes => "cardTypes",
            Self::CreatureTypes => "creatureTypes",
            Self::BasicLandTypes => "basicLandTypes",
            Self::CounterKinds => "counterKinds",
            Self::Names => "names",
        }
    }

    pub(in crate::oracle::canonical) const fn from_selector(
        property: super::SelectorNumericProperty,
    ) -> Self {
        match property {
            super::SelectorNumericProperty::Power => Self::Power,
            super::SelectorNumericProperty::Toughness => Self::Toughness,
            super::SelectorNumericProperty::ManaValue => Self::ManaValue,
        }
    }
}

/// The objects an aggregate reads, each read by a shared reader: a
/// battlefield collection of the shared object query (any player relation,
/// `other`), the cards of one zone of the shared scoped query, a union of
/// such sets, one object a reference names, the spell a cast event records,
/// or the objects an earlier action of the program affected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AggregateObjects {
    Permanents(super::ObjectQueryNode),
    Cards(Box<super::ScopedObjectQueryNode>),
    Union(Vec<AggregateObjects>),
    Object(super::PermanentEffectReference),
    /// `that spell`: the spell the cast event observed (CR 601.2i).
    EventSpell,
    /// `cards discarded this way`: the objects the nearest earlier action of
    /// the restated verb affected, bound by the program lowering (CR 608.2c).
    ActionResult {
        reader: usize,
        reference: super::ActionResultReferenceNode,
    },
    /// `among those creatures`, `among them`, `of those cards`: every member
    /// of one bound object set the binding environment resolves (a plural
    /// target slot, created tokens, a batch event's objects), as opposed to
    /// `Object`, which names one object (CR 608.2c).
    Set(super::PermanentEffectReference),
    /// `cards exiled with this NOUN|it` (CR 607.2a): the cards the source's
    /// linked abilities exiled, restricted by the counted noun. Card
    /// composition pairs the reader with the exiles of its face.
    LinkedExile(super::ObjectPredicate),
}

impl AggregateObjects {
    fn uses_x(&self) -> bool {
        match self {
            Self::Permanents(query) => super::object_predicate_uses_x(&query.predicate),
            Self::Cards(cards) => cards.uses_x(),
            Self::LinkedExile(predicate) => super::object_predicate_uses_x(predicate),
            Self::Union(parts) => parts.iter().any(Self::uses_x),
            Self::Object(_) | Self::Set(_) | Self::EventSpell | Self::ActionResult { .. } => false,
        }
    }

    /// Whether the set names a declared target slot of the reading action
    /// (`its colors` of a target). A player relation to a declared player
    /// (`creatures target opponent controls`) is declared by the program
    /// lowering, like every count of such a collection.
    fn requires_target_binding(&self) -> bool {
        match self {
            Self::Permanents(_) | Self::LinkedExile(_) => false,
            Self::Cards(cards) => cards.requires_target_binding(),
            Self::Union(parts) => parts.iter().any(Self::requires_target_binding),
            Self::Object(
                super::PermanentEffectReference::Target(_)
                | super::PermanentEffectReference::TargetSet(_),
            )
            | Self::Set(
                super::PermanentEffectReference::Target(_)
                | super::PermanentEffectReference::TargetSet(_),
            ) => true,
            Self::Object(_) | Self::Set(_) | Self::EventSpell | Self::ActionResult { .. } => false,
        }
    }

    /// Whether the set excludes the ability source (`other creatures you
    /// control`): only a permanent collection states it.
    fn excludes_source(&self) -> bool {
        match self {
            Self::Permanents(query) => query.exclude_source,
            Self::Union(parts) => parts.iter().any(Self::excludes_source),
            Self::Cards(_)
            | Self::LinkedExile(_)
            | Self::Object(_)
            | Self::Set(_)
            | Self::EventSpell
            | Self::ActionResult { .. } => false,
        }
    }
}

impl ObjectAggregateNode {
    /// The aggregate as a numeric expression. An extremum or a total of a
    /// non-numeric property is no number and is refused.
    pub(in crate::oracle::canonical) fn into_expression(self) -> Option<NumericExpression> {
        (self.function.reads_any_property() || self.property.is_numeric())
            .then(|| NumericExpression::Quantity(Box::new(NumericQuantity::Aggregate(self))))
    }
}

/// The per-turn record of the resolving ability itself (CR 113.3, 602.1,
/// 603.1): its resolutions or its activations this turn, or the times its
/// resolutions added mana (CR 106.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AbilityHistoryMeasure {
    ResolutionsThisTurn,
    ActivationsThisTurn,
    ManaAddsThisTurn,
}

impl AbilityHistoryMeasure {
    /// The runtime numeric kind that counts this record.
    pub(in crate::oracle::canonical) const fn ir_kind(self) -> &'static str {
        match self {
            Self::ResolutionsThisTurn => "abilityResolutionsThisTurn",
            Self::ActivationsThisTurn => "abilityActivationsThisTurn",
            Self::ManaAddsThisTurn => "abilityManaAddsThisTurn",
        }
    }

    /// Whether a triggered ability being put on the stack already reads the
    /// record (CR 603.4): the mana its earlier resolutions added does not
    /// include the pending one, whereas a resolution or activation count
    /// includes the current resolution and exists only while it resolves.
    pub(in crate::oracle::canonical) const fn readable_as_trigger_guard(self) -> bool {
        matches!(self, Self::ManaAddsThisTurn)
    }
}

/// `the total PROPERTY of COLLECTION`: one characteristic summed over a
/// collection the shared readers name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PropertyTotalNode {
    pub property: super::SelectorNumericProperty,
    pub collection: PropertyTotalCollection,
}

/// The collections a total reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PropertyTotalCollection {
    /// The objects an earlier action of the program affected (`permanents
    /// destroyed this way`, CR 608.2c), read as last known information once
    /// they left the battlefield (CR 608.2h). `reader` is the action whose
    /// argument reads the total; the program lowering binds the producer.
    ActionResult {
        reader: usize,
        reference: super::ActionResultReferenceNode,
    },
}

/// Where a counter query reads counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CounterHolder {
    /// The ability's own source.
    Source,
    /// Each permanent of a battlefield collection (`lands you control`).
    Permanents(super::ObjectQueryNode),
    /// The one object the binding environment names with `it` (`the
    /// number of counters on it` after `Exile target creature`, `for each
    /// counter on it` of a dying creature): read live while it is the same
    /// permanent, else from its last known information (CR 608.2h).
    Object(super::PermanentEffectReference),
}

/// The objects an aggregate reads: cards in a zone of the shared scoped
/// query (`cards in your graveyard`), or the permanents the ability's
/// controller controls (`nonland permanents you control`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AggregateCollection {
    Cards(Box<super::ScopedObjectQueryNode>),
    Permanents(super::ObjectQueryNode),
}

impl AggregateCollection {
    fn uses_x(&self) -> bool {
        match self {
            Self::Cards(cards) => cards.uses_x(),
            Self::Permanents(query) => super::object_predicate_uses_x(&query.predicate),
        }
    }

    fn requires_target_binding(&self) -> bool {
        match self {
            Self::Cards(cards) => cards.requires_target_binding(),
            Self::Permanents(_) => false,
        }
    }
}

/// A characteristic whose distinct values a card collection aggregates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DistinctCardMeasure {
    /// CR 202.3.
    ManaValue,
}

impl NumericQuantity {
    pub(in crate::oracle::canonical) fn uses_x(&self) -> bool {
        match self {
            Self::Greatest(operands) | Self::Least(operands) => {
                operands.iter().any(NumericExpression::uses_x)
            }
            Self::Counters {
                holder: CounterHolder::Permanents(query),
                ..
            } => super::object_predicate_uses_x(&query.predicate),
            Self::DistinctCardValues { collection, .. }
            | Self::ManaSymbolsAmongCards { collection, .. } => collection.uses_x(),
            Self::Aggregate(node) => node.objects.uses_x(),
            Self::Difference(left, right) => left.uses_x() || right.uses_x(),
            Self::LinkedExileCards { predicate } => super::object_predicate_uses_x(predicate),
            Self::Announced(inner) => inner.uses_x(),
            Self::DeclaredTargetProperty(node) => node.uses_x(),
            Self::CostPaidSet(node) => super::object_predicate_uses_x(&node.reference.predicate),
            Self::PlayerHistory(node) => node
                .pattern
                .object
                .as_ref()
                .is_some_and(super::object_predicate_uses_x),
            Self::RandomInteger { .. }
            | Self::EntryChosenNumber
            | Self::UnspentMana { .. }
            | Self::SetMembers(_)
            | Self::Vote(_)
            | Self::DamageReceivedThisTurn(_) => false,
            Self::ManaSpentToCast { .. }
            | Self::CommanderCastsFromCommandZone
            | Self::ActingPlayerCards { .. }
            | Self::Players(_)
            | Self::AbilityHistory(_)
            | Self::PropertyTotal(_)
            | Self::PlayersComparedWithController { .. }
            | Self::PlayersAtExtremum { .. }
            | Self::PlayerMeasureExtremum { .. }
            | Self::ControllerMeasure(_)
            | Self::HighestCommanderTax
            | Self::CommanderIdentityColors
            | Self::CostChosenAmount
            | Self::KickCount { .. }
            | Self::AdditionalCostPaymentCount
            | Self::DieResultsOfParity { .. }
            | Self::SourceAttackCount { .. }
            | Self::EventSpellKickCount
            | Self::EventSpellPower
            | Self::OpponentCounters(_)
            | Self::Counters {
                holder: CounterHolder::Source | CounterHolder::Object(_),
                ..
            } => false,
        }
    }

    pub(in crate::oracle::canonical) fn requires_target_binding(&self) -> bool {
        match self {
            Self::Greatest(operands) | Self::Least(operands) => operands
                .iter()
                .any(NumericExpression::requires_target_binding),
            Self::DistinctCardValues { collection, .. }
            | Self::ManaSymbolsAmongCards { collection, .. } => {
                collection.requires_target_binding()
            }
            Self::Aggregate(node) => node.objects.requires_target_binding(),
            Self::Difference(left, right) => {
                left.requires_target_binding() || right.requires_target_binding()
            }
            // `counters on it` naming a declared target reads its slot.
            Self::Counters {
                holder: CounterHolder::Object(reference),
                ..
            } => matches!(
                reference,
                super::PermanentEffectReference::Target(_)
                    | super::PermanentEffectReference::TargetSet(_)
            ),
            Self::Announced(inner) => inner.requires_target_binding(),
            // `for each of those creatures` naming a declared slot reads it.
            Self::SetMembers(reference) => matches!(
                reference,
                super::PermanentEffectReference::Target(_)
                    | super::PermanentEffectReference::TargetSet(_)
            ),
            // `damage dealt to it` naming the action's declared target.
            Self::DamageReceivedThisTurn(node) => node.names_declared_slot(),
            // The operand declares its own slot; it reads no outer one.
            Self::DeclaredTargetProperty(_) => false,
            Self::DieResultsOfParity { .. }
            | Self::SourceAttackCount { .. }
            | Self::EventSpellKickCount
            | Self::EventSpellPower
            | Self::RandomInteger { .. }
            | Self::EntryChosenNumber
            | Self::UnspentMana { .. }
            | Self::Vote(_)
            | Self::CostPaidSet(_)
            | Self::PlayerHistory(_)
            | Self::OpponentCounters(_) => false,
            Self::ManaSpentToCast { .. }
            | Self::CommanderCastsFromCommandZone
            | Self::ActingPlayerCards { .. }
            | Self::Players(_)
            | Self::AbilityHistory(_)
            | Self::PropertyTotal(_)
            | Self::PlayersComparedWithController { .. }
            | Self::PlayersAtExtremum { .. }
            | Self::PlayerMeasureExtremum { .. }
            | Self::ControllerMeasure(_)
            | Self::HighestCommanderTax
            | Self::CommanderIdentityColors
            | Self::CostChosenAmount
            | Self::KickCount { .. }
            | Self::AdditionalCostPaymentCount
            | Self::LinkedExileCards { .. }
            | Self::Counters { .. } => false,
        }
    }

    /// Whether a count excludes the ability source (`other` in the holder).
    pub(in crate::oracle::canonical) fn excludes_source(&self) -> bool {
        match self {
            Self::Counters {
                holder: CounterHolder::Permanents(query),
                ..
            } => query.exclude_source,
            Self::Greatest(operands) | Self::Least(operands) => {
                operands.iter().any(super::count_excludes_source)
            }
            Self::Aggregate(node) => node.objects.excludes_source(),
            Self::Difference(left, right) => {
                super::count_excludes_source(left) || super::count_excludes_source(right)
            }
            Self::Announced(inner) => super::count_excludes_source(inner),
            Self::RandomInteger { .. }
            | Self::EntryChosenNumber
            | Self::UnspentMana { .. }
            | Self::SetMembers(_)
            | Self::Vote(_)
            | Self::DeclaredTargetProperty(_)
            | Self::CostPaidSet(_)
            | Self::PlayerHistory(_)
            | Self::DamageReceivedThisTurn(_) => false,
            Self::ManaSpentToCast { .. }
            | Self::CommanderCastsFromCommandZone
            | Self::Counters {
                holder: CounterHolder::Source | CounterHolder::Object(_),
                ..
            }
            | Self::DieResultsOfParity { .. }
            | Self::SourceAttackCount { .. }
            | Self::EventSpellKickCount
            | Self::EventSpellPower
            | Self::OpponentCounters(_)
            | Self::DistinctCardValues { .. }
            | Self::ManaSymbolsAmongCards { .. }
            | Self::ActingPlayerCards { .. }
            | Self::Players(_)
            | Self::AbilityHistory(_)
            | Self::PropertyTotal(_)
            | Self::PlayersComparedWithController { .. }
            | Self::PlayersAtExtremum { .. }
            | Self::PlayerMeasureExtremum { .. }
            | Self::ControllerMeasure(_)
            | Self::HighestCommanderTax
            | Self::CommanderIdentityColors
            | Self::KickCount { .. }
            | Self::AdditionalCostPaymentCount
            | Self::LinkedExileCards { .. }
            | Self::CostChosenAmount => false,
        }
    }
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
}

/// The mana a cast record distinguishes, named by its Oracle color word
/// (CR 105.1, 106.1b): the five colors and colorless.
fn spent_mana_symbol(raw: &str) -> Option<&'static str> {
    crate::oracle::characteristic_vocabulary::lookup_card_color(raw)
        .map(crate::oracle::characteristic_vocabulary::CardColor::ir_symbol)
        .or_else(|| raw.eq_ignore_ascii_case("colorless").then_some("C"))
}

/// Offset of `mana` after `the [total] amount of [COLOR]`, when the phrase
/// continues with `mana spent to cast`.
fn mana_spent_amount_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let mut offset = 1;
    if word_is(cursor, offset, "total") {
        offset += 1;
    }
    if !(word_is(cursor, 0, "the")
        && word_is(cursor, offset, "amount")
        && word_is(cursor, offset + 1, "of"))
    {
        return None;
    }
    offset += 2;
    if cursor
        .peek_ahead(offset)
        .and_then(spent_mana_symbol)
        .is_some()
    {
        offset += 1;
    }
    (word_is(cursor, offset, "mana")
        && word_is(cursor, offset + 1, "spent")
        && word_is(cursor, offset + 2, "to")
        && word_is(cursor, offset + 3, "cast"))
    .then_some(offset)
}

/// Lexical lookahead for `the [total] amount of [COLOR] mana spent to cast`.
pub(in crate::oracle::canonical) fn mana_spent_amount_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    mana_spent_amount_offset(cursor).is_some()
}

/// `the [total] amount of [COLOR] mana spent to cast SPELL` (CR 601.2h): the
/// total (or one color's) mana of a cast record. A mana type the record does
/// not distinguish (`{S}` from a snow source) is not read here.
pub(in crate::oracle::canonical) fn recognize_mana_spent_to_cast_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.mana-spent.amount");
    cursor.require(
        mana_spent_amount_starts(cursor),
        "`the amount of mana spent to cast`",
    )?;
    cursor.consume("the")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("total"))
    {
        cursor.consume("total")?;
    }
    cursor.consume_phrase(&["amount", "of"])?;
    cursor.enter("numeric.mana-spent.symbol");
    let symbol = cursor.peek().and_then(spent_mana_symbol);
    if symbol.is_some() {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.consume_phrase(&["mana", "spent", "to", "cast"])?;
    let spell = recognize_cast_record_spell(cursor)?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::ManaSpentToCast {
            spell,
            symbol,
            produced_by: None,
        },
    )))
}

/// The spell whose cast record a quantity reads (CR 601.2h): `that spell`
/// or `it` after a cast event (the observed spell), else the ability's own
/// source by `this NOUN`, its name, or a pronoun whose antecedent is the
/// source. A pronoun never mints another object.
///
/// `her`, `him` and a singular `them` name a character, which only the
/// object that has the ability is (CR 201.5): a target an earlier
/// instruction declared never takes them. `it` skips a declared land, for a
/// land is never cast (CR 305.9).
pub(in crate::oracle::canonical) fn recognize_cast_record_spell(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::CastSpellReference> {
    cursor.enter("numeric.cast-record.spell");
    let environment = super::installed_binding_environment(cursor);
    let event_spell = environment.frame.event_spell;
    if word_is(cursor, 0, "that") && word_is(cursor, 1, "spell") {
        cursor.require(
            event_spell,
            "a cast event that records the spell `that spell` names",
        )?;
        cursor.consume_phrase(&["that", "spell"])?;
        return Ok(super::CastSpellReference::EventSpell);
    }
    if word_is(cursor, 0, "this") && word_is(cursor, 1, "spell") {
        cursor.consume_phrase(&["this", "spell"])?;
        return Ok(super::CastSpellReference::Source(
            super::LocalObjectReference::SourceSelf,
        ));
    }
    if ["it", "her", "him", "them"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun))
    {
        let pronoun = cursor.peek().unwrap_or_default().to_owned();
        if event_spell && pronoun.eq_ignore_ascii_case("it") {
            cursor.consume("it")?;
            return Ok(super::CastSpellReference::EventSpell);
        }
        cursor.enter("numeric.cast-record.source-pronoun");
        let personal = !pronoun.eq_ignore_ascii_case("it");
        let declares_a_land = environment
            .object
            .as_ref()
            .and_then(|object| object.selector.as_ref())
            .is_some_and(|selector| {
                matches!(
                    selector,
                    super::TargetSelector::ControlledObject {
                        predicate: super::ObjectPredicate::CardType(super::ObjectCardType::Land),
                        ..
                    }
                )
            });
        // Another object the event is about is nearer than the source.
        let own_event = environment.frame.event_object.as_ref().is_none_or(|slot| {
            slot.reference
                == super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf)
        });
        if personal || declares_a_land && own_event {
            cursor.consume(&pronoun)?;
            return Ok(super::CastSpellReference::Source(
                super::LocalObjectReference::SourceSelf,
            ));
        }
        let antecedent = super::resolve_possessive_antecedent(&environment)
            .map_err(|expected| cursor.fail(expected))?;
        cursor.require(
            antecedent
                == super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf),
            "a pronoun that denotes the ability's own source",
        )?;
        cursor.consume(&pronoun)?;
        return Ok(super::CastSpellReference::Source(
            super::LocalObjectReference::SourceSelf,
        ));
    }
    let names = cursor.source_names().to_vec();
    super::recognize_source_reference(cursor, &names, None).map(super::CastSpellReference::Source)
}

/// `NUMBER or NUMBER, whichever is greater` (CR 107.1): lexical lookahead
/// after a left operand. The closing phrase must end the clause before a
/// sentence boundary.
pub(in crate::oracle::canonical) fn whichever_is_greater_follows(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "or")
        && (1..24)
            .take_while(|offset| {
                cursor
                    .peek_ahead(*offset)
                    .is_some_and(|raw| !matches!(raw, "." | ";" | ":"))
            })
            .any(|offset| {
                cursor.peek_ahead(offset) == Some(",")
                    && word_is(cursor, offset + 1, "whichever")
                    && word_is(cursor, offset + 2, "is")
                    && word_is(cursor, offset + 3, "greater")
            })
}

/// Closes `LEFT or RIGHT, whichever is greater` once the parent read RIGHT.
pub(in crate::oracle::canonical) fn recognize_whichever_is_greater_close(
    cursor: &mut OracleTokenCursor<'_>,
    left: NumericExpression,
    right: NumericExpression,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.greatest-of.close");
    cursor.consume_phrase(&[",", "whichever", "is", "greater"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::Greatest(vec![left, right]),
    )))
}

const HIGHEST_COMMANDER_TAX: &[&str] = &[
    "your",
    "highest",
    "commander",
    "tax",
    "among",
    "your",
    "commanders",
];

/// Lexical lookahead for `your highest commander tax among your commanders`.
pub(in crate::oracle::canonical) fn highest_commander_tax_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    HIGHEST_COMMANDER_TAX
        .iter()
        .enumerate()
        .all(|(offset, word)| word_is(cursor, offset, word))
}

/// `your highest commander tax among your commanders` (CR 903.8): the
/// commander record of the controller's commanders, read as their greatest
/// tax.
pub(in crate::oracle::canonical) fn recognize_highest_commander_tax(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.commander-tax.highest");
    cursor.consume_phrase(HIGHEST_COMMANDER_TAX)?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::HighestCommanderTax,
    )))
}

/// Lexical lookahead for the commander record countable: `time(s) you've
/// cast your commander|a commander from the command zone this game`.
pub(in crate::oracle::canonical) fn commander_cast_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_is(cursor, 0, "time") || word_is(cursor, 0, "times"))
        && (word_is(cursor, 1, "you've")
            || (word_is(cursor, 1, "you") && word_is(cursor, 2, "have")))
        && (2..5).any(|offset| word_is(cursor, offset, "cast"))
        && (3..8).any(|offset| word_is(cursor, offset, "commander"))
}

/// `time(s) you've cast your commander|a commander from the command zone
/// this game` (CR 903.8): the number of times the controller cast one of
/// their commanders from the command zone. Only its owner casts a commander
/// from the command zone, so the record of the controller's commanders is
/// that count. Any other cast history is not this record and fails.
pub(in crate::oracle::canonical) fn recognize_commander_cast_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.commander-casts.noun");
    let noun = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        noun.eq_ignore_ascii_case("time") || noun.eq_ignore_ascii_case("times"),
        "`time` or `times`",
    )?;
    cursor.consume(&noun)?;
    cursor.enter("numeric.commander-casts.actor");
    if word_is(cursor, 0, "you've") {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    } else {
        cursor.consume_phrase(&["you", "have"])?;
    }
    cursor.enter("numeric.commander-casts.verb");
    cursor.consume("cast")?;
    cursor.enter("numeric.commander-casts.object");
    if word_is(cursor, 0, "your") {
        cursor.consume("your")?;
    } else {
        cursor.consume("a")?;
    }
    cursor.consume("commander")?;
    cursor.enter("numeric.commander-casts.zone");
    cursor.consume_phrase(&["from", "the", "command", "zone"])?;
    cursor.enter("numeric.commander-casts.scope");
    cursor.consume_phrase(&["this", "game"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::CommanderCastsFromCommandZone,
    )))
}

/// Lexical lookahead: `counter(s)` with no kind, followed by its holder.
pub(in crate::oracle::canonical) fn any_counter_operand_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_is(cursor, 0, "counter") || word_is(cursor, 0, "counters"))
        && (word_is(cursor, 1, "on") || word_is(cursor, 1, "among"))
}

/// The holder of a counter query after `on`/`among`: the ability source by
/// `this NOUN`, its name or a pronoun naming it, else a battlefield
/// collection of the shared object query (`lands you control`). A collection
/// that names a target or a declared variable is not read here.
pub(in crate::oracle::canonical) fn recognize_counter_query_holder(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterHolder> {
    cursor.enter("numeric.counter-holder.relation");
    let relation = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        relation.eq_ignore_ascii_case("on") || relation.eq_ignore_ascii_case("among"),
        "`on` or `among` before the counters' holder",
    )?;
    cursor.consume(&relation)?;
    let on = relation.eq_ignore_ascii_case("on");
    let names = cursor.source_names().to_vec();
    let source_named = word_is(cursor, 0, "this")
        || (!names.is_empty()
            && super::source_reference_starts_at(cursor.position(), None, &names, None));
    if on && source_named {
        cursor.enter("numeric.counter-holder.source");
        let reference = super::recognize_source_reference(cursor, &names, None)?;
        cursor.require(
            reference == super::LocalObjectReference::SourceSelf,
            "the ability's own source",
        )?;
        return Ok(CounterHolder::Source);
    }
    if on
        && ["it", "him", "her"]
            .iter()
            .any(|pronoun| word_is(cursor, 0, pronoun))
    {
        cursor.enter("numeric.counter-holder.pronoun");
        let antecedent = recognize_counter_holder_pronoun(cursor)?;
        return Ok(
            if antecedent
                == super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf)
            {
                CounterHolder::Source
            } else {
                CounterHolder::Object(antecedent)
            },
        );
    }
    recognize_counter_query_holder_collection(cursor)
}

/// The object a counter holder pronoun (`on it`, `on him|her`) names: the
/// one antecedent the binding environment resolves for a possessive, read
/// only, so the counted holder is the same object `its power` would read
/// (the clause subject, the program's singular object, the object an
/// earlier action selected or moved, the event's subject). A gendered
/// pronoun names a character, the ability's own source (CR 201.5). A
/// missing antecedent or a set keeps the resolver's diagnostic; the
/// pronoun never mints a reference.
pub(in crate::oracle::canonical) fn recognize_counter_holder_pronoun(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::PermanentEffectReference> {
    let pronoun = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        ["it", "him", "her"]
            .iter()
            .any(|expected| pronoun.eq_ignore_ascii_case(expected)),
        "`it`, `him` or `her` naming the counters' holder",
    )?;
    let environment = super::installed_binding_environment(cursor);
    let antecedent = super::resolve_possessive_antecedent(&environment)
        .map_err(|expected| cursor.fail(expected))?;
    let source = super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf);
    cursor.require(
        pronoun.eq_ignore_ascii_case("it") || antecedent == source,
        "a gendered pronoun whose antecedent is the ability's named source",
    )?;
    cursor.consume(&pronoun)?;
    Ok(antecedent)
}

/// Lexical lookahead for a singular demonstrative holder (`that creature`,
/// `that Sliver`): the shared bound-object lookahead without its pronoun
/// forms, which the holder readers resolve themselves.
fn nominal_counter_holder_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "that") && super::bound_object_reference_starts(cursor)
}

/// The holder a demonstrative nominal names (`the number of counters on
/// that creature`, `for each fungus counter on that creature`): the same
/// antecedent the binding environment resolves for `that creature`
/// anywhere, read for its last known information like `it` is, so a
/// destroyed target or a creature that died is counted as it last existed
/// (CR 608.2h). The nominal must follow from the antecedent's declared
/// selector or event predicate; a missing antecedent keeps the resolver's
/// diagnostic and the demonstrative never mints a reference. The source
/// itself keeps its established holder.
fn recognize_nominal_counter_holder(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterHolder> {
    cursor.enter("numeric.counter-holder.nominal");
    let environment = super::installed_binding_environment(cursor);
    let reference = super::recognize_nominal_object_read(cursor, &environment)?;
    Ok(
        if reference
            == super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf)
        {
            CounterHolder::Source
        } else {
            CounterHolder::Object(reference)
        },
    )
}

/// A battlefield collection holding counters (`lands you control`): the
/// shared object query, without a target or declared variable. A singular
/// demonstrative (`on that creature`) names one bound holder instead
/// (`recognize_nominal_counter_holder`); it is read here so that every
/// counter count that reaches a holder past the source and pronoun forms
/// shares it.
pub(in crate::oracle::canonical) fn recognize_counter_query_holder_collection(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterHolder> {
    if nominal_counter_holder_starts(cursor) {
        return recognize_nominal_counter_holder(cursor);
    }
    cursor.enter("numeric.counter-holder.collection");
    let query = super::recognize_object_collection(cursor)?;
    cursor.require(
        query.denotes_battlefield_permanents(),
        "a counter holder collection anchored in the battlefield-permanent domain",
    )?;
    cursor.require(
        !super::object_predicate_uses_x(&query.predicate) && !query_names_target(&query),
        "a counter holder collection independent of targets and declared variables",
    )?;
    Ok(CounterHolder::Permanents(query))
}

/// A battlefield collection whose control relation names a declared target
/// (`creatures target player controls`) needs that declaration.
fn query_names_target(query: &super::ObjectQueryNode) -> bool {
    matches!(
        query.controller,
        Some(super::ObjectControllerScope::Player(_))
    )
}

/// `[KIND] counter(s) HOLDER` without a player holder: the counters of one
/// kind, or of every kind when no kind is named, on the holder.
pub(in crate::oracle::canonical) fn recognize_counter_quantity(
    cursor: &mut OracleTokenCursor<'_>,
    counter: Option<crate::oracle::counter_name::CounterName>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.counters.noun");
    let noun = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        noun.eq_ignore_ascii_case("counter") || noun.eq_ignore_ascii_case("counters"),
        "`counter` or `counters`",
    )?;
    cursor.consume(&noun)?;
    let holder = recognize_counter_query_holder(cursor)?;
    Ok(match (holder, counter) {
        // The established source count keeps its existing typed form.
        (CounterHolder::Source, Some(counter)) => NumericExpression::CountCounters {
            object: super::LocalObjectReference::SourceSelf,
            counter,
        },
        (holder, counter) => {
            NumericExpression::Quantity(Box::new(NumericQuantity::Counters { counter, holder }))
        }
    })
}

/// Lexical lookahead for `different mana value(s) among`.
pub(in crate::oracle::canonical) fn distinct_card_value_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "different")
        && word_is(cursor, 1, "mana")
        && (word_is(cursor, 2, "value") || word_is(cursor, 2, "values"))
        && word_is(cursor, 3, "among")
}

/// `different mana value(s) among CARDS` (CR 202.3): the number of distinct
/// mana values among a card collection of the shared scoped query.
pub(in crate::oracle::canonical) fn recognize_distinct_card_values(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.distinct-values.measure");
    cursor.consume_phrase(&["different", "mana"])?;
    let noun = cursor.peek().unwrap_or_default().to_owned();
    cursor.require(
        noun.eq_ignore_ascii_case("value") || noun.eq_ignore_ascii_case("values"),
        "`value` or `values`",
    )?;
    cursor.consume(&noun)?;
    cursor.consume("among")?;
    cursor.enter("numeric.distinct-values.collection");
    let collection = recognize_aggregate_collection(cursor)?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::DistinctCardValues {
            measure: DistinctCardMeasure::ManaValue,
            collection,
        },
    )))
}

/// The collection an aggregate reads: cards in a zone of the shared scoped
/// query, else a battlefield collection the ability's controller controls.
/// Another controller, a source exclusion or a declared operand has no
/// aggregate evaluator and fails.
fn recognize_aggregate_collection(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AggregateCollection> {
    let mut trial = cursor.clone();
    if let Ok(cards) = super::recognize_scoped_object_query(&mut trial)
        && cards.domain == super::ObjectKind::Card
        && cards.departures.is_none()
    {
        *cursor = trial;
        return Ok(AggregateCollection::Cards(Box::new(cards)));
    }
    cursor.enter("numeric.aggregate.permanents");
    let query = super::recognize_object_collection(cursor)?;
    cursor.require(
        query.denotes_battlefield_permanents()
            && query.controller == Some(super::ObjectControllerScope::AbilityController)
            && !query.exclude_source
            && !super::object_predicate_uses_x(&query.predicate),
        "cards in a zone, or permanents you control",
    )?;
    Ok(AggregateCollection::Permanents(query))
}

/// Lexical lookahead for `COLOR mana symbols in the mana costs of`.
pub(in crate::oracle::canonical) fn mana_symbols_among_cards_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
        .is_some()
        && word_is(cursor, 1, "mana")
        // `for each white mana symbol`: the singular unit of the same count.
        && (word_is(cursor, 2, "symbols") || word_is(cursor, 2, "symbol"))
        && word_is(cursor, 3, "in")
        && word_is(cursor, 4, "the")
        && word_is(cursor, 5, "mana")
        && word_is(cursor, 6, "costs")
        && word_is(cursor, 7, "of")
}

/// `COLOR mana symbol(s) in the mana costs of CARDS` (CR 202.1): the symbols
/// of that color among the mana costs of a card collection; a hybrid or
/// Phyrexian symbol of the color counts once, like devotion (CR 700.5).
pub(in crate::oracle::canonical) fn recognize_mana_symbols_among_cards(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.mana-symbols.color");
    let color = cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
        .ok_or_else(|| cursor.fail("a color"))?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.enter("numeric.mana-symbols.costs");
    let symbol = cursor.peek_ahead(1).unwrap_or_default().to_owned();
    cursor.consume_phrase(&["mana", symbol.as_str(), "in", "the", "mana", "costs", "of"])?;
    cursor.enter("numeric.mana-symbols.collection");
    let collection = recognize_aggregate_collection(cursor)?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::ManaSymbolsAmongCards { color, collection },
    )))
}

/// The player whose life history a `the life PLAYER lost this turn` amount
/// reads: a relation to the ability controller, or a player the binding
/// environment resolves (`they`, `that player`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifeHistoryActor {
    Relation(super::HistoryPlayer),
    /// `they [have]`, `that player [has]`: `recognize_numeric_bound_player`.
    Bound,
}

/// `you've|you [have]|your opponents [have]|they [have]|that player [has]`
/// before `lost|gained this turn` at `offset`: the offset of the verb and
/// the player.
fn history_life_actor(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(usize, LifeHistoryActor)> {
    let (verb, player) = if word_is(cursor, offset, "you've") {
        (
            offset + 1,
            LifeHistoryActor::Relation(super::HistoryPlayer::Controller),
        )
    } else if word_is(cursor, offset, "you") {
        let have = usize::from(word_is(cursor, offset + 1, "have"));
        (
            offset + 1 + have,
            LifeHistoryActor::Relation(super::HistoryPlayer::Controller),
        )
    } else if word_is(cursor, offset, "your") && word_is(cursor, offset + 1, "opponents") {
        let have = usize::from(word_is(cursor, offset + 2, "have"));
        (
            offset + 2 + have,
            LifeHistoryActor::Relation(super::HistoryPlayer::Opponent),
        )
    } else if word_is(cursor, offset, "they") {
        let have = usize::from(word_is(cursor, offset + 1, "have"));
        (offset + 1 + have, LifeHistoryActor::Bound)
    } else if word_is(cursor, offset, "that") && word_is(cursor, offset + 1, "player") {
        let has = usize::from(word_is(cursor, offset + 2, "has"));
        (offset + 2 + has, LifeHistoryActor::Bound)
    } else {
        return None;
    };
    ((word_is(cursor, verb, "lost") || word_is(cursor, verb, "gained"))
        && word_is(cursor, verb + 1, "this")
        && word_is(cursor, verb + 2, "turn"))
    .then_some((verb, player))
}

/// Lexical lookahead for a player's life history amount: `the [total]
/// [amount of] life PLAYER [have] lost|gained this turn`. Returns the
/// offset of the actor with the actor lookahead.
fn history_life_offset(cursor: &OracleTokenCursor<'_>) -> Option<(usize, usize, LifeHistoryActor)> {
    let mut offset = 1;
    if word_is(cursor, offset, "total") {
        offset += 1;
    }
    if word_is(cursor, offset, "amount") && word_is(cursor, offset + 1, "of") {
        offset += 2;
    }
    if !(word_is(cursor, 0, "the") && word_is(cursor, offset, "life")) {
        return None;
    }
    history_life_actor(cursor, offset + 1).map(|(verb, actor)| (offset + 1, verb, actor))
}

pub(in crate::oracle::canonical) fn history_life_amount_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    history_life_offset(cursor).is_some()
}

/// A player a numeric operand names through the binding environment:
/// `they` is the player of the action whose operand is read (each member of
/// its population in turn), else the player of the triggering event when the
/// program names no other player; `that player`, `its controller` and
/// `defending player` are the shared resolver's. Without an antecedent it
/// fails; a pronoun never mints a player.
pub(in crate::oracle::canonical) fn recognize_numeric_bound_player(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::BoundPlayerReference> {
    let environment = super::installed_binding_environment(cursor);
    if word_is(cursor, 0, "they") {
        cursor.enter("numeric.bound-player.they");
        cursor.consume("they")?;
        if environment.acting_player {
            return Ok(super::BoundPlayerReference::ActingPlayer);
        }
        if environment.player.is_none()
            && environment.player_target.is_none()
            && environment.frame.event_player
        {
            return Ok(super::BoundPlayerReference::EventPlayer);
        }
        return Err(cursor.fail("an acting or event player for `they`"));
    }
    // `each opponent loses life equal to the life that player lost this
    // turn`: inside a player population's own action, `that player` is the
    // member performing it, as `they` is.
    if environment.acting_player && word_is(cursor, 0, "that") && word_is(cursor, 1, "player") {
        cursor.enter("numeric.bound-player.acting-member");
        cursor.consume_phrase(&["that", "player"])?;
        return Ok(super::BoundPlayerReference::ActingPlayer);
    }
    cursor.enter("numeric.bound-player.reference");
    cursor.require(
        super::bound_player_reference_starts(cursor),
        "`they`, `that player` or an object's controller",
    )?;
    super::recognize_bound_player_reference(cursor, &environment)
}

/// Lexical lookahead for `recognize_numeric_bound_player`.
pub(in crate::oracle::canonical) fn numeric_bound_player_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "they") || super::bound_player_reference_starts(cursor)
}

/// Lexical lookahead for a bound player's life (`their life [total]`,
/// `that player's life [total]`): its offset after the player genitive.
fn bound_player_life_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let genitive = if word_is(cursor, 0, "their") {
        1
    } else if word_is(cursor, 0, "that") && word_is(cursor, 1, "player's") {
        2
    } else {
        return None;
    };
    word_is(cursor, genitive, "life").then_some(genitive)
}

/// Lexical lookahead for `recognize_bound_player_life`.
pub(in crate::oracle::canonical) fn bound_player_life_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    bound_player_life_offset(cursor).is_some()
}

/// `half that player's life total, rounded down`, `equal to their life`:
/// the life total (CR 119.1) of the player the binding environment names.
/// Inside an action whose player slot names a population it is the acting
/// member (CR 608.2c); otherwise it is the event's player only when the
/// program declares no other player. Any other antecedent fails explicitly.
pub(in crate::oracle::canonical) fn recognize_bound_player_life(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.bound-player-life.player");
    let genitive = cursor.require_value(
        bound_player_life_offset(cursor),
        "`their life` or `that player's life`",
    )?;
    let environment = super::installed_binding_environment(cursor);
    let player = if environment.acting_player {
        super::BoundPlayerReference::ActingPlayer
    } else if environment.player.is_none()
        && environment.player_target.is_none()
        && environment.unless_payer.is_none()
        && environment.frame.event_player
    {
        super::BoundPlayerReference::EventPlayer
    } else {
        return Err(cursor.fail("an acting or event player whose life the genitive names"));
    };
    let after_genitive = cursor.position() + genitive;
    cursor.advance_to(after_genitive)?;
    cursor.enter("numeric.bound-player-life.fact");
    cursor.consume("life")?;
    if word_is(cursor, 0, "total") {
        cursor.consume("total")?;
    }
    Ok(NumericExpression::PlayerFact {
        player: super::LocalPlayerReference::Bound(player),
        fact: super::PlayerNumericFact::LifeTotal,
    })
}

/// Resolves the bound actor of a life history amount at the cursor and
/// consumes it with its auxiliary (`they have`, `that player has`).
fn recognize_life_history_bound_actor(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::BoundPlayerReference> {
    cursor.enter("numeric.life-history.actor");
    let player = recognize_numeric_bound_player(cursor)?;
    cursor.enter("numeric.life-history.auxiliary");
    if word_is(cursor, 0, "have") {
        cursor.consume("have")?;
    } else if word_is(cursor, 0, "has") {
        cursor.consume("has")?;
    }
    Ok(player)
}

/// Reads the life history verb and scope at the cursor (`lost this turn`)
/// as the life amount the recorded events of `player` total (CR 119.3).
fn recognize_life_history_tail(
    cursor: &mut OracleTokenCursor<'_>,
    player: super::HistoryPlayer,
) -> MachineResult<NumericExpression> {
    let event = recognize_life_history_verb(cursor)?;
    Ok(NumericExpression::EventHistoryCount(Box::new(
        super::EventHistoryCountNode {
            pattern: super::EventHistoryPattern {
                event,
                player,
                object: None,
                measure: super::HistoryMeasure::Amount,
                qualifiers: super::HistoryQualifiers::default(),
            },
            scope: super::HistoryScope::ThisTurn,
            aggregate: super::HistoryAggregate::Total,
        },
    )))
}

fn recognize_life_history_verb(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::HistoryEvent> {
    cursor.enter("numeric.life-history.verb");
    let event = if word_is(cursor, 0, "lost") {
        cursor.consume("lost")?;
        super::HistoryEvent::LifeLost
    } else {
        cursor.consume("gained")?;
        super::HistoryEvent::LifeGained
    };
    cursor.enter("numeric.life-history.scope");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(event)
}

/// Reads the actor at the cursor and the tail: a controller relation is a
/// turn-history total, a bound player is that player's own life fact.
fn recognize_life_history_actor_tail(
    cursor: &mut OracleTokenCursor<'_>,
    verb: usize,
    actor: LifeHistoryActor,
) -> MachineResult<NumericExpression> {
    if let LifeHistoryActor::Relation(player) = actor {
        let verb = cursor.position() + verb;
        cursor.advance_to(verb)?;
        return recognize_life_history_tail(cursor, player);
    }
    let player = recognize_life_history_bound_actor(cursor)?;
    let fact = match recognize_life_history_verb(cursor)? {
        super::HistoryEvent::LifeLost => super::PlayerNumericFact::LifeLostThisTurn,
        super::HistoryEvent::LifeGained => super::PlayerNumericFact::LifeGainedThisTurn,
        _ => return Err(cursor.fail("a life history verb")),
    };
    Ok(NumericExpression::PlayerFact {
        player: super::LocalPlayerReference::Bound(player),
        fact,
    })
}

/// `the [total] [amount of] life you've|your opponents have|they|that
/// player lost|gained this turn` (CR 119.3): the life amount the turn's
/// records total for that player.
pub(in crate::oracle::canonical) fn recognize_history_life_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.life-history.amount");
    let (actor_offset, verb, actor) = cursor.require_value(
        history_life_offset(cursor),
        "`the life you've lost this turn`",
    )?;
    let actor_position = cursor.position() + actor_offset;
    cursor.advance_to(actor_position)?;
    recognize_life_history_actor_tail(cursor, verb - actor_offset, actor)
}

/// `1 life PLAYER [have] lost|gained this turn` after `for each` (CR 119.3):
/// one per point of life, the same history amount.
pub(in crate::oracle::canonical) fn life_point_history_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "1") && word_is(cursor, 1, "life") && history_life_actor(cursor, 2).is_some()
}

pub(in crate::oracle::canonical) fn recognize_life_point_history(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.life-history.point");
    let (verb, actor) = cursor.require_value(
        history_life_actor(cursor, 2),
        "`1 life you've lost this turn`",
    )?;
    let actor_position = cursor.position() + 2;
    cursor.advance_to(actor_position)?;
    recognize_life_history_actor_tail(cursor, verb - 2, actor)
}

/// The life verb of `1 life PLAYER lost|gained` without a turn scope at
/// `offset`: the player is the event's (`you`, `they`), and the event
/// binding the verb restates.
fn event_life_point_binding(cursor: &OracleTokenCursor<'_>) -> Option<EventNumericBinding> {
    if !(word_is(cursor, 0, "1")
        && word_is(cursor, 1, "life")
        && (word_is(cursor, 2, "you") || word_is(cursor, 2, "they")))
    {
        return None;
    }
    // `1 life you lost this turn` is the turn's history, not the event's.
    if word_is(cursor, 4, "this") {
        return None;
    }
    if word_is(cursor, 3, "lost") {
        Some(EventNumericBinding::LifeLost)
    } else if word_is(cursor, 3, "gained") {
        Some(EventNumericBinding::LifeGained)
    } else {
        None
    }
}

/// Lexical lookahead for `1 life you lost|gained` after `for each`.
pub(in crate::oracle::canonical) fn event_life_point_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    event_life_point_binding(cursor).is_some()
}

/// `1 life you lost|gained` after `for each` inside a life-loss or life-gain
/// trigger (`Whenever you lose life, for each 1 life you lost, ...`, CR
/// 119.3, 119.10): one per point of the amount the triggering event records.
/// Outside an event that records that amount it fails; it never reads the
/// turn's history in its place.
pub(in crate::oracle::canonical) fn recognize_event_life_point(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.event-life-point.amount");
    let binding = cursor.require_value(
        event_life_point_binding(cursor),
        "`1 life you lost` or `1 life you gained`",
    )?;
    cursor.consume_phrase(&["1", "life"])?;
    let player = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&player)?;
    let verb = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&verb)?;
    cursor.enter("numeric.event-life-point.binding");
    cursor.require(
        cursor.event_numeric_binding() == Some(binding),
        "a life event that records the amount this phrase restates",
    )?;
    Ok(NumericExpression::EventValue(binding))
}

/// The recipient of a turn's damage history at `offset` (`you`, `your
/// opponents`) with its width.
fn damage_history_recipient(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(super::HistoryPlayer, usize)> {
    if word_is(cursor, offset, "you") {
        Some((super::HistoryPlayer::Controller, 1))
    } else if word_is(cursor, offset, "your") && word_is(cursor, offset + 1, "opponents") {
        Some((super::HistoryPlayer::Opponent, 2))
    } else {
        None
    }
}

/// The offsets of `damage` and of the recipient in `the [total] [amount of]
/// [combat|noncombat] damage [already] dealt to RECIPIENT [so far] this
/// turn`, with the recipient relation.
fn damage_history_offsets(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, usize, super::HistoryPlayer, usize)> {
    if !word_is(cursor, 0, "the") {
        return None;
    }
    let mut offset = 1;
    if word_is(cursor, offset, "total") {
        offset += 1;
    }
    if word_is(cursor, offset, "amount") && word_is(cursor, offset + 1, "of") {
        offset += 2;
    }
    if word_is(cursor, offset, "combat") || word_is(cursor, offset, "noncombat") {
        offset += 1;
    }
    let damage = offset;
    let (recipient_at, player, width) = damage_history_relation(cursor, damage)?;
    Some((damage, recipient_at, player, width))
}

/// The relation after the `damage` noun at `damage`: `[already] dealt to
/// RECIPIENT [so far] this turn`, with the recipient's offset, relation and
/// width. Shared by the definite amount (`the damage dealt to you this
/// turn`) and the per-point unit (`1 damage dealt to you this turn`).
fn damage_history_relation(
    cursor: &OracleTokenCursor<'_>,
    damage: usize,
) -> Option<(usize, super::HistoryPlayer, usize)> {
    if !word_is(cursor, damage, "damage") {
        return None;
    }
    let mut offset = damage + 1;
    if word_is(cursor, offset, "already") {
        offset += 1;
    }
    if !(word_is(cursor, offset, "dealt") && word_is(cursor, offset + 1, "to")) {
        return None;
    }
    let recipient_at = offset + 2;
    let (player, width) = damage_history_recipient(cursor, recipient_at)?;
    let mut scope = recipient_at + width;
    if word_is(cursor, scope, "so") && word_is(cursor, scope + 1, "far") {
        scope += 2;
    }
    (word_is(cursor, scope, "this") && word_is(cursor, scope + 1, "turn")).then_some((
        recipient_at,
        player,
        width,
    ))
}

/// The turn's total damage dealt to one recipient relation (CR 120.3),
/// read from the damage history the condition language compares.
fn damage_history_total(
    player: super::HistoryPlayer,
    combat_damage: Option<bool>,
) -> NumericExpression {
    NumericExpression::EventHistoryCount(Box::new(super::EventHistoryCountNode {
        pattern: super::EventHistoryPattern {
            event: super::HistoryEvent::DamageDealtToPlayer,
            player,
            object: None,
            measure: super::HistoryMeasure::Amount,
            qualifiers: super::HistoryQualifiers {
                combat_damage,
                ..super::HistoryQualifiers::default()
            },
        },
        scope: super::HistoryScope::ThisTurn,
        aggregate: super::HistoryAggregate::Total,
    }))
}

/// Lexical lookahead for a turn's damage history amount (`the damage dealt
/// to you this turn`, `the total amount of noncombat damage dealt to your
/// opponents this turn`).
pub(in crate::oracle::canonical) fn damage_history_amount_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    damage_history_offsets(cursor).is_some()
}

/// `the [total] [amount of] [combat|noncombat] damage [already] dealt to
/// you|your opponents [so far] this turn` (CR 120.3, 510.2): the damage the
/// turn's records total for that recipient relation, read from the same
/// damage history the condition language compares (`DamageDealtToPlayer`,
/// measured by amount). A recipient this reader does not name (`target
/// opponent`, a permanent) is left to its own producer and fails here.
pub(in crate::oracle::canonical) fn recognize_damage_history_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.damage-history.amount");
    let (damage, recipient_at, player, width) = cursor.require_value(
        damage_history_offsets(cursor),
        "`the damage dealt to you this turn`",
    )?;
    let start = cursor.position();
    let combat_damage = if damage > 0 && word_is(cursor, damage - 1, "combat") {
        Some(true)
    } else if damage > 0 && word_is(cursor, damage - 1, "noncombat") {
        Some(false)
    } else {
        None
    };
    cursor.advance_to(start + recipient_at + width)?;
    cursor.enter("numeric.damage-history.scope");
    if word_is(cursor, 0, "so") {
        cursor.consume_phrase(&["so", "far"])?;
    }
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(damage_history_total(player, combat_damage))
}

/// The offsets of `damage` and of the recipient in `the [total] [amount
/// of] [combat|noncombat] damage [already] dealt to RECIPIENT [so far] this
/// turn` for a recipient the relation reader above does not name (`target
/// opponent`, `that player`, `it`, `this creature`). Lexical lookahead only:
/// the recipient readers prove the reference.
fn damage_received_offsets(cursor: &OracleTokenCursor<'_>) -> Option<(usize, usize)> {
    if !word_is(cursor, 0, "the") || damage_history_offsets(cursor).is_some() {
        return None;
    }
    let mut offset = 1;
    if word_is(cursor, offset, "total") {
        offset += 1;
    }
    if word_is(cursor, offset, "amount") && word_is(cursor, offset + 1, "of") {
        offset += 2;
    }
    if word_is(cursor, offset, "combat") || word_is(cursor, offset, "noncombat") {
        offset += 1;
    }
    let damage = offset;
    if !word_is(cursor, damage, "damage") {
        return None;
    }
    offset += 1;
    if word_is(cursor, offset, "already") {
        offset += 1;
    }
    if !(word_is(cursor, offset, "dealt") && word_is(cursor, offset + 1, "to")) {
        return None;
    }
    let recipient_at = offset + 2;
    // The recipient is a short reference; the turn scope closes it.
    (recipient_at + 1..=recipient_at + 4)
        .find(|scope| word_is(cursor, *scope, "this") && word_is(cursor, scope + 1, "turn"))
        .map(|_| (damage, recipient_at))
}

/// Lexical lookahead for `recognize_damage_received_amount`.
pub(in crate::oracle::canonical) fn damage_received_amount_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    damage_received_offsets(cursor).is_some()
}

/// `the [total] [amount of] [combat|noncombat] damage [already] dealt to
/// RECIPIENT [so far] this turn` (CR 120.3, 510.2) for one recipient named
/// by its identity: a player target the reading action declares (`target
/// opponent`), a player or a permanent the binding environment names (`that
/// player`, `it`, `that creature`) or the ability's source (`this
/// creature`). The turn's damage records of that recipient are totalled by
/// amount; a recipient without a producer fails here.
pub(in crate::oracle::canonical) fn recognize_damage_received_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.damage-received.amount");
    let (damage, recipient_at) = cursor.require_value(
        damage_received_offsets(cursor),
        "`the damage dealt to RECIPIENT this turn`",
    )?;
    let combat = if word_is(cursor, damage - 1, "combat") {
        Some(true)
    } else if word_is(cursor, damage - 1, "noncombat") {
        Some(false)
    } else {
        None
    };
    let start = cursor.position();
    cursor.advance_to(start + recipient_at)?;
    let recipient = recognize_damage_history_recipient(cursor)?;
    cursor.enter("numeric.damage-received.scope");
    if word_is(cursor, 0, "so") {
        cursor.consume_phrase(&["so", "far"])?;
    }
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::DamageReceivedThisTurn(DamageReceivedNode { recipient, combat }),
    )))
}

/// The recipient of a damage history read by its identity. A pronoun reads
/// the registry's possessive antecedent; it never names the subject of its
/// own clause nor the ability's source (`This creature deals damage to
/// target creature equal to the damage already dealt to it this turn`):
/// the object the action itself is dealing damage to is not an antecedent
/// the registry publishes, so the read fails instead of naming the dealer.
/// The source's own history is read through `this creature`.
fn recognize_damage_history_recipient(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageHistoryRecipient> {
    let environment = super::installed_binding_environment(cursor);
    if word_is(cursor, 0, "target")
        && (word_is(cursor, 1, "player") || word_is(cursor, 1, "opponent"))
    {
        cursor.enter("numeric.damage-received.declared-player");
        let binding = cursor.require_value(
            environment.effect_index,
            "an action of an effect program that declares the damaged player target",
        )?;
        let site = cursor.position();
        let opponent = word_is(cursor, 1, "opponent");
        cursor.consume("target")?;
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(DamageHistoryRecipient::Player(
            super::RelatedPlayer::DeclaredTarget {
                binding: super::PlayerBinding(binding),
                opponent,
                site,
            },
        ));
    }
    if ["it", "him", "her"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun))
    {
        cursor.enter("numeric.damage-received.pronoun");
        let antecedent = super::resolve_possessive_antecedent(&environment).ok();
        cursor.require(
            antecedent.is_some_and(|antecedent| {
                Some(antecedent) != environment.subject
                    && antecedent
                        != super::PermanentEffectReference::Source(
                            super::LocalObjectReference::SourceSelf,
                        )
            }),
            "an antecedent of the damaged `it` other than its own clause's subject or the ability's source",
        )?;
        let reference = recognize_counter_holder_pronoun(cursor)?;
        return Ok(DamageHistoryRecipient::Object(reference));
    }
    let names = cursor.source_names().to_vec();
    if word_is(cursor, 0, "this")
        || (!names.is_empty()
            && super::source_reference_starts_at(cursor.position(), None, &names, None))
    {
        cursor.enter("numeric.damage-received.source");
        let reference = super::recognize_source_reference(cursor, &names, None)?;
        cursor.require(
            reference == super::LocalObjectReference::SourceSelf,
            "the ability's own source",
        )?;
        return Ok(DamageHistoryRecipient::Object(
            super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf),
        ));
    }
    if numeric_bound_player_starts(cursor) {
        cursor.enter("numeric.damage-received.bound-player");
        let player = recognize_numeric_bound_player(cursor)?;
        return Ok(DamageHistoryRecipient::Player(super::RelatedPlayer::Bound(
            player,
        )));
    }
    if nominal_counter_holder_starts(cursor) {
        cursor.enter("numeric.damage-received.nominal");
        let reference = super::recognize_nominal_object_read(cursor, &environment)?;
        return Ok(DamageHistoryRecipient::Object(reference));
    }
    cursor.enter("numeric.damage-received.recipient");
    Err(cursor.fail(
        "`target player`, `target opponent`, the source, or a player or permanent the binding environment names",
    ))
}

/// Lexical lookahead for an object target a numeric operand declares: `the
/// PROPERTY of target ...` or `target NOUN's PROPERTY`.
pub(in crate::oracle::canonical) fn declared_target_property_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if word_is(cursor, 0, "the") && super::numeric_property_starts_at(cursor, 1) {
        let width = if word_is(cursor, 1, "mana") { 2 } else { 1 };
        return word_is(cursor, 1 + width, "of") && word_is(cursor, 2 + width, "target");
    }
    word_is(cursor, 0, "target")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| super::possessive_nominal(raw).is_some())
        && super::numeric_property_starts_at(cursor, 2)
}

/// `the PROPERTY of target SLOT` / `target NOUN's PROPERTY` (CR 115.1,
/// 601.2c): an object target the numeric operand itself declares, read for
/// one characteristic. The declaration belongs to the action whose operand
/// is read; outside an effect program action no parent can own the slot and
/// the read fails. The slot is one object: a player, a spell, `any target`
/// or a counted slot is refused.
pub(in crate::oracle::canonical) fn recognize_declared_target_property(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.declared-target.property");
    let environment = super::installed_binding_environment(cursor);
    let binding = cursor.require_value(
        environment.effect_index,
        "an action of an effect program that declares the operand's target; outside one, `target` names no slot",
    )?;
    let (property, site, slot) = if word_is(cursor, 0, "target") {
        cursor.enter("numeric.declared-target.possessive");
        let site = cursor.position();
        cursor.consume("target")?;
        let raw = cursor.peek().unwrap_or_default().to_owned();
        let nominal = cursor.require_value(
            super::possessive_nominal(&raw),
            "a possessive object nominal after `target`",
        )?;
        cursor.require(
            matches!(
                nominal,
                super::TargetNominal::CardType(_)
                    | super::TargetNominal::Domain(super::ObjectKind::Permanent)
            ),
            "a permanent nominal whose characteristic the operand reads",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
        let property = super::recognize_selector_numeric_property(cursor)?;
        let slot = super::TargetSlot {
            selector: super::TargetSelector::Object(nominal.as_predicate()),
            cardinality: super::TargetCardinality::EXACTLY_ONE,
            exclude_source: false,
            count: None,
            chooser: super::TargetChooser::default(),
            player_restriction: None,
        };
        (property, site, slot)
    } else {
        cursor.enter("numeric.declared-target.of-genitive");
        cursor.consume("the")?;
        let property = super::recognize_selector_numeric_property(cursor)?;
        cursor.consume("of")?;
        let site = cursor.position();
        let list = super::recognize_target_list(cursor)?;
        cursor.enter("numeric.declared-target.slot");
        let mut slots = list.slots.into_iter();
        let (Some(slot), None) = (slots.next(), slots.next()) else {
            return Err(cursor.fail("exactly one object target slot"));
        };
        cursor.require(
            slot.cardinality == super::TargetCardinality::EXACTLY_ONE
                && slot.count.is_none()
                && slot.chooser == super::TargetChooser::default()
                && slot.player_restriction.is_none(),
            "one target the controller chooses",
        )?;
        cursor.require(
            object_only_selector(&slot.selector),
            "an object target, not a player, a spell or `any target`",
        )?;
        (property, site, slot)
    };
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::DeclaredTargetProperty(DeclaredTargetPropertyNode {
            slot,
            property,
            binding,
            site,
        }),
    )))
}

/// Whether every branch of a declared selector is an object query.
fn object_only_selector(selector: &super::TargetSelector) -> bool {
    match selector {
        super::TargetSelector::Object(_) | super::TargetSelector::ControlledObject { .. } => true,
        super::TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(object_only_selector)
        }
        super::TargetSelector::Any
        | super::TargetSelector::Player(_)
        | super::TargetSelector::StackItem(_) => false,
    }
}

/// Lexical lookahead for `the amount of damage SUBJECT dealt to RECIPIENT`.
pub(in crate::oracle::canonical) fn event_damage_amount_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "the")
        && word_is(cursor, 1, "amount")
        && word_is(cursor, 2, "of")
        && word_is(cursor, 3, "damage")
        // A subject precedes the verb (`the amount of damage it dealt`).
        && (5..9).any(|offset| word_is(cursor, offset, "dealt"))
}

/// `the amount of damage SUBJECT dealt to RECIPIENT` inside a trigger whose
/// event records one damage amount (CR 120.1, 603.2): that event's amount.
/// The subject is singular (the source by `this NOUN`, its name or a
/// pronoun) and the recipient the event's (`that player`, `it`); a trigger
/// without a recorded damage amount fails.
pub(in crate::oracle::canonical) fn recognize_event_damage_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.event-damage.amount");
    cursor.consume_phrase(&["the", "amount", "of", "damage"])?;
    cursor.enter("numeric.event-damage.subject");
    if ["it", "he", "she"]
        .iter()
        .any(|pronoun| word_is(cursor, 0, pronoun))
    {
        let pronoun = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&pronoun)?;
    } else {
        let names = cursor.source_names().to_vec();
        let reference = super::recognize_source_reference(cursor, &names, None)?;
        cursor.require(
            reference == super::LocalObjectReference::SourceSelf,
            "the ability's own source as the damage source",
        )?;
    }
    cursor.enter("numeric.event-damage.verb");
    cursor.consume("dealt")?;
    cursor.enter("numeric.event-damage.recipient");
    cursor.consume("to")?;
    if word_is(cursor, 0, "that") {
        cursor.consume("that")?;
        let noun = cursor.peek().unwrap_or_default().to_owned();
        cursor.require(
            ["player", "creature", "permanent", "planeswalker"]
                .iter()
                .any(|expected| noun.eq_ignore_ascii_case(expected)),
            "the recipient the damage event records",
        )?;
        cursor.consume(&noun)?;
    } else {
        let pronoun = cursor.peek().unwrap_or_default().to_owned();
        cursor.require(
            ["it", "them", "him", "her"]
                .iter()
                .any(|expected| pronoun.eq_ignore_ascii_case(expected)),
            "the recipient the damage event records",
        )?;
        cursor.consume(&pronoun)?;
    }
    cursor.enter("numeric.event-damage.binding");
    cursor.require(
        cursor.event_numeric_binding() == Some(EventNumericBinding::DamageAmount),
        "a damage event that records the amount dealt",
    )?;
    Ok(NumericExpression::EventValue(
        EventNumericBinding::DamageAmount,
    ))
}

/// Offset of `excess` in `the [amount of] excess damage dealt`.
fn excess_damage_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let offset = if word_is(cursor, 1, "amount") && word_is(cursor, 2, "of") {
        3
    } else {
        1
    };
    (word_is(cursor, 0, "the")
        && word_is(cursor, offset, "excess")
        && word_is(cursor, offset + 1, "damage")
        && word_is(cursor, offset + 2, "dealt"))
    .then_some(offset)
}

/// Lexical lookahead for `the [amount of] excess damage dealt`.
pub(in crate::oracle::canonical) fn excess_damage_result_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    excess_damage_offset(cursor).is_some()
}

/// `the [amount of] excess damage dealt [to that creature|to it] this way`
/// (CR 120.4a, 608.2c): the damage beyond lethal the nearest earlier damage
/// action of the program dealt to a permanent. The program lowering binds
/// that action or fails; the first action of a program has none.
pub(in crate::oracle::canonical) fn recognize_excess_damage_result(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.excess-damage.quantity");
    let offset = cursor.require_value(
        excess_damage_offset(cursor),
        "`the excess damage dealt this way`",
    )?;
    let at = cursor.position() + offset;
    cursor.advance_to(at)?;
    cursor.consume_phrase(&["excess", "damage", "dealt"])?;
    if word_is(cursor, 0, "to") {
        cursor.enter("numeric.excess-damage.recipient");
        cursor.consume("to")?;
        if word_is(cursor, 0, "that") {
            cursor.consume("that")?;
            let noun = cursor.peek().unwrap_or_default().to_owned();
            cursor.require(
                ["creature", "permanent", "planeswalker"]
                    .iter()
                    .any(|expected| noun.eq_ignore_ascii_case(expected)),
                "the permanent the damage action dealt damage to",
            )?;
            cursor.consume(&noun)?;
        } else {
            cursor.consume("it")?;
        }
    }
    cursor.enter("numeric.excess-damage.scope");
    cursor.consume_phrase(&["this", "way"])?;
    excess_damage_reader(cursor)
}

/// Lexical lookahead for `the [amount of] damage dealt|prevented this way`.
pub(in crate::oracle::canonical) fn damage_dealt_result_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let offset = if word_is(cursor, 1, "amount") && word_is(cursor, 2, "of") {
        3
    } else {
        1
    };
    word_is(cursor, 0, "the")
        && word_is(cursor, offset, "damage")
        && (word_is(cursor, offset + 1, "dealt") || word_is(cursor, offset + 1, "prevented"))
        && word_is(cursor, offset + 2, "this")
        && word_is(cursor, offset + 3, "way")
}

/// `the [amount of] damage dealt this way` (CR 120.3, 608.2c): the total
/// damage the nearest earlier damage action of the program actually dealt,
/// after prevention, to all its recipients. The program lowering binds that
/// action or fails; the first action of a program has none.
pub(in crate::oracle::canonical) fn recognize_damage_dealt_result(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.damage-dealt.quantity");
    cursor.require(
        damage_dealt_result_starts(cursor),
        "`the damage dealt this way`",
    )?;
    cursor.consume("the")?;
    if word_is(cursor, 0, "amount") {
        cursor.consume_phrase(&["amount", "of"])?;
    }
    if word_is(cursor, 1, "prevented") {
        cursor.consume_phrase(&["damage", "prevented", "this", "way"])?;
        return recognize_prevented_amount(cursor);
    }
    cursor.consume_phrase(&["damage", "dealt", "this", "way"])?;
    cursor.enter("numeric.damage-dealt.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier damage action of this program whose dealt damage the phrase restates",
    )?;
    Ok(NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity: super::ActionResultQuantity::DamageDealt,
    })
}

/// The damage `prevented this way` (CR 615.5): the amount the enclosing
/// prevention prevented. No other program produces that amount, so the
/// phrase fails outside a prevention's additional effect.
fn recognize_prevented_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.damage-prevented.producer");
    cursor.require(
        super::prevented_damage_is_bound(cursor),
        "a damage prevention whose prevented amount the phrase restates",
    )?;
    Ok(NumericExpression::EventValue(
        EventNumericBinding::PreventedDamage,
    ))
}

/// Lexical lookahead for a per-point measure unit after `for each`: `1 life
/// lost this way`, `1 damage dealt this way`, `1 damage dealt to you this
/// turn`, `1 damage prevented this way`. `1 life PLAYER lost` (an actor
/// before the verb) belongs to the life readers above.
pub(in crate::oracle::canonical) fn measure_unit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "1")
        && ((word_is(cursor, 1, "life") && word_is(cursor, 2, "lost"))
            || (word_is(cursor, 1, "damage")
                && (word_is(cursor, 2, "dealt") || word_is(cursor, 2, "prevented"))))
}

/// `1 MEASURE PARTICIPLE SCOPE` after `for each` (CR 119.3, 120.3): one per
/// point of a measured quantity, the same amount the definite reading
/// names (`the life lost this way`, `the damage dealt to you this turn`).
/// The unit owns no measure of its own:
///
/// ```text
/// MeasureUnit := "1" "life" "lost" "this" "way"      (actionResult lifeLost)
///              | "1" "damage" "dealt" "this" "way"   (actionResult damageDealt)
///              | "1" "damage" DamageRelation         (damage history, this turn)
///              | "1" "damage" "prevented" "this" "way" (the prevention, CR 615.5)
/// ```
///
/// A `this way` unit needs an earlier action of the program; the first
/// action has none and fails. Damage `prevented this way` is the amount of
/// the enclosing prevention, and fails in any other program.
pub(in crate::oracle::canonical) fn recognize_measure_unit(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.measure-unit.unit");
    cursor.require(measure_unit_starts(cursor), "`1 life` or `1 damage`")?;
    cursor.consume("1")?;
    let quantity = if word_is(cursor, 0, "life") {
        cursor.consume_phrase(&["life", "lost"])?;
        super::ActionResultQuantity::LifeLost
    } else {
        if let Some((recipient_at, player, width)) = damage_history_relation(cursor, 0) {
            let start = cursor.position();
            cursor.advance_to(start + recipient_at + width)?;
            cursor.enter("numeric.measure-unit.history-scope");
            if word_is(cursor, 0, "so") {
                cursor.consume_phrase(&["so", "far"])?;
            }
            cursor.consume_phrase(&["this", "turn"])?;
            return Ok(damage_history_total(player, None));
        }
        cursor.consume("damage")?;
        cursor.enter("numeric.measure-unit.participle");
        if word_is(cursor, 0, "prevented") {
            cursor.consume_phrase(&["prevented", "this", "way"])?;
            return recognize_prevented_amount(cursor);
        }
        cursor.consume("dealt")?;
        super::ActionResultQuantity::DamageDealt
    };
    cursor.enter("numeric.measure-unit.scope");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.enter("numeric.measure-unit.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier action of this program whose measured amount the unit restates",
    )?;
    Ok(NumericExpression::ActionResultQuantity {
        reader_effect: reader,
        quantity,
    })
}

/// The width of the partitive `the cards in` before `their ZONE`.
fn acting_player_zone_offset(cursor: &OracleTokenCursor<'_>) -> usize {
    if word_is(cursor, 0, "the") && word_is(cursor, 1, "cards") && word_is(cursor, 2, "in") {
        3
    } else {
        0
    }
}

/// Lexical lookahead for `their library`, `the cards in their hand|library`:
/// the acting player's cards in one zone.
pub(in crate::oracle::canonical) fn acting_player_zone_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let offset = acting_player_zone_offset(cursor);
    word_is(cursor, offset, "their")
        && (word_is(cursor, offset + 1, "library")
            || (offset > 0 && word_is(cursor, offset + 1, "hand")))
}

/// `their library` / `the cards in their hand|library` as a number of cards
/// (`mills half their library`, `discards half the cards in their hand`):
/// the cards in that zone of the player who performs the action (CR 401.1,
/// 402.1). The action's lowering names that player; nothing else binds
/// `their`.
pub(in crate::oracle::canonical) fn recognize_acting_player_zone(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.acting-player-zone");
    if acting_player_zone_offset(cursor) > 0 {
        cursor.consume_phrase(&["the", "cards", "in"])?;
    }
    cursor.consume("their")?;
    let zone = if word_is(cursor, 0, "hand") {
        cursor.consume("hand")?;
        super::LocalZone::Hand
    } else {
        cursor.consume("library")?;
        super::LocalZone::Library
    };
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::ActingPlayerCards { zone },
    )))
}

/// Whether a count already names the cards it counts (`half their library`),
/// so the action reads no `cards` noun after it.
pub(in crate::oracle::canonical) fn count_names_its_cards(count: &NumericExpression) -> bool {
    match count {
        NumericExpression::Quantity(quantity) => {
            matches!(quantity.as_ref(), NumericQuantity::ActingPlayerCards { .. })
        }
        NumericExpression::Add { left, right }
        | NumericExpression::Subtract { left, right }
        | NumericExpression::Multiply { left, right }
        | NumericExpression::Divide { left, right, .. } => {
            count_names_its_cards(left) || count_names_its_cards(right)
        }
        _ => false,
    }
}

/// The mana a cast record distinguishes, named by its braced symbol
/// (`{U}`, `{C}`, CR 107.4): the five colors and colorless. A snow or a
/// generic symbol names no recorded mana type.
fn spent_braced_symbol(raw: &str) -> Option<&'static str> {
    match raw.to_ascii_uppercase().as_str() {
        "{W}" => Some("W"),
        "{U}" => Some("U"),
        "{B}" => Some("B"),
        "{R}" => Some("R"),
        "{G}" => Some("G"),
        "{C}" => Some("C"),
        _ => None,
    }
}

fn braced(raw: &str) -> bool {
    raw.starts_with('{') && raw.ends_with('}')
}

/// The counted unit of mana a `for each` names before `spent to cast`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpentManaUnit {
    /// `mana`: one per mana spent.
    Any,
    /// `COLOR mana`, `colorless mana`: one per mana of that type.
    Typed(&'static str),
    /// `{U}{U}`: one per group of that many mana of that type.
    Symbols { symbol: &'static str, width: i64 },
    /// `{S}`, `{W}{U}`: a group the cast record does not count.
    UnrecordedSymbols,
    /// `mana from a Treasure|Cave`: one per mana such a permanent produced.
    ProducedBy(&'static str),
    /// `mana from an artifact source`: a source the cast record omits.
    Provenance,
}

/// The permanent subtypes whose mana the cast record counts apart, as the
/// engine records them for each unit of mana it adds.
const RECORDED_MANA_SOURCES: [&str; 2] = ["Treasure", "Cave"];

/// `mana from a Treasure|Cave` at the cursor, with its width.
pub(in crate::oracle::canonical) fn produced_by_unit(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(&'static str, usize)> {
    if !(word_is(cursor, 0, "mana") && word_is(cursor, 1, "from") && word_is(cursor, 2, "a")) {
        return None;
    }
    RECORDED_MANA_SOURCES
        .into_iter()
        .find(|subtype| word_is(cursor, 3, subtype))
        .map(|subtype| (subtype, 4))
}

/// The unit of a `for each UNIT spent to cast` countable at the cursor and
/// the offset of `spent` (the provenance form may put `that was` before it).
fn spent_mana_unit(cursor: &OracleTokenCursor<'_>) -> Option<(SpentManaUnit, usize)> {
    let spent = |offset: usize| {
        word_is(cursor, offset, "spent")
            && word_is(cursor, offset + 1, "to")
            && word_is(cursor, offset + 2, "cast")
    };
    if word_is(cursor, 0, "mana") {
        if spent(1) {
            return Some((SpentManaUnit::Any, 1));
        }
        // `mana from a Treasure [that was] spent to cast`: the provenance
        // the clause names lies within a few words of `spent`.
        if let Some((subtype, width)) = produced_by_unit(cursor) {
            let spent_at = if word_is(cursor, width, "that") && word_is(cursor, width + 1, "was") {
                width + 2
            } else {
                width
            };
            if spent(spent_at) {
                return Some((SpentManaUnit::ProducedBy(subtype), spent_at));
            }
        }
        if word_is(cursor, 1, "from") {
            return (3..9)
                .find(|offset| spent(*offset))
                .map(|offset| (SpentManaUnit::Provenance, offset));
        }
        return None;
    }
    if let Some(symbol) = cursor.peek().and_then(spent_mana_symbol)
        && word_is(cursor, 1, "mana")
        && spent(2)
    {
        return Some((SpentManaUnit::Typed(symbol), 2));
    }
    let width = (0..8)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some_and(braced))
        .count();
    if width == 0 || !spent(width) {
        return None;
    }
    let first = cursor.peek().and_then(spent_braced_symbol);
    let uniform =
        (0..width).all(|offset| cursor.peek_ahead(offset).and_then(spent_braced_symbol) == first);
    Some(match first {
        Some(symbol) if uniform => (
            SpentManaUnit::Symbols {
                symbol,
                width: i64::try_from(width).unwrap_or(i64::MAX),
            },
            width,
        ),
        _ => (SpentManaUnit::UnrecordedSymbols, width),
    })
}

/// Lexical lookahead for a `for each` unit of spent mana: `mana spent to
/// cast`, `{G}{G} spent to cast`, `black mana spent to cast`, `mana from a
/// Treasure spent to cast`.
pub(in crate::oracle::canonical) fn spent_mana_unit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    spent_mana_unit(cursor).is_some()
}

/// `for each UNIT spent to cast SPELL` (CR 601.2h, 107.4): the cast record
/// of the spell, counted per mana (`mana`), per mana of one type (`black
/// mana`), or per group of identical symbols (`{U}{U}`: the mana of that
/// type spent, halved and rounded down). The spell is the shared cast
/// record reference (`this spell`, its name, `it` naming the source,
/// `that spell` of a cast event). The record keeps the mana of the sources
/// in `RECORDED_MANA_SOURCES`; another source and `{S}` fail explicitly.
pub(in crate::oracle::canonical) fn recognize_spent_mana_unit_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.mana-spent.unit");
    let (unit, spent) =
        cursor.require_value(spent_mana_unit(cursor), "a unit of mana spent to cast")?;
    match unit {
        SpentManaUnit::Provenance => {
            cursor.enter("numeric.mana-spent.provenance");
            return Err(
                cursor.fail("mana the cast record counts; it records no source of each mana spent")
            );
        }
        SpentManaUnit::UnrecordedSymbols => {
            cursor.enter("numeric.mana-spent.symbols");
            return Err(
                cursor.fail("a group of one colored or colorless symbol the cast record counts")
            );
        }
        SpentManaUnit::Any
        | SpentManaUnit::Typed(_)
        | SpentManaUnit::ProducedBy(_)
        | SpentManaUnit::Symbols { .. } => {}
    }
    let at = cursor.position() + spent;
    cursor.advance_to(at)?;
    cursor.consume_phrase(&["spent", "to", "cast"])?;
    let spell = recognize_cast_record_spell(cursor)?;
    let counted = |symbol, produced_by| {
        NumericExpression::Quantity(Box::new(NumericQuantity::ManaSpentToCast {
            spell,
            symbol,
            produced_by,
        }))
    };
    let amount = |symbol| counted(symbol, None);
    Ok(match unit {
        SpentManaUnit::Typed(symbol) => amount(Some(symbol)),
        SpentManaUnit::ProducedBy(subtype) => counted(None, Some(subtype)),
        SpentManaUnit::Symbols { symbol, width } if width > 1 => {
            cursor.enter("numeric.mana-spent.group");
            NumericExpression::divide_rounded_down(amount(Some(symbol)), width)
                .ok_or_else(|| cursor.fail("a positive group of spent symbols"))?
        }
        SpentManaUnit::Symbols { symbol, .. } => amount(Some(symbol)),
        _ => amount(None),
    })
}

/// The outcome a `for each` names among the latest random action's
/// outcomes: a die's parity, a flip the flipping player won or lost, a coin
/// that came up heads or tails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RandomOutcomeUnit {
    DieParity { even: bool },
    Random(super::RandomResultQuantity),
}

/// The outcome unit at the cursor and its width.
fn random_outcome_unit(cursor: &OracleTokenCursor<'_>) -> Option<(RandomOutcomeUnit, usize)> {
    let result =
        |offset: usize| word_is(cursor, offset, "result") || word_is(cursor, offset, "results");
    if (word_is(cursor, 0, "odd") || word_is(cursor, 0, "even")) && result(1) {
        return Some((
            RandomOutcomeUnit::DieParity {
                even: word_is(cursor, 0, "even"),
            },
            2,
        ));
    }
    // `flip you win|lose`, `flips you won|lost`.
    if (word_is(cursor, 0, "flip") || word_is(cursor, 0, "flips")) && word_is(cursor, 1, "you") {
        let quantity = if word_is(cursor, 2, "win") || word_is(cursor, 2, "won") {
            super::RandomResultQuantity::CoinFlipsWon
        } else if word_is(cursor, 2, "lose") || word_is(cursor, 2, "lost") {
            super::RandomResultQuantity::CoinFlipsLost
        } else {
            return None;
        };
        return Some((RandomOutcomeUnit::Random(quantity), 3));
    }
    // `coin that comes up heads`, `coins that came up tails`.
    if (word_is(cursor, 0, "coin") || word_is(cursor, 0, "coins"))
        && word_is(cursor, 1, "that")
        && (word_is(cursor, 2, "comes") || word_is(cursor, 2, "came") || word_is(cursor, 2, "come"))
        && word_is(cursor, 3, "up")
    {
        let quantity = if word_is(cursor, 4, "heads") {
            super::RandomResultQuantity::CoinsHeads
        } else if word_is(cursor, 4, "tails") {
            super::RandomResultQuantity::CoinsTails
        } else {
            return None;
        };
        return Some((RandomOutcomeUnit::Random(quantity), 5));
    }
    None
}

/// Lexical lookahead for a `for each` outcome of a random action.
pub(in crate::oracle::canonical) fn random_outcome_unit_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    random_outcome_unit(cursor).is_some()
}

/// `for each odd|even result`, `for each flip you win`, `for each coin that
/// comes up heads` (CR 705.2-705.3, 706.2): the outcomes of the latest
/// random action of the program that have that property. The reader is an
/// action after that random action; the first action of a program has no
/// outcome to count and fails.
pub(in crate::oracle::canonical) fn recognize_random_outcome_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.random-outcome.unit");
    let (unit, width) =
        cursor.require_value(random_outcome_unit(cursor), "an outcome of a random action")?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("numeric.random-outcome.reader");
    let reader = cursor
        .binding_environment()
        .and_then(|environment| environment.effect_index)
        .filter(|index| *index > 0);
    let reader = cursor.require_value(
        reader,
        "an earlier random action of this program whose outcomes the phrase counts",
    )?;
    Ok(match unit {
        RandomOutcomeUnit::DieParity { even } => {
            NumericExpression::Quantity(Box::new(NumericQuantity::DieResultsOfParity { even }))
        }
        RandomOutcomeUnit::Random(quantity) => NumericExpression::ActionResultQuantity {
            reader_effect: reader,
            quantity: super::ActionResultQuantity::RandomResult(quantity),
        },
    })
}

/// The width of a subject naming the ability's source at `offset`: `this
/// NOUN`, `it`, or the source's own name (a name link to the current card
/// or face).
fn source_subject_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word_is(cursor, offset, "it") {
        return Some(1);
    }
    if word_is(cursor, offset, "this") && cursor.peek_ahead(offset + 1).is_some() {
        return Some(2);
    }
    let position = cursor.position() + offset;
    cursor
        .source_names()
        .iter()
        .find(|link| {
            link.token_start == position
                && matches!(
                    link.kind,
                    crate::oracle::syntax::NameLinkKind::CurrentCard
                        | crate::oracle::syntax::NameLinkKind::CurrentFace
                )
        })
        .map(|link| link.token_end - link.token_start)
}

/// The offset of `attacked` in `time(s) SUBJECT [has|have] attacked`.
fn attack_count_verb(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !(word_is(cursor, 0, "time") || word_is(cursor, 0, "times")) {
        return None;
    }
    let subject = source_subject_width(cursor, 1)?;
    let mut verb = 1 + subject;
    if word_is(cursor, verb, "has") || word_is(cursor, verb, "had") {
        verb += 1;
    }
    (word_is(cursor, verb, "attacked")
        && word_is(cursor, verb + 1, "this")
        && (word_is(cursor, verb + 2, "game") || word_is(cursor, verb + 2, "turn")))
    .then_some(verb)
}

/// Lexical lookahead for `time(s) SUBJECT [has] attacked this game|turn`.
pub(in crate::oracle::canonical) fn source_attack_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    attack_count_verb(cursor).is_some()
}

/// `time(s) SUBJECT [has] attacked this game|this turn` (CR 508.1a): the
/// attack declarations of the object the subject names. The subject is the
/// ability's own source (`this creature`, its name, or `it` whose one
/// antecedent the binding environment resolves to the source); another
/// object has no attack record here and fails.
pub(in crate::oracle::canonical) fn recognize_source_attack_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.attack-count.noun");
    cursor.require(
        attack_count_verb(cursor).is_some(),
        "`time(s) SUBJECT attacked this game|turn`",
    )?;
    let noun = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&noun)?;
    cursor.enter("numeric.attack-count.subject");
    if word_is(cursor, 0, "it") {
        let environment = super::installed_binding_environment(cursor);
        let antecedent = super::resolve_possessive_antecedent(&environment)
            .map_err(|expected| cursor.fail(expected))?;
        cursor.require(
            antecedent
                == super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf),
            "a pronoun whose antecedent is the ability's own source",
        )?;
        cursor.consume("it")?;
    } else {
        let names = cursor.source_names().to_vec();
        let reference = super::recognize_source_reference(cursor, &names, None)?;
        cursor.require(
            reference == super::LocalObjectReference::SourceSelf,
            "the ability's own source as the attacking object",
        )?;
    }
    cursor.enter("numeric.attack-count.verb");
    if word_is(cursor, 0, "has") || word_is(cursor, 0, "had") {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.consume_phrase(&["attacked", "this"])?;
    cursor.enter("numeric.attack-count.scope");
    let scope = if word_is(cursor, 0, "game") {
        cursor.consume("game")?;
        AttackCountScope::Game
    } else {
        cursor.consume("turn")?;
        AttackCountScope::Turn
    };
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::SourceAttackCount { scope },
    )))
}

/// Lexical lookahead for a postnominal offset after a counted noun (`draw
/// that many cards plus one`): `plus` or `minus` followed by a literal or X.
pub(in crate::oracle::canonical) fn postnominal_offset_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_is(cursor, 0, "plus") || word_is(cursor, 0, "minus"))
        && cursor
            .peek_token()
            .is_some_and(|token| token.token_type == "numericOperatorWord")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("x") || parse_number_word(raw).is_some())
}

/// `COUNT NOUNs plus|minus N` (CR 107.1): Oracle may write the additive
/// operand after the counted noun (`draw that many cards plus one`). The
/// count the parent read is the left operand and the trailing literal or X
/// the right one, through the same checked arithmetic every amount uses;
/// the parent keeps its noun.
pub(in crate::oracle::canonical) fn recognize_postnominal_offset(
    cursor: &mut OracleTokenCursor<'_>,
    count: NumericExpression,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.postnominal-offset.operator");
    let operator = cursor.consume_type("numericOperatorWord")?;
    let add = operator.raw.eq_ignore_ascii_case("plus");
    cursor.require(
        add || operator.raw.eq_ignore_ascii_case("minus"),
        "`plus` or `minus` after the counted noun",
    )?;
    cursor.enter("numeric.postnominal-offset.operand");
    let operand = NumericExpression::Atom(recognize_numeric_atom(cursor)?);
    Ok(if add {
        NumericExpression::add(count, operand)
    } else {
        NumericExpression::subtract(count, operand)
    })
}

/// The largest bound of a random integer range the engine draws from.
pub(in crate::oracle::canonical) const RANDOM_INTEGER_MAXIMUM: i64 = 1000;

/// Lexical lookahead for `a number from A to B chosen at random`.
pub(in crate::oracle::canonical) fn random_integer_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "a") && word_is(cursor, 1, "number") && word_is(cursor, 2, "from")
}

/// One integer bound of a random range: a literal quantity token.
fn random_integer_bound(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) => Ok(value),
        NumericAtom::VariableX => Err(cursor.fail("an integer literal bound of the random range")),
    }
}

/// `a number from A to B chosen at random`: one integer drawn uniformly
/// from the inclusive range `A..=B` when the enclosing program binds it.
/// It is the shared numeric primary every definition slot reads (`where X
/// is a number from 0 to 6 chosen at random`). Both bounds are literals,
/// `0 <= A <= B`; an inverted or unbounded range is a committed failure,
/// never an empty draw.
pub(in crate::oracle::canonical) fn recognize_random_integer(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.random-integer.head");
    cursor.consume_phrase(&["a", "number", "from"])?;
    cursor.enter("numeric.random-integer.minimum");
    let minimum = random_integer_bound(cursor)?;
    cursor.enter("numeric.random-integer.to");
    cursor.consume("to")?;
    cursor.enter("numeric.random-integer.maximum");
    let maximum = random_integer_bound(cursor)?;
    cursor.enter("numeric.random-integer.range");
    cursor.require(
        0 <= minimum && minimum <= maximum && maximum <= RANDOM_INTEGER_MAXIMUM,
        "a random range from a non-negative lower bound up to a greater or equal upper bound",
    )?;
    cursor.enter("numeric.random-integer.chosen-at-random");
    cursor.consume_phrase(&["chosen", "at", "random"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::RandomInteger { minimum, maximum },
    )))
}

/// The singular object a possessive `its` names by the nearest lexical
/// antecedent of its own sentence when the binding environment resolves
/// none: the object a cost of this spell or ability paid with, which an
/// earlier `the sacrificed NOUN's PROPERTY` of the same sentence named
/// (`You draw cards equal to the sacrificed creature's power, then you gain
/// life equal to its toughness`, CR 608.2h). Exactly one such phrase must
/// precede the possessive in the sentence; the read is the same cost-paid
/// object with the possessive's property, resolved after card composition
/// against the same-face cost. Without one the possessive keeps its
/// diagnostic.
pub(in crate::oracle::canonical) fn sentence_cost_paid_possessive(
    cursor: &OracleTokenCursor<'_>,
    property: super::SelectorNumericProperty,
) -> Option<NumericExpression> {
    // The possessive and its property were read: the sentence precedes them.
    let earlier = cursor.token_slice(0, cursor.position());
    let start = earlier
        .iter()
        .rposition(|token| matches!(token.raw.as_str(), "." | ";" | ":"))
        .map_or(0, |index| index + 1);
    let mut found = Vec::new();
    for index in start..earlier.len() {
        let mut reader = OracleTokenCursor::new("sentence-cost-antecedent", earlier);
        if reader.advance_to(index).is_err() || !super::cost_paid_object_property_starts(&reader) {
            continue;
        }
        if let Ok(NumericExpression::SacrificedCostObjectProperty(read)) =
            super::recognize_cost_paid_object_property(&mut reader)
        {
            found.push(read.action);
        }
    }
    let [action] = found.as_slice() else {
        return None;
    };
    let property = super::CostPaidObjectProperty {
        action: *action,
        property: match property {
            super::SelectorNumericProperty::Power => super::NumericObjectProperty::Power,
            super::SelectorNumericProperty::Toughness => super::NumericObjectProperty::Toughness,
            super::SelectorNumericProperty::ManaValue => super::NumericObjectProperty::ManaValue,
        },
    };
    Some(NumericExpression::SacrificedCostObjectProperty(property))
}

#[cfg(test)]
#[path = "numeric_expression_tests.rs"]
mod expression_tests;

#[cfg(test)]
#[path = "numeric_qualified_target_tests.rs"]
mod qualified_target_tests;
