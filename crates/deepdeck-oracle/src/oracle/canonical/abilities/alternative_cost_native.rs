use super::super::*;
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};
use crate::oracle::syntax::AbilityInput;

/// Claims the structural conditional free-cast envelope without constraining
/// the child controlled-permanent predicate. This lets commander, legendary
/// creature, and future typed predicates reuse the same machine.
pub(in crate::oracle::canonical) fn claims_promoted_conditional_free_cast_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("if"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("you"))
        && tokens
            .get(2)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("control"))
        && tokens.windows(6).any(|window| {
            ["you", "may", "cast", "this", "spell", "without"]
                .iter()
                .zip(window)
                .all(|(expected, token)| token.raw.eq_ignore_ascii_case(expected))
        })
}

pub(in crate::oracle::canonical) fn parse_promoted_conditional_free_cast(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("conditional-free-cast", input.tokens);
    let envelope = recognize_conditional_free_cast_envelope(&mut cursor)?;
    let CurrentSpellManaCostReferenceNode = envelope.replaces;
    cursor.require(
        envelope.costs.costs.is_empty() && envelope.costs.connectors.is_empty(),
        "the zero-cost alternative represented by an empty cost sequence",
    )?;
    let condition = cursor.require_value(envelope.condition, "a free-cast condition")?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": lower_alternative_cast_permission(None, Vec::new(), Some(lower_condition(&condition))),
        }),
        &[
            "Recognize a conditional permission to cast the current spell",
            "Resolve the controlled-permanent predicate through the shared selector",
            "Represent the omitted mana payment as a zero-cost alternative",
            "Keep additional spell costs outside the alternative mana-cost primitive",
            &trace,
        ],
    ))
}

/// Claims hand-exile alternative costs, optionally preceded by a turn
/// condition and optionally composed with a fixed life payment.
/// The narrow envelope keeps unrelated alternative-cost grammars at their
/// explicit migration boundaries while committed child failures remain
/// visible for malformed members of this family.
pub(in crate::oracle::canonical) fn claims_promoted_compound_alternative_cost_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    let Some(subject) = tokens
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case("you"))
    else {
        return false;
    };
    let conditioned = tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("if"));
    let supported_condition = !conditioned
        || ["if", "it's", "not", "your", "turn"]
            .iter()
            .enumerate()
            .all(|(index, expected)| {
                tokens
                    .get(index)
                    .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
            });
    supported_condition
        && (conditioned || subject == 0)
        && tokens
            .get(subject + 1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("may"))
        && (tokens
            .get(subject + 2)
            .is_some_and(|token| is_verb_form(&token.raw, VerbLemma::Exile, VerbForm::Base))
            || (tokens
                .get(subject + 2)
                .is_some_and(|token| is_verb_form(&token.raw, VerbLemma::Pay, VerbForm::Base))
                && tokens
                    .get(subject + 3)
                    .is_some_and(|token| token.token_type == "quantity")
                && tokens
                    .get(subject + 4)
                    .is_some_and(|token| token.raw.eq_ignore_ascii_case("life"))))
        && tokens.windows(2).any(|window| {
            window[0].raw.eq_ignore_ascii_case("rather")
                && window[1].raw.eq_ignore_ascii_case("than")
        })
}

pub(in crate::oracle::canonical) fn parse_promoted_compound_alternative_cost(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("alternative-mana-cost", input.tokens);
    let envelope = recognize_alternative_mana_cost_envelope(&mut cursor)?;
    let AlternativeManaCostEnvelopeNode {
        condition,
        costs,
        replaces,
    } = envelope;
    let CurrentSpellManaCostReferenceNode = replaces;
    cursor.require(
        costs.connectors.len() + 1 == costs.costs.len(),
        "one connector between each alternative cost",
    )?;
    cursor.require(
        costs
            .connectors
            .iter()
            .all(|connector| *connector == CostConnector::And),
        "`and` between composed alternative costs",
    )?;
    cursor.enter("alternative-mana-cost.life-amount");
    let lowered_costs = costs
        .costs
        .iter()
        .map(|cost| match cost {
            CompoundCostNode::PayLife(pay_life) => alternative_life_payment(pay_life)
                .ok_or_else(|| cursor.fail("a fixed alternative life payment")),
            CompoundCostNode::ExileQualifiedCardFromHand(exile) => {
                lower_exile_from_hand_cost(&mut cursor, exile)
            }
        })
        .collect::<MachineResult<Vec<_>>>()?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    let ability = lower_alternative_cast_permission(
        None,
        lowered_costs,
        condition.as_ref().map(lower_condition),
    );

    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": ability,
        }),
        &[
            "Recognize the alternative-mana-cost envelope from the shared token stream",
            "Compose independent pay-life and qualified hand-exile cost nodes",
            "Resolve the replaced cost as the current spell's mana cost",
            "Lower both costs to existing primitive IR",
            &trace,
        ],
    ))
}

