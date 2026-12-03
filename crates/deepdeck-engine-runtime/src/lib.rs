//! Standalone deterministic simulation runtime.
//!
//! Compiling this package excludes HTTP, sessions, analytics, and the
//! application server while retaining the engine's private unit tests.

pub use deepdeck_card_catalog as card_catalog;

#[cfg(feature = "oracle-compilation")]
pub use deepdeck_oracle::oracle;

pub mod engine;

pub mod game_piece_artifact;
pub mod game_rules;

// TEMPORARY (until the engine-state stage): the Oracle-compiling card model
// lives in `deepdeck-oracle-engine-contracts`, which depends on this crate, so
// it cannot be a dependency here. The engine still calls back into it to
// compile named cards and tokens; the engine-state stage inverts that call
// through a `CardDefinitionSource` trait and removes this cross-crate include
// and the `oracle-compilation` feature. This is the only allowed `#[path]`
// outside its own crate (scripts/check-engine-structure.ps1).
#[cfg(feature = "oracle-compilation")]
#[path = "../../deepdeck-oracle-engine-contracts/src/model.rs"]
pub mod model;

#[cfg(not(feature = "oracle-compilation"))]
#[path = "model_runtime.rs"]
pub mod model;
