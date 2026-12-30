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
    match &node.target_query {
        None => {}
        Some(ReductionTargetCondition::Permanent(query)) => {
            let filter = lower_permanent_object_predicate(&query.predicate);
            cursor.require(
                !filter.is_null(),
                "a lowerable permanent predicate for the targeted object",
            )?;
            modifier["targetWhere"] = filter;
        }
        Some(ReductionTargetCondition::Selector(selector)) => {
            cursor.enter("casting-reduction.target-candidates");
            modifier["targetCandidates"] = cursor.require_value(
                lower_reduction_target_candidates(selector),
                "a targeted object whose candidates the target lowering represents (a permanent, a spell or a stack object)",
            )?;
        }
    }
    Ok(modifier)
}

/// The candidates of the object a target-conditioned reduction names (`if
/// it targets a blue spell`, `... a creature you control`, `... a spell or
/// ability that targets QUERY`): the same candidate sets a declared target
/// of that selector has. The condition holds when one chosen target is one
/// of them (CR 115.1, 601.2c). A selector without such a set (a card in an
/// unnamed zone) is refused, never widened.
fn lower_reduction_target_candidates(selector: &TargetSelector) -> Option<Value> {
    match selector {
        TargetSelector::StackItem(predicate) => Some(json!({
            "kind": "stackItems",
            "where": lower_stack_item_filter(predicate)?,
        })),
        TargetSelector::Object(predicate)
            if predicate.is_declarable_target_in(ObjectKind::Spell) =>
        {
            Some(lower_spell_target_candidates(predicate, None))
        }
        TargetSelector::ControlledObject {
            predicate,
            controller,
        } if predicate.is_declarable_target_in(ObjectKind::Spell) => {
            Some(lower_spell_target_candidates(predicate, Some(*controller)))
        }
        TargetSelector::Union(branches) if !branches.is_empty() => Some(json!({
            "kind": "union",
            "sets": branches
                .iter()
                .map(lower_reduction_target_candidates)
                .collect::<Option<Vec<_>>>()?,
        })),
        TargetSelector::Union(_) => None,
        other => lower_target_selector_candidates(other).map(|(_, candidates)| candidates),
    }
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
    cursor.enter("static.spell-cost-reduction.source-zone");
    cursor.require(
        static_ability_source_face(input.face_type_line),
        "a permanent or command-zone face for a static ability",
    )?;
    let modifier = lower_spell_population_reduction_modifier(cursor, &node)?;
    let rule = json!({"kind":"staticAbility","source":self_ref(),"activeWhile":active_while_battlefield(),
        "modifiers":[modifier]});
    Ok(reduction_draft(rule))
}