/// `exile N CARDS from your hand` (CR 118.9, 601.2h): the shared card
/// filter, the number of cards (written only when it is not one), and
/// `declaresX` when the one exiled card's mana value is the spell's X (CR
/// 107.3). An unlowerable card predicate is refused, never widened to every
/// card.
fn lower_exile_from_hand_cost(
    cursor: &mut OracleTokenCursor<'_>,
    exile: &ExileQualifiedCardFromHandCostNode,
) -> MachineResult<Value> {
    cursor.enter("alternative-mana-cost.exile-card.filter");
    let filter = lower_card_object_predicate(&exile.predicate);
    cursor.require(
        !filter.is_null(),
        "a lowerable card predicate for the exiled cards",
    )?;
    let mut cost = json!({
        "kind": "exileCard",
        "zone": {
            "kind": "hand",
            "player": controller(),
        },
        "where": filter,
    });
    if exile.count != 1 {
        cost["count"] = json!(exile.count);
    }
    if exile.declares_x_from_mana_value {
        cost["declaresX"] = json!("manaValue");
    }
    Ok(cost)
}

/// The one alternative-cast permission (CR 118.9, 601.2b): the costs paid
/// instead of the spell's mana cost, an optional condition evaluated when
/// the spell is cast, and the mode its cast record keeps for later `if its
/// [keyword] cost was paid` checks. Every alternative-cost parent and every
/// keyword whose definition is such a permission lowers through it.
pub(in crate::oracle::canonical) fn lower_alternative_cast_permission(
    mode: Option<&str>,
    costs: Vec<Value>,
    condition: Option<Value>,
) -> Value {
    let mut ability = json!({ "kind": "alternativeCost", "costs": costs });
    if let Some(mode) = mode {
        ability["mode"] = json!(mode);
    }
    if let Some(condition) = condition {
        ability["condition"] = condition;
    }
    ability
}

/// A fixed life payment of an alternative cost; `None` for an evaluated
/// amount, which the alternative-cost runtime does not pay.
fn alternative_life_payment(life: &PayLifeCostNode) -> Option<Value> {
    let amount = life.fixed_amount()?;
    Some(json!({ "kind": "payLife", "player": controller(), "amount": integer(amount) }))
}

/// One printed payment of an alternative cost, in the schema the casting
/// runtime declares and pays (CR 601.2h). A payment that schema cannot
/// carry fails explicitly.
pub(in crate::oracle::canonical) fn lower_alternative_cast_payment(
    cursor: &OracleTokenCursor<'_>,
    cost: &LocalActivationCostNode,
) -> MachineResult<Value> {
    let chosen = |exclude_source: bool| {
        cursor.require(
            !exclude_source,
            "an alternative-cost object other than the spell (`another` has no alternative-cost runtime)",
        )
    };
    Ok(match cost {
        LocalActivationCostNode::PayMana(mana) => {
            mana.fixed_runtime_mana_value()
                .map_err(|error| cursor.fail(error.expected()))?;
            lower_resource_mana_payment(mana)
        }
        LocalActivationCostNode::PayLife(life) => alternative_life_payment(life).ok_or_else(|| {
            cursor.fail(
                "a fixed alternative life payment (an evaluated life amount has no alternative-cost runtime)",
            )
        })?,
        LocalActivationCostNode::SacrificeObject(sacrifice) => {
            chosen(sacrifice.exclude_source)?;
            json!({
                "kind": "sacrificePermanent",
                "where": lower_permanent_object_predicate(&sacrifice.object.predicate),
                "count": integer(sacrifice.count),
            })
        }
        LocalActivationCostNode::TapObjects(tap) => {
            chosen(tap.tap.exclude_source)?;
            json!({
                "kind": "tap",
                "where": lower_permanent_object_predicate(&tap.tap.object.predicate),
                "count": integer(tap.tap.count),
            })
        }
        LocalActivationCostNode::DiscardCard(discard)
            if discard.method == CollectionSelectionMethod::Choice =>
        {
            json!({
                "kind": "discardCard",
                "where": lower_card_object_predicate(&discard.filter),
                "count": integer(discard.count),
            })
        }
        LocalActivationCostNode::ReturnObjects(returned) if returned.count == 1 => {
            chosen(returned.exclude_source)?;
            alternative_return_payment(&returned.object.predicate)
        }
        LocalActivationCostNode::ExileCards(exile)
            if exile.zone == PaymentOriginZone::Hand && exile.count == 1 =>
        {
            chosen(exile.exclude_source)?;
            json!({
                "kind": "exileCard",
                "zone": { "kind": "hand", "player": controller() },
                "where": lower_card_object_predicate(&exile.filter),
            })
        }
        _ => {
            return Err(cursor.fail(
                "an alternative-cost payment the casting runtime pays: mana, life, chosen permanents to sacrifice or tap, chosen cards to discard, or one permanent to return or hand card to exile",
            ));
        }
    })
}

/// `[If COND,] you may COSTS rather than pay this spell's mana cost [if
/// COND].` and `... you may cast this spell without paying its mana cost.`
pub(in crate::oracle::canonical) fn claims_alternative_cast_sentence_family(
    input: &AbilityInput<'_>,
) -> bool {
    alternative_cast_sentence_starts(input.tokens)
}

