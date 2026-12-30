use super::super::mana_projection_contract::NoManaReason;
use super::*;

fn definition(id: &str, type_line: &str, rules: Vec<Value>) -> CardDefinition {
    serde_json::from_value(json!({"id":id,"name":id,"typeLine":type_line,"rules":rules})).unwrap()
}
fn engine() -> GameEngine {
    let filler = definition("filler", "Land", vec![]);
    GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player{i}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 4],
                })
                .collect(),
        },
        604,
    )
    .unwrap()
}
fn rule(value: Value) -> Value {
    json!({"kind":"manaAbility","source":{"kind":"self"},"costs":[{"kind":"tap","object":{"kind":"self"}}],
        "effects":[{"kind":"addMana","player":{"kind":"controllerOf","object":{"kind":"self"}},"mana":value}]})
}
fn instance(id: &str, value: Value) -> CardInstance {
    let mut p = card_instance("player-0", &definition(id, "Land", vec![rule(value)]), 0);
    p.instance_id = id.into();
    p
}
fn choices(result: ExecutableManaOutputs) -> Vec<Vec<String>> {
    match result {
        ExecutableManaOutputs::Choices(v) => v,
        other => panic!("expected executable choices, got {other:?}"),
    }
}

#[test]
fn checked_mana_value_preserves_actual_quantities_and_mixed_choices() {
    let e = engine();
    let source = instance("source", json!("{G}"));
    let fixed = e
        .try_mana_options_for_value(
            &json!({"kind":"fixedMana","symbol":"G","amount":{"kind":"integer","value":3}}),
            "player-0",
            Some(&source),
        )
        .unwrap();
    assert_eq!(choices(fixed), vec![vec!["G", "G", "G"]]);
    let mixed = choices(
        e.try_mana_options_for_value(
            &json!({"kind":"chooseColors","amount":2}),
            "player-0",
            Some(&source),
        )
        .unwrap(),
    );
    assert_eq!(mixed.len(), 25);
    assert!(mixed.contains(&vec!["W".into(), "G".into()]));
    assert!(mixed.contains(&vec!["G".into(), "W".into()]));
    assert!(mixed.iter().all(|v| v.len() == 2));
    let with_zero = choices(
        e.try_mana_options_for_value(
            &json!({"kind":"chooseOne","options":[
            {"kind":"fixedMana","symbol":"G","amount":{"kind":"integer","value":0}}, "{C}"]}),
            "player-0",
            Some(&source),
        )
        .unwrap(),
    );
    assert_eq!(with_zero, vec![Vec::<String>::new(), vec!["C".to_string()]]);
}

#[test]
fn checked_mana_value_keeps_no_mana_separate_from_unsupported() {
    let e = engine();
    let source = instance("source", json!("{G}"));
    let zero = e
        .try_mana_options_for_value(
            &json!({"kind":"fixedMana","symbol":"G","amount":{"kind":"integer","value":0}}),
            "player-0",
            Some(&source),
        )
        .unwrap();
    assert_eq!(
        zero,
        ExecutableManaOutputs::NoMana(NoManaReason::ZeroAmount)
    );
    let error=e.try_mana_options_for_value(&json!({"kind":"fixedMana","symbol":"G","amount":{"kind":"decisionResult","decisionId":"missing"}}),"player-0",Some(&source)).expect_err("missing binding is not zero");
    assert!(error.message().contains("mana.execution.numeric-binding"));
}

/// Beyond five units the combinations are asked, not listed whole: the ones
/// kept are full outputs, for an automatic payment to look through.
#[test]
fn many_units_of_any_color_list_full_outputs_only() {
    let e = engine();
    let source = instance("source", json!("{G}"));
    let listed = |amount: usize| {
        let outputs = e
            .try_mana_options_for_value(
                &json!({"kind":"chooseColors","amount":amount}),
                "player-0",
                Some(&source),
            )
            .unwrap();
        let outputs = choices(outputs);
        assert!(outputs.iter().all(|output| output.len() == amount));
        assert_eq!(outputs.iter().collect::<BTreeSet<_>>().len(), outputs.len());
        outputs
    };
    assert_eq!(listed(3).len(), 35);
    assert_eq!(listed(5).len(), 126);
    for amount in [6, 12, 40] {
        let outputs = listed(amount);
        assert!(outputs.len() <= 126, "{} outputs", outputs.len());
        for color in ["W", "U", "B", "R", "G"] {
            assert!(outputs.contains(&vec![color.to_string(); amount]));
        }
    }
    let every_color_twice = ["W", "W", "U", "U", "B", "B", "R", "R", "G", "G"];
    assert!(
        listed(10)
            .iter()
            .any(|output| output.iter().eq(every_color_twice.iter()))
    );
}

/// Answers the numbers it is asked in turn.
struct Shares(Vec<i32>);

impl DecisionProvider for Shares {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new(format!("unexpected {}", request.id)))
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let asked = &request.options[0].decisions["manaDistribution"];
        assert_eq!(
            decision_number_bounds(request).map(|(_, most)| i64::from(most)),
            asked["amount"].as_i64()
        );
        Ok(self.0.remove(0))
    }
}

fn pool(engine: &GameEngine) -> String {
    engine.state.players[0]
        .mana_pool
        .iter()
        .map(|mana| mana.symbol.as_str())
        .collect()
}

