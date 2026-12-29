use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// Claims the compact single-sentence counter family. The envelope limits the
/// promoted boundary to `Counter target [QUALIFIER] spell.`; the selector
/// automaton still owns and diagnoses the optional qualifier.
pub(in crate::oracle::canonical) fn claims_promoted_simple_counter_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    matches!(tokens.len(), 4 | 5)
        && tokens
            .first()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("counter"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("target"))
        && tokens
            .get(tokens.len() - 2)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("spell"))
        && tokens.last().is_some_and(|token| token.raw == ".")
}

/// Claims a counter target whose card-type alternatives share a trailing
/// `spell` domain. The selector child owns Boolean union composition and keeps
/// malformed union tails as committed native failures.
pub(in crate::oracle::canonical) fn claims_promoted_type_union_counter_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.len() >= 5
        && tokens
            .first()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("counter"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("target"))
        && tokens
            .get(2)
            .is_some_and(|token| token.token_type == "typeWord")
        && tokens
            .get(3)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("or"))
        && tokens
            .get(tokens.len() - 2)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("spell"))
        && tokens.last().is_some_and(|token| token.raw == ".")
        && tokens
            .iter()
            .take(tokens.len() - 1)
            .all(|token| token.raw != ".")
}

/// Claims counter effects followed by a conditional replacement of the
/// normal graveyard destination. The stable second-clause prefix commits this
/// grammar family while the local automaton diagnoses malformed tails.
pub(in crate::oracle::canonical) fn claims_promoted_counter_replacement_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.len() >= 9
        // A guarded counter (`unless its controller pays`) and a program
        // that goes on after the replacement belong to the shared sequence.
        && tokens.iter().filter(|token| token.raw == ".").count() == 2
        && !tokens
            .iter()
            .any(|token| token.raw.eq_ignore_ascii_case("unless"))
        && tokens
            .first()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("counter"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("target"))
        && tokens.windows(6).any(|window| {
            window[0].raw == "."
                && window[1].raw.eq_ignore_ascii_case("if")
                && window[2].raw.eq_ignore_ascii_case("that")
                && window[3].raw.eq_ignore_ascii_case("spell")
                && window[4].raw.eq_ignore_ascii_case("is")
                && window[5].raw.eq_ignore_ascii_case("countered")
        })
}

/// Claims counter effects whose single target slot is a heterogeneous stack
/// predicate, such as a triggered ability or a colorless spell.
pub(in crate::oracle::canonical) fn claims_promoted_stack_item_counter_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.len() >= 5
        && tokens
            .first()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("counter"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("target"))
        && tokens.get(2).is_some_and(|token| {
            token.raw.eq_ignore_ascii_case("activated")
                || token.raw.eq_ignore_ascii_case("triggered")
                || token.raw.eq_ignore_ascii_case("colorless")
        })
        && tokens.last().is_some_and(|token| token.raw == ".")
}

/// The stack-object filter of `predicate`, `None` when a member has no IR
/// representation. Callers refuse that slot explicitly instead of emitting a
/// sentinel the runtime would have to reject.
pub(in crate::oracle::canonical) fn lower_stack_item_filter(
    predicate: &StackItemPredicate,
) -> Option<Value> {
    Some(match predicate {
        StackItemPredicate::Ability(StackAbilityKind::Activated) => {
            json!({ "kind": "isActivatedAbility" })
        }
        StackItemPredicate::Ability(StackAbilityKind::Triggered) => {
            json!({ "kind": "isTriggeredAbility" })
        }
        StackItemPredicate::Spell => json!({ "kind": "isSpell" }),
        StackItemPredicate::Colorless => json!({ "kind": "isColorless" }),
        StackItemPredicate::Targets(targeted) => lower_targets_relation(targeted),
        // CR 110.2, 113.8: the stack object's controller, a role relative to
        // the ability controller. An event player or a named player has no
        // stack-filter binding, so the slot is refused.
        StackItemPredicate::Controller(scope) => json!({
            "kind": "controlledBy",
            "controller": match scope {
                ObjectControllerScope::AbilityController => "abilityController",
                ObjectControllerScope::NotAbilityController => "notAbilityController",
                ObjectControllerScope::OpponentOfAbilityController => "opponentOfAbilityController",
                ObjectControllerScope::EventPlayer | ObjectControllerScope::Player(_) => {
                    return None;
                }
            },
        }),
        // CR 113.7, 113.7a: the characteristics of the stack object's source.
        StackItemPredicate::Source(predicate) => json!({
            "kind": "sourceMatches",
            "where": lower_permanent_object_predicate(predicate),
        }),
        StackItemPredicate::Intersection(operands) => and(operands
            .iter()
            .map(lower_stack_item_filter)
            .collect::<Option<Vec<_>>>()?),
        StackItemPredicate::Union(operands) => or(operands
            .iter()
            .map(lower_stack_item_filter)
            .collect::<Option<Vec<_>>>()?),
    })
}

