//! mtg-engine slow suites: full-game simulations and deck playthroughs.
//!
//! They are proofs of engine robustness, not per-change unit checks, so CI
//! runs this harness in the non-blocking `slow` job (pushes to main and manual
//! dispatch) instead of the blocking `rust` job. Run it locally with
//! `cargo test --test slow` (one former binary: `cargo test --test slow <file_stem>::`).
//! Register every slow integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.

mod best_of_session;
mod four_color_random_games;
mod multiplayer_simulation;
mod random_game_engine;
