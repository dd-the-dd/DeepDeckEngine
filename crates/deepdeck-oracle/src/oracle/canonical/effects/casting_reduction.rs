use super::super::*;
use crate::oracle::{card_structure::static_ability_source_face, syntax::AbilityInput};

/// Compatibility name; the reader/lowerer themselves accept one semantic node.
pub(in crate::oracle::canonical) fn claims_promoted_permanent_scaled_casting_reduction_family(
    input: &AbilityInput<'_>,
) -> bool {
    input
        .tokens
        .first()
        .is_some_and(|t| t.raw.eq_ignore_ascii_case("this"))
        && input
            .tokens
            .get(1)
            .is_some_and(|t| t.raw.eq_ignore_ascii_case("spell"))
        && input
            .tokens
            .get(2)
            .is_some_and(|t| t.raw.eq_ignore_ascii_case("costs"))
        && input.tokens.windows(3).any(|window| {
            [["less", "to", "cast"], ["more", "to", "cast"]]
                .iter()
                .any(|phrase| {
                    phrase
                        .iter()
                        .zip(window)
                        .all(|(word, token)| token.raw.eq_ignore_ascii_case(word))
                })
        })
}

/// The generic amount and the colored part of a reduction delta (CR
/// 118.7b-c), each a symbolic expression the casting-cost reader evaluates.
fn lower_reduction_delta(
    cursor: &mut OracleTokenCursor<'_>,
    node: &CastingCostReductionNode,
) -> MachineResult<(Value, Option<Value>)> {
    cursor.enter("casting-reduction.amount-capability");
    let amount = lower_numeric_expression_with_query_support(
        &node.amount,
        NumericQueryLoweringSupport::CastingCost,
    )
    .ok_or_else(|| {
        cursor.fail("a symbolic reduction amount with a proved query/player/zone context")
    })?;
    // CR 118.7b-c: the colored symbols of the delta, applied `times` times.
    let colored = match &node.colored {
        None => None,
        Some(colored) => {
            cursor.enter("casting-reduction.colored-capability");
            let times = lower_numeric_expression_with_query_support(
                &colored.times,
                NumericQueryLoweringSupport::CastingCost,
            )
            .ok_or_else(|| cursor.fail("a symbolic colored reduction multiplier"))?;
            let symbols = ["W", "U", "B", "R", "G", "C"]
                .iter()
                .zip(colored.counts)
                .flat_map(|(symbol, count)| std::iter::repeat_n(*symbol, usize::from(count)))
                .collect::<Vec<_>>();
            Some(json!({
                "symbols": symbols,
                "times": times,
                "excessReducesGeneric": colored.excess_reduces_generic,
            }))
        }
    };
    Ok((amount, colored))
}

/// The modifier of a reduction whose subject is the spell itself (`This
/// spell costs ... less to cast ...`, CR 601.2f): one lowering shared by the
/// spell's static ability and a casting declaration that states it. The
/// caller has proved the subject is `CastingReductionSubject::CurrentSpell`.
pub(in crate::oracle::canonical) fn lower_own_casting_reduction_modifier(
    cursor: &mut OracleTokenCursor<'_>,
    node: &CastingCostReductionNode,
) -> MachineResult<Value> {
    let (amount, colored) = lower_reduction_delta(cursor, node)?;
    let mut modifier = json!({"kind":"reduceOwnGenericCastingCost","amount":amount});
    if let Some(colored) = colored {
        modifier["coloredMana"] = colored;
    }
    if let Some(condition) = &node.condition {
        cursor.enter("casting-reduction.condition-lowering");
        modifier["condition"] = lower_sentence_condition(
            cursor,
            condition,
            &ConditionObjectBindings {
                permanent_targets: &[],
                card_targets: &[],
                card_focus: None,
                previous_action_result: None,
            },
        )?;
    }
    if let Some(query) = &node.target_query {
        let filter = lower_permanent_object_predicate(&query.predicate);
        cursor.require(
            !filter.is_null(),
            "a lowerable permanent predicate for the targeted object",
        )?;
        modifier["targetWhere"] = filter;
    }
    Ok(modifier)
}

