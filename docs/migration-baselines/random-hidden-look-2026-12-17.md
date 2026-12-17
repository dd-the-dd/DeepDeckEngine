# Looking at cards picked at random from a hidden zone (2026-12-17)

Production QA (engine a2be6e3 vs main): Urza's Bauble was playable in
production and unsupported on main. a2be6e3 used a legacy regex that emitted
`lookAtRandomCardInHand`. Main's native `look at` verb read library tops,
whole hands, face-down permanents and bound cards, but not a random pick.

## Capability

`Look at a card at random in target player's hand.` (CR 402.3, 608.2d) is the
shared hidden-zone random pick (`a card at random in ZONE`, the same operand as
`exile a card at random from your hand`) followed by the shared `lookAtCards`
of the picked cards. Only a hand or a library qualifies: a public zone hides
nothing to look at, so `Look at a card at random in your graveyard` stays
refused. The delayed `You draw a card at the beginning of the next turn's
upkeep` already composed.

## Evidence

- Fixture `card-actions/random-hidden-look`: exact Urza's Bauble, a two-card
  sibling on an opponent's hand, and a graveyard near-miss.
- Runtime test `a_card_picked_at_random_from_a_hand_is_looked_at_by_the_controller_only`:
  the parsed rule executes, and the controller learns exactly one card of the
  target hand. Nothing moves.
