//! The reflexive ability an optional entry choice creates (CR 603.12):
//! `You may have this creature enter as a copy of any creature card in a
//! graveyard ... When you do, exile that card.`

use super::super::super::*;

/// The decision key under which a card-batch event names its cards
/// (`event_card_batch.rs`): `{"kind":"triggeringCard"}` reads them while
/// each is still the incarnation captured as the ability is put on the stack.
const EVENT_CARD_IDS: &str = "triggeringCardIds";

impl GameEngine {
    /// Puts the reflexive ability of an applied entry choice on the stack,
    /// as the shared `createReflexiveTrigger` effect does for an ability
    /// created during a resolution. `eventCards` names the decision whose
    /// chosen cards are the cards of its event (the copied card in its
    /// graveyard). Their incarnations are captured now, before the
    /// permanent enters, so the ability names them only while they remain
    /// those objects (CR 400.7): a card that left its graveyard is no longer
    /// named and the ability does nothing to it. Without a chosen card the
    /// choice was not made and nothing triggers.
    pub(in crate::engine) fn create_entry_reflexive_trigger(
        &mut self,
        card: &CardInstance,
        operation: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let mut trigger_decisions = BTreeMap::new();
        if let Some(cards) = operation.get("eventCards") {
            let decision_id = cards["decisionId"].as_str().ok_or_else(|| {
                EngineError::new("an entry reflexive ability names its cards by a decision")
            })?;
            let ids = decisions
                .get(decision_id)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|id| id.is_string())
                .cloned()
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Ok(());
            }
            trigger_decisions.insert(EVENT_CARD_IDS.to_string(), Value::Array(ids));
            self.capture_event_object(&mut trigger_decisions);
        }
        let ability = operation["ability"].clone();
        if value_kind(&ability) != Some("triggeredAbility") {
            return Err(EngineError::new(
                "an entry reflexive ability is a triggered ability",
            ));
        }
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: card.controller.clone(),
            card: card.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("triggeredAbility".to_string()),
            ability_rule: Some(ability),
            decisions: trigger_decisions,
            targets: BTreeMap::new(),
        });
        self.record_event(
            "reflexiveTriggeredAbilityPutOnStack",
            Some(card.controller.clone()),
            Some(card.instance_id.clone()),
            json!({
                "cardName": card.definition.name,
                "objectKind": "triggeredAbility",
                "stackId": stack_id,
            }),
        );
        Ok(())
    }
}
