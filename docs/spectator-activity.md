# Spectator activity

`GET /game/sessions/{id}/spectator[/{cursor}]` returns `activity` beside
`frames`: who the game is waiting for at the moment of the request.

```json
{ "phase": "awaitingDecision", "playerId": "two", "startedAtUnixMs": 1766600000000, "elapsedMs": 840 }
```

| `phase` | Meaning |
| --- | --- |
| `computing` | The Engine works: it resolves, lists legal actions or publishes a state. |
| `awaitingDecision` | `playerId`, a person or an agent, has a decision to answer. |
| `finished` | The session is over. |

A frame is recorded after its decision is answered, so `frames[-1].decision`
names the last decision made, never the pending one. `elapsedMs` is measured
by the Engine; `startedAtUnixMs` stays the same for as long as the phase
lasts. Clients must accept a response without `activity` (older Engines).

With a cursor, one answer holds at most 128 frames and about 4 MB of them,
but always one when there is any; `hasMore` says that more are waiting.
