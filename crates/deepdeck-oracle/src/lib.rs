//! Standalone Oracle-text parser boundary.
//!
//! The parser lives in `crates/deepdeck-oracle/src/oracle/`. The card catalog is its own crate,
//! compiled once and re-exported here so `crate::card_catalog` paths and the
//! public `deepdeck_oracle::card_catalog` path keep working.

pub use deepdeck_card_catalog as card_catalog;

pub mod oracle;
