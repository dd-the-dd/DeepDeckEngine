//! Loop-shortcut protocol (CR 732.2): an Aluren + Whitemane Lion loop that
//! mills the opponent once per iteration. The shortcut is offered after two
//! identical iterations, reaches the same state as manual play, and stops
//! at a defender's breakpoint or at any decision the loop body did not make.

use super::super::actions::full_legal_priority_computations;
use super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

const LION: &str = "player-0:Whitemane Lion:1";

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

/// What the defender has besides its library.
#[derive(Clone, Copy)]
enum Defender {
    /// Nothing: it is never asked during the loop.
    Idle,
    /// A Treasure per opposing creature entering, and a 4-mana instant it
    /// cannot cast yet. With `mountain` it can already cast Shock, so it is
    /// asked (and passes) in every iteration.
    TreasureHoarder { mountain: bool },
}

fn loop_board(defender: Defender) -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 20],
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
    let aluren = compiled(
        "Aluren",
        "Enchantment",
        "{2}{G}{G}",
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        None,
    );
    let mill = compiled(
        "Mill Engine",
        "Enchantment",
        "{2}{U}",
        "Whenever a creature you control enters, each opponent mills a card.",
        None,
    );
    let lion = compiled(
        "Whitemane Lion",
        "Creature — Cat",
        "{1}{W}",
        "Flash\nWhen this creature enters, return a creature you control to its owner's hand.",
        Some("2/2"),
    );
    engine.state.players[0].battlefield = vec![
        card_instance("player-0", &aluren, 2),
        card_instance("player-0", &mill, 3),
    ];
    engine.state.players[0].hand = vec![card_instance("player-0", &lion, 1)];
    if let Defender::TreasureHoarder { mountain } = defender {
        let tithe = compiled(
            "Treasure Tithe",
            "Enchantment",
            "{1}{R}",
            "Whenever a creature an opponent controls enters, you create a Treasure token.",
            None,
        );
        let big_bolt = compiled(
            "Big Bolt",
            "Instant",
            "{3}{R}",
            "Big Bolt deals 4 damage to any target.",
            None,
        );
        engine.state.players[1].battlefield = vec![card_instance("player-1", &tithe, 4)];
        engine.state.players[1].hand = vec![card_instance("player-1", &big_bolt, 5)];
        if mountain {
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
            engine.state.players[1]
                .battlefield
                .push(card_instance("player-1", &mountain, 6));
            engine.state.players[1]
                .hand
                .push(card_instance("player-1", &shock, 7));
        }
    }
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Player 0 casts the Lion `casts` times when asked with an empty stack (proposing a shortcut
/// of `shortcut` iterations at the first offer); player 1 always passes.
#[derive(Default)]
struct LoopScript {
    casts: usize,
    casts_made: usize,
    shortcut: Option<i32>,
    accept: Option<i32>,
    breakpoints: Vec<&'static str>,
    offers: usize,
    proposed: bool,
    /// The defender's priority options and Treasure count, per decision.
    defender_priority_options: Vec<(Vec<String>, usize)>,
    /// When the looping player named the iteration count.
    proposed_at: Option<Instant>,
}

impl DecisionProvider for LoopScript {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if let Some(DecisionChoice::OptionSelection { decision_id, .. }) = &request.choice
            && decision_id == "loopShortcutBreakpoints"
        {
            let wanted = json!(self.breakpoints);
            return Ok(
                find(&|option| option.decisions["loopShortcutBreakpoints"] == wanted)
                    .expect("every breakpoint subset is an option"),
            );
        }
        let pass = find(&|option| option.kind == ActionKind::PassPriority);
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        if request.player_id == "player-1" {
            let treasures = state.players[1]
                .battlefield
                .iter()
                .filter(|card| card.definition.name == "Treasure")
                .count();
            self.defender_priority_options.push((
                request
                    .options
                    .iter()
                    .map(|option| option.label.clone())
                    .collect(),
                treasures,
            ));
            return Ok(pass.unwrap());
        }
        if let Some(index) = find(&|option| option.kind == ActionKind::ProposeLoopShortcut) {
            self.offers += 1;
            if self.shortcut.is_some() && !self.proposed {
                self.proposed = true;
                return Ok(index);
            }
        }
        if self.casts_made < self.casts
            && state.stack.is_empty()
            && let Some(index) = find(&|option| {
                option.kind == ActionKind::CastSpell
                    && option.card_instance_id.as_deref() == Some(LION)
            })
        {
            self.casts_made += 1;
            return Ok(index);
        }
        Ok(pass.unwrap())
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some(DecisionChoice::NumberSelection {
            decision_id,
            minimum,
            maximum,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("not a number decision"));
        };
        if decision_id == "loopShortcutIterations" {
            self.proposed_at = Some(Instant::now());
        }
        Ok(match decision_id.as_str() {
            "loopShortcutIterations" => self.shortcut.unwrap_or(*minimum),
            "loopShortcutAcceptedIterations" => self.accept.unwrap_or(*maximum).min(*maximum),
            // The legacy single-action repetition prompt: allow them all.
            _ => *maximum,
        })
    }
}

