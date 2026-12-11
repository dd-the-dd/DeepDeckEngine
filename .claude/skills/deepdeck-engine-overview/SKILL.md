---
name: deepdeck-engine-overview
description: Plain-language map of the DeepDeck Engine (Rust MTG rules engine + Oracle compiler) and a routing table from a task to the one area, skill and files it touches. Load first for any Engine task, before reading code, to pick the narrow place to work.
---

# DeepDeck Engine: the map

This is the **first level** of detail. It explains what each part does and sends
you to the narrower skill for the part your task touches. Read only the area
skill you need; do not explore the repository.

## What the Engine does, in one paragraph

The Engine plays Magic: The Gathering. It reads each card's Oracle text (the
English rules text) and **compiles** it into small typed building blocks (the
IR: "deal damage", "draw", "target creature an opponent controls"...). The
**runtime** then executes those blocks under the game rules: casting, costs,
the stack, triggers, combat, state-based actions. An **HTTP server** wraps
the runtime so the Learner (and humans) can create games, see a player's
view, and answer decisions.

```
Oracle text ──► card structure ──► ability boundaries ──► grammar (automata)
            ──► canonical IR ──► executability check ──► runtime ──► HTTP / sessions
            (deepdeck-oracle)                              (engine-runtime)   (src/)
```

## Where things live

| Part | Path | Area skill |
|---|---|---|
| Oracle compiler (text → IR) | `crates/deepdeck-oracle/src/oracle/` | `deepdeck-oracle-parser` |
| Keyword definitions, ability catalog | `data/ability-catalog/` | `deepdeck-oracle-parser` |
| Card face/part structure (first step for any card) | `crates/deepdeck-oracle/src/oracle/card_structure.rs` | `deepdeck-card-structure` |
| Game rules runtime | `crates/deepdeck-engine-runtime/src/engine/` | `deepdeck-engine-runtime` |
| Game state, card definitions, decisions | `crates/deepdeck-engine-state/` | `deepdeck-engine-runtime` |
| Parser ↔ runtime contracts | `crates/deepdeck-oracle-engine-contracts/` | `deepdeck-engine-testing` |
| HTTP server, sessions, player view | `src/` (root crate `mtg-engine`) | `deepdeck-engine-server` |
| Card catalog, card compiler | `crates/deepdeck-card-catalog/`, `crates/deepdeck-card-compiler/` | `deepdeck-engine-runtime` |
| Fixture runners, CI, probes | `crates/*-fixture-runner/`, `scripts/` | `deepdeck-engine-testing` |

The rules every change must follow are in `AGENTS.md` (always loaded). The
deep design contract is `docs/oracle-compositional-compiler.md`; read only the
section you need.

## Route the task

| The task says... | Go to | Usually touches |
|---|---|---|
| "card X does not parse / is incomplete" | `deepdeck-card-structure`, then `deepdeck-cover-card` | parser only |
| "keyword K fails" / keyword reminder text | `deepdeck-oracle-parser` (keyword templates) | `data/ability-catalog/keyword-templates-v1.json`, `canonical/abilities/` |
| "cost X is paid at the wrong time" | `deepdeck-oracle-parser` (costs) then `deepdeck-engine-runtime` (casting, resolution_costs) | both |
| "card parses but does the wrong thing in game" | `deepdeck-engine-runtime` | one domain under `engine/` |
| "the agent / player view does not see X" | `deepdeck-engine-server` | `src/http.rs`, `src/session.rs` |
| "CI fails" / "how do I test this" | `deepdeck-engine-testing` | scripts, fixtures |
| "plan a batch" / spawn agents / write a workflow | `deepdeck-lean-agents` (budget ~5M tokens per batch) | none |

## Budget discipline (every agent, every task)

Tokens are re-read on every call, so context size is the cost.

- Start from this table, name the files you own, then read **only line
  ranges** found with `grep -n`. Never read a whole large file, the whole diff
  or the corpus (`*.jsonl`). 35 Rust files exceed 2,000 lines; the project hook
  `.claude/hooks/guard_large_read.py` refuses whole reads above 400 lines.
- Run tests and probes through commands that print a short summary
  (`| Select-Object -Last 30`, `--quiet`, a script's summary line). Never dump
  full test output or JSON into context.
- Build only the crate you changed (`cargo test -p <crate> ...`); do not run the
  whole workspace on each edit.
- Stop and report when the narrow scope turns out wrong, instead of widening
  the search across the repository.
