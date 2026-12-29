//! Banding (CR 702.22): attacking bands, blocked as a group.
//!
//! As attackers are declared, each option of a creature that may join a
//! creature already declared is offered again with that band, so a band grows
//! one creature at a time and stays legal at each step: creatures with
//! banding and up to one without (CR 702.22c), attacking the same player or
//! permanent (CR 702.22d). The bands live in the combat state and outlast the
//! ability itself (CR 702.22e). Who divides combat damage is read in the
//! combat damage step (`damage.rs`, CR 702.22j-k).
use super::super::*;

/// The attack option's decision: a creature of the band the attacker joins.
const JOINS_BAND_OF: &str = "attacksInBandWith";

impl GameEngine {
    fn has_banding(&self, instance_id: &str) -> bool {
        self.permanent_position(instance_id)
            .is_some_and(|(player_index, card_index)| {
                self.permanent_has_keyword(
                    &self.state.players[player_index].battlefield[card_index],
                    "banding",
                )
            })
    }

    pub(in crate::engine) fn any_has_banding(&self, instance_ids: &[String]) -> bool {
        instance_ids.iter().any(|id| self.has_banding(id))
    }

    /// The creatures attacking in a band with `attacker_id`, itself
    /// included; `attacker_id` alone when it is in no band.
    pub(in crate::engine) fn attacking_band_of(&self, attacker_id: &str) -> Vec<String> {
        self.state
            .combat
            .bands
            .iter()
            .find(|band| band.iter().any(|member| member == attacker_id))
            .cloned()
            .unwrap_or_else(|| vec![attacker_id.to_string()])
    }

    /// CR 702.22c-d: offers each declared-attacker option again with each
    /// band, or lone declared attacker, the creature may join.
    pub(in crate::engine) fn add_band_attack_options(&self, actions: &mut Vec<LegalAction>) {
        let mut groups = Vec::new();
        for declared in &self.state.combat.attackers {
            let members = self.attacking_band_of(&declared.attacker_id);
            if members[0] != declared.attacker_id {
                continue;
            }
            let without = members.iter().filter(|id| !self.has_banding(id)).count();
            groups.push((declared, members, without));
        }
        if groups.is_empty() {
            return;
        }
        let mut banded = Vec::new();
        for action in actions
            .iter()
            .filter(|action| action.kind == ActionKind::DeclareAttacker)
        {
            let Some(attacker_id) = action.attacker_id.as_deref() else {
                continue;
            };
            let joins_without = usize::from(!self.has_banding(attacker_id));
            for (declared, members, without) in &groups {
                if without + joins_without > 1
                    || action.targets.get("defender") != Some(&declared.defender)
                {
                    continue;
                }
                let names = members
                    .iter()
                    .filter_map(|id| self.permanent_position(id))
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .name
                            .clone()
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut option = action.clone();
                option.id = format!("{}:band:{}", action.id, declared.attacker_id);
                option.label = format!("{} in a band with {names}", action.label);
                option.decisions.insert(
                    JOINS_BAND_OF.to_string(),
                    Value::String(declared.attacker_id.clone()),
                );
                banded.push(option);
            }
        }
        actions.extend(banded);
    }

    /// Puts a declared attacker in the band its option names. When a revised
    /// declaration no longer contains that creature, the attacker attacks on
    /// its own.
    pub(in crate::engine) fn join_attacking_band(
        &mut self,
        action: &LegalAction,
        attacker_id: &str,
    ) {
        let Some(partner_id) = action.decisions.get(JOINS_BAND_OF).and_then(Value::as_str) else {
            return;
        };
        let combat = &mut self.state.combat;
        if !combat
            .attackers
            .iter()
            .any(|declared| declared.attacker_id == partner_id)
        {
            return;
        }
        match combat
            .bands
            .iter_mut()
            .find(|band| band.iter().any(|member| member == partner_id))
        {
            Some(band) => band.push(attacker_id.to_string()),
            None => combat
                .bands
                .push(vec![partner_id.to_string(), attacker_id.to_string()]),
        }
    }

    /// Logs the bands of a finished attack declaration.
    pub(in crate::engine) fn record_attacking_bands(&mut self) {
        if self.state.combat.bands.is_empty() {
            return;
        }
        let bands = self.state.combat.bands.clone();
        self.record_event(
            "attackingBandsDeclared",
            Some(self.state.players[self.state.active_player].id.clone()),
            None,
            json!({ "bands": bands }),
        );
    }

    /// CR 702.22h: each creature blocking one creature of a band also blocks
    /// the others, whatever restriction would keep it from being declared as
    /// their blocker.
    pub(in crate::engine) fn block_attacking_bands(
        &mut self,
        defending_player_id: &str,
        blocks: &mut BTreeMap<String, Vec<String>>,
    ) -> Result<(), EngineError> {
        if self.state.combat.bands.is_empty() {
            return Ok(());
        }
        for declared in self.state.combat.blockers.clone() {
            for member in self.attacking_band_of(&declared.attacker_id) {
                let blockers = blocks.entry(member.clone()).or_default();
                if blockers.contains(&declared.blocker_id) {
                    continue;
                }
                blockers.push(declared.blocker_id.clone());
                self.block_with_band(&member, &declared.blocker_id, defending_player_id)?;
            }
        }
        Ok(())
    }

    /// Records that `attacker_id` became blocked with its band, and publishes
    /// what observes a creature becoming blocked.
    fn block_with_band(
        &mut self,
        attacker_id: &str,
        blocker_id: &str,
        defending_player_id: &str,
    ) -> Result<(), EngineError> {
        self.state.combat.blockers.push(DeclaredBlocker {
            attacker_id: attacker_id.to_string(),
            blocker_id: blocker_id.to_string(),
        });
        self.record_event(
            "blockerDeclared",
            Some(defending_player_id.to_string()),
            Some(blocker_id.to_string()),
            json!({
                "attackerId": attacker_id,
                "attackerIdentity": self.object_identity_value(attacker_id),
                "objectIdentity": self.object_identity_value(blocker_id),
                "blockedWithBand": true,
            }),
        );
        let mut record = self.block_record(attacker_id, blocker_id, defending_player_id);
        record.blocked_with_band = true;
        self.publish_block_observer_triggers(&record)?;
        self.publish_flanking_trigger(attacker_id, blocker_id)?;
        self.enqueue_ring_bearer_blocked_trigger(attacker_id, blocker_id);
        self.publish_block_attachment_triggers(&record)
    }
}
