//! Runtime proof of the shared `choose` instruction frame: a creature type
//! chosen while the effect resolves (CR 608.2d) is read by a later battlefield
//! count of the same program, through the parsed Oracle IR.
use super::*;

/// Picks the resolution option whose single value is the requested word.
struct ChooseOption(&'static str);

impl DecisionProvider for ChooseOption {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .iter()
            .position(|action| {
                action.decisions.values().any(|value| {
                    value.as_str() == Some(self.0)
                        || value.as_array().is_some_and(|values| {
                            values.first().and_then(Value::as_str) == Some(self.0)
                        })
                })
            })
            .ok_or_else(|| EngineError::new("the requested resolution option is offered"))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": type_line, "power": "1", "toughness": "1",
    }))
    .expect("standalone test definition is valid")
}

fn permanent(id: &str, type_line: &str, owner: &str) -> CardInstance {
    let mut instance = card_instance(owner, &definition(id, type_line), 0);
    instance.instance_id = id.into();
    instance
}

fn engine_with_tribes() -> GameEngine {
    let filler = definition("filler", "Basic Land — Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        608,
    )
    .expect("standalone test engine is valid");
    for (id, type_line) in [
        ("elf-a", "Creature — Elf Druid"),
        ("elf-b", "Creature — Elf Warrior"),
        ("goblin", "Creature — Goblin"),
        ("elf-totem", "Artifact — Elf"),
    ] {
        engine.state.players[0]
            .battlefield
            .push(permanent(id, type_line, "player-0"));
    }
    // Another player's Elf is outside `you control`.
    engine.state.players[1]
        .battlefield
        .push(permanent("rival-elf", "Creature — Elf", "player-1"));
    engine
}

fn parsed_rule(name: &str, type_line: &str, text: &str) -> Value {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{3}{U}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: None,
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("choose-instruction-runtime-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("runtime parser thread starts")
        .join()
        .expect("runtime parser thread completes");
    let ability = parsed
        .abilities
        .iter()
        .find(|ability| ability.status == "canonical" && ability.rule.is_some())
        .unwrap_or_else(|| panic!("a canonical rule: {parsed:#?}"));
    let rule = ability.rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn resolve(engine: &mut GameEngine, rule: &Value, chosen: &'static str) {
    let stack_object = StackObject {
        id: "stack:choose".to_string(),
        controller: "player-0".to_string(),
        card: permanent("choose-source", "Sorcery", "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut ChooseOption(chosen),
        )
        .expect("the parsed choose program resolves");
}

#[test]
fn distant_melody_counts_permanents_of_the_type_chosen_on_resolution() {
    let rule = parsed_rule(
        "Distant Melody",
        "Sorcery",
        "Choose a creature type. Draw a card for each permanent you control of that type.",
    );
    assert_eq!(rule["effects"][0]["kind"], "chooseCreatureType");
    for (chosen, drawn) in [("Elf", 3), ("Goblin", 1), ("Merfolk", 0)] {
        let mut engine = engine_with_tribes();
        resolve(&mut engine, &rule, chosen);
        // Three Elf permanents (one an artifact) are counted; the rival's is not.
        assert_eq!(engine.state.players[0].hand.len(), drawn, "{chosen}");
        let chosen_event = engine
            .state
            .events
            .iter()
            .find(|event| event.kind == "creatureTypeChosen")
            .expect("the resolution choice is recorded");
        assert_eq!(chosen_event.detail["creatureType"], chosen);
    }
}

#[test]
fn chosen_type_composes_with_a_creature_count_and_another_action() {
    // New combination: a creature-only count scales a life gain.
    let rule = parsed_rule(
        "Generalized Tribal Rain",
        "Instant",
        "Choose a creature type. You gain 2 life for each creature you control of the chosen type.",
    );
    let mut engine = engine_with_tribes();
    resolve(&mut engine, &rule, "Elf");
    // The Elf artifact is not a creature.
    assert_eq!(engine.state.players[0].life, 24);
}

fn colored_creature(id: &str, mana_cost: &str, owner: &str) -> CardInstance {
    let definition: CardDefinition = serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": "Creature — Bear", "manaCost": mana_cost,
        "power": "2", "toughness": "2",
    }))
    .expect("standalone colored definition is valid");
    let mut instance = card_instance(owner, &definition, 0);
    instance.instance_id = id.into();
    instance
}

fn power_of(engine: &GameEngine, id: &str) -> i32 {
    let card = engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
        .expect("the permanent is on the battlefield");
    engine.current_power(card)
}

