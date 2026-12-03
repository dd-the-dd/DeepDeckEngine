//! deepdeck-runtime-fixture-runner integration tests.
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test integration <file_stem>::` selects one former binary.

mod activation_zone_validation;
mod cast_declaration_decisions;
mod event_count_assertion;
mod explicit_empty_rules;
mod initial_permanent_counters;
mod play_land;
mod player_counter_assertion;
mod run_postcombat_main;
