//! The permanent that produced each spent mana, for the subtypes Oracle text
//! asks about (`if mana from a Treasure was spent to cast it`, CR 106.3,
//! 601.2h).
//!
//! A unit of mana carries its producer's recorded subtypes from the moment it
//! is added, as the producer was before the costs of its mana ability (a
//! Treasure sacrifices itself). Paying publishes how many units of each
//! subtype were spent on the paid object; the cast record reads that.

use super::*;

/// The subtypes recorded, as the parser's `RECORDED_MANA_SOURCES`.
pub(super) const RECORDED_SUBTYPES: [&str; 2] = ["Treasure", "Cave"];

/// The unit attribute of mana a permanent of recorded subtypes produced. It
/// restricts no use of the mana.
pub(super) const PRODUCED_BY_SUBTYPES: &str = "producedBySubtypes";

const SPENT_EVENT: &str = "manaFromSubtypesSpent";

/// The unit attribute of mana whose producer has `When that mana is spent to
/// cast SPELLS, EFFECTS.` (CR 106.6, 603.1): `{spells, effects}`, with the
/// producer and the production bound when the unit is added.
pub(super) const SPENT_ON_SPELL_TRIGGER: &str = "spentOnSpellTrigger";

const SPENT_TRIGGER_EVENT: &str = "manaWithSpentTriggerSpent";

/// Whether the attribute is one the payment can turn into a triggered
/// ability: spells its producer's relations read, and executable effects.
pub(super) fn spent_on_spell_trigger_supported(trigger: &Value) -> bool {
    trigger.as_object().is_some_and(|fields| {
        fields.keys().all(|key| {
            matches!(
                key.as_str(),
                "spells" | "effects" | "sourceId" | "production"
            )
        })
    }) && !trigger["spells"].is_null()
        && super::described_object_anchor::static_spell_filter_supported(&trigger["spells"])
        && trigger["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

/// Binds the producer and the production into the attribute of the units
/// one mana ability adds: the units of one production trigger together.
pub(super) fn bind_spent_trigger(
    attributes: &mut Option<Value>,
    producer: &CardInstance,
    production: usize,
) {
    if let Some(trigger) = attributes
        .as_mut()
        .and_then(|attributes| attributes.get_mut(SPENT_ON_SPELL_TRIGGER))
    {
        trigger["sourceId"] = json!(producer.instance_id);
        trigger["production"] = json!(production);
    }
}

/// The cast decision holding the spent mana of one recorded subtype.
fn decision_key(subtype: &str) -> String {
    format!("manaSpentFromSubtype:{subtype}")
}

/// The record key of `producedBySubtype`, next to the mana symbols and
/// `total` (`mana_payment.rs`).
pub(super) fn record_key(subtype: &str) -> Option<&'static str> {
    match subtype {
        "Treasure" => Some("from:Treasure"),
        "Cave" => Some("from:Cave"),
        _ => None,
    }
}

/// The spent mana a cast record holds for one `from:SUBTYPE` key; `None` for
/// any other key.
pub(super) fn counted_from_decisions(
    decisions: &BTreeMap<String, Value>,
    key: &str,
) -> Option<i32> {
    let subtype = key.strip_prefix("from:")?;
    Some(
        decisions
            .get(&decision_key(subtype))
            .and_then(integer_value)
            .unwrap_or(0),
    )
}

/// The recorded subtypes `producer` has now.
pub(super) fn recorded_subtypes(producer: &CardInstance) -> Vec<&'static str> {
    RECORDED_SUBTYPES
        .into_iter()
        .filter(|subtype| {
            matches_card_filter(
                object_predicate::DefinitionView::for_permanent(producer),
                &json!({ "kind": "subtypeContains", "value": subtype }),
            )
        })
        .collect()
}

/// Marks the unit attributes of mana `producer` adds.
pub(super) fn mark_unit_attributes(attributes: &mut Option<Value>, producer: &CardInstance) {
    let subtypes = recorded_subtypes(producer);
    if subtypes.is_empty() {
        return;
    }
    let attributes = attributes.get_or_insert_with(|| json!({}));
    if let Some(attributes) = attributes.as_object_mut() {
        attributes.insert(PRODUCED_BY_SUBTYPES.to_string(), json!(subtypes));
    }
}

/// The recorded subtypes of one unit in a mana pool.
fn unit_subtypes(mana: &FloatingMana) -> Vec<&'static str> {
    let recorded = mana
        .spend_restriction
        .as_ref()
        .and_then(|attributes| attributes[PRODUCED_BY_SUBTYPES].as_array());
    RECORDED_SUBTYPES
        .into_iter()
        .filter(|subtype| {
            recorded.is_some_and(|recorded| recorded.iter().any(|value| value == subtype))
        })
        .collect()
}

