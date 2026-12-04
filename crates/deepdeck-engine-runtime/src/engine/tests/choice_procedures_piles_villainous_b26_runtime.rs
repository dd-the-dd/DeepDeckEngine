//! Runtime proof of the pile and villainous-choice procedures compiled from
//! Oracle text, and of the vote domain beyond named options
//! (`choice_procedures/{piles,villainous,mod}.rs`). Every assertion holds for
//! any answer a decision provider may give, so the proofs check the
//! procedure's rules (who is asked, what moves where, what is announced)
//! and never one scripted answer.
use super::*;

/// Answers the first option of every decision, except that a decision whose
/// options contain `prefer` takes that option. Records who was asked.
struct Preferring {
    prefer: Option<&'static str>,
    players: Vec<String>,
    option_counts: Vec<usize>,
}

impl Preferring {
    fn new(prefer: Option<&'static str>) -> Self {
        Self {
            prefer,
            players: Vec::new(),
            option_counts: Vec::new(),
        }
    }
}

impl DecisionProvider for Preferring {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.players.push(request.player_id.clone());
        self.option_counts.push(request.options.len());
        let preferred = self.prefer.and_then(|wanted| {
            request
                .options
                .iter()
                .position(|option| option.id.contains(wanted) || option.label.contains(wanted))
        });
        Ok(preferred.unwrap_or(0))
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

/// `players` players, each with twelve library cards and `hand` cards in hand.
fn position(players: usize, hand: usize) -> (GameEngine, StackObject) {
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..players)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant"); 12 + hand],
                })
                .collect(),
            opening_hand_size: hand,
            starting_player: 0,
        },
        5,
    )
    .unwrap();
    engine.state.active_player = 0;
    let card = card_instance("player-0", &definition("pile-source", "Sorcery"), 9999);
    let stack = StackObject {
        id: "pile".to_string(),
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
    effects: &Value,
    provider: &mut Preferring,
) -> BTreeMap<String, RuntimeBinding> {
    let mut bindings = BTreeMap::new();
    engine
        .execute_effects(
            effects,
            stack,
            &mut bindings,
            &mut BTreeMap::new(),
            provider,
        )
        .expect("the program resolves");
    bindings
}

fn events(engine: &GameEngine, kind: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == kind)
        .count()
}

const FACT_OR_FICTION: &str = "Reveal the top five cards of your library. An opponent separates those cards into two piles. Put one pile into your hand and the other into your graveyard.";

#[test]
fn a_pile_separation_moves_every_revealed_card_to_exactly_one_destination() {
    for players in [2, 3] {
        let rule = compile("Fact or Fiction", FACT_OR_FICTION);
        let (mut engine, stack) = position(players, 0);
        let library = engine.state.players[0].library.len();
        let mut provider = Preferring::new(None);
        run(&mut engine, &stack, &rule["effects"], &mut provider);
        let hand = engine.state.players[0].hand.len();
        let graveyard = engine.state.players[0].graveyard.len();
        // CR 700.3: the five cards are divided between the two piles, and
        // each pile goes to its own zone; no card is lost or duplicated.
        assert_eq!(hand + graveyard, 5, "{players} players");
        assert_eq!(engine.state.players[0].library.len(), library - 5);
        assert_eq!(events(&engine, "pileChosen"), 1);
        // The separator is an opponent: some decision was asked of one.
        assert!(provider.players.iter().any(|player| player != "player-0"));
    }
}

#[test]
fn the_same_procedure_separates_cards_a_different_producer_observed() {
    // A previously unused combination: no new production code reads it.
    let rule = compile(
        "Probe Pile Combination",
        "Look at the top six cards of your library. An opponent separates those cards into two piles. Put one pile into your hand and the other into your graveyard.",
    );
    let (mut engine, stack) = position(2, 0);
    run(
        &mut engine,
        &stack,
        &rule["effects"],
        &mut Preferring::new(None),
    );
    assert_eq!(
        engine.state.players[0].hand.len() + engine.state.players[0].graveyard.len(),
        6
    );
}

#[test]
fn a_villainous_choice_is_faced_by_each_opponent_in_turn_order() {
    for players in [2, 3] {
        let rule = compile(
            "Probe Villainous Population",
            "Each opponent faces a villainous choice \u{2014} That player discards a card, or you draw a card.",
        );
        let (mut engine, stack) = position(players, 3);
        let mut provider = Preferring::new(Some("First"));
        run(&mut engine, &stack, &rule["effects"], &mut provider);
        // Every opponent faced the choice once; the controller did not.
        assert_eq!(events(&engine, "villainousChoiceFaced"), players - 1);
        let faced: Vec<&String> = provider
            .players
            .iter()
            .filter(|player| player.as_str() != "player-0")
            .collect();
        assert!(faced.len() >= players - 1, "{faced:?}");
        // The first option is the facing player's own instruction: each
        // opponent discards one card, and the controller drew nothing.
        for seat in 1..players {
            assert_eq!(engine.state.players[seat].hand.len(), 2, "seat {seat}");
        }
        assert_eq!(engine.state.players[0].hand.len(), 3);
    }
}

#[test]
fn the_second_villainous_option_runs_as_the_controllers_instruction() {
    let rule = compile(
        "Probe Villainous Population",
        "Each opponent faces a villainous choice \u{2014} That player discards a card, or you draw a card.",
    );
    let (mut engine, stack) = position(3, 3);
    run(
        &mut engine,
        &stack,
        &rule["effects"],
        &mut Preferring::new(Some("Second")),
    );
    // Each opponent chose the controller's program: no opponent discarded,
    // and the controller drew once per facing opponent.
    assert_eq!(engine.state.players[1].hand.len(), 3);
    assert_eq!(engine.state.players[2].hand.len(), 3);
    assert_eq!(engine.state.players[0].hand.len(), 5);
}

#[test]
fn a_vote_over_players_excludes_the_voter_and_announces_the_finished_vote() {
    let effects = json!([{
        "kind": "vote",
        "voters": {"kind": "eachPlayer"},
        "domain": {
            "kind": "players",
            "candidates": {"kind": "eachPlayer"},
            "excludeVoter": true
        },
        "bind": "choiceProcedure:vote"
    }]);
    let (mut engine, stack) = position(3, 0);
    let mut provider = Preferring::new(None);
    run(&mut engine, &stack, &effects, &mut provider);
    // Each of the three voters chose among the two other players.
    assert_eq!(provider.players, ["player-0", "player-1", "player-2"]);
    assert_eq!(provider.option_counts, [2, 2, 2]);
    assert_eq!(events(&engine, "voteCast"), 3);
    assert_eq!(events(&engine, "playersFinishedVoting"), 1);
}
