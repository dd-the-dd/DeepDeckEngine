# `agent-manifest/v1`

`schema.json` is the published JSON Schema for the agent registration metadata owned by
DeepDeckEngine. Consumers should validate against this schema and serialize camel-case wire
keys. Unknown fields are not part of the contract.

The fixtures define three compatibility cases:

- `minimal.json` proves older manifests without `agentType`, publications, or capabilities
  continue to load with defaults;
- `maximal.json` is shared byte-for-byte with the Python SDK and DeepDeckLearner;
- `invalid.json` parses as JSON but fails the manifest's semantic author validation.

`capabilities.priorityProposals` opts an agent into answering priority decisions by
proposing (`pass`, `open` one source, or `all`) instead of receiving every legal action.
Without it nothing changes.

`capabilities.prioritySubmissions`, on top of it, declares an agent that states whole
actions: `submit` with a `cardInstanceId` and `choices`. The engine checks the statement
against the rules and applies the action, or answers `noLegalAction`, `illegalNumber`,
`illegalModes`, `illegalTargets` or `illegalChoice` with the game unchanged. It never lists
the agent's actions instead; an agent that settles on nothing passes. (A window where the
same action was already played twice is still asked from the list, which offers the loop
shortcut.)

`choices` holds what is stated, and leaves the rest open: `decisions` (announced values by
decision id, such as `xValue` or `castSourceZone`; `null` for a decision the action must not
have), `modes`, `targets` (by slot) and `targetIds` (whatever their slot). How the mana is
paid is completed by the engine. `open` accepts the same `choices` and offers only the
actions that agree with them.

The contract version in the directory, schema ID, `schemaVersion` constant, and Rust
`AGENT_MANIFEST_VERSION` are checked together by `tests/agent_manifest_contract.rs`.
