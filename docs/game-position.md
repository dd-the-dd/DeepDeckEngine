# Starting a session from a game position

`POST /game/sessions` accepts an optional `position`. When it is present the
game starts there instead of from a shuffled opening: there is no shuffle, no
opening hand and no mulligan. The session then runs like any other session,
so human players and agents answer the same decisions from that point on.

The position is built by `GameEngine::configure_game_position`
(`crates/deepdeck-engine-runtime/src/engine/game_position.rs`). The request
types `GamePosition`, `GamePositionPlayer` and `GamePositionCard` live in
`crates/deepdeck-engine-state/src/state.rs`.

## Request

```json
{
  "setup": { "players": [ ...PlayerDeck... ], "startingPlayer": 0 },
  "seed": 1,
  "maxTurns": 3,
  "humanPlayerIds": ["p1"],
  "position": {
    "turnNumber": 3,
    "activePlayerId": "p1",
    "step": "precombatMain",
    "beginStep": false,
    "players": [
      {
        "playerId": "p1",
        "life": 7,
        "counters": { "poison": 2 },
        "landsPlayedThisTurn": 0,
        "manaPool": ["R", "R"],
        "hand": [{ "definitionId": "shock" }],
        "library": [{ "definitionId": "island" }, { "definitionId": "forest" }],
        "graveyard": [],
        "exile": [],
        "command": [],
        "battlefield": [
          { "definitionId": "bear", "localId": "b1", "tapped": true,
            "counters": { "+1/+1": 2 }, "damage": 1, "noEnterTriggers": true },
          { "definitionId": "rancor", "attachedTo": "b1", "noEnterTriggers": true },
          { "definition": { "id": "zombie-token", "name": "Zombie",
              "typeLine": "Token Creature - Zombie", "power": "2", "toughness": "2" },
            "isToken": true, "enteredThisTurn": true, "noEnterTriggers": true },
          { "definitionId": "borrowed-angel", "ownerId": "p2", "noEnterTriggers": true }
        ]
      },
      { "playerId": "p2", "life": 4, "battlefield": [] }
    ]
  }
}
```

The setup decks are still required: they give each player's card definitions,
sideboard and starting deck. With a position the setup's opening hand size is
ignored.

## Fields

`position`

| Field | Type | Meaning |
| --- | --- | --- |
| `turnNumber` | integer > 0 | Current turn. `maxTurns` counts from turn 1, so a "win this turn" puzzle sets `maxTurns` to `turnNumber`. |
| `activePlayerId` | player id | Whose turn it is. |
| `step` | `untap`, `upkeep`, `draw`, `precombatMain`, `beginningOfCombat`, `declareAttackers`, `declareBlockers`, `postcombatMain`, `endStep`, `cleanup` | The step the game resumes in. `combatDamage` is rejected. |
| `beginStep` | bool, default `false` | `false`: the step has already begun; its turn-based actions (draw, attack and block declarations) and beginning-of-step triggers are over, and the active player receives priority. `true`: the step begins now, so those actions and triggers happen. `untap` always begins. |
| `players` | array | Exactly one entry per setup player. |

`players[]`

| Field | Type | Meaning |
| --- | --- | --- |
| `playerId` | player id | |
| `life` | integer | |
| `counters` | `{kind: n}` | Player counters, such as `poison`. |
| `landsPlayedThisTurn` | integer | Lands the active player has already played this turn. |
| `manaPool` | array of mana symbols | Floating mana, such as `"R"` or `"C"`. |
| `hand`, `graveyard`, `exile`, `command` | array of cards | Cards this player owns in that zone. The graveyard is ordered bottom to top. |
| `library` | array of cards | Ordered top card first. |
| `libraryKnownTo` | array of player ids | Players who know this library's cards and order, top card first, as if they had just looked at all of them (CR 401.2). Each sees the cards until a shuffle or a reorder it did not make; everyone else sees hidden cards. |
| `battlefield` | array of cards | Permanents this player controls. |

`cards[]`

| Field | Type | Meaning |
| --- | --- | --- |
| `definitionId` | string | A card of the owner's setup deck. Each listed card uses up one copy; tokens copy the definition instead. |
| `definition` | `CardDefinition` | An inline definition, for tokens or cards outside the setup deck. Exactly one of `definitionId` and `definition` is required. |
| `localId` | string | A name other cards of the position use to refer to this card. Must not equal a player id. |
| `ownerId` | player id | Battlefield only: owner when different from the controller. |
| `tapped` | bool | |
| `counters` | `{kind: n}` | Such as `{"+1/+1": 2, "loyalty": 3}`. |
| `damage` | integer | Damage marked this turn. |
| `attachedTo` | local id | The permanent this Aura, Equipment or Fortification is attached to. |
| `isToken` | bool | The card is a token. |
| `enteredThisTurn` | bool | Entered this turn: summoning sick, and seen by "entered this turn" conditions. |
| `noEnterTriggers` | bool | Placed without its enters-the-battlefield event. Without it, the permanent enters as if just put onto the battlefield and its enters triggers (and those of others that watch it) go on the stack before the first priority. |
| `transformed` | bool | Shows its back face. The card must have transform faces. |
| `attacking` | player id or local id | Attacking that player, or the planeswalker or battle with that local id. Only in `declareAttackers` (with `beginStep: false`) or `declareBlockers`. |
| `blocking` | local id | Blocking that attacker. Only in `declareBlockers` with `beginStep: false`. |

One more field is accepted only in `exile`:

| Field | Type | Meaning |
| --- | --- | --- |
| `onAdventure` | bool | Exiled on an adventure (CR 715.3d). Its owner may cast it as its creature from exile, with normal timing and costs, until it leaves exile. The card must have a linked Adventure (`adventureSpell`). |

Permanent fields (`ownerId` and every field after it) are rejected outside
`battlefield`. Every deck card that the position does not list leaves the game;
sideboards are kept.

## Restrictions

A position requires `bestOf` 1 and the `free`, `legacy`, `commander` or
`duelCommander` game mode. It cannot be combined with `startWithSideboarding`,
`punchingBagPlayerIds`, `openingHandSelectionPoolSizeByPlayerId`,
`fixedOpeningHandDefinitionIdsByPlayerId` or
`trainingAnchorDeadlineRoundByPlayerId`. Invalid positions are rejected when
the session is created, with an `invalid position:` error.

## Not represented

A position has no field for:

- Spells or abilities already on the stack: set up their result instead.
- Links between objects, such as cards exiled with or imprinted on a
  permanent, and choices made as a permanent entered (a color, a creature
  type, a card name).
- Face-down, foretold, flipped, melded, merged, renowned,
  monstrous, suspected, saddled and phased-out permanents, Class levels,
  unlocked Rooms, the Ring-bearer, and Auras enchanting a player.
- Player state beyond life, counters, mana pool and lands played this turn:
  mana that persists between steps, lands played last turn, how many times
  the Ring tempted a player, and speed.
