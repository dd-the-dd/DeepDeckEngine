use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// Claims a spell whose body carries the modal container's structural
/// markers (`choose` and a mode bullet, `Spree` and a `+ COST` mode, or a
/// `{P} worth of modes` budget and a `{P} —` mode, CR 700.2i).
/// Once claimed, the header and every mode fail explicitly in their own
/// states; nothing falls back.
pub(in crate::oracle::canonical) fn claims_promoted_effect_sequence_modal_family(
    input: &AbilityInput<'_>,
) -> bool {
    let probe = OracleTokenCursor::new("modal-body-probe", input.tokens);
    modal_body_starts(&probe)
        || spree_body_starts(&probe)
        || tiered_body_starts(&probe)
        || pawprint_body_starts(&probe)
}

/// The Spree container (CR 702.172) is claimed by its keyword and `+ COST`
/// markers before any keyword-line family can read `Spree` alone; the
/// Tiered container (CR 702.183) by its keyword and `• LABEL — COST —`
/// markers before the keyword line can read `Tiered` alone.
pub(in crate::oracle::canonical) fn claims_promoted_spree_family(input: &AbilityInput<'_>) -> bool {
    let probe = OracleTokenCursor::new("spree-body-probe", input.tokens);
    spree_body_starts(&probe) || tiered_body_starts(&probe)
}

pub(in crate::oracle::canonical) fn parse_promoted_effect_sequence_modal(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("modal-effect-program", input.tokens);
    let modal = if spree_body_starts(&cursor) {
        recognize_spree_modal(&mut cursor, input.name_links, input.name_resolution_failure)?
    } else if tiered_body_starts(&cursor) {
        recognize_tiered_modal(&mut cursor, input.name_links, input.name_resolution_failure)?
    } else if pawprint_body_starts(&cursor) {
        recognize_pawprint_modal(&mut cursor, input.name_links, input.name_resolution_failure)?
    } else {
        recognize_effect_sequence_modal(
            &mut cursor,
            input.name_links,
            input.name_resolution_failure,
        )?
    };
    // A spell's modes are chosen as it is cast (CR 601.2b) through the
    // casting declaration: neither a random pick, a pick delegated to an
    // opponent (CR 700.2e: the casting path offers modes to the caster
    // only), nor a per-object mode history has a casting-time runtime.
    cursor.enter("modal.lower.spell-mode-choice");
    cursor.require(
        modal.chooser == ModeChooserNode::Controller && modal.history.is_none(),
        "a spell's modes chosen by its caster without a mode history",
    )?;
    let lowered = lower_effect_sequence_modal(&mut cursor, &modal)?;
    let mut declaration = json!({
        "kind": "castingDeclaration",
        "decisions": lowered.decisions,
    });
    let additional_costs = lower_mode_additional_costs(&modal);
    if !additional_costs.is_empty() {
        declaration["additionalCosts"] = Value::Array(additional_costs);
    }
    Ok(draft(
        json!({
            "kind": "spellAbility",
            "source": self_ref(),
            "declaration": declaration,
            "effects": lowered.effects,
        }),
        &[
            "Recognize the modal header frame and bullet boundaries from tokens",
            "Delegate every printed mode to the shared effect program",
            "Scope only mode-local declarations to their selected mode",
            "Preserve printed mode and effect order during lowering",
        ],
    ))
}

/// CR 702.172a: each Spree mode's cost is an additional cost paid exactly
/// when that mode is chosen; a Tiered mode's cost likewise (CR 702.183a).
/// Bulleted modes carry no cost.
fn lower_mode_additional_costs(modal: &EffectSequenceModalNode) -> Vec<Value> {
    modal
        .mode_costs
        .iter()
        .enumerate()
        .map(|(index, cost)| {
            json!({
                "kind": "conditional",
                "condition": selection("chosenModes", &format!("mode{}", index + 1)),
                "then": [lower_resource_mana_payment(cost)],
            })
        })
        .collect()
}

