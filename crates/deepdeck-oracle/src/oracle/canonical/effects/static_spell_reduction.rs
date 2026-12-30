use super::super::*;
use crate::oracle::{card_structure::static_ability_source_face, syntax::AbilityInput};

pub(in crate::oracle::canonical) enum StaticSpellReductionParseAttempt {
    NotClaimed,
    Parsed(CanonicalRuleDraft),
    Failed(MachineFailure),
}

pub(in crate::oracle::canonical) fn try_parse_promoted_static_spell_reduction(
    input: &AbilityInput<'_>,
) -> StaticSpellReductionParseAttempt {
    // A permanent's or a command-zone face's static ability (CR 113.6,
    // 902.6): the same gate as the reduction's own source-zone check.
    if !static_ability_source_face(input.face_type_line) {
        return StaticSpellReductionParseAttempt::NotClaimed;
    }
    let attachment = source_attachment_role(input.face_type_line);
    let mut cursor = OracleTokenCursor::new("static-spell-reduction", input.tokens);
    match with_attached_source(
        &mut cursor,
        attachment,
        try_recognize_casting_cost_reduction,
    ) {
        CastingReductionReadAttempt::NotClaimed => {
            // The increase and floor directions of the same frame over a
            // spell population (`Each spell costs {3} more ...`).
            match try_parse_spell_population_cost_frame(input) {
                SpellPopulationCostParseAttempt::Parsed(draft) => {
                    return StaticSpellReductionParseAttempt::Parsed(draft);
                }
                SpellPopulationCostParseAttempt::Failed(failure) => {
                    return StaticSpellReductionParseAttempt::Failed(failure);
                }
                SpellPopulationCostParseAttempt::NotClaimed => {}
            }
            // The activated-ability subject of the same cost-adjustment frame.
            let mut cursor = OracleTokenCursor::new("static-activation-cost", input.tokens);
            match with_attached_source(&mut cursor, attachment, |cursor| {
                try_recognize_activation_cost_modification(
                    cursor,
                    input.name_links,
                    input.name_resolution_failure,
                )
            }) {
                ActivationCostModificationAttempt::NotClaimed => {
                    StaticSpellReductionParseAttempt::NotClaimed
                }
                ActivationCostModificationAttempt::FailedCommitted(failure) => {
                    StaticSpellReductionParseAttempt::Failed(failure)
                }
                ActivationCostModificationAttempt::Parsed(node) => {
                    match lower_activation_cost_modification(&mut cursor, node) {
                        Ok(draft) => StaticSpellReductionParseAttempt::Parsed(draft),
                        Err(failure) => StaticSpellReductionParseAttempt::Failed(failure),
                    }
                }
            }
        }
        CastingReductionReadAttempt::FailedCommitted(failure) => {
            StaticSpellReductionParseAttempt::Failed(failure)
        }
        CastingReductionReadAttempt::Parsed(node) => {
            // Every spell-population subject (a spell set, one ordinal
            // spell of the caster's turn, spells that target an object) is
            // a static modifier of this permanent; `this spell` is not.
            if matches!(&node.subject, CastingReductionSubject::CurrentSpell) {
                return StaticSpellReductionParseAttempt::NotClaimed;
            }
            match lower_casting_cost_reduction(input, &mut cursor, node) {
                Ok(draft) => StaticSpellReductionParseAttempt::Parsed(draft),
                Err(failure) => StaticSpellReductionParseAttempt::Failed(failure),
            }
        }
    }
}

pub(in crate::oracle::canonical) fn parse_promoted_static_spell_reduction(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("static-spell-reduction", input.tokens);
    let node = recognize_static_spell_reduction(&mut cursor)?;
    lower_casting_cost_reduction(input, &mut cursor, node)
}

/// The ability classes whose activation cost the runtime determines through
/// the shared activation cost adjustment (CR 602.2b): equip, cycling,
/// loyalty and the keyword-ability classes of activated rules.
const RUNTIME_ACTIVATION_CLASSES: [&str; 7] = [
    "equip", "cycling", "loyalty", "boast", "powerUp", "exhaust", "forecast",
];

/// `ABILITIES cost DELTA less|more to activate` (CR 602.2b, 601.2f): one
/// `modifyActivationCost` modifier whose ability population keeps each
/// independent part (class, activators, sources, targeted object) and whose
/// delta is applied after the ability's own cost and before the floor.
fn lower_activation_cost_modification(
    cursor: &mut OracleTokenCursor<'_>,
    node: ActivationCostModificationNode,
) -> MachineResult<CanonicalRuleDraft> {
    let ActivationCostModificationNode {
        abilities,
        delta,
        condition,
        minimum_one_mana,
    } = node;
    let population = lower_activation_population(cursor, &abilities)?;
    let mut modifier = json!({
        "kind": "modifyActivationCost",
        "abilities": population,
    });
    match &delta {
        ActivationCostDeltaNode::Reduce(amount) => {
            modifier["reduceGeneric"] = json!(amount);
        }
        ActivationCostDeltaNode::Increase(cost) => {
            cursor.enter("activation-cost.lower.increase");
            cost.fixed_runtime_mana_value()
                .map_err(|error| cursor.fail(error.expected()))?;
            modifier["addManaCost"] = json!(cost.as_oracle_cost());
        }
    }
    if minimum_one_mana {
        modifier["minimumOneMana"] = json!(true);
    }
    if let Some(condition) = &condition {
        let CostAdjustmentCondition::Sentence(condition) = condition else {
            return Err(cursor.fail("a sentence condition for an activation cost modification"));
        };
        cursor.enter("activation-cost.lower.condition");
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
    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [modifier],
        }),
        &[
            "Read the activated-ability population: class, activators, sources and targeted object",
            "Read the shared mana delta and its direction",
            "Apply the delta after the ability's cost and before the one-mana floor (CR 602.2b, 601.2f)",
        ],
    ))
}

