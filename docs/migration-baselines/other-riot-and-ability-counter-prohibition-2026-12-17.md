# `Other` riot grants and `Spells and abilities can't be countered` (2026-12-17)

Production QA (engine a2be6e3 vs main): Spider-Punk was playable in
production and unsupported on main. a2be6e3 used legacy regexes that emitted
`grantRiot` and the combined `allStackObjectsCantBeCountered`.

## Capability

- `Other Spiders you control have riot.`: the riot grant now reads its set
  through the shared object collection, so a postnominal or prenominal source
  exclusion (`other`) lowers to `excludeSource` on the same `grantKeyword`
  modifier the general keyword grant already emits (CR 109.4).
- `Spells and abilities can't be countered.`: the counter prohibition accepts
  a coordinated `and abilities` subject. It lowers to the existing
  `cantBeCountered` spell-set modifier plus a second `cantBeCountered` over a
  new `stackAbilities` set (activated and triggered abilities on the stack,
  CR 113.7a, 701.6a). The combined legacy kind is not reintroduced. Only a
  bare `Spells` subject coordinates: `Creature spells and abilities` would
  leave the ability scope ambiguous and stays refused.

## Evidence

- Fixture `statics/other-riot-and-ability-counter-prohibition`: exact
  Spider-Punk, an `Other Goblins` sibling, the prohibition on an enchantment,
  and two near-misses (a filtered spell set, an opponents' riot set).
- Runtime test `spells_and_abilities_prohibition_protects_a_triggered_ability_from_a_counter`:
  the parsed rule protects another player's triggered ability and spell, and
  a resolving counter leaves the ability on the stack.
