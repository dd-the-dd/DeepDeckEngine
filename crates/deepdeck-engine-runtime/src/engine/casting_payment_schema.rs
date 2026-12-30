//! Casting payment schemas of a spell's additional costs (CR 601.2b,
//! 601.2f-h) that the per-object casting payers do not cover:
//!
//! - `chosenObjectsCost`: every object of one declared choice whose number
//!   is the announced X or a number the caster announces while casting
//!   (`exile X cards from your graveyard`, `you may exile any number of
//!   black cards from your hand`). The declaration enumerates the number
//!   and the objects; this module pays the whole choice through the shared
//!   chosen-objects payer.
//! - `discardCards` with a random selection (`discard a card at random`,
//!   CR 701.9b): the cards are selected at random while the cost is paid,
//!   after the spell moved to the stack (CR 601.2a), so the spell is never
//!   one of them. The cast is offered only while enough cards remain.
//! - `costReductions` of the casting declaration: the spell's reduction
//!   scaled by the objects its payment chose (`This spell costs {2} less to
//!   cast for each card exiled this way`), evaluated with the other own
//!   reductions when the total cost is determined (CR 601.2f).
use super::*;

/// The additional-cost kinds this module pays while casting.
const CHOSEN_OBJECTS_COST: &str = "chosenObjectsCost";
const RANDOM_DISCARD_COST: &str = "discardCards";

/// The declaration-level reductions of a casting declaration: own
/// reductions whose amount (and colored multiplier, CR 118.7b-c) is a
/// supported numeric expression.
pub(super) fn declared_cost_reductions_supported(declaration: &Value) -> bool {
    declaration.get("costReductions").is_none_or(|reductions| {
        reductions.as_array().is_some_and(|reductions| {
            !reductions.is_empty()
                && reductions.iter().all(|reduction| {
                    value_kind(reduction) == Some("reduceOwnGenericCastingCost")
                        && numeric_expression_supported(&reduction["amount"])
                        && reduction.get("coloredMana").is_none_or(|colored| {
                            colored["symbols"].as_array().is_some()
                                && numeric_expression_supported(&colored["times"])
                        })
                        && reduction.get("targetWhere").is_none()
                        && reduction.get("condition").is_none()
                })
        })
    })
}

/// The own reductions the spell's casting declarations state, read with
/// the static own reductions when the total cost is determined.
pub(super) fn declared_cost_reductions(card: &CardDefinition) -> impl Iterator<Item = &Value> {
    card.printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("spellAbility"))
        .flat_map(|rule| {
            rule["declaration"]["costReductions"]
                .as_array()
                .into_iter()
                .flatten()
        })
}

/// Whether a declared target id is one object of a choice: the choice id
/// itself or `choice:index` (the engine's multi-object keys).
fn declared_object_of(id: &str, choice: &str) -> bool {
    id == choice
        || id
            .strip_prefix(choice)
            .is_some_and(|rest| rest.starts_with(':'))
}

/// The object choices the declaration of `rule` makes (`chooseObjects`). Only
/// costs declare them: what they choose is never a target (CR 115.10a).
fn declared_object_choices(rule: &Value) -> impl Iterator<Item = &str> {
    rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|decision| value_kind(decision) == Some("chooseObjects"))
        .filter_map(|decision| decision["id"].as_str())
}

/// Whether `target_id` names an object `rule` had chosen for a cost, whether
/// or not that cost does anything to it: a beheld permanent is only chosen
/// (CR 701.4a), so no payment names it.
pub(super) fn chosen_for_a_cost(rule: &Value, target_id: &str) -> bool {
    declared_object_choices(rule).any(|choice| declared_object_of(target_id, choice))
}

