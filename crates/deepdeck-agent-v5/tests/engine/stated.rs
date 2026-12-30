//! As in a match, the Engine lists nothing: the agent opens a card with what it states of the move (its X), and the Engine
//! says what it offers then.

use crate::{Match, Printed, at, nothing, read};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_engine_runtime::engine::{
    ActionSelection, DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
    PriorityProposal, PriorityProposalRequest,
};
use deepdeck_net::{Ir, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const SHOAL: Printed = (
    "Blazing Shoal",
    "Instant — Arcane",
    "{X}{R}{R}",
    "",
    "You may exile a red card with mana value X from your hand rather than pay this spell's mana cost.\nTarget creature gets +X/+0 until end of turn.",
);
const DRAGON: Printed = ("Old Dragon", "Creature — Dragon", "{10}{R}{R}", "9/9", "");
const GOBLIN: Printed = ("Raging Goblin", "Creature — Goblin", "{R}", "1/1", "");
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");
const MOUNTAIN: Printed = (
    "Mountain",
    "Basic Land — Mountain",
    "",
    "",
    "({T}: Add {R}.)",
);

/// My seat, beside the Engine: each question goes to the agent, on its own thread.
struct Seat {
    questions: Sender<(String, Value)>,
    answers: Receiver<Value>,
    chosen: Option<String>,
}

impl Seat {
    fn answer(&self) -> Result<Value, EngineError> {
        self.answers
            .recv()
            .map_err(|_| EngineError::new("the agent stopped"))
    }
}

impl DecisionProvider for Seat {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id != "me" {
            return Ok(nothing(request));
        }
        let chosen = match self.chosen.take() {
            Some(chosen) if request.kind == DecisionKind::Priority => chosen,
            _ => {
                let question = (read(state).json(false), json!(request));
                self.questions.send(question).expect("the agent is there");
                self.answer()?["actionId"].as_str().expect("an id").into()
            }
        };
        let mut options = request.options.iter();
        options
            .position(|option| option.id == chosen)
            .ok_or_else(|| EngineError::new(format!("{chosen} is no option")))
    }

    fn proposes_priority_actions(&self, player_id: &str) -> bool {
        player_id == "me"
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        player_id == "me"
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        let mut asked = json!(request.decision);
        asked["optionsDeferred"] = json!(true);
        if let Some(card) = request.opened_card_instance_id {
            asked["openedCardInstanceId"] = json!(card);
        }
        if let Some(refusal) = request.refusal {
            asked["refusal"] = json!(refusal.name());
        }
        self.questions
            .send((read(state).json(false), asked))
            .expect("the agent is there");
        let answer = self.answer()?;
        Ok(match answer["actionId"].as_str() {
            Some(id) => {
                self.chosen = Some(id.into());
                PriorityProposal::Choose(id.into())
            }
            None => {
                let card = answer["cardInstanceId"].as_str().expect("a card").into();
                match serde_json::from_value::<ActionSelection>(answer["choices"].clone()) {
                    Ok(choices) => PriorityProposal::Narrow(card, Box::new(choices)),
                    Err(_) => PriorityProposal::Open(card),
                }
            }
        })
    }
}

/// The agent's side of the same.
struct Asks {
    questions: Receiver<(String, Value)>,
    answers: Sender<Value>,
    openings: RefCell<Openings>,
}

/// What the Engine was asked to open.
#[derive(Default)]
struct Openings {
    /// The proposals it refused in the decision being taken.
    refused: Vec<String>,
    asked: usize,
    /// Those it had refused already in the same decision.
    again: usize,
    /// The time it took to answer them all.
    took: Duration,
}

impl Asks {
    fn say(&self, answer: &Ir) {
        let answer = serde_json::from_str(&answer.json(false)).expect("plain data");
        self.answers.send(answer).expect("the Engine is there");
    }
}

impl Table for Asks {
    fn fallback(&self, decision: &Decision) -> Ir {
        decision.choose(decision.actions().first().expect("a way to make the move"))
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, proposal: &Ir) -> Ir {
        let began = Instant::now();
        self.say(proposal);
        let shown = self.questions.recv().expect("the Engine is there").1;
        let (mut openings, proposal) = (self.openings.borrow_mut(), proposal.json(false));
        openings.took += began.elapsed();
        openings.asked += 1;
        openings.again += usize::from(openings.refused.contains(&proposal));
        if shown["refusal"].is_string() {
            openings.refused.push(proposal);
        }
        read(&shown)
    }
}

/// Who won at the end of the turn, what the agent played, and the times it saw a win that the Engine did not offer.
fn played(cards: &Match, position: &Value) -> (Option<String>, Vec<String>, usize) {
    let (winner, taken, lost, _) = played_on(cards, position);
    (winner, taken, lost)
}

