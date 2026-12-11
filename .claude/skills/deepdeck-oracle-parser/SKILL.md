---
name: deepdeck-oracle-parser
description: Second-level map of the DeepDeck Oracle compiler (crates/deepdeck-oracle) - card structure, tokenizer, ability boundaries, automata grammar, canonical IR, keyword templates and costs. Use when a task changes how Oracle text is read or compiled, to find the exact folder and files before reading code.
---

# Oracle compiler (text → IR)

Second level of detail. For the whole Engine, see `deepdeck-engine-overview`.
For a full card-coverage procedure, see `deepdeck-cover-card`.

## The pipeline, in order

| Step | What it does | Where (`crates/deepdeck-oracle/src/oracle/`) |
|---|---|---|
| 1. Entry | Request in, parse result out | `pipeline.rs`, `model.rs`, `mod.rs` |
| 2. Card structure | Faces, parts, layouts (split, adventure, MDFC…) | `card_structure.rs` (skill `deepdeck-card-structure`) |
| 3. Syntax | Normalize, tokenize once with spans, split abilities, resolve names and counters | `syntax/` (`tokenizer.rs`, `ability_splitter.rs`, `classifier.rs`, `name_resolver.rs`) |
| 4. Grammar | Typed automata: effects, targets, conditions, events, numbers | `canonical/automata/` (≈580 files, one concept per file) |
| 5. Effects | Effect families composed from automata children | `canonical/effects/` |
| 6. Abilities | Ability frames: activated, triggered, keywords, costs, mana | `canonical/abilities/` |
| 7. IR | The typed output nodes | `canonical/ir.rs`, docs `docs/deepdeck-oracle-ir-nodes.md` |
| 8. Gaps | Why something is incomplete (owner, engine gap) | `canonical/failure_owner.rs`, `canonical/engine_gap.rs` |

Find a concept's file with `grep -rln "<concept>" crates/deepdeck-oracle/src/oracle/canonical/automata`
and read only the function you need.

## Keywords

A keyword is defined **once**, as Oracle-like text with placeholders, and
compiled through the ordinary grammar.

- Definitions: `data/ability-catalog/keyword-templates-v1.json` (one row per keyword;
  `$N`, `$cost` placeholders). Human docs: `docs/oracle-keyword-templates.md`.
- Expansion: `canonical/abilities/keyword_template_expansion.rs` and
  `canonical/automata/keyword_template.rs`.
- Catalog of all keyword/ability names and their status:
  `data/ability-catalog/ability-catalog-v1.json`
  (check: `scripts/validate-ability-catalog.ps1`).
- Keywords with their own native frame (Equip, Enchant, Flashback, Suspend,
  Saga, typecycling…): `canonical/abilities/*_native.rs`.

To fix a keyword: first check whether its template row exists and compiles;
prefer fixing the shared grammar the template uses over adding a native frame.

## Costs

Costs use the same IR operations as effects (see
"Operations and execution contexts" in `crates/deepdeck-oracle/src/oracle/README.md`).
A cost item is paid at payment time; it must not become a resolution effect.

- Activation, additional and alternative costs:
  `canonical/abilities/activated_native.rs`, `additional_cost_native.rs`,
  `alternative_cost_native.rs`, `cost_keyword_native.rs`, `keyword_action_cost_native.rs`.
- Mana costs: `mana_native.rs`, `phyrexian_mana_native.rs`, `ManaCostNode` numeric properties.

## Related docs (read only the section you need)

`crates/deepdeck-oracle/src/oracle/README.md` (parser architecture),
`docs/oracle-compositional-compiler.md` (contract in French; "Choisir les tests
pour une boucle courte" = test tiers, "Arrivée d'un set et nouveaux mots-clés"
= keyword intake),
`docs/oracle-binding-environment.md`, `docs/oracle-clause-layer.md`,
`docs/oracle-event-model.md`, `docs/oracle-numeric-expressions.md`,
`docs/oracle-object-qualifiers.md`, `docs/oracle-runtime-capabilities.md`,
`docs/oracle-migration-current.md` (current state).

## Check one card fast

With an Engine server running (default port 8787):

```powershell
$body = @{ cardName='Ponder'; typeLine='Sorcery'; manaCost='{U}'; oracleText="Look at the top three cards of your library, then put them back in any order. You may shuffle.`nDraw a card." } | ConvertTo-Json
(Invoke-RestMethod -Method Post http://127.0.0.1:8787/oracle/rules -Body $body -ContentType 'application/json') |
  Select-Object engineStatus, @{n='diag';e={$_.diagnostics | Select-Object -First 3}}
```

Look at `engineStatus` (`executable` or `incomplete`) and the first diagnostics
only. Parser fixtures and audits: skill `deepdeck-engine-testing`.
