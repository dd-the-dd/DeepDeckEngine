//! An action the Engine fails to carry out is refused alone: the game is as
//! it was before it, and its player chooses again without it.

use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

fn compiled(name: &str, type_line: &str, mana: &str, text: &str) -> CardDefinition {
    let size = type_line.contains("Creature").then(|| "2".to_string());
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: size.clone(),
        toughness: size,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (!mana.is_empty()).then(|| mana.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

/// Player 0's main phase with one Mountain and `hand`.
fn board(hand: &[CardDefinition]) -> GameEngine {
    let mountain = compiled("Mountain", "Basic Land — Mountain", "", "({T}: Add {R}.)");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![mountain.clone(); 20],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7,
    )
    .unwrap();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.players[0].battlefield = vec![card_instance("player-0", &mountain, 100)];
    engine.state.players[0].hand = hand
        .iter()
        .enumerate()
        .map(|(index, card)| card_instance("player-0", card, 2 + index))
        .collect();
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn creatures() -> [CardDefinition; 2] {
    ["Bear", "Wolf"].map(|name| compiled(name, &format!("Creature — {name}"), "{R}", ""))
}

/// Player 0 casts the first spell it can; its answer to a number fails.
#[derive(Default)]
struct Caster {
    /// The spells player 0 could cast each time it was asked.
    offers: Vec<Vec<String>>,
    /// The game each time, without its history.
    states: Vec<Value>,
}

impl DecisionProvider for Caster {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let casts = |option: &LegalAction| option.kind == ActionKind::CastSpell;
        if request.player_id == "player-0" {
            let spells = request.options.iter().filter(|option| casts(option));
            self.offers
                .push(spells.map(|option| option.label.clone()).collect());
            let mut state = serde_json::to_value(state).unwrap();
            state.as_object_mut().unwrap().remove("events");
            self.states.push(state);
            if let Some(index) = request.options.iter().position(casts) {
                return Ok(index);
            }
        }
        Ok(request
            .options
            .iter()
            .position(|option| option.kind == ActionKind::PassPriority)
            .unwrap())
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        Err(EngineError::new("agent clock expired for player player-0"))
    }
}

fn refusals(engine: &GameEngine) -> Vec<&GameEvent> {
    let events = engine.state.events.iter().map(|event| &**event);
    events
        .filter(|event| event.kind == "actionRefused")
        .collect()
}

fn a_failed_action_is_refused_alone(failure: InjectedFailure, reason: &str) {
    let mut engine = board(&creatures());
    let mut caster = Caster::default();
    FAILING_ACTION.set(Some(("Bear", failure)));
    let result = engine.run_priority_window(&mut caster);
    FAILING_ACTION.set(None);
    result.unwrap();

    assert!(caster.offers[0].iter().any(|label| label.contains("Bear")));
    assert!(caster.offers[1].iter().all(|label| label.contains("Wolf")));
    assert!(!caster.offers[1].is_empty());
    // Neither the card nor the mana was spent.
    assert_eq!(caster.states[0], caster.states[1]);
    let refused = refusals(&engine);
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].detail["reason"], reason);
    assert_eq!(refused[0].player_id.as_deref(), Some("player-0"));
    let names = |cards: &[CardInstance]| {
        let names = cards.iter().map(|card| card.definition.name.clone());
        names.collect::<Vec<_>>()
    };
    let player = &engine.state.players[0];
    assert_eq!(names(&player.hand), ["Bear"]);
    assert_eq!(names(&player.battlefield), ["Mountain", "Wolf"]);
    assert!(player.battlefield[0].tapped);
}

#[test]
fn an_action_that_errors_is_refused_and_its_player_asked_again() {
    a_failed_action_is_refused_alone(InjectedFailure::Error, "injected failure");
}

#[test]
fn an_action_that_panics_is_refused_and_its_player_asked_again() {
    a_failed_action_is_refused_alone(
        InjectedFailure::Panic,
        "Rust game session panicked: injected panic",
    );
}

#[test]
fn a_player_whose_actions_all_fail_passes() {
    let relics = (0..MAX_REFUSED_ACTIONS + 3)
        .map(|index| compiled(&format!("Relic {index}"), "Artifact", "{0}", ""))
        .collect::<Vec<_>>();
    let mut engine = board(&relics);
    let mut caster = Caster::default();
    FAILING_ACTION.set(Some(("Relic", InjectedFailure::Error)));
    let result = engine.run_priority_window(&mut caster);
    FAILING_ACTION.set(None);
    result.unwrap();
    assert_eq!(caster.offers.len(), MAX_REFUSED_ACTIONS);
    assert_eq!(refusals(&engine).len(), MAX_REFUSED_ACTIONS);
    assert_eq!(engine.state.players[0].hand.len(), relics.len());
}

/// A player out of time loses by it: that is not an action to refuse.
#[test]
fn a_failure_of_the_player_is_not_the_actions() {
    let mut engine = board(&creatures());
    FAILING_ACTION.set(Some(("Bear", InjectedFailure::Question)));
    let result = engine.run_priority_window(&mut Caster::default());
    FAILING_ACTION.set(None);
    assert_eq!(
        result.unwrap_err().message(),
        "agent clock expired for player player-0"
    );
    assert!(refusals(&engine).is_empty());
}
