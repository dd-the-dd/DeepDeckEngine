//! mtg-engine slow suites: full-game simulations and deck playthroughs.
//!
//! The quick ones are unit tests; the long ones are listed in
//! `tests/acceptance-tests.txt` and run once a week. Run it locally with
//! `cargo test --test slow` (one former binary: `cargo test --test slow <file_stem>::`).
//! Register every such integration-test file here (`mod <file_stem>;`);
//! `scripts/check-unit-test-partitions.ps1` rejects unregistered files.

mod best_of_session;
mod four_color_random_games;
mod multiplayer_simulation;
mod random_game_engine;
