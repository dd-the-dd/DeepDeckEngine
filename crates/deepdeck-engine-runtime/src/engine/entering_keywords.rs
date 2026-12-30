//! Keyword abilities a permanent enters with (CR 614.1c: `it enters with
//! two +1/+1 counters on it and with haste`).
//!
//! The entering replacement gives the new object the keyword abilities as
//! part of the object that enters; they stay with that object while it is on
//! the battlefield and leave with it (CR 400.7). They are written into the
//! entering object's own rules, like the keywords an entering copy grants.

use super::*;

/// `grantEnteringKeywords {keywords}`: a non-empty list of runtime keyword
/// kinds.
pub(super) fn grant_entering_keywords_supported(operation: &Value) -> bool {
    operation["keywords"].as_array().is_some_and(|keywords| {
        !keywords.is_empty()
            && keywords.iter().all(|keyword| {
                keyword
                    .as_str()
                    .is_some_and(|kind| keyword_kind_supported(&json!({ "kind": kind })))
            })
    })
}

/// CR 702.150a (compleated): the loyalty counters a planeswalker with
/// compleated enters without: two for each Phyrexian mana symbol of its cost
/// its caster paid with life. The cast's own mana-payment receipt
/// (`phyrexianManaPayment.lifePaid`, two life per symbol, CR 107.4f) is the
/// only evidence; an entry that was not cast supplies none and loses none.
pub(super) fn compleated_loyalty_reduction(
    card: &CardDefinition,
    cast_decisions: &BTreeMap<String, Value>,
) -> i32 {
    let compleated = card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("keywordAbility")
            && value_kind(&rule["ability"]) == Some("compleated")
    });
    if !compleated {
        return 0;
    }
    let life_paid = cast_decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|payment| value_kind(payment) == Some("phyrexianManaPayment"))
        .filter_map(|payment| integer_value(&payment["lifePaid"]))
        .filter(|life| *life > 0)
        .fold(0_i32, i32::saturating_add);
    let symbols = life_paid / 2;
    symbols.saturating_mul(2)
}

/// `grantEnteringAbilities {abilities}`: complete compiled abilities the
/// object enters with (`and with "Pay 3 life: Regenerate this creature."`),
/// each one an executable rule of its own.
pub(super) fn grant_entering_abilities_supported(operation: &Value) -> bool {
    operation["abilities"].as_array().is_some_and(|abilities| {
        !abilities.is_empty()
            && abilities.iter().all(|ability| {
                matches!(
                    value_kind(ability),
                    Some("triggeredAbility" | "activatedAbility" | "manaAbility" | "staticAbility")
                ) && rule_supported(ability)
            })
    })
}

/// Writes the quoted abilities into the entering object's rules.
pub(super) fn grant_entering_abilities(card: &mut CardInstance, operation: &Value) {
    for ability in operation["abilities"].as_array().into_iter().flatten() {
        card.definition.printed_rules_mut().push(ability.clone());
    }
}

/// Writes the keyword abilities into the entering object's rules.
pub(super) fn grant_entering_keywords(card: &mut CardInstance, operation: &Value) {
    for keyword in operation["keywords"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        card.definition.printed_rules_mut().push(json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": keyword },
        }));
    }
}

/// The entering objects chosen for a counted entry action (CR 614.12,
/// 702.82a, 702.38a): `any number of` permanents its controller controls
/// or cards in its controller's hand, matching the shared object filter.
pub(super) fn choose_entry_objects_supported(decision: &Value) -> bool {
    // A stated `excludesSimultaneouslyEntering` (CR 702.38a) restates the
    // exclusion every entry choice applies (`simultaneous_entry_frame`).
    let exclusion = &decision["excludesSimultaneouslyEntering"];
    if !(exclusion.is_null() || exclusion.is_boolean()) {
        return false;
    }
    match decision["zone"].as_str() {
        Some("battlefield") => card_filter_supported(&decision["where"]),
        // A printed characteristic (`creature cards`), or a share with the
        // entering permanent.
        Some("hand") => {
            card_filter_supported(&decision["where"])
                || object_predicate_eval::resolution_card_share_filter_supported(&decision["where"])
        }
        _ => false,
    }
}