fn spells_cast(engine: &GameEngine) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "spellCast")
        .count()
}

fn shortcut_summary(engine: &GameEngine) -> Value {
    engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "loopShortcutCompleted")
        .map(|event| event.detail.clone())
        .expect("the shortcut leaves one summary event")
}

/// The game state without its event history, which also holds the
/// shortcut's own negotiation and summary events.
fn state_digest(engine: &GameEngine) -> String {
    let mut state = serde_json::to_value(&engine.state).unwrap();
    state.as_object_mut().unwrap().remove("events");
    state.to_string()
}

#[test]
fn accepted_shortcut_reaches_the_state_of_the_same_manual_iterations() {
    let mut manual = loop_board(Defender::Idle);
    let mut manual_script = LoopScript {
        casts: 8,
        ..LoopScript::default()
    };
    manual.run_priority_window(&mut manual_script).unwrap();
    assert_eq!(spells_cast(&manual), 8);
    assert_eq!(manual.state.players[1].graveyard.len(), 8);
    // Offered from the third checkpoint on, after two identical iterations.
    assert_eq!(manual_script.offers, 7);

    let mut shortcut = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        ..LoopScript::default()
    };
    shortcut.run_priority_window(&mut script).unwrap();
    assert!(script.proposed);
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "completed", "{summary}");
    assert_eq!(summary["performedIterations"], 6);
    assert_eq!(
        summary["negotiation"]["responses"][0]["breakpoints"],
        json!([])
    );
    assert_eq!(spells_cast(&shortcut), 8);
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
}

#[test]
fn defender_graveyard_breakpoint_stops_after_the_first_mill() {
    let mut engine = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        breakpoints: vec!["cardToGraveyard"],
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "breakpoint", "{summary}");
    assert_eq!(summary["breakpoint"]["kind"], "cardToGraveyard");
    assert_eq!(summary["performedIterations"], 1);
    assert_eq!(spells_cast(&engine), 3);
}

#[test]
fn new_legal_action_breakpoint_gives_the_defender_priority_once_it_can_cast() {
    let mut engine = loop_board(Defender::TreasureHoarder { mountain: true });
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(10),
        breakpoints: vec!["newLegalAction"],
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "breakpoint", "{summary}");
    assert_eq!(summary["breakpoint"]["playerId"], "player-1");
    assert_eq!(summary["breakpoint"]["kind"], "newLegalAction");
    assert_eq!(summary["performedIterations"], 0, "{summary}");
    // The defender gets priority at the first decision where its third
    // Treasure (two from the manual iterations, one from the replay) makes
    // the instant castable, and never saw it before.
    let first_castable = script
        .defender_priority_options
        .iter()
        .position(|(labels, _)| labels.iter().any(|label| label.contains("Big Bolt")))
        .expect("the defender is offered the instant");
    assert_eq!(script.defender_priority_options[first_castable].1, 3);
    assert!(
        script.defender_priority_options[..first_castable]
            .iter()
            .all(|(_, treasures)| *treasures < 3)
    );
}

