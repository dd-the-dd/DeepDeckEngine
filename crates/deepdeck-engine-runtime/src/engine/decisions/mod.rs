//! The `DecisionProvider` contract, the providers the engine ships and the
//! engine's decision requests.

mod card_names;
mod choices;
mod object_sets;
mod random_ai;
mod resolution;

pub(in crate::engine) use card_names::OFFERED_ONLY;
pub use card_names::stated_card_name;
pub use deepdeck_engine_state::{
    DecisionProvider, decision_number_bounds, validate_decision_card_instance_ids,
};
pub(in crate::engine) use object_sets::{ObjectChoice, ObjectSets, SetOrder};
pub use random_ai::*;
