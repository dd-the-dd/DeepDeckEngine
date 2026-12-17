# A card name chosen by the source's own enter trigger (2026-12-17)

Production QA (engine a2be6e3 vs main 4cff5e9): Petrified Hamlet was playable
in production and unsupported on main. a2be6e3 used a legacy recognizer that
emitted `chooseCardName` with `persistOn: self`; main's native compiler read
every ability but refused the card at binding, because a name chosen while a
rule resolves had to be read by the same rule.

## Capability

`When this land enters, choose a land card name.` (CR 603.6a, 607.2): a
trigger of the source's own entry whose program chooses one card name it does
not read is the face's stored-name producer, as an `As ... enters, choose a
card name` replacement is. The card-context binding pass binds the face's
readers (`with the chosen name` and the `storedDecision` readers of spell
taxes and activation prohibitions) to the stored decision and stores the
trigger's choice on its source (`persistOn: self`). A trigger of another
object's entry, or a face that also has an entry replacement choosing a name,
keeps every reference unbound and refused.

Runtime: when the trigger stores the name, the permanent's own rules are bound
to it (`bind_stored_choice`, as for entry replacements). Granted mana
selectors admit a literal `nameEquals` and treat a still-unchosen name as a
required conjunct that no permanent matches; elsewhere it stays refused.

## Evidence

- Fixture `bindings/entry-trigger-chosen-name`: exact Petrified Hamlet, an
  artifact sibling with a spell tax, and a near-miss trigger on another
  object's entry.
- Unit tests in `entry_choice_binding_tests.rs`; runtime test
  `a_name_chosen_by_an_enter_trigger_persists_and_binds_its_source`: before the
  trigger resolves no land has the name; afterwards the prohibition and the
  granted `{T}: Add {C}` apply.
- `audits/oracle-ground-truth.json` and `coverage-targets/engine-scenarios.json`
  Petrified Hamlet rows flip to canonical.