pub(in crate::oracle::canonical) fn parse_alternative_cast_sentence(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("alternative-cast", input.tokens);
    let context = ConditionContext::standalone(
        ConditionScope::Static,
        input.name_links,
        input.name_resolution_failure,
        false,
    );
    let sentence = recognize_alternative_cast_sentence(&mut cursor, &context)?;
    cursor.enter("alternative-cast.lowering");
    let costs = match &sentence.costs {
        Some(costs) => costs
            .costs
            .iter()
            .map(|cost| lower_alternative_cast_payment(&cursor, cost))
            .collect::<MachineResult<Vec<_>>>()?,
        None => Vec::new(),
    };
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": lower_alternative_cast_permission(
                None,
                costs,
                sentence.condition.as_ref().map(lower_condition),
            ),
        }),
        &[
            "Recognize the alternative-cast permission and its optional condition",
            "Read the payments with the shared activation-cost sequence",
            "Read the condition with the shared condition atom program",
            "Lower through the one alternative-cast permission",
            &trace,
        ],
    ))
}

/// A controlled permanent returned to its owner's hand as an alternative
/// cost (CR 118.9); the runtime chooses it among the payer's permanents.
pub(in crate::oracle::canonical) fn alternative_return_payment(
    predicate: &ObjectPredicate,
) -> Value {
    json!({
        "kind": "returnPermanentToOwnersHand",
        "where": lower_permanent_object_predicate(predicate),
    })
}

/// A controlled permanent sacrificed as an alternative cost (CR 118.9);
/// the runtime declares it among the payer's permanents.
pub(in crate::oracle::canonical) fn alternative_sacrifice_payment(
    predicate: &ObjectPredicate,
) -> Value {
    json!({
        "kind": "sacrificePermanent",
        "where": lower_permanent_object_predicate(predicate),
    })
}

// ---------------------------------------------------------------------------
// Casting keywords (CR 702)

pub(in crate::oracle::canonical) fn claims_casting_keyword_family(
    input: &AbilityInput<'_>,
) -> bool {
    casting_keyword_starts(input.tokens).is_some()
}

fn keyword_mana(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
    expected: &str,
) -> MachineResult<Value> {
    node.cost
        .as_ref()
        .and_then(KeywordCostNode::single_mana)
        .map(lower_resource_mana_payment)
        .ok_or_else(|| cursor.fail(expected))
}

/// One keyword payment: the printed mana cost, or the only payment of the
/// shared cost sequence through the keyword-cost lowering.
fn single_keyword_payment(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
    expected: &str,
) -> MachineResult<Value> {
    match node.cost.as_ref() {
        Some(KeywordCostNode::Mana(mana)) => Ok(lower_resource_mana_payment(mana)),
        Some(KeywordCostNode::Sequence(sequence)) => match sequence.costs.as_slice() {
            [payment] => lower_keyword_cost_payment(cursor, payment),
            _ => Err(cursor.fail(expected)),
        },
        None => Err(cursor.fail(expected)),
    }
}

fn keyword_count(cursor: &OracleTokenCursor<'_>, node: &CastingKeywordNode) -> MachineResult<i64> {
    cursor.require_value(node.count, "the keyword's printed count")
}

/// A condition of a keyword definition, read by the shared condition atom
/// grammar from the definition's own CR words, as a state with no program
/// bindings (it is evaluated as the spell is cast).
fn definition_condition(words: &str) -> MachineResult<Value> {
    let tokens = crate::oracle::syntax::recognize_entities(words);
    let mut cursor = OracleTokenCursor::new("casting-keyword-definition", &tokens);
    let atom = recognize_condition_atom(
        &mut cursor,
        &ConditionContext::standalone(ConditionScope::Static, &[], None, false),
    )?;
    cursor.finish()?;
    Ok(lower_condition(&BooleanConditionNode::Atom(atom)))
}

/// `you or a teammate has cast another spell this turn` (CR 702.117a): the
/// event-history atom over this turn's cast records of the controller. The
/// spell being cast is not cast yet when its cost is chosen, so one earlier
/// record is `another spell`.
fn controller_cast_another_spell_this_turn() -> Value {
    lower_condition(&BooleanConditionNode::Atom(ConditionAtom::EventHistory(
        EventHistoryNode {
            pattern: EventHistoryPattern {
                event: HistoryEvent::SpellCast,
                player: HistoryPlayer::Controller,
                object: None,
                measure: HistoryMeasure::Occurrences,
                qualifiers: HistoryQualifiers::default(),
            },
            scope: HistoryScope::ThisTurn,
            aggregate: HistoryAggregate::Total,
            operator: NumericComparisonOperator::GreaterThanOrEqual,
            threshold: 1,
        },
    )))
}

