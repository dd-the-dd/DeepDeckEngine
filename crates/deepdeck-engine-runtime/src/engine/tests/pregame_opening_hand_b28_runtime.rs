//! Runtime proofs of the pregame opening-hand frame (CR 103.6): a revealed
//! card's `If you do` program installs delayed triggers before the first
//! turn, the game-ordinal timings wake only in the game's (or the
//! controller's) first turn, and declining the action performs nothing.
//! Each rule is parsed from its Oracle text and certified executable first.
use super::*;

fn parsed_rules(name: &str, type_line: &str, text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{text}: {:?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{text}: {rule:#}"))
        .collect()
}

/// Accepts (or declines) every pregame action offered.
struct PregameChoice {
    accept: bool,
}

impl DecisionProvider for PregameChoice {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(request
            .options
            .iter()
            .position(|option| {
                ["performOpeningHandAction", "beginOnBattlefield"]
                    .iter()
                    .any(|key| option.decisions.get(*key) == Some(&Value::Bool(self.accept)))
            })
            .unwrap_or(0))
    }
}

/// A two-player game whose `owner` holds the card in its opening hand.
fn game_with_opening_card(name: &str, type_line: &str, text: &str, owner: &str) -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition(name, type_line);
    definition.rules = parsed_rules(name, type_line, text);
    let owner_index = engine.player_index(owner).expect("owner exists");
    // The opening hand is exactly the card under test: `test_engine` dealt
    // seven fillers, which would hide the hand counts the proofs read.
    for player in &mut engine.state.players {
        player.hand.clear();
    }
    engine.state.players[owner_index].hand = vec![test_instance("opening-card", definition, owner)];
    let filler = test_definition("library-filler", "Basic Land - Forest");
    for player_index in 0..2 {
        let player_id = engine.state.players[player_index].id.clone();
        engine.state.players[player_index].library = (0..10)
            .map(|index| {
                test_instance(
                    &format!("{player_id}-library-{index}"),
                    filler.clone(),
                    &player_id,
                )
            })
            .collect();
    }
    // The hands and libraries replaced above are new object incarnations.
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Begins turn `turn_number` for `player_index` as the turn structure does
/// (CR 500.1): the turn-start record the game-ordinal matcher counts.
fn begin_turn(engine: &mut GameEngine, turn_number: u32, player_index: usize) {
    engine.state.turn_number = turn_number;
    engine.state.active_player = player_index;
    let player_id = engine.state.players[player_index].id.clone();
    engine.record_event("turnStarted", Some(player_id), None, json!({}));
}

fn resolve_stack(engine: &mut GameEngine) {
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("trigger resolves");
    }
}

fn delayed_step_triggers(engine: &GameEngine) -> usize {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("delayedStepTrigger"))
        .count()
}

const SPIRES: &str = "You may reveal this card from your opening hand. If you do, at the beginning of the first upkeep, each opponent mills seven cards.";
const TANGLE: &str = "You may reveal this card from your opening hand. If you do, at the beginning of your first main phase of the game, add {G}.";

#[test]
fn the_first_upkeep_is_the_games_first_upkeep_whoever_starts() {
    // The revealing player is not the starting player: the first upkeep
    // is the opponent's.
    let mut engine = game_with_opening_card(
        "Chancellor of the Spires",
        "Creature - Phyrexian Sphinx",
        SPIRES,
        "player-1",
    );
    engine
        .run_pregame_actions(&mut PregameChoice { accept: true })
        .expect("pregame actions run");
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "openingHandCardRevealed")
    );
    assert_eq!(
        engine.state.players[1].hand.len(),
        1,
        "a revealed card stays in hand"
    );
    assert_eq!(delayed_step_triggers(&engine), 1);

    begin_turn(&mut engine, 1, 0);
    engine.fire_delayed_step_triggers("upkeep");
    assert_eq!(engine.state.stack.len(), 1);
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[0].graveyard.len(), 7);
    assert_eq!(
        engine.state.players[1].graveyard.len(),
        0,
        "only opponents mill"
    );

    // The revealing player's own first upkeep is not `the first upkeep`.
    begin_turn(&mut engine, 2, 1);
    engine.fire_delayed_step_triggers("upkeep");
    assert!(engine.state.stack.is_empty());
    assert_eq!(engine.state.players[0].graveyard.len(), 7, "mills once");
}