impl GameEngine {
    /// The generic mana the spell's declared reductions remove for the
    /// numbers a declaration already announced (CR 601.2f): what an X paid
    /// as {X} can exceed the mana available by. An amount not yet
    /// evaluable adds nothing.
    pub(super) fn declared_cost_reduction_allowance(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> i32 {
        declared_cost_reductions(card)
            .filter_map(|reduction| {
                self.numeric_expression_with_source_and_decisions(
                    &reduction["amount"],
                    controller_id,
                    None,
                    decisions,
                )
            })
            .map(|amount| amount.max(0))
            .fold(0, i32::saturating_add)
    }

    /// The spell's additional costs of one kind, through the branches its
    /// announced mode selects.
    fn selected_casting_additional_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        kind: &str,
    ) -> Vec<Value> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            kind: &str,
            selected: &mut Vec<Value>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, kind, selected);
                    }
                    Some(found) if found == kind => selected.push(cost.clone()),
                    _ => {}
                }
            }
        }
        let mut selected = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                kind,
                &mut selected,
            );
        }
        selected
    }

    /// The declared object ids (`choice` or `choice:index`) of the spell's
    /// chosen-objects costs: payment choices, never targets of its effects.
    pub(super) fn casting_chosen_objects_cost_target_ids(
        &self,
        card: &CardDefinition,
        action: &LegalAction,
    ) -> Vec<String> {
        let choices = self
            .selected_casting_additional_costs(
                card,
                &action.player_id,
                &action.decisions,
                CHOSEN_OBJECTS_COST,
            )
            .into_iter()
            .filter_map(|cost| cost["choice"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        action
            .targets
            .keys()
            .filter(|id| choices.iter().any(|choice| declared_object_of(id, choice)))
            .cloned()
            .collect()
    }

    /// Pays every chosen-objects additional cost with its declared objects.
    /// Each object is re-checked before it moves (CR 118.3); a declaration
    /// that became illegal is refused, never paid with another object.
    pub(super) fn apply_casting_chosen_objects_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let costs = self.selected_casting_additional_costs(
            card,
            &action.player_id,
            &action.decisions,
            CHOSEN_OBJECTS_COST,
        );
        for cost in &costs {
            // The declared number is exactly the number of declared objects.
            let choice = cost["choice"]
                .as_str()
                .ok_or_else(|| EngineError::new("a chosen-objects cost has no choice"))?;
            let declared = action
                .decisions
                .get(choice)
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let paid = action
                .targets
                .keys()
                .filter(|id| declared_object_of(id, choice))
                .count();
            if declared != paid {
                return Err(EngineError::new(
                    "a chosen-objects cost's declared objects are incomplete",
                ));
            }
            self.pay_chosen_objects_cost(
                action,
                cost,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(())
    }

    /// The random-discard additional costs of the spell, as (count, filter).
    fn casting_random_discards(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<(usize, Value)>, EngineError> {
        self.selected_casting_additional_costs(card, controller_id, decisions, RANDOM_DISCARD_COST)
            .into_iter()
            .map(|cost| {
                if !cost_payment::random_discard_cost_supported(&cost) {
                    return Err(EngineError::new(
                        "a casting discard cost is not a counted random discard",
                    ));
                }
                let count = integer_value(&cost["count"])
                    .and_then(|count| usize::try_from(count).ok())
                    .ok_or_else(|| EngineError::new("random discard cost has no count"))?;
                Ok((count, cost.get("where").cloned().unwrap_or(Value::Null)))
            })
            .collect()
    }

    /// Whether the caster's hand can pay every random discard of the spell
    /// (CR 118.3): enough matching cards other than the spell being cast.
    fn casting_random_discards_payable(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        casting_source: Option<&CardInstance>,
    ) -> bool {
        let Ok(discards) = self.casting_random_discards(card, controller_id, decisions) else {
            return false;
        };
        if discards.is_empty() {
            return true;
        }
        let Ok(player_index) = self.player_index(controller_id) else {
            return false;
        };
        let spell_id = casting_source.map(|source| source.instance_id.as_str());
        let hand = self.state.players[player_index]
            .hand
            .iter()
            .filter(|candidate| Some(candidate.instance_id.as_str()) != spell_id)
            .collect::<Vec<_>>();
        let required = discards.iter().map(|(count, _)| *count).sum::<usize>();
        hand.len() >= required
            && discards.iter().all(|(count, filter)| {
                hand.iter()
                    .filter(|candidate| {
                        filter.is_null() || matches_card_filter(&candidate.definition, filter)
                    })
                    .count()
                    >= *count
            })
    }

    /// Whether a read declaration can pay the spell's payment schemas: its
    /// random discards have enough cards (CR 118.3), and no chosen-objects
    /// payment names the spell being cast, which is on the stack when its
    /// costs are paid (CR 601.2a, 601.2h).
    pub(super) fn casting_payment_declaration_payable(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        declaration: &CastingDeclaration,
        casting_source: Option<&CardInstance>,
    ) -> bool {
        let spell_id = casting_source.map(|source| source.instance_id.as_str());
        let choices = self
            .selected_casting_additional_costs(
                card,
                controller_id,
                &declaration.decisions,
                CHOSEN_OBJECTS_COST,
            )
            .into_iter()
            .filter_map(|cost| cost["choice"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        let names_spell = declaration.targets.iter().any(|(id, target)| {
            choices.iter().any(|choice| declared_object_of(id, choice))
                && matches!(target, TargetRef::Card { instance_id }
                    if Some(instance_id.as_str()) == spell_id)
        });
        !names_spell
            && self.casting_random_discards_payable(
                card,
                controller_id,
                &declaration.decisions,
                casting_source,
            )
    }

    /// Pays the spell's random discards once it is on the stack: the cards
    /// are selected at random from the caster's hand (CR 701.9b).
    pub(super) fn apply_casting_random_discard_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        spell_instance_id: &str,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        for (count, filter) in
            self.casting_random_discards(card, &action.player_id, &action.decisions)?
        {
            self.discard_random_cards_as_cost(
                &action.player_id,
                spell_instance_id,
                count,
                &filter,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(())
    }
}