impl GameEngine {
    /// Publishes the recorded subtypes of the pool units `indices` a payment
    /// for `action` is about to remove.
    pub(super) fn publish_pool_mana_provenance(
        &mut self,
        player_index: usize,
        action: &LegalAction,
        indices: &[usize],
    ) {
        let subtypes = indices
            .iter()
            .filter_map(|index| self.state.players[player_index].mana_pool.get(*index))
            .flat_map(unit_subtypes)
            .collect::<Vec<_>>();
        self.publish_spent_subtypes(action, &subtypes);
        let mut triggers = Vec::<Value>::new();
        for trigger in indices
            .iter()
            .filter_map(|index| self.state.players[player_index].mana_pool.get(*index))
            .filter_map(|mana| mana.spend_restriction.as_ref()?.get(SPENT_ON_SPELL_TRIGGER))
        {
            if !triggers.contains(trigger) {
                triggers.push(trigger.clone());
            }
        }
        let controller = self.state.players[player_index].id.clone();
        for trigger in triggers {
            self.publish_spent_trigger(action, &controller, trigger);
        }
    }

    fn publish_spent_trigger(&mut self, action: &LegalAction, controller: &str, trigger: Value) {
        self.record_event(
            SPENT_TRIGGER_EVENT,
            Some(controller.to_string()),
            action.card_instance_id.clone(),
            trigger,
        );
    }

    /// Publishes the spent-mana trigger of the mana ability `rule` of
    /// `producer`, whose mana the payment for `action` spends at once.
    pub(super) fn publish_produced_spent_trigger(
        &mut self,
        action: &LegalAction,
        producer: &CardInstance,
        rule: Option<&Value>,
    ) {
        let mut attributes = rule
            .and_then(|rule| rule["effects"].as_array())
            .into_iter()
            .flatten()
            .find_map(|effect| {
                let restriction = effect.get("spendRestriction")?;
                restriction.get(SPENT_ON_SPELL_TRIGGER)?;
                Some(restriction.clone())
            });
        bind_spent_trigger(&mut attributes, producer, self.state.events.len());
        if let Some(attributes) = attributes {
            let controller = producer.controller.clone();
            self.publish_spent_trigger(
                action,
                &controller,
                attributes[SPENT_ON_SPELL_TRIGGER].clone(),
            );
        }
    }

    /// Puts on the stack the triggers of the mana the cast of `action` spent
    /// since `first_event` (CR 603.3): one for each production whose spells
    /// the cast `spell` matches, controlled by the player who made the mana.
    pub(super) fn put_spent_mana_triggers_on_stack(
        &mut self,
        first_event: usize,
        action: &LegalAction,
        spell: &CardDefinition,
        stack_id: &str,
    ) {
        let spent = self
            .state
            .events
            .iter()
            .skip(first_event)
            .filter(|event| {
                event.kind == SPENT_TRIGGER_EVENT
                    && event.card_instance_id == action.card_instance_id
            })
            .map(|event| (event.player_id.clone(), event.detail.clone()))
            .collect::<Vec<_>>();
        for (controller, trigger) in spent {
            let Some(source_id) = trigger["sourceId"].as_str() else {
                continue;
            };
            let source = self
                .permanent_position(source_id)
                .map(|(player, index)| &self.state.players[player].battlefield[index])
                .or_else(|| self.card_outside_battlefield(source_id))
                .cloned();
            let (Some(mut source), Some(controller)) = (source, controller) else {
                continue;
            };
            source.controller = controller;
            if !self.static_spell_filter_matches(&source, spell, &trigger["spells"]) {
                continue;
            }
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "manaSpentToCast", "where": trigger["spells"] },
                    "effects": trigger["effects"],
                }),
                BTreeMap::from([(
                    "triggeringStackId".to_string(),
                    Value::String(stack_id.to_string()),
                )]),
            );
        }
    }

    /// Publishes the recorded subtypes of `amount` mana `producer` adds and
    /// the payment for `action` spends at once.
    pub(super) fn publish_produced_mana_provenance(
        &mut self,
        action: &LegalAction,
        producer: &CardInstance,
        amount: usize,
    ) {
        let subtypes = recorded_subtypes(producer)
            .into_iter()
            .flat_map(|subtype| std::iter::repeat_n(subtype, amount))
            .collect::<Vec<_>>();
        self.publish_spent_subtypes(action, &subtypes);
    }

    fn publish_spent_subtypes(&mut self, action: &LegalAction, subtypes: &[&str]) {
        if subtypes.is_empty() {
            return;
        }
        self.record_event(
            SPENT_EVENT,
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({ "subtypes": subtypes }),
        );
    }

    /// Writes into a cast's decisions what its payment published since
    /// `first_event`. A mana ability paid for during that payment names its
    /// own source, not the spell.
    pub(super) fn record_cast_mana_provenance(
        &self,
        first_event: usize,
        action: &LegalAction,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        for subtype in RECORDED_SUBTYPES {
            let spent = self
                .state
                .events
                .iter()
                .skip(first_event)
                .filter(|event| {
                    event.kind == SPENT_EVENT && event.card_instance_id == action.card_instance_id
                })
                .flat_map(|event| event.detail["subtypes"].as_array().into_iter().flatten())
                .filter(|value| *value == subtype)
                .count();
            if spent > 0 {
                decisions.insert(decision_key(subtype), Value::from(spent));
            }
        }
    }
}
