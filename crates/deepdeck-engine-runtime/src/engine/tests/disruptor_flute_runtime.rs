use super::*;

const ORACLE: &str = "Flash\nAs this artifact enters, choose a card name.\nSpells with the chosen name cost {3} more to cast.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.";

struct NamedDeviceDecisionProvider;

impl DecisionProvider for NamedDeviceDecisionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }

    fn choose_card_name(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        Ok("Named Device".to_string())
    }
}

fn named_device_definition(name: &str) -> CardDefinition {
    let mut definition = test_definition(name, "Artifact");
    definition.name = name.to_string();
    definition.rules = vec![
        json!({
            "kind": "activatedAbility",
            "source": { "kind": "self" },
            "costs": [{ "kind": "payMana", "manaCost": "{1}" }],
            "effects": [{
                "kind": "gainLife",
                "player": { "kind": "abilityController" },
                "amount": { "kind": "integer", "value": 1 },
            }],
        }),
        json!({
            "kind": "manaAbility",
            "source": { "kind": "self" },
            "costs": [{
                "kind": "tap",
                "object": { "kind": "abilitySource" },
            }],
            "effects": [{
                "kind": "addMana",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "abilitySource" },
                },
                "mana": "{C}",
            }],
        }),
    ];
    definition
}

#[test]
fn chosen_name_persists_and_drives_tax_prohibition_and_mana_exception() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Disruptor Flute".to_string(),
        type_line: "Artifact".to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(ORACLE.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical");

    let mut flute_definition = test_definition("disruptor-flute", "Artifact");
    flute_definition.name = "Disruptor Flute".to_string();
    flute_definition.rules = parsed
        .abilities
        .iter()
        .filter_map(|ability| ability.rule.clone())
        .collect();
    let mut flute = test_instance("disruptor-flute", flute_definition, "player-0");

    let mut engine = test_engine(2);
    engine
        .apply_enter_replacements(&mut flute, &mut NamedDeviceDecisionProvider)
        .expect("the card-name entry choice applies");
    assert_eq!(
        stored_decision_value(&flute.definition, "chosenCardName"),
        Some("Named Device")
    );
    let named = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "cardNameChosen")
        .expect("the as-enters card name is logged publicly");
    assert_eq!(named.card_instance_id.as_deref(), Some("disruptor-flute"));
    assert_eq!(named.player_id.as_deref(), Some("player-0"));
    assert_eq!(named.detail["name"], "Named Device");
    assert_eq!(named.detail["value"], "Named Device");
    assert_eq!(named.detail["sourceName"], "Disruptor Flute");
    engine.state.players[0].battlefield.push(flute);

    let mut named_spell = test_definition("named-device-spell", "Artifact");
    named_spell.name = "Named Device".to_string();
    named_spell.mana_cost = "{1}".to_string();
    let mut other_spell = test_definition("other-device-spell", "Artifact");
    other_spell.name = "Other Device".to_string();
    other_spell.mana_cost = "{1}".to_string();
    assert_eq!(
        engine.casting_mana_costs(&named_spell, "player-1", &BTreeMap::new()),
        vec!["{1}".to_string(), "{3}".to_string()]
    );
    assert_eq!(
        engine.casting_mana_costs(&other_spell, "player-1", &BTreeMap::new()),
        vec!["{1}".to_string()]
    );

    engine.state.players[1].battlefield = vec![
        test_instance(
            "named-device",
            named_device_definition("Named Device"),
            "player-1",
        ),
        test_instance(
            "other-device",
            named_device_definition("Other Device"),
            "player-1",
        ),
        mana_source("opponent-land-1", "Basic Land - Plains", "{W}", None),
        mana_source("opponent-land-2", "Basic Land - Plains", "{W}", None),
    ];
    for permanent in &mut engine.state.players[1].battlefield {
        permanent.owner = "player-1".to_string();
        permanent.controller = "player-1".to_string();
    }
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;

    let actions = engine.legal_priority_actions(1);
    assert!(actions.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("named-device")
            && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
    }));
    assert!(actions.iter().all(|action| {
        action.kind != ActionKind::ActivateAbility
            || action.card_instance_id.as_deref() != Some("named-device")
            || action.decisions.get("manaAbility") == Some(&Value::Bool(true))
    }));
    assert!(actions.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("other-device")
            && action.decisions.get("manaAbility") != Some(&Value::Bool(true))
    }));
}

