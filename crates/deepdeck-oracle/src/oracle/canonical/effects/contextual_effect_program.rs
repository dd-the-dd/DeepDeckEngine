use super::super::*;
use crate::oracle::characteristic_vocabulary::{AcceptedForms, CardType, lookup_card_type};
use crate::oracle::syntax::{
    AbilityInput, classify_promoted_ability_from_tokens, root_activation_effect_start,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EffectProgramContext {
    Spell,
    Activated,
    Mana,
}

pub(in crate::oracle::canonical) enum EffectProgramParseAttempt {
    Parsed(CanonicalRuleDraft),
    Unpromoted(MachineFailure),
    Failed(MachineFailure),
    FailedSupport(MachineFailure),
    NotApplicable,
}

pub(in crate::oracle::canonical) fn spell_face(type_line: &str) -> bool {
    type_line
        .split('\u{2014}')
        .next()
        .unwrap_or(type_line)
        .split(|character: char| !character.is_alphabetic())
        .filter(|word| !word.is_empty())
        .any(|word| {
            matches!(
                lookup_card_type(word, AcceptedForms::SingularOnly),
                Some(CardType::Instant | CardType::Sorcery)
            )
        })
}

/// A root replacement event is a different envelope from an imperative
/// program. `if` alone is not a discriminator: ordinary conditional effects
/// remain available to their shared child. Quotes and reminders own their text.
fn root_replacement_event(input: &AbilityInput<'_>) -> bool {
    if !input
        .tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("if"))
    {
        return false;
    }
    let mut quoted = false;
    let mut parentheses = 0_usize;
    let mut before_separator = true;
    let mut would = false;
    let mut instead = false;
    for token in input.tokens {
        match token.raw.as_str() {
            "\"" => quoted = !quoted,
            "(" if !quoted => parentheses += 1,
            ")" if !quoted => parentheses = parentheses.saturating_sub(1),
            _ if !quoted && parentheses == 0 => {
                if token.raw == "." {
                    break;
                }
                if token.raw == "," {
                    before_separator = false;
                }
                would |= before_separator && token.raw.eq_ignore_ascii_case("would");
                instead |= token.raw.eq_ignore_ascii_case("instead");
            }
            _ => {}
        }
    }
    would && instead
}

fn admit_context(input: &AbilityInput<'_>) -> Option<EffectProgramContext> {
    if claims_promoted_loyalty_ability_family(input)
        || matches!(
            classify_promoted_ability_from_tokens(input),
            Some("triggeredAbility" | "replacementEffect")
        )
        || root_replacement_event(input)
    {
        return None;
    }
    if root_activation_effect_start(input).is_some() {
        Some(EffectProgramContext::Activated)
    } else if spell_face(input.face_type_line) {
        Some(EffectProgramContext::Spell)
    } else {
        None
    }
}

fn effects_move_source_from_graveyard(sequence: &EffectSequenceNode) -> bool {
    effects_move_source_from(sequence, SourceZone::Graveyard)
}

/// An effect moves the ability's source card out of `zone` (`put this card
/// from your hand onto the battlefield`): the ability is activated there.
fn effects_move_source_from(sequence: &EffectSequenceNode, zone: SourceZone) -> bool {
    sequence.effects.iter().any(|effect| match effect {
        LocalEffectNode::MoveSource(movement) => {
            movement.from == zone && !movement.origin_presupposed
        }
        LocalEffectNode::OptionalSequence(body) => effects_move_source_from(body, zone),
        _ => false,
    })
}

/// An effect moves the ability's source card out of a zone it does not
/// write (`return this card to your hand`): the zone must be proved by
/// something else, here the activation costs.
fn effects_presuppose_source_zone(sequence: &EffectSequenceNode, zone: SourceZone) -> bool {
    sequence.effects.iter().any(|effect| match effect {
        LocalEffectNode::MoveSource(movement) => {
            movement.from == zone && movement.origin_presupposed
        }
        LocalEffectNode::OptionalSequence(body) => effects_presuppose_source_zone(body, zone),
        _ => false,
    })
}

fn activation_zone_from_costs(
    cursor: &mut OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
    effects: &EffectSequenceNode,
) -> MachineResult<Option<&'static str>> {
    let requirements = costs.source_zone_requirements();
    let needs_hand = requirements.hand || effects_move_source_from(effects, SourceZone::Hand);
    let needs_battlefield = requirements.battlefield;
    // An effect that moves the source out of the graveyard can only resolve
    // for an ability activated there, exactly like an exile-self cost.
    let needs_graveyard = requirements.graveyard || effects_move_source_from_graveyard(effects);
    cursor.enter("program.activation.source-zone-conflict");
    cursor.require(
        !(needs_hand && needs_battlefield) && !(needs_graveyard && (needs_hand || needs_battlefield)),
        "one coherent source zone: discard-self costs require hand, exile-self costs require graveyard, while tap-self and sacrifice-self costs require battlefield",
    )?;
    // `{4}{G}: Return this card to your hand.`: an unwritten origin proves
    // no activation zone; without a cost or a written origin proving the
    // graveyard, where the ability is activated is unknown.
    cursor.enter("program.activation.source-zone-unproved");
    cursor.require(
        needs_graveyard || !effects_presuppose_source_zone(effects, SourceZone::Graveyard),
        "an activation zone proved by a cost or a written origin (`from your graveyard`) for a source moved from an unwritten zone",
    )?;
    Ok(if needs_hand {
        Some("hand")
    } else if needs_graveyard {
        Some("graveyard")
    } else {
        None
    })
}

