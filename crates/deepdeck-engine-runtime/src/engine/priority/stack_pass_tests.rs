//! Passing until the stack has resolved gives the state, and the events, of
//! passing on each object in turn, and gives the decision back as soon as
//! something is not what the player passed on.

use super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

const NOMADS: &str = "player-0:Nomads en-Kor:1";
const TARGET: &str = "player-0:Seer:2";
const ACERERAK: &str = "player-0:Acererak the Archlich:1";
const SHOCK: &str = "player-1:Shock:7";

fn compiled(
    name: &str,
    type_line: &str,
    mana: &str,
    text: &str,
    pt: Option<&str>,
) -> CardDefinition {
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: pt.map(|value| value.split('/').next().unwrap().to_string()),
        toughness: pt.map(|value| value.split('/').nth(1).unwrap().to_string()),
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

fn board(library: usize) -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); if n == 0 { library } else { 20 }],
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
    engine
}

/// Nomads en-Kor beside a creature with `text`, a "becomes the target"
/// trigger; player 1 has a Mountain and a Shock.
fn targeted_board(library: usize, text: &str) -> GameEngine {
    let mut engine = board(library);
    let nomads = compiled(
        "Nomads en-Kor",
        "Creature — Kor Nomad Soldier",
        "{W}",
        "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.",
        Some("1/1"),
    );
    let seer = compiled(
        "Seer",
        "Creature — Human Wizard",
        "{1}{U}",
        text,
        Some("1/1"),
    );
    let mountain = compiled(
        "Mountain",
        "Basic Land — Mountain",
        "",
        "({T}: Add {R}.)",
        None,
    );
    let shock = compiled(
        "Shock",
        "Instant",
        "{R}",
        "Shock deals 2 damage to any target.",
        None,
    );
    engine.state.players[0].battlefield = vec![
        card_instance("player-0", &nomads, 1),
        card_instance("player-0", &seer, 2),
    ];
    engine.state.players[1].battlefield = vec![card_instance("player-1", &mountain, 6)];
    engine.state.players[1].hand = vec![card_instance("player-1", &shock, 7)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Aluren in play and Acererak in hand: each free cast returns it and
/// ventures.
fn aluren_board() -> GameEngine {
    let mut engine = board(60);
    let aluren = compiled(
        "Aluren",
        "Enchantment",
        "{2}{G}{G}",
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        None,
    );
    let acererak = compiled(
        "Acererak the Archlich",
        "Legendary Creature — Zombie Wizard",
        "{2}{B}",
        "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature of their choice.",
        Some("5/5"),
    );
    engine.state.players[0].battlefield = vec![card_instance("player-0", &aluren, 2)];
    engine.state.players[0].hand = vec![card_instance("player-0", &acererak, 1)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

struct Player {
    source: &'static str,
    /// Actions player 0 takes, each as soon as it can.
    actions: usize,
    taken: usize,
    /// Whether it passes once for the whole stack.
    together: bool,
    /// Player 1 plays its Shock on the targeted creature with this many
    /// objects left.
    answers_at: Option<usize>,
    asked: usize,
    /// The size of the stack each time it passed for all of it.
    stood_at: Vec<usize>,
}

impl Player {
    fn new(source: &'static str, actions: usize, together: bool) -> Self {
        Self {
            source,
            actions,
            taken: 0,
            together,
            answers_at: None,
            asked: 0,
            stood_at: Vec::new(),
        }
    }
}

impl DecisionProvider for Player {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if request.kind != DecisionKind::Priority {
            // The way through the mine: a Goblin, then the drain.
            let named = |name: &str| find(&|option| option.label.contains(name));
            return Ok(["Lost Mine", "Goblin Lair", "Dark Pool"]
                .iter()
                .find_map(|name| named(name))
                .unwrap_or(0));
        }
        let pass = find(&|option| option.kind == ActionKind::PassPriority).unwrap();
        assert!(!super::stack_pass::is_standing_pass(&request.options[pass]));
        if request.player_id == "player-1" {
            if self
                .answers_at
                .is_some_and(|left| state.stack.len() <= left)
                && let Some(index) = find(&|option| {
                    option.card_instance_id.as_deref() == Some(SHOCK)
                        && serde_json::to_string(&option.targets)
                            .unwrap()
                            .contains(TARGET)
                })
            {
                return Ok(index);
            }
            return Ok(pass);
        }
        self.asked += 1;
        if self.taken < self.actions
            && let Some(index) = find(&|option| {
                option.card_instance_id.as_deref() == Some(self.source)
                    && (self.source != NOMADS
                        || serde_json::to_string(&option.targets)
                            .unwrap()
                            .contains(TARGET))
            })
        {
            self.taken += 1;
            return Ok(index);
        }
        if self.together
            && let Some(index) = find(&super::stack_pass::is_standing_pass)
        {
            self.stood_at.push(state.stack.len());
            return Ok(index);
        }
        Ok(pass)
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some(DecisionChoice::NumberSelection { maximum, .. }) = &request.choice else {
            return Err(EngineError::new("not a number decision"));
        };
        Ok(*maximum)
    }
}

fn together(engine: &GameEngine) -> Vec<Value> {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "stackResolvedTogether")
        .map(|event| event.detail.clone())
        .collect()
}

/// The state, and every event but the ones that tell of the batch.
fn outcome(engine: &GameEngine) -> (Value, Vec<Value>) {
    let mut state = serde_json::to_value(&engine.state).unwrap();
    state.as_object_mut().unwrap().remove("events");
    let events = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind != "stackResolvedTogether")
        .map(|event| {
            json!([
                event.kind,
                event.player_id,
                event.card_instance_id,
                event.detail
            ])
        })
        .collect();
    (state, events)
}

/// Plays the same actions both ways, and returns the batch's engine and player.
fn both_ways(
    board: impl Fn() -> GameEngine,
    player: impl Fn(bool) -> Player,
) -> (GameEngine, Player, Player) {
    let (mut manual, mut by_hand) = (board(), player(false));
    manual.run_priority_window(&mut by_hand).unwrap();
    let (mut batch, mut at_once) = (board(), player(true));
    batch.run_priority_window(&mut at_once).unwrap();
    assert!(together(&manual).is_empty());
    let (one, other) = (outcome(&manual), outcome(&batch));
    assert_eq!(one.0, other.0);
    assert_eq!(one.1, other.1);
    (batch, at_once, by_hand)
}

const MILL: &str =
    "Whenever this creature becomes the target of a spell or ability, mill three cards.";
const DRAW: &str = "Whenever this creature becomes the target of a spell or ability, draw a card.";

#[test]
fn a_pile_resolves_on_one_answer_with_the_state_of_passing_on_each_object() {
    let (engine, at_once, by_hand) = both_ways(
        || targeted_board(60, MILL),
        |together| Player::new(NOMADS, 12, together),
    );
    assert_eq!(engine.state.players[0].library.len(), 24);
    let told = together(&engine);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["objects"], 24);
    assert_eq!(told[0]["kinds"][0]["count"], 12);
    assert_eq!(at_once.stood_at, [24]);
    // One answer for the pile; by hand, one per object.
    assert!(at_once.asked + 20 <= by_hand.asked);
}