/// `sacrificeEntryChoices` / `revealEntryChoices` / `discardEntryChoices
/// {decisionId, result}`: performs the counted action on the chosen objects
/// and records how many it affected under `result` for the entering state
/// that restates it.
pub(super) fn entry_counted_action_supported(operation: &Value) -> bool {
    operation["decisionId"].is_string() && operation["result"].is_string()
}

impl GameEngine {
    /// The replacement's own source while the permanent enters: the entering
    /// card, controlled by its entering controller (CR 614.12).
    pub(in crate::engine) fn entering_replacement_source(
        card: &CardInstance,
        decision_id: &str,
    ) -> StackObject {
        StackObject {
            id: format!("entryReplacement:{}:{decision_id}", card.instance_id),
            controller: card.controller.clone(),
            card: card.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("replacementEffect".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        }
    }

    /// The candidates of `chooseEntryObjects`: the controller's matching
    /// permanents, or the matching cards in the controller's hand. A share
    /// with `it` reads the entering card (its last known information as
    /// the replacement's source, CR 608.2h). The entering card itself is in
    /// neither zone, so it is never a candidate (CR 702.38a); neither is any
    /// other card of the batch entering at the same time, even while the
    /// runtime still holds it in its previous zone (CR 614.12, 702.38a).
    fn entry_object_candidates(
        &self,
        card: &CardInstance,
        decision: &Value,
        decision_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<String>, EngineError> {
        let player_index = self.player_index(&card.controller)?;
        let player = &self.state.players[player_index];
        Ok(match decision["zone"].as_str() {
            // A permanent is stored under its owner's battlefield; the
            // controller's permanents include ones it gained control of.
            Some("battlefield") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|permanent| permanent.controller == card.controller)
                .filter(|permanent| {
                    !self
                        .simultaneous_entry_frame
                        .contains(&permanent.instance_id)
                })
                .filter(|permanent| {
                    self.permanent_matches_effective_filter(permanent, &decision["where"])
                })
                .map(|permanent| permanent.instance_id.clone())
                .collect(),
            Some("hand") => {
                let source = Self::entering_replacement_source(card, decision_id);
                let prepared = self.prepare_runtime_object_filter(
                    &decision["where"],
                    &source,
                    &BTreeMap::new(),
                    decisions,
                )?;
                player
                    .hand
                    .iter()
                    .filter(|candidate| candidate.instance_id != card.instance_id)
                    .filter(|candidate| {
                        !self
                            .simultaneous_entry_frame
                            .contains(&candidate.instance_id)
                    })
                    .filter(|candidate| {
                        self.card_matches_prepared_share_filter(
                            &candidate.definition,
                            &prepared,
                            decisions,
                        )
                    })
                    .map(|candidate| candidate.instance_id.clone())
                    .collect()
            }
            _ => return Err(EngineError::new("unsupported entry object zone")),
        })
    }

    /// Asks the entering permanent's controller for any number of the
    /// candidates (none included).
    pub(super) fn choose_entry_objects_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let candidates = self.entry_object_candidates(card, decision, decision_id, decisions)?;
        let maximum = candidates.len();
        let choice = ObjectChoice {
            decision_id: decision_id.to_string(),
            candidates,
            minimum: 0,
            maximum,
            constraints: Vec::new(),
            prompt: "Choose any number of objects.".to_string(),
        };
        let selections = match choice.sets(SetOrder::MostFirst) {
            ObjectSets::Listed(selections) => selections,
            ObjectSets::Asked => {
                return self.ask_entry_object_set(card, &choice, decisions, provider);
            }
        };
        let options = selections
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {} entering object(s)", selection.len()),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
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
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        decisions.insert(
            decision_id.to_string(),
            choice
                .decisions
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        Ok(())
    }

    /// Asks the entering permanent's controller for one set among too many to
    /// be listed.
    pub(super) fn ask_entry_object_set(
        &self,
        card: &CardInstance,
        choice: &ObjectChoice,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("replacement:{}:{}", card.instance_id, choice.decision_id),
            kind: DecisionKind::ReplacementChoice,
            player_id: card.controller.clone(),
            source_card: Some(card.clone()),
            source_card_instance_id: Some(card.instance_id.clone()),
            choice: None,
            options: Vec::new(),
        };
        let chosen = self.ask_object_set(request, choice, SetOrder::MostFirst, provider)?;
        decisions.insert(choice.decision_id.clone(), json!(chosen));
        Ok(())
    }