/// Context chooses when this program executes. The shared children choose
/// which actions it contains: no first-verb allowlist or combined-effect leaf.
/// Costs and body are each consumed once, then one shared lowering pass emits
/// independent primitive actions and declaration bindings.
pub(in crate::oracle::canonical) fn try_parse_contextual_effect_program(
    input: &AbilityInput<'_>,
) -> EffectProgramParseAttempt {
    let Some(context) = admit_context(input) else {
        return EffectProgramParseAttempt::NotApplicable;
    };
    let mut cursor = OracleTokenCursor::new("contextual-effect-program", input.tokens);
    // The resolved source names are readable in every part of the ability.
    cursor.replace_source_names(Some(input.name_links.into()));
    // Activation X belongs to this activation. Never borrow the source's
    // retained casting X from a trigger-only recognition context.
    let recognition_context = EffectRecognitionContext::default()
        .with_zone_change_domains(ZoneChangeDomains::SpellOrBattlefield)
        .with_sentence_conditionals()
        .with_unless_frames();
    let mut restrictions = ActivationRestrictionsNode::default();
    let mut reduction = None;
    let (costs, effects, annotation) = match context {
        EffectProgramContext::Activated => {
            match try_recognize_activated_modal_with_cost_context(
                &mut cursor,
                input.name_links,
                input.name_resolution_failure,
                &recognition_context,
                |costs, base| activation_body_context(input.face_type_line, costs, base),
            ) {
                ActivatedModalParseAttempt::NotClaimed => {}
                ActivatedModalParseAttempt::Parsed(node) => {
                    return lower_activated_modal_program(&mut cursor, node);
                }
                ActivatedModalParseAttempt::FailedCommitted(failure) => {
                    return EffectProgramParseAttempt::Failed(failure);
                }
            }
            let checkpoint = cursor.checkpoint();
            let sequence_failure = match try_recognize_activated_effect_sequence_with_cost_context(
                &mut cursor,
                input.name_links,
                input.name_resolution_failure,
                &recognition_context,
                |costs, base| activation_body_context(input.face_type_line, costs, base),
            ) {
                ActivatedEffectSequenceParseAttempt::Parsed(program) => {
                    return finish_contextual_effect_program(
                        &mut cursor,
                        context,
                        Some(program.costs),
                        EffectProgramNode::Sequence(program.effects),
                        program.timing_annotation,
                        program.reduction,
                        program.restrictions,
                    );
                }
                ActivatedEffectSequenceParseAttempt::UnsupportedSupportLimit(failure) => {
                    EffectProgramParseAttempt::Unpromoted(failure)
                }
                ActivatedEffectSequenceParseAttempt::FailedCommitted(failure) => {
                    EffectProgramParseAttempt::Failed(failure)
                }
            };
            // A body the one sequence declined may need the shared program
            // reader (`{T}: Add {U}. If you played a land this turn, add {B}
            // instead.`); the program envelope claims it only then.
            cursor.rollback(checkpoint);
            match cursor.attempt(|attempt| {
                recognize_activated_effect_program_with_cost_context(
                    attempt,
                    input.name_links,
                    input.name_resolution_failure,
                    &recognition_context,
                    |costs, base| activation_body_context(input.face_type_line, costs, base),
                )
            }) {
                Ok((costs, program, trailer)) => {
                    restrictions = trailer.restrictions;
                    reduction = trailer.reduction;
                    (Some(costs), program, trailer.timing_annotation)
                }
                Err(program_failure) => {
                    return match sequence_failure {
                        EffectProgramParseAttempt::Failed(failure)
                            if program_failure.token_index > failure.token_index =>
                        {
                            EffectProgramParseAttempt::Failed(program_failure)
                        }
                        sequence_failure => sequence_failure,
                    };
                }
            }
        }
        EffectProgramContext::Spell => {
            match recognize_imperative_program_body(&mut cursor, input, &recognition_context) {
                Ok(program) => (None, program, None),
                Err(attempt) => return attempt,
            }
        }
        EffectProgramContext::Mana => unreachable!("mana context is derived from typed effects"),
    };
    finish_contextual_effect_program(
        &mut cursor,
        context,
        costs,
        effects,
        annotation,
        reduction,
        restrictions,
    )
}

