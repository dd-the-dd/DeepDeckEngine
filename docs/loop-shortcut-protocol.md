# Loop shortcut protocol (CR 732.2–732.3)

The engine detects a repeated action sequence, lets the looping player propose
an iteration count, lets every other player accept or shorten it and choose
where it stops, then performs the agreed iterations in-process. Agents and the
UI only answer ordinary decisions through
`POST /game/sessions/{id}/actions` (`{revision, decisionId, actionId,
numberValue?, cardInstanceIds?}`); the engine stays the source of truth.

Code: `crates/deepdeck-engine-runtime/src/engine/priority/loop_protocol.rs`
(recording, detection, replay) and `loop_negotiation.rs` (decisions).
Tests: `priority/loop_protocol_tests.rs` (Aluren + Whitemane Lion).

## Detection

A loop iteration of player P is every decision between two of P's priority
decisions with an empty stack. P is offered the shortcut when its last two
iterations:

- made the same decisions (same player, decision kind, choice and stack size;
  same answer, compared without option ids);
- included at least one action of P other than passing;
- changed the game by the same amounts (life, counters, mana pool, zone sizes,
  permanents grouped by characteristics) in the same turn and step;
- did not use the random generator (CR 732.3: never offered for a loop whose
  result depends on chance).

## Decisions

### 1. Proposal: a priority option (looping player)

While the loop holds, P's priority decision gets one extra option, after the
legal actions. Choosing it is optional; P may keep playing manually.

```json
{
  "id": "loop-shortcut:propose:<turn>:<playerId>:<n>",
  "kind": "proposeLoopShortcut",
  "playerId": "player-0",
  "label": "Shortcut the loop: Cast Whitemane Lion",
  "decisions": {
    "loopBody": ["Cast Whitemane Lion"],
    "loopBodyDecisionCount": 1,
    "maximumIterations": 1000
  }
}
```

Answer: `{"actionId": "<that id>", "decisionId": "<priority decision id>"}`.

### 2. Iteration count (looping player)

`kind: "resolutionChoice"`, `choice.kind: "numberSelection"`,
`choice.decisionId: "loopShortcutIterations"`, `minimum: 1`,
`maximum: 1000`. Answer with `numberValue` (and the single option's
`actionId`, `choose-number:loopShortcutIterations`).

### 3. Response (each other player, in turn order, CR 732.2b)

`kind: "resolutionChoice"`, `choice.kind: "numberSelection"`,
`choice.decisionId: "loopShortcutAcceptedIterations"`, `minimum: 0`,
`maximum`: the count still on the table. Answering the maximum accepts it; a
smaller number shortens it; `0` cancels it and play continues manually.

### 4. Breakpoints (each other player that accepted at least 1)

`kind: "resolutionChoice"`, `choice.kind: "optionSelection"`,
`choice.decisionId: "loopShortcutBreakpoints"`,
`choice.options: ["newLegalAction", "cardToGraveyard", "draw", "lifeChange"]`.
Each of the 16 options is one subset, in `decisions.loopShortcutBreakpoints`;
the first option keeps all four (the default), the last keeps none:

```json
{
  "id": "loop-shortcut:breakpoints:player-1:15",
  "kind": "chooseResolution",
  "label": "Stop on: newLegalAction, cardToGraveyard, draw, lifeChange",
  "decisions": {
    "loopShortcutBreakpoints": ["newLegalAction", "cardToGraveyard", "draw", "lifeChange"]
  }
}
```

| Breakpoint | Fires when |
|---|---|
| `newLegalAction` | the player's priority options contain an action (kind + source object + cast/activation route, ignoring targets, payments and mana abilities) absent from its options in the recorded iteration |
| `cardToGraveyard` | a card enters the player's graveyard |
| `draw` | the player draws a card |
| `lifeChange` | the player's life total changes |

## Execution

The final count is the smallest accepted one. The recorded iteration answers
every decision again without asking anyone; each step is executed by the
normal engine, so triggers, state-based actions, hidden information and the
event history are exactly those of manual play. The shortcut stops, and the
current decision goes to its player, when:

- the agreed iterations are done (the looping player gets its priority);
- a breakpoint fired: the defender gets its next priority decision (or the
  looping player at the end of the iteration if that defender is not asked);
- a decision differs from the recording, or a decision the recording did not
  make appears (for example a defender who could not act before now can);
- the random generator was used;
- the game ends or the priority window closes.

Each shortcut leaves one `loopShortcutCompleted` event:

```json
{
  "loopingPlayerId": "player-0",
  "requestedIterations": 6,
  "performedIterations": 6,
  "stopReason": "completed | breakpoint | divergence | randomness | gameEnded | windowEnded | shortened",
  "breakpoint": {"playerId": "player-1", "kind": "newLegalAction"},
  "bodyLength": 1,
  "firstEventSequence": 120,
  "lastEventSequence": 410,
  "negotiation": {"proposedIterations": 6, "acceptedIterations": 6, "loopBody": ["Cast Whitemane Lion"],
                  "responses": [{"playerId": "player-1", "acceptedIterations": 6, "breakpoints": []}]}
}
```

The events of the performed iterations stay in the history (rules read it);
`firstEventSequence`..`lastEventSequence` lets a UI collapse them.

### Replay cost

A replayed priority decision does not enumerate the player's legal actions
(`priority/loop_replay.rs`):

- The looping player's recorded action is validated alone: the legal actions
  of its one source object (the card cast or the permanent activated) must
  still contain it with the same route, targets and payment, as for a
  submitted action. Otherwise the replay stops with `divergence`.
- Whether a player is asked at all (it has a non-mana action), and a
  `newLegalAction` defender's option identities, come from an option summary
  cached by a digest of what the player's options depend on: the step, the
  stack, permissions and rule modifiers, every permanent and every graveyard
  and exile card, and the player's own life, counters, mana pool, land plays,
  hand, command zone and library. A summary is computed only for a digest not
  seen before in the window, and that computation stops at the first option
  that answers the question (an option of a new identity, or one that makes
  the player asked). A recorded pass is confirmed by one of the sources the
  player could use when the loop was recorded still having an action.
- The other breakpoints read the event history and the defender's life and
  graveyard, without enumerating anything.

The engine still executes every step (cast, triggers, state-based actions,
events). The benchmarks `loop_shortcut_replay_benchmark` and
`winning_loop_shortcut_benchmark` (in `priority/loop_protocol_tests.rs`, run
with `DEEPDECK_PERF_BENCH=1`) time 1000 replayed iterations and a winning loop
from the proposal to game over.

## Limits

- Mandatory loops (CR 732.4, 732.5) keep their existing handling (the game is a
  draw when automatic resolution repeats a state).
- A loop whose iterations create new objects that a later iteration chooses
  (for example sacrificing the token created by the previous iteration) does not
  repeat with the same answers and is not offered.
- The older single-action repetition count (`loopIterations`) still exists and
  can be asked at an action's second repetition.
