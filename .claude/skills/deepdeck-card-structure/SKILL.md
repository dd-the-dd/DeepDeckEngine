---
name: deepdeck-card-structure
description: Validate or extend DeepDeck's card face and part factory before migrating Oracle text, including missing-factory and malformed-structure diagnostics. Use as the first implementation step for a card or a new card format; keep ability grammar and runtime coverage separate.
---

# DeepDeck: validate card structure first

The first implementation question for a card is whether its complete source can
be assigned a supported structure. Solve this before adding vocabulary, ability
recognizers, effects, or engine operations.

## Structure preflight

1. Locate the DeepDeck repository and follow its `AGENTS.md`. Read the current
   implementation in `crates/deepdeck-oracle/src/oracle/card_structure.rs` instead of assuming the
   supported formats from this skill.
2. Load the real card input from local data first. Preserve its layout, ordered
   faces or parts, identifiers, names, type lines, mana costs and Oracle text.
   A rendered line break or a `//` in the displayed name does not establish a
   structure. Do not flatten separate parts into one text field.
3. Call `plan_card_structure(&OracleCardParseRequest)` or inspect the same
   preflight through the public parser. Record its typed plan or diagnostic
   before implementing any ability. The parser result exposes an optional
   `cardStructure`; inspect diagnostics when it is absent.
4. Follow the outcome below, then continue ordinary shared-automata migration
   only after the structure is supported and internally consistent.

| Outcome | Next action |
|---|---|
| Supported plan | Verify part roles, identities, order and relationships; continue to the Oracle grammar. |
| `card_face_factory_missing` | Treat as a structure blocker. Extend a reusable factory strategy when the source describes a valid new format; retain the flag until the strategy is proved. |
| `card_face_structure_invalid` | Check the original source and fix malformed input or factory validation. Do not disguise a malformed known format as new grammar or infer missing semantics. |

Unknown, ambiguous or unsupported formats must surface the missing-factory flag
before ability parsing. Do not retry them through a generic single-face or
multi-face fallback, edit the source layout to an accepted value, or add a
card-named exception. If ambiguity is caused by missing metadata, retain the
diagnostic and recover the metadata from its source rather than guessing.

## Shared representation, distinct relationships

Physical front/back faces, split halves and inset alternative spell parts are
different structures even when an API represents all of them in `card_faces`.
The factory composes typed parts and relationships; the same Oracle automata
read every part's text.

- Inspect layout **and** part characteristics. In the local corpus, Omens also
  use layout `adventure`; distinguish an Adventure from an Omen using the
  alternative spell's subtype. Do not merge their casting or resolution rules.
- Preserve a preparation spell's association with its permanent. It is not an
  independently selectable reverse face or an Adventure.
- Keep each part's name resolution, costs and numeric declarations in the
  correct context. A variable on one face is not a declaration on another.
- An unknown structure is not an `UNKNOWN` word problem. A supported structure
  with unsupported ability text is not a missing-factory problem.
- A structural plan does not certify Oracle recognition, engine executability,
  casting permissions, zone behavior or full Magic rules support. Prove those
  at their existing parser/contract/runtime boundaries.

## Extending a factory strategy

Read the source format and relevant rules, identify the generic relationship
missing from the plan, and reuse existing part and policy representations.
Keep structure selection centralized; do not reproduce layout switches in
effects or target automata. Check existing consumers before widening a format.

Use the existing focused test workflow. Include a complete real-card input,
a sibling with the same structure, and a malformed or ambiguous near-miss.
Verify that unsupported structure produces `card_face_factory_missing` with
no silently accepted ability IR, and malformed known structure produces
`card_face_structure_invalid`. Replay affected structure families and existing
single-face cases. Add contract/runtime proofs when relationships affect play.

In the handoff, report the source identity, selected strategy and typed part
roles, any structural diagnostic, changed boundaries, tests and results, and
the remaining grammar/runtime blockers. Keep structural coverage separate from
the number of fully migrated cards.
