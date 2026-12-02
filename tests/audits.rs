//! mtg-engine reviewed-fixture audits and architecture probes (CI runs the quarantined ones non-blocking).
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test audits <file_stem>::` selects one former binary.

mod four_color_random_games;
mod hob_parser_batch;
mod hoc_parser_batch;
mod mill_deck_parser;
mod oracle_ground_truth;
mod oracle_parser_architecture;