/// `a player was dealt combat damage this turn by a source that was under your
/// control as it dealt the damage` (CR 702.76a, 702.173a), restricted to a
/// source with the recorded characteristics `object` and, with `commander`,
/// to a commander. One damage-history atom; the keyword rows compose it.
fn combat_damage_by_controlled_source(
    object: Option<ObjectPredicate>,
    commander: bool,
) -> BooleanConditionNode {
    BooleanConditionNode::Atom(ConditionAtom::EventHistory(EventHistoryNode {
        pattern: EventHistoryPattern {
            event: HistoryEvent::DamageDealtToPlayer,
            player: HistoryPlayer::Any,
            object,
            measure: HistoryMeasure::Occurrences,
            qualifiers: HistoryQualifiers {
                combat_damage: Some(true),
                source_controller: Some(HistoryPlayer::Controller),
                source_commander: commander,
                ..HistoryQualifiers::default()
            },
        },
        scope: HistoryScope::ThisTurn,
        aggregate: HistoryAggregate::Total,
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        threshold: 1,
    }))
}

/// The creature types of a face: the words after the type line's em dash.
fn face_creature_types(face_type_line: &str) -> Vec<String> {
    face_type_line
        .split_once('\u{2014}')
        .map(|(_, subtypes)| subtypes.split_whitespace().map(ToOwned::to_owned).collect())
        .unwrap_or_default()
}

/// A union of subtype predicates; one subtype is its own predicate.
fn subtype_union(types: &[String]) -> Option<ObjectPredicate> {
    match types {
        [] => None,
        [single] => Some(ObjectPredicate::Subtype(single.clone())),
        several => Some(ObjectPredicate::Union(
            several
                .iter()
                .map(|name| ObjectPredicate::Subtype(name.clone()))
                .collect(),
        )),
    }
}

/// The payments of a keyword's alternative cost, in printed order: the
/// printed mana cost, or the shared cost sequence's payments read by the
/// alternative-cost lowering (CR 118.9).
fn alternative_keyword_payments(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
    expected: &str,
) -> MachineResult<Vec<Value>> {
    match node.cost.as_ref() {
        Some(KeywordCostNode::Mana(mana)) => Ok(vec![lower_resource_mana_payment(mana)]),
        Some(KeywordCostNode::Sequence(sequence)) if !sequence.costs.is_empty() => sequence
            .costs
            .iter()
            .map(|cost| lower_alternative_cast_payment(cursor, cost))
            .collect(),
        _ => Err(cursor.fail(expected)),
    }
}

/// `any number of other cards from your graveyard with N or more card
/// types among them` (CR 702.138a, 205.2a): the escape exile whose chosen
/// set, not its count, is constrained. Returns the per-card filter (if any)
/// and the minimum number of distinct card types.
fn escape_card_type_aggregate(exile: &ChosenXCostNode) -> Option<(Value, i64)> {
    let ChosenXCostNode {
        action: ChosenXAction::Exile,
        amount: ChosenObjectsAmount::PayerChosen(bounds),
        filter: PaymentObjectFilter::Cards(filter),
        zone: Some(PaymentOriginZone::Graveyard),
        exclude_source: true,
        ..
    } = exile
    else {
        return None;
    };
    if bounds.minimum != 0 || bounds.maximum.is_some() || bounds.exhaustive {
        return None;
    }
    let (rest, constraints) = match filter {
        ObjectPredicate::Qualifier(qualifier) if qualifier.is_set_constraint() => {
            (Value::Null, vec![qualifier.clone()])
        }
        filter => {
            let (rest, constraints) = filter.split_set_constraints()?;
            (lower_card_object_predicate(&rest), constraints)
        }
    };
    match constraints.as_slice() {
        [ObjectQualifier::DistinctCardTypesAtLeast(minimum)] => Some((rest, *minimum)),
        _ => None,
    }
}

/// Escape (CR 702.138a): `{mana}, Exile N other cards from your graveyard`,
/// or any number of them with N or more card types among them.
fn escape_ability(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
) -> MachineResult<Value> {
    let Some(KeywordCostNode::Sequence(sequence)) = node.cost.as_ref() else {
        return Err(cursor.fail("an escape cost sequence after its em dash"));
    };
    if let [
        LocalActivationCostNode::PayMana(mana),
        LocalActivationCostNode::ChosenX(exile),
    ] = sequence.costs.as_slice()
    {
        let (filter, minimum) = cursor.require_value(
            escape_card_type_aggregate(exile),
            "any number of other cards exiled from the caster's graveyard with N or more card types among them (CR 702.138a)",
        )?;
        return Ok(json!({
            "kind": "escape",
            "costs": [
                lower_resource_mana_payment(mana),
                {
                    "kind": "exileGraveyardCards",
                    "player": controller(),
                    "where": filter,
                    "excludeSource": true,
                    "quantity": { "kind": "anyNumber" },
                    "aggregateCondition": {
                        "kind": "distinctCardTypesAtLeast",
                        "count": integer(minimum),
                    },
                    "decisionId": "escapeExileCards",
                },
            ],
        }));
    }
    let [
        LocalActivationCostNode::PayMana(mana),
        LocalActivationCostNode::ExileCards(exile),
    ] = sequence.costs.as_slice()
    else {
        return Err(cursor.fail(
            "an escape cost of one mana payment and other cards exiled from your graveyard",
        ));
    };
    cursor.require(
        exile.zone == PaymentOriginZone::Graveyard && exile.exclude_source && exile.count > 0,
        "other cards exiled from the caster's graveyard (CR 702.138a)",
    )?;
    Ok(json!({
        "kind": "escape",
        "costs": [
            lower_resource_mana_payment(mana),
            {
                "kind": "exileGraveyardCards",
                "player": controller(),
                "where": lower_card_object_predicate(&exile.filter),
                "excludeSource": true,
                "quantity": { "kind": "exactly", "count": integer(exile.count) },
                "decisionId": "escapeExileCards",
            },
        ],
    }))
}