#[test]
fn a_decision_the_body_did_not_make_stops_the_shortcut() {
    // No breakpoint: the defender is never asked during the body, so the
    // priority decision its fourth Treasure creates is a divergence.
    let mut engine = loop_board(Defender::TreasureHoarder { mountain: false });
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(10),
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "divergence", "{summary}");
    assert!(summary["performedIterations"].as_u64().unwrap() < 10);
    let (labels, treasures) = script
        .defender_priority_options
        .first()
        .expect("the defender is asked once it can act");
    assert!(labels.iter().any(|label| label.contains("Big Bolt")));
    assert_eq!(*treasures, 4);
}

/// The small board with a drain engine instead of the mill engine: each
/// Lion entering makes the defender lose 1 life, so the loop wins the game.
fn drain_board(defender_life: i32) -> GameEngine {
    let mut engine = loop_board(Defender::Idle);
    let drain = compiled(
        "Drain Engine",
        "Enchantment",
        "{1}{B}",
        "Whenever a creature you control enters, each opponent loses 1 life.",
        None,
    );
    let looper = &mut engine.state.players[0];
    looper
        .battlefield
        .retain(|card| card.definition.name == "Aluren");
    looper
        .battlefield
        .push(card_instance("player-0", &drain, 3));
    engine.state.players[1].life = defender_life;
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn winner(engine: &GameEngine) -> Option<String> {
    engine
        .state
        .outcome
        .as_ref()
        .and_then(|outcome| outcome.winner.clone())
}

#[test]
fn a_winning_loop_ends_the_game_and_the_shortcut_at_once() {
    // The looper asks for every iteration it may; the defender is at 5
    // life, so the fifth Lion (the third replayed one) wins.
    let mut manual = drain_board(5);
    manual
        .run_priority_window(&mut LoopScript {
            casts: 5,
            ..LoopScript::default()
        })
        .unwrap();
    assert_eq!(winner(&manual).as_deref(), Some("player-0"));
    assert_eq!(spells_cast(&manual), 5);

    let mut shortcut = drain_board(5);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(MAX_LOOP_SHORTCUT_ITERATIONS),
        ..LoopScript::default()
    };
    shortcut.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "gameEnded", "{summary}");
    assert_eq!(summary["requestedIterations"], MAX_LOOP_SHORTCUT_ITERATIONS);
    // Two whole replayed iterations, then the game ends inside the third:
    // nothing runs after the game is over.
    assert_eq!(summary["performedIterations"], 2, "{summary}");
    assert_eq!(winner(&shortcut).as_deref(), Some("player-0"));
    assert_eq!(spells_cast(&shortcut), 5);
    assert_eq!(
        summary["lastEventSequence"].as_u64(),
        Some(shortcut.state.events.len() as u64 - 1),
        "the summary is the last event: {summary}"
    );
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
}

#[test]
fn a_named_count_of_repeats_is_not_cut_short_by_the_decision_budget() {
    // Seven decisions a cast (the Lion, then two passes for it and for each
    // of its two triggers): far more than the 512 of one window.
    let mut engine = drain_board(95);
    engine
        .run_priority_window(&mut LoopScript {
            casts: 95,
            ..LoopScript::default()
        })
        .unwrap();
    assert_eq!(winner(&engine).as_deref(), Some("player-0"));
    assert_eq!(spells_cast(&engine), 95);
}

fn events_of(engine: &GameEngine, kind: &str) -> usize {
    let events = engine.state.events.iter();
    events.filter(|event| event.kind == kind).count()
}

/// Casts Acererak for free whenever the stack is empty, and goes through the
/// Lost Mine by the rooms that make a Treasure and drain.
struct Venturer;

