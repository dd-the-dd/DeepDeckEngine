//! `unattach OBJECT` (CR 701.3, 301.5c): an attached permanent becomes
//! attached to nothing and stays on the battlefield. An unattached Equipment
//! or Fortification stays where it is; an Aura attached to nothing is put
//! into its owner's graveyard by the state-based action of CR 704.5m. An
//! object that is attached to nothing is unchanged and no event happens.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
use super::super::*;

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(match value_kind(effect) {
        Some("unattachPermanent") => {
            target_reference_supported(&effect["permanent"])
                || object_expression_supported(&effect["permanent"])
        }
        _ => false,
    })
}

impl GameEngine {
    pub(super) fn execute_attachment_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        _provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        if value_kind(effect) != Some("unattachPermanent") {
            return Err(EngineError::new(format!(
                "unsupported effect reached execution: {}",
                value_kind(effect).unwrap_or("missingKind")
            )));
        }
        let mut instance_ids = match value_kind(&effect["permanent"]) {
            Some("self" | "abilitySource") => vec![stack_object.card.instance_id.clone()],
            _ => self
                .resolve_runtime_object_ids(&effect["permanent"], stack_object, bindings, decisions)
                .unwrap_or_default(),
        };
        if instance_ids.is_empty()
            && let Some(TargetRef::Permanent { instance_id }) =
                self.resolve_target(&effect["permanent"], stack_object, bindings)
        {
            instance_ids.push(instance_id);
        }
        for instance_id in instance_ids {
            self.unattach_permanent(&instance_id);
        }
        Ok(true)
    }

    /// The permanent becomes attached to nothing and stays on the battlefield.
    fn unattach_permanent(&mut self, instance_id: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        let permanent = &mut self.state.players[player_index].battlefield[card_index];
        let Some(host) = permanent.attached_to.take() else {
            return;
        };
        let controller = permanent.controller.clone();
        self.record_event(
            "permanentUnattached",
            Some(controller),
            Some(instance_id.to_string()),
            json!({ "from": host }),
        );
        // CR 701.3d: the attachment became unattached from its host.
        self.publish_attachment_changed(instance_id, Some(&host), None);
    }

    /// Whether `host` is protected from the Equipment or Fortification
    /// `attachment`, which then can't be attached to it (CR 702.16d). Auras
    /// have their own rule (`illegally_attached_auras`).
    pub(in crate::engine) fn protection_unattaches(
        &self,
        host: &CardInstance,
        attachment: &CardInstance,
    ) -> bool {
        let type_line = &attachment.definition.type_line;
        (type_line_contains(type_line, "Equipment")
            || type_line_contains(type_line, "Fortification"))
            && !type_line_contains(type_line, "Aura")
            && (self.permanent_is_protected_from_card(host, &attachment.definition)
                || self.permanent_is_protected_from_player(host, &attachment.controller))
    }

    /// CR 704.5n: every Equipment and Fortification attached to a permanent
    /// protected from it becomes unattached. Whether any did.
    pub(in crate::engine) fn unattach_from_protected_permanents(&mut self) -> bool {
        let unattached = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|attachment| !attachment.flags.get("phasedOut").copied().unwrap_or(false))
            .filter(|attachment| {
                attachment
                    .attached_to
                    .as_deref()
                    .and_then(|host_id| self.permanent_position(host_id))
                    .is_some_and(|(player_index, card_index)| {
                        let host = &self.state.players[player_index].battlefield[card_index];
                        !host.flags.get("phasedOut").copied().unwrap_or(false)
                            && self.protection_unattaches(host, attachment)
                    })
            })
            .map(|attachment| attachment.instance_id.clone())
            .collect::<Vec<_>>();
        for instance_id in &unattached {
            self.unattach_permanent(instance_id);
        }
        !unattached.is_empty()
    }
}
