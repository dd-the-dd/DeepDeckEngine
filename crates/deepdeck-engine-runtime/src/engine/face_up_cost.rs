//! The nonmana cost of turning a face-down permanent face up (CR 702.37e,
//! 702.168d): "show all players what the permanent's morph cost would be if
//! it were face up, pay that cost, then turn the permanent face up". A
//! morph cost written after an em dash (`Morph—Discard a card.`) is the
//! shared resolution `CostProgram` (the one an `unless` payment or a Ward
//! cost uses), paid by the permanent's controller while taking the special
//! action. The special action is offered only while the whole program is
//! payable (CR 118.3) and, once taken, the program is paid in full.

use super::*;

impl GameEngine {
    /// The resolution cost program of a printed morph or disguise cost, or
    /// `None` for a mana cost (paid by the ordinary mana payment).
    pub(in crate::engine) fn face_up_cost_program(printed: &CardDefinition) -> Option<Value> {
        morph_ability(printed)
            .map(|ability| &ability["cost"])
            .filter(|cost| value_kind(cost) != Some("payMana"))
            .cloned()
    }

    /// The special action's own source: the face-down permanent, controlled
    /// by the player turning it face up.
    fn face_up_cost_source(permanent: &CardInstance) -> StackObject {
        StackObject {
            id: format!("turnFaceUp:{}", permanent.instance_id),
            controller: permanent.controller.clone(),
            card: permanent.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("specialAction".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        }
    }

    /// Whether the controller can pay the whole program now (CR 118.3).
    pub(in crate::engine) fn face_up_cost_program_payable(
        &self,
        permanent: &CardInstance,
        cost: &Value,
    ) -> Result<bool, EngineError> {
        let program = resolution_costs::CostProgram::decode(cost)?;
        let source = Self::face_up_cost_source(permanent);
        Ok(self
            .prepare_resolution_cost_payment(
                &permanent.controller,
                program,
                &source,
                &BTreeMap::new(),
                &BTreeMap::new(),
            )?
            .payable())
    }

    /// Pays the program while turning the permanent face up; the special
    /// action is illegal (and nothing happens) if it can no longer be paid.
    pub(in crate::engine) fn pay_face_up_cost_program(
        &mut self,
        permanent: &CardInstance,
        cost: &Value,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let program = resolution_costs::CostProgram::decode(cost)?;
        let source = Self::face_up_cost_source(permanent);
        let paid = self.pay_resolution_cost_if_able(
            &permanent.controller,
            program,
            &source,
            &BTreeMap::new(),
            &BTreeMap::new(),
            provider,
        )?;
        if paid {
            Ok(())
        } else {
            Err(EngineError::new(
                "the cost to turn this permanent face up cannot be paid",
            ))
        }
    }
}