/// One lowered occurrence of a mode: its selection condition and program.
struct LoweredModeOccurrence {
    selected: Value,
    lowered: LoweredEffectSequence,
}

/// Collects every effect-resolution id (`effect{N}:...`) of a lowered program.
fn collect_effect_resolution_ids(value: &Value, ids: &mut Vec<String>) {
    match value {
        Value::Array(values) => values
            .iter()
            .for_each(|value| collect_effect_resolution_ids(value, ids)),
        Value::Object(object) => object
            .values()
            .for_each(|value| collect_effect_resolution_ids(value, ids)),
        Value::String(id) if is_effect_resolution_id(id) && !ids.contains(id) => {
            ids.push(id.clone());
        }
        _ => {}
    }
}

/// Lowers one mode program under `prefix`: declarations, resolution-cost
/// results and the ids its effects create while resolving (scry and discard
/// choices, bound objects) are local to that occurrence, so two selected
/// modes (or two occurrences of a repeated mode) never share one id.
fn lower_mode_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    mode: &EffectProgramNode,
    prefix: &str,
    selected: Value,
) -> MachineResult<LoweredModeOccurrence> {
    // A mode reads the spell face's X (CR 107.3a); its producer is checked
    // once the card is composed, like any other effect program of the face.
    let mut lowered = lower_effect_program_with_context(
        cursor,
        mode,
        EffectSequenceLoweringContext::ValidateXAfterCardComposition,
    )?;
    let mut ids = lowered
        .decisions
        .iter()
        .filter_map(|decision| decision["id"].as_str())
        .filter(|id| *id != "xValue")
        .chain(
            lowered
                .effects
                .iter()
                .filter(|effect| effect["kind"].as_str() == Some("tryPayCost"))
                .filter_map(|effect| effect["id"].as_str()),
        )
        .map(ToString::to_string)
        .collect::<Vec<String>>();
    for program in [&lowered.decisions, &lowered.effects] {
        for value in program {
            collect_effect_resolution_ids(value, &mut ids);
        }
    }
    let replacements = ids
        .into_iter()
        .map(|id| {
            let scoped = format!("{prefix}:{id}");
            (id, scoped)
        })
        .collect::<Vec<_>>();
    for decision in &mut lowered.decisions {
        let is_shared_x = decision["id"].as_str() == Some("xValue");
        replace_decision_ids(decision, &replacements);
        if is_shared_x {
            if let Some(object) = decision.as_object_mut() {
                object.remove("condition");
            }
        } else {
            decision["condition"] = if let Some(existing) = decision.get("condition") {
                and(vec![selected.clone(), existing.clone()])
            } else {
                selected.clone()
            };
        }
    }
    for effect in &mut lowered.effects {
        replace_decision_ids(effect, &replacements);
    }
    Ok(LoweredModeOccurrence { selected, lowered })
}

/// The maximum of the `chooseModes` declaration: the header's literal, or,
/// with a mode-count upgrade, the shared conditional value evaluated when
/// the modes are chosen (CR 601.2b, 700.2). The condition is the shared
/// condition lowering; a condition it cannot represent fails here.
fn lower_mode_maximum(
    cursor: &mut OracleTokenCursor<'_>,
    modal: &EffectSequenceModalNode,
) -> MachineResult<Value> {
    let base = integer(i64::from(modal.cardinality.maximum));
    let Some(upgrade) = &modal.upgrade else {
        return Ok(base);
    };
    Ok(json!({
        "kind": "conditionalValue",
        "condition": lower_mode_count_condition(cursor, upgrade)?,
        "ifTrue": integer(i64::from(upgrade.maximum)),
        "ifFalse": base,
    }))
}

/// The upgrade's condition, lowered by the shared condition lowering.
fn lower_mode_count_condition(
    cursor: &mut OracleTokenCursor<'_>,
    upgrade: &ModeCountUpgradeNode,
) -> MachineResult<Value> {
    let condition = lower_condition(&upgrade.condition);
    if condition["kind"].as_str() == Some("unsupportedCondition") {
        cursor.enter("modal.lower.mode-count-condition");
        return Err(cursor.fail(
            "a mode-count condition the shared condition lowering represents without bindings",
        ));
    }
    Ok(condition)
}

