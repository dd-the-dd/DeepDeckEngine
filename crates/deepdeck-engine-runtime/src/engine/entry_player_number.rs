//! The player or the number a permanent's controller chooses as it enters
//! (CR 614.12), stored on the permanent by `storeDecision`:
//!
//! ```text
//! { id, kind: chooseEntryPlayer, player, opponentsOnly }
//! { id, kind: chooseEntryNumber, player, minimum, maximum? }
//! ```
//!
//! Each reader of the value is bound into the permanent's rules by
//! `stored_choice_binding.rs`.
use super::*;

/// The largest number offered when the text states no upper bound. The rules
/// allow any number (CR 107.1); a finite decision needs a last option, set
/// above every printed mana value of a playable card.
const UNBOUNDED_NUMBER_LAST_OPTION: i64 = 20;

/// The largest stated range offered as one decision.
const LARGEST_STATED_NUMBER: i64 = 100;

fn number_range(decision: &Value) -> Option<std::ops::RangeInclusive<i64>> {
    let minimum = decision["minimum"].as_i64()?;
    let maximum = match decision.get("maximum") {
        None => UNBOUNDED_NUMBER_LAST_OPTION.max(minimum),
        Some(maximum) => maximum.as_i64()?,
    };
    (0 <= minimum && minimum <= maximum && maximum <= LARGEST_STATED_NUMBER)
        .then_some(minimum..=maximum)
}

/// Validation of the two decision nodes.
pub(super) fn decision_supported(decision: &Value) -> bool {
    match value_kind(decision) {
        Some("chooseEntryPlayer") => decision["opponentsOnly"].is_boolean(),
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

    /// Asks for a number of the stated range.
    pub(super) fn choose_number_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let values = number_range(decision)
            .ok_or_else(|| EngineError::new("the chosen number needs a supported range"))?
            .map(|value| value.to_string())
            .collect::<Vec<_>>();
        self.choose_stored_entry_value(card, provider, decision_id, values, decisions)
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