pub(in crate::oracle::canonical) fn lower_casting_cost_reduction(
    input: &AbilityInput<'_>,
    cursor: &mut OracleTokenCursor<'_>,
    node: CastingCostReductionNode,
) -> MachineResult<CanonicalRuleDraft> {
    if matches!(node.subject, CastingReductionSubject::CurrentSpell) {
        let modifier = lower_own_casting_reduction_modifier(cursor, &node)?;
        return Ok(reduction_draft(json!({
            "kind":"staticAbility","source":self_ref(),
            "activeWhile":{"kind":"inZone","object":self_ref(),"zone":{"kind":"stackOrCast"}},
            "modifiers":[modifier],
        })));
    }
    let (amount, colored) = lower_reduction_delta(cursor, &node)?;
    // A spell population, possibly narrowed to one spell of the caster's
    // turn history (`the second spell you cast each turn`).
    let (population, ordinal, spell_target) = match node.subject {
        CastingReductionSubject::CurrentSpell => (None, None, None),
        CastingReductionSubject::SpellSet(spells) => (Some(spells), None, None),
        CastingReductionSubject::OrdinalSpell(subject) => (
            Some(subject.spells),
            Some((subject.ordinal, subject.own_turns_only)),
            None,
        ),
        CastingReductionSubject::TargetingSpells { spells, target } => {
            (Some(spells), None, Some(target))
        }
    };
    let rule = match population {
        None => return Err(cursor.fail("a spell population (the own subject is lowered above)")),
        Some(spells) => {
            cursor.enter("static.spell-cost-reduction.source-zone");
            cursor.require(
                node.target_query.is_none(),
                "no target condition for a spell-set subject",
            )?;
            cursor.require(
                static_ability_source_face(input.face_type_line),
                "a permanent or command-zone face for a static ability",
            )?;
            let player = match spells.caster {
                None => json!({ "kind": "eachPlayer" }),
                Some(SpellCasterScope::AbilityController) => controller(),
                Some(SpellCasterScope::OpponentOfAbilityController) => {
                    json!({ "kind": "opponentsOf", "player": controller() })
                }
                Some(SpellCasterScope::NotAbilityController | SpellCasterScope::EventPlayer) => {
                    return Err(cursor.fail("a proved caster relation for the reduction subject"));
                }
            };
            // CR 601.2a: the zone a spell is cast from is a record of the
            // cast, read by the reduction itself (`sourceZone`), never as a
            // characteristic filter.
            cursor.enter("static.spell-cost-reduction.cast-origin");
            let (filter, origin) = cursor.require_value(
                split_cast_origin(&spells.predicate),
                "one cast origin in the reduction's spell conjunction",
            )?;
            // CR 108.3: the owner of the cast card (`spells you cast but
            // don't own`) is a record of the cast too, relative to the
            // reduction's controller (`spellOwner`).
            cursor.enter("static.spell-cost-reduction.spell-owner");
            let (filter, owner) = cursor.require_value(
                split_spell_owner(&filter),
                "one ownership relation in the reduction's spell conjunction",
            )?;
            let mut modifier = json!({"kind":"reduceCastingCost","player":player,
                "where":lower_spell_object_predicate(&filter).unwrap_or(Value::Null),"amount":amount});
            if let Some(colored) = &colored {
                modifier["coloredMana"] = colored.clone();
            }
            if let Some(negated) = owner {
                modifier["spellOwner"] = json!(if negated {
                    "notAbilityController"
                } else {
                    "abilityController"
                });
            }
            if let Some((origin, negated)) = origin {
                cursor.require(
                    origin.zone != CastOriginZone::Library,
                    "a cast zone the reduction records (hand, graveyard, exile)",
                )?;
                modifier[if negated {
                    "sourceZoneNot"
                } else {
                    "sourceZone"
                }] = json!(origin.zone.ir_name());
                // `your graveyard` (CR 400.3): the card is the caster's own.
                if origin.caster_owned && origin.zone != CastOriginZone::Hand {
                    cursor.require(!negated, "a negated cast origin of the caster's own hand")?;
                    modifier["sourceZoneOwner"] = json!("caster");
                }
            }
            // `as long as COND`: evaluated for the static's controller when
            // the cost is determined (CR 601.2f).
            if let Some(condition) = &node.condition {
                cursor.enter("casting-reduction.condition-lowering");
                modifier["condition"] = lower_sentence_condition(
                    cursor,
                    condition,
                    &ConditionObjectBindings {
                        permanent_targets: &[],
                        card_targets: &[],
                        card_focus: None,
                        previous_action_result: None,
                    },
                )?;
            }
            if let Some((ordinal, own_turns_only)) = ordinal {
                lower_spell_ordinal(cursor, &mut modifier, ordinal, own_turns_only)?;
            }
            if let Some(target) = &spell_target {
                cursor.enter("static.spell-cost-reduction.spell-target");
                cursor.require(
                    colored.is_none() && integer_value_of(&node.amount).is_some(),
                    "a fixed generic reduction for spells that target an object",
                )?;
                modifier["spellTarget"] = lower_spell_target(cursor, target)?;
            }
            json!({"kind":"staticAbility","source":self_ref(),"activeWhile":active_while_battlefield(),
                "modifiers":[modifier]})
        }
    };
    Ok(reduction_draft(rule))
}

