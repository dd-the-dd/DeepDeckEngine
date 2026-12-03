//! Casting and activation: permissions, declarations, costs and payment.

mod ability_declarations;
mod activated_costs;
mod card_declarations;
mod costs;
mod declarations;
mod keyword_costs;

use super::*;

#[derive(Clone, Debug)]
pub(in crate::engine) struct CastingDeclaration {
    pub(in crate::engine) decisions: BTreeMap<String, Value>,
    pub(in crate::engine) targets: BTreeMap<String, TargetRef>,
    pub(in crate::engine) target_order: Vec<String>,
}