/// The modifier of a reduction over a spell population (`SPELLS you cast
/// cost {1} less to cast`, CR 601.2f), shared by the printed static ability
/// and a temporary rule a resolving instruction creates (CR 611.2a).
pub(in crate::oracle::canonical) fn lower_spell_population_reduction_modifier(
    cursor: &mut OracleTokenCursor<'_>,
    node: &CastingCostReductionNode,
) -> MachineResult<Value> {
    let (amount, colored) = lower_reduction_delta(cursor, node)?;
    // A spell population, possibly narrowed to one spell of the caster's
    // turn history (`the second spell you cast each turn`).
    let (spells, ordinal, spell_target) = match &node.subject {
        CastingReductionSubject::CurrentSpell => {
            return Err(cursor.fail("a spell population (the own subject is lowered apart)"));
        }
        CastingReductionSubject::SpellSet(spells) => (spells, None, None),
        CastingReductionSubject::OrdinalSpell(subject) => (
            &subject.spells,
            Some((subject.ordinal, subject.own_turns_only)),
            None,
        ),
        CastingReductionSubject::TargetingSpells { spells, target } => (spells, None, Some(target)),
    };
    cursor.enter("static.spell-cost-reduction.target-condition");
    cursor.require(
        node.target_query.is_none(),
        "no target condition for a spell-set subject",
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
    if let Some(target) = spell_target {
        cursor.enter("static.spell-cost-reduction.spell-target");
        cursor.require(
            colored.is_none() && integer_value_of(&node.amount).is_some(),
            "a fixed generic reduction for spells that target an object",
        )?;
        modifier["spellTarget"] = lower_spell_target(cursor, target)?;
    }
    Ok(modifier)
}

/// The reading of a spell-population cost frame by a static ability.
pub(in crate::oracle::canonical) enum SpellPopulationCostParseAttempt {
    NotClaimed,
    Parsed(CanonicalRuleDraft),
    Failed(MachineFailure),
}

/// `[As long as COND,] Each spell costs {3} more to cast except during its
/// controller's turn.` / `... each spell that would cost less than three
/// mana to cast costs three mana to cast.` (CR 601.2f): a static ability of
/// a permanent whose subject is a population of spells, never the
/// battlefield object set. The leading gates are the shared static
/// conditions; nothing is claimed before the frame's adjustment is read, so
/// any other static subject keeps its own frame.
pub(in crate::oracle::canonical) fn try_parse_spell_population_cost_frame(
    input: &AbilityInput<'_>,
) -> SpellPopulationCostParseAttempt {
    if !static_ability_source_face(input.face_type_line) {
        return SpellPopulationCostParseAttempt::NotClaimed;
    }
    let mut cursor = OracleTokenCursor::new("static-spell-population-cost", input.tokens);
    let mut gate_committed = false;
    let leading =
        match read_leading_static_conditions(&mut cursor, input, &mut gate_committed, false) {
            Ok(leading) => leading,
            // A gate this frame cannot read is the static frame's diagnostic.
            Err(_) => return SpellPopulationCostParseAttempt::NotClaimed,
        };
    let node = match cursor.transaction(recognize_spell_population_cost_frame) {
        ChildOutcome::Matched(node) => node,
        ChildOutcome::Committed(failure) => {
            return SpellPopulationCostParseAttempt::Failed(failure);
        }
        ChildOutcome::NoMatch(_) => return SpellPopulationCostParseAttempt::NotClaimed,
    };
    match lower_spell_population_cost_frame(&mut cursor, node, leading) {
        Ok(draft) => SpellPopulationCostParseAttempt::Parsed(draft),
        Err(failure) => SpellPopulationCostParseAttempt::Failed(failure),
    }
}

fn lower_spell_population_cost_frame(
    cursor: &mut OracleTokenCursor<'_>,
    node: SpellPopulationCostNode,
    leading: LeadingStaticCondition,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("spell-population-cost.lower.players");
    let players = match node.spells.caster {
        None => json!({ "kind": "eachPlayer" }),
        Some(SpellCasterScope::AbilityController) => controller(),
        Some(SpellCasterScope::OpponentOfAbilityController) => {
            json!({ "kind": "opponentsOf", "player": controller() })
        }
        Some(SpellCasterScope::NotAbilityController | SpellCasterScope::EventPlayer) => {
            return Err(
                cursor.fail("a caster scope representable by the runtime player references")
            );
        }
    };
    cursor.enter("spell-population-cost.lower.spells");
    cursor.require(
        domain_filter_is_representable(&node.spells.predicate),
        "a spell filter preserving Boolean domain identities",
    )?;
    let filter = lower_spell_object_predicate(&node.spells.predicate).unwrap_or(Value::Null);
    let modifier = match &node.adjustment {
        SpellPopulationCostAdjustment::Increase(cost) => {
            cursor.enter("spell-population-cost.lower.increase");
            cost.fixed_runtime_mana_value()
                .map_err(|error| cursor.fail(error.expected()))?;
            let mut modifier = json!({
                "kind": "additionalCastingCost",
                "players": players,
                "where": filter,
                "cost": { "kind": "payMana", "manaCost": cost.as_oracle_cost() },
            });
            // CR 601.2a: the spell's controller is the player casting it.
            if let Some(during) = node.during_caster_turn {
                modifier["duringCasterTurn"] = json!(during);
            }
            // CR 601.2f: one increase per spell the caster cast this turn.
            if node.per_caster_spell_this_turn {
                modifier["perEvent"] = json!({
                    "kind": "countEventsThisTurn",
                    "event": "spellCast",
                    "player": { "kind": "castingPlayer" },
                });
            }
            modifier
        }
        SpellPopulationCostAdjustment::Floor(amount) => {
            cursor.enter("spell-population-cost.lower.floor");
            cursor.require(
                node.during_caster_turn.is_none(),
                "a total-cost floor on every turn",
            )?;
            // The leading gate is the rule's condition, not the legacy
            // `whileSourceUntapped` flag.
            json!({
                "kind": "minimumCastingMana",
                "players": players,
                "where": filter,
                "amount": { "kind": "integer", "value": amount },
                "whileSourceUntapped": false,
            })
        }
    };
    let mut rule = json!({
        "kind": "staticAbility",
        "source": self_ref(),
        "activeWhile": active_while_static_zone(leading.zone_of_function),
        "modifiers": [modifier],
    });
    if let Some(condition) = &leading.condition {
        cursor.enter("spell-population-cost.lower.condition");
        let lowered = lower_condition(condition);
        cursor.require(
            value_kind_is_not(&lowered, "unsupportedCondition"),
            "a leading static condition the shared condition lowering represents",
        )?;
        rule["condition"] = lowered;
    }
    Ok(draft(
        rule,
        &[
            "Read the leading static gates with the shared static-condition reader",
            "Read the spell population with the shared spell-cast query",
            "Read the increase or the total-cost floor and the spell-relative turn clause",
            "Lower one battlefield static cost modifier over the spell population",
        ],
    ))
}

fn value_kind_is_not(value: &Value, kind: &str) -> bool {
    value.get("kind").and_then(Value::as_str) != Some(kind)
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
        AbilityTargetCondition::Attached(_) => {
            Ok(json!({ "kind": "attachedPermanent", "attachment": self_ref() }))
        }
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
