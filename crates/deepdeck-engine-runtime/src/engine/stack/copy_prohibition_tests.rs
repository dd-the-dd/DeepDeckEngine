//! CR 707.10: `This spell can't be copied.` — every copy path of the engine
//! (a targeted copy, the resolving spell's own copy) creates no copy of a
//! spell whose own static ability prohibits it, and copies every other spell.
use super::super::*;

struct NoChoices;
impl DecisionProvider for NoChoices {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Err(EngineError::new("unexpected copy-prohibition choice"))
    }
}

fn copy_prohibition_rule() -> Value {
    json!({
        "kind": "staticAbility",
        "source": {"kind": "self"},
        "activeWhile": {"kind": "inZone", "object": {"kind": "self"}, "zone": {"kind": "stack"}},
        "modifiers": [{"kind": "cantBeCopied", "object": {"kind": "self"}}],
    })
}

fn position(prohibited: bool) -> GameEngine {
    let def: CardDefinition = serde_json::from_value(
        json!({"id":"spell","name":"spell","typeLine":"Sorcery","manaCost":"{0}","rules":[]}),
    )
    .unwrap();
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("p{i}"),
                    name: format!("P{i}"),
                    starting_life: 20,
                    cards: vec![def.clone(); 4],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        70710,
    )
    .unwrap();
    let mut card = card_instance("p0", &def, 20);
    if prohibited {
        card.definition.rules.push(copy_prohibition_rule());
    }
    engine.state.stack.push(StackObject {
        id: "original".into(),
        controller: "p0".into(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    engine
}

#[test]
fn copy_prohibition_rule_is_executable() {
    assert!(rule_supported(&copy_prohibition_rule()));
}

#[test]
fn targeted_copy_of_a_spell_that_cant_be_copied_creates_nothing() {
    for prohibited in [false, true] {
        let mut engine = position(prohibited);
        let copied = engine.copy_stack_object("original");
        assert_eq!(copied.is_none(), prohibited);
        assert_eq!(engine.state.stack.len(), if prohibited { 1 } else { 2 });
    }
}

#[test]
fn resolving_copy_of_a_spell_that_cant_be_copied_creates_nothing() {
    for prohibited in [false, true] {
        let mut engine = position(prohibited);
        let original = engine.state.stack[0].clone();
        engine
            .execute_effect(
                &json!({"kind":"copyResolvingStackObject","controller":{"kind":"abilityController"}}),
                None,
                &original,
                &mut BTreeMap::new(),
                &mut BTreeMap::new(),
                &mut NoChoices,
            )
            .unwrap();
        assert_eq!(engine.state.stack.len(), if prohibited { 1 } else { 2 });
    }
}
