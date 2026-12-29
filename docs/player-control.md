# Controlling another player

CR 724 (Mindslaver, Emrakul, the Promised End, Opposition Agent, ...): one
player makes the decisions of another. Every client that routes, displays or
answers a decision has to follow these fields.

- `decision.playerId` is the player the decision is **made for**: their cards,
  their mana, their priority.
- `decision.decidedByPlayerId` is the player who **answers** it. It is present
  only while the player is controlled; without it, `playerId` answers. Read
  the answering player as `decidedByPlayerId ?? playerId`.
- Only the deciding player receives the decision in their view, and only they
  may submit its answer. `activity.playerId` names them too, and
  `activity.forPlayerId`, present only then, the controlled player.
- The deciding player's view shows what the controlled player sees: their
  hand, the cards they know, the cards a search lets them look at. It never
  shows their sideboard (CR 724.4). The controlled player keeps their own view.
- An agent receives the decision under its own seat (the message's
  `playerId`), with `decision.playerId` naming the controlled player. It must
  value the options for itself, not for `decision.playerId`.
- Conceding stays each seat's own (CR 724.6).

`state.ruleModifiers` carries a public record of each control:

```json
{ "kind": "playerControl", "playerId": "two", "controllerId": "one", "window": "nextTurn", "pending": false, "createdAt": 41 }
```

`window` is `nextTurn`, `nextCombatPhase` or `librarySearch`; a `pending`
control waits for its turn or combat phase.

The rules that produce it are the effect `controlPlayer { player, window,
extraTurnAfter? }` and the battlefield modifiers
`controlSearchingPlayers { players }` and
`exileCardsFoundInLibrary { players, spendManaAsThough? }`.
