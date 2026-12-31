//! The agent asked by the Engine itself: what it plays from a position made of printed cards, and which copy it plays it with.
//! The cards are compiled from their Oracle text, as for a match.

mod aimed;
mod amounts;
mod attack_limits;
mod blocks;
mod carpets;
mod choice_time;
mod commanders;
mod copies;
mod countered;
mod created_tokens;
mod cuts;
mod delved;
mod digs;
mod discards;
mod drained;
mod dredged;
mod elves;
mod entries;
mod entry_discards;
mod exile_costs;
mod exiled;
mod faces;
mod flashbacks;
mod given;
mod ignored;
mod kicked;
mod last_blocker;
mod legends;
mod leyline;
mod life_lost;
mod looked_at;
mod made_once;
mod may;
mod naming;
mod nomads;
mod now;
mod offers;
mod opening;
mod order;
mod other_player;
mod own_legend;
mod payments;
mod picks;
mod race_answers;
mod race_clock;
mod race_read;
mod repeats;
mod repeats_win;
mod replaced;
mod replies;
mod returned;
mod shares;
mod spell_values;
mod spent_arrivals;
mod stated;
mod storm;
mod swap_choices;
mod swap_loop;
mod taps_and_stops;
mod tolls;
mod uncounterable;
mod unless;
mod unread;
mod wide;
mod wills;
mod win_now;

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table};
use deepdeck_agent_v5::agent::tree::TURNS;
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::outside::Options;
use deepdeck_card_compiler::{
    PlayableCardInput, add_starting_loyalty_marker, compile_playable_card,
};
use deepdeck_engine_runtime::engine::{
    CardDefinition, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine, GamePosition,
    GameSetup, GameState, PlayerDeck,
};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Sym};
use deepdeck_oracle::oracle::OracleCardParseRequest;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// A card as printed: name, type line, mana cost, power and toughness or loyalty ("" for none), Oracle text.
pub type Printed = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

