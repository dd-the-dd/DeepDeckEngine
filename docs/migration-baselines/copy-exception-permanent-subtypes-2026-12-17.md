# Copy exceptions add any permanent subtype (2026-12-17)

Capability: the shared type-change nouns (`automata/type_change.rs`) read
every permanent noncreature subtype of the versioned CR 205.3 snapshot
(`Cave`, `Desert`, `Vehicle`, `Food`, ...) as `TypeChangeSubtype::OtherPermanent`,
next to creature and basic land subtypes (CR 205.3d). Only the additive copy
exception (`except it's a Cave in addition to its other types`, CR 707.9b)
lowers it, to the existing `addSubtypes` / graveyard-copy `addTypes`
operations. Every other type-change consumer (`becomes`, static copulas,
replacing changes) refuses it explicitly; spell subtypes (`Lesson`) are not
read.

Evidence card: Echoing Deeps. Unused combination: Brenard, Ginger Sculptor
(`a 1/1 Food Golem artifact creature in addition to its other types`).

Probe: `examples/league_support_probe.rs` on
`.tmp/released-vs-main/{league,corpus}-input.jsonl`, private target, base
origin/main 4cff5e9f, measured together with the prevention-antecedent and
unspent-mana capabilities (disjoint concepts; attribution by card).

| Measure | Gained | Lost | IR changed |
|---|---:|---:|---:|
| league | 0 | 0 | 0 |
| corpus | 2 (Echoing Deeps, Brenard, Ginger Sculptor) | 0 | 0 |

Proofs: parser fixture `copy-exception-permanent-subtypes.json` (exact,
sibling, two near-misses); runtime
`echoing_deeps_copies_a_land_card_and_adds_the_cave_land_type`.
