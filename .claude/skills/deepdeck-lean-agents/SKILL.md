---
name: deepdeck-lean-agents
description: How to organize DeepDeck work into subagents or workflows within a token budget (about 5M tokens per batch) - when not to spawn, how to brief an agent with exact files and line ranges, read and output limits. Load before spawning any subagent, writing a workflow script, or planning a coverage batch.
---

# Lean subagents

## Why this exists

Every model call re-reads the agent's whole context. In two weeks of Nov–Dec
2026 the coverage work used 11.7 billion tokens: 39 workflows, 511 Opus agents,
a median of 89 calls each, with 160k–400k tokens of context per call. 98% of it
was re-reading context. A batch cost ~500M tokens. **The budget is now about
5M real tokens per batch** (cache reads included), about 40–50 calls at ~90k context in total.

The fixed part of any context (system prompt, tools, `AGENTS.md`) is already
~45k tokens. Everything an agent reads stays in its context for every later
call, so **one unnecessary 3,000-line read costs ~35k tokens on every call
after it**.

## Rules

1. **Do not spawn by default.** One agent (or the root session itself) doing
   one narrow theme sequentially beats parallel agents each rebuilding the same
   context. Spawn only for truly independent work, at most 2–3 agents.
2. **The parent locates; the child edits.** Before spawning, the parent finds the
   exact files, functions and line ranges with `grep -n`, and the probe cards.
   The brief hands them over, so the child never explores.
3. **Brief template (≤ 250 words):**
   ```
   Goal: <one sentence, observable result>
   Own: <file:line-range, …>  — do not edit anything else
   Read first: <file:line-range> (nothing else unless a grep points there)
   Proof: <3–5 probe cards / fixture paths> + <one test command with summary filter>
   Stop when: proofs pass, or the scope is wrong → report instead of widening
   Report: ≤ 150 words: files changed, proof result, open risk
   ```
4. **Read limits:** never read a file whole when it has more than ~400 lines;
   `grep -n` the symbol, then `Read` with `offset`/`limit` ≤ 300 lines. The
   project hook `.claude/hooks/guard_large_read.py` refuses whole reads of large files.
5. **Output limits:** every test, build, probe or audit command ends with a
   summary filter (`Select-String … | Select-Object -First 20`, a report file
   plus its totals). Never print JSON corpora, full diffs or full test logs.
6. **Short reports up, not transcripts:** children return ≤ 150 words; the parent
   reviews the diff with `git diff --stat` and targeted `git diff -- <file>`
   ranges, not the whole diff.
7. **Review:** the author checks its own change against the probes and CI. A
   separate review agent only for a risky shared-boundary change, with the
   exact hunks to check.
8. **Keep Opus** for parsing and rules work: weaker models make more mistakes
   on these tasks and cost more in retries.
9. **Measure:** after a batch, sum its tokens (cache reads included) and report
   the total next to the cards gained. Shrink the next batch if it went over.

## Shape of a 5M-token batch

- One theme (one keyword, one cost item, one family of cards), 3–5 probe cards.
- Root session or one fresh agent (two only for independent work); ~40–50 calls in total.
- Narrow build of the touched crate, fixture proof, then the CI steps that
  apply (skill `deepdeck-engine-testing`), push a branch, no merge.