/// The rules definition of one casting keyword, as the runtime executes it.
fn lower_casting_keyword(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
    face_name: &str,
    face_type_line: &str,
) -> MachineResult<Value> {
    Ok(match node.keyword {
        // CR 702.137a: pay [cost] rather than the mana cost if an opponent
        // lost life this turn.
        CastingKeyword::Spectacle => lower_alternative_cast_permission(
            Some("spectacle"),
            vec![keyword_mana(cursor, node, "a spectacle mana cost")?],
            Some(definition_condition("an opponent lost life this turn")?),
        ),
        // CR 702.117a.
        CastingKeyword::Surge => lower_alternative_cast_permission(
            Some("surge"),
            vec![keyword_mana(cursor, node, "a surge mana cost")?],
            Some(controller_cast_another_spell_this_turn()),
        ),
        // CR 702.76a: pay [cost] rather than the mana cost if a player was
        // dealt combat damage this turn by a source that was under your
        // control and had any of this spell's creature types.
        CastingKeyword::Prowl => {
            let types = face_creature_types(face_type_line);
            let source = cursor.require_value(
                subtype_union(&types),
                "a creature type on the prowl spell (CR 702.76a reads the spell's creature types)",
            )?;
            cursor.require(
                node.reminder_types.is_empty()
                    || (node
                        .reminder_types
                        .iter()
                        .all(|word| types.iter().any(|ty| ty.eq_ignore_ascii_case(word)))
                        && types.iter().all(|ty| {
                            node.reminder_types
                                .iter()
                                .any(|word| word.eq_ignore_ascii_case(ty))
                        })),
                "a prowl reminder naming exactly the spell's creature types",
            )?;
            lower_alternative_cast_permission(
                Some("prowl"),
                alternative_keyword_payments(cursor, node, "a prowl mana cost")?,
                Some(lower_condition(&combat_damage_by_controlled_source(
                    Some(source),
                    false,
                ))),
            )
        }
        // CR 702.173a: pay [cost] rather than the mana cost if a player was
        // dealt combat damage this turn by an Assassin creature or a
        // commander under your control.
        CastingKeyword::Freerunning => lower_alternative_cast_permission(
            Some("freerunning"),
            alternative_keyword_payments(cursor, node, "a freerunning cost")?,
            Some(lower_condition(&BooleanConditionNode::Or(vec![
                combat_damage_by_controlled_source(
                    Some(ObjectPredicate::Intersection(vec![
                        ObjectPredicate::CardType(ObjectCardType::Creature),
                        ObjectPredicate::Subtype("Assassin".to_string()),
                    ])),
                    false,
                ),
                combat_damage_by_controlled_source(None, true),
            ]))),
        ),
        // CR 702.188a: pay [cost] and return a tapped creature you control
        // to its owner's hand rather than pay the mana cost.
        CastingKeyword::WebSlinging => lower_alternative_cast_permission(
            Some("webSlinging"),
            vec![
                keyword_mana(cursor, node, "a web-slinging mana cost")?,
                alternative_return_payment(&ObjectPredicate::Intersection(vec![
                    ObjectPredicate::CardType(ObjectCardType::Creature),
                    ObjectPredicate::Status(ObjectStatus::Tapped),
                ])),
            ],
            None,
        ),
        // CR 702.119a: pay [cost] and sacrifice a creature rather than the
        // mana cost; the total cost is reduced by its mana value.
        CastingKeyword::Emerge => {
            let mut sacrifice =
                alternative_sacrifice_payment(&ObjectPredicate::CardType(ObjectCardType::Creature));
            sacrifice["reduceByManaValue"] = json!(true);
            lower_alternative_cast_permission(
                Some("emerge"),
                vec![
                    keyword_mana(cursor, node, "an emerge mana cost")?,
                    sacrifice,
                ],
                None,
            )
        }
        // CR 702.190a: pay [cost] and return an unblocked creature you
        // control rather than the mana cost, any time an instant could be
        // cast during your declare blockers step: the alternative cost
        // grants that timing to a permanent or sorcery spell too, and a
        // permanent spell enters tapped and attacking (CR 702.190b).
        CastingKeyword::Sneak => {
            let mut ability = lower_alternative_cast_permission(
                Some("sneak"),
                vec![
                    keyword_mana(cursor, node, "a sneak mana cost")?,
                    alternative_return_payment(&ObjectPredicate::Intersection(vec![
                        ObjectPredicate::CardType(ObjectCardType::Creature),
                        ObjectPredicate::Status(ObjectStatus::Unblocked),
                    ])),
                ],
                Some(json!({
                    "kind": "and",
                    "operands": [
                        { "kind": "duringControllerTurn", "player": controller() },
                        { "kind": "duringSteps", "steps": ["declareBlockers"] },
                    ],
                })),
            );
            ability["timing"] = json!("instant");
            ability
        }
        // CR 702.196a: cast from the graveyard by paying [cost] and
        // returning a creature you control to its owner's hand rather than
        // the mana cost, then exiled whenever it leaves the stack. The
        // graveyard-cast runtime pays that composite as its one graveyard
        // payment and exiles the spell.
        CastingKeyword::BeamMeUp => {
            cursor.require(
                spell_face(face_type_line),
                "an instant or sorcery face for beam me up (CR 702.196a)",
            )?;
            json!({
                "kind": "flashback",
                "keyword": "beamMeUp",
                "cost": {
                    "kind": "compositeCost",
                    "costs": [
                        keyword_mana(cursor, node, "a beam me up mana cost")?,
                        alternative_return_payment(&ObjectPredicate::CardType(
                            ObjectCardType::Creature,
                        )),
                    ],
                },
            })
        }
        // CR 702.180a: cast from the graveyard by paying [cost] rather than
        // the mana cost, optionally tapping an untapped creature whose power
        // reduces the total cost by that much generic mana (CR 702.180b),
        // then exiled whenever it leaves the stack: the graveyard-cast cost
        // with its tapped-creature reduction. A variable cost is refused by
        // the fixed mana support above.
        CastingKeyword::Harmonize => {
            cursor.require(
                spell_face(face_type_line),
                "an instant or sorcery face for harmonize (CR 702.180a)",
            )?;
            json!({
                "kind": "flashback",
                "keyword": "harmonize",
                "cost": keyword_mana(cursor, node, "a harmonize mana cost")?,
                "reduction": "tappedCreaturePower",
            })
        }
        CastingKeyword::Escape => escape_ability(cursor, node)?,
        // CR 702.103a-b: cast for the bestow cost as an Aura spell with
        // enchant creature; the casting runtime targets the creature and
        // keeps the original type line for when it becomes unattached.
        CastingKeyword::Bestow => {
            cursor.require(
                face_type_line
                    .split(|character: char| !character.is_alphanumeric())
                    .any(|word| word.eq_ignore_ascii_case("creature")),
                "a creature face for bestow (CR 702.103a)",
            )?;
            if let Some(mana) = node.cost.as_ref().and_then(KeywordCostNode::single_mana) {
                return Ok(json!({ "kind": "bestow", "manaCost": mana.as_oracle_cost() }));
            }
            // `Bestow—MANA, Collect evidence N`: one mana payment and the
            // keyword-action costs the bestowed cast also pays (CR 601.2h).
            let Some(KeywordCostNode::Sequence(sequence)) = node.cost.as_ref() else {
                return Err(cursor.fail("a bestow mana cost"));
            };
            let mut mana = None;
            let mut costs = Vec::new();
            for cost in &sequence.costs {
                match cost {
                    LocalActivationCostNode::PayMana(payment) if mana.is_none() => {
                        mana = Some(payment.as_oracle_cost());
                    }
                    LocalActivationCostNode::KeywordAction(
                        action @ KeywordActionPaymentNode::CollectEvidence {
                            amount: NumericAtom::Integer(_),
                        },
                    ) => costs.push(
                        super::keyword_action_cost_native::lower_keyword_action_activation_cost(
                            action,
                        ),
                    ),
                    _ => {
                        return Err(cursor.fail(
                            "a bestow cost of one mana payment and literal collect evidence",
                        ));
                    }
                }
            }
            let mana = cursor.require_value(mana, "a bestow cost with a mana payment")?;
            cursor.require(
                !costs.is_empty(),
                "a bestow cost sequence with a nonmana payment",
            )?;
            json!({ "kind": "bestow", "manaCost": mana, "costs": costs })
        }
        // The runtime owns blitz's haste, dies-draw and delayed sacrifice
        // (CR 702.152a); it pays a mana blitz cost only.
        CastingKeyword::Blitz => json!({
            "kind": "blitz",
            "cost": keyword_mana(
                cursor,
                node,
                "a mana blitz cost (no other blitz payment has a runtime)",
            )?,
        }),
        // CR 702.35a: the discard is replaced by an exile and the linked
        // trigger lets the owner cast the card for this mana cost rather
        // than its mana cost; the runtime owns both abilities.
        CastingKeyword::Madness => json!({
            "kind": "madness",
            "cost": keyword_mana(
                cursor,
                node,
                "a mana madness cost (a nonmana madness payment has no runtime)",
            )?,
        }),
        // CR 702.146a-b: the graveyard route casts the card with its back
        // face up for this mana cost; it resolves with that face up. The
        // runtime finds the back face on the card's transforming faces.
        CastingKeyword::Disturb => json!({
            "kind": "disturb",
            "cost": keyword_mana(cursor, node, "a disturb mana cost")?,
        }),
        // CR 702.187b: the graveyard route admits a card discarded this turn.
        CastingKeyword::Mayhem => json!({
            "kind": "mayhem",
            "cost": keyword_mana(cursor, node, "a mayhem mana cost")?,
        }),
        // CR 702.120a: the runtime pays the cost once per extra mode, with a
        // declared object for each nonmana payment.
        CastingKeyword::Escalate => json!({
            "kind": "escalate",
            "cost": single_keyword_payment(cursor, node, "one escalate payment")?,
        }),
        // CR 702.42a: choosing every mode adds the entwine mana cost.
        CastingKeyword::Entwine => json!({
            "kind": "entwine",
            "cost": keyword_mana(
                cursor,
                node,
                "a mana entwine cost (a nonmana entwine payment has no runtime)",
            )?,
        }),
        // CR 702.33a: a kicked spell also pays the nonmana kicker cost.
        CastingKeyword::Kicker => json!({
            "kind": "kicker",
            "cost": single_keyword_payment(cursor, node, "one nonmana kicker payment")?,
            "repeatable": false,
        }),
        CastingKeyword::Impending => json!({
            "kind": "impending",
            "timeCounters": integer(keyword_count(cursor, node)?),
            "cost": keyword_mana(cursor, node, "an impending mana cost")?,
        }),
        CastingKeyword::Awaken => json!({
            "kind": "awaken",
            "count": integer(keyword_count(cursor, node)?),
            "cost": keyword_mana(cursor, node, "an awaken mana cost")?,
        }),
        CastingKeyword::Prototype => {
            let (power, toughness) =
                cursor.require_value(node.power_toughness, "the prototype power/toughness")?;
            json!({
                "kind": "prototype",
                "cost": keyword_mana(cursor, node, "a prototype mana cost")?,
                "power": integer(power),
                "toughness": integer(toughness),
            })
        }
        CastingKeyword::Teamwork => json!({
            "kind": "teamwork",
            "minimumPower": integer(keyword_count(cursor, node)?),
        }),
        CastingKeyword::Conspire => json!({ "kind": "conspire" }),
        // CR 702.153a-b: the runtime declares the optional sacrifice as the
        // spell is cast and copies the spell once per paid instance; a copy
        // of a permanent spell (a token, CR 707.10c) has no copy runtime.
        CastingKeyword::Casualty => {
            cursor.require(
                spell_face(face_type_line),
                "an instant or sorcery face for casualty (a copied permanent spell becomes a token, which the copy runtime lacks)",
            )?;
            json!({
                "kind": "casualty",
                "minimumPower": integer(keyword_count(cursor, node)?),
            })
        }
        // CR 702.81a: cast from the graveyard by also discarding a land card.
        CastingKeyword::Retrace => json!({
            "kind": "graveyardCastWithDiscard",
            "keyword": "retrace",
            "where": lower_card_object_predicate(&ObjectPredicate::CardType(ObjectCardType::Land)),
        }),
        // CR 702.133a: cast from the graveyard by also discarding a card;
        // the spell is exiled when it leaves the stack.
        CastingKeyword::JumpStart => {
            cursor.require(
                spell_face(face_type_line),
                "an instant or sorcery face for jump-start",
            )?;
            json!({
                "kind": "graveyardCastWithDiscard",
                "keyword": "jumpStart",
                "exileOnLeaveStack": true,
            })
        }
        CastingKeyword::Gravestorm => json!({ "kind": "gravestorm" }),
        // CR 702.144a is a triggered ability (`parse_casting_keyword`).
        CastingKeyword::Demonstrate => {
            return Err(cursor.fail("the triggered ability demonstrate expands to"));
        }
        // CR 702.127a: three static abilities of one split-card half: it may
        // be cast from a graveyard, from no other zone, and a graveyard cast
        // is exiled whenever it leaves the stack. The runtime reads them
        // from the half that carries the keyword.
        CastingKeyword::Aftermath => {
            cursor.require(
                spell_face(face_type_line),
                "an instant or sorcery half for aftermath (CR 702.127a)",
            )?;
            json!({ "kind": "aftermath" })
        }
        // CR 702.174a: an optional promise as the spell is cast; the
        // chosen opponent performs the payload's instruction first.
        CastingKeyword::Gift => lower_gift(cursor, node, face_type_line)?,
        // CR 702.94a: the runtime reveals the first card drawn this turn and
        // offers its cast for this cost; `{X}` is the spell's own X.
        CastingKeyword::Miracle => json!({
            "kind": "miracle",
            "cost": keyword_mana(cursor, node, "a miracle mana cost")?,
        }),
        // CR 702.192a: the spell's own name identifies its later copies.
        CastingKeyword::Paradigm => {
            cursor.require(!face_name.trim().is_empty(), "the paradigm spell's name")?;
            json!({ "kind": "paradigm", "spellName": face_name })
        }
    })
}

