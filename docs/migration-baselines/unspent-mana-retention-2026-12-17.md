# Players don't lose unspent mana (2026-12-17)

Capability: the shared player predicate (`automata/static_player_predicate.rs`)
reads `don't lose unspent [COLOR] mana as steps and phases end` (CR 500.4,
106.4) and lowers it to `retainUnspentMana` (one color symbol, or every type
of mana without a color). The same child serves a static ability of a
permanent and a temporary rule (`Until end of turn, ...`,
`installTemporaryStaticModifiers`, CR 611.2a).

Runtime: the pool emptying (`mana_retention.rs`) now reads
`retainUnspentMana` and `convertUnspentMana` through the one static modifier
collector (`battlefield_static_modifiers`), with each modifier's own player
population. It used to scan printed battlefield rules only, so it ignored
created rules, rule conditions and player populations other than the
controller.

Evidence card: The Last Agni Kai, ability 2. Siblings: Ashling, Flame Dancer
(static, `you`), Upwelling (`Players`, every type of mana).

Probe (same run and base as `copy-exception-permanent-subtypes-2026-12-17.md`):

| Measure | Gained | Lost | IR changed |
|---|---:|---:|---:|
| league | 1 (Ashling, Flame Dancer) | 0 | 0 |
| corpus | 2 (Ashling, Flame Dancer, Upwelling) | 0 | 0 |

Omnath, Locus of Mana, Leyline Tyrant, Electro, Assaulting Battery and
Fangorn, Tree Shepherd now parse this ability; another ability still blocks
each card.

Proofs: parser fixture `unspent-mana-retention.json` (exact, two siblings,
an unused `Your opponents ... this turn` combination, near-miss); runtime
`a_temporary_unspent_mana_retention_keeps_one_color_this_turn` and
`a_static_unspent_mana_retention_applies_to_its_player_population`.

## Still open in this cohort

- The Last Agni Kai, ability 1 (`Target creature you control fights target
  creature an opponent controls. If the creature the opponent controls is
  dealt excess damage this way, add that much {R}.`): needs a definite
  description restricted by a controller relation (`the creature the
  opponent controls`) over the declared targets; both fighters published as
  declared objects (the fight lowering keeps only the first today); the
  condition `OBJECT is dealt excess damage this way`; and
  `ActionResultQuantity::ExcessDamage` produced by `fightPermanents` through
  the runtime's existing `bindExcessToSecondAs`. Sibling: Rhino's Rampage.
- Lightning Storm (`Discard a land card: Put two charge counters on
  Lightning Storm. You may choose a new target for it. Any player may
  activate this ability but only if Lightning Storm is on the stack.`):
  needs a runtime primitive for activated abilities that function on the
  stack (CR 113.6, 602.2): legal actions over stack objects for any player,
  counters on a spell, `changeTargets` of the source spell (exists) and the
  damage amount read from the spell's counters at resolution.
