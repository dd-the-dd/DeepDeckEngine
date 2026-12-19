# Exploration copies of a game session

A local client can copy a game session and explore the copy without touching
the original: try a line, compare outcomes, discard the copy.

## Routes

| Route | Effect |
| --- | --- |
| `POST /game/sessions/{id}/fork` | Creates a new session that awaits the same decision in the same state. Body (optional): `{ "imposeChance": true }`. |
| `DELETE /game/sessions/{id}` | Discards a session or a copy. |
| `GET /game/sessions/{id}` | Local views carry `stateFingerprint`. |

Only a session awaiting a decision can be copied. Network games, sessions with
external AI controllers and sessions with a decision clock cannot be copied:
their inputs are not reproducible.

## How a copy is made

A session's game runs on its own thread, so its call stack cannot be cloned.
A session is a deterministic function of its creation request and of the
inputs its game consumed (choices, concessions, hold-priority changes): the
engine and its built-in players are seeded and keep no hash-ordered state.
The copy replays that input log in a new session until it reaches the pending
decision, and it is accepted only if its state equals the original's;
otherwise it is discarded and the fork fails. Copies never enter the official
history or analytics.

## Imposed chance

With `imposeChance` (the default), every hidden random outcome after the copy
point is a `chance` decision instead of a draw from the engine's random
generator, whichever player it concerns:

- a card draw whose top card is not known: the options are the library's
  unknown cards grouped by name;
- looking at the top cards of a library;
- a random selection of cards (such as a random discard) or of players, a
  random hand card, a random spellbook card.

Each option's `decisions` carry `chanceEvent`, `chanceOutcome`, `chanceWeight`
(equivalent elementary outcomes) and `chanceTotal`. The engine applies the
chosen outcome under the rules; weighting outcomes by probability is the
client's job. A card whose identity a chance decision fixed keeps it until its
library is shuffled. Ordinary sessions never impose chance and consume the
random generator exactly as before.

Not yet imposed: random integers, random discard costs, random player
iterations, milling and other effects that read the top of a library without
looking at it, and cards put into a library without a shuffle (they are
treated as unknown).

## State fingerprint

`stateFingerprint` is a stable FNV-1a hash of the game state with the event
log reduced to the current turn's events as an unordered multiset. Two lines
that reach the same position share it, so a search can detect transpositions.
It is computed from the full state, so it is only given to local tables.
