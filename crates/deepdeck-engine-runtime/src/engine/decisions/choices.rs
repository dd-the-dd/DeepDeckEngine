//! Asking a decision provider for an action or a number.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn choose_action(
        &self,
        provider: &mut dyn DecisionProvider,
        request: EngineDecisionRequest,
    ) -> Result<LegalAction, EngineError> {
        self.check_quantity_failure()?;
        if request.options.len() > 1 {
            self.branching_decision_sequence
                .set(self.branching_decision_sequence.get().saturating_add(1));
        }
        self.check_quantity_failure()?;
        let option_index = provider.choose(&self.state, &self.state.addressed_request(&request))?;
        request.options.get(option_index).cloned().ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {option_index} for {}",
                request.id
            ))
        })
    }

    pub(in crate::engine) fn choose_number(
        &self,
        provider: &mut dyn DecisionProvider,
        request_id: String,
        player_id: String,
        decision_id: String,
        minimum: i32,
        maximum: i32,
        prompt: String,
        source_card_instance_id: Option<String>,
    ) -> Result<i32, EngineError> {
        self.choose_number_about(
            provider,
            request_id,
            player_id,
            decision_id,
            minimum,
            maximum,
            prompt,
            source_card_instance_id,
            BTreeMap::new(),
        )
    }

    /// The same, `decisions` telling what the number is part of.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::engine) fn choose_number_about(
        &self,
        provider: &mut dyn DecisionProvider,
        request_id: String,
        player_id: String,
        decision_id: String,
        minimum: i32,
        maximum: i32,
        prompt: String,
        source_card_instance_id: Option<String>,
        decisions: BTreeMap<String, Value>,
    ) -> Result<i32, EngineError> {
        self.check_quantity_failure()?;
        if maximum < minimum {
            return Err(EngineError::new(
                "number selection maximum is below its minimum",
            ));
        }
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: request_id,
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.clone(),
            source_card: None,
            source_card_instance_id: source_card_instance_id.clone(),
            choice: Some(DecisionChoice::NumberSelection {
                decision_id: decision_id.clone(),
                minimum,
                maximum,
                prompt: prompt.clone(),
            }),
            options: vec![LegalAction {
                id: format!("choose-number:{decision_id}"),
                kind: ActionKind::ChooseResolution,
                player_id,
                label: prompt,
                card_instance_id: source_card_instance_id,
                payment_sources: Vec::new(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            }],
        };
        if maximum > minimum {
            self.branching_decision_sequence
                .set(self.branching_decision_sequence.get().saturating_add(1));
        }
        self.check_quantity_failure()?;
        let selected =
            provider.choose_number(&self.state, &self.state.addressed_request(&request))?;
        if !(minimum..=maximum).contains(&selected) {
            return Err(EngineError::new(format!(
                "decision provider selected number {selected} outside {minimum}..={maximum} for {}",
                request.id
            )));
        }
        Ok(selected)
    }
}