/// The promised gift's recipient: the opponent the caster chose (CR
/// 702.174a), bound by the casting runtime for the spell's resolution.
fn gift_recipient() -> Value {
    json!({ "kind": "boundValue", "id": "giftRecipient" })
}

/// CR 702.174: the payload row's instruction performed by the recipient.
/// A token payload is the CR token description read by the shared token
/// body grammar and lowered by the shared token-creation lowering.
fn lower_gift(
    cursor: &OracleTokenCursor<'_>,
    node: &CastingKeywordNode,
    face_type_line: &str,
) -> MachineResult<Value> {
    let payload = cursor.require_value(node.gift, "a gift payload")?;
    cursor.require(
        spell_face(face_type_line) && node.gift_timing != Some(GiftTiming::AsPermanentEnters),
        "an instant or sorcery face for a gift (a gift given as a permanent enters has no runtime)",
    )?;
    Ok(match payload.instruction {
        GiftInstruction::DrawCard => json!({ "kind": "giftCard", "optional": true }),
        GiftInstruction::ExtraTurn => json!({
            "kind": "gift",
            "optional": true,
            "effects": [{ "kind": "grantExtraTurn", "player": gift_recipient() }],
        }),
        GiftInstruction::CreateToken(words) => {
            let tokens = crate::oracle::pipeline::recognize_entities_with_named_tokens(words);
            let mut definition = OracleTokenCursor::new("gift-payload-definition", &tokens);
            let body = recognize_performed_token_creation_body(&mut definition, None)?;
            definition.finish()?;
            let quantity = cursor.require_value(
                lower_numeric_expression(&body.quantity),
                "a gift token quantity the shared numeric lowering represents",
            )?;
            let effect = lower_token_creation_body(&body, gift_recipient(), quantity)
                .map_err(|expected| cursor.fail(expected))?;
            json!({ "kind": "gift", "optional": true, "effects": [effect] })
        }
    })
}