impl DecisionProvider for Venturer {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if request.kind != DecisionKind::Priority {
            return Ok(["Lost Mine", "Mine Tunnels", "Dark Pool"]
                .iter()
                .find_map(|name| find(&|option| option.label.contains(name)))
                .unwrap_or(0));
        }
        let cast = find(&|option| {
            option.kind == ActionKind::CastSpell && option.payment_sources.is_empty()
        });
        let pass = find(&|option| option.kind == ActionKind::PassPriority);
        Ok(cast
            .filter(|_| request.player_id == "player-0" && state.stack.is_empty())
            .or(pass)
            .expect("a pass"))
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some(DecisionChoice::NumberSelection {
            decision_id,
            minimum,
            maximum,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("not a number decision"));
        };
        Ok(if decision_id == "loopIterations" {
            *maximum
        } else {
            *minimum
        })
    }
}

#[test]
fn a_free_cast_is_repeated_as_often_as_named_beside_a_treasure() {
    let mut engine = loop_board(Defender::Idle);
    let acererak = compiled(
        "Acererak the Archlich",
        "Legendary Creature — Zombie Wizard",
        "{2}{B}",
        "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.",
        Some("5/5"),
    );
    let treasure = compiled(
        "Treasure",
        "Artifact — Treasure",
        "",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );
    let looper = &mut engine.state.players[0];
    looper
        .battlefield
        .retain(|card| card.definition.name == "Aluren");
    looper
        .battlefield
        .push(card_instance("player-0", &treasure, 3));
    looper.hand = vec![card_instance("player-0", &acererak, 1)];
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine.run_priority_window(&mut Venturer).unwrap();
    // The third of the four rooms drains 1: 20 life are 79 casts of seven
    // decisions, more than the 512 of one window.
    assert_eq!(winner(&engine).as_deref(), Some("player-0"));
    assert_eq!(spells_cast(&engine), 79);
    assert_eq!(events_of(&engine, "loopIterationCountChosen"), 1);
    assert_eq!(events_of(&engine, "decisionLoopTurnEndRequested"), 0);
}

#[test]
fn a_loop_whose_repeats_are_not_named_still_meets_the_decision_budget() {
    // Each Lion is paid with the two Treasures the last one made: a real
    // cost, so its player is never asked how often it repeats it.
    let mut engine = drain_board(95);
    let plains = compiled("Plains", "Basic Land — Plains", "", "({T}: Add {W}.)", None);
    let hoard = compiled(
        "Lion Hoard",
        "Enchantment",
        "{2}{R}",
        "Whenever a creature you control enters, create two Treasure tokens.",
        None,
    );
    let looper = &mut engine.state.players[0];
    looper
        .battlefield
        .retain(|card| card.definition.name != "Aluren");
    looper.battlefield.extend([
        card_instance("player-0", &hoard, 4),
        card_instance("player-0", &plains, 5),
        card_instance("player-0", &plains, 6),
    ]);
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
        .run_priority_window(&mut LoopScript {
            casts: 95,
            ..LoopScript::default()
        })
        .unwrap();
    assert_eq!(winner(&engine), None);
    assert!((20..95).contains(&spells_cast(&engine)));
    assert_eq!(events_of(&engine, "loopIterationCountChosen"), 0);
    assert_eq!(events_of(&engine, "decisionLoopTurnEndRequested"), 1);
}

