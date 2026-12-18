# Announced `blight X` additional cost (2026-12-17)

Production QA (engine a2be6e3 vs main): Soul Immolation was playable in
production and unsupported on main.

## Capability

- `As an additional cost to cast this spell, blight X.` The additional-cost
  frame now owns `blight X` the same way it owns `pay X life`: X is announced
  through the shared `xValue` choose-number decision (CR 601.2b), and the cost
  is the existing `putCounters` action whose count is
  `decisionResult(xValue)` on a creature you control.
- A following `X can't be greater than ...` sentence bounds the same xValue
  decision through the existing maximum constraint.
- The runtime counter cost reads the announced value; X = 0 places no
  counters.
- The reminder text is accepted in its printed renderings.

## Evidence

- Fixture `costs/announced-x-blight`: exact Soul Immolation, a bounded
  sibling with another effect, an unbounded sibling with the reminder, and
  near-misses (`you may blight X`, two payments announcing X).
- Runtime test `announced_x_blight_is_bounded_paid_as_counters_and_read_by_the_spell`:
  the legal maximum follows the bound, the chosen X is paid as -1/-1 counters
  and the spell reads the same X on resolution.
