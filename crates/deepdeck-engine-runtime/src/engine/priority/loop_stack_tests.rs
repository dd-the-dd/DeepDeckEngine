//! Loops of a free activation that targets a creature with a "becomes the
//! target" trigger (Nomads en-Kor + Cephalid Illusionist), in both shapes:
//! every activation resolves before the next one, or the player keeps
//! priority and piles them up on the stack.

use super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

const NOMADS: &str = "player-0:Nomads en-Kor:1";
const ILLUSIONIST: &str = "player-0:Cephalid Illusionist:2";
const BEAR: &str = "player-0:Bear:3";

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

/// Player 0 has Nomads en-Kor, Cephalid Illusionist and a third creature the
/// Nomads may also target, and `library` cards to mill. With `shock`, player
/// 1 can act, so it is asked at every priority.
fn breakfast_board(library: usize, shock: bool) -> GameEngine {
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
    let nomads = compiled(
        "Nomads en-Kor",
        "Creature — Kor Nomad Soldier",
        "{W}",
        "{0}: The next 1 damage that would be dealt to this creature this turn is dealt to target creature you control instead.",
        Some("1/1"),
    );
    let illusionist = compiled(
        "Cephalid Illusionist",
        "Creature — Octopus Wizard",
        "{1}{U}",
        "Whenever this creature becomes the target of a spell or ability, mill three cards.",
        Some("1/1"),
    );
    let bear = compiled("Bear", "Creature — Bear", "{1}{G}", "", Some("2/2"));
    engine.state.players[0].battlefield = vec![
        card_instance("player-0", &nomads, 1),
        card_instance("player-0", &illusionist, 2),
        card_instance("player-0", &bear, 3),
    ];
    if shock {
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
        engine.state.players[1].battlefield = vec![card_instance("player-1", &mountain, 6)];
        engine.state.players[1].hand = vec![card_instance("player-1", &shock, 7)];
    }
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// How player 0 plays the Nomads.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    /// Activates with an empty stack only, `activations` times.
    Resolve,
    /// Activates whenever it has priority, `activations` times.
    Pile,
}

struct Looper {
    style: Style,
    target: &'static str,
    activations: usize,
    activated: usize,
    /// The iterations asked for when a shortcut is offered.
    shortcut: Option<i32>,
    /// The answer to the legacy repetition prompt.
    repeats: i32,
    offers: Vec<Value>,
    /// Every answer player 0 gave (decisions and numbers).
    decisions: usize,
    defender_decisions: usize,
}

impl Looper {
    fn new(style: Style, target: &'static str, activations: usize, shortcut: Option<i32>) -> Self {
        Self {
            style,
            target,
            activations,
            activated: 0,
            shortcut,
            repeats: 100,
            offers: Vec::new(),
            decisions: 0,
            defender_decisions: 0,
        }
    }
}

impl DecisionProvider for Looper {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id == "player-1" {
            self.defender_decisions += 1;
        } else {
            self.decisions += 1;
        }
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        let pass = find(&|option| option.kind == ActionKind::PassPriority).unwrap();
        if request.player_id == "player-1" {
            return Ok(pass);
        }
        if let Some(index) = find(&|option| option.kind == ActionKind::ProposeLoopShortcut) {
            self.offers.push(json!(request.options[index].decisions));
            if self.shortcut.is_some() {
                return Ok(index);
            }
        }
        if self.activated < self.activations
            && (self.style == Style::Pile || state.stack.is_empty())
            && let Some(index) = find(&|option| {
                option.card_instance_id.as_deref() == Some(NOMADS)
                    && serde_json::to_string(&option.targets)
                        .unwrap()
                        .contains(self.target)
            })
        {
            self.activated += 1;
            return Ok(index);
        }
        Ok(pass)
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        if request.player_id == "player-0" {
            self.decisions += 1;
        } else {
            self.defender_decisions += 1;
        }
        let Some(DecisionChoice::NumberSelection {
            decision_id,
            maximum,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("not a number decision"));
        };
        Ok(match decision_id.as_str() {
            "loopShortcutIterations" => self.shortcut.unwrap().min(*maximum),
            "loopIterations" => self.repeats.min(*maximum),
            _ => *maximum,
        })
    }
}

fn count(engine: &GameEngine, kind: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == kind)
        .count()
}

fn summaries(engine: &GameEngine) -> Vec<Value> {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "loopShortcutCompleted")
        .map(|event| event.detail.clone())
        .collect()
}

fn digest(engine: &GameEngine) -> String {
    let mut state = serde_json::to_value(&engine.state).unwrap();
    state.as_object_mut().unwrap().remove("events");
    state.to_string()
}