/// The small board with a life-gain engine instead of the mill engine:
/// nothing the loop does reaches the defender, so no breakpoint fires.
fn warden_board() -> GameEngine {
    let mut engine = loop_board(Defender::Idle);
    let warden = compiled(
        "Warden Engine",
        "Enchantment",
        "{W}",
        "Whenever a creature you control enters, you gain 1 life.",
        None,
    );
    let looper = &mut engine.state.players[0];
    looper
        .battlefield
        .retain(|card| card.definition.name == "Aluren");
    looper
        .battlefield
        .push(card_instance("player-0", &warden, 3));
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

#[test]
fn two_hundred_replayed_iterations_reach_the_state_of_two_hundred_manual_ones() {
    // Manually, one Lion per priority window: a single window would reach
    // its safety budget long before 202 casts.
    let mut manual = warden_board();
    for _ in 0..202 {
        manual
            .run_priority_window(&mut LoopScript {
                casts: 1,
                ..LoopScript::default()
            })
            .unwrap();
    }
    assert_eq!(spells_cast(&manual), 202);
    assert_eq!(manual.state.players[0].life, 222);

    let mut shortcut = warden_board();
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(200),
        breakpoints: LoopBreakpoint::ALL
            .iter()
            .map(|breakpoint| breakpoint.name())
            .collect(),
        ..LoopScript::default()
    };
    let computations_before = full_legal_priority_computations();
    shortcut.run_priority_window(&mut script).unwrap();
    let computations = full_legal_priority_computations() - computations_before;
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "completed", "{summary}");
    assert_eq!(summary["performedIterations"], 200);
    assert_eq!(spells_cast(&shortcut), 202);
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
    // The replay enumerates a player's legal actions only at a decision
    // whose option digest is new, never at every replayed decision. Here the
    // looper's life changes every iteration, so its unasked decisions are
    // summarised again each time (about 3 small enumerations per
    // iteration); the defender's digest repeats and is summarised once.
    let replayed_decisions = shortcut
        .state
        .events
        .iter()
        .filter(|event| event.kind == "priorityPassed")
        .count();
    assert!(
        computations < replayed_decisions,
        "{computations} full computations for {replayed_decisions} passes"
    );
}

#[test]
fn a_source_scoped_computation_is_the_full_one_filtered_to_that_source() {
    for engine in [
        combo_board(),
        loop_board(Defender::TreasureHoarder { mountain: true }),
    ] {
        for player in 0..engine.state.players.len() {
            let full = engine.try_legal_priority_actions(player).unwrap();
            let state = &engine.state.players[player];
            let sources = state
                .hand
                .iter()
                .chain(&state.battlefield)
                .chain(&state.graveyard)
                .map(|card| card.instance_id.clone())
                .collect::<BTreeSet<_>>();
            for source in sources {
                let scoped = engine
                    .legal_priority_actions_of_source(player, &source)
                    .unwrap();
                let expected = full
                    .iter()
                    .filter(|action| action.card_instance_id.as_deref() == Some(source.as_str()))
                    .cloned()
                    .collect::<Vec<_>>();
                assert_eq!(
                    serde_json::to_value(&scoped).unwrap(),
                    serde_json::to_value(&expected).unwrap(),
                    "{source}"
                );
            }
        }
    }
}

