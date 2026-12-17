use super::*;

// Real Oracle texts: Automated Warfare System (sacrifice another … If you do)
// and Tether Technician (discard … When you do, reflexive target).
const SACRIFICE_TEXT: &str = "Whenever this creature attacks, you may sacrifice another creature or artifact. If you do, draw a card.";
const REFLEXIVE_TEXT: &str = "When this creature enters, you may discard a card. When you do, this creature deals 2 damage to any target.";

/// Chooses to pay the offered resolution cost (or reflexive targets).
struct Pay;
impl DecisionProvider for Pay {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::ChooseResolution)
            .unwrap_or(0))
    }
}

/// Declines every optional resolution cost.
struct Decline;
impl DecisionProvider for Decline {
    fn choose(
        &mut self,
        _: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| option.kind != ActionKind::ChooseResolution)
            .unwrap_or(0))
    }
}

fn parsed_effect(name: &str, text: &str) -> (Value, Value) {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Artifact Creature — Robot".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    let effect = rule["effects"][0].clone();
    assert_eq!(effect["kind"], "optionalPayCostPerformEffects");
    (rule, effect)
}

fn admitted(engine: &mut GameEngine, mut card: CardInstance) -> CardInstance {
    engine
        .assign_new_object_incarnation(&mut card)
        .expect("admit test object");
    card
}

fn resolve(
    engine: &mut GameEngine,
    source: CardInstance,
    rule: &Value,
    effect: &Value,
    provider: &mut impl DecisionProvider,
) {
    let stack_object = StackObject {
        id: "stack:trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effect(
            effect,
            None,
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            provider,
        )
        .expect("the optional cost program resolves");
}

#[test]
fn if_you_do_runs_only_after_sacrificing_another_permanent() {
    let (rule, effect) = parsed_effect("Automated Warfare System", SACRIFICE_TEXT);
    assert_eq!(effect["cost"]["excludeSource"], true);

    // Only the source is on the battlefield: `another` makes the cost unpayable.
    let mut engine = test_engine(2);
    let source = admitted(
        &mut engine,
        test_instance(
            "source",
            test_definition("source", "Artifact Creature"),
            "player-0",
        ),
    );
    engine.state.players[0].battlefield = vec![source.clone()];
    let hand = engine.state.players[0].hand.len();
    resolve(&mut engine, source.clone(), &rule, &effect, &mut Pay);
    assert_eq!(
        engine.state.players[0].battlefield.len(),
        1,
        "the source is never sacrificed"
    );
    assert_eq!(
        engine.state.players[0].hand.len(),
        hand,
        "no draw without payment"
    );

    // Another creature: paying sacrifices it, keeps the source, and draws.
    let fodder = admitted(
        &mut engine,
        test_instance("fodder", test_definition("fodder", "Creature"), "player-0"),
    );
    engine.state.players[0].battlefield.push(fodder);
    resolve(&mut engine, source.clone(), &rule, &effect, &mut Pay);
    let battlefield = &engine.state.players[0].battlefield;
    assert_eq!(battlefield.len(), 1);
    assert_eq!(battlefield[0].instance_id, "source");
    assert_eq!(engine.state.players[0].hand.len(), hand + 1);

    // Declining performs nothing.
    let fodder = admitted(
        &mut engine,
        test_instance(
            "fodder-2",
            test_definition("fodder-2", "Artifact"),
            "player-0",
        ),
    );
    engine.state.players[0].battlefield.push(fodder);
    resolve(&mut engine, source, &rule, &effect, &mut Decline);
    assert_eq!(engine.state.players[0].battlefield.len(), 2);
    assert_eq!(engine.state.players[0].hand.len(), hand + 1);
}

#[test]
fn when_you_do_puts_a_reflexive_trigger_with_its_own_target_on_the_stack() {
    let (rule, effect) = parsed_effect("Tether Technician", REFLEXIVE_TEXT);
    assert!(
        rule["declaration"].is_null(),
        "the outer trigger declares no target"
    );
    let mut engine = test_engine(2);
    let source = admitted(
        &mut engine,
        test_instance(
            "source",
            test_definition("source", "Artifact Creature"),
            "player-0",
        ),
    );
    engine.state.players[0].battlefield = vec![source.clone()];
    let card = admitted(
        &mut engine,
        test_instance(
            "discarded",
            test_definition("discarded", "Instant"),
            "player-0",
        ),
    );
    engine.state.players[0].hand.push(card);

    let stack = engine.state.stack.len();
    resolve(&mut engine, source.clone(), &rule, &effect, &mut Decline);
    assert_eq!(
        engine.state.stack.len(),
        stack,
        "declining creates no reflexive trigger"
    );

    let hand = engine.state.players[0].hand.len();
    resolve(&mut engine, source, &rule, &effect, &mut Pay);
    assert_eq!(
        engine.state.players[0].hand.len(),
        hand - 1,
        "a card was discarded"
    );
    assert_eq!(engine.state.stack.len(), stack + 1);
    let reflexive = engine.state.stack.last().expect("reflexive trigger");
    assert_eq!(
        reflexive.targets.len(),
        1,
        "targets are chosen as it is put on the stack"
    );
    assert_eq!(
        reflexive.ability_rule.as_ref().expect("reflexive rule")["effects"][0]["kind"],
        "dealDamage"
    );
}