/// Lowers a recognized body with its activation metadata.
fn finish_contextual_effect_program(
    cursor: &mut OracleTokenCursor<'_>,
    context: EffectProgramContext,
    costs: Option<ActivationCostSequenceNode>,
    effects: EffectProgramNode,
    annotation: Option<ActivationTimingAnnotation>,
    reduction: Option<ActivationCostReductionNode>,
    restrictions: ActivationRestrictionsNode,
) -> EffectProgramParseAttempt {
    let outcome = lower_contextual_effect_program_with_annotation(
        cursor, context, costs, effects, annotation,
    );
    let outcome = apply_activation_cost_reduction(cursor, outcome, reduction);
    let outcome = refuse_indefinite_grant_to_the_spell(cursor, context, outcome);
    let outcome = prove_presupposed_source_origin(cursor, context, outcome);
    apply_activation_restrictions(cursor, outcome, restrictions)
}

/// `return this card to your hand` presupposes its origin (CR 113.6k). An
/// activated ability proved it before lowering (`activation_zone_from_costs`
/// requires a graveyard cost or written origin). A resolving spell is on
/// the stack, never in its owner's graveyard, so the move is refused.
fn prove_presupposed_source_origin(
    cursor: &mut OracleTokenCursor<'_>,
    context: EffectProgramContext,
    outcome: EffectProgramParseAttempt,
) -> EffectProgramParseAttempt {
    match outcome {
        EffectProgramParseAttempt::Parsed(draft)
            if context == EffectProgramContext::Spell
                && holds_presupposed_source_origin(&draft.rule) =>
        {
            cursor.enter("program.spell.source-zone-unproved");
            EffectProgramParseAttempt::Failed(cursor.fail(
                "a written origin for this card; a resolving spell is on the stack, not in a graveyard",
            ))
        }
        EffectProgramParseAttempt::Parsed(mut draft) => {
            strip_presupposed_source_origin(&mut draft.rule);
            for (_, value) in &mut draft.construction {
                strip_presupposed_source_origin(value);
            }
            EffectProgramParseAttempt::Parsed(draft)
        }
        outcome => outcome,
    }
}

/// A modal activated ability (CR 700.2, 602.2b): the shared activation-cost
/// lowering, then the shared modal lowering whose `chooseModes` decision is
/// declared with the ability's other choices as it is put on the stack.
/// Every mode and the costs agree on one activation zone. A mode that adds
/// mana is refused: whether such an ability is a mana ability (CR 605.1a)
/// is not decided here.
fn lower_activated_modal_program(
    cursor: &mut OracleTokenCursor<'_>,
    node: ActivatedModalNode,
) -> EffectProgramParseAttempt {
    let ActivatedModalNode {
        costs,
        modal,
        restrictions,
    } = node;
    let mut activation_zone = None;
    for (index, step) in modal
        .modes
        .iter()
        .flat_map(EffectProgramNode::steps)
        .enumerate()
    {
        let zone = match activation_zone_from_costs(cursor, &costs, step.inner_sequence()) {
            Ok(zone) => zone,
            Err(failure) => return EffectProgramParseAttempt::FailedSupport(failure),
        };
        if index == 0 {
            activation_zone = zone;
        } else if zone != activation_zone {
            cursor.enter("activation.modal.source-zone");
            return EffectProgramParseAttempt::FailedSupport(
                cursor.fail("one activation zone shared by every mode"),
            );
        }
    }
    let lowered = match lower_effect_sequence_modal(cursor, &modal) {
        Ok(lowered) => lowered,
        Err(failure) => return EffectProgramParseAttempt::Failed(failure),
    };
    fn adds_mana(value: &Value) -> bool {
        match value {
            Value::Array(values) => values.iter().any(adds_mana),
            Value::Object(object) => {
                object.get("kind").and_then(Value::as_str) == Some("addMana")
                    || object.values().any(adds_mana)
            }
            _ => false,
        }
    }
    if lowered.effects.iter().any(adds_mana) {
        cursor.enter("activation.modal.mana-mode");
        return EffectProgramParseAttempt::FailedSupport(
            cursor.fail("modes without mana production (CR 605.1a is not decided for modes)"),
        );
    }
    let lowered_costs = match lower_activation_cost_list(cursor, &costs.costs) {
        Ok(lowered_costs) => lowered_costs,
        Err(failure) => return EffectProgramParseAttempt::FailedSupport(failure),
    };
    let mut decisions = lower_activation_cost_decisions(&costs);
    decisions.extend(lowered.decisions);
    let mut rule = json!({
        "kind": "activatedAbility",
        "source": self_ref(),
        "costs": lowered_costs,
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": decisions,
        },
        "effects": lowered.effects,
    });
    if let Some(zone) = activation_zone {
        rule["activationZone"] = json!(zone);
    }
    let outcome = EffectProgramParseAttempt::Parsed(draft(
        rule,
        &[
            "Consume the shared activation costs once",
            "Read the modal header, its owned restriction sentence and bullet boundaries",
            "Delegate every printed mode to the shared effect program",
            "Declare the chosen modes with the ability's other choices (CR 602.2b)",
        ],
    ));
    apply_activation_restrictions(cursor, outcome, restrictions)
}