pub fn compiled((name, type_line, cost, size, text): Printed) -> CardDefinition {
    let (power, toughness) = size
        .split_once('/')
        .map_or((None, None), |(p, t)| (Some(p.into()), Some(t.into())));
    let mut compilation = compile_playable_card(PlayableCardInput {
        id: name.into(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power,
        toughness,
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: Some(cost.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: vec![],
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(compilation.unexecutable_rule_count, 0, "{name}");
    add_starting_loyalty_marker(&mut compilation.card.rules, type_line, Some(size));
    compilation.card
}

pub fn read<T: serde::Serialize + ?Sized>(value: &T) -> Ir {
    Ir::parse(&serde_json::to_string(value).expect("plain data")).expect("plain data")
}

/// A pair of decks: `COPIES` of each card.
pub struct Match {
    decks: [Vec<CardDefinition>; 2],
}

const COPIES: usize = 20;

/// The line of a deck list for this card: `COPIES` of it, or the commander.
fn listed(card: &Ir) -> Ir {
    let (copies, section) = if card.get("isCommander").truthy() {
        (1, "commander")
    } else {
        (COPIES as i64, "main")
    };
    card.with("quantity", copies).with("section", section)
}

impl Match {
    pub fn new(mine: &[Printed], theirs: &[Printed]) -> Self {
        Self {
            decks: [mine, theirs].map(|cards| cards.iter().map(|c| compiled(*c)).collect()),
        }
    }

    /// The same, my deck led by this commander.
    pub fn led(chief: Printed, mine: &[Printed], theirs: &[Printed]) -> Self {
        let mut made = Self::new(mine, theirs);
        let mut chief = compiled(chief);
        chief.is_commander = true;
        made.decks[0].push(chief);
        made
    }

    /// Both lists as the net reads them, mine first.
    pub fn lists(&self) -> [Vec<Ir>; 2] {
        self.decks
            .each_ref()
            .map(|cards| read(cards).items().to_vec())
    }

    pub fn net(&self) -> Rc<Live> {
        let [me, opponent] = self
            .decks
            .each_ref()
            .map(|cards| read(cards).items().to_vec());
        let net = build_petri_net(&me, &opponent, false, 0, None, &Breath::default());
        Rc::new(Live::new(Arc::new(net)))
    }

    /// The v5 agent with my deck, its work counted: the same answer on any machine.
    pub fn agent(&self) -> TreeAgent {
        self.counted_agent(false)
    }

    /// The same, with this many copies of each card of my deck, by its name.
    pub fn agent_with_copies(&self, copies: &dyn Fn(&str) -> usize) -> TreeAgent {
        let agent = self.agent();
        let cards = read(&self.decks[0]);
        let deck: Vec<Ir> = cards
            .items()
            .iter()
            .map(|card| (card, copies(&card.get("name").py_str())))
            .filter(|(_, copies)| *copies > 0)
            .map(|(card, copies)| listed(card).with("quantity", copies as i64))
            .collect();
        agent.use_deck(&deck);
        agent
    }

    /// The same, that knows both decks, as when the lists are open.
    pub fn knowing_agent(&self) -> TreeAgent {
        let agent = self.agent();
        let [me, opponent] = self.decks.each_ref().map(|cards| {
            let cards = read(cards);
            cards.items().iter().map(listed).collect::<Vec<Ir>>()
        });
        let known = [("me", me.clone()), ("opponent", opponent)];
        let known = known.into_iter().map(|(id, cards)| (Sym::new(id), cards));
        agent.face(&known.collect(), vec![], false);
        agent.use_deck(&me);
        agent
    }

    /// The same; `at_hand`: the nets of whole decks are never made, as when they are too large.
    pub fn counted_agent(&self, at_hand: bool) -> TreeAgent {
        let work = Counted {
            readings: 200,
            turns: 40,
            all_in: 4,
            positions: 20,
            hands: 6,
        };
        let nets = AtOnce {
            at_hand,
            ..AtOnce::default()
        };
        self.agent_with(Rc::new(nets), 10.0, Some(work))
    }

    /// The same, whose playouts of one decision have so many turns in all.
    pub fn agent_playing(&self, turns: i64) -> TreeAgent {
        let work = Counted {
            readings: 200,
            turns,
            all_in: 4,
            positions: 20,
            hands: 6,
        };
        self.agent_with(Rc::new(AtOnce::default()), 10.0, Some(work))
    }

    /// The same with so many seconds for a decision, on a real clock.
    pub fn timed_agent(&self, seconds: f64) -> TreeAgent {
        let nets = AtOnce {
            began: Some(Instant::now()),
            ..AtOnce::default()
        };
        self.agent_with(Rc::new(nets), seconds, None)
    }

    /// The same on a clock of the test's own: `step` more seconds each time it is read.
    pub fn clocked_agent(&self, seconds: f64, clock: Rc<Cell<f64>>, step: f64) -> TreeAgent {
        let nets = AtOnce {
            clock: Some(clock),
            step,
            ..AtOnce::default()
        };
        self.agent_with(Rc::new(nets), seconds, None)
    }

    /// The same, whose nets of whole decks never come: it waits for them, then reads those of the cards at hand.
    pub fn waiting_agent(&self, seconds: f64, clock: Rc<Cell<f64>>, step: f64) -> TreeAgent {
        let nets = AtOnce {
            clock: Some(clock),
            step,
            at_hand: true,
            ..AtOnce::default()
        };
        self.agent_with(Rc::new(nets), seconds, None)
    }

    pub fn agent_with(
        &self,
        nets: Rc<dyn Ahead>,
        seconds: f64,
        work: Option<Counted>,
    ) -> TreeAgent {
        let agent = TreeAgent::new(
            Rc::new(Quiet),
            nets,
            &Options::default(),
            seconds,
            "known".into(),
            TURNS,
            work,
        );
        agent.face(&Map::default(), vec![], false);
        let deck: Vec<Ir> = read(&self.decks[0]).items().iter().map(listed).collect();
        agent.use_deck(&deck);
        agent
    }

    /// Plays on from a position to the end of the turn, or until `pick` names no option.
    pub fn play(
        &self,
        position: &Value,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) {
        self.play_turns(position, 1, pick);
    }

    /// The same, over several turns.
    pub fn play_turns(
        &self,
        position: &Value,
        turns: u32,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>,
    ) {
        let mut engine = self.engine(position);
        let last = engine.state().turn_number + turns;
        let mut script = Script { pick, over: false };
        for _ in 0..turns {
            let ended = engine.run_next_turn_dyn(&mut script, last);
            if script.over {
                break;
            }
            assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
        }
    }

    /// Plays a position to the end of its turn: who won, if someone did.
    pub fn outcome(
        &self,
        position: &Value,
        pick: impl FnMut(&GameState, &EngineDecisionRequest) -> usize,
    ) -> Option<String> {
        self.outcome_in(position, 1, pick)
    }

    /// The same, over several turns.
    pub fn outcome_in(
        &self,
        position: &Value,
        turns: u32,
        mut pick: impl FnMut(&GameState, &EngineDecisionRequest) -> usize,
    ) -> Option<String> {
        let mut engine = self.engine(position);
        let last = engine.state().turn_number + turns;
        let mut script = Script {
            pick: |state: &GameState, request: &EngineDecisionRequest| Some(pick(state, request)),
            over: false,
        };
        for _ in 0..turns {
            let ended = engine.run_next_turn_dyn(&mut script, last);
            assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
        }
        engine
            .state()
            .outcome
            .clone()
            .and_then(|outcome| outcome.winner)
    }

    /// The game at this position.
    pub fn engine(&self, position: &Value) -> GameEngine {
        let position: GamePosition = serde_json::from_value(position.clone()).expect("a position");
        let players = ["me", "opponent"].into_iter().zip(&self.decks);
        let setup = GameSetup {
            players: players
                .map(|(id, cards)| PlayerDeck {
                    id: id.into(),
                    name: id.into(),
                    starting_life: 20,
                    cards: cards
                        .iter()
                        .flat_map(|card| {
                            let copies = if card.is_commander { 1 } else { COPIES };
                            vec![card.clone(); copies]
                        })
                        .collect(),
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        };
        let mut engine = GameEngine::new(setup, 1).expect("a setup");
        engine
            .configure_game_position(&position)
            .expect("a legal position");
        engine
    }
}

struct Script<F> {
    pick: F,
    over: bool,
}

impl<F: FnMut(&GameState, &EngineDecisionRequest) -> Option<usize>> DecisionProvider for Script<F> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (self.pick)(state, request).ok_or_else(|| {
            self.over = true;
            EngineError::new("the script is over")
        })
    }
}

/// The Engine's question, as the agent reads it: the library of the other player is cards nobody knows, as in a match. Shown, its
/// player could draw none of them, and every reading stopped at that draw, before the attack of that turn.
pub fn asked(state: &GameState, request: &EngineDecisionRequest) -> Decision {
    let mut shown = serde_json::to_value(state).expect("plain data");
    for player in shown["players"].as_array_mut().expect("players") {
        if player["id"] == request.player_id {
            continue;
        }
        let library = player["library"].as_array_mut().expect("cards");
        for (i, card) in library.iter_mut().enumerate() {
            *card = json!({"instanceId": format!("hidden:{i}")});
        }
    }
    Decision::new(
        Sym::new(&request.id),
        Sym::new(&request.player_id),
        read(request),
        read(&shown),
        None,
    )
}

/// The same, my own library hidden too: its cards are known, not their order. Those the question names (a search) are shown.
pub fn asked_unseen(state: &GameState, request: &EngineDecisionRequest) -> Decision {
    let mut shown = serde_json::to_value(state).expect("plain data");
    let question = serde_json::to_string(request).expect("plain data");
    for player in shown["players"].as_array_mut().expect("players") {
        let library = player["library"].as_array_mut().expect("cards");
        for (i, card) in library.iter_mut().enumerate() {
            if !question.contains(&card["instanceId"].to_string()) {
                *card = json!({"instanceId": format!("hidden:{i}")});
            }
        }
    }
    Decision::new(
        Sym::new(&request.id),
        Sym::new(&request.player_id),
        read(request),
        read(&shown),
        None,
    )
}

/// The option the agent takes.
pub fn answer(agent: &TreeAgent, state: &GameState, request: &EngineDecisionRequest) -> usize {
    answer_to(agent, &asked(state, request), request)
}

/// The option the agent takes when it is asked this.
pub fn answer_to(agent: &TreeAgent, decision: &Decision, request: &EngineDecisionRequest) -> usize {
    let taken = agent.make_decision(decision);
    let cards: Vec<String> = taken
        .get("cardInstanceIds")
        .items()
        .iter()
        .map(Ir::py_str)
        .map(|id| id.to_string())
        .collect();
    if !cards.is_empty() {
        return with_cards(request, &cards);
    }
    let id = taken.get("actionId").py_str();
    request
        .options
        .iter()
        .position(|option| option.id == id)
        .unwrap_or_else(|| panic!("{id} is no option of {}", labels(request)))
}

/// A question and its options, to say which one had no answer.
fn labels(request: &EngineDecisionRequest) -> String {
    let labels: Vec<&String> = request.options.iter().map(|o| &o.label).collect();
    format!("{:?} {}: {labels:?}", request.kind, request.id)
}

/// The option that names these cards, in this order when one does.
fn with_cards(request: &EngineDecisionRequest, cards: &[String]) -> usize {
    fn named(value: &Value, cards: &[String], out: &mut Vec<String>) {
        match value {
            Value::String(id) if cards.contains(id) => out.push(id.clone()),
            Value::Array(items) => items.iter().for_each(|item| named(item, cards, out)),
            Value::Object(items) => items.values().for_each(|item| named(item, cards, out)),
            _ => {}
        }
    }
    let ways: Vec<Vec<String>> = request
        .options
        .iter()
        .map(|option| {
            let mut out = vec![];
            named(&json!(option.decisions), cards, &mut out);
            out
        })
        .collect();
    let same =
        |way: &&Vec<String>| cards.len() == way.len() && cards.iter().all(|id| way.contains(id));
    let taken = ways
        .iter()
        .find(|way| *way == cards)
        .or_else(|| ways.iter().find(same));
    let Some(taken) = taken else {
        // one card to choose: an option a candidate, in their order
        let choice = read(&request.choice);
        let candidates = choice.get("candidateCardInstanceIds").items();
        let is_it = |id: &Ir| cards == [id.py_str().to_string()];
        let at = candidates.iter().position(is_it);
        let at = at.filter(|_| candidates.len() == request.options.len());
        return at.unwrap_or_else(|| panic!("{cards:?}: no option of {}", labels(request)));
    };
    ways.iter().position(|way| way == taken).expect("an option")
}

/// The option that does nothing: the pass, or the end of a declaration.
pub fn nothing(request: &EngineDecisionRequest) -> usize {
    request
        .options
        .iter()
        .position(|option| {
            ["pass", "finish"]
                .iter()
                .any(|word| option.label.to_lowercase().starts_with(word))
        })
        .unwrap_or(0)
}

/// A place of a card in a position, with its fields.
pub fn at(name: &str, fields: Value) -> Value {
    let mut card = json!({"definitionId": name});
    let more = fields.as_object().expect("fields").clone();
    card.as_object_mut().expect("a card").extend(more);
    card
}

/// Playbook v2 is asked nothing here but which of several ways to make one move: the first of them.
struct Quiet;

impl Table for Quiet {
    fn fallback(&self, decision: &Decision) -> Ir {
        let ways = decision.actions();
        let one = ways.first().expect("a way to make the move");
        assert!(
            ways.iter().all(|way| way.kind() == one.kind()),
            "Playbook v2 was asked: {} {} {:?}",
            decision.kind(),
            decision.request_id,
            ways.iter().map(|way| way.label()).collect::<Vec<_>>()
        );
        decision.choose(one)
    }
    fn fallback_said(&self) -> Ir {
        Ir::Null
    }
    fn propose(&self, _: &Ir) -> Ir {
        panic!("nothing is to be proposed")
    }
}

/// Every net is made when it is asked, but for those of whole decks when only the cards `at_hand` are read. Without `began`, no
/// time goes by.
#[derive(Default)]
struct AtOnce {
    began: Option<Instant>,
    /// The clock is this one, and goes on by `step` each time it is read.
    clock: Option<Rc<Cell<f64>>>,
    step: f64,
    at_hand: bool,
    done: RefCell<Vec<Made>>,
}

impl Ahead for AtOnce {
    fn now(&self) -> f64 {
        if let Some(clock) = &self.clock {
            clock.set(clock.get() + self.step);
            return clock.get();
        }
        self.began
            .map_or(0.0, |began| began.elapsed().as_secs_f64())
    }
    fn ask(&self, want: Want, _: bool) {
        if self.at_hand && !want.near {
            return;
        }
        let net = want.make(&Breath::default());
        self.done.borrow_mut().push(Made {
            key: want.key,
            net,
            ms: 1.0,
            near: want.near,
        });
    }
    fn wait(&self, key: Sym, seconds: f64) -> bool {
        let made = self.done.borrow().iter().any(|made| made.key == key);
        if let Some(clock) = self.clock.as_ref().filter(|_| !made) {
            clock.set(clock.get() + seconds);
        }
        made
    }
    fn finished(&self) -> Vec<Made> {
        self.done.take()
    }
    fn busy(&self, _: Sym, _: bool) -> bool {
        false
    }
    fn remaining(&self, _: Sym) -> f64 {
        0.0
    }
    fn spent(&self, _: Sym) -> f64 {
        0.0
    }
    fn hold(&self, _: bool) {}
    fn forget(&self) {
        self.done.borrow_mut().clear();
    }
    fn make_now(&self, want: &Want, _: Option<f64>) -> Result<Brought, Sym> {
        want.make(&Breath::default())
    }
    fn rules(&self, _: Sym, _: bool) -> Option<Vec<Ir>> {
        None
    }
}
