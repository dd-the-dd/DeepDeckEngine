//! Runtime proof of the vote procedure (CR 701.38) compiled from real Oracle
//! text: voters choose in turn order from the player a turn-order frame
//! names, the tally binds each option's votes, and the vote conditions and
//! counts read that tally (`choice_procedures/mod.rs`).
use super::*;

/// Answers each decision with the next scripted option index and records
/// the players asked, in order.
struct ScriptedVotes {
    choices: Vec<usize>,
    players: Vec<String>,
}

impl ScriptedVotes {
    fn new(choices: &[usize]) -> Self {
        Self {
            choices: choices.to_vec(),
            players: Vec::new(),
        }
    }
}

impl DecisionProvider for ScriptedVotes {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let index = self.players.len();
        self.players.push(request.player_id.clone());
        let choice = self.choices.get(index).copied().unwrap_or(0);
        Ok(choice.min(request.options.len().saturating_sub(1)))
    }
}

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{1}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

/// Three players; `active` is the active player's seat.
fn position(active: usize) -> (GameEngine, StackObject) {
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..3)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        5,
    )
    .unwrap();
    engine.state.active_player = active;
    let card = card_instance("player-0", &definition("vote-source", "Sorcery"), 9999);
    let stack = StackObject {
        id: "vote".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spell".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    (engine, stack)
}

fn compile(name: &str, oracle_text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[0].rule.clone().expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn run(
    engine: &mut GameEngine,
    stack: &StackObject,
    rule: &Value,
    provider: &mut ScriptedVotes,
) -> BTreeMap<String, RuntimeBinding> {
    let mut bindings = BTreeMap::new();
    engine
        .execute_effects(
            &rule["effects"],
            stack,
            &mut bindings,
            &mut BTreeMap::new(),
            provider,
        )
        .expect("the program resolves");
    bindings
}

fn votes(bindings: &BTreeMap<String, RuntimeBinding>, option: &str) -> i32 {
    match bindings.get(&format!("choiceProcedure:vote:option:{option}")) {
        Some(RuntimeBinding::Integer(votes)) => *votes,
        other => panic!("{option} has no tally: {other:?}"),
    }
}

const TYRANTS_CHOICE: &str = "Will of the council — Starting with you, each player votes for death or torture. If death gets more votes, each opponent sacrifices a creature of their choice. If torture gets more votes or the vote is tied, each opponent loses 4 life.";

#[test]
fn voting_starts_with_the_controller_and_proceeds_in_turn_order() {
    let rule = compile("Tyrant's Choice", TYRANTS_CHOICE);
    // Player 1 is active; `Starting with you` still asks player 0 first.
    let (mut engine, stack) = position(1);
    let mut provider = ScriptedVotes::new(&[1, 1, 0]);
    let bindings = run(&mut engine, &stack, &rule, &mut provider);
    assert_eq!(provider.players, ["player-0", "player-1", "player-2"]);
    assert_eq!(votes(&bindings, "torture"), 2);
    assert_eq!(votes(&bindings, "death"), 1);
    // Torture got more votes: each opponent loses 4 life.
    assert_eq!(engine.state.players[0].life, 20);
    assert_eq!(engine.state.players[1].life, 16);
    assert_eq!(engine.state.players[2].life, 16);
    let cast = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "voteCast")
        .count();
    assert_eq!(cast, 3);
}

#[test]
fn a_majority_branch_excludes_the_other_and_a_tie_takes_the_tied_branch() {
    let rule = compile("Tyrant's Choice", TYRANTS_CHOICE);
    // Death wins: no opponent controls a creature, so nothing happens and
    // the torture branch does not run.
    let (mut engine, stack) = position(0);
    run(
        &mut engine,
        &stack,
        &rule,
        &mut ScriptedVotes::new(&[0, 0, 1]),
    );
    assert_eq!(engine.state.players[1].life, 20);
    // Two players and a tie (CR 701.38a): `or the vote is tied` runs.
    let rule = compile(
        "Tied Council",
        "Starting with you, each opponent votes for death or torture. If death gets more votes, you draw a card. If torture gets more votes or the vote is tied, each opponent loses 4 life.",
    );
    let (mut engine, stack) = position(0);
    let bindings = run(&mut engine, &stack, &rule, &mut ScriptedVotes::new(&[0, 1]));
    assert_eq!(votes(&bindings, "death"), 1);
    assert_eq!(votes(&bindings, "torture"), 1);
    assert_eq!(engine.state.players[1].life, 16);
}

#[test]
fn tallies_scale_later_instructions() {
    let rule = compile(
        "Ballot of Embers",
        "Each opponent votes for fire, ice, or stone. You gain 2 life for each ice vote. If stone gets the most votes or is tied for the most votes, draw a card.",
    );
    let (mut engine, stack) = position(0);
    engine.state.players[0].hand.clear();
    let mut provider = ScriptedVotes::new(&[1, 1]);
    run(&mut engine, &stack, &rule, &mut provider);
    // Only the opponents vote.
    assert_eq!(provider.players, ["player-1", "player-2"]);
    assert_eq!(engine.state.players[0].life, 24);
    assert!(engine.state.players[0].hand.is_empty());
}

#[test]
fn a_secret_vote_is_revealed_only_after_every_vote_is_cast() {
    let rule = compile(
        "Hushed Tribunal",
        "Each player secretly votes for mercy or justice, then those votes are revealed. If the vote is tied, each player gains 3 life. If justice gets more votes, each opponent loses 2 life.",
    );
    let (mut engine, stack) = position(0);
    let before = engine.state.events.len();
    run(
        &mut engine,
        &stack,
        &rule,
        &mut ScriptedVotes::new(&[1, 1, 0]),
    );
    let cast = engine.state.events[before..]
        .iter()
        .filter(|event| event.kind == "voteCast")
        .count();
    assert_eq!(cast, 3);
    assert_eq!(engine.state.players[1].life, 18);
    assert_eq!(engine.state.players[0].life, 20);
}

#[test]
fn a_tally_reader_without_its_vote_is_unresolved_not_zero() {
    let (engine, stack) = position(0);
    let reader = json!({
        "kind": "voteTally", "binding": "choiceProcedure:vote", "option": "death",
    });
    assert!(numeric_expression_supported(&reader));
    assert_eq!(
        engine.runtime_numeric_expression(&reader, &stack, &BTreeMap::new(), &BTreeMap::new()),
        None
    );
    // A vote needs two distinct options.
    assert!(!effect_supported(&json!({
        "kind": "vote", "voters": { "kind": "eachPlayer" },
        "options": ["death", "death"], "bind": "choiceProcedure:vote",
    })));
}