fn activations(engine: &GameEngine) -> usize {
    count(engine, "activatedAbilityPutOnStack")
}

fn targeted(engine: &GameEngine, id: &str) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "permanentBecameTarget")
        .filter(|event| event.card_instance_id.as_deref() == Some(id))
        .count()
}

#[test]
fn milling_a_library_is_one_shortcut_that_stops_when_nothing_is_left_to_mill() {
    // 40 cards: the fourteenth activation mills the last one, the fifteenth
    // achieves nothing.
    let mut manual = breakfast_board(40, true);
    let mut by_hand = Looper::new(Style::Resolve, ILLUSIONIST, 15, None);
    manual.run_priority_window(&mut by_hand).unwrap();
    assert!(manual.state.players[0].library.is_empty());
    assert_eq!(by_hand.offers[0]["loopKind"], "emptyStack");
    assert_eq!(by_hand.offers[0]["maximumIterations"], 1000);
    assert_eq!(by_hand.offers[0]["loopMakesProgress"], true);

    let mut shortcut = breakfast_board(40, true);
    let mut looper = Looper::new(Style::Resolve, ILLUSIONIST, 2, Some(1000));
    shortcut.run_priority_window(&mut looper).unwrap();
    let summary = &summaries(&shortcut)[0];
    assert_eq!(summary["stopReason"], "noFurtherEffect", "{summary}");
    assert_eq!(summary["performedIterations"], 13, "{summary}");
    assert_eq!(digest(&shortcut), digest(&manual));
    // Two activations with their passes, the proposal and its count.
    assert!(looper.decisions <= 9, "{} decisions", looper.decisions);
}

#[test]
fn a_player_that_did_not_say_repeat_is_asked_in_every_iteration() {
    // Player 1 holds Shock: it may answer each of the eight activations.
    let mut engine = breakfast_board(40, true);
    let mut looper = Looper::new(Style::Resolve, BEAR, 8, None);
    engine.run_priority_window(&mut looper).unwrap();
    assert_eq!(count(&engine, "loopIterationCountChosen"), 1);
    assert_eq!(activations(&engine), 8);
    assert!(
        looper.defender_decisions >= 8,
        "asked {} times",
        looper.defender_decisions
    );
}

#[test]
fn a_new_trigger_inside_the_loop_gives_the_decision_back() {
    let mut engine = breakfast_board(40, true);
    let narcomoeba = compiled(
        "Narcomoeba",
        "Creature â€” Illusion",
        "{1}{U}",
        "Flying\nWhen this card is put into your graveyard from your library, you may put it onto the battlefield.",
        Some("1/1"),
    );
    // Milled by the fourth activation, whichever end of the zone is the top.
    let library = &mut engine.state.players[0].library;
    library[10] = card_instance("player-0", &narcomoeba, 50);
    library[29] = card_instance("player-0", &narcomoeba, 51);
    engine.admit_explicit_test_fixture_objects().unwrap();
    let mut looper = Looper::new(Style::Resolve, ILLUSIONIST, 2, Some(1000));
    engine.run_priority_window(&mut looper).unwrap();
    let summary = &summaries(&engine)[0];
    assert_eq!(summary["stopReason"], "divergence", "{summary}");
    assert_eq!(summary["performedIterations"], 1, "{summary}");
    assert_eq!(engine.state.players[0].library.len(), 28);
    // The mill put its trigger on the stack in the middle of the cycle.
    assert_eq!(count(&engine, "triggeredAbilityPutOnStack"), 5);
}

#[test]
fn piled_activations_are_one_shortcut_with_the_state_of_manual_piling() {
    let mut manual = breakfast_board(40, true);
    let mut by_hand = Looper::new(Style::Pile, ILLUSIONIST, 12, None);
    manual.run_priority_window(&mut by_hand).unwrap();
    assert_eq!(by_hand.offers[0]["loopKind"], "piling");

    let mut shortcut = breakfast_board(40, true);
    let mut looper = Looper::new(Style::Pile, ILLUSIONIST, 2, Some(10));
    shortcut.run_priority_window(&mut looper).unwrap();
    let done = summaries(&shortcut);
    // Ten more on the stack, then the 24 objects resolve in a second one.
    assert_eq!(done[0]["negotiation"]["loopKind"], "piling", "{done:?}");
    assert_eq!(done[0]["performedIterations"], 10, "{done:?}");
    assert_eq!(done[1]["negotiation"]["loopKind"], "resolving", "{done:?}");
    assert_eq!(activations(&shortcut), 12);
    assert_eq!(digest(&shortcut), digest(&manual));
    assert_eq!(shortcut.state.players[0].library.len(), 4);
    assert!(
        looper.decisions < by_hand.decisions / 2,
        "{} decisions, {} by hand",
        looper.decisions,
        by_hand.decisions
    );
}

