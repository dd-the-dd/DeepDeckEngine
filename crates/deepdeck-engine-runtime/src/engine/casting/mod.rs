//! Casting and activation: permissions, declarations, costs and payment.

mod ability_declarations;
mod activated_costs;
mod activation;
mod card_declarations;
mod costs;
mod declarations;
mod keyword_costs;
mod payment;
mod permissions;

use super::*;

pub(in crate::engine) use costs::{
    SpellCastOrigin, spell_grant_origin_admits, spell_grant_origin_supported,
};

#[derive(Clone, Debug)]
pub(in crate::engine) struct CastingDeclaration {
    pub(in crate::engine) decisions: BTreeMap<String, Value>,
    pub(in crate::engine) targets: BTreeMap<String, TargetRef>,
    pub(in crate::engine) target_order: Vec<String>,
}