/// One counter action and its single stack-object target declaration:
/// `(target id, candidates, action)`. Shared by the compact counter family
/// and the ordinary effect-sequence lowering. `None` refuses a slot the IR
/// cannot represent: a stack filter without a binding, or a counter-and-exile
/// of several targets (the collective action has no exile replacement, and
/// the scalar action would counter only one of them).
pub(in crate::oracle::canonical) fn lower_counter_action(
    slot: &TargetSlot,
    exile_instead: bool,
) -> Option<(&'static str, Value, Value)> {
    if slot.cardinality.maximum > 1 && exile_instead {
        return None;
    }
    let (target_id, candidates, action) = lower_scalar_counter_action(slot, exile_instead)?;
    // `counter up to two target spells` (CR 701.6a): every declared member
    // still on the stack is countered.
    if slot.cardinality.maximum > 1 {
        return Some((
            target_id,
            candidates,
            json!({
                "kind": "counterStackObjects",
                "objects": {"kind": "chosenTargets", "id": target_id},
            }),
        ));
    }
    Some((target_id, candidates, action))
}

fn lower_scalar_counter_action(
    slot: &TargetSlot,
    exile_instead: bool,
) -> Option<(&'static str, Value, Value)> {
    Some(match &slot.selector {
        TargetSelector::Object(predicate) => {
            let candidates = lower_spell_target_candidates(predicate, None);
            let mut counter = json!({
                "kind": "counterSpell",
                "spell": chosen_target("targetSpell"),
            });
            if exile_instead {
                counter["exileInstead"] = json!(true);
            }
            ("targetSpell", candidates, counter)
        }
        TargetSelector::ControlledObject {
            predicate,
            controller: controller_scope,
        } => {
            let candidates = lower_spell_target_candidates(predicate, Some(*controller_scope));
            let mut counter = json!({
                "kind": "counterSpell",
                "spell": chosen_target("targetSpell"),
            });
            if exile_instead {
                counter["exileInstead"] = json!(true);
            }
            ("targetSpell", candidates, counter)
        }
        TargetSelector::StackItem(predicate) => (
            "targetStackObject",
            json!({
                "kind": "stackItems",
                "where": lower_stack_item_filter(predicate)?,
            }),
            json!({
                "kind": "counterStackObject",
                "object": chosen_target("targetStackObject"),
            }),
        ),
        // `target instant spell, sorcery spell, activated ability, or
        // triggered ability` (CR 115.1): one declaration whose candidates
        // are the union of each alternative's stack objects, countered by
        // the stack-object action (a spell or an ability, CR 701.6a).
        // An `exile it instead` rider has no stack-object form: refused.
        TargetSelector::Union(_) if exile_instead => return None,
        TargetSelector::Union(branches) => (
            "targetStackObject",
            json!({
                "kind": "union",
                "sets": branches
                    .iter()
                    .map(stack_domain_candidates)
                    .collect::<Option<Vec<_>>>()?,
            }),
            json!({
                "kind": "counterStackObject",
                "object": chosen_target("targetStackObject"),
            }),
        ),
        TargetSelector::Any | TargetSelector::Player(_) => {
            unreachable!("counter automaton validates a stack-domain selector")
        }
    })
}

/// The candidates of one stack-domain alternative: spells of a spell
/// selector or stack items of a stack-item selector. `None` refuses an
/// alternative the IR cannot represent (a nested union, an unbound stack
/// filter, a permanent selector).
fn stack_domain_candidates(selector: &TargetSelector) -> Option<Value> {
    match selector {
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
        TargetSelector::StackItem(predicate) => Some(json!({
            "kind": "stackItems",
            "where": lower_stack_item_filter(predicate)?,
        })),
        _ => None,
    }
}

/// The IR reference of a bound stack object and whether its nominal admits
/// only spells: the targeting event's stack object, or the decision an
/// earlier instruction of the program declared, looked up in the program's
/// `(binding, decision id)` table (`Err` when it is absent).
pub(in crate::oracle::canonical) fn bound_stack_object_value(
    bound: &BoundStackObjectNode,
    target_bindings: &[(TargetBinding, String)],
) -> Result<(Value, bool), &'static str> {
    match bound {
        BoundStackObjectNode::TargetingStackObject { spell_only } => {
            Ok((json!({"kind": "triggeringStackObject"}), *spell_only))
        }
        BoundStackObjectNode::DeclaredTarget {
            binding,
            spell_only,
        } => {
            let id = target_bindings
                .iter()
                .find_map(|(declared, id)| (declared == binding).then_some(id))
                .ok_or("the declared stack-object target the anaphor names")?;
            Ok((chosen_target(id), *spell_only))
        }
    }
}