/// A resolving effect asks how much of each color, and refuses more than is
/// left.
#[test]
fn a_resolving_effect_asks_for_the_share_of_each_color() {
    let effect = json!({"kind":"addMana","player":{"kind":"abilityController"},
        "mana":{"kind":"chooseColors","amount":7}});
    let resolve = |shares: Vec<i32>| {
        let mut e = engine();
        let stack_object = StackObject {
            id: "stack:ritual".to_string(),
            controller: "player-0".to_string(),
            card: instance("ritual", json!("{G}")),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("spellAbility".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        };
        e.execute_effect(
            &effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Shares(shares),
        )
        .map(|_| pool(&e))
    };
    assert_eq!(resolve(vec![1, 0, 4, 0]).unwrap(), "WBBBBGG");
    // Nothing is asked once every unit has its color.
    assert_eq!(resolve(vec![3, 4]).unwrap(), "WWWUUUU");
    assert!(resolve(vec![3, 5]).is_err());
}

/// A mana ability of many units is one action, whose colors are asked as it
/// is activated; an automatic payment still finds the colors of a cost.
#[test]
fn a_mana_ability_of_many_units_is_one_action() {
    let mut e = engine();
    e.state.players[0].battlefield = vec![instance(
        "source",
        json!({"kind":"chooseColors","amount":7}),
    )];
    let spell = serde_json::from_value(
        json!({"id":"spell","name":"spell","typeLine":"Artifact","manaCost":"{2}{W}{U}{B}{G}{G}","rules":[]}),
    )
    .unwrap();
    let mut spell = card_instance("player-0", &spell, 0);
    spell.instance_id = "spell".into();
    e.state.players[0].hand = vec![spell];
    e.state.active_player = 0;
    e.state.priority_player = Some(0);
    e.state.step = GameStep::PrecombatMain;
    e.admit_explicit_test_fixture_objects().unwrap();
    let actions = e.try_legal_priority_actions(0).unwrap();
    assert!(
        actions
            .iter()
            .any(|action| action.kind == ActionKind::CastSpell),
        "the seven units pay for the spell"
    );
    let activations = actions
        .iter()
        .filter(|action| action.card_instance_id.as_deref() == Some("source"))
        .collect::<Vec<_>>();
    assert_eq!(activations.len(), 1);
    assert!(
        activations[0]
            .label
            .contains("7 mana in any combination of {W}/{U}/{B}/{R}/{G}"),
        "{}",
        activations[0].label
    );
    e.apply_mana_ability_action(0, activations[0], &mut Shares(vec![0, 2, 0, 5]))
        .unwrap();
    assert_eq!(pool(&e), "UURRRRR");
}

#[test]
fn checked_mana_value_queries_exact_types_with_full_output_amounts() {
    let mut e = engine();
    let source = instance(
        "pool",
        json!({"kind":"manaTypesLandsYouControlCouldProduce","amount":1}),
    );
    e.state.players[0].battlefield = vec![source.clone(), instance("anchor", json!("{C}"))];
    let output = e
        .try_mana_options_for_value(
            &json!({"kind":"manaTypesLandsYouControlCouldProduce","amount":3}),
            "player-0",
            Some(&source),
        )
        .unwrap();
    assert_eq!(choices(output), vec![vec!["C", "C", "C"]]);
}

#[test]
fn checked_mana_value_fixed_output_does_not_certify_unrelated_land_programs() {
    let mut e = engine();
    let source = instance("source", json!("{G}"));
    let mut unrelated = instance("bad-land", json!("{U}"));
    unrelated.definition.rules[0]["effects"].as_array_mut().unwrap().insert(0,
        json!({"kind":"gainLife","player":{"kind":"controllerOf","object":{"kind":"self"}},"amount":{"kind":"integer","value":1}}));
    e.state.players[1].battlefield = vec![unrelated];
    let actual = e
        .try_mana_options_for_value(&json!("{G}"), "player-0", Some(&source))
        .unwrap();
    assert_eq!(choices(actual), vec![vec!["G"]]);
    let before = serde_json::to_value(&e.state).unwrap();
    let error = e
        .try_mana_options_for_value(
            &json!({"kind":"manaTypesLandsYouControlCouldProduce","amount":1}),
            "player-0",
            Some(&source),
        )
        .expect_err("query construction must retain unsupported source error");
    assert!(error.message().contains("StatefulPrefix"));
    assert!(error.message().contains("bad-land"));
    assert_eq!(serde_json::to_value(&e.state).unwrap(), before);
}

/// CR 106.1b: `Add two mana of the chosen color` is two mana.
#[test]
fn checked_mana_value_of_the_stored_color_keeps_its_amount() {
    let e = engine();
    let mana = json!({"kind":"storedColor","decisionId":"chosenColor","amount":2});
    let mut source = instance("source", mana.clone());
    source
        .definition
        .rules
        .push(json!({"kind":"storedDecisionValue","decisionId":"chosenColor","value":"U"}));
    let actual = e
        .try_mana_options_for_value(&mana, "player-0", Some(&source))
        .unwrap();
    assert_eq!(choices(actual), vec![vec!["U", "U"]]);
}
