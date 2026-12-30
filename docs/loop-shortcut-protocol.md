# Loop shortcut protocol (CR 732.2–732.3)

The engine detects a repeated action sequence, lets the looping player propose
an iteration count, lets every other player accept or shorten it and choose
where it stops, then performs the agreed iterations in-process. Agents and the
UI only answer ordinary decisions through
`POST /game/sessions/{id}/actions` (`{revision, decisionId, actionId,
numberValue?, cardInstanceIds?}`); the engine stays the source of truth.

Code: `crates/deepdeck-engine-runtime/src/engine/priority/loop_protocol.rs`
(recording, detection, replay) and `loop_negotiation.rs` (decisions).
Tests: `priority/loop_protocol_tests.rs` (Aluren + Whitemane Lion; an Equip {0}
Equipment moved between two creatures for loops of period 2) and
`priority/loop_stack_tests.rs` (Nomads en-Kor + Cephalid Illusionist, resolved
one by one or piled up on the stack).

## Passing until the stack has resolved

With two or more objects on the stack, a player that is asked for priority may
also pass until they have resolved. The option follows the plain pass:

```json
{
  "id": "pass:<playerId>:<n>:stack",
  "kind": "passPriority",
  "label": "Pass until the stack has resolved (x24)",
  "decisions": { "passUntilStackResolves": true, "stackObjects": 24 }
}
```

It answers for the priorities the player would pass one after the other. The
engine resolves each object by the ordinary rules, so the state and the events
are those of passing on each of them, and every other player still receives
priority before each one. The player is asked again when any player does
anything but pass, when the next object is of a kind it has not passed on
(another card, controller, ability or target), or when the stack is empty.
Choices made as an object resolves are always asked. Unlike the `resolving`
loop below it needs no repetition first, so it also covers piles whose objects
ask for a choice, such as a scry.

What resolved on one answer is told by one `stackResolvedTogether` event:
`{ "objects": 24, "kinds": [{ "name": "Cephalid Illusionist", "count": 12 }] }`.

Code: `priority/stack_pass.rs`; tests: `priority/stack_pass_tests.rs`.

## Detection

A loop iteration of player P is every decision between two of P's priority
decisions with an empty stack. A cycle is `k` consecutive iterations, for a
period `k` from 1 to 4 (`MAX_LOOP_PERIOD`). P is offered the shortcut when, for
some period `k`, its last cycle of `k` iterations and the cycle of `k` before
it:

- made the same decisions (same player, decision kind, choice and stack size;
  same answer, compared without option ids);
- included at least one action of P other than passing;
- changed the game by the same amounts over the cycle (life, counters, mana
  pool, zone sizes, permanents grouped by characteristics), every iteration in
  the same turn and step;
- did not use the random generator (CR 732.3: never offered for a loop whose
  result depends on chance).

The shortest period that repeats wins, so a loop of period 1 keeps its one
iteration as body. A loop whose iterations alternate, for example moving an
Equip {0} Equipment A -> B -> A -> B, does not repeat with period 1 (each move
targets another creature) but does with period 2: its body is the two moves,
and the iteration count counts whole cycles.

A cycle that changes nothing (the Equipment ping-pong without triggers) is
offered like any other. The player still chooses a number and performing it
leaves the game as it was, so agents and humans can collapse a stalling loop
in one decision instead of repeating it action by action (CR 732.2a: the
looping player names the number; a loop of optional actions never forces a
draw, CR 104.4b). Its proposal says `loopMakesProgress: false` and is limited to
100 iterations.

### With objects on the stack

A player who keeps priority never reaches an empty stack, so its iterations are
also compared between any two of its priority decisions, whatever the stack.
Stack sizes then count from the start of each cycle, and a pass repeats only
when it lets the same kind of object resolve. `loopKind` names the shape:

| `loopKind` | Each cycle | Most iterations |
|---|---|---|
| `emptyStack` | starts and ends with an empty stack (the loops above) | 1000 |
| `onStack` | leaves the stack as high, above objects that wait | 1000 |
| `piling` | leaves more objects on the stack: the player acts again before the pile resolves | 100, or the repeats left of a named `loopIterations` count |
| `resolving` | resolves some of the objects on the stack; the player may only pass | the cycles left on the stack |