/// The activated-ability population of a static modifier: class,
/// activators, sources and targeted object, each lowered independently.
/// Mana abilities are never part of it (they are activated while paying).
pub(in crate::oracle::canonical) fn lower_activation_population(
    cursor: &mut OracleTokenCursor<'_>,
    abilities: &ActivatedAbilityPopulationNode,
) -> MachineResult<Value> {
    cursor.enter("activation-cost.lower.class");
    if let Some(class) = abilities.class {
        cursor.require(
            RUNTIME_ACTIVATION_CLASSES.contains(&class),
            "an ability class whose activation cost the runtime determines (equip, cycling, loyalty, boast, power-up, exhaust, forecast)",
        )?;
    }
    cursor.enter("activation-cost.lower.mana-abilities");
    cursor.require(
        abilities.excludes_mana_abilities,
        "a population without mana abilities: mana abilities are activated while paying and keep their printed costs in the runtime",
    )?;
    let mut population = json!({ "excludesManaAbilities": true });
    if let Some(class) = abilities.class {
        population["class"] = json!(class);
    }
    if let Some(activators) = abilities.activators {
        population["activators"] = match activators {
            AbilityActivatorScope::Controller => controller(),
            AbilityActivatorScope::Opponents => {
                json!({ "kind": "opponentsOf", "player": controller() })
            }
        };
    }
    if let Some(sources) = &abilities.sources {
        cursor.enter("activation-cost.lower.sources");
        population["sources"] = lower_static_permanent_query(cursor, sources)?;
    }
    if let Some(predicate) = abilities.sources_named {
        cursor.enter("activation-cost.lower.named-sources");
        cursor.require(
            predicate.binding == ChoiceBinding::CardName,
            "the stored card-name choice",
        )?;
        population["sourceWhere"] = json!({
            "kind": "nameEquals",
            "value": {
                "kind": "storedDecision",
                "object": self_ref(),
                "decisionId": lower_choice_binding(predicate.binding),
            },
        });
    }
    if let Some(target) = &abilities.target {
        cursor.enter("activation-cost.lower.target");
        population["target"] = lower_spell_target(cursor, target)?;
    }
    Ok(population)
}

/// `you may activate ABILITIES any time you could cast an instant|twice
/// each turn rather than only once` (CR 602.5d, 606.3): the shared
/// population, or the source's own abilities, and the allowance the runtime
/// reads where the class's timing or once-each-turn limit is checked.
pub(in crate::oracle::canonical) fn lower_activation_allowance(
    cursor: &mut OracleTokenCursor<'_>,
    abilities: &ActivatedAbilityPopulationNode,
    own_source: bool,
    allowance: ActivationAllowanceNode,
) -> MachineResult<Value> {
    let mut population = lower_activation_population(cursor, abilities)?;
    if own_source {
        population["sources"] = self_ref();
    }
    cursor.enter("permission.activation-allowance.capability");
    Ok(match allowance {
        ActivationAllowanceNode::InstantTiming => {
            cursor.require(
                matches!(abilities.class, Some("equip" | "loyalty")),
                "instant timing for equip or loyalty abilities, the classes with sorcery timing",
            )?;
            json!({"kind":"activateAsThoughInstant", "abilities":population})
        }
        ActivationAllowanceNode::AdditionalUsesEachTurn(amount) => {
            cursor.require(
                abilities.class == Some("loyalty"),
                "more uses of the once-each-turn limit of loyalty abilities",
            )?;
            json!({"kind":"additionalActivationsEachTurn", "abilities":population,
                "amount":amount})
        }
    })
}

/// `A spell cast [by an opponent] this way costs MANA more to cast`: the
/// increase each spell cast through one cast frame carries (CR 601.2f),
/// with the casters it applies to (`any`, or `opponents` of the frame's
/// controller). The engine adds it with the spell's other increases.
pub(in crate::oracle::canonical) fn lower_cast_cost_increase(
    cursor: &mut OracleTokenCursor<'_>,
    node: &CastCostIncreaseNode,
) -> MachineResult<Value> {
    cursor.enter("lower.card-action.cast.cost-increase");
    node.increase
        .fixed_runtime_mana_value()
        .map_err(|error| cursor.fail(error.expected()))?;
    let casters = if node.opponents_only {
        "opponents"
    } else {
        "any"
    };
    Ok(json!({
        "manaCost": node.increase.as_oracle_cost(),
        "casters": casters,
    }))
}

#[cfg(test)]
#[path = "static_spell_reduction_tests.rs"]
mod tests;
