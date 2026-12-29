//! Shared typed destination plans and physical/publication departure phases.
//! Destruction prevention belongs to destruction_batch, never to this domain.
use super::card_zone_transition::{
    ObjectTransitionReason, ObjectZone, OwnedMovementCard, reset_movement_card,
};
use super::replacement_pipeline::{
    GraveyardReplacement, GraveyardReplacementOrigin, ReplacedGraveyardZone, ReplacementProposal,
};
use super::*;

/// One replacement of a permanent's move to a graveyard: the exiles that
/// follow the object itself, and the graveyard-destination ones
/// (`replacement_pipeline.rs`). They compete for the same event (CR 616.1).
#[derive(Clone)]
pub(super) enum DepartureReplacement {
    /// `If a creature an opponent controls would die, exile it instead`,
    /// with the ability the replacement triggers.
    Dying {
        source: CardInstance,
        on_replaced: Option<Value>,
    },
    /// `If it would leave the battlefield, exile it instead` (unearth).
    LeavingBattlefield,
    /// `If that creature would die this turn, exile it instead`.
    DeathRule {
        modifier_kind: String,
    },
    Graveyard(GraveyardReplacement),
}
impl DepartureReplacement {
    fn is_plain_exile(&self) -> bool {
        match self {
            Self::Dying { on_replaced, .. } => on_replaced.is_none(),
            Self::LeavingBattlefield | Self::DeathRule { .. } => true,
            Self::Graveyard(replacement) => replacement.is_plain_exile(),
        }
    }

