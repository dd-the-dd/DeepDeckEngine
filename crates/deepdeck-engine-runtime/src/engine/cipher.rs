//! Cipher (CR 702.99). As the last thing a spell with cipher does, its
//! controller may exile the card encoded on a creature they control. While
//! that card stays in exile and that creature on the battlefield, the
//! creature has "Whenever this creature deals combat damage to a player, you
//! may copy the encoded card and you may cast the copy without paying its
//! mana cost" (CR 702.99a), whoever controls the creature and whatever it
//! becomes (CR 702.99c).
use super::*;

/// The link of an encoded card to its creature.
const ENCODED: &str = "encodedCard";
/// The binding of the encoded card in the trigger's decisions.
const ENCODED_CARDS: &str = "encodedCards";

/// The copy is created in exile, offered for free, and ceases to exist when
/// it is not cast. Declining the cast is also how a player makes no copy.
fn encoded_trigger() -> Value {
    let copies = json!({ "kind": "boundObjects", "binding": "encodedCopy" });
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "combatDamageToPlayer", "source": { "kind": "self" } },
        "effects": [
            {
                "kind": "createCardCopy",
                "cards": { "kind": "decisionResult", "decisionId": ENCODED_CARDS },
                "fromZone": "exile",
                "player": { "kind": "abilityController" },
                "to": "exile",
                "bind": "encodedCopy",
            },
            {
                "kind": "castAnyNumber",
                "player": { "kind": "abilityController" },
                "cards": copies,
                "where": { "kind": "canBeCastAsSpell" },
                "timing": { "kind": "duringResolution" },
                "withoutPayingManaCost": true,
                "alternativeCostsAllowed": false,
                "additionalCostsApply": true,
                "variableManaValue": { "kind": "integer", "value": 0 },
                "sourceZone": "exile",
                "maximum": { "kind": "integer", "value": 1 },
            },
            { "kind": "ceaseToExist", "objects": copies, "fromZone": "exile" },
        ],
    })
}

impl GameEngine {
    /// Asks the controller of a resolving spell with cipher which of their
    /// creatures the card is encoded on, if any. A copy is not represented by
    /// a card, so it is never encoded (CR 702.99a).
    pub(super) fn choose_encoded_creature(
        &mut self,
        spell: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<String>, EngineError> {
        if self.state.outcome.is_some()
            || is_spell_copy(&spell.card)
            || !has_keyword(&spell.card.definition, "cipher")
        {
            return Ok(None);
        }
        let controller_index = self.player_index(&spell.controller)?;
        let creatures = self.state.players[controller_index]
            .battlefield
            .iter()
            .filter(|permanent| self.permanent_is_creature(permanent))
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        if creatures.is_empty() {
            return Ok(None);
        }
        let prompt = format!(
            "Choose a creature to encode {} on, or none",
            spell.card.definition.name
        );
        Ok(self
            .choose_resolution_objects(
                spell,
                provider,
                &spell.controller,
                "cipher",
                creatures,
                0,
                1,
                &prompt,
            )?
            .into_iter()
            .next())
    }

    /// Links `card`, now in exile, to the creature it is encoded on.
    pub(super) fn encode_card(
        &mut self,
        card: &CardInstance,
        creature_id: &str,
        controller: &str,
    ) -> Result<(), EngineError> {
        let Some((player_index, card_index)) = self.permanent_position(creature_id) else {
            return Ok(());
        };
        let creature = &self.state.players[player_index].battlefield[card_index];
        let link = json!({
            "kind": ENCODED,
            "cardInstanceId": card.instance_id,
            "cardIdentity": object_identity::object_identity_of(card)?.zone_identity,
            "creatureInstanceId": creature_id,
            "creatureIdentity": object_identity::object_identity_of(creature)?.zone_identity,
        });
        self.state.rule_modifiers.push(link.clone());
        self.record_event(
            "cardEncoded",
            Some(controller.to_string()),
            Some(card.instance_id.clone()),
            link,
        );
        Ok(())
    }

    /// The cards still encoded on `creature`: both are the objects the link
    /// named (CR 400.7, 702.99c).
    fn cards_encoded_on(&self, creature: &CardInstance) -> Vec<String> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|link| {
                value_kind(link) == Some(ENCODED)
                    && link["creatureInstanceId"].as_str() == Some(creature.instance_id.as_str())
                    && link["creatureIdentity"].as_str() == Self::tracked_zone_identity(creature)
            })
            .filter_map(|link| {
                let card_id = link["cardInstanceId"].as_str()?;
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.exile.iter())
                    .any(|card| {
                        card.instance_id == card_id
                            && Self::tracked_zone_identity(card) == link["cardIdentity"].as_str()
                    })
                    .then(|| card_id.to_string())
            })
            .collect()
    }

    /// Each card encoded on `creature` gives it its own ability, which
    /// triggers as the creature deals combat damage to a player.
    pub(super) fn publish_encoded_triggers(
        &mut self,
        creature: &CardInstance,
        decisions: &BTreeMap<String, Value>,
    ) {
        let cards = self.cards_encoded_on(creature);
        if cards.is_empty() || self.permanent_loses_all_abilities(creature) {
            return;
        }
        for card_id in cards {
            let mut decisions = decisions.clone();
            decisions.insert(ENCODED_CARDS.to_string(), json!([card_id]));
            self.put_triggered_ability_on_stack_with_origin(
                creature,
                encoded_trigger(),
                decisions,
                trigger_multiplicity::TriggerOrigin::ObjectAbility,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }
}
