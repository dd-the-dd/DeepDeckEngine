---
name: deepdeck-engine-testing
description: Second-level guide to testing a DeepDeck Engine change cheaply - which fixture runner or cargo filter proves which layer, the CI steps, and how to keep build and test output small. Use before running any cargo test, fixture, probe or CI check in the Engine.
---

# Testing the Engine without waste

Second level of detail. For the whole Engine, see `deepdeck-engine-overview`.
Test tiers are defined in `docs/oracle-compositional-compiler.md`, section
"Choisir les tests pour une boucle courte".

## Pick the smallest proof for the layer you changed

| Changed layer | Proof | Command |
|---|---|---|
| Parser, a few cards | Parser DATA fixture (no runtime compile) | `./scripts/run-parser-fixture.ps1 -Fixture <json or dir> [-Build]` |
| Parser ↔ runtime contract | Contract fixture | `./scripts/run-contract-fixture.ps1 -Fixture <json> [-Build]` |
| Runtime behavior | Runtime fixture | `./scripts/run-runtime-fixture.ps1 -Fixture <json> [-Build]` |
| Parser Rust unit | One integration module | `cargo test -p deepdeck-oracle --test integration <module>::` |
| Runtime Rust unit | One filter | `cargo test -p deepdeck-engine-runtime --lib <filter>` |
| Server / projection | One filter | `cargo test -p mtg-engine --lib <filter>` |
| One card end to end | Migration helper | `./scripts/test-card-migration.ps1 -ParserTest … -DomainTest …` |

`-Build` only once after a source change; fixture-only iterations reuse the
binary. Fixtures live in `crates/deepdeck-parser-fixture-runner/fixtures/`,
`crates/deepdeck-contract-fixture-runner/fixtures/` and
`crates/deepdeck-runtime-fixture-runner/fixtures/`. A known gap is a fixture row
that pins today's diagnostic, never an ignored Rust test.

## CI (`.github/workflows/`), run only before pushing

`cargo fmt --all -- --check` → `cargo check --locked --all-targets` →
`./scripts/check-unit-test-partitions.ps1` → `./scripts/check-test-migration-ledger.ps1`
→ `./scripts/check-engine-structure.ps1` → `./scripts/check-public-tree.ps1`;
in parallel, `python scripts/test_tiers.py run unit <package>` for each package
the change reaches, and `./scripts/run-fixture-gates.ps1 -TargetDirectory target`.
Acceptance tests (`tests/acceptance-tests.txt`) run once a week, or by hand:
`python scripts/test_tiers.py run acceptance <group>`.

## Keep output out of the context

- Pipe every test or build through a summary:
  `… 2>&1 | Select-String -Pattern 'test result|FAILED|error\[|panicked' | Select-Object -First 20`.
- Write a fixture report to a file (`-ReportJson <path>`) and print only its
  totals and failing names, never the whole JSON.
- On Windows, a running `mtg-engine-server.exe` blocks relinking: stop it or run a copy.
- Build one crate at a time (`-p <crate>`); `scripts/test-fast.ps1` sets the
  shared Cargo lane defaults (`CARGO_BUILD_JOBS=1`).
- Report compile time separately from test time.
