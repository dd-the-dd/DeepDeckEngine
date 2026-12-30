//! `As an additional cost to cast this spell, sacrifice half the lands you
//! control, rounded up` (CR 107.1a, 601.2b).
//!
//! The number of lands is part of the total cost, locked before any mana is
//! made (CR 601.2f). The lands are chosen while the cost is paid (CR 601.2h),
//! after the mana abilities (CR 601.2g): a land may make mana and then be
//! sacrificed. A cast action therefore declares only the number, and the
//! caster names the lands one at a time, whatever their number.
//!
//! The mana payment must leave enough lands. Only a land that making mana may
//! take away matters: when the other lands are too few, the action also
//! declares which of those lands the payment leaves in place.
use super::super::*;

/// The decision locking how many lands the cost takes.
const LANDS_TO_SACRIFICE: &str = "castingLandSacrificeCount";

/// The decision naming the lands the mana payment must leave in place.
pub(in crate::engine) const KEPT_LANDS: &str = "castingLandsKept";

fn sacrifices_half_the_lands(card: &CardDefinition) -> bool {
    card.printed_rules()
        .iter()
        .any(|rule| value_kind(&rule["castingInstruction"]) == Some("sacrificeHalfControlledLands"))
}

impl GameEngine {
    /// Locks the number of lands in every declaration, and drops those whose
    /// other costs leave too few lands.
    pub(in crate::engine) fn expand_half_lands_sacrifice_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        if !sacrifices_half_the_lands(card) {
            return assignments;
        }
        let required = self.controlled_land_ids(controller_id).len().div_ceil(2);
        let mut expanded = Vec::new();
        for mut assignment in assignments {
            let (may_leave, stays): (Vec<String>, Vec<String>) = self
                .lands_free_of_other_costs(
                    card,
                    controller_id,
                    &assignment.decisions,
                    &assignment.targets,
                )
                .into_iter()
                .partition(|instance_id| self.making_mana_may_take_away(instance_id));
            let kept = required.saturating_sub(stays.len());
            if kept > may_leave.len() {
                continue;
            }
            assignment
                .decisions
                .insert(LANDS_TO_SACRIFICE.to_string(), Value::from(required));
            if kept == 0 {
                expanded.push(assignment);
                continue;
            }
            for selection in Self::resolution_selections(&may_leave, kept, usize::MAX) {
                let mut next = assignment.clone();
                next.decisions.insert(
                    KEPT_LANDS.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                );
                expanded.push(next);
            }
        }
        expanded
    }

    /// Asks for the lands, one at a time, and sacrifices them.
    pub(in crate::engine) fn apply_half_lands_sacrifice(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if !sacrifices_half_the_lands(card) {
            return Ok(());
        }
        let required = action
            .decisions
            .get(LANDS_TO_SACRIFICE)
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| EngineError::new("the number of lands to sacrifice is not declared"))?;
        let mut candidates = self.lands_free_of_other_costs(
            card,
            &action.player_id,
            &action.decisions,
            &action.targets,
        );
        if candidates.len() < required {
            return Err(EngineError::new(format!(
                "casting cost requires sacrificing {required} lands"
            )));
        }
        let mut chosen = Vec::new();
        while chosen.len() < required {
            // CR 601.2h: with no alternative there is nothing to choose.
            if candidates.len() == required - chosen.len() {
                chosen.append(&mut candidates);
                break;
            }
            let land =
                self.choose_land_to_sacrifice(action, &candidates, chosen.len(), provider)?;
            candidates.retain(|instance_id| *instance_id != land);
            chosen.push(land);
        }
        for instance_id in chosen {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                Some(&mut *provider),
            )?;
        }
        Ok(())
    }

    fn choose_land_to_sacrifice(
        &self,
        action: &LegalAction,
        candidates: &[String],
        ordinal: usize,
        provider: &mut dyn DecisionProvider,
    ) -> Result<String, EngineError> {
        let source_id = action.card_instance_id.clone().unwrap_or_default();
        let decision_id = format!("castingLandSacrifice:{ordinal}");
        let options = candidates
            .iter()
            .map(|instance_id| LegalAction {
                id: format!("castingCost:{source_id}:{decision_id}:{instance_id}"),
                kind: ActionKind::ChooseResolution,
                player_id: action.player_id.clone(),
                label: format!("Sacrifice {}", self.card_name_for_instance(instance_id)),
                card_instance_id: action.card_instance_id.clone(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.clone(),
                    Value::String(instance_id.clone()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("castingCost:{source_id}:{decision_id}"),
                kind: DecisionKind::ResolutionChoice,
                player_id: action.player_id.clone(),
                source_card: None,
                source_card_instance_id: action.card_instance_id.clone(),
                choice: None,
                options,
            },
        )?;
        choice
            .decisions
            .get(&decision_id)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| EngineError::new("the land to sacrifice is missing"))
    }

    fn controlled_land_ids(&self, controller_id: &str) -> Vec<String> {
        let land = json!({ "kind": "cardTypeContains", "value": "Land" });
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.controller == controller_id
                    && self.permanent_matches_effective_filter(permanent, &land)
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect()
    }

    /// The caster's lands no other cost of the cast takes (CR 118.3). A cost
    /// that only taps a land leaves it.
    fn lands_free_of_other_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> Vec<String> {
        let mut decisions = decisions.clone();
        decisions.remove(KEPT_LANDS);
        let taken = self
            .casting_reserved_costs(card, controller_id, &decisions, targets)
            .into_iter()
            .filter(|cost| !cost.taps)
            .map(|cost| cost.instance_id)
            .collect::<BTreeSet<_>>();
        let mut lands = self.controlled_land_ids(controller_id);
        lands.retain(|instance_id| !taken.contains(instance_id));
        lands
    }
}
