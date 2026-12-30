//! A resolution cost paid with one of too many sets of objects to list
//! them. The payment is one option, which tells the choice it opens
//! (`costObjectSelection`); once taken, the payer is asked for the set, and
//! the cost's own commitment validates it like a listed one.
use super::*;

/// The choice an option opens.
pub(super) const OBJECT_SELECTION: &str = "costObjectSelection";
/// The decision of that choice.
const COST_OBJECTS: &str = "costObjects";

/// The set `cost` asks for among `candidates`.
pub(super) fn cost_object_choice(
    candidates: Vec<String>,
    minimum: usize,
    maximum: usize,
    constraints: Vec<SelectionConstraint>,
    prompt: String,
) -> ObjectChoice {
    ObjectChoice {
        decision_id: COST_OBJECTS.to_string(),
        candidates,
        minimum,
        maximum,
        constraints,
        prompt,
    }
}

/// The option that pays with a set still to choose.
pub(super) fn asked_objects_option(
    source: &StackObject,
    player_id: &str,
    choice: &ObjectChoice,
) -> LegalAction {
    LegalAction {
        id: format!("resolutionCost:{}:objects", source.id),
        kind: ActionKind::ChooseResolution,
        player_id: player_id.to_string(),
        label: choice.prompt.clone(),
        card_instance_id: Some(source.card.instance_id.clone()),
        payment_sources: Vec::new(),
        decisions: BTreeMap::from([(OBJECT_SELECTION.to_string(), json!(choice.selection()))]),
        // Objects chosen to pay a cost are never Magic targets.
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    }
}

/// The decision a listed option of `cost` would carry for this set.
fn paying_decision(cost: &Value, ids: &[String]) -> Result<(&'static str, Value), EngineError> {
    Ok(match value_kind(cost) {
        Some(chosen_set_costs::CHOSEN_SET_COST) => {
            (chosen_set_costs::CHOSEN_SET_DECISION, json!(ids))
        }
        Some("exileCardsWithTotalManaValue") => {
            (zone_card_costs::TOTAL_MANA_VALUE_EXILE, json!(ids))
        }
        Some("forage") => (zone_card_costs::FORAGE_PAYMENT, json!({ "exile": ids })),
        Some("putCardsInLibrary") => (zone_card_costs::LIBRARY_PUT, json!(ids)),
        Some("tapPermanents") => (nonmana::TAPPED_PERMANENTS, json!(ids)),
        _ => return Err(EngineError::new("this cost asks for no set of objects")),
    })
}

impl GameEngine {
    /// `payment` as it is, or with the set its payer is asked for. The
    /// question follows `request_id`, the one that offered the payment.
    pub(super) fn payment_with_its_objects(
        &self,
        cost: &Value,
        mut payment: LegalAction,
        request_id: &str,
        source: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<LegalAction, EngineError> {
        let Some(selection) = payment.decisions.remove(OBJECT_SELECTION) else {
            return Ok(payment);
        };
        let choice = serde_json::from_value(selection)
            .ok()
            .and_then(ObjectChoice::from_selection)
            .ok_or_else(|| EngineError::new("a payment option tells no choice of objects"))?;
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("{request_id}:objects"),
            kind: DecisionKind::ResolutionChoice,
            player_id: payment.player_id.clone(),
            source_card: Some(source.card.clone()),
            source_card_instance_id: Some(source.card.instance_id.clone()),
            choice: None,
            options: Vec::new(),
        };
        let ids = self.ask_object_set(request, &choice, SetOrder::FewestFirst, provider)?;
        let (key, value) = paying_decision(cost, &ids)?;
        payment.decisions.insert(key.to_string(), value);
        Ok(payment)
    }
}