A `resolving` cycle of passes alone is offered while at least 8 cycles are left.
In it the looping player also keeps the `newLegalAction` breakpoint for itself:
it gets priority back when it can do something it could not when it passed.
A loop that reaches an empty stack is offered only there.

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
    "loopPeriod": 1,
    "loopKind": "emptyStack",
    "loopMakesProgress": true,
    "maximumIterations": 1000
  }
}
```

`loopBody` lists the player's actions of one whole cycle, `loopPeriod` how many
iterations that cycle spans (1 for the loops of earlier engine versions; a
client may ignore it), and `maximumIterations` bounds the number of cycles.
`loopBody` lists the passes when the player only passes. `loopMakesProgress` is
false when a cycle changes nothing, or only adds damage prevention or
redirection shields (Nomads en-Kor aimed at any creature without a trigger).

Answer: `{"actionId": "<that id>", "decisionId": "<priority decision id>"}`.

### 2. Iteration count (looping player)

`kind: "resolutionChoice"`, `choice.kind: "numberSelection"`,
`choice.decisionId: "loopShortcutIterations"`, `minimum: 1`,
`maximum`: the proposal's `maximumIterations`, counted in cycles of `loopPeriod` iterations. Answer with
`numberValue` (and the single option's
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

The final count is the smallest accepted one. `requestedIterations` and
`performedIterations` count whole cycles; `bodyLength` is the number of
decisions of one cycle. The recorded cycle answers
every decision again without asking anyone; each step is executed by the
normal engine, so triggers, state-based actions, hidden information and the
event history are exactly those of manual play. The shortcut stops, and the
current decision goes to its player, when:

- the agreed iterations are done (the looping player gets its priority);
- a breakpoint fired: the defender gets its next priority decision (or the
  looping player at the end of the iteration if that defender is not asked);
- a decision differs from the recording, or a decision the recording did not
  make appears (for example a defender who could not act before now can);
- a cycle achieved nothing (`noFurtherEffect`) although the recorded one did,
  for example milling a library that is now empty: the looping player gets its
  priority, and may repeat the loop again if it wants to;
- the random generator was used;
- the game ends or the priority window closes.

Each shortcut leaves one `loopShortcutCompleted` event:

```json
{
  "loopingPlayerId": "player-0",
  "requestedIterations": 6,
  "performedIterations": 6,
  "stopReason": "completed | breakpoint | divergence | noFurtherEffect | randomness | gameEnded | windowEnded | shortened",
  "breakpoint": {"playerId": "player-1", "kind": "newLegalAction"},
  "bodyLength": 1,
  "loopPeriod": 1,
  "firstEventSequence": 120,
  "lastEventSequence": 410,
  "negotiation": {"proposedIterations": 6, "acceptedIterations": 6, "loopBody": ["Cast Whitemane Lion"],
                  "loopPeriod": 1, "loopKind": "emptyStack", "responses": [{"playerId": "player-1", "acceptedIterations": 6, "breakpoints": []}]}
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

## Repeating one action without a shortcut

At an action's second repetition from a position with at least the same
resources, the older `loopIterations` prompt asks how many more times it may be
repeated (0 to 100). The player may then have the engine reuse its other
answers inside an iteration (`loopChoicePolicy`: `repeat` or `step`), but
repeating the action is its own decision each time: only an accepted shortcut
plays it without asking. An answer said to `repeat` is reused only for the same
decision: the same player, kind, source and choice, the same height of the
stack and object on top of it, and nothing on offer that was not there. With a
new dungeon room, or a response it did not hold, the player is asked again. A
player that submits its actions without being told its cards is asked for
priority in every iteration, since the engine does not know what it could do.
A provider that does not answer `loopChoicePolicy` repeats nothing.
Damage shields count as a resource there, not as a new position.

Once the named repeats are used up, the player must choose differently (as in
CR 732.3), and the engine never picks another action for it:

- with objects on the stack, choosing it again passes priority, so the stack
  resolves (`decisionLoopAvoided` with the pass as `replacementActionId`);
- with an empty stack, the player is asked again without that action
  (`decisionLoopAvoided` with `askedAgain: true`), or passes when nothing else
  is left.

## Actions the engine fails to carry out

When the engine cannot carry out an action a player chose, that action alone is
refused: the game returns to just before it, an `actionRefused` event records
the action and the reason, `[engine-action-refused]` is logged, and the same
player is asked again without it. After eight refusals in one decision the
player passes. The turn is not played again. The last refusal of a match is in
its final view, as `recoveredError`. A failure while an object resolves is not
an action's: the turn is still restored from its checkpoint.

## Limits

- Mandatory loops (CR 732.4, 732.5) keep their existing handling (the game is a
  draw when automatic resolution repeats a state).
- A loop whose iterations create new objects that a later iteration chooses
  (for example sacrificing the token created by the previous iteration) does not
  repeat with the same answers and is not offered.
- A cycle above a stack that is not empty is detected up to 4 priority
  decisions of the looping player, passes included.
- A priority window still ends, with the turn, after 512 decisions the players
  made themselves (`decisionLoopTurnEndRequested`). Replayed ones do not count,
  nor do the repeats a player named with `loopIterations`: each one gives back
  the decisions of the one before, so the named count is their only bound.