/// The Sultai Aluren board of the legal-priority benchmark (Omniscience,
/// free creatures, Force of Will, Brainstorm, a mana base) around the Lion
/// loop, which gains its controller 1 life per iteration. The defender holds
/// Shock with untapped Mountains, so it is asked (and passes) at every
/// priority decision of the body. No breakpoint fires: nothing reaches the
/// defender's graveyard, life or library.
fn combo_board() -> GameEngine {
    let mut engine = loop_board(Defender::Idle);
    let card = |name: &str, type_line: &str, mana: &str, text: &str, pt: Option<&str>| {
        compiled(name, type_line, mana, text, pt)
    };
    let tropical = card(
        "Tropical Island",
        "Land — Forest Island",
        "",
        "({T}: Add {G} or {U}.)",
        None,
    );
    let forest = card("Forest", "Basic Land — Forest", "", "({T}: Add {G}.)", None);
    let tomb = card(
        "Ancient Tomb",
        "Land",
        "",
        "{T}: Add {C}{C}. This land deals 2 damage to you.",
        None,
    );
    let petal = card(
        "Lotus Petal",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Add one mana of any color.",
        None,
    );
    let omniscience = card(
        "Omniscience",
        "Enchantment",
        "{7}{U}{U}{U}",
        "You may cast spells from your hand without paying their mana costs.",
        None,
    );
    let warden = card(
        "Warden Engine",
        "Enchantment",
        "{W}",
        "Whenever a creature you control enters, you gain 1 life.",
        None,
    );
    let atraxa = card(
        "Atraxa, Grand Unifier",
        "Legendary Creature — Phyrexian Angel",
        "{3}{G}{W}{U}{B}",
        "Flying, vigilance, deathtouch, lifelink\nWhen Atraxa enters, reveal the top ten cards of your library. For each card type, you may put a card of that type from among the revealed cards into your hand. Put the rest on the bottom of your library in a random order.",
        Some("7/7"),
    );
    let force = card(
        "Force of Will",
        "Instant",
        "{3}{U}{U}",
        "You may pay 1 life and exile a blue card from your hand rather than pay this spell's mana cost.\nCounter target spell.",
        None,
    );
    let brainstorm = card(
        "Brainstorm",
        "Instant",
        "{U}",
        "Draw three cards, then put two cards from your hand on top of your library in any order.",
        None,
    );
    let mountain = card(
        "Mountain",
        "Basic Land — Mountain",
        "",
        "({T}: Add {R}.)",
        None,
    );
    let shock = card(
        "Shock",
        "Instant",
        "{R}",
        "Shock deals 2 damage to any target.",
        None,
    );
    let mut serial = 100;
    let mut put = |definition: &CardDefinition, owner: &str| {
        serial += 1;
        card_instance(owner, definition, serial)
    };
    let looper = &mut engine.state.players[0];
    // The Mill Engine of the small board would mill the defender.
    looper
        .battlefield
        .retain(|card| card.definition.name == "Aluren");
    for definition in [
        &omniscience,
        &warden,
        &tropical,
        &tropical,
        &forest,
        &tomb,
        &petal,
    ] {
        looper.battlefield.push(put(definition, "player-0"));
    }
    for definition in [&atraxa, &force, &brainstorm, &force] {
        looper.hand.push(put(definition, "player-0"));
    }
    let defender = &mut engine.state.players[1];
    for definition in [&mountain, &mountain, &mountain] {
        defender.battlefield.push(put(definition, "player-1"));
    }
    defender.hand.push(put(&shock, "player-1"));
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Times an accepted shortcut of the Lion loop on the combo board, with
/// every breakpoint and with none. Runs only with `DEEPDECK_PERF_BENCH=1`:
/// `cargo test -p deepdeck-engine-runtime --release --lib loop_shortcut_replay_benchmark -- --nocapture`
/// (`DEEPDECK_LOOP_BENCH_ITERATIONS` sets the count, 1000 by default).
#[test]
fn loop_shortcut_replay_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    let iterations = std::env::var("DEEPDECK_LOOP_BENCH_ITERATIONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(MAX_LOOP_SHORTCUT_ITERATIONS);
    for breakpoints in [
        vec!["newLegalAction", "cardToGraveyard", "draw", "lifeChange"],
        Vec::new(),
    ] {
        let run = |iterations: i32| {
            let mut engine = combo_board();
            // The first cast leaves the opening hand, so the loop repeats
            // identically from the second one on.
            let mut script = LoopScript {
                casts: 3,
                shortcut: Some(iterations),
                breakpoints: breakpoints.clone(),
                ..LoopScript::default()
            };
            let started = Instant::now();
            engine.run_priority_window(&mut script).unwrap();
            let elapsed = started.elapsed();
            let summary = shortcut_summary(&engine);
            assert_eq!(summary["stopReason"], "completed", "{summary}");
            assert_eq!(summary["performedIterations"], iterations);
            elapsed
        };
        // One replayed iteration: the manual iterations, the negotiation and
        // the final decisions, which every run pays once.
        let fixed = run(1);
        let total = run(iterations);
        let replay = total.saturating_sub(fixed);
        println!(
            "[loop-shortcut-bench] breakpoints={breakpoints:?} iterations={iterations} totalMs={:.1} fixedMs={:.1} replayMs={:.1} perIterationMs={:.3}",
            total.as_secs_f64() * 1000.0,
            fixed.as_secs_f64() * 1000.0,
            replay.as_secs_f64() * 1000.0,
            replay.as_secs_f64() * 1000.0 / f64::from((iterations - 1).max(1)),
        );
    }
}

/// Times the winning loop from the proposal to game over: the looper asks
/// for 1000 iterations and the defender, at 20 life, dies in the
/// eighteenth replayed one. Runs only with `DEEPDECK_PERF_BENCH=1`:
/// `cargo test -p deepdeck-engine-runtime --release --lib winning_loop_shortcut_benchmark -- --nocapture`
#[test]
fn winning_loop_shortcut_benchmark() {
    if std::env::var_os("DEEPDECK_PERF_BENCH").is_none() {
        return;
    }
    let mut engine = drain_board(20);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(MAX_LOOP_SHORTCUT_ITERATIONS),
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let elapsed = script
        .proposed_at
        .expect("the shortcut is proposed")
        .elapsed();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "gameEnded", "{summary}");
    assert_eq!(winner(&engine).as_deref(), Some("player-0"));
    println!(
        "[loop-shortcut-bench] winning loop: requested={} performed={} proposalToGameOverMs={:.1}",
        summary["requestedIterations"],
        summary["performedIterations"],
        elapsed.as_secs_f64() * 1000.0,
    );
}

