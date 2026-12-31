//! Standalone deterministic simulation runtime.
//!
//! Compiling this package excludes HTTP, sessions, analytics, the application
//! server and the Oracle compiler while retaining the engine's private unit
//! tests. Card definitions the game state does not carry come from the
//! process's `CardDefinitionSource` (`deepdeck-engine-state`).

pub mod engine;

pub use deepdeck_engine_state::{game_piece_artifact, game_rules};

// The engine's private unit tests build their scenarios from Oracle text with
// the card compiler, which links the ordinary build of this crate.
#[cfg(test)]
use deepdeck_card_compiler as model;
#[cfg(test)]
use deepdeck_oracle::oracle;
// proof