/// The counter action over a stack object a binding names
/// (`BoundStackObjectNode`): the targeting event's stack object, or the
/// declaration an earlier instruction of the program made, looked up in
/// the program's `(binding, decision id)` table. A spell-only nominal is the
/// spell counter (which leaves an ability alone); otherwise the stack-object
/// counter (CR 701.6a). `Err` names the missing declaration.
pub(in crate::oracle::canonical) fn lower_bound_counter_action(
    bound: &BoundStackObjectNode,
    target_bindings: &[(TargetBinding, String)],
) -> Result<Value, &'static str> {
    let (object, spell_only) = bound_stack_object_value(bound, target_bindings)?;
    Ok(if spell_only {
        json!({"kind": "counterSpell", "spell": object})
    } else {
        json!({"kind": "counterStackObject", "object": object})
    })
}

pub(in crate::oracle::canonical) fn lower_counter_effect(
    effect: &CounterEffectNode,
    transitions: &[MachineTransition],
    exile_instead: bool,
) -> Option<CanonicalRuleDraft> {
    let slot = effect
        .target
        .slots
        .first()
        .expect("counter automaton validates one target slot");
    let (target_id, candidates, effect) = lower_counter_action(slot, exile_instead)?;
    let trace = transitions
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    Some(draft(
        json!({
            "kind": "spellAbility",
            "source": self_ref(),
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": [target_decision(
                    target_id,
                    candidates,
                    i64::from(slot.cardinality.minimum),
                    i64::from(slot.cardinality.maximum),
                )],
            },
            "effects": [effect],
        }),
        &[
            "Recognize counter and target selection as independent local automata",
            "Separate spell and ability domains from typed stack predicates",
            "Lower to one chooseTargets decision and one atomic counter primitive",
            &trace,
        ],
    ))
}

pub(in crate::oracle::canonical) fn parse_promoted_simple_counter(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    parse_promoted_counter(input, "simple-counter")
}

pub(in crate::oracle::canonical) fn parse_promoted_type_union_counter(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    parse_promoted_counter(input, "type-union-spell-counter")
}

pub(in crate::oracle::canonical) fn parse_promoted_counter_replacement(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("counter-destination-replacement", input.tokens);
    let sequence = recognize_counter_replacement_sequence(&mut cursor)?;
    let CounterDestinationReplacement::Exile = sequence.destination;
    cursor.enter("counter-replacement.spell-domain");
    cursor.require(
        sequence.counter.target.slots.first().is_some_and(|slot| {
            matches!(
                slot.selector,
                TargetSelector::Object(_) | TargetSelector::ControlledObject { .. }
            )
        }),
        "a spell target for the `that spell` antecedent",
    )?;
    cursor.enter("lower.counter.target");
    lower_counter_effect(&sequence.counter, cursor.transitions(), true)
        .ok_or_else(|| cursor.fail("one spell target the counter-and-exile action represents"))
}

/// Claims the promoted numeric selector family at its explicit boundary.
/// Once the stable `Counter target spell with mana value` prefix is present,
/// malformed thresholds stay visible as committed native failures.
pub(in crate::oracle::canonical) fn claims_promoted_mana_value_counter_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.len() >= 6
        && ["counter", "target", "spell", "with", "mana", "value"]
            .iter()
            .enumerate()
            .all(|(index, expected)| {
                tokens
                    .get(index)
                    .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
            })
}

pub(in crate::oracle::canonical) fn parse_promoted_mana_value_counter(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    parse_promoted_counter(input, "mana-value-counter")
}

pub(in crate::oracle::canonical) fn claims_promoted_colored_counter_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.len() >= 5
        && tokens
            .first()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("counter"))
        && tokens
            .get(1)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("target"))
        && tokens
            .get(2)
            .is_some_and(|token| card_color_from_oracle_word(&token.raw).is_some())
        && tokens.last().is_some_and(|token| token.raw == ".")
}

pub(in crate::oracle::canonical) fn parse_promoted_colored_counter(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    parse_promoted_counter(input, "colored-spell-counter")
}

pub(in crate::oracle::canonical) fn parse_promoted_stack_item_counter(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    parse_promoted_counter(input, "stack-item-counter")
}

fn parse_promoted_counter(
    input: &AbilityInput<'_>,
    automaton: &'static str,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new(automaton, input.tokens);
    let sequence =
        recognize_effect_sequence(&mut cursor, input.name_links, input.name_resolution_failure)?;
    cursor.enter("sequence.counter.validation");
    let [LocalEffectNode::CounterSpell(effect)] = sequence.effects.as_slice() else {
        return Err(cursor.fail("one counter-spell effect"));
    };
    cursor.require(
        sequence.connectors.is_empty(),
        "a single effect without a sequence connector",
    )?;
    cursor.enter("lower.counter.target");
    let exile_instead = effect.destination.is_some();
    lower_counter_effect(effect, cursor.transitions(), exile_instead)
        .ok_or_else(|| cursor.fail("a counter target slot the stack-object IR represents"))
}
