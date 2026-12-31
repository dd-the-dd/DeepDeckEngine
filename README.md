# DeepDeckEngine

DeepDeckEngine is the public, authoritative Rust implementation of Deep Deck's
Magic: The Gathering Oracle parser, legal-action engine, state transitions,
local HTTP server, and agent-session protocol.

The hosted Deep Deck League website, accounts, rankings, matchmaking and
private model weights are deliberately not part of this repository. The Pixi
renderer and local visual client live in the independent
[`DeepDeckPixi`](https://github.com/dd-the-dd/DeepDeckPixi) repository.

## Quick start

Install the Rust toolchain, then run:

```powershell
cargo test --locked
cargo run --locked --bin mtg-engine-server
```

The API listens on `http://127.0.0.1:8787` by default. Set
`MTG_ENGINE_ADDR=0.0.0.0:8787` when it must accept connections outside the
current machine. `GET /health` is the readiness endpoint.

## Card catalog

Bulk card data and copyrighted card images are not committed. Endpoints that
need the minimized catalog resolve `data/cards-minimized.json` or the explicit
path in `MTG_CARD_CATALOG_PATH`. See [data/README.md](data/README.md).

## Agent protocol

### Commander qualification tables (0.1.3)

Commander remains a four-player, 40-life format. An organizer may explicitly
set `allowShortCommanderPod: true` when creating a local-deck or network game
to resolve a qualification tie at a two- or three-player Commander table.
The flag is off by default, is rejected for other formats, and does not switch
to Duel Commander or remove commander rules. It accepts only two to four seats;
ordinary Commander requests still require exactly four. This opt-in is not an
automatic tournament scheduler or a replacement for the organizer's result proof.

The WebSocket agent protocol is implemented in `src/agent_protocol.rs`. A
server can require an API key by setting `MTG_ENGINE_API_KEY`; clients then send
that key during registration. Never commit real keys or `.env` files.
The versioned `agent-manifest/v1` JSON Schema and compatibility fixtures live in
[`contracts/agent-manifest/v1`](contracts/agent-manifest/v1). Release archives and
containers include this contract bundle for SDK and integration consumers.

## Public contracts and releases

- Rust owns Oracle parsing, legal actions and game-state mutation.
- Breaking API or replay-schema changes require a versioned migration note.
- DeepDeckPixi releases declare the DeepDeckEngine versions they support.
- Consumers should pin a release tag or commit SHA, never a floating `main`.

## Development

```powershell
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo test --locked
pwsh ./scripts/check-public-tree.ps1
```

The workspace has three compilation boundaries for fast card migration:

```powershell
# Parser-only semantic fixtures; does not compile the simulation runtime.
# Every crate links its tests/*.rs files into one `integration` harness; the
# file stem is the first segment of each test name.
cargo test -p deepdeck-oracle --test integration card_coverage::

# Parser-only Scryfall audit in official set order.
$env:AUDIT_CARD_BY_CARD='1'
$env:AUDIT_COLLECTOR='69'
cargo run -p deepdeck-oracle --features audit-cli --example audit_parser_set -- set:msh

# Runtime proof for a card (one runtime unit-test binary for every filter).
cargo test -p deepdeck-engine-runtime --lib parsed_mana_symbol_cast_trigger_filters

# Parser IR to runtime-schema contract regression.
cargo test -p deepdeck-oracle-engine-contracts reusable_marvel_leaves
```

`deepdeck-oracle` owns Oracle text to primitive IR. `deepdeck-engine-runtime`
owns deterministic simulation and rule executability. `mtg-engine` contains the
HTTP/session/application layer. The contract-only package keeps private parser
tests coupled to the public runtime validator without putting that cost in the
parser edit loop.

`cargo check --all-targets` is intentionally part of CI because it type-checks
every target.

Tests are of two kinds, and run at two moments:

- **Unit tests** guard a rule in one piece of code and take under about a second.
  A pull request runs those of the crates it changes and of every crate that uses
  them, one CI job per part; main runs all of them, unless the merge has exactly
  the files of a pull request that was green.
- **Acceptance tests** keep a promise told in game words: a line or a game played
  through the real Engine, or a search of several seconds. They run once a week on
  main, Windows included, or by hand (`gh workflow run acceptance.yml -f group=<group>`)
  before installing a version that touches them. A red week names each broken
  promise and the merges since the last green one.

`tests/acceptance-tests.txt` lists the acceptance tests; everything else is a unit
test. `scripts/test_tiers.py` reads both kinds from the compiled binaries and fails
when they do not add up to the whole. The same commands work locally:

```powershell
python scripts/test_tiers.py run unit deepdeck-agent-v5
python scripts/test_tiers.py run acceptance <group>
```

`scripts/check-unit-test-partitions.ps1` guards the
static inventory: dedicated engine test files must be reachable, legacy
`ci-unit-tests-N` cfgs are rejected, and every `tests/*.rs` file must be a
`mod` of exactly one `[[test]]` harness (packages set `autotests = false`, so a
new file that is not registered would otherwise never compile).
CI also blocks on the data fixture gates (`scripts/run-fixture-gates.ps1`:
parser fixtures in NativeOnly and Full mode, contract and runtime fixtures).
Known grammar gaps are known-gap fixture rows that pin today's diagnostic, never
ignored Rust tests; `docs/test-migration-ledger.md` maps every Rust test that a
fixture replaced, and `scripts/check-test-migration-ledger.ps1` keeps it valid.
Full-game simulations live in `cargo test --test slow`; the long ones are acceptance tests.

See [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

## Supporters

DeepDeckEngine is free and open source. Members of the
[Deep Deck League Patreon](https://www.patreon.com/c/DeepDeckLeague) help pay
for the servers and the work behind it. Names appear here with each member's
consent, as they asked to be credited.

### Founders

Ten numbered seats. All seats are open.

### League Architects

Be the first.

### Decksmiths

Be the first.

### A Little Mana

Be the first.
