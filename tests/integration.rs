//! mtg-engine integration tests gated by CI.
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test integration <file_stem>::` selects one former binary.

mod agent_manifest_contract;
mod backend_contract;
mod commander_qualification;
mod deck_storage_sections;
mod exploration_session;
mod game_position_session;
mod interactive_session;
mod oracle_parser_architecture;
mod outside_game_dungeons;
mod player_control_session;

// `playable_model` stays a separate `[[test]]` binary: it points the card
// catalog's process-wide `OnceLock` at a fixture through
// `MTG_CARD_CATALOG_PATH`, which must not race the other suites.