#[test]
fn defender_may_shorten_the_shortcut_to_nothing() {
    let mut engine = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        accept: Some(0),
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "shortened", "{summary}");
    assert_eq!(spells_cast(&engine), 2);
}

const EQUIPMENT: &str = "player-0:Swap Gear:1";
const BEARER_A: &str = "player-0:Bearer:2";
const BEARER_B: &str = "player-0:Bearer:3";

/// Player 0 has an Equip {0} Equipment and two identical creatures, so
/// moving the Equipment to the other creature is a loop of period 2
/// (A -> B -> A), never of period 1: each move targets another creature.
fn equip_board(text: &str, attached_to_a: bool) -> GameEngine {
    let mut engine = loop_board(Defender::Idle);
    let gear = compiled("Swap Gear", "Artifact — Equipment", "{1}", text, None);
    let bearer = compiled("Bearer", "Creature — Bear", "{1}{G}", "", Some("2/2"));
    let mut equipment = card_instance("player-0", &gear, 1);
    if attached_to_a {
        equipment.attached_to = Some(BEARER_A.to_string());
    }
    let looper = &mut engine.state.players[0];
    looper.battlefield = vec![
        equipment,
        card_instance("player-0", &bearer, 2),
        card_instance("player-0", &bearer, 3),
    ];
    looper.hand.clear();
    for card in &mut looper.battlefield {
        card.summoning_sick = false;
    }
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

fn equipped_creature(engine: &GameEngine) -> Option<String> {
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.instance_id == EQUIPMENT)
        .and_then(|card| card.attached_to.clone())
}

/// Player 0 moves the Equipment to the creature it is not attached to (A
/// first) `moves` times, and proposes a shortcut of `cycles` at the first
/// offer; player 1 always passes.
#[derive(Default)]
struct EquipScript {
    moves: usize,
    moves_made: usize,
    cycles: Option<i32>,
    proposed: bool,
    /// The moves made before each offer, and the offer's `loopPeriod`.
    offers: Vec<(usize, Value)>,
}

