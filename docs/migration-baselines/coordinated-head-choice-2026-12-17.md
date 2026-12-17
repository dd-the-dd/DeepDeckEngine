# One choice per coordinated head from among a domain (2026-12-17)

Production QA (engine a2be6e3 vs main): Ajani, Nacatl Pariah was playable in
production and unsupported on main. Its −4 was read in a2be6e3 by a legacy
recognizer emitting `selectPermanents`, which main's runtime no longer has.
Main already ran one-per-part choices (`a land of each basic land type`), but
the grammar refused a coordinated list of articled heads. A batch6 near-miss
pinned that refusal.

## Capability

`chooses an artifact, a creature, an enchantment, and a planeswalker from among
the nonland permanents they control, then sacrifices the rest` (CR 608.2c,
608.2d). Each articled head is read by the shared object query over its own
bounded view. The domain after `from among` is the shared query in the
chooser's person. The heads become one more `ChoicePartition` variant
(`Heads`), lowered by the existing partitioned choice: one `choosePermanents`
per head among the domain's matching objects, the union as the chosen set, and
`the rest` of the domain sacrificed. No runtime code changed.

An object matching several heads may be chosen for each of them, as the
Cataclysmic Gearhulk ruling states.

## Evidence

- Fixture `choices/coordinated-head-choice`: exact Cataclysmic Gearhulk, a two-head sibling among all permanents, and two
  near-misses: heads without `from among`, and a domain controlled by `you`
  rather than the chooser.
- `choose-object-domains-batch6`: the near-miss pinning the gap is now a
  sibling. `audits/oracle-ground-truth` Cataclysmic Gearhulk flips to canonical.
- Runtime test `one_permanent_of_each_head_is_kept_and_the_rest_is_sacrificed`:
  one object per head stays, and the other nonland permanents are sacrificed.
  The opponent's land and the caster's permanents stay.
