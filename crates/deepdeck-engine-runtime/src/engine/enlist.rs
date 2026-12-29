//! Enlist (CR 702.154): an optional cost to attack and the triggered
//! ability linked to it.
//!
//! `enlistAsAttacks { object: self, reflexive }`: as its source is declared
//! as an attacker, its controller may tap one untapped creature they control
//! that isn't attacking and has haste or has been under their control since
//! the turn began (CR 508.1g). A creature that must attack this combat and
//! can is a declared attacker (CR 508.1d), so it is never tapped this way.
//! The linked ability triggers with the tapped creature as its event object
//! (CR 603.12, 607.2h) and reads that creature's power as it resolves, or as
//! it last existed (CR 608.2h).
use super::*;

pub(super) const ENLIST_AS_ATTACKS: &str = "enlistAsAttacks";

pub(super) fn enlist_modifier_supported(modifier: &Value) -> bool {
    value_kind(&modifier["object"]) == Some("self")
        && value_kind(&modifier["reflexive"]) == Some("triggeredAbility")
        && value_kind(&modifier["reflexive"]["event"]) == Some("reflexiveTriggerCreated")
        && triggered_rule_supported(&modifier["reflexive"])
}

impl GameEngine {
    /// CR 508.1g, 702.154a: each declared-attacker option of a creature with
    /// enlist is offered again with each creature it may enlist.
    pub(super) fn add_enlist_attack_options(
        &self,
        selected: &BTreeSet<String>,
        required_attackers: &BTreeSet<String>,
        actions: &mut Vec<LegalAction>,
    ) {
        let enlisting = actions
            .iter()
            .filter(|action| action.kind == ActionKind::DeclareAttacker)
            .filter(|action| {
                action.attacker_id.as_deref().is_some_and(|attacker_id| {
                    self.own_static_permission(attacker_id, ENLIST_AS_ATTACKS)
                        .is_some()
                })
            })
            .flat_map(|action| {
                self.enlistable_creatures(action, selected, required_attackers)
                    .into_iter()
                    .map(|(creature_id, name)| {
                        let mut option = action.clone();
                        option.id = format!("{}:enlist:{creature_id}", action.id);
                        option.label = format!("{} and enlist {name}", action.label);
                        option
                            .decisions
                            .insert(ENLIST_AS_ATTACKS.to_string(), Value::String(creature_id));
                        option
                    })
            })
            .collect::<Vec<_>>();
        actions.extend(enlisting);
    }

    /// The creatures the attacker of `action` may enlist, with their names.
    /// A creature the declaration's own payment taps for mana is not still
    /// untapped.
    fn enlistable_creatures(
        &self,
        action: &LegalAction,
        selected: &BTreeSet<String>,
        required_attackers: &BTreeSet<String>,
    ) -> Vec<(String, String)> {
        let Ok(player) = self.player_index(&action.player_id) else {
            return Vec::new();
        };
        self.state.players[player]
            .battlefield
            .iter()
            .filter(|card| {
                action.attacker_id.as_deref() != Some(card.instance_id.as_str())
                    && !card.tapped
                    && self.permanent_is_creature(card)
                    && (!card.summoning_sick || self.permanent_has_keyword(card, "haste"))
                    && !card.flags.get("phasedOut").copied().unwrap_or(false)
                    && !selected.contains(&card.instance_id)
                    && !required_attackers.contains(&card.instance_id)
                    && !action.payment_sources.contains(&card.instance_id)
            })
            .map(|card| (card.instance_id.clone(), card.definition.name.clone()))
            .collect()
    }

    /// Pays the chosen enlist cost: taps the enlisted creature and leaves
    /// the linked ability waiting for the declaration to finish. Returns the
    /// tapped creature for its tap observers.
    pub(super) fn apply_enlist_attack_option(
        &mut self,
        action: &LegalAction,
        attacker_id: &str,
    ) -> Result<Option<CardInstance>, EngineError> {
        let Some(enlisted_id) = action
            .decisions
            .get(ENLIST_AS_ATTACKS)
            .and_then(Value::as_str)
        else {
            return Ok(None);
        };
        let permission = self
            .own_static_permission(attacker_id, ENLIST_AS_ATTACKS)
            .ok_or_else(|| EngineError::new("the attacker has no enlist ability"))?;
        let enlisted = self
            .tap_permanent(enlisted_id)?
            .ok_or_else(|| EngineError::new("the enlisted creature can't be tapped"))?;
        self.record_event(
            "creatureEnlisted",
            Some(action.player_id.clone()),
            Some(attacker_id.to_string()),
            json!({ "enlistedId": enlisted_id }),
        );
        self.defer_attack_reflexive_trigger(
            attacker_id,
            &permission["reflexive"],
            json!({ "triggeringPermanentId": enlisted_id }),
        );
        Ok(Some(enlisted))
    }
}
