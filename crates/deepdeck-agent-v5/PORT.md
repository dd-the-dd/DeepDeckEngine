# Playbook v5 in Rust: what is still to remove

What this crate tolerates today and must not keep. Each case is told with the decision (`decision_record`), counted for the
match, and shown when the game ends.

| Tolerated | Where it shows | Goes away when |
|---|---|---|
| A net of the visible cards only | `net: atHand` | the exact compact net is ready for every position |
| A net with fewer assumed decks than there are | `net: fewerDecks` | the same |
| A net without my sideboard, though a wish of mine can take it | `net: noSideboard` | the same |
| A net made for another position, that lacks nothing of this one | `net: older` | the same |
| The size limits of the nets (`FULL`, `LARGE`, in `agent/planner.rs`) | the four above | the same |
| A decision made without weighing its position: the plan's next move, the best line already weighed, else the answer that commits the least | `without: [why, plan/weighed/least]` | the same; a match with one is reported |
| Playbook v2 for a choice no net is read for, most of them asked as a card resolves | counter `v2.<kind>` | each legal answer is valued as a position of the net |

Playbook v2 decides no priority, no attack and no block, for any reason.