/// The same, and what the Engine was asked to open.
fn played_on(cards: &Match, position: &Value) -> (Option<String>, Vec<String>, usize, Openings) {
    let (questions, asked) = channel();
    let (answers, answered) = channel();
    let mut engine = cards.engine(position);
    let last = engine.state().turn_number + 1;
    let game = std::thread::spawn(move || {
        let mut seat = Seat {
            questions,
            answers: answered,
            chosen: None,
        };
        let ended = engine.run_next_turn_dyn(&mut seat, last);
        assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
        let outcome = engine.state().outcome.clone();
        outcome.and_then(|outcome| outcome.winner)
    });
    let agent = cards.agent();
    let asks = Rc::new(Asks {
        questions: asked,
        answers,
        openings: RefCell::default(),
    });
    let (mut taken, mut lost) = (vec![], 0);
    while let Ok((state, request)) = asks.questions.recv() {
        let decision = Decision::new(
            Sym::from(request["id"].as_str().expect("an id")),
            Sym::new("me"),
            read(&request),
            Ir::parse(&state).expect("plain data"),
            Some(asks.clone()),
        );
        asks.openings.borrow_mut().refused.clear();
        let answer = agent.make_decision(&decision);
        let id = answer.get("actionId").clone();
        let actions = decision.actions();
        let action = actions.iter().find(|a| Ir::from(a.id()) == id);
        taken.push(action.map_or(id.py_str(), |a| a.label().to_string()));
        let record = agent.decision_record().map(|record| record.py_str());
        lost += usize::from(record.is_some_and(|record| record.contains("illegalNumber")));
        asks.say(&answer);
    }
    let openings = asks.openings.take();
    (game.join().expect("the game ends"), taken, lost, openings)
}

const RIDERS: Printed = (
    "Forth Riders",
    "Sorcery",
    "{X}{R}{W}",
    "",
    "Create X 2/2 red Human Knight creature tokens with trample and haste.",
);
const TOMB: Printed = (
    "Old Tomb",
    "Land",
    "",
    "",
    "{T}: Add {C}{C}. Old Tomb deals 2 damage to you.",
);
const CAVERN: Printed = (
    "Cavern of Kin",
    "Land",
    "",
    "",
    "As Cavern of Kin enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type.",
);
const RANGER: Printed = (
    "Old Ranger",
    "Creature — Elf",
    "{3}{G}",
    "5/4",
    "{T}: Add {G}{G}.",
);
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "({T}: Add {W}.)");

/// Many lines begin with the same move, which the Engine refuses: no land pays its red mana.
#[test]
fn a_refused_move_is_asked_once_in_a_decision() {
    let cards = Match::new(
        &[RIDERS, TOMB, CAVERN, RANGER, PLAINS, BEAR],
        &[BEAR, MOUNTAIN],
    );
    let row = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mine = [
        "Old Tomb",
        "Old Tomb",
        "Cavern of Kin",
        "Plains",
        "Old Ranger",
        "Bear",
        "Bear",
    ];
    let position = json!({"turnNumber": 9, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 12, "battlefield": row(&mine), "library": row(&["Plains"; 6]),
         "hand": row(&["Forth Riders", "Forth Riders"])},
        {"playerId": "opponent", "life": 14, "library": row(&["Mountain"; 6])},
    ]});
    let (_, taken, _, openings) = played_on(&cards, &position);
    let Openings {
        asked, again, took, ..
    } = openings;
    println!(
        "BENCH openings: {asked} asked, {again} refused again, {took:?} in the Engine; {taken:?}"
    );
    assert_eq!(again, 0, "{asked} asked");
}

#[test]
fn a_spell_whose_x_is_the_card_exiled_for_it_wins_without_mana() {
    let cards = Match::new(&[SHOAL, DRAGON, GOBLIN, BEAR, MOUNTAIN], &[BEAR, MOUNTAIN]);
    let row = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    // the Dragon gives twelve, the Goblin one; alone, the Bear deals two
    for (life, lands, wins) in [(14, 0, true), (14, 3, true), (3, 0, true), (15, 0, false)] {
        let mut mine = row(&["Bear"]);
        mine.extend(row(&vec!["Mountain"; lands]));
        let position = json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 20, "battlefield": mine, "library": row(&["Mountain"; 6]),
             "hand": row(&["Blazing Shoal", "Old Dragon", "Raging Goblin"])},
            {"playerId": "opponent", "life": life, "library": row(&["Mountain"; 6])},
        ]});
        let (winner, taken, lost) = played(&cards, &position);
        assert_eq!(lost, 0, "life {life}, {lands} lands: {taken:#?}");
        assert_eq!(
            winner.as_deref() == Some("me"),
            wins,
            "life {life}, {lands} lands: {taken:#?}"
        );
    }
}

#[test]
fn a_full_hand_is_no_reason_to_spend_two_cards_for_nothing() {
    let cards = Match::new(&[SHOAL, DRAGON, GOBLIN, MOUNTAIN], &[BEAR, MOUNTAIN]);
    let row = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    // I have no creature: at the end of my next turn, a Dragon goes from a hand of eight
    let mut hand = vec!["Blazing Shoal"; 2];
    hand.extend(["Old Dragon"; 4]);
    hand.push("Raging Goblin");
    let position = json!({"turnNumber": 8, "activePlayerId": "opponent", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 14, "library": row(&["Mountain"; 6]), "hand": row(&hand)},
        {"playerId": "opponent", "life": 20, "battlefield": row(&["Bear", "Bear"]), "library": row(&["Mountain"; 6])},
    ]});
    let (_, taken, _) = played(&cards, &position);
    let spent = taken.iter().any(|taken| taken.contains("Blazing Shoal"));
    assert!(!spent, "{taken:#?}");
}