/// CR 702.144a: "When you cast this spell, you may copy it and you may choose
/// new targets for the copy. If you copy the spell, choose an opponent. That
/// player copies the spell and may choose new targets for that copy." The
/// keyword becomes that ordinary cast trigger: two copies of the triggering
/// spell, the second performed by the chosen opponent.
fn lower_demonstrate(
    cursor: &OracleTokenCursor<'_>,
    face_type_line: &str,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.require(
        spell_face(face_type_line),
        "an instant or sorcery face for demonstrate (a copied permanent spell becomes a token, which the copy runtime lacks)",
    )?;
    const OPPONENT: &str = "demonstratingOpponent";
    let copy = json!({
        "kind": "copyStackItem",
        "object": { "kind": "triggeringStackObject" },
        "controller": controller(),
        "mayChooseNewTargets": true,
    });
    let mut opponent_copy = copy.clone();
    opponent_copy["performer"] = json!({ "kind": "boundValue", "id": OPPONENT });
    Ok(draft(
        json!({
            "kind": "triggeredAbility",
            "source": self_ref(),
            "event": {
                "kind": "spellCast",
                "player": controller(),
                "sourceIsSelf": true,
                "where": null,
            },
            "effects": [{
                "kind": "optionalEffects",
                "player": controller(),
                "effects": [
                    copy,
                    {
                        "kind": "choosePlayers",
                        "id": OPPONENT,
                        "bindAs": OPPONENT,
                        "player": controller(),
                        "candidates": { "kind": "opponentsOf", "player": controller() },
                        "minimum": integer(1),
                        "maximum": integer(1),
                    },
                    opponent_copy,
                ],
            }],
        }),
        &[
            "Recognize the demonstrate line and validate its printed reminder",
            "Expand demonstrate (CR 702.144a) into its cast trigger and two ordinary copies",
        ],
    ))
}

pub(in crate::oracle::canonical) fn parse_casting_keyword(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("casting-keyword", input.tokens);
    let node = recognize_casting_keyword(&mut cursor)?;
    cursor.enter("keyword.casting.lowering");
    if node.keyword == CastingKeyword::Demonstrate {
        return lower_demonstrate(&cursor, input.face_type_line);
    }
    let ability = lower_casting_keyword(&cursor, &node, input.face_name, input.face_type_line)?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    let expansion = format!(
        "Expand {} (CR {}) with its printed parameter into its casting rule",
        node.keyword.lexeme(),
        node.keyword.rules_section()
    );
    let reminder = if node.reminder {
        "Validate the printed reminder against the keyword's registered renderings"
    } else {
        "No printed reminder"
    };
    Ok(draft(
        json!({ "kind": "keywordAbility", "source": self_ref(), "ability": ability }),
        &[
            "Recognize a casting keyword lexeme and its parameter from the shared token stream",
            "Read the parameter with the shared count, mana-cost or cost-sequence child",
            reminder,
            &expansion,
            &trace,
        ],
    ))
}

#[cfg(test)]
#[path = "alternative_cast_sentence_tests.rs"]
mod alternative_cast_sentence_tests;