#[test]
fn each_draw_is_a_real_one_and_an_empty_library_ends_the_game() {
    let (engine, ..) = both_ways(
        || targeted_board(20, DRAW),
        |together| Player::new(NOMADS, 5, together),
    );
    assert_eq!(engine.state.players[0].hand.len(), 5);
    assert!(engine.state.outcome.is_none());

    let (engine, ..) = both_ways(
        || targeted_board(3, DRAW),
        |together| Player::new(NOMADS, 8, together),
    );
    assert!(engine.state.outcome.is_some());
    // The fourth draw finds no card: the rest never resolves.
    assert!(!engine.state.stack.is_empty());
}

#[test]
fn an_opponent_answers_where_it_chooses_and_the_player_is_asked_again() {
    let (engine, at_once, _) = both_ways(
        || targeted_board(60, MILL),
        |together| Player {
            answers_at: Some(10),
            ..Player::new(NOMADS, 12, together)
        },
    );
    // The Shock and the trigger of its target were new; the pile below them
    // still resolved, its activations without a target.
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == TARGET)
    );
    assert_eq!(at_once.stood_at, [24, 12]);
    assert_eq!(together(&engine).len(), 2);
}

#[test]
fn a_trigger_it_has_not_passed_on_gives_the_decision_back() {
    let watched = || {
        let mut engine = targeted_board(60, DRAW);
        let watcher = compiled(
            "Watcher",
            "Enchantment",
            "{1}{W}",
            "Whenever you draw a card, you gain 1 life.",
            None,
        );
        engine.state.players[0]
            .battlefield
            .push(card_instance("player-0", &watcher, 9));
        engine.admit_explicit_test_fixture_objects().unwrap();
        engine
    };
    let (engine, at_once, _) = both_ways(watched, |together| Player::new(NOMADS, 6, together));
    assert_eq!(engine.state.players[0].life, 26);
    // Asked again at the first life trigger; passed on, it is known.
    assert_eq!(at_once.stood_at.len(), 2, "{:?}", at_once.stood_at);
}