fn reduction_draft(rule: Value) -> CanonicalRuleDraft {
    draft(
        rule,
        &[
            "Read the reduction subject with the shared spell/object query",
            "Retain a symbolic numeric amount and optional ordinary Count(Query)",
            "Keep zone holders independent of object ownership and controller",
            "Project existing reduction and battlefield count primitives without changing their meaning",
        ],
    )
}

/// A fixed integer amount.
fn integer_value_of(amount: &NumericExpression) -> Option<i64> {
    match amount {
        NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
        _ => None,
    }
}

/// The object a spell or ability population targets (CR 115.1): the static
/// ability's own source, or a battlefield selector relative to it.
pub(in crate::oracle::canonical) fn lower_spell_target(
    cursor: &mut OracleTokenCursor<'_>,
    target: &AbilityTargetCondition,
) -> MachineResult<Value> {
    match target {
        AbilityTargetCondition::Source => Ok(self_ref()),
        AbilityTargetCondition::Query(query) => lower_static_permanent_query(cursor, query),
    }
}

/// `the first|second SPELL you cast each turn` (CR 601.2i): the first is the
/// engine's `firstEachTurn` record; a later ordinal counts the caster's
/// earlier matching casts this turn (`castOrdinal`). `during each of your
/// turns` adds the proposition that it is the controller's turn (CR 500.1).
fn lower_spell_ordinal(
    cursor: &mut OracleTokenCursor<'_>,
    modifier: &mut Value,
    ordinal: i64,
    own_turns_only: bool,
) -> MachineResult<()> {
    cursor.enter("static.spell-cost-reduction.ordinal");
    cursor.require(
        (1..=10).contains(&ordinal),
        "a spell ordinal between first and tenth",
    )?;
    if ordinal == 1 {
        modifier["firstEachTurn"] = json!(true);
    } else {
        modifier["castOrdinal"] = json!(ordinal);
    }
    if own_turns_only {
        let your_turn = lower_sentence_condition(
            cursor,
            &BooleanConditionNode::Atom(ConditionAtom::TurnOwnership(
                ControllerTurnPropositionNode {
                    is_controller_turn: true,
                },
            )),
            &ConditionObjectBindings {
                permanent_targets: &[],
                card_targets: &[],
                card_focus: None,
                previous_action_result: None,
            },
        )?;
        modifier["condition"] = match modifier.get("condition") {
            Some(existing) => and(vec![your_turn, existing.clone()]),
            None => your_turn,
        };
    }
    Ok(())
}

pub(in crate::oracle::canonical) fn parse_promoted_permanent_scaled_casting_reduction(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("permanent-scaled-casting-reduction", input.tokens);
    // The increase direction of the same own-spell frame (`more`).
    match cursor.transaction(recognize_own_spell_cost_increase) {
        ChildOutcome::Matched(node) => return Ok(lower_own_spell_cost_increase(&node)),
        ChildOutcome::Committed(failure) => return Err(failure),
        ChildOutcome::NoMatch(_) => {}
    }
    let node = recognize_permanent_scaled_casting_reduction(&mut cursor)?;
    lower_casting_cost_reduction(input, &mut cursor, node)
}

/// `increaseOwnCastingCost`: one copy of the fixed cost for each counted
/// unit, added to the spell's own total cost (CR 601.2f).
fn lower_own_spell_cost_increase(node: &OwnSpellCostIncreaseNode) -> CanonicalRuleDraft {
    let per = match node.unit {
        OwnSpellIncreaseUnit::TargetBeyondFirst => "targetBeyondFirst",
    };
    draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": {"kind": "inZone", "object": self_ref(), "zone": {"kind": "stackOrCast"}},
            "modifiers": [{
                "kind": "increaseOwnCastingCost",
                "manaCost": node.cost.as_oracle_cost(),
                "per": per,
            }],
        }),
        &[
            "Read the own-spell subject and the increase direction of the cost frame",
            "Keep the fixed mana delta as one typed cost",
            "Count the unit on the declared targets when the total cost is determined",
        ],
    )
}

#[cfg(test)]
#[path = "casting_reduction_tests.rs"]
mod tests;
