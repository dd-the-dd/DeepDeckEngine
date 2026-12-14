use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ActivatedManaAbilityNode, ActivationCostSequenceNode, AddManaEffectNode, EffectSequenceNode,
    recognize_add_mana_effect,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivationState {
    Costs,
    Separator,
    Effect,
    EffectTerminator,
    FollowupOrComplete,
    ReplacingProduction,
    Followup,
    Complete,
}

#[derive(Default)]
struct ActivationMemory {
    costs: Option<ActivationCostSequenceNode>,
    effect: Option<AddManaEffectNode>,
    followup: Option<EffectSequenceNode>,
}

/// Recognizes a compact mana-ability envelope composed from the shared
/// activation-cost sequence and one typed mana-production effect.
pub(in crate::oracle::canonical) fn recognize_activated_mana_ability(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<ActivatedManaAbilityNode> {
    let mut state = ActivationState::Costs;
    let mut memory = ActivationMemory::default();
    loop {
        state = match state {
            ActivationState::Costs => {
                cursor.enter("activation.mana.costs");
                memory.costs = Some(super::recognize_named_activation_cost_sequence(
                    cursor, name_links,
                )?);
                ActivationState::Separator
            }
            ActivationState::Separator => {
                cursor.enter("activation.mana.separator");
                cursor.consume(":")?;
                ActivationState::Effect
            }
            ActivationState::Effect => {
                cursor.enter("activation.mana.effect");
                // `Add {C} for each storage counter removed this way`: the
                // production reads the number the payer chose for a cost.
                let slot = cursor
                    .require_value(memory.costs.as_ref(), "populated activation costs")?
                    .cost_chosen_amount_slot();
                memory.effect = Some(super::with_cost_chosen_amount(cursor, slot, |cursor| {
                    recognize_add_mana_effect(cursor)
                })?);
                ActivationState::EffectTerminator
            }
            ActivationState::EffectTerminator => {
                cursor.enter("activation.mana.terminator");
                if cursor.peek() == Some(".") {
                    cursor.consume(".")?;
                    ActivationState::FollowupOrComplete
                } else if cursor.peek().is_some_and(|raw| {
                    raw == ","
                        || raw.eq_ignore_ascii_case("and")
                        || raw.eq_ignore_ascii_case("then")
                }) {
                    // The shared connector orders independent effects; it is
                    // not part of the preceding mana-choice list.
                    cursor.enter("activation.mana.followup-connector");
                    // An `or` alternative is no followup of the mana action.
                    if super::recognize_effect_connector(cursor)? == super::EffectConnector::Or {
                        return Err(cursor.fail("`and` or `then` before the followup"));
                    }
                    ActivationState::Followup
                } else {
                    return Err(cursor.fail("."));
                }
            }
            ActivationState::FollowupOrComplete => {
                cursor.enter("activation.mana.followup-or-complete");
                // A reminder that restates the default activation timing
                // before its other reminder sentences (CR 207.2, 602.2).
                if super::activation_parenthetical_starts(cursor) {
                    super::recognize_restating_activation_reminder(cursor)?;
                }
                if replacing_production_starts(cursor) {
                    ActivationState::ReplacingProduction
                } else if cursor.peek().is_some() {
                    ActivationState::Followup
                } else {
                    ActivationState::Complete
                }
            }
            ActivationState::ReplacingProduction => {
                // `Add {C}. If COND, add {C}{C}{C} instead.` (CR 608.2c): the
                // sentence replaces the production just read. Only one
                // production is replaced, and only before any followup.
                cursor.enter("activation.mana.replacing-production");
                cursor.require(
                    memory.followup.is_none()
                        && !matches!(memory.effect, Some(AddManaEffectNode::Conditional(_))),
                    "one replacing sentence directly after the mana production it replaces",
                )?;
                let costs =
                    cursor.require_value(memory.costs.as_ref(), "populated activation costs")?;
                let slot = costs.cost_chosen_amount_slot();
                let mut effects = super::EffectRecognitionContext::default();
                effects.replacing_conditionals = true;
                let condition_context = super::SentenceConditionContext {
                    name_links,
                    name_failure,
                    effects: &effects,
                    card_target: None,
                    card_focus: false,
                    departed_targets: &[],
                };
                let condition = super::recognize_sentence_condition(cursor, &condition_context)?;
                // The shared condition child consumed a medial `instead`.
                let medial = cursor
                    .position()
                    .checked_sub(1)
                    .and_then(|index| cursor.token_slice(index, index + 1).first())
                    .is_some_and(|token| token.raw.eq_ignore_ascii_case("instead"));
                cursor.enter("activation.mana.replacing-production.effect");
                let replacement = super::with_cost_chosen_amount(cursor, slot, |cursor| {
                    recognize_add_mana_effect(cursor)
                })?;
                if !medial {
                    cursor.enter("activation.mana.replacing-production.instead");
                    cursor.consume("instead")?;
                }
                cursor.enter("activation.mana.replacing-production.terminator");
                cursor.consume(".")?;
                let replaced =
                    cursor.require_value(memory.effect.take(), "a populated activation effect")?;
                // A spending policy is a property of the produced mana, not of
                // one branch; neither side may carry its own.
                cursor.require(
                    !matches!(replaced, AddManaEffectNode::Qualified { .. })
                        && !matches!(replacement, AddManaEffectNode::Qualified { .. }),
                    "productions without their own spending restriction on either side of `instead`",
                )?;
                memory.effect = Some(AddManaEffectNode::Conditional(super::ConditionalManaNode {
                    condition,
                    replacement: Box::new(replacement),
                    replaced: Box::new(replaced),
                }));
                ActivationState::FollowupOrComplete
            }
            ActivationState::Followup => {
                cursor.enter("activation.mana.followup");
                // The only consumer lowers the followup through the shared
                // sequence lowerer, which owns sentence-conditional ranges.
                // The costs prove whether the battlefield source is named
                // by a followup's self-reference (`This land doesn't untap`).
                let mut context =
                    super::EffectRecognitionContext::default().with_sentence_conditionals();
                let costs =
                    cursor.require_value(memory.costs.as_ref(), "populated activation costs")?;
                context.activation_source_availability =
                    super::ExplicitActivationSourceAvailability::from_costs(costs, false);
                context.frame.cost_chosen_amount = costs.cost_chosen_amount_slot();
                memory.followup = Some(super::recognize_effect_sequence_with_context(
                    cursor,
                    name_links,
                    name_failure,
                    &context,
                )?);
                ActivationState::Complete
            }
            ActivationState::Complete => {
                cursor.enter("activation.mana.complete");
                cursor.finish()?;
                return Ok(ActivatedManaAbilityNode {
                    costs: cursor.require_value(memory.costs, "populated activation costs")?,
                    effect: cursor.require_value(memory.effect, "a populated activation effect")?,
                    followup: memory.followup,
                });
            }
        };
    }
}

/// A sentence-initial `if` whose top-level sentence writes `instead`: a
/// replacing conditional of the production before it (CR 608.2c). Quoted
/// and parenthesized text is nested and does not count.
fn replacing_production_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("if"))
    {
        return false;
    }
    let mut depth = 0usize;
    let mut quoted = false;
    for token in cursor.token_slice(cursor.position(), usize::MAX) {
        match token.raw.as_str() {
            "\"" => quoted = !quoted,
            "(" if !quoted => depth += 1,
            ")" if !quoted => depth = depth.saturating_sub(1),
            "." if !quoted && depth == 0 => return false,
            raw if !quoted && depth == 0 && raw.eq_ignore_ascii_case("instead") => return true,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
#[path = "activated_mana_sequence_boundary_tests.rs"]
mod sequence_boundary_tests;
