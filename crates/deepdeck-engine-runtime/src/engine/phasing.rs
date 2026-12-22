//! Phasing (CR 702.26): the keyword's untap-step rule and indirect phasing.
//!
//! CR 702.26a: during each player's untap step, before permanents untap, the
//! phased-in permanents with phasing that player controls phase out while
//! the phased-out permanents that phased out under that player's control
//! phase in. CR 702.26g: the Auras, Equipment and Fortifications attached to
//! a permanent that phases out phase out with it ("indirectly"); they never
//! phase in by themselves but along with the permanent they are attached to.
//! CR 702.26h: an object that would phase out directly and indirectly at
//! once phases out indirectly.
//!
//! The phased-out status is the existing `phasedOut` flag every battlefield
//! reader already treats as nonexistence (CR 702.26b); this module adds only
//! the keyword's turn-structure rule and the attachment relation.

use super::*;

/// The flag of a permanent that phased out indirectly (CR 702.26g).
pub(super) const PHASED_OUT_INDIRECTLY: &str = "phasedOutIndirectly";

fn phased_out(permanent: &CardInstance) -> bool {
    permanent.flags.get("phasedOut").copied().unwrap_or(false)
}

impl GameEngine {
    /// CR 702.26a: the phased-in permanents with phasing `player_id`
    /// controls, read as that player's untap step begins (before anything
    /// phases in, so a permanent phasing in this step stays phased in).
    pub(in crate::engine) fn permanents_phasing_out_for(&self, player_id: &str) -> Vec<String> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.controller == player_id
                    && !phased_out(permanent)
                    && self.permanent_has_effective_keyword(permanent, "phasing")
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect()
    }

    /// Phases out the permanents of [`Self::permanents_phasing_out_for`].
    /// One attached (directly or through another attachment) to another
    /// member phases out indirectly with it instead (CR 702.26h).
    pub(in crate::engine) fn phase_out_phasing_permanents(&mut self, instance_ids: &[String]) {
        let members = instance_ids.iter().cloned().collect::<BTreeSet<_>>();
        for instance_id in instance_ids {
            if self.attached_within(instance_id, &members) {
                continue;
            }
            self.phase_out_permanent(instance_id);
        }
    }

    /// Whether `instance_id` is attached, directly or through a chain of
    /// attachments, to a member of `members`.
    fn attached_within(&self, instance_id: &str, members: &BTreeSet<String>) -> bool {
        let mut seen = BTreeSet::new();
        let mut current = instance_id.to_string();
        while seen.insert(current.clone()) {
            let Some(host) = self
                .permanent_position(&current)
                .and_then(|(player, index)| {
                    self.state.players[player].battlefield[index]
                        .attached_to
                        .clone()
                })
            else {
                return false;
            };
            if members.contains(&host) {
                return true;
            }
            current = host;
        }
        false
    }

    /// CR 702.26g: the phased-in permanents attached to `host_id` phase out
    /// with it, indirectly, and so do the permanents attached to them.
    pub(in crate::engine) fn phase_out_attachments_indirectly(&mut self, host_id: &str) {
        let attached = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.attached_to.as_deref() == Some(host_id) && !phased_out(permanent)
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        for instance_id in attached {
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                continue;
            };
            self.remove_prepared_spell_copy(&instance_id);
            // CR 506.4: a permanent that phases out leaves combat.
            self.remove_permanent_from_combat(&instance_id);
            let permanent = &mut self.state.players[player_index].battlefield[card_index];
            permanent.flags.insert("phasedOut".to_string(), true);
            permanent
                .flags
                .insert(PHASED_OUT_INDIRECTLY.to_string(), true);
            let controller = permanent.controller.clone();
            self.record_event(
                "permanentPhasedOut",
                Some(controller),
                Some(instance_id.clone()),
                json!({ "indirectly": true, "attachedTo": host_id }),
            );
            self.phase_out_attachments_indirectly(&instance_id);
        }
    }

    /// The battlefield position of a phased-out permanent, which every
    /// ordinary reader treats as nonexistent (CR 702.26b).
    pub(in crate::engine) fn phased_out_position(
        &self,
        instance_id: &str,
    ) -> Option<(usize, usize)> {
        self.state
            .players
            .iter()
            .enumerate()
            .find_map(|(player_index, player)| {
                player
                    .battlefield
                    .iter()
                    .position(|card| card.instance_id == instance_id && phased_out(card))
                    .map(|card_index| (player_index, card_index))
            })
    }

    /// CR 702.26g: the permanents that phased out indirectly with
    /// `host_id` phase in along with it, whoever controls them, and so do
    /// the ones that phased out indirectly with them.
    pub(in crate::engine) fn phase_in_indirect_attachments(
        &mut self,
        host_id: &str,
    ) -> Result<(), EngineError> {
        let attached = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.attached_to.as_deref() == Some(host_id)
                    && permanent
                        .flags
                        .get(PHASED_OUT_INDIRECTLY)
                        .copied()
                        .unwrap_or(false)
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        for instance_id in attached {
            // A phased-out permanent is treated as though it doesn't exist
            // (CR 702.26b), so `permanent_position` never finds it.
            let Some((player_index, card_index)) = self.phased_out_position(&instance_id) else {
                continue;
            };
            let permanent = &mut self.state.players[player_index].battlefield[card_index];
            permanent.flags.remove("phasedOut");
            permanent.flags.remove(PHASED_OUT_INDIRECTLY);
            let controller = permanent.controller.clone();
            self.record_event(
                "permanentPhasedIn",
                Some(controller),
                Some(instance_id.clone()),
                json!({ "indirectly": true, "attachedTo": host_id }),
            );
            self.ensure_prepared_spell_copy(&instance_id)?;
            self.phase_in_indirect_attachments(&instance_id)?;
        }
        Ok(())
    }
}