    /// Sacrifices (CR 701.21a), reveals (CR 701.16a) or discards (CR 701.9a)
    /// the chosen objects and returns how many the action affected: a
    /// permanent that can't be sacrificed is not counted (CR 608.2c `this
    /// way`).
    pub(super) fn apply_entry_counted_action(
        &mut self,
        card: &CardInstance,
        operation: &Value,
        decisions: &BTreeMap<String, Value>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<i64, EngineError> {
        let decision_id = operation["decisionId"].as_str().unwrap_or_default();
        let chosen = decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .ok_or_else(|| EngineError::new("entry object choice is missing"))?
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let source = Self::entering_replacement_source(card, decision_id);
        let affected = match value_kind(operation) {
            Some("discardEntryChoices") => self.discard_entry_choices(
                card,
                chosen,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?,
            Some("sacrificeEntryChoices") => self.sacrifice_effect_collection_with(
                chosen,
                &[card.controller.clone()],
                &source,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?,
            Some("revealEntryChoices") => {
                let player_index = self.player_index(&card.controller)?;
                let revealed = chosen
                    .into_iter()
                    .filter(|id| {
                        self.state.players[player_index]
                            .hand
                            .iter()
                            .any(|candidate| &candidate.instance_id == id)
                    })
                    .collect::<Vec<_>>();
                if !revealed.is_empty() {
                    self.record_event(
                        "cardsRevealed",
                        Some(card.controller.clone()),
                        Some(card.instance_id.clone()),
                        json!({ "cardIds": revealed, "stackId": source.id }),
                    );
                }
                revealed
            }
            _ => return Err(EngineError::new("unsupported entry counted action")),
        };
        i64::try_from(affected.len()).map_err(|_| EngineError::new("entry count overflow"))
    }

    /// CR 614.12, 701.9a: the entering permanent's controller discards the
    /// chosen cards of their hand as one simultaneous event. Every
    /// destination (madness, a graveyard replacement) is prepared before the
    /// first card moves. Returns the cards actually discarded.
    fn discard_entry_choices(
        &mut self,
        card: &CardInstance,
        chosen: Vec<String>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Vec<String>, EngineError> {
        let player_index = self.player_index(&card.controller)?;
        let mut discards = Vec::new();
        for id in chosen {
            if self.state.players[player_index]
                .hand
                .iter()
                .any(|candidate| candidate.instance_id == id)
            {
                let destination = self.prepare_discard_destination_with(
                    &id,
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
                discards.push((id, destination));
            }
        }
        let scope = self.begin_event_batch();
        let discarded = self.commit_entry_discards(card, player_index, discards);
        self.end_event_batch(scope);
        discarded
    }

    fn commit_entry_discards(
        &mut self,
        card: &CardInstance,
        player_index: usize,
        discards: Vec<(
            String,
            super::card_zone_transition::PreparedGraveyardDestination,
        )>,
    ) -> Result<Vec<String>, EngineError> {
        let mut discarded = Vec::with_capacity(discards.len());
        for (id, destination) in discards {
            let card_index = self.state.players[player_index]
                .hand
                .iter()
                .position(|candidate| candidate.instance_id == id)
                .ok_or_else(|| EngineError::new("entry discard left the hand"))?;
            let moved = self.take_zone_card_for_movement(player_index, "hand", card_index)?;
            self.put_owned_card_into_prepared_graveyard(player_index, moved, destination)?;
            self.record_event(
                "cardDiscarded",
                Some(card.controller.clone()),
                Some(id.clone()),
                json!({
                    "reason": "entryReplacement",
                    "sourceControllerId": card.controller,
                }),
            );
            self.enqueue_card_discarded_triggers(&card.controller);
            discarded.push(id);
        }
        Ok(discarded)
    }
}