/// The minimum of the `chooseModes` declaration: the header's literal, or,
/// with an instructed upgrade (`choose both instead`), the same conditional
/// value as the maximum (CR 700.2): the condition raises both bounds.
fn lower_mode_minimum(
    cursor: &mut OracleTokenCursor<'_>,
    modal: &EffectSequenceModalNode,
) -> MachineResult<Value> {
    let base = integer(i64::from(modal.cardinality.minimum));
    match &modal.upgrade {
        Some(upgrade) if upgrade.minimum != modal.cardinality.minimum => Ok(json!({
            "kind": "conditionalValue",
            "condition": lower_mode_count_condition(cursor, upgrade)?,
            "ifTrue": integer(i64::from(upgrade.minimum)),
            "ifFalse": base,
        })),
        _ => Ok(json!(modal.cardinality.minimum)),
    }
}

/// The mode-choice attributes of a `chooseModes` declaration: who picks
/// (`chooser`: the game at random, CR 700.2) and which modes this ability of
/// its source object already chose (`history`, read by the engine from its
/// record of earlier choices of the same ability of the same object).
fn apply_mode_choice_attributes(decision: &mut Value, modal: &EffectSequenceModalNode) {
    match modal.chooser {
        ModeChooserNode::Controller => {}
        ModeChooserNode::Random => decision["chooser"] = json!({ "kind": "random" }),
        // CR 700.2e: the controller names an opponent, who picks the modes.
        ModeChooserNode::Opponent => decision["chooser"] = json!({ "kind": "anOpponent" }),
    }
    if let Some(history) = modal.history {
        decision["history"] = json!({
            "scope": match history {
                ModeHistoryNode::SourceObject => "sourceObject",
                ModeHistoryNode::SourceObjectThisTurn => "sourceObjectThisTurn",
            },
        });
    }
}

/// `the chosen modes contain this mode at least N times` (CR 700.2d).
fn selected_at_least(mode_id: &str, occurrences: u32) -> Value {
    json!({
        "kind": "selectionCountAtLeast",
        "selection": { "kind": "decisionResult", "decisionId": "chosenModes" },
        "value": mode_id,
        "minimum": integer(i64::from(occurrences)),
    })
}

/// `Each mode must target a different player.` (CR 115.3): each mode's player
/// slot names the player slots of the earlier modes in `distinctFrom`. A mode
/// that is not chosen declares no target, so only chosen modes are compared.
/// Every mode must declare exactly one required player target and no other;
/// anything else would leave the relation partly unread.
fn relate_distinct_mode_players(
    cursor: &mut OracleTokenCursor<'_>,
    occurrences: &mut [LoweredModeOccurrence],
) -> MachineResult<()> {
    cursor.enter("modal.lower.distinct-players");
    let mut earlier = Vec::<Value>::new();
    for occurrence in occurrences {
        let mut slots = occurrence
            .lowered
            .decisions
            .iter_mut()
            .filter(|decision| decision["kind"].as_str() == Some("chooseTargets"));
        let slot = match (slots.next(), slots.next()) {
            (Some(slot), None)
                if slot["candidates"]["kind"].as_str() == Some("players")
                    && slot["minimum"].as_u64() == Some(1)
                    && slot["maximum"].as_u64() == Some(1) =>
            {
                slot
            }
            _ => return Err(cursor.fail("exactly one player target in each mode")),
        };
        let id = slot["id"].clone();
        if !earlier.is_empty() {
            slot["distinctFrom"] = Value::Array(earlier.clone());
        }
        earlier.push(id);
    }
    Ok(())
}

