//! The player or the number a permanent's controller chooses as it enters
//! (CR 614.12), stored on the permanent by `storeDecision`:
//!
//! ```text
//! { id, kind: chooseEntryPlayer, player, opponentsOnly }
//! { id, kind: chooseEntryNumber, player, minimum, maximum? }
//! { id, kind: chooseEntryNumber, player, selection: random, values: [N] }
//! ```
//!
//! Each reader of the value is bound into the permanent's rules by
//! `stored_choice_binding.rs`.
use super::*;

/// The bounds of the number, both included. A text without an upper bound
/// admits every number (CR 107.1): its last one is the largest integer the
/// engine compares, never a shorter list.
fn number_range(decision: &Value) -> Option<(i32, i32)> {
    let minimum = i32::try_from(decision["minimum"].as_i64()?).ok()?;
    let maximum = match decision.get("maximum") {
        None => i32::MAX,
        Some(maximum) => i32::try_from(maximum.as_i64()?).ok()?,
    };
    (0 <= minimum && minimum <= maximum).then_some((minimum, maximum))
}

/// The numbers one of which is picked at random (`choose 2, 3, or 4 at
/// random`, CR 608.2d).
fn random_values(decision: &Value) -> Option<Vec<i32>> {
    if decision["selection"].as_str() != Some("random") {
        return None;
    }
    let values = decision["values"].as_array()?;
    let values = values
        .iter()
        .map(|value| i32::try_from(value.as_i64()?).ok())
        .collect::<Option<Vec<_>>>()?;
    (!values.is_empty()).then_some(values)
}

/// Validation of the two decision nodes.
pub(super) fn decision_supported(decision: &Value) -> bool {
    match value_kind(decision) {
        Some("chooseEntryPlayer") => decision["opponentsOnly"].is_boolean(),
        Some("chooseEntryNumber") if decision.get("selection").is_some() => {
            random_values(decision).is_some()
        }
        Some("chooseEntryNumber") => number_range(decision).is_some(),
        _ => false,
    }
}

impl GameEngine {
    /// Asks for a player still in the game (CR 102.1, 102.3).
    pub(super) fn choose_player_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let opponents_only = decision["opponentsOnly"].as_bool() == Some(true);
        let values = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .filter(|player| !opponents_only || player.id != card.controller)
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        self.choose_stored_entry_value(card, provider, decision_id, values, decisions)
    }

    /// Asks for a number of the stated range, answered with the integer
    /// itself (`DecisionChoice::NumberSelection`), not by one option per
    /// number.
    pub(super) fn choose_number_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        // The game picks the number; no player is asked (CR 608.2d).
        if let Some(values) = random_values(decision) {
            let index = rand::Rng::gen_range(&mut self.rng, 0..values.len());
            decisions.insert(
                decision_id.to_string(),
                Value::String(values[index].to_string()),
            );
            return Ok(());
        }
        let (minimum, maximum) = number_range(decision)
            .ok_or_else(|| EngineError::new("the chosen number needs a supported range"))?;
        let chosen = self.choose_number(
            provider,
            format!("replacement:{}:{decision_id}", card.instance_id),
            card.controller.clone(),
            decision_id.to_string(),
            minimum,
            maximum,
            "Choose a number.".to_string(),
            Some(card.instance_id.clone()),
        )?;
        decisions.insert(decision_id.to_string(), Value::String(chosen.to_string()));
        Ok(())
    }

    fn choose_stored_entry_value(
        &mut self,
        card: &CardInstance,
        provider: &mut dyn DecisionProvider,
        decision_id: &str,
        values: Vec<String>,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = values
            .into_iter()
            .map(|value| LegalAction {
                id: format!("choose:{decision_id}:{value}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {value}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(decision_id.to_string(), Value::String(value))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("the value chosen on entry is missing"))?;
        decisions.insert(decision_id.to_string(), chosen);
        Ok(())
    }
}