    /// Whether applying either produces the same event.
    pub(super) fn same_outcome(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Graveyard(left), Self::Graveyard(right)) => left.same_outcome(right),
            _ => self.is_plain_exile() && other.is_plain_exile(),
        }
    }
}
#[derive(Clone)]
pub(super) enum FrozenGraveyardDestination {
    EvaluateLive,
    Graveyard,
    Exile {
        replacement_source_id: String,
        replacement_controller_id: Option<String>,
    },
    /// A replacement that sends the object to another zone than its
    /// owner's graveyard, or exiles it with a reflexive ability
    /// (`replacement_pipeline.rs`).
    Replaced {
        replacement_source_id: String,
        replacement_controller_id: Option<String>,
        zone: ReplacedGraveyardZone,
        reflexive: Option<(CardInstance, Value)>,
        /// The source a replacement exile is linked to (CR 607.2a).
        link_source: Option<CardInstance>,
        /// Counters the replacement exile puts on the card (CR 122.6).
        exile_counters: Vec<(String, i32)>,
    },
}
#[derive(Clone)]
pub(super) enum PlannedGraveyardOutcome {
    DeathReplacedWithExile {
        source: CardInstance,
        on_replaced: Option<Value>,
    },
    LeavingBattlefieldReplacedWithExile,
    DeathReplacedByRuleModifier {
        modifier_kind: String,
    },
    MoveTo(FrozenGraveyardDestination),
}
#[derive(Clone)]
pub(super) struct PlannedGraveyardDeparture {
    pub(super) outcome: PlannedGraveyardOutcome,
    pub(super) consume_specific_graveyard_replacement: bool,
    pub(super) target_numeric_snapshot: Option<super::object_lki::PreparedTargetDeparture>,
}
#[derive(Clone, Copy)]
enum DepartureEvent {
    GraveyardMove,
    Exile,
}
pub(super) struct InstalledBattlefieldDeparture {
    pub(super) permanent: CardInstance,
    pub(super) destination: &'static str,
    was_earthbent: bool,
    event: DepartureEvent,
    observers: Vec<DepartureTriggerSource>,
}
impl InstalledBattlefieldDeparture {
    pub(super) fn died(&self) -> Option<CardInstance> {
        (self.destination == "graveyard").then(|| self.permanent.clone())
    }
}
#[derive(Clone, Copy)]
enum AfterDepartureEvent {
    LeavingReplacement,
    DeathRuleReplacement,
}
pub(super) struct InstalledGraveyardDeparture {
    pub(super) movement: Option<InstalledBattlefieldDeparture>,
    pub(super) on_replaced: Option<(CardInstance, Value)>,
    after_event: Option<AfterDepartureEvent>,
    /// `When you do, ...` of an applied graveyard-destination replacement
    /// (CR 603.12), published with the replacement's own event.
    reflexive: Option<(CardInstance, Value)>,
}
impl InstalledGraveyardDeparture {
    pub(super) fn died(&self) -> Option<CardInstance> {
        self.movement
            .as_ref()
            .and_then(InstalledBattlefieldDeparture::died)
    }
}
pub(super) fn exactly_one_or_none<T>(
    mut values: Vec<T>,
    ambiguity: impl FnOnce() -> EngineError,
) -> Result<Option<T>, EngineError> {
    if values.len() > 1 {
        return Err(ambiguity());
    }
    Ok(values.pop())
}
pub(super) use super::trigger_multiplicity::CapturedTriggerSource as DepartureTriggerSource;
impl GameEngine {
    pub(super) fn capture_battlefield_departure_trigger_sources(
        &self,
    ) -> Vec<DepartureTriggerSource> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let modifiers = self.battlefield_static_modifiers();
        self.state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| &player.battlefield)
            .filter(|source| !source.flags.get("phasedOut").copied().unwrap_or(false))
            .map(|source| {
                // Effective layer (CR 613.1f): granted triggered abilities are
                // captured with the printed ones, before the departure.
                let rules = self
                    .effective_rules_with_modifiers(source, &modifiers)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.battlefield_observer_rule_active(source, rule)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                DepartureTriggerSource {
                    source: source.clone(),
                    rules,
                    multiplicity: self
                        .capture_trigger_multiplicity_from_modifiers(source, &modifiers),
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub(super) fn plan_graveyard_departure(
        &self,
        permanent: &CardInstance,
        static_modifiers: &[(CardInstance, Value)],
    ) -> Result<PlannedGraveyardDeparture, EngineError> {
        self.plan_graveyard_departure_with(permanent, static_modifiers, None)
    }

    /// The exiles that follow a permanent about to go to a graveyard,
    /// whatever graveyard-destination replacement also applies.
    pub(super) fn propose_own_departure_replacements(
        &self,
        permanent: &CardInstance,
        static_modifiers: &[(CardInstance, Value)],
    ) -> Vec<ReplacementProposal<DepartureReplacement>> {
        let instance_id = permanent.instance_id.as_str();
        let mut proposals = static_modifiers
            .iter()
            .enumerate()
            .filter(|(_, (source, modifier))| {
                value_kind(modifier) == Some("exileOpponentCreatureInsteadOfDying")
                    && source.controller != permanent.controller
                    && modifier.get("where").map_or_else(
                        || self.permanent_is_creature(permanent),
                        |where_filter| {
                            self.permanent_matches_effective_filter(permanent, where_filter)
                        },
                    )
            })
            .map(|(ordinal, (source, modifier))| ReplacementProposal {
                id: format!("{}:dyingExile:{ordinal}", source.instance_id),
                source_id: source.instance_id.clone(),
                source_name: source.definition.name.clone(),
                program: DepartureReplacement::Dying {
                    source: source.clone(),
                    on_replaced: modifier.get("onReplaced").cloned(),
                },
            })
            .collect::<Vec<_>>();
        // An installed exile that follows the object is offered under the
        // object itself: its record names no source.
        let mut own = |id: String, program: DepartureReplacement| {
            proposals.push(ReplacementProposal {
                id,
                source_id: instance_id.to_string(),
                source_name: permanent.definition.name.clone(),
                program,
            });
        };
        for (ordinal, modifier) in self.state.rule_modifiers.iter().enumerate() {
            if value_kind(modifier) == Some("exileIfLeavesBattlefield")
                && modifier["cardInstanceId"].as_str() == Some(instance_id)
            {
                own(
                    format!("{instance_id}:leavingExile:{ordinal}"),
                    DepartureReplacement::LeavingBattlefield,
                );
            }
        }
        for (ordinal, modifier) in self.state.rule_modifiers.iter().enumerate() {
            let applies = match value_kind(modifier) {
                Some("exileIfWouldDie") => modifier["cardInstanceId"].as_str() == Some(instance_id),
                Some("exileIfDiesThisTurn") => {
                    modifier["instanceId"].as_str() == Some(instance_id)
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                }
                _ => false,
            };
            if applies {
                own(
                    format!("{instance_id}:deathExile:{ordinal}"),
                    DepartureReplacement::DeathRule {
                        modifier_kind: value_kind(modifier).unwrap_or_default().to_string(),
                    },
                );
            }
        }
        proposals
    }

    /// Every replacement of a permanent's move to its owner's graveyard, in
    /// precedence order.
    pub(super) fn propose_departure_replacements(
        &self,
        permanent: &CardInstance,
        static_modifiers: &[(CardInstance, Value)],
    ) -> Vec<ReplacementProposal<DepartureReplacement>> {
        let mut proposals = self.propose_own_departure_replacements(permanent, static_modifiers);
        proposals.extend(
            self.propose_graveyard_destination_replacements(
                permanent,
                &permanent.owner,
                static_modifiers,
            )
            .into_iter()
            .map(|proposal| ReplacementProposal {
                id: proposal.id,
                source_id: proposal.source_id,
                source_name: proposal.source_name,
                program: DepartureReplacement::Graveyard(proposal.program),
            }),
        );
        proposals
    }

    /// `plan_graveyard_departure` with the chooser of a CR 616.1 order
    /// between graveyard-destination replacements with different outcomes.
    pub(super) fn plan_graveyard_departure_with(
        &self,
        permanent: &CardInstance,
        static_modifiers: &[(CardInstance, Value)],
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<PlannedGraveyardDeparture, EngineError> {
        let proposals = self.propose_departure_replacements(permanent, static_modifiers);
        let selected = self.choose_departure_outcome(
            permanent,
            &proposals,
            DepartureReplacement::same_outcome,
            provider,
        )?;
        let (outcome, consume_specific_graveyard_replacement) = match selected {
            None => (
                PlannedGraveyardOutcome::MoveTo(FrozenGraveyardDestination::Graveyard),
                false,
            ),
            Some(proposal) => match proposal.program {
                DepartureReplacement::Dying {
                    source,
                    on_replaced,
                } => (
                    PlannedGraveyardOutcome::DeathReplacedWithExile {
                        source,
                        on_replaced,
                    },
                    false,
                ),
                DepartureReplacement::LeavingBattlefield => (
                    PlannedGraveyardOutcome::LeavingBattlefieldReplacedWithExile,
                    false,
                ),
                DepartureReplacement::DeathRule { modifier_kind } => (
                    PlannedGraveyardOutcome::DeathReplacedByRuleModifier { modifier_kind },
                    false,
                ),
                DepartureReplacement::Graveyard(replacement) => {
                    let consume_specific = matches!(
                        replacement.origin,
                        GraveyardReplacementOrigin::SpecificCard { .. }
                    );
                    let destination = if replacement.zone == ReplacedGraveyardZone::Exile
                        && replacement.reflexive.is_none()
                        && replacement.link_source.is_none()
                        && replacement.exile_counters.is_empty()
                    {
                        FrozenGraveyardDestination::Exile {
                            replacement_source_id: proposal.source_id,
                            replacement_controller_id: replacement.controller,
                        }
                    } else {
                        FrozenGraveyardDestination::Replaced {
                            replacement_source_id: proposal.source_id,
                            replacement_controller_id: replacement.controller,
                            zone: replacement.zone,
                            reflexive: replacement.reflexive,
                            link_source: replacement.link_source,
                            exile_counters: replacement.exile_counters,
                        }
                    };
                    (
                        PlannedGraveyardOutcome::MoveTo(destination),
                        consume_specific,
                    )
                }
            },
        };
        Ok(PlannedGraveyardDeparture {
            outcome,
            consume_specific_graveyard_replacement,
            target_numeric_snapshot: self.prepare_target_numeric_departure(&permanent.instance_id),
        })
    }
    #[cfg(test)]
    pub(super) fn install_permanent_graveyard_move(
        &mut self,
        instance_id: &str,
        destination: FrozenGraveyardDestination,
    ) -> Result<Option<InstalledBattlefieldDeparture>, EngineError> {
        self.install_permanent_graveyard_move_with(instance_id, destination, None, None)
    }

    /// Moves a permanent to its frozen destination. `provider` chooses
    /// between graveyard-destination replacements with different outcomes
    /// (CR 616.1) when the destination is evaluated here.
    pub(super) fn install_permanent_graveyard_move_with(
        &mut self,
        instance_id: &str,
        destination: FrozenGraveyardDestination,
        prepared_target_numeric: Option<super::object_lki::PreparedTargetDeparture>,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Option<InstalledBattlefieldDeparture>, EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(None);
        }
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield departure source disappeared"))?;
        // Freeze replacement policy while the outgoing source is still live.
        let live_destination = if matches!(&destination, FrozenGraveyardDestination::EvaluateLive) {
            let (player, index) = self
                .permanent_position(instance_id)
                .ok_or_else(|| EngineError::new("graveyard policy source disappeared"))?;
            let card = &self.state.players[player].battlefield[index];
            let owner_index = self.player_index(&card.owner)?;
            Some(self.prepare_graveyard_destination_with(owner_index, card, provider)?)
        } else {
            None
        };
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(None);
        };
        let was_earthbent = self.state.players[controller_index].battlefield[card_index]
            .flags
            .get("earthbent")
            .copied()
            .unwrap_or(false);
        let target_numeric_departure =
            self.target_numeric_departure_for_install(instance_id, prepared_target_numeric)?;
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let trigger_source = card.clone();
        reset_movement_card(&mut card, &movement_source)?;
        card.controller = card.owner.clone();
        let owner_index = self.player_index(&card.owner)?;
        let destination_name = match &destination {
            FrozenGraveyardDestination::EvaluateLive => live_destination
                .as_ref()
                .map_or("graveyard", |plan| plan.destination()),
            FrozenGraveyardDestination::Graveyard => "graveyard",
            FrozenGraveyardDestination::Exile { .. } => "exile",
            FrozenGraveyardDestination::Replaced { zone, .. } => zone.destination(),
        };
        match destination {
            FrozenGraveyardDestination::EvaluateLive => {
                let plan = live_destination.ok_or_else(|| {
                    EngineError::new("missing prepared live graveyard destination")
                })?;
                self.put_owned_card_into_prepared_graveyard(
                    owner_index,
                    OwnedMovementCard {
                        source: movement_source,
                        card,
                    },
                    plan,
                )?;
            }
            FrozenGraveyardDestination::Graveyard => {
                let actual = ObjectZone::Graveyard(card.owner.clone());
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &actual,
                    ObjectTransitionReason::Move,
                )?;
                self.state.players[owner_index].graveyard.push(card);
            }
            FrozenGraveyardDestination::Exile {
                replacement_source_id,
                replacement_controller_id,
            } => {
                let owner_id = self.state.players[owner_index].id.clone();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &ObjectZone::Exile,
                    ObjectTransitionReason::Move,
                )?;
                self.state.players[owner_index].exile.push(card);
                let mut details = json!({
                    "destination": "exile",
                    "replacementSourceId": replacement_source_id,
                });
                if let Some(replacement_controller_id) = replacement_controller_id {
                    details["replacementControllerId"] = Value::String(replacement_controller_id);
                }
                self.record_event(
                    "graveyardDestinationReplaced",
                    Some(owner_id),
                    Some(instance_id.to_string()),
                    details,
                );
            }
            FrozenGraveyardDestination::Replaced {
                replacement_source_id,
                replacement_controller_id,
                zone,
                // Published with the replacement event of the departure.
                reflexive: _,
                link_source,
                exile_counters,
            } => {
                let owner_id = self.state.players[owner_index].id.clone();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &zone.object_zone(&owner_id),
                    ObjectTransitionReason::Move,
                )?;
                // CR 122.6: the card enters exile with the counters.
                if zone == ReplacedGraveyardZone::Exile {
                    for (counter, count) in exile_counters {
                        *card.counters.entry(counter).or_insert(0) += count;
                    }
                }
                self.place_replaced_graveyard_card(owner_index, card, zone);
                if let Some(source) = link_source
                    && zone == ReplacedGraveyardZone::Exile
                {
                    self.register_linked_exiled_card(&source, instance_id)?;
                }
                self.record_event(
                    "graveyardDestinationReplaced",
                    Some(owner_id),
                    Some(instance_id.to_string()),
                    super::replacement_pipeline::graveyard_replacement_detail(
                        &replacement_source_id,
                        replacement_controller_id.as_deref(),
                        zone,
                    ),
                );
            }
        };
        Ok(Some(InstalledBattlefieldDeparture {
            permanent: trigger_source,
            destination: destination_name,
            was_earthbent,
            event: DepartureEvent::GraveyardMove,
            observers,
        }))
    }
    pub(super) fn install_permanent_exile_move(
        &mut self,
        instance_id: &str,
    ) -> Result<Option<InstalledBattlefieldDeparture>, EngineError> {
        self.install_permanent_exile_move_with_target_numeric(instance_id, None)
    }

    pub(super) fn install_permanent_exile_move_with_target_numeric(
        &mut self,
        instance_id: &str,
        prepared_target_numeric: Option<super::object_lki::PreparedTargetDeparture>,
    ) -> Result<Option<InstalledBattlefieldDeparture>, EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(None);
        }
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield exile source disappeared"))?;
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.state.rule_modifiers.retain(|modifier| {
            !(matches!(
                value_kind(modifier),
                Some("exileIfLeavesBattlefield" | "exileAtEndStep")
            ) && modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(None);
        };
        let was_earthbent = self.state.players[controller_index].battlefield[card_index]
            .flags
            .get("earthbent")
            .copied()
            .unwrap_or(false);
        let target_numeric_departure =
            self.target_numeric_departure_for_install(instance_id, prepared_target_numeric)?;
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let last_known = card.clone();
        reset_movement_card(&mut card, &movement_source)?;
        card.controller = card.owner.clone();
        let owner_index = self.player_index(&card.owner)?;
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &ObjectZone::Exile,
            ObjectTransitionReason::Move,
        )?;
        self.state.players[owner_index].exile.push(card);
        Ok(Some(InstalledBattlefieldDeparture {
            permanent: last_known,
            destination: "exile",
            was_earthbent,
            event: DepartureEvent::Exile,
            observers,
        }))
    }
    pub(super) fn publish_installed_battlefield_departure(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
        reason: &str,
    ) -> Result<(), EngineError> {
        self.publish_installed_battlefield_departure_with_sources(movement, reason, None)
    }

    pub(super) fn publish_installed_battlefield_departure_with_sources(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
        reason: &str,
        captured: Option<&[DepartureTriggerSource]>,
    ) -> Result<(), EngineError> {
        self.publish_installed_battlefield_departure_callbacks(movement, reason, captured, None)?;
        self.finish_battlefield_departure_continuation(movement)
    }

    pub(super) fn finish_battlefield_departure_continuation(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        if movement.was_earthbent {
            self.return_earthbent_card(&movement.permanent.instance_id, movement.destination)?;
        }
        Ok(())
    }

    pub(super) fn record_installed_battlefield_departure(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
        reason: &str,
    ) {
        let source = &movement.permanent;
        let instance_id = &source.instance_id;
        // Last-known characteristics (CR 603.10a, 608.2h): the effects
        // that applied to the permanent as it last existed decide whether it
        // was a creature (an animated land that dies).
        let was_creature = self.permanent_is_creature(source);
        match movement.event {
            DepartureEvent::GraveyardMove => {
                self.record_event(
                    match movement.destination {
                        "graveyard" => "permanentToGraveyard",
                        "hand" => "permanentReturned",
                        "library" => "permanentToLibrary",
                        _ => "permanentToExile",
                    },
                    None,
                    Some(instance_id.clone()),
                    json!({ "reason": reason }),
                );
                if movement.destination == "graveyard" {
                    // The token status is recorded too: a token ceases to
                    // exist after it dies (CR 111.7), so a later count of
                    // `nontoken creatures that died` reads it from the record.
                    self.record_event("permanentDied", Some(source.controller.clone()), Some(instance_id.clone()),
                        json!({ "reason": reason, "typeLine": source.definition.type_line.clone(), "wasCreature": was_creature, "wasToken": source.definition.is_token, "owner": source.owner.clone() }));
                }
            }
            DepartureEvent::Exile => {
                self.record_event(
                    "permanentExiled",
                    Some(source.controller.clone()),
                    Some(instance_id.clone()),
                    json!({ "typeLine": source.definition.type_line.clone() }),
                );
            }
        }
        self.record_permanent_left_battlefield(source, movement.destination, was_creature);
    }

    /// The one `permanentLeftBattlefield` record every battlefield departure
    /// writes (graveyard, exile, hand, library): the destination and the
    /// permanent's last known information (CR 608.2h), including the state
    /// atoms a later "if it was tapped / attacking / had a counter" reads.
    pub(super) fn record_permanent_left_battlefield(
        &mut self,
        last_known: &CardInstance,
        destination: &str,
        was_creature: bool,
    ) {
        self.record_event(
            "permanentLeftBattlefield",
            Some(last_known.controller.clone()),
            Some(last_known.instance_id.clone()),
            json!({
                "destination": destination,
                "typeLine": last_known.definition.type_line.clone(),
                "wasCreature": was_creature,
                "owner": last_known.owner.clone(),
                "lastKnownState": self.departure_state_record(last_known),
            }),
        );
    }

    pub(super) fn publish_installed_battlefield_leave_triggers(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
        captured_sources: Option<&[DepartureTriggerSource]>,
        captured_power: Option<i32>,
    ) {
        let source = &movement.permanent;
        self.enqueue_permanent_left_triggers_with_sources(
            source,
            movement.destination,
            captured_sources.unwrap_or(&movement.observers),
            captured_power,
        );
    }

    pub(super) fn cleanup_installed_battlefield_departure(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
    ) {
        if self.check_quantity_failure().is_err() {
            return;
        }
        let instance_id = &movement.permanent.instance_id;
        self.handle_attachment_target_left(instance_id);
        if self.check_quantity_failure().is_err() {
            return;
        }
        self.refresh_control_effects();
    }

    pub(super) fn publish_installed_battlefield_departure_callbacks(
        &mut self,
        movement: &InstalledBattlefieldDeparture,
        reason: &str,
        captured_sources: Option<&[DepartureTriggerSource]>,
        captured_power: Option<i32>,
    ) -> Result<(), EngineError> {
        self.record_installed_battlefield_departure(movement, reason);
        if movement.destination == "graveyard" {
            self.enqueue_cards_entered_graveyard_triggers_from(
                &movement.permanent.owner,
                std::slice::from_ref(&movement.permanent),
                "battlefield",
            );
            self.check_quantity_failure()?;
        }
        self.publish_installed_battlefield_leave_triggers(
            movement,
            captured_sources,
            captured_power,
        );
        self.check_quantity_failure()?;
        self.cleanup_installed_battlefield_departure(movement);
        self.check_quantity_failure()?;
        Ok(())
    }
    pub(super) fn commit_permanent_graveyard_move_with_sources(
        &mut self,
        instance_id: &str,
        reason: &str,
        destination: FrozenGraveyardDestination,
        captured: Option<&[DepartureTriggerSource]>,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Option<CardInstance>, EngineError> {
        let Some(movement) =
            self.install_permanent_graveyard_move_with(instance_id, destination, None, provider)?
        else {
            return Ok(None);
        };
        let died = movement.died();
        self.publish_installed_battlefield_departure_with_sources(&movement, reason, captured)?;
        Ok(died)
    }
    /// Removes the one-shot death exiles of `modifier_kind` that name this
    /// object: identical ones produced the one exile together.
    pub(super) fn consume_death_rule_modifier(&mut self, instance_id: &str, modifier_kind: &str) {
        let turn_number = self.state.turn_number;
        self.state.rule_modifiers.retain(|modifier| {
            let applies = value_kind(modifier) == Some(modifier_kind)
                && match modifier_kind {
                    "exileIfWouldDie" => modifier["cardInstanceId"].as_str() == Some(instance_id),
                    "exileIfDiesThisTurn" => {
                        modifier["instanceId"].as_str() == Some(instance_id)
                            && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number))
                    }
                    _ => false,
                };
            !applies
        });
    }

    pub(super) fn install_planned_graveyard_departure(
        &mut self,
        permanent: &CardInstance,
        plan: &PlannedGraveyardDeparture,
        reason: &str,
    ) -> Result<InstalledGraveyardDeparture, EngineError> {
        let instance_id = &permanent.instance_id;
        if plan.consume_specific_graveyard_replacement {
            self.state.rule_modifiers.retain(|modifier| {
                !(value_kind(modifier) == Some("exileSpecificCardInsteadOfGraveyard")
                    && modifier["cardInstanceId"].as_str() == Some(instance_id.as_str()))
            });
        }
        let mut on_replaced = None;
        let mut after_event = None;
        let mut reflexive = None;
        let movement = match &plan.outcome {
            PlannedGraveyardOutcome::DeathReplacedWithExile {
                source,
                on_replaced: ability,
            } => {
                self.record_event(
                    "deathReplacedWithExile",
                    None,
                    Some(instance_id.clone()),
                    json!({ "reason": reason }),
                );
                let movement = self.install_permanent_exile_move_with_target_numeric(
                    instance_id,
                    plan.target_numeric_snapshot.clone(),
                )?;
                if let Some(ability) = ability {
                    on_replaced = Some((source.clone(), ability.clone()));
                }
                movement
            }
            PlannedGraveyardOutcome::LeavingBattlefieldReplacedWithExile => {
                after_event = Some(AfterDepartureEvent::LeavingReplacement);
                self.install_permanent_exile_move_with_target_numeric(
                    instance_id,
                    plan.target_numeric_snapshot.clone(),
                )?
            }
            PlannedGraveyardOutcome::DeathReplacedByRuleModifier { modifier_kind } => {
                self.consume_death_rule_modifier(instance_id, modifier_kind);
                after_event = Some(AfterDepartureEvent::DeathRuleReplacement);
                self.install_permanent_exile_move_with_target_numeric(
                    instance_id,
                    plan.target_numeric_snapshot.clone(),
                )?
            }
            PlannedGraveyardOutcome::MoveTo(destination) => {
                if let FrozenGraveyardDestination::Replaced {
                    reflexive: ability, ..
                } = destination
                {
                    reflexive = ability.clone();
                }
                self.install_permanent_graveyard_move_with(
                    instance_id,
                    destination.clone(),
                    plan.target_numeric_snapshot.clone(),
                    None,
                )?
            }
        };
        // A replacement that did not apply (the object already left)
        // creates no reflexive ability (CR 603.12).
        if movement.is_none() {
            reflexive = None;
        }
        Ok(InstalledGraveyardDeparture {
            movement,
            on_replaced,
            after_event,
            reflexive,
        })
    }
    pub(super) fn publish_installed_graveyard_departure(
        &mut self,
        installed: &InstalledGraveyardDeparture,
        reason: &str,
    ) -> Result<(), EngineError> {
        self.publish_installed_graveyard_departure_with_sources(installed, reason, None)
    }

    pub(super) fn publish_installed_graveyard_departure_with_sources(
        &mut self,
        installed: &InstalledGraveyardDeparture,
        reason: &str,
        captured: Option<&[DepartureTriggerSource]>,
    ) -> Result<(), EngineError> {
        let Some(movement) = &installed.movement else {
            return Ok(());
        };
        self.publish_installed_battlefield_departure_with_sources(movement, reason, captured)?;
        self.publish_graveyard_departure_replacement_event(installed, reason);
        Ok(())
    }

    pub(super) fn publish_graveyard_departure_replacement_event(
        &mut self,
        installed: &InstalledGraveyardDeparture,
        reason: &str,
    ) {
        let Some(movement) = &installed.movement else {
            return;
        };
        self.publish_graveyard_replacement_reflexive(installed.reflexive.clone());
        match installed.after_event {
            Some(AfterDepartureEvent::LeavingReplacement) => self.record_event(
                "zoneChangeReplacedByExile",
                None,
                Some(movement.permanent.instance_id.clone()),
                json!({ "intendedDestination": "graveyard" }),
            ),
            Some(AfterDepartureEvent::DeathRuleReplacement) => self.record_event(
                "deathReplacedByExile",
                None,
                Some(movement.permanent.instance_id.clone()),
                json!({ "reason": reason }),
            ),
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "battlefield_departure_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "battlefield_zone_writer_tests.rs"]
mod zone_writer_tests;
