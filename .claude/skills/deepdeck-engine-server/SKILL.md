---
name: deepdeck-engine-server
description: Second-level map of the DeepDeck Engine application layer (root crate src/) - HTTP routes, game sessions, the per-player view projection and the agent protocol. Use when a task is about what a player or agent sees, the HTTP API, sessions, lobbies or the Oracle HTTP endpoints.
---

# Server, sessions and player view

Second level of detail. For the whole Engine, see `deepdeck-engine-overview`.

The root crate `mtg-engine` (`src/`) wraps the runtime in an HTTP server
(default `127.0.0.1:8787`). The Learner talks to it.

| File | Holds |
|---|---|
| `src/http.rs` | All HTTP routes and `project_session_view` (what one viewer may see). Large file: grep, then read ranges. |
| `src/http_projection_tests.rs` | Tests of the per-viewer projection |
| `src/session.rs` | `GameSessionManager`, create/submit/update requests, `GameSessionView`, formats |
| `src/agent_protocol.rs` | Messages exchanged with remote agents |
| `src/game.rs`, `src/punching_bag.rs` | Game setup helpers, built-in opponent |
| `src/remote_ai.rs`, `src/pilot_catalog.rs` | Remote AI controllers and the pilot catalog |
| `src/observation_delta.rs`, `src/history_queue.rs` | Incremental observations and history |
| `src/analytics.rs`, `src/local_deck_flags.rs`, `src/local_app.rs` | Deck analytics, local deck flags, local app glue |
| `src/main.rs` | Server entry (`MTG_ENGINE_ADDR`, `MTG_UI_ADDR`) |

Main routes: `/health`, `/oracle/parse`, `/oracle/rules`, `/cards/lookup`,
`/cards/sets`, `/game/sessions` (+ `/join`, `/from-local-decks`),
`/game/lobbies`, `/game/matchmaking`, `/game/decision-options`,
`/game/decks/legal`, `/game/formats`, `/game/setups/validate`,
`/game/simulate`, `/ai/agents`, `/ai/controllers`, `/analytics/decks`.
Find a handler with `grep -n '"/game/sessions' src/http.rs`.

## Hidden information

`project_session_view` (in `src/http.rs`) decides what each viewer sees: hand
and library cards are hidden unless a rule modifier makes them known (for example
`knownLibraryCards` after Ponder, sets the `knownToViewer` flag). When an agent "does not see" something,
start there and test with `cargo test -p mtg-engine --lib projection`
(the tests in `src/http_projection_tests.rs` are a module of `src/http.rs`).

Run the server locally: `cargo run --locked --bin mtg-engine-server`.
On Windows a running `mtg-engine-server.exe` blocks relinking; stop it or run
a copied binary.
