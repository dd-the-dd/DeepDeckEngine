//! Real Oracle text -> primitive IR -> engine behavior for controlling
//! another player (CR 724): who is asked, for whom, and for how long.
use super::*;

const MINDSLAVER: &str =
    "You control target player during that player's next turn. Exile Quiet Hand.";
const EMRAKUL: &str = "Flying\nWhen you cast this spell, you gain control of target opponent during that player's next turn. After that turn, that player takes an extra turn.";
const OPPOSITION_AGENT: &str = "Flash\nYou control your opponents while they're searching their libraries.\nWhile an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them.";

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}{B}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{oracle}");
    let rules = parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .collect::<Vec<_>>();
    for rule in &rules {
        assert!(rule_is_executable(rule), "{rule:#}");
    }
    rules
}

fn resolve(
    engine: &mut GameEngine,
    controller: &str,
    rule: &Value,
    target: Option<&str>,
    provider: &mut impl DecisionProvider,
) {
    let targets = target
        .map(|player_id| {
            let id = rule["declaration"]["decisions"][0]["id"]
                .as_str()
                .expect("a declared player");
            BTreeMap::from([(
                id.to_string(),
                TargetRef::Player {
                    player_id: player_id.to_string(),
                },
            )])
        })
        .unwrap_or_default();
    let stack_object = StackObject {
        id: "stack:quiet-hand".to_string(),
        controller: controller.to_string(),
        card: test_instance(
            "quiet-hand",
            test_definition("quiet-hand", "Sorcery"),
            controller,
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        provider,
    )
    .expect("the program resolves");
}

/// Who answered each decision, and for whom.
#[derive(Default)]
struct Recording {
    asked: Vec<(String, String)>,
}

impl DecisionProvider for Recording {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.asked.push((
            request.deciding_player_id().to_string(),
            request.player_id.clone(),
        ));
        EmeritusDecisionProvider.choose(state, request)
    }
}

fn next_turn(engine: &mut GameEngine) -> String {
    engine
        .pass_to_next_turn(&mut EmeritusDecisionProvider)
        .unwrap();
    engine.state.players[engine.state.active_player].id.clone()
}

fn decider(engine: &GameEngine, player_id: &str) -> String {
    engine.state.deciding_player_id(player_id).to_string()
}

#[test]
fn the_control_waits_for_the_turn_actually_taken_and_ends_with_it() {
    let rule = &parsed_rules("Quiet Hand", "Sorcery", MINDSLAVER)[0];
    let mut engine = test_engine(2);
    resolve(
        &mut engine,
        "player-0",
        rule,
        Some("player-1"),
        &mut EmeritusDecisionProvider,
    );
    // Not before the turn begins (CR 724.1).
    assert_eq!(decider(&engine, "player-1"), "player-1");
    // CR 724.1b: a skipped turn makes the effect wait.
    engine.state.rule_modifiers.push(json!({
        "kind": "skippedTurnPart", "playerId": "player-1", "part": "turn", "remaining": 1,
    }));
    assert_eq!(next_turn(&mut engine), "player-0");
    assert_eq!(decider(&engine, "player-1"), "player-1");
    assert_eq!(next_turn(&mut engine), "player-1");
    assert_eq!(decider(&engine, "player-1"), "player-0");
    // CR 724.8: the controller still makes their own choices, and CR 724.3:
    // the controlled player is the active player.
    assert_eq!(decider(&engine, "player-0"), "player-0");
    assert_eq!(next_turn(&mut engine), "player-0");
    assert_eq!(decider(&engine, "player-1"), "player-1");
}

#[test]
fn the_latest_control_applies_and_a_player_who_lost_controls_nobody() {
    let rule = &parsed_rules("Quiet Hand", "Sorcery", MINDSLAVER)[0];
    let mut engine = test_engine(3);
    for controller in ["player-0", "player-2"] {
        resolve(
            &mut engine,
            controller,
            rule,
            Some("player-1"),
            &mut EmeritusDecisionProvider,
        );
    }
    assert_eq!(next_turn(&mut engine), "player-1");
    // CR 724.1a.
    assert_eq!(decider(&engine, "player-1"), "player-2");
    // CR 800.4b.
    engine.state.players[2].has_lost = true;
    assert_eq!(decider(&engine, "player-1"), "player-0");
    engine.state.players[0].has_lost = true;
    assert_eq!(decider(&engine, "player-1"), "player-1");
}

