//! The planar die special action (CR 901.9, 116.2f): the active player, in
//! a main phase with an empty stack, pays {N} where N is the number of
//! planar die rolls they made this turn, then rolls the planar die.

use super::*;

impl GameEngine {
    /// Offers the planar die roll when it is allowed and payable.
    pub(in crate::engine) fn push_planar_die_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if !self.planar_die_roll_allowed(player_index) {
            return Ok(());
        }
        let cost = self.planar_die_roll_cost();
        let Some(payment) = session.payment_for_mana_costs(
            player_index,
            &[cost.clone()],
            &CostReservations::new(),
            None,
        )?
        else {
            return Ok(());
        };
        let mut decisions = BTreeMap::from([
            (ROLL_PLANAR_DIE_DECISION.to_string(), Value::Bool(true)),
            ("manaPayment".to_string(), mana_payment_decision(&payment)),
        ]);
        if !payment.pool_indices.is_empty() {
            decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
        }
        actions.push(LegalAction {
            id: format!("{ROLL_PLANAR_DIE_DECISION}:{}", self.state.turn_number),
            kind: ActionKind::ActivateAbility,
            player_id: player.id.clone(),
            label: format!("Roll the planar die ({cost})"),
            card_instance_id: None,
            payment_sources: payment
                .activations
                .iter()
                .map(|activation| activation.source_id.clone())
                .collect(),
            decisions,
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        Ok(())
    }

    /// Whether a chosen action is the planar die special action.
    pub(in crate::engine) fn is_planar_die_action(action: &LegalAction) -> bool {
        action
            .decisions
            .get(ROLL_PLANAR_DIE_DECISION)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Pays the roll's cost and rolls the planar die.
    pub(in crate::engine) fn apply_planar_die_action(
        &mut self,
        action: &LegalAction,
        player_index: usize,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if !self.planar_die_roll_allowed(player_index) {
            return Err(EngineError::new(
                "the planar die is rolled only by the active player in a main phase with an empty stack",
            ));
        }
        let tapped_sources = self.apply_payment(
            player_index,
            action,
            replacement_pipeline::reborrow_chooser(&mut provider),
        )?;
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.roll_planar_die(&action.player_id);
        Ok(())
    }
}
