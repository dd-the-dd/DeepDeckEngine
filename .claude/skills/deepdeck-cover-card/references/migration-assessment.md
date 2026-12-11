# Existing migrations, cohorts and new releases

Read the checkout's `docs/oracle-compositional-compiler.md` and current handoff.
Keep recognizer, semantic/contract and runtime-proof status independent.

## Preserve useful work

Keep correct token spans, semantic IR, generic engine behavior and distinct tests.
Remigrate only recognition that still uses exact sentences, local string cursors,
regex, card branches or hidden fallback. Replace active composite operations at
an explicit boundary; do not discard every previous card or untouched engine work.
An AST can still encode a recipe even if it is typed and regex-free. Check whether
its parameters and children can actually be reused in another composition.

Existing status vocabulary remains:

- `native`: shared token grammar, complete consumption and bindings, no fallback;
- `legacy-recognized`: old recognition path remains;
- `composite-debt`: a specialized combined semantic operation remains;
- `unsupported`: required semantics are missing or unsupported.

Additionally report static contract executability and behavioral evidence. Native
parser success alone does not close backend migration. A typed grammar failure,
a dependency error and a runtime capability limit must not collapse into one flag.

## Schedule capabilities, keep order as evidence

Use rotating local recent sets, the priority queue and played league cards as
specified in AGENTS.md. Retain provenance, source order, cursors and oracle_id
identity. Analyze up to100 uncovered cards; group by shared semantic capability
as well as diagnostic signature, because specialized parents can fail differently
for the same missing query or binding. Rank compositional fixes by their proved or
estimated impact, labeling estimates. The historical strict prefix is a separate
regression metric; its first failure is not the scheduling gate.

When a card leaves a parser-only cohort, retain backend gaps with exact source
and provenance. Advance/refill only from matching ordered queue/audit/input data
with the official script. Never clear unresolved cards through a queue reset.
An integration that does not compile is pending work, not a green baseline.

## New set and keyword intake

Follow the repository's release workflow. Baseline unchanged inputs before edits.
Diff by oracle_id plus text/face hashes so errata to an existing identity are not
missed. Keep print occurrences, unique identities and token/game-piece totals
separate. Prefer local caches and import only missing definitions/data.

For a new word, distinguish name, type/subtype, named counter, ability-word label,
keyword action and keyword ability. Store canonical identity, parameters, official
rule version/provenance and supported semantic expansion or intrinsic hooks.
An ability word does not supply independent rules; a reminder may be incomplete.

Use the shared language model for effect programs, modifiers, events, costs and
replacements. Preserve keyword identity and the exact signal policy, including
zero/replaced/partial operations where relevant. Do not flatten every mechanic
into an immediate effect sequence or emit a signal upon lexical recognition.
A recognized catalog entry is not an executable implementation.

After shared changes replay affected existing data and regression gates. An
incremental audit of new cards alone cannot establish old cards are preserved.
Every set report distinguishes parsing, complete contracts, runtime proofs,
remaining blockers and compile/audit/execution times. Mark a set complete only
when every relevant face/ability meets all required gates.

## Measure the desired generality

Track complete cards and abilities, but also combinations that work without new
production code, predicate/expression reuse across callers, residual specialized
parents and errors by layer. A fifty-card gain from one repeated leaf does not
prove arbitrary composition. Keep at least one independently expected variant
outside the cases used to design a fix. Property/generated probes supplement real
Oracle and behavior proofs; a parser/renderer roundtrip alone can share one bug.
