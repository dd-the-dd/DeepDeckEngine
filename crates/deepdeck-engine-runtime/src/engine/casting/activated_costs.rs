//! Non-mana activated-ability costs: discard, move, exile, sacrifice and
//! return costs.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn activated_cost_target_ids(rule: &Value) -> Vec<String> {
        rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|cost| match value_kind(cost) {
                Some(
                    "sacrificePermanent"
                    | "putCounters"
                    | "returnPermanentToOwnersHand"
                    | "exileObject",
                ) => cost["permanent"]["id"]
                    .as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| cost["object"]["id"].as_str().map(ToOwned::to_owned)),
                Some("discardCard" | "revealCard") => {
                    cost["card"]["id"].as_str().map(ToOwned::to_owned)
                }
                Some("chosenObjectsCost") => cost["choice"].as_str().map(ToOwned::to_owned),
                Some("tap") if value_kind(&cost["object"]) == Some("chosenTarget") => {
                    cost["object"]["id"].as_str().map(ToOwned::to_owned)
                }
                Some("move") => cost["objects"]["id"].as_str().map(ToOwned::to_owned),
                _ => None,
            })
            .collect()
    }

    pub(in crate::engine) fn activated_effect_targets(
        rule: &Value,
        targets: &BTreeMap<String, TargetRef>,
    ) -> BTreeMap<String, TargetRef> {
        let cost_target_ids = Self::activated_cost_target_ids(rule);
        targets
            .iter()
            .filter(|(target_id, _)| {
                !cost_target_ids.iter().any(|cost_choice_id| {
                    target_id.as_str() == cost_choice_id
                        || target_id.starts_with(&format!("{cost_choice_id}:"))
                }) && !casting_payment_schema::chosen_for_a_cost(rule, target_id)
            })
            .map(|(target_id, target)| (target_id.clone(), target.clone()))
            .collect()
    }

    pub(in crate::engine) fn apply_activated_discard_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("discardCard"))
        {
            if value_kind(&cost["card"]) == Some("self") {
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("activated discard source is missing"))?;
                if cycling_activation(rule) {
                    self.discard_card_as_cost_unpublished_with(
                        &action.player_id,
                        instance_id,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                } else {
                    self.discard_card_as_cost_with(
                        &action.player_id,
                        instance_id,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                }
                continue;
            }
            let target_id = cost["card"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("activated discard cost has no card id"))?;
            let instance_id = action
                .targets
                .get(target_id)
                .and_then(|target| match target {
                    TargetRef::Card { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("activated discard cost card is missing"))?;
            self.discard_card_as_cost_with(
                &action.player_id,
                &instance_id,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(())
    }

    /// Pays `move` costs: the declared cards leave the payer's hand or
    /// graveyard for exile. All chosen cards are checked before any moves.
    pub(in crate::engine) fn apply_activated_move_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("move"))
        {
            let from_zone = value_kind(&cost["from"])
                .filter(|zone| matches!(*zone, "graveyard" | "hand"))
                .ok_or_else(|| EngineError::new("move cost has an unsupported source"))?;
            if value_kind(&cost["to"]) != Some("exile") {
                return Err(EngineError::new("move cost has an unsupported destination"));
            }
            let choice_id = cost["objects"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("move cost has no object choice"))?;
            let mut selected = action
                .targets
                .iter()
                .filter(|(target_id, _)| {
                    target_id.as_str() == choice_id
                        || target_id.starts_with(&format!("{choice_id}:"))
                })
                .filter_map(|(_, target)| match target {
                    TargetRef::Card { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            selected.sort();
            selected.dedup();
            if selected.is_empty() {
                return Err(EngineError::new("move cost object choice is missing"));
            }
            let source_cards = match from_zone {
                "graveyard" => &self.state.players[player_index].graveyard,
                "hand" => &self.state.players[player_index].hand,
                _ => unreachable!("source zone was checked above"),
            };
            if selected.iter().any(|instance_id| {
                !source_cards
                    .iter()
                    .any(|card| card.instance_id == *instance_id)
            }) {
                return Err(EngineError::new(
                    "move cost objects left their required zone",
                ));
            }
            for instance_id in selected {
                if !self.move_card_to_exile(&instance_id, from_zone, &action.player_id, "cost")? {
                    return Err(EngineError::new("move cost could not be paid"));
                }
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_activated_exile_source_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
    ) -> Result<(), EngineError> {
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("exileSource"))
        {
            let instance_id = action
                .card_instance_id
                .as_deref()
                .ok_or_else(|| EngineError::new("activated exile source is missing"))?;
            match cost["zone"].as_str() {
                Some("battlefield") => {
                    let Some((source_player, source_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "activated exile source left the battlefield",
                        ));
                    };
                    if self.state.players[source_player].battlefield[source_index].controller
                        != action.player_id
                    {
                        return Err(EngineError::new(
                            "activated exile source is not controlled by the player",
                        ));
                    }
                    self.exile_permanent(instance_id)?;
                }
                Some("hand" | "graveyard") => {
                    let player_index = self.player_index(&action.player_id)?;
                    let source_zone = cost["zone"].as_str().unwrap_or_default();
                    let card_index = if source_zone == "hand" {
                        self.state.players[player_index]
                            .hand
                            .iter()
                            .position(|card| card.instance_id == instance_id)
                    } else {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .position(|card| card.instance_id == instance_id)
                    }
                    .ok_or_else(|| {
                        EngineError::new("activated exile source left its declared zone")
                    })?;
                    let mut card =
                        self.take_zone_card_for_movement(player_index, source_zone, card_index)?;
                    let owner_index = self.player_index(&card.owner)?;
                    card.controller = card.owner.clone();
                    self.put_owned_card_into_exile(owner_index, card)?;
                    self.record_event(
                        "cardExiled",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "from": source_zone, "reason": "cost" }),
                    );
                    if source_zone == "graveyard" {
                        self.enqueue_cards_left_graveyard_triggers(
                            &action.player_id,
                            &[instance_id.to_string()],
                        );
                    }
                }
                _ => return Err(EngineError::new("unsupported activated exile source zone")),
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_activated_exile_object_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
    ) -> Result<(), EngineError> {
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("exileObject"))
        {
            let target_id = cost["object"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("activated exile cost has no object id"))?;
            let instance_id = action
                .targets
                .get(target_id)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("activated exile cost permanent is missing"))?;
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                return Err(EngineError::new(
                    "activated exile cost permanent left the battlefield",
                ));
            };
            if self.state.players[player_index].battlefield[card_index].controller
                != action.player_id
            {
                return Err(EngineError::new(
                    "activated exile cost permanent is not controlled by the player",
                ));
            }
            self.exile_permanent(&instance_id)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_activated_sacrifice_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("sacrificePermanent"))
        {
            if value_kind(&cost["permanent"]) == Some("self") {
                self.move_permanent_to_graveyard_with(
                    action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("sacrifice cost source is missing"))?,
                    "sacrificed",
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
                continue;
            }
            let target_id = cost["permanent"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("activated sacrifice cost has no target id"))?;
            let instance_id = action
                .targets
                .get(target_id)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("activated sacrifice cost target is missing"))?;
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                return Err(EngineError::new(
                    "activated sacrifice cost permanent is no longer on the battlefield",
                ));
            };
            if self.state.players[player_index].battlefield[card_index].controller
                != action.player_id
            {
                return Err(EngineError::new(
                    "cannot sacrifice a permanent controlled by another player",
                ));
            }
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_activated_return_costs(
        &mut self,
        action: &LegalAction,
        rule: &Value,
    ) -> Result<(), EngineError> {
        let mut selected = BTreeSet::new();
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("returnPermanentToOwnersHand"))
        {
            let instance_id = if value_kind(&cost["permanent"]) == Some("self") {
                action
                    .card_instance_id
                    .clone()
                    .ok_or_else(|| EngineError::new("return cost source is missing"))?
            } else {
                let target_id = cost["permanent"]["id"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("return cost has no permanent id"))?;
                action
                    .targets
                    .get(target_id)
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .ok_or_else(|| EngineError::new("return cost permanent is missing"))?
            };
            if !selected.insert(instance_id.clone()) {
                return Err(EngineError::new(
                    "the same permanent cannot pay a return cost twice",
                ));
            }
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                return Err(EngineError::new(
                    "return cost permanent is no longer on the battlefield",
                ));
            };
            if self.state.players[player_index].battlefield[card_index].controller
                != action.player_id
            {
                return Err(EngineError::new(
                    "cannot return a permanent controlled by another player as a cost",
                ));
            }
            self.return_permanent_to_hand(&instance_id)?;
        }
        Ok(())
    }
}
