# Coordinated `you own and control` relations (2026-12-17)

Production QA (engine a2be6e3 vs main 4cff5e9): Yorion, Sky Nomad was
playable in production and unsupported on main. a2be6e3 read the card through
the legacy parser fallback; main's native selector read `you both own and
control` but not the same two relations without `both`.

## Capability

The object-query selector reads `you [both] RELATION and RELATION` (CR 108.3,
108.4): two different positive relations of one subject, in one tense. `both`
is optional; the second relation verb must follow `and`, so `you control and
draw` (two actions) is never read as two relations. The IR is the one `you
both own and control` already produced.

## Evidence

- Fixture `selectors/own-and-control-relations`: exact Yorion, an unused
  combination (`Exile all creatures you own and control.`), and a near-miss
  in two tenses (`you own and controlled`, `selector.player-relation.both.tense`).
- `companion-batch30.json` exact-yorion flips from unsupported to canonical.