const HAMLET_ORACLE: &str = "When this land enters, choose a land card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.\nLands with the chosen name have \"{T}: Add {C}.\"\n{T}: Add {C}.";

/// Petrified Hamlet (CR 603.6a, 607.2): a name chosen by the source's own
/// enter trigger, rather than an entry replacement, is stored on the
/// permanent when the trigger resolves; the source's other abilities then
/// read it like an as-enters choice. Before that, no object has the name.
#[test]
fn a_name_chosen_by_an_enter_trigger_persists_and_binds_its_source() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Petrified Hamlet".to_string(),
        type_line: "Land".to_string(),
        mana_cost: None,
        oracle_text: Some(HAMLET_ORACLE.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.diagnostics);
    let rules = parsed
        .abilities
        .iter()
        .filter_map(|ability| ability.rule.clone())
        .collect::<Vec<_>>();
    let trigger = rules[0].clone();
    assert_eq!(
        trigger["effects"][0]["persistOn"],
        json!({ "kind": "self" })
    );

    let mut hamlet_definition = test_definition("petrified-hamlet", "Land");
    hamlet_definition.name = "Petrified Hamlet".to_string();
    hamlet_definition.rules = rules;
    let hamlet = test_instance("petrified-hamlet", hamlet_definition, "player-0");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(hamlet.clone());
    let mut named_land = test_definition("named-land", "Land");
    named_land.name = "Named Device".to_string();
    engine.state.players[1].battlefield = vec![
        test_instance(
            "named-device",
            named_device_definition("Named Device"),
            "player-1",
        ),
        test_instance("named-land", named_land, "player-1"),
    ];
    for permanent in &mut engine.state.players[1].battlefield {
        permanent.owner = "player-1".to_string();
        permanent.controller = "player-1".to_string();
    }
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;
    let non_mana_activation = |engine: &mut GameEngine| {
        engine.legal_priority_actions(1).iter().any(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("named-device")
                && action.decisions.get("manaAbility") != Some(&Value::Bool(true))
        })
    };
    let land_mana = |engine: &mut GameEngine| {
        engine.legal_priority_actions(1).iter().any(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("named-land")
        })
    };
    assert!(
        non_mana_activation(&mut engine),
        "before the trigger resolves, no name is chosen"
    );
    assert!(
        !land_mana(&mut engine),
        "no land has the chosen name before it is chosen"
    );

    let stack_object = StackObject {
        id: "stack:hamlet-trigger".to_string(),
        controller: "player-0".to_string(),
        card: hamlet,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(trigger.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .execute_effects(
            &trigger["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut NamedDeviceDecisionProvider,
        )
        .expect("the enter trigger resolves");

    let stored = &engine.state.players[0].battlefield[0].definition;
    assert_eq!(
        stored_decision_value(stored, "chosenCardName"),
        Some("Named Device")
    );
    assert!(
        !non_mana_activation(&mut engine),
        "the stored name drives the activation prohibition"
    );
    assert!(
        land_mana(&mut engine),
        "a land with the chosen name has the granted mana ability"
    );
    assert!(engine.legal_priority_actions(1).iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("named-device")
            && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
    }));
}

const PEACEKEEPER_ORACLE: &str = "Vigilance\nAs Anointed Peacekeeper enters, look at an opponent's hand, then choose any card name.\nSpells your opponents cast with the chosen name cost {2} more to cast.\nActivated abilities of sources with the chosen name cost {2} more to activate unless they're mana abilities.";