#[test]
fn emrakul_gives_the_extra_turn_after_the_controlled_turn() {
    let rules = parsed_rules(
        "Quiet Titan",
        "Legendary Creature \u{2014} Eldrazi",
        EMRAKUL,
    );
    let rule = rules
        .iter()
        .find(|rule| rule["effects"].is_array())
        .expect("the cast trigger");
    let control = rule["effects"]
        .as_array()
        .and_then(|effects| {
            effects
                .iter()
                .find(|effect| effect["kind"] == "controlPlayer")
        })
        .expect("the control")
        .clone();
    let mut engine = test_engine(2);
    let stack_object = StackObject {
        id: "stack:titan".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("titan", test_definition("titan", "Creature"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine.gain_control_of_player(&control, "player-1", &stack_object);
    assert_eq!(next_turn(&mut engine), "player-1");
    assert_eq!(decider(&engine, "player-1"), "player-0");
    // The extra turn is the player's own.
    assert_eq!(next_turn(&mut engine), "player-1");
    assert_eq!(decider(&engine, "player-1"), "player-1");
    assert_eq!(next_turn(&mut engine), "player-0");
}

#[test]
fn a_combat_phase_control_lasts_that_combat_only() {
    let mut engine = test_engine(2);
    let stack_object = StackObject {
        id: "stack:puppets".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("puppets", test_definition("puppets", "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let rule = &parsed_rules(
        "Quiet Puppets",
        "Sorcery",
        "You control target player during their next combat phase.",
    )[0];
    engine.gain_control_of_player(&rule["effects"][0], "player-1", &stack_object);
    // Another player's combat phase is not theirs.
    engine.state.step = GameStep::BeginningOfCombat;
    engine.update_controlled_combat_phase();
    assert_eq!(decider(&engine, "player-1"), "player-1");
    engine.state.active_player = 1;
    for (step, expected) in [
        (GameStep::PrecombatMain, "player-1"),
        (GameStep::BeginningOfCombat, "player-0"),
        (GameStep::DeclareAttackers, "player-0"),
        (GameStep::CombatDamage, "player-0"),
        (GameStep::PostcombatMain, "player-1"),
        (GameStep::BeginningOfCombat, "player-1"),
    ] {
        engine.state.step = step.clone();
        engine.update_controlled_combat_phase();
        assert_eq!(decider(&engine, "player-1"), expected, "{step:?}");
    }
}

#[test]
fn players_controlling_each_other_each_decide_for_the_other() {
    let mut engine = test_engine(3);
    let record = |controller: &str, player: &str| {
        deepdeck_engine_state::player_control_record(controller, player, "nextTurn", false, 1)
    };
    engine.state.rule_modifiers = vec![
        record("player-0", "player-1"),
        record("player-1", "player-2"),
    ];
    // Whoever decides for player 1 decides what player 1 decides for player 2.
    assert_eq!(decider(&engine, "player-2"), "player-0");
    engine
        .state
        .rule_modifiers
        .push(record("player-1", "player-0"));
    assert_eq!(decider(&engine, "player-0"), "player-1");
    assert_eq!(decider(&engine, "player-1"), "player-0");
}

const TUTOR: &str =
    "Search your library for a creature card, reveal it, put it into your hand, then shuffle.";

/// Player 0 has an Opposition Agent; both libraries hold one creature card.
fn agent_engine() -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("agent", "Creature \u{2014} Human Rogue");
    definition.rules = parsed_rules(
        "Opposition Agent",
        "Creature \u{2014} Human Rogue",
        OPPOSITION_AGENT,
    );
    engine.state.players[0].battlefield = vec![test_instance("agent", definition, "player-0")];
    for index in 0..2 {
        let owner = format!("player-{index}");
        engine.state.players[index].hand.clear();
        engine.state.players[index].library = vec![
            test_instance(
                &format!("bear-{index}"),
                test_definition("bear", "Creature \u{2014} Bear"),
                &owner,
            ),
            test_instance(
                &format!("swamp-{index}"),
                test_definition("swamp", "Basic Land \u{2014} Swamp"),
                &owner,
            ),
        ];
    }
    engine.admit_explicit_test_fixture_objects();
    engine
}

#[test]
fn opposition_agent_searches_for_the_opponent_and_keeps_what_is_found() {
    let rule = &parsed_rules("Quiet Hand", "Sorcery", TUTOR)[0];
    let mut engine = agent_engine();
    let mut provider = Recording::default();
    resolve(&mut engine, "player-1", rule, None, &mut provider);
    assert!(
        provider
            .asked
            .contains(&("player-0".to_string(), "player-1".to_string())),
        "{:?}",
        provider.asked
    );
    let opponent = &engine.state.players[1];
    assert!(opponent.hand.is_empty(), "the found card is out of reach");
    assert_eq!(opponent.exile.len(), 1);
    assert_eq!(opponent.exile[0].instance_id, "bear-1");
    assert_eq!(opponent.library.len(), 1);
    let permission = engine
        .state
        .permissions
        .iter()
        .find(|permission| permission["cardInstanceId"] == "bear-1")
        .expect("the Agent's controller may play the card");
    assert_eq!(permission["playerId"], "player-0");
    assert_eq!(permission["spendManaAsThough"]["asThough"], "anyColor");
    // CR 724.2: the control lasted for the search only.
    assert_eq!(decider(&engine, "player-1"), "player-1");
}

#[test]
fn opposition_agent_leaves_its_controllers_own_search_alone() {
    let rule = &parsed_rules("Quiet Hand", "Sorcery", TUTOR)[0];
    let mut engine = agent_engine();
    let mut provider = Recording::default();
    resolve(&mut engine, "player-0", rule, None, &mut provider);
    assert!(
        provider
            .asked
            .iter()
            .all(|(decider, player)| decider == player)
    );
    assert_eq!(engine.state.players[0].hand.len(), 1);
    assert!(engine.state.players[0].exile.is_empty());
}
