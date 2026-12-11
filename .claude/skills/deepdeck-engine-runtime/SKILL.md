---
name: deepdeck-engine-runtime
description: Second-level map of the DeepDeck rules runtime (crates/deepdeck-engine-runtime and deepdeck-engine-state) - which engine domain folder owns casting, costs, stack, triggers, combat, replacements, statics, decisions and executability validators. Use when a card compiles but behaves wrong in a game, or an IR node is not executable.
---

# Rules runtime (IR → game)

Second level of detail. For the whole Engine, see `deepdeck-engine-overview`.

The runtime never depends on the parser. It receives canonical IR and executes
it against the game state, asking a `DecisionProvider` whenever a player must
choose.

## Two crates

| Crate | Holds |
|---|---|
| `crates/deepdeck-engine-state/src/` | `GameState` (`state.rs`), read-only queries (`state_queries.rs`), `game_rules.rs`, `DecisionProvider` (`decision_provider.rs`), `EngineError` (`error.rs`), card definition source (`card_source.rs`) |
| `crates/deepdeck-engine-runtime/src/engine/` | `GameEngine` and every rule, one domain per folder |

## Domain folders (`crates/deepdeck-engine-runtime/src/engine/`)

| Folder / file | Rule area |
|---|---|
| `casting/` | Casting spells, total cost (base/alternative + increases, reductions, floors; then Delve/Convoke) |
| `resolution_costs/` | Costs paid while an effect resolves ("unless you pay…") |
| `mana.rs` | Mana-cost parsing and transformations (reuse it) |
| `stack/`, `priority/` | Stack objects, resolution, priority passes |
| `triggers/` | Trigger detection and putting triggers on the stack |
| `replacements/` | Replacement and prevention effects |
| `statics/` | Continuous effects and layers |
| `effects/`, `effect_domains/` | Executing IR effects (≈56 domain files: damage, draw, zones, counters…) |
| `actions/`, `decisions/`, `choice_procedures/` | Player actions, decision requests, choice procedures |
| `combat/`, `turn/`, `sba.rs` | Combat steps, turn structure, state-based actions |
| `zones/`, `references/`, `filters/`, `evaluation/` | Zone moves, object references, object filters, numeric evaluation |
| `support/` | **Executability validators** (`*_supported`): decide whether an IR node can run. "Incomplete" cards often stop here. |
| `card_facts/`, `simulation/`, `validation/` | Card facts, simulation types, setup validation |
| `command_zone/`, `attractions/`, `contraptions/` | Command zone, Attractions, Contraptions |
| `tests/` | Runtime tests (≈270 files), split by domain |

Rules for this crate (from `AGENTS.md`): `GameEngine` methods live in their
domain module, never in `engine/mod.rs`; narrowest visibility; validators in
`support/<domain>.rs` with alphabetical `Some("kind")` arms;
`scripts/check-engine-structure.ps1` enforces this.

## Find the code for a behavior

1. Find the IR kind the card emits (`/oracle/rules`, see `deepdeck-oracle-parser`).
2. `grep -rn '"<kind>"' crates/deepdeck-engine-runtime/src/engine/support` → is it executable?
3. `grep -rln '<kind>' crates/deepdeck-engine-runtime/src/engine/effect_domains` → where it runs.
4. Read only that function; write a runtime test in the matching `tests/` domain file.

Run only the runtime tests that match:
`cargo test -p deepdeck-engine-runtime --lib <filter>` (see `deepdeck-engine-testing`).