/// A spell is not a battlefield permanent: an indefinite keyword grant to the
/// spell itself (CR 611.2a, `this spell gains ...` with no duration) would
/// write nowhere, so it stays explicitly unsupported.
fn refuse_indefinite_grant_to_the_spell(
    cursor: &mut OracleTokenCursor<'_>,
    context: EffectProgramContext,
    outcome: EffectProgramParseAttempt,
) -> EffectProgramParseAttempt {
    fn grants_to_source(value: &Value) -> bool {
        match value {
            Value::Array(values) => values.iter().any(grants_to_source),
            Value::Object(object) => {
                (object.get("kind").and_then(Value::as_str) == Some("grantKeyword")
                    && object
                        .get("duration")
                        .and_then(|duration| duration["kind"].as_str())
                        == Some("permanent")
                    && matches!(
                        object
                            .get("object")
                            .and_then(|object| object["kind"].as_str()),
                        Some("self" | "abilitySource")
                    ))
                    || object.values().any(grants_to_source)
            }
            _ => false,
        }
    }
    match outcome {
        EffectProgramParseAttempt::Parsed(draft)
            if context == EffectProgramContext::Spell && grants_to_source(&draft.rule) =>
        {
            cursor.enter("lower.keyword-grant.indefinite-spell");
            EffectProgramParseAttempt::FailedSupport(
                cursor.fail("an indefinite grant to a battlefield permanent, not to this spell"),
            )
        }
        outcome => outcome,
    }
}

/// A generic activation-cost reduction is metadata of the activated ability
/// (CR 601.2f via 602.2b); a mana ability keeps no reduction slot.
fn apply_activation_cost_reduction(
    cursor: &mut OracleTokenCursor<'_>,
    outcome: EffectProgramParseAttempt,
    reduction: Option<ActivationCostReductionNode>,
) -> EffectProgramParseAttempt {
    let Some(reduction) = reduction else {
        return outcome;
    };
    let EffectProgramParseAttempt::Parsed(mut draft) = outcome else {
        return outcome;
    };
    cursor.enter("activation.reduction.owner");
    if draft.rule["kind"] != "activatedAbility" {
        return EffectProgramParseAttempt::FailedSupport(
            cursor.fail("an activated ability (not a mana ability) owning the cost reduction"),
        );
    }
    if let Err(failure) = install_activation_cost_reduction(cursor, &mut draft.rule, &reduction) {
        return EffectProgramParseAttempt::FailedSupport(failure);
    }
    draft
        .operations
        .push("Attach the activation cost reduction".to_string());
    EffectProgramParseAttempt::Parsed(draft)
}