/// Shared modal lowering (CR 700.2): one `chooseModes` declaration, each mode's
/// own declarations scoped to its selection, and one conditional per mode.
/// A repeatable mode (CR 700.2d) is lowered once per possible occurrence, in
/// printed order, each with its own declarations. Spells and triggered
/// abilities (modes chosen as the trigger is put on the stack, CR 700.2b)
/// reuse it unchanged.
pub(in crate::oracle::canonical) fn lower_effect_sequence_modal(
    cursor: &mut OracleTokenCursor<'_>,
    modal: &EffectSequenceModalNode,
) -> MachineResult<LoweredEffectSequence> {
    // CR 700.2: `choose up to N` / `any number` allow zero modes; the
    // runtime declaration enumerates the empty selection, under which no
    // mode's conditional runs and no mode declares its targets.
    cursor.enter("modal.lower.cardinality");
    cursor.require(
        modal.cardinality.maximum >= 1,
        "a mode count whose maximum is at least one",
    )?;
    let mode_ids = (1..=modal.modes.len())
        .map(|index| format!("mode{index}"))
        .collect::<Vec<_>>();
    let mut occurrences = Vec::new();
    for (index, (mode, mode_id)) in modal.modes.iter().zip(&mode_ids).enumerate() {
        if modal.cardinality.allow_repeated {
            // A pawprint mode occurs at most as often as its symbols fit
            // the budget (CR 700.2i).
            let occurrences_bound = match &modal.pawprint {
                Some(pawprint) => pawprint
                    .weights
                    .get(index)
                    .filter(|weight| **weight > 0)
                    .map_or(0, |weight| pawprint.budget / weight)
                    .min(modal.cardinality.maximum),
                None => modal.cardinality.maximum,
            };
            for occurrence in 1..=occurrences_bound {
                occurrences.push(lower_mode_occurrence(
                    cursor,
                    mode,
                    &format!("{mode_id}#{occurrence}"),
                    selected_at_least(mode_id, occurrence),
                )?);
            }
        } else {
            occurrences.push(lower_mode_occurrence(
                cursor,
                mode,
                mode_id,
                selection("chosenModes", mode_id),
            )?);
        }
    }

    let mut modes_decision = json!({
        "id": "chosenModes",
        "kind": "chooseModes",
        "minimum": lower_mode_minimum(cursor, modal)?,
        "maximum": lower_mode_maximum(cursor, modal)?,
        "options": mode_ids,
        "allowRepeated": modal.cardinality.allow_repeated,
    });
    apply_mode_choice_attributes(&mut modes_decision, modal);
    if let Some(pawprint) = &modal.pawprint {
        // CR 700.2i: the chosen modes' pawprint symbols total at most the
        // budget; each option weighs its printed symbols.
        cursor.enter("modal.lower.pawprint-budget");
        cursor.require(
            pawprint.weights.len() == modal.modes.len()
                && pawprint.weights.iter().all(|weight| *weight >= 1),
            "one positive pawprint weight per printed mode",
        )?;
        modes_decision["optionWeights"] = json!(pawprint.weights);
        modes_decision["maximumWeight"] = json!(pawprint.budget);
    }
    if modal.cardinality.distinct_players {
        relate_distinct_mode_players(cursor, &mut occurrences)?;
    }
    let mut decisions = vec![modes_decision];
    let mut effects = Vec::with_capacity(occurrences.len());
    for LoweredModeOccurrence { selected, lowered } in occurrences {
        decisions.extend(lowered.decisions);
        effects.push(json!({
            "kind": "conditional",
            "condition": selected,
            "then": lowered.effects,
        }));
    }
    // A shared X is declared once, whichever mode reads it. A mode that only
    // reads X declares nothing: the face's producer is checked after card
    // composition (an explicit declaration here would manufacture one).
    let mut seen_x = false;
    decisions.retain(|decision| {
        if decision["id"].as_str() != Some("xValue") {
            return true;
        }
        !std::mem::replace(&mut seen_x, true)
    });
    Ok(LoweredEffectSequence { effects, decisions })
}

#[cfg(test)]
#[path = "modal_spell_tests.rs"]
mod tests;
