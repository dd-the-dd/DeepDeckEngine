# A prevention shield over a bound object keeps it as antecedent (2026-12-17)

Capability: `permanent_subject_after_effect` treats a damage-prevention
shield whose protected party (or, without one, whose source) is one bound
object (`Prevent all damage that would be dealt to it this turn`) like any
other action on an operand: the object stays the singular antecedent of the
next sentence (CR 608.2c). A shield over a collection still leaves none.

Evidence card: Glyph of Destruction (`... Prevent all damage that would be
dealt to it this turn. Destroy it at the beginning of the next end step.`).
Unused combination: Enshrouding Mist; sibling fixture `Untap it.`

Probe (same run and base as `copy-exception-permanent-subtypes-2026-12-17.md`):

| Measure | Gained | Lost | IR changed |
|---|---:|---:|---:|
| league | 1 (Glyph of Destruction) | 0 | 0 |
| corpus | 2 (Glyph of Destruction, Enshrouding Mist) | 0 | 0 |

Proofs: parser fixture `prevention-bound-object-antecedent.json` (exact,
sibling, near-miss). The runtime path is unchanged primitives (a prevention
shield on a target, a captured delayed destroy), already proved by
`a_captured_target_is_destroyed_at_the_next_end_step`.