#[test]
fn a_pile_of_ventures_resolves_room_by_room() {
    let (engine, at_once, by_hand) =
        both_ways(aluren_board, |together| Player::new(ACERERAK, 1, together));
    assert!(engine.state.stack.is_empty());
    assert!(at_once.asked <= by_hand.asked);

    // Forty free casts, each made before the last one's trigger resolves
    // whenever Acererak is in hand: ten dungeons.
    let (engine, at_once, by_hand) =
        both_ways(aluren_board, |together| Player::new(ACERERAK, 40, together));
    assert!(engine.state.players[1].life < 20);
    assert!(
        at_once.stood_at.iter().any(|&objects| objects >= 30),
        "{:?}",
        at_once.stood_at
    );
    assert!(at_once.asked + 30 <= by_hand.asked);
}

#[test]
fn a_single_object_has_no_such_option() {
    let (engine, at_once, _) = both_ways(
        || targeted_board(60, "Vigilance"),
        |together| Player::new(NOMADS, 1, together),
    );
    assert!(at_once.stood_at.is_empty() && together(&engine).is_empty());
}

/// Prints how long a pile takes both ways. Runs only with
/// `DEEPDECK_PERF_BENCH=1`.
#[test]
fn stack_pass_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    for objects in [50, 100, 200, 400] {
        for together in [false, true] {
            let mut engine = targeted_board(2000, DRAW);
            let source = engine.state.players[0].battlefield[1].clone();
            let rule = source.definition.rules[0].clone();
            engine.state.stack = (0..objects)
                .map(|index| StackObject {
                    id: format!("stack:bench:{index}"),
                    controller: "player-0".to_string(),
                    card: source.clone(),
                    cant_be_countered: false,
                    exile_on_leave_stack: false,
                    ability_kind: Some("triggeredAbility".to_string()),
                    ability_rule: Some(rule.clone()),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                })
                .collect();
            let json = serde_json::to_vec(&engine.state).unwrap().len();
            let mut player = Player::new(NOMADS, 0, together);
            let started = Instant::now();
            engine.run_priority_window(&mut player).unwrap();
            println!(
                "[stack-pass-bench] objects={objects} together={together} ms={} asked={} left={} stateBytes={json}",
                started.elapsed().as_millis(),
                player.asked,
                engine.state.stack.len(),
            );
        }
    }
}
