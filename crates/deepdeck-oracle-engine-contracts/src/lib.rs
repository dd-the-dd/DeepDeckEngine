//! Cross-crate Oracle IR to engine executability contracts.
//!
//! This package joins the public parser, card compiler and parser-free
//! runtime boundaries. It must not compile a private second copy of any of
//! them.

pub use deepdeck_card_compiler as model;
pub use deepdeck_engine_runtime::engine;
pub use deepdeck_oracle::{card_catalog, oracle};
