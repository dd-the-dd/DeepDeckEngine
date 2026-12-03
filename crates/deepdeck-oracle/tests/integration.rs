//! deepdeck-oracle integration tests.
//!
//! Each module is a former standalone `tests/*.rs` binary. Linking them into
//! one harness keeps a single copy of the engine per crate instead of one per
//! file. Register every new integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.
//! Test names keep the file stem as their first path segment, so
//! `cargo test --test integration <file_stem>::` selects one former binary.
//!
//! Card-level parser cases (exact cards, siblings and near-misses) are data:
//! `crates/deepdeck-parser-fixture-runner/fixtures`, recorded in
//! `docs/test-migration-ledger.md`. Keep only parser guards and lexical or
//! automaton internals here.

mod fsm_architecture_guard;
mod keyword_template_fsm;
mod lexical_state_machine;
mod machine_failure_diagnostic;
mod native_only_pipeline;
mod recognizer_provenance;
