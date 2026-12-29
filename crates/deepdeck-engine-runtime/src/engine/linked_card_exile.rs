//! Linked card exiles (CR 607.2a): a card an ability exiles from a zone
//! other than the battlefield (a hand, a library, a graveyard, the stack) is
//! linked to the ability's source object when the card composition pass
//! pairs that exile with a reader of the same face (`linkToSource`). The
//! link is the same `exiledWithSource` record a linked permanent exile
//! writes, so every reader (`cardsExiledWithSource`, `cardExiledWithSource`)
//! answers both kinds. A card exile returns when the source leaves only
//! with an explicit `until` duration (CR 610.3), to the zone it came from.

use super::*;

impl GameEngine {
    /// Records that the resolving ability's source is linked to one object
    /// it put into `zone` other than exile (CR 607.2a): `put onto the
    /// battlefield with this Aura`, `that creature`. The same rule-modifier
    /// store and record fields as a linked exile, under its own kind so the
    /// exile readers (`cardsExiledWithSource`) never answer it; the
    /// recorded definition is the object's last known information.
    pub(super) fn register_linked_object(
        &mut self,
        source: &CardInstance,
        object_id: &str,
        zone: &str,
    ) -> Result<(), EngineError> {
        let (definition, identity) = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .find(|card| card.instance_id == object_id)
            .map(|card| {
                (
                    card.definition.clone(),
                    Self::tracked_zone_identity(card).map(str::to_string),
                )
            })
            .ok_or_else(|| EngineError::new("a linked object requires the object in its zone"))?;
        self.state.rule_modifiers.push(json!({
            "kind": "linkedWithSource", "sourceCardInstanceId": source.instance_id,
            "cardInstanceId": object_id, "zone": zone,
            "zoneIdentity": identity,
            "lastKnownDefinition": definition,
        }));
        Ok(())
    }

    /// `that creature` in an ability of the source linked to the one that
    /// recorded it (CR 607.2a): the linked battlefield permanent, read by the
    /// source's card instance so a leaves-the-battlefield ability still finds
    /// it once the source is gone (CR 603.10a). Only while it is the object
    /// the link recorded (CR 400.7); otherwise there is no such object.
    pub(super) fn linked_object_target(&self, source_instance_id: &str) -> Option<TargetRef> {
        let record = self.state.rule_modifiers.iter().rev().find(|modifier| {
            value_kind(modifier) == Some("linkedWithSource")
                && modifier["zone"].as_str() == Some("battlefield")
                && modifier["sourceCardInstanceId"].as_str() == Some(source_instance_id)
        })?;
        let instance_id = record["cardInstanceId"].as_str()?;
        let (player, index) = self.permanent_position(instance_id)?;
        let live = &self.state.players[player].battlefield[index];
        let same_object = match record["zoneIdentity"].as_str() {
            Some(identity) => Self::tracked_zone_identity(live) == Some(identity),
            None => true,
        };
        same_object.then(|| TargetRef::Permanent {
            instance_id: instance_id.to_string(),
        })
    }

    /// Whether the exile primitive asks for its cards to be linked.
    pub(super) fn exile_links_to_source(effect: &Value) -> bool {
        effect["linkToSource"].as_bool() == Some(true)
    }

    /// Records the link of one card the resolving ability just exiled. The
    /// card must be in exile; its current definition is the last known
    /// information a reader of the link uses once the card left exile.
    pub(super) fn register_linked_exiled_card(
        &mut self,
        source: &CardInstance,
        exiled_id: &str,
    ) -> Result<(), EngineError> {
        let definition = self
            .state
            .players
            .iter()
            .flat_map(|player| player.exile.iter())
            .find(|card| card.instance_id == exiled_id)
            .map(|card| card.definition.clone())
            .ok_or_else(|| EngineError::new("a linked card exile requires the card in exile"))?;
        self.register_linked_exiled_permanent(source, exiled_id, false, &definition)
    }

    /// The link of a card exiled `until SOURCE leaves the battlefield` (CR
    /// 610.3): when that source incarnation leaves, the card returns to
    /// `origin_zone`, the zone it was exiled from (CR 610.3c). A zone the
    /// linked-return service cannot put a card back into fails when the
    /// duration ends, never silently.
    pub(super) fn register_linked_exiled_card_until_source_leaves(
        &mut self,
        source: &CardInstance,
        exiled_id: &str,
        origin_zone: &str,
    ) -> Result<(), EngineError> {
        let definition = self
            .state
            .players
            .iter()
            .flat_map(|player| player.exile.iter())
            .find(|card| card.instance_id == exiled_id)
            .map(|card| card.definition.clone())
            .ok_or_else(|| EngineError::new("a linked card exile requires the card in exile"))?;
        self.register_linked_exile_returning_to(source, exiled_id, true, &definition, origin_zone)
    }

    /// The definition of the one card linked to `source` (CR 607.2a), as a
    /// singular reader (`the exiled card`) names it: the card where it now
    /// is outside the battlefield, else the definition the link recorded
    /// when the card was exiled (its last known information). `None` when
    /// no card is linked to that source.
    pub(super) fn linked_exiled_card_definition(
        &self,
        source: &CardInstance,
    ) -> Option<CardDefinition> {
        let link = self.state.rule_modifiers.iter().find(|modifier| {
            value_kind(modifier) == Some("exiledWithSource")
                && modifier["sourceCardInstanceId"].as_str() == Some(source.instance_id.as_str())
        })?;
        let card_id = link["cardInstanceId"].as_str()?;
        match self.card_outside_battlefield(card_id) {
            Some(card) => Some(card.definition.to_definition()),
            None => serde_json::from_value(link["lastKnownDefinition"].clone()).ok(),
        }
    }

    /// The colors of the cards still exiled with `source` (CR 607.2a, 105.2):
    /// the domain of `one mana of any of the exiled card's colors`. A card
    /// that left exile is no longer `the exiled card` and gives no color; a
    /// colorless card gives none (CR 105.2c).
    pub(super) fn linked_exiled_card_color_symbols(
        &self,
        source: &CardInstance,
    ) -> BTreeSet<String> {
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("exiledWithSource")
                    && modifier["sourceCardInstanceId"].as_str()
                        == Some(source.instance_id.as_str())
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str())
            .filter_map(|instance_id| self.card_outside_battlefield(instance_id))
            .flat_map(|card| card_color_symbols(&card.definition))
            .collect()
    }

    /// A printed characteristic of the card linked to `source` (`the
    /// exiled card's power`, `the mana value of the exiled card`): the card
    /// keeps its printed characteristics outside the battlefield (CR 400.7,
    /// 208.1, 202.3). A card without power or toughness reads 0, as a
    /// card's printed characteristic reads elsewhere.
    pub(super) fn linked_exiled_card_stat(&self, kind: &str, source: &CardInstance) -> Option<i32> {
        let definition = self.linked_exiled_card_definition(source)?;
        match kind {
            "manaValueOf" => Some(mana_value(&definition)),
            "powerOf" => Some(parse_stat(&definition.power)),
            "toughnessOf" => Some(parse_stat(&definition.toughness)),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "linked_card_exile_until_tests.rs"]
mod until_tests;