/// Installs the activation cost reduction on its activated rule (CR 601.2f
/// via 602.2b). An unconditional amount is the rule's `manaCostReduction`;
/// a conditional one is a `reduceManaCost` activation cost modifier whose
/// `condition` is read for the activating player, or whose
/// `targetCondition` is matched against the ability's one target slot
/// (chosen before the cost is determined, CR 601.2c).
pub(in crate::oracle::canonical) fn install_activation_cost_reduction(
    cursor: &mut OracleTokenCursor<'_>,
    rule: &mut Value,
    reduction: &ActivationCostReductionNode,
) -> MachineResult<()> {
    cursor.enter("activation.reduction.amount");
    let amount = match &reduction.amount {
        ActivationReductionAmount::PerControlledPermanent { generic, selector } => {
            let count = json!({
                "kind": "countPermanents",
                "player": controller(),
                "where": lower_permanent_object_predicate(selector),
            });
            if *generic == 1 {
                count
            } else {
                json!({ "kind": "multiply", "left": count, "right": integer(*generic) })
            }
        }
        ActivationReductionAmount::Expression(expression) => cursor.require_value(
            lower_numeric_expression(expression),
            "a reduction amount the shared numeric lowering represents",
        )?,
    };
    let Some(condition) = &reduction.condition else {
        rule["manaCostReduction"] = amount;
        return Ok(());
    };
    let mut modifier = json!({ "kind": "reduceManaCost", "amount": amount });
    match condition {
        CostAdjustmentCondition::Sentence(condition) => {
            cursor.enter("activation.reduction.condition");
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
        CostAdjustmentCondition::Targets(query) => {
            cursor.enter("activation.reduction.target-condition");
            let slots = rule["declaration"]["decisions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|decision| decision["kind"] == "chooseTargets")
                .filter_map(|decision| decision["id"].as_str())
                .collect::<Vec<_>>();
            let [slot] = slots.as_slice() else {
                return Err(cursor.fail("exactly one target slot of the ability for `it targets`"));
            };
            let filter = lower_permanent_object_predicate(&query.predicate);
            cursor.require(
                !filter.is_null(),
                "a lowerable permanent predicate for the targeted object",
            )?;
            modifier["targetCondition"] = json!({ "decisionId": slot, "where": filter });
        }
        // The activated ability's target condition reads one permanent
        // filter; another target domain has no activation-cost reader.
        CostAdjustmentCondition::TargetsSelector(_) => {
            cursor.enter("activation.reduction.target-condition");
            return Err(cursor
                .fail("a controller-free permanent predicate for the ability's targeted object"));
        }
    }
    let mut modifiers = rule
        .get("activationCostModifiers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    modifiers.push(modifier);
    rule["activationCostModifiers"] = json!(modifiers);
    Ok(())
}

/// The costless imperative body shared by spell abilities and other parents
/// whose resolution is an ordinary instruction program (CR 608.2). A program
/// operator either opens the body or opens a later sentence; otherwise the
/// shared sequence keeps its diagnostic.
fn recognize_imperative_program_body(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    recognition_context: &EffectRecognitionContext,
) -> Result<EffectProgramNode, EffectProgramParseAttempt> {
    let checkpoint = cursor.checkpoint();
    let optional_head = effect_program_operator_follows(cursor);
    match try_recognize_effect_sequence_with_context(
        cursor,
        input.name_links,
        input.name_resolution_failure,
        recognition_context,
    ) {
        EffectSequenceParseAttempt::Parsed(effects) => Ok(EffectProgramNode::Sequence(effects)),
        EffectSequenceParseAttempt::RejectedCandidate(failure) if !optional_head => {
            Err(EffectProgramParseAttempt::Unpromoted(failure))
        }
        EffectSequenceParseAttempt::FailedCommitted(failure) if !optional_head => {
            Err(EffectProgramParseAttempt::Failed(failure))
        }
        EffectSequenceParseAttempt::RejectedCandidate(_)
        | EffectSequenceParseAttempt::FailedCommitted(_) => {
            cursor.rollback(checkpoint);
            recognize_effect_program_with_context(
                cursor,
                input.name_links,
                input.name_resolution_failure,
                recognition_context,
            )
            .map_err(EffectProgramParseAttempt::Failed)
        }
    }
}

/// A costless instruction program owned by a parent frame other than a spell
/// face (for example a Dungeon room, CR 309.4c). The parent bounds the cursor;
/// recognition and lowering are exactly those of a spell ability's body.
pub(in crate::oracle::canonical) fn recognize_and_lower_imperative_program(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
) -> MachineResult<(Value, Option<Value>)> {
    let recognition_context = EffectRecognitionContext::default()
        .with_zone_change_domains(ZoneChangeDomains::SpellOrBattlefield)
        .with_sentence_conditionals()
        .with_unless_frames();
    let program = recognize_imperative_program_body(cursor, input, &recognition_context).map_err(
        |attempt| match attempt {
            EffectProgramParseAttempt::Unpromoted(failure)
            | EffectProgramParseAttempt::Failed(failure)
            | EffectProgramParseAttempt::FailedSupport(failure) => failure,
            EffectProgramParseAttempt::Parsed(_) | EffectProgramParseAttempt::NotApplicable => {
                cursor.fail("an imperative instruction program")
            }
        },
    )?;
    match lower_contextual_effect_program_with_annotation(
        cursor,
        EffectProgramContext::Spell,
        None,
        program,
        None,
    ) {
        EffectProgramParseAttempt::Parsed(mut draft) => {
            let effects = draft.rule["effects"].take();
            let declaration = draft
                .rule
                .as_object_mut()
                .and_then(|rule| rule.remove("declaration"));
            Ok((effects, declaration))
        }
        EffectProgramParseAttempt::Unpromoted(failure)
        | EffectProgramParseAttempt::Failed(failure)
        | EffectProgramParseAttempt::FailedSupport(failure) => Err(failure),
        EffectProgramParseAttempt::NotApplicable => {
            Err(cursor.fail("an applicable imperative instruction program"))
        }
    }
}

/// CR 606: a loyalty ability is an activated ability whose cost is the signed
/// loyalty change. The body is the shared activated effect sequence; the
/// loyalty cost, sorcery timing and once-per-turn limit belong to the envelope
/// (CR 606.3), and a loyalty ability is never a mana ability (CR 605.1a).
pub(in crate::oracle::canonical) fn parse_loyalty_effect_program(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("loyalty-ability", input.tokens);
    cursor.enter("loyalty-ability.cost");
    let cost = recognize_loyalty_cost(&mut cursor)?;
    cursor.enter("loyalty-ability.separator");
    cursor.consume(":")?;
    cursor.enter("loyalty-ability.effects");
    let base = EffectRecognitionContext::default()
        .with_zone_change_domains(ZoneChangeDomains::SpellOrBattlefield)
        .with_sentence_conditionals()
        .with_unless_frames();
    let no_costs = ActivationCostSequenceNode {
        costs: Vec::new(),
        connectors: Vec::new(),
    };
    let mut context = activation_body_context(input.face_type_line, &no_costs, &base);
    context.ability_restriction_owner = AbilityRestrictionOwner::Activated;
    // The body is the shared program, exactly as a spell's: one sequence
    // when it reads as one, otherwise permissions, outcome blocks, reflexive
    // abilities and replacing sentences (`+1: You may discard a card. If you
    // do, draw a card.`, `-8: Draw four cards. When you do, ...`).
    let checkpoint = cursor.checkpoint();
    let program_operator = effect_program_operator_follows(&cursor);
    let program = match try_recognize_effect_sequence_before_activation_annotation(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
        &context,
    ) {
        EffectSequenceParseAttempt::Parsed(effects) => EffectProgramNode::Sequence(effects),
        EffectSequenceParseAttempt::RejectedCandidate(failure)
        | EffectSequenceParseAttempt::FailedCommitted(failure)
            if !program_operator =>
        {
            return Err(failure);
        }
        EffectSequenceParseAttempt::RejectedCandidate(_)
        | EffectSequenceParseAttempt::FailedCommitted(_) => {
            cursor.rollback(checkpoint);
            cursor.enter("loyalty-ability.program");
            recognize_effect_program_with_context(
                &mut cursor,
                input.name_links,
                input.name_resolution_failure,
                &context,
            )?
        }
    };
    cursor.enter("loyalty-ability.complete");
    cursor.finish()?;
    let mut draft = match lower_contextual_effect_program_with_annotation(
        &mut cursor,
        EffectProgramContext::Activated,
        Some(no_costs),
        program,
        None,
    ) {
        EffectProgramParseAttempt::Parsed(draft) => draft,
        EffectProgramParseAttempt::Unpromoted(failure)
        | EffectProgramParseAttempt::FailedSupport(failure)
        | EffectProgramParseAttempt::Failed(failure) => return Err(failure),
        EffectProgramParseAttempt::NotApplicable => {
            return Err(cursor.fail("an applicable activated effect program"));
        }
    };
    // The shared lowerer may classify an Add-only body with no costs as a
    // mana ability; loyalty abilities are excluded by CR 605.1a.
    draft.rule["kind"] = json!("activatedAbility");
    if draft.rule.get("declaration").is_none() {
        draft.rule["declaration"] = json!({ "kind": "castingDeclaration", "decisions": [] });
    }
    draft.rule["costs"] = json!([lower_loyalty_cost(cost)]);
    draft.rule["activationCondition"] = json!({ "kind": "sorceryTiming" });
    draft.rule["activationLimit"] = json!({ "kind": "oncePerTurn", "id": "loyaltyAbility" });
    draft
        .operations
        .push("Attach the loyalty cost, sorcery timing and once-per-turn limit (CR 606.3)".into());
    Ok(draft)
}

/// Restrictions belong to the activated ability itself, so they are applied
/// to the lowered rule rather than to any effect (CR 602.5b, 602.5d).
fn apply_activation_restrictions(
    cursor: &mut OracleTokenCursor<'_>,
    outcome: EffectProgramParseAttempt,
    restrictions: ActivationRestrictionsNode,
) -> EffectProgramParseAttempt {
    let EffectProgramParseAttempt::Parsed(mut draft) = outcome else {
        return outcome;
    };
    if restrictions.is_empty() {
        return EffectProgramParseAttempt::Parsed(draft);
    }
    if let Err(failure) = lower_activation_restrictions(cursor, &mut draft.rule, &restrictions) {
        return EffectProgramParseAttempt::FailedSupport(failure);
    }
    draft
        .operations
        .push("Apply `Activate only` restrictions to the activated ability".to_string());
    EffectProgramParseAttempt::Parsed(draft)
}

/// Default battlefield activation plus retained-source costs proves only the
/// explicit source subject domain. Owner identity is not an anaphor binding.
fn activation_body_context(
    face_type_line: &str,
    costs: &ActivationCostSequenceNode,
    base: &EffectRecognitionContext,
) -> EffectRecognitionContext {
    use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
    let permanent_face =
        type_line_has_permanent_card_type(face_type_line) && !spell_face(face_type_line);
    let mut context = base
        .clone()
        .with_source_attachment(source_attachment_role(face_type_line));
    context.source = None;
    context.source_cast_x = false;
    // A card discarded, exiled or sacrificed to pay for its own ability is
    // the only object `it` can name: the ability's source, read through its
    // last known information once it has left its zone (CR 113.7a, 602.2).
    if costs.costs.iter().any(|cost| {
        matches!(
            cost,
            LocalActivationCostNode::DiscardSelf(_)
                | LocalActivationCostNode::ExileSelf(_)
                | LocalActivationCostNode::SacrificeSelf(_)
        )
    }) {
        context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
    }
    // `Remove a counter from this creature: It deals 1 damage ...`: a cost
    // that names the source while it stays on the battlefield is the only
    // object antecedent when no other cost names an object.
    let names_other_object = costs.costs.iter().any(|cost| {
        matches!(
            cost,
            LocalActivationCostNode::TapObjects(_)
                | LocalActivationCostNode::TapTotalPower(_)
                | LocalActivationCostNode::SacrificeObject(_)
                | LocalActivationCostNode::ExileCards(_)
                | LocalActivationCostNode::DiscardCard(_)
                | LocalActivationCostNode::ChosenX(_)
                | LocalActivationCostNode::RemoveControlledCounters(_)
        )
    });
    if !names_other_object
        && costs
            .costs
            .iter()
            .any(|cost| matches!(cost, LocalActivationCostNode::RemoveSourceCounters(_)))
    {
        context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
    }
    context.source_numeric_reads = permanent_face;
    // A number the payer chose while paying (`remove any number of storage
    // counters`) is what `for each counter removed this way` restates.
    context.frame.cost_chosen_amount = costs.cost_chosen_amount_slot();
    // The one object a chosen cost paid with (`Sacrifice another creature:
    // ... that creature's power`), the farthest singular antecedent.
    context.frame.cost_paid_object = cost_paid_object_slot(costs);
    // A permanent face's activation names its source; a cost that may move
    // the source keeps the reference (CR 113.7a) as `RetainedOrDeparted`.
    context.activation_source_availability = if permanent_face {
        ExplicitActivationSourceAvailability::from_costs(costs, true)
    } else {
        ExplicitActivationSourceAvailability::Unproved
    };
    context
}

/// Lower already recognized nodes with one shared binding/context policy.
/// Both the general program parent and compact Add-led envelope call this
/// adapter without reading costs or effects again.
pub(in crate::oracle::canonical) fn lower_contextual_effect_program(
    cursor: &mut OracleTokenCursor<'_>,
    context: EffectProgramContext,
    costs: Option<ActivationCostSequenceNode>,
    effects: EffectSequenceNode,
) -> EffectProgramParseAttempt {
    lower_contextual_effect_program_with_annotation(
        cursor,
        context,
        costs,
        EffectProgramNode::Sequence(effects),
        None,
    )
}

fn lower_contextual_effect_program_with_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    context: EffectProgramContext,
    costs: Option<ActivationCostSequenceNode>,
    program: EffectProgramNode,
    annotation: Option<ActivationTimingAnnotation>,
) -> EffectProgramParseAttempt {
    let body = AbilityBodyNode {
        context,
        costs,
        program,
        annotation,
    };
    match resolve_ability_body_scopes(body) {
        Ok(AbilityBodyResolution::ScopeChecked(checked)) => {
            lower_scope_checked_ability_body(cursor, checked)
        }
        // Existing native domains not migrated to this resolution slice retain
        // their existing lowering checks. A resolution error never takes this path.
        Ok(AbilityBodyResolution::OutsideSlice(body)) => lower_native_ability_body(cursor, body),
        Err(failure) => {
            cursor.enter(failure.state);
            if failure.support_failure {
                EffectProgramParseAttempt::FailedSupport(cursor.fail(failure.expectation))
            } else {
                EffectProgramParseAttempt::Failed(cursor.fail(failure.expectation))
            }
        }
    }
}

fn lower_scope_checked_ability_body(
    cursor: &mut OracleTokenCursor<'_>,
    checked: ScopeCheckedAbilityBody,
) -> EffectProgramParseAttempt {
    lower_native_ability_body(cursor, checked.into_body())
}

fn lower_native_ability_body(
    cursor: &mut OracleTokenCursor<'_>,
    body: AbilityBodyNode,
) -> EffectProgramParseAttempt {
    let AbilityBodyNode {
        mut context,
        costs,
        program,
        annotation,
    } = body;
    let effects = program.inner_sequence();
    let activation_zone = if let Some(costs) = costs.as_ref() {
        match activation_zone_from_costs(cursor, costs, effects) {
            Ok(zone) => zone,
            Err(failure) => return EffectProgramParseAttempt::FailedSupport(failure),
        }
    } else {
        None
    };
    // One lexical card-collection scope for every step (`lower_program_steps`).
    let steps = match lower_program_steps(
        cursor,
        &program,
        &mut |cursor, sequence, collections| match try_lower_local_effect_sequence_with_collections(
            cursor,
            sequence,
            EffectSequenceLoweringContext::ValidateXAfterCardComposition,
            collections,
        ) {
            EffectSequenceLoweringAttempt::Lowered(lowered) => Ok(lowered),
            EffectSequenceLoweringAttempt::UnsupportedSupportLimit(failure) => {
                Err(EffectProgramParseAttempt::Unpromoted(failure))
            }
            EffectSequenceLoweringAttempt::FailedSupport(failure) => {
                Err(EffectProgramParseAttempt::FailedSupport(failure))
            }
            EffectSequenceLoweringAttempt::FailedInvariant(failure) => {
                Err(EffectProgramParseAttempt::Failed(failure))
            }
        },
        EffectProgramParseAttempt::FailedSupport,
    ) {
        Ok(steps) => steps,
        Err(attempt) => return attempt,
    };
    let mut lowered = match concatenate_program_steps(cursor, steps) {
        Ok(lowered) => lowered,
        Err(failure) => return EffectProgramParseAttempt::FailedSupport(failure),
    };
    let color_choice_folded = fold_resolution_color_into_production(&mut lowered.effects);
    let mut decisions = costs
        .as_ref()
        .map(lower_activation_cost_decisions)
        .unwrap_or_default();
    decisions.extend(lowered.decisions);
    if context == EffectProgramContext::Activated {
        let Some(costs) = costs.as_ref() else {
            unreachable!("activated programs retain their parsed activation costs");
        };
        let facts = ManaProgramFacts::from_effect_sequence(&effects)
            .with_folded_color_choice(color_choice_folded);
        let requires_target = decisions
            .iter()
            .any(|decision| decision["kind"].as_str() == Some("chooseTargets"));
        if annotation == Some(ActivationTimingAnnotation::InstantTimingExplanation)
            && !requires_target
        {
            cursor.enter("activation.annotation.nonmana-support");
            return EffectProgramParseAttempt::FailedSupport(cursor.fail(
                "a declared target proving stack-based activation timing for this explanation",
            ));
        }
        if facts.qualifies_as_mana_ability(costs, requires_target) {
            if let Err(failure) = require_supported_mana_program(cursor, costs, &facts) {
                return EffectProgramParseAttempt::FailedSupport(failure);
            }
            context = EffectProgramContext::Mana;
        }
    }
    let mut rule = json!({
        "kind": match context {
            EffectProgramContext::Spell => "spellAbility",
            EffectProgramContext::Activated => "activatedAbility",
            EffectProgramContext::Mana => "manaAbility",
        },
        "source": self_ref(),
        "effects": lowered.effects,
    });
    if let Some(costs) = costs {
        rule["costs"] = match lower_activation_cost_list(cursor, &costs.costs) {
            Ok(lowered_costs) => json!(lowered_costs),
            Err(failure) => return EffectProgramParseAttempt::FailedSupport(failure),
        };
    }
    if let Some(zone) = activation_zone {
        rule["activationZone"] = json!(zone);
    }
    // Preserve the established activated-program declaration shape while
    // targetless spell and mana rules omit an unnecessary empty declaration.
    if context == EffectProgramContext::Activated || !decisions.is_empty() {
        rule["declaration"] = json!({
            "kind": "castingDeclaration",
            "decisions": decisions,
        });
    }
    EffectProgramParseAttempt::Parsed(draft(
        rule,
        &[
            "Admit a program from its source-face and root ability envelope",
            "Consume typed costs and the shared effect sequence once",
            "Lower every action and binding through the shared primitive adapter",
            "Derive mana execution context from immediate typed actions and target declarations",
        ],
    ))
}

/// The compact envelope has already consumed one AddMana action and
/// its sentence-separated followups. Preserve that order in the ordinary
/// shared program AST; CR605.1a decides its context in the same lowerer.
pub(in crate::oracle::canonical) fn lower_recognized_add_led_activation(
    cursor: &mut OracleTokenCursor<'_>,
    ability: ActivatedManaAbilityNode,
) -> EffectProgramParseAttempt {
    let mut effects = vec![LocalEffectNode::AddMana(ability.effect)];
    let mut connectors = Vec::new();
    let mut where_x = Vec::new();
    let mut conditionals = Vec::new();
    let mut unless = Vec::new();
    let mut delayed = Vec::new();
    let mut iterations = Vec::new();
    if let Some(followup) = ability.followup {
        cursor.enter("activation.mana.program.followup");
        if let Err(failure) = cursor.require(
            !followup.effects.is_empty() && followup.connectors.len() + 1 == followup.effects.len(),
            "a nonempty followup with one connector between each action",
        ) {
            return EffectProgramParseAttempt::Failed(failure);
        }
        connectors.push(EffectConnector::Then);
        connectors.extend(followup.connectors);
        // The followup actions follow the leading AddMana action.
        where_x.extend(
            followup
                .where_x
                .into_iter()
                .map(|binding| WhereXBindingNode {
                    first_effect: binding.first_effect + 1,
                    end_effect: binding.end_effect + 1,
                    expression: binding.expression,
                }),
        );
        conditionals.extend(
            followup
                .conditionals
                .iter()
                .map(|conditional| conditional.shifted(1)),
        );
        unless.extend(followup.unless.into_iter().map(|frame| frame.shifted(1)));
        delayed.extend(followup.delayed.into_iter().map(|frame| frame.shifted(1)));
        iterations.extend(
            followup
                .iterations
                .into_iter()
                .map(|frame| frame.shifted(1)),
        );
        effects.extend(followup.effects);
    }
    lower_contextual_effect_program(
        cursor,
        EffectProgramContext::Activated,
        Some(ability.costs),
        EffectSequenceNode {
            effects,
            connectors,
            where_x,
            conditionals,
            unless,
            delayed,
            iterations,
        },
    )
}

#[cfg(test)]
#[path = "contextual_effect_program_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "activation_source_context_tests.rs"]
mod activation_source_tests;

#[cfg(test)]
#[path = "restored_shared_actions_tests.rs"]
mod restored_shared_actions_tests;