impl DecisionProvider for EquipScript {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if let Some(DecisionChoice::OptionSelection { decision_id, .. }) = &request.choice
            && decision_id == "loopShortcutBreakpoints"
        {
            return Ok(0);
        }
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        let pass = find(&|option| option.kind == ActionKind::PassPriority);
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        if request.player_id == "player-1" {
            return Ok(pass.unwrap());
        }
        if let Some(index) = find(&|option| option.kind == ActionKind::ProposeLoopShortcut) {
            self.offers.push((
                self.moves_made,
                request.options[index].decisions["loopPeriod"].clone(),
            ));
            if self.cycles.is_some() && !self.proposed {
                self.proposed = true;
                return Ok(index);
            }
        }
        let host = state.players[0]
            .battlefield
            .iter()
            .find(|card| card.instance_id == EQUIPMENT)
            .and_then(|card| card.attached_to.clone());
        let destination = if host.as_deref() == Some(BEARER_A) {
            BEARER_B
        } else {
            BEARER_A
        };
        if self.moves_made < self.moves
            && state.stack.is_empty()
            && let Some(index) = find(&|option| {
                option.decisions.get("equip") == Some(&Value::Bool(true))
                    && option.card_instance_id.as_deref() == Some(EQUIPMENT)
                    && serde_json::to_string(&option.targets)
                        .unwrap()
                        .contains(destination)
            })
        {
            self.moves_made += 1;
            return Ok(index);
        }
        Ok(pass.unwrap())
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some(DecisionChoice::NumberSelection {
            decision_id,
            minimum,
            maximum,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("not a number decision"));
        };
        Ok(match decision_id.as_str() {
            "loopShortcutIterations" => self.cycles.unwrap_or(*minimum),
            _ => *maximum,
        })
    }
}

fn equip_activations(engine: &GameEngine) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "equipAbilityPutOnStack")
        .count()
}

#[test]
fn an_equipment_moved_back_and_forth_is_a_period_two_loop_that_changes_nothing() {
    const TEXT: &str = "Equipped creature gets +1/+1.\nEquip {0}";
    let mut manual = equip_board(TEXT, true);
    let mut manual_script = EquipScript {
        moves: 10,
        ..EquipScript::default()
    };
    manual.run_priority_window(&mut manual_script).unwrap();
    assert_eq!(equipped_creature(&manual).as_deref(), Some(BEARER_A));
    // Never a period-1 loop; the period-2 cycle is offered once two whole
    // cycles (B, A, B, A) repeated, even though it changes nothing.
    assert_eq!(manual_script.offers.first(), Some(&(4, json!(2))));
    assert!(
        manual_script
            .offers
            .iter()
            .all(|(_, period)| period == &json!(2))
    );

    let mut shortcut = equip_board(TEXT, true);
    let mut script = EquipScript {
        moves: 4,
        cycles: Some(3),
        ..EquipScript::default()
    };
    shortcut.run_priority_window(&mut script).unwrap();
    assert!(script.proposed);
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "completed", "{summary}");
    assert_eq!(summary["loopPeriod"], 2, "{summary}");
    assert_eq!(summary["negotiation"]["loopPeriod"], 2, "{summary}");
    // Three cycles are six moves: ten in all, back on the first creature.
    assert_eq!(summary["performedIterations"], 3, "{summary}");
    assert_eq!(equip_activations(&shortcut), 10);
    assert_eq!(equip_activations(&manual), 10);
    assert_eq!(equipped_creature(&shortcut).as_deref(), Some(BEARER_A));
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
}

#[test]
fn a_period_two_loop_must_change_the_game_by_the_same_amounts_each_cycle() {
    // Each attachment gains 1 life. Starting unattached, the first cycle
    // (A, B) also attaches the Equipment, which the next cycle (A, B) does
    // not: the cycles differ until the third move starts the comparison.
    const TEXT: &str =
        "Whenever this Equipment becomes attached to a creature, you gain 1 life.\nEquip {0}";
    let mut manual = equip_board(TEXT, false);
    let mut manual_script = EquipScript {
        moves: 9,
        ..EquipScript::default()
    };
    manual.run_priority_window(&mut manual_script).unwrap();
    assert_eq!(manual.state.players[0].life, 29);
    assert_eq!(manual_script.offers.first(), Some(&(5, json!(2))));

    let mut shortcut = equip_board(TEXT, false);
    let mut script = EquipScript {
        moves: 5,
        cycles: Some(2),
        ..EquipScript::default()
    };
    shortcut.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "completed", "{summary}");
    assert_eq!(summary["loopPeriod"], 2, "{summary}");
    assert_eq!(summary["performedIterations"], 2, "{summary}");
    // Two cycles gain 4 life: the same 9 moves as manual play.
    assert_eq!(shortcut.state.players[0].life, 29);
    assert_eq!(equip_activations(&shortcut), 9);
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
}
