//! deepdeck-oracle-engine-contracts integration tests.
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test integration <file_stem>::` selects one former binary.
//!
//! Card-level contracts are data: input-mode rows in
//! `crates/deepdeck-contract-fixture-runner/fixtures`, recorded in
//! `docs/test-migration-ledger.md`. Keep only cross-boundary guards here.

mod card_structure_factory;
mod parser_runtime_boundary;