/// Pays every offered resolution cost and chooses X = 3.
struct PayThree;
impl DecisionProvider for PayThree {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Pay.choose(state, request)
    }

    fn choose_number(
        &mut self,
        _: &GameState,
        _: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        Ok(3)
    }
}

/// `you may pay {X}`: the payer chooses X (bounded by the mana they could
/// produce), pays that much generic mana, and the outcome reads that X.
#[test]
fn chosen_x_payment_charges_and_binds_x() {
    let text = "When this creature enters, you may pay {X}. If you do, you gain X life.";
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Probe Patron".to_string(),
        type_line: "Creature — Human".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    assert_eq!(rule["effects"][0]["kind"], "chooseNumber");

    let mut engine = test_engine(2);
    let source = admitted(
        &mut engine,
        test_instance("source", test_definition("source", "Creature"), "player-0"),
    );
    engine.state.players[0].battlefield = vec![source.clone()];
    engine.state.players[0].mana_pool = (0..4)
        .map(|_| FloatingMana {
            symbol: "C".to_string(),
            spend_restriction: None,
        })
        .collect();
    let life = engine.state.players[0].life;
    let stack_object = StackObject {
        id: "stack:trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let (mut bindings, mut decisions) = (BTreeMap::new(), BTreeMap::new());
    for effect in rule["effects"].as_array().expect("effects") {
        engine
            .execute_effect(
                effect,
                None,
                &stack_object,
                &mut bindings,
                &mut decisions,
                &mut PayThree,
            )
            .expect("the chosen-X payment resolves");
    }
    assert_eq!(decisions.get("xValue"), Some(&Value::from(3)));
    assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    assert_eq!(engine.state.players[0].life, life + 3);
}

/// `you may pay {X}{G}. When you do, ...`: X is chosen while paying, the
/// payment charges X generic mana plus {G}, and the reflexive ability
/// created afterwards (CR 603.12) reads the X that was paid.
#[test]
fn mixed_x_payment_charges_fixed_symbols_and_reflexive_reads_paid_x() {
    let text = "When this creature enters, you may pay {X}{G}. When you do, you gain X life.";
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Probe Grower".to_string(),
        type_line: "Creature — Elf".to_string(),
        mana_cost: Some("{1}{G}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    assert_eq!(rule["effects"][1]["cost"]["manaCost"], "{G}");

    let mut engine = test_engine(2);
    let source = admitted(
        &mut engine,
        test_instance("source", test_definition("source", "Creature"), "player-0"),
    );
    engine.state.players[0].battlefield = vec![source.clone()];
    engine.state.players[0].mana_pool = ["C", "C", "C", "C", "G"]
        .into_iter()
        .map(|symbol| FloatingMana {
            symbol: symbol.to_string(),
            spend_restriction: None,
        })
        .collect();
    let stack = engine.state.stack.len();
    let stack_object = StackObject {
        id: "stack:trigger".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let (mut bindings, mut decisions) = (BTreeMap::new(), BTreeMap::new());
    for effect in rule["effects"].as_array().expect("effects") {
        engine
            .execute_effect(
                effect,
                None,
                &stack_object,
                &mut bindings,
                &mut decisions,
                &mut PayThree,
            )
            .expect("the mixed chosen-X payment resolves");
    }
    assert_eq!(decisions.get("xValue"), Some(&Value::from(3)));
    let pool = &engine.state.players[0].mana_pool;
    assert_eq!(pool.len(), 1, "X = 3 generic plus {{G}} were paid");
    assert_eq!(pool[0].symbol, "C");
    assert_eq!(engine.state.stack.len(), stack + 1);
    let reflexive = engine.state.stack.last().expect("reflexive trigger");
    let reflexive_rule = reflexive
        .ability_rule
        .as_ref()
        .expect("reflexive rule")
        .to_string();
    assert!(
        !reflexive_rule.contains("decisionResult"),
        "{reflexive_rule}"
    );
    assert!(reflexive_rule.contains(r#""value":3"#), "{reflexive_rule}");
}
