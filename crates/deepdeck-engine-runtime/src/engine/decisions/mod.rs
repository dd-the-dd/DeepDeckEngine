//! The `DecisionProvider` contract, the providers the engine ships and the
//! engine's decision requests.

mod choices;
mod random_ai;
mod resolution;

pub use deepdeck_engine_state::{
    DecisionProvider, decision_number_bounds, validate_decision_card_instance_ids,
};
pub use random_ai::*;
