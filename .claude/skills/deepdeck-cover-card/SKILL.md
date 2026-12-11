---
name: deepdeck-cover-card
description: Evolve DeepDeck's compositional Oracle compiler and primitive IR from real Magic card failures, coverage audits, and new set or keyword intake. Diagnose shared grammar, query, binding and runtime capabilities; not unrelated gameplay or UI work.
---

# DeepDeck: evolve the Oracle language

A card supplies evidence for a missing language capability. New combinations of
supported concepts must work without new production code. A regex-free recipe
recognizer still fails this requirement.

## Load the durable contract

Locate the deepdeck-engine checkout, then read its AGENTS.md and:

- `docs/oracle-compositional-compiler.md`: architecture, compositional acceptance,
  fast iteration and new-set/keyword workflow. This repository file is authoritative
  and shared across checkouts; do not copy its full contents into this skill.
- `docs/oracle-migration-current.md`: actual integrated boundary, owners, active
  cohort, evidence and incomplete work. A historical green binary does not certify
  the current worktree. Repair a broken integration before extending shared code.

Load the doctrine once per unchanged session epoch, not once per card. Reuse a
verified caller map while its source hashes and contract remain unchanged. On
handoff read the compact current state and relevant contract; do not replay every
previous conversation update or assume a recorded agent/process is still running.

Before production changes read [card-coverage-workflow.md](references/card-coverage-workflow.md).
For reassessment, queues or set intake also read
[migration-assessment.md](references/migration-assessment.md).

Make [card-structure preflight](../deepdeck-card-structure/SKILL.md) the first card
implementation step. Preserve complete real inputs, layouts and ordered parts.
Unknown structure must not be flattened to make grammar pass.

## Decide the change before writing it

1. Reproduce the failure in its exact layer and decompose the intended meaning
   into ability context, program, actions, queries and expressions.
2. Read complete implementations and callers before declaring a missing feature.
   Distinguish absent semantics from failed composition, missing binding transport,
   an unsupported caller context or a runtime capability gap.
3. Reuse the existing typed child and IR contract. If known concepts do not compose,
   repair their common interface; do not add a parent named for their combination.
4. Name a new capability without the card name. Define input/output types, scope,
   evaluation time, errors and shared consumers. Use the repository's
   `docs/templates/oracle-capability-change.md` for a substantial handoff.
5. Include a previously unused combination as a proof without changing production
   for it. State which dimensions remain unsupported instead of claiming universal
   composition from one sibling or a coverage count.

## Preserve these boundaries

- Tokenize once with original spans; grammar children borrow tokens or typed nodes.
  No regex, reconstructed sentence parsing, card-name branch or hidden fallback.
- Keep cursor, transient slots and bindings transactional. Commit only a complete
  supported envelope; preserve typed dependency errors separately from mismatch.
- Resolve UNKNOWN ranges exactly against source/part aliases or canonical names.
  Do not admit arbitrary vocabulary, guess meaning or silently drop unknown text.
- Shared query predicates, numeric expressions, references and Boolean structure
  compose under costs, actions and events through explicit context contracts.
  Preserve target multiplicity, qualifier scope and context-dependent connectors.
- Keep expressions pure and symbolic; actions change state. Never bake a current
  game value into parsing or borrow a variable from another ability/face.
- Compose independent effects and control nodes. Engine and UI consume their common
  contracts; a new phrase must not require a new compound operation or UI widget.
- Surface unsupported grammar and backend capabilities explicitly. A syntactic
  success or declared catalog template is not full migration.
- Keep correct IR, primitives and distinct behavior tests. Replace only deficient
  boundaries; do not restart all previous cards or delete unrelated work.

## Iterate and report

Use the repository's rotating cohort and impact-ranked capability loop. The
historical priority prefix is an independent regression, not the implementation
schedule. Keep backend debt when parser-complete cards leave the parsing cohort.

Use stable DATA runners and the single shared Cargo lane. Rebuild only the affected
partition after source changes; fixture-only iterations reuse the verified binary.
Track analysis, implementation, corrective loops, integration waits, compile/link,
execution and audit separately. Respect active owners and frozen build inputs.

For new sets and keywords, apply the repository workflow: baseline the untouched
set, classify novelty, read versioned authoritative definitions, express known
mechanics through the shared model, prove events and execution, replay affected
old/new inputs. Do not infer rules from an ability word or reminder alone.

Handoff: concept and caller map, exact source hashes, typed contract/IR, files and
owners, measured proofs and no-code variants, actual gains versus potential, caps,
backend debt, timing JSON and next verifiable action. Root reviews before acceptance.
When asked only for analysis, return this diagnosis and contract without mutating
production code. Documentation/skill tasks do not imply a parser implementation.