/// Anointed Peacekeeper: the controller looks at an opponent's hand before
/// naming (CR 402.3), then the stored name taxes that opponent's spells
/// (CR 601.2f) and the non-mana activated abilities of sources with the name
/// (CR 602.2b); mana abilities and other names keep their costs.
#[test]
fn a_looked_at_hand_name_taxes_opponent_spells_and_activations() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Anointed Peacekeeper".to_string(),
        type_line: "Creature — Human Cleric".to_string(),
        mana_cost: Some("{2}{W}".to_string()),
        oracle_text: Some(PEACEKEEPER_ORACLE.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.diagnostics);
    let mut definition = test_definition("anointed-peacekeeper", "Creature — Human Cleric");
    definition.name = "Anointed Peacekeeper".to_string();
    definition.rules = parsed
        .abilities
        .iter()
        .filter_map(|ability| ability.rule.clone())
        .collect();
    let mut peacekeeper = test_instance("anointed-peacekeeper", definition, "player-0");

    let mut engine = test_engine(2);
    let mut hidden = test_definition("opponent-hand-card", "Artifact");
    hidden.name = "Named Device".to_string();
    engine.state.players[1]
        .hand
        .push(test_instance("opponent-hand-card", hidden, "player-1"));
    engine
        .apply_enter_replacements(&mut peacekeeper, &mut NamedDeviceDecisionProvider)
        .expect("the look and the card-name entry choice apply");
    assert_eq!(
        stored_decision_value(&peacekeeper.definition, "chosenCardName"),
        Some("Named Device")
    );
    assert!(
        engine.state.rule_modifiers.iter().any(|modifier| {
            modifier["kind"] == "knownHandCards"
                && modifier["playerId"] == "player-1"
                && modifier["viewerId"] == "player-0"
                && modifier["cardInstanceIds"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&json!("opponent-hand-card")))
        }),
        "the controller has seen the opponent's hand: {:#?}",
        engine.state.rule_modifiers
    );
    engine.state.players[0].battlefield.push(peacekeeper);

    let mut named_spell = test_definition("named-device-spell", "Artifact");
    named_spell.name = "Named Device".to_string();
    named_spell.mana_cost = "{1}".to_string();
    assert_eq!(
        engine.casting_mana_costs(&named_spell, "player-1", &BTreeMap::new()),
        vec!["{1}".to_string(), "{2}".to_string()]
    );
    // Only opponents' spells are taxed.
    assert_eq!(
        engine.casting_mana_costs(&named_spell, "player-0", &BTreeMap::new()),
        vec!["{1}".to_string()]
    );

    // The named source's non-mana ability costs {2} more for its
    // controller; another name keeps its cost, and the named source's mana
    // ability stays offered.
    engine.state.players[1].battlefield = vec![
        test_instance(
            "named-device",
            named_device_definition("Named Device"),
            "player-1",
        ),
        test_instance(
            "other-device",
            named_device_definition("Other Device"),
            "player-1",
        ),
    ];
    for permanent in &mut engine.state.players[1].battlefield {
        permanent.owner = "player-1".to_string();
        permanent.controller = "player-1".to_string();
    }
    let activation_costs = |engine: &GameEngine, id: &str| {
        let (player, index) = engine.permanent_position(id).expect("device");
        let source = engine.state.players[player].battlefield[index].clone();
        let mut costs = vec!["{1}".to_string()];
        engine.adjust_activation_mana_costs(
            &mut costs,
            &super::super::casting_cost::ActivationCostSubject {
                activator: "player-1",
                source: &source,
                on_battlefield: true,
                class: None,
                targets: &BTreeMap::new(),
            },
        );
        costs
    };
    assert_eq!(
        activation_costs(&engine, "named-device"),
        vec!["{1}".to_string(), "{2}".to_string()]
    );
    assert_eq!(
        activation_costs(&engine, "other-device"),
        vec!["{1}".to_string()]
    );
    engine.state.active_player = 1;
    engine.state.priority_player = Some(1);
    engine.state.step = GameStep::PrecombatMain;
    assert!(engine.legal_priority_actions(1).iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id.as_deref() == Some("named-device")
            && action.decisions.get("manaAbility") == Some(&Value::Bool(true))
    }));
}
