//! Casting and activation: permissions, declarations, costs and payment.

mod ability_declarations;
mod activated_costs;
mod activation;
mod assist;
mod card_declarations;
mod costs;
mod declarations;
mod graveyard_exile_payment;
mod half_lands_sacrifice;
mod keyword_costs;
mod payment;
mod permissions;
mod staged_targets;

use super::*;

pub(in crate::engine) use assist::{CastManaBill, with_assist_receipt};
pub(in crate::engine) use costs::{
    SpellCastOrigin, fixed_set_cost_supported, spell_grant_origin_admits,
    spell_grant_origin_supported,
};
pub(in crate::engine) use graveyard_exile_payment::{
    DELVE_CARDS, declared_delve_payment, declared_payment_count, has_delve, payment_count_key,
    payment_deferred_key,
};
pub(in crate::engine) use half_lands_sacrifice::KEPT_LANDS;
pub(in crate::engine) use keyword_costs::HARMONIZE_TAP_DECISION;
pub(in crate::engine) use staged_targets::{STAGED_TARGETS, TargetStaging, TargetingSource};

#[derive(Clone, Debug)]
pub(in crate::engine) struct CastingDeclaration {
    pub(in crate::engine) decisions: BTreeMap<String, Value>,
    pub(in crate::engine) targets: BTreeMap<String, TargetRef>,
    pub(in crate::engine) target_order: Vec<String>,
}
