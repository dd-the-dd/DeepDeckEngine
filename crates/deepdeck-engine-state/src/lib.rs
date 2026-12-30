//! The engine's state model and the contracts around it.
//!
//! This crate holds what every engine client shares without the rules
//! engine itself: the serialized game state and card definitions, legal
//! actions and decision requests, the `DecisionProvider` contract, engine
//! errors, format rules (`game_rules`) and the `CardDefinitionSource`
//! through which the engine obtains card definitions it does not find in the
//! game state (named tokens, conjured cards, outside-game dungeons).

mod action_selection;
pub mod card_source;
pub mod command_zone_variants;
mod decision_provider;
mod error;
pub mod game_piece_artifact;
pub mod game_rules;
mod player_control;
mod printed_values;
mod selection_constraint;
pub mod state;
mod state_queries;

pub use action_selection::{ActionSelection, STAGED_TARGETS};
pub use card_source::CardDefinitionSource;
pub use command_zone_variants::{CommandZoneVariants, PlanarDieRolls, VariantDeck};
pub use decision_provider::{
    DecisionProvider, OpenNumber, OpenPayment, OpenedCard, PaymentProposal, PaymentSource,
    PlayableCard, PriorityProposal, PriorityProposalRequest, ProposalRefusal,
    decision_number_bounds, validate_decision_card_instance_ids,
};
pub use error::EngineError;
pub use player_control::{PLAYER_CONTROL, player_control_record};
pub use printed_values::{PrintedValue, printed_value, restore_printed_values};
pub use selection_constraint::SelectionConstraint;
pub use state::*;