#[test]
fn a_color_chosen_on_resolution_is_read_by_a_group_pump() {
    // Sibling of the creature-type frame: `of the chosen color` is the shared
    // object predicate, materialized from the recorded choice.
    let rule = parsed_rule(
        "Generalized Color Rally",
        "Instant",
        "Choose a color. Creatures of the chosen color get +1/+1 until end of turn.",
    );
    assert_eq!(rule["effects"][0]["kind"], "chooseColor");
    let mut engine = engine_with_tribes();
    for (id, cost, owner, player) in [
        ("red-bear", "{1}{R}", "player-0", 0),
        ("green-bear", "{1}{G}", "player-0", 0),
        ("rival-red-bear", "{R}", "player-1", 1),
    ] {
        engine.state.players[player]
            .battlefield
            .push(colored_creature(id, cost, owner));
    }
    resolve(&mut engine, &rule, "red");
    assert_eq!(power_of(&engine, "red-bear"), 3);
    assert_eq!(power_of(&engine, "rival-red-bear"), 3);
    assert_eq!(power_of(&engine, "green-bear"), 2);
    let chosen = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "colorChosen")
        .expect("the color choice is recorded");
    assert_eq!(chosen.detail["color"], "red");
}

#[test]
fn a_player_chosen_at_random_is_that_player_of_the_next_instruction() {
    // Previously unused combination: a random opponent loses life equal to a
    // count of creatures without counters.
    let rule = parsed_rule(
        "Generalized Random Reckoning",
        "Sorcery",
        "Choose an opponent at random. That player loses life equal to the number of creatures you control with no counters on them.",
    );
    assert_eq!(rule["effects"][0]["selection"]["kind"], "random");
    let mut engine = engine_with_tribes();
    // Three creatures of player-0 have no counters; one has a +1/+1 counter.
    engine.state.players[0].battlefield[0]
        .counters
        .insert("+1/+1".to_string(), 1);
    resolve(&mut engine, &rule, "unused");
    // The only opponent is chosen; the controller's life is unchanged.
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 20);
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "playersRandomlySelected")
    );
}

#[test]
fn a_modal_activated_ability_declares_its_mode_and_resolves_only_that_mode() {
    // CR 602.2b, 700.2a: the modes of an activated ability are chosen as it
    // is put on the stack, with its other declarations; only the chosen
    // mode's instructions are performed.
    let rule = parsed_rule(
        "Generalized Field Kit",
        "Artifact",
        "{1}, {T}: Choose one \u{2014}\n\u{2022} You gain 3 life.\n\u{2022} Each opponent loses 2 life.",
    );
    assert_eq!(rule["kind"], "activatedAbility");
    assert_eq!(rule["declaration"]["decisions"][0]["kind"], "chooseModes");
    let mut engine = engine_with_tribes();
    engine.state.players[0]
        .battlefield
        .push(permanent("field-kit", "Artifact", "player-0"));
    let declarations = engine
        .declarations_for_activated_rule(&rule, "player-0", "field-kit")
        .expect("the modal activation has legal declarations");
    let offered = declarations
        .iter()
        .map(|declaration| declaration.decisions["chosenModes"].clone())
        .collect::<Vec<_>>();
    assert!(offered.contains(&json!(["mode1"])), "{offered:?}");
    assert!(offered.contains(&json!(["mode2"])), "{offered:?}");
    assert!(
        offered
            .iter()
            .all(|modes| modes.as_array().is_some_and(|modes| modes.len() == 1)),
        "{offered:?}"
    );

    let stack_object = StackObject {
        id: "stack:field-kit".to_string(),
        controller: "player-0".to_string(),
        card: permanent("field-kit", "Artifact", "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut decisions = BTreeMap::from([("chosenModes".to_string(), json!(["mode2"]))]);
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut decisions,
            &mut ChooseOption("unused"),
        )
        .expect("the chosen mode resolves");
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 20);
}

/// Urza's Bauble (CR 402.3, 608.2d): `look at a card at random in target
/// player's hand` is the shared random pick from a hand, then a look at the
/// picked card. The controller learns exactly one card of that hand.
#[test]
fn a_card_picked_at_random_from_a_hand_is_looked_at_by_the_controller_only() {
    let rule = parsed_rule(
        "Urza's Bauble",
        "Artifact",
        "{T}, Sacrifice this artifact: Look at a card at random in target player's hand. You draw a card at the beginning of the next turn's upkeep.",
    );
    let target_id = rule["declaration"]["decisions"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a declared target player: {rule:#}"))
        .to_string();
    let mut engine = engine_with_tribes();
    for index in 0..3 {
        let card = permanent(&format!("hidden-{index}"), "Instant", "player-1");
        engine.state.players[1].hand.push(card);
    }
    let stack_object = StackObject {
        id: "stack:bauble".to_string(),
        controller: "player-0".to_string(),
        card: permanent("urzas-bauble", "Artifact", "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            target_id,
            TargetRef::Player {
                player_id: "player-1".to_string(),
            },
        )]),
    };
    engine
        .execute_effects(
            &rule["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut ChooseOption("unused"),
        )
        .expect("the parsed look resolves");
    let known = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| {
            value_kind(modifier) == Some("knownHandCards")
                && modifier["playerId"].as_str() == Some("player-1")
                && modifier["viewerId"].as_str() == Some("player-0")
        })
        .flat_map(|modifier| {
            modifier["cardInstanceIds"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    assert_eq!(known.len(), 1, "{:#?}", engine.state.rule_modifiers);
    assert_eq!(engine.state.players[1].hand.len(), 3, "nothing moves");
}
