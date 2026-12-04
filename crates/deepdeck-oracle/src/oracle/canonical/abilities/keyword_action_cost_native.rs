//! Lowers keyword actions read as activation costs
//! (`automata/keyword_action_payment.rs`) onto the engine's cost schema.
//!
//! - `waterbend {N}` (CR 701.67a) is `payWaterbend`: N generic mana, where
//!   each untapped artifact or creature the payer taps pays for {1}. `{X}`
//!   is the activation's announced X.
//! - `collect evidence N` (CR 701.59a) is the generic total-mana-value exile
//!   cost over the payer's graveyard, carrying the named action so the
//!   engine records that evidence was collected.
//! - `forage` (CR 701.61a) is the engine's forage cost: three graveyard cards
//!   exiled or one Food sacrificed, as the payer chooses while paying.
use super::super::*;

pub(in crate::oracle::canonical) fn lower_keyword_action_activation_cost(
    action: &KeywordActionPaymentNode,
) -> Value {
    match action {
        KeywordActionPaymentNode::Waterbend { amount, .. } => json!({
            "kind": "payWaterbend",
            "amount": lower_numeric_atom(*amount),
        }),
        KeywordActionPaymentNode::CollectEvidence { amount } => json!({
            "kind": "exileCardsWithTotalManaValue",
            "minimum": match amount {
                NumericAtom::Integer(value) => json!(value),
                // The activation projection admits only a literal amount.
                NumericAtom::VariableX => lower_numeric_atom(*amount),
            },
            "namedAction": "collectEvidence",
        }),
        KeywordActionPaymentNode::Forage => json!({ "kind": "forage" }),
        // The activation projection refuses behold before lowering.
        KeywordActionPaymentNode::Behold { .. } => json!({
            "kind": "keywordActionCost",
            "action": "behold",
        }),
    }
}
