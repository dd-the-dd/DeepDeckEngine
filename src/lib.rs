pub mod agent_protocol;
pub mod analytics;
pub use deepdeck_card_catalog as card_catalog;
pub mod game;
pub mod history_queue;
pub mod http;
pub mod local_app;
mod local_deck_flags;
pub mod observation_delta;
pub use deepdeck_oracle::oracle;
pub mod pilot_catalog;
pub mod punching_bag;
pub mod remote_ai;
pub mod session;

pub use deepdeck_card_compiler as model;
pub use deepdeck_engine_runtime::{engine, game_rules};

/// Install the Oracle card compiler as the process's card definition source,
/// so engines and rule executability compile named cards, tokens and
/// dungeons from Oracle text. Idempotent; the server and every engine entry
/// point of this crate call it.
pub fn install_card_compiler() {
    model::install_oracle_card_source();
}