#[test]
fn a_first_upkeep_trigger_never_wakes_after_the_first_turn() {
    let mut engine = game_with_opening_card(
        "Chancellor of the Spires",
        "Creature - Phyrexian Sphinx",
        SPIRES,
        "player-1",
    );
    engine
        .run_pregame_actions(&mut PregameChoice { accept: true })
        .expect("pregame actions run");
    // The game's first turn passes without an upkeep observed (skipped);
    // a later upkeep is not the first one.
    begin_turn(&mut engine, 1, 0);
    begin_turn(&mut engine, 2, 1);
    engine.fire_delayed_step_triggers("upkeep");
    assert!(engine.state.stack.is_empty());
}

#[test]
fn your_first_main_phase_of_the_game_is_the_controllers_first_turn_only() {
    let mut engine = game_with_opening_card(
        "Chancellor of the Tangle",
        "Creature - Phyrexian Beast",
        TANGLE,
        "player-1",
    );
    engine
        .run_pregame_actions(&mut PregameChoice { accept: true })
        .expect("pregame actions run");

    // The opponent's first turn: not the controller's main phase.
    begin_turn(&mut engine, 1, 0);
    engine.fire_delayed_step_triggers("precombatMain");
    assert!(engine.state.stack.is_empty());

    // The controller's first turn: its first main phase adds {G}.
    begin_turn(&mut engine, 2, 1);
    engine.fire_delayed_step_triggers("postcombatMain");
    assert!(
        engine.state.stack.is_empty(),
        "the postcombat main phase is not the first main phase"
    );
    engine.fire_delayed_step_triggers("precombatMain");
    assert_eq!(engine.state.stack.len(), 1);
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[1].mana_pool.len(), 1);

    // The controller's second turn adds nothing.
    engine.state.players[1].mana_pool.clear();
    begin_turn(&mut engine, 3, 0);
    begin_turn(&mut engine, 4, 1);
    engine.fire_delayed_step_triggers("precombatMain");
    assert!(engine.state.stack.is_empty());
    assert!(engine.state.players[1].mana_pool.is_empty());
}

#[test]
fn declining_the_pregame_reveal_does_nothing() {
    let mut engine = game_with_opening_card(
        "Chancellor of the Spires",
        "Creature - Phyrexian Sphinx",
        SPIRES,
        "player-1",
    );
    engine
        .run_pregame_actions(&mut PregameChoice { accept: false })
        .expect("pregame actions run");
    assert_eq!(delayed_step_triggers(&engine), 0);
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "openingHandCardRevealed")
    );
    begin_turn(&mut engine, 1, 0);
    engine.fire_delayed_step_triggers("upkeep");
    assert!(engine.state.stack.is_empty());
    assert!(engine.state.players[0].graveyard.is_empty());
}

#[test]
fn leyline_keeps_its_battlefield_choice_through_the_shared_pregame_pass() {
    let mut engine = game_with_opening_card(
        "Leyline of the Void",
        "Enchantment",
        "If this card is in your opening hand, you may begin the game with it on the battlefield.",
        "player-0",
    );
    engine
        .run_pregame_actions(&mut PregameChoice { accept: true })
        .expect("pregame actions run");
    assert!(engine.state.players[0].hand.is_empty());
    assert!(
        engine.state.players[0]
            .battlefield
            .iter()
            .any(|card| card.instance_id == "opening-card")
    );
    assert!(
        engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "openingHandPermanentEntered")
    );
}

#[test]
fn a_game_ordinal_spell_cast_is_an_explicit_engine_gap() {
    // `when each opponent casts their first spell of the game`: the cast
    // matcher counts a turn's spells only, so the game period is refused
    // rather than read as `their first spell each turn`.
    let event = json!({
        "kind": "spellCast",
        "where": { "kind": "spell" },
        "opponentOfSourceController": true,
        "spellCastOrdinal": 1,
        "spellCastOrdinalPeriod": "game",
    });
    let rule = json!({
        "kind": "keywordAbility",
        "source": { "kind": "self" },
        "ability": {
            "kind": "openingHandAction",
            "action": "reveal",
            "effects": [{
                "kind": "installCreatedTrigger",
                "event": event,
                "duration": { "kind": "restOfGame" },
                "oneShot": false,
                "effects": [{ "kind": "gainLife", "player": { "kind": "abilityController" }, "amount": 1 }],
            }],
        },
    });
    assert!(!rule_is_executable(&rule));
}
