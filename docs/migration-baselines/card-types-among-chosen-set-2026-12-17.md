# `with N or more card types among them` over a chosen set (2026-12-17)

Production QA (engine a2be6e3 vs main 4cff5e9): Nethergoyf was playable in
production and unsupported on main. a2be6e3 matched the whole escape sentence
with a legacy regex; main's escape cost stopped at `with`.

## Capability

- Shared selector: `with N or more card types among them` is a set constraint
  (`DistinctCardTypesAtLeast`, IR `distinctCardTypesAtLeast`), like `with
  different names` or `with total power N or greater`. It needs a plural head.
- Payment exile: a set constraint after the origin zone (`any number of other
  cards from your graveyard with ...`) constrains the same chosen cards.
- Escape (CR 702.138a): any number of other graveyard cards with that set
  constraint lowers to the runtime's existing escape schema
  (`quantity: anyNumber`, `aggregateCondition: distinctCardTypesAtLeast`).

## Evidence

- Fixture `costs/card-types-among-chosen-set`: exact Nethergoyf, a filtered
  sibling (`other nonland cards ... three or more card types`), and a singular
  near-miss (`selector.set-constraint.card-types.head`).
- Runtime: the escape aggregate is executed by the existing
  `keyword_programs` escape path and its tests.