#[test]
fn a_player_that_never_stops_activating_neither_loses_the_stack_nor_the_turn() {
    // What an agent did in a real game: activate at every priority, and
    // answer the repetition prompt with its maximum.
    let mut engine = breakfast_board(40, true);
    let mut looper = Looper::new(Style::Pile, ILLUSIONIST, usize::MAX, Some(1000));
    engine.run_priority_window(&mut looper).unwrap();
    assert!(!engine.force_end_turn);
    assert!(engine.state.stack.is_empty());
    assert!(engine.state.players[0].library.is_empty());
    assert!(looper.decisions < 100, "{} decisions", looper.decisions);
}

#[test]
fn an_action_whose_repeats_are_used_up_is_never_replaced_by_another() {
    // The player names five more repeats, then keeps choosing the same
    // action: it passes instead, so the pile resolves.
    let mut engine = breakfast_board(9, true);
    let mut looper = Looper::new(Style::Pile, ILLUSIONIST, 7, None);
    looper.repeats = 5;
    engine.run_priority_window(&mut looper).unwrap();
    assert_eq!(activations(&engine), 6);
    assert_eq!(targeted(&engine, ILLUSIONIST), 6);
    assert_eq!(targeted(&engine, NOMADS), 0);
    assert_eq!(targeted(&engine, BEAR), 0);
    assert!(engine.state.players[0].library.is_empty());
    let refused = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "decisionLoopAvoided")
        .expect("the seventh activation is refused");
    assert!(
        refused.detail["replacementActionId"]
            .as_str()
            .unwrap()
            .starts_with("pass:")
    );
}

#[test]
fn with_an_empty_stack_the_player_chooses_again_without_the_refused_action() {
    // Aimed at the Bear, each resolved activation only adds a shield.
    let mut engine = breakfast_board(9, true);
    let mut looper = Looper::new(Style::Resolve, BEAR, 4, None);
    looper.repeats = 2;
    engine.run_priority_window(&mut looper).unwrap();
    assert_eq!(activations(&engine), 3);
    assert_eq!(targeted(&engine, BEAR), 3);
    let refused = engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "decisionLoopAvoided")
        .expect("the fourth activation is refused");
    assert_eq!(refused.detail["askedAgain"], true, "{}", refused.detail);
    // Asked again, the script finds no such option and passes itself.
    assert!(!engine.force_end_turn);
}

#[test]
fn a_loop_that_only_adds_damage_shields_is_offered_as_making_no_progress() {
    let mut engine = breakfast_board(9, true);
    let mut looper = Looper::new(Style::Resolve, NOMADS, 3, None);
    engine.run_priority_window(&mut looper).unwrap();
    assert_eq!(looper.offers[0]["loopMakesProgress"], false);
    assert_eq!(looper.offers[0]["maximumIterations"], 100);
}

/// Prints decisions, events and time of each shape. Runs only with
/// `DEEPDECK_PERF_BENCH=1`.
#[test]
fn stack_loop_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    for (style, target, activations, shortcut) in [
        (Style::Resolve, ILLUSIONIST, usize::MAX, None),
        (Style::Resolve, ILLUSIONIST, 2, Some(1000)),
        (Style::Pile, ILLUSIONIST, usize::MAX, None),
        (Style::Pile, ILLUSIONIST, usize::MAX, Some(1000)),
        (Style::Pile, NOMADS, usize::MAX, Some(1000)),
    ] {
        let mut engine = breakfast_board(40, true);
        let mut looper = Looper::new(style, target, activations, shortcut);
        let started = Instant::now();
        engine.run_priority_window(&mut looper).unwrap();
        println!(
            "[stack-loop-bench] target={target} pile={} shortcut={shortcut:?} ms={} decisions={} defender={} activations={} library={} events={} turnEnded={} shortcuts={:?}",
            style == Style::Pile,
            started.elapsed().as_millis(),
            looper.decisions,
            looper.defender_decisions,
            self::activations(&engine),
            engine.state.players[0].library.len(),
            engine.state.events.len(),
            engine.force_end_turn,
            summaries(&engine)
                .iter()
                .map(|summary| format!(
                    "{} {}/{} {}",
                    summary["negotiation"]["loopKind"],
                    summary["performedIterations"],
                    summary["requestedIterations"],
                    summary["stopReason"]
                ))
                .collect::<Vec<_>>(),
        );
    }
}
