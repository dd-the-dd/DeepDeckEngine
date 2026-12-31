//! The agent's class: `TreeAgent` on a thread of its own, with its nets made on two others.
//!
//! The agent asks its caller two questions while it decides (Playbook v2's answer, the Engine's answer to a proposal), which
//! Python has to await. So a decision is a conversation: `decide` gives back a question or the answer, `reply` goes on from
//! there. The GIL is free while the agent works.

use deepdeck_agent_v5::agent::ahead::Counted;
use deepdeck_agent_v5::agent::decision::{Decision, Table, attempt};
use deepdeck_agent_v5::agent::tree::{DeckList, TURNS};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::later;
use deepdeck_agent_v5::native::beside::{Beside, Loads};
use deepdeck_agent_v5::native::line::{Failures, First, STACK, owned_by};
use deepdeck_agent_v5::outside::Options;
use deepdeck_net::stop::{starve, starved};
use deepdeck_net::{Ir, Map, Sym, ir};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError};
use pyo3::prelude::*;
use std::cell::RefCell;
use std::panic::resume_unwind;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::memory::reserve;
use crate::read;

/// Told in `failures` once the agent has run out of memory: it is over, and what it held is given back.
const NO_MEMORY: &str = "MemoryError: the agent has no memory left";

fn load(loads: &Py<PyAny>, deck: Sym) -> Option<Vec<Ir>> {
    Python::attach(|py| {
        match loads
            .call1(py, (deck.as_str(),))
            .and_then(|text| text.extract::<String>(py))
        {
            Ok(text) => read(&text).ok().map(|cards| cards.items().to_vec()),
            Err(error) => {
                error.print(py);
                None
            }
        }
    })
}

type Task = Box<dyn FnOnce(&TreeAgent) -> Ir + Send>;

enum Order {
    Run(Task),
    Reply(Ir),
}

/// What the agent's thread says: a question of the decision it is in, or that the order is carried out.
enum Said {
    Ask(Ir),
    Done(Result<Ir, String>),
}

/// The caller, from the agent's thread.
struct Caller {
    orders: Receiver<Order>,
    said: Sender<Said>,
    /// An order that came instead of a reply: the decision is given up.
    instead: RefCell<Option<Order>>,
    explanation: RefCell<Ir>,
    began: Instant,
}

impl Caller {
    fn ask(&self, question: Ir) -> Ir {
        if self.instead.borrow().is_none() && self.said.send(Said::Ask(question)).is_ok() {
            match self.orders.recv() {
                Ok(Order::Reply(answer)) => {
                    if let Some(error) = answer.find("error") {
                        resume_unwind(Box::new(error.py_str().to_string())); // (theirs, not a panic of ours)
                    }
                    return answer;
                }
                Ok(order) => *self.instead.borrow_mut() = Some(order),
                Err(_) => {}
            }
        }
        resume_unwind(Box::new("the decision was given up".to_owned()));
    }
}

impl Table for Caller {
    fn fallback(&self, decision: &Decision) -> Ir {
        let answer = self
            .ask(ir!({"ask": "fallback", "own": decision.is_own(), "decision": decision.raw()}));
        if let Some(raw) = answer.find("decision").filter(|_| decision.is_own()) {
            decision.now_is(raw.clone());
        }
        *self.explanation.borrow_mut() = answer.get("said").clone();
        answer.get("response").clone()
    }
    fn fallback_said(&self) -> Ir {
        self.explanation.borrow().clone()
    }
    fn propose(&self, proposal: &Ir) -> Ir {
        self.ask(ir!({"ask": "propose", "proposal": proposal.clone()}))
            .get("decision")
            .clone()
    }
    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }
}

/// The next order. Until it comes, what the agent no longer uses is given back: a decision has no time for it.
fn next(orders: &Receiver<Order>) -> Option<Order> {
    loop {
        match orders.try_recv() {
            Ok(order) => return Some(order),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) if later::give() => {}
            Err(TryRecvError::Empty) => return orders.recv().ok(),
        }
    }
}

fn runs(
    orders: Receiver<Order>,
    said: Sender<Said>,
    failures: &Failures,
    make: impl FnOnce(Rc<Caller>) -> TreeAgent,
) {
    let caller = Rc::new(Caller {
        orders,
        said,
        instead: RefCell::default(),
        explanation: RefCell::new(Ir::Null),
        began: Instant::now(),
    });
    later::waits();
    let agent = make(caller.clone());
    loop {
        let instead = caller.instead.borrow_mut().take();
        let order = match instead {
            Some(order) => order,
            None => match next(&caller.orders) {
                Some(order) => order,
                None => {
                    later::give_all();
                    return;
                }
            },
        };
        let done = match order {
            Order::Run(task) if reserve() => attempt(|| task(&agent)),
            Order::Run(_) => {
                starve();
                Err(NO_MEMORY.into())
            }
            Order::Reply(_) => Err("nothing was asked".into()),
        };
        if starved() {
            drop(agent);
            later::give_all();
            reserve();
            failures
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .push(NO_MEMORY.into());
            let _ = caller.said.send(Said::Done(Err(NO_MEMORY.into())));
            return;
        }
        if caller.instead.borrow().is_none() && caller.said.send(Said::Done(done)).is_err() {
            later::give_all();
            return;
        }
    }
}

/// Playbook v5 (`TurnTreeAgent`). Everything goes in and out as JSON.
#[pyclass(frozen)]
pub struct Agent {
    orders: Mutex<Sender<Order>>,
    said: Mutex<Receiver<Said>>,
    failures: Failures,
}

fn gone() -> PyErr {
    PyRuntimeError::new_err("the agent's thread is over")
}

impl Agent {
    fn send(&self, py: Python<'_>, order: Order) -> PyResult<Ir> {
        py.detach(|| {
            let said = self.said.lock().map_err(|_| gone())?;
            self.orders
                .lock()
                .map_err(|_| gone())?
                .send(order)
                .map_err(|_| gone())?;
            match said.recv().map_err(|_| gone())? {
                Said::Ask(question) => Ok(question),
                Said::Done(done) => done.map_err(PyRuntimeError::new_err),
            }
        })
    }
    fn run(
        &self,
        py: Python<'_>,
        task: impl FnOnce(&TreeAgent) -> Ir + Send + 'static,
    ) -> PyResult<Ir> {
        self.send(py, Order::Run(Box::new(task)))
    }
}

fn counted(given: &Ir) -> Counted {
    let n = |key: &str| given.get(key).num().map_or(i64::MAX, |n| n as i64);
    Counted {
        readings: n("readings").min(i64::MAX / 2),
        turns: n("turns"),
        all_in: n("allIn"),
        positions: n("positions"),
        hands: n("hands").min(1000),
    }
}

#[pymethods]
impl Agent {
    /// `knows`: "known", "discover" or anything else. `options`: `{"premove": bool, ...}`, what `DEEPDECK_NET_VALUE_<NAME>` said.
    /// `counted`: `{"readings", "turns", "allIn", "positions", "hands"}`, a budget in work done instead of time (what is missing has
    /// no limit). `rules(deck) -> str`: the cards of one of the library's decks, once each, with their Engine rules.
    #[new]
    #[pyo3(signature = (*, seconds=10.0, knows="known", turns=TURNS, options=None, counted=None, rules=None))]
    fn new(
        seconds: f64,
        knows: &str,
        turns: usize,
        options: Option<&str>,
        counted: Option<&str>,
        rules: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        let options = options.map(read).transpose()?.unwrap_or(Ir::Null);
        let stake = options.get("stake").num().unwrap_or(0.0);
        // `"race": {"turns", "opens", "draws"}`: a study, not read unless asked for
        let race = options.get("race");
        let of =
            |key: &str, other: usize| race.get(key).num().map_or(other, |n| n.max(1.0) as usize);
        let race = race.is_map().then(|| {
            let at_random = race.has("draws");
            (
                of("turns", 4),
                of("draws", 1),
                if at_random { 0 } else { of("opens", 256) },
            )
        });
        let value = options
            .entries()
            .iter()
            .filter(|(name, _)| *name != *"stake" && *name != *"race")
            .map(|(name, on)| (*name, on.truthy()))
            .collect();
        let options = Options {
            value,
            stake,
            race,
            ..Options::default()
        };
        let budget = counted
            .map(read)
            .transpose()?
            .map(|given| self::counted(&given));
        let knows = Sym::new(knows);
        let (orders, inbox) = channel();
        let (outbox, said) = channel();
        let failures = Failures::default();
        if !reserve() {
            return Err(PyMemoryError::new_err(NO_MEMORY));
        }
        let (ours, lines) = (failures.clone(), failures.clone());
        let make = move |caller: Rc<Caller>| {
            let loads = rules.map(|rules| -> Loads { Arc::new(move |deck| load(&rules, deck)) });
            let beside = Beside::new(&lines, reserve, First::default(), budget.is_some(), loads);
            TreeAgent::new(
                caller,
                Rc::new(beside),
                &options,
                seconds,
                knows,
                turns,
                budget,
            )
        };
        std::thread::Builder::new()
            .name("net-agent".into())
            .stack_size(STACK)
            .spawn(move || {
                owned_by(&ours);
                runs(inbox, outbox, &ours, make)
            })
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        Ok(Self {
            orders: Mutex::new(orders),
            said: Mutex::new(said),
            failures,
        })
    }

    /// The lists at the table, by player id (an entry per copy, with its rules), and the decks to guess from:
    /// `[{"id", "cards": [{"name", "quantity", ...}]}]`. `again`: the next game of a series.
    #[pyo3(signature = (decks, library="[]", again=false))]
    fn face(&self, py: Python<'_>, decks: &str, library: &str, again: bool) -> PyResult<()> {
        let (decks, library) = (read(decks)?, read(library)?);
        self.run(py, move |agent| {
            let decks: Map<Sym, Vec<Ir>> = decks
                .entries()
                .iter()
                .map(|(p, cards)| (*p, cards.items().to_vec()))
                .collect();
            let library = library
                .items()
                .iter()
                .map(|d| {
                    Rc::new(DeckList::of(
                        Sym::from(d.get("id").py_str()),
                        d.get("cards").items(),
                        true,
                        false,
                    ))
                })
                .collect();
            agent.face(&decks, library, again);
            Ir::Null
        })
        .map(|_| ())
    }

    /// My compiled list, with its Engine rules.
    fn use_deck(&self, py: Python<'_>, cards: &str) -> PyResult<()> {
        let deck = read(cards)?;
        self.run(py, move |agent| {
            agent.use_deck(deck.items());
            Ir::Null
        })
        .map(|_| ())
    }

    /// The nets and the mulligans' worth, before the game (`analyze_starting_situation`): it takes seconds.
    fn prepare(&self, py: Python<'_>, observation: &str, known_deck: &str) -> PyResult<()> {
        let (raw, deck) = (read(observation)?, read(known_deck)?);
        self.run(py, move |agent| {
            agent.prepare(&raw, deck.items());
            Ir::Null
        })
        .map(|_| ())
    }

    fn game_starts(
        &self,
        py: Python<'_>,
        observation: &str,
        player_id: &str,
        known_deck: &str,
    ) -> PyResult<()> {
        let (raw, player_id, deck) = (read(observation)?, Sym::new(player_id), read(known_deck)?);
        self.run(py, move |agent| {
            agent.game_starts(&raw, player_id, deck.items());
            Ir::Null
        })
        .map(|_| ())
    }

    /// Begins a decision. Gives `{"answer": {"actionId", "numberValue", "cardInstanceIds"}}`, or a question for `reply`:
    /// `{"ask": "fallback", "own", "decision"}` (`own`: the Engine's question itself, not one narrowed) or `{"ask": "propose", "proposal"}`. `within`: the seconds until the Engine's deadline.
    #[pyo3(signature = (request_id, player_id, decision, observation, within=None))]
    fn decide(
        &self,
        py: Python<'_>,
        request_id: &str,
        player_id: &str,
        decision: &str,
        observation: &str,
        within: Option<f64>,
    ) -> PyResult<String> {
        let (request_id, player_id) = (Sym::new(request_id), Sym::new(player_id));
        let (raw, observation) = (read(decision)?, read(observation)?);
        let out = self.run(py, move |agent| {
            agent.answer_by.set(within.map(|s| agent.ahead.now() + s));
            let decision = Decision::new(
                request_id,
                player_id,
                raw,
                observation,
                Some(agent.planner.table.clone()),
            );
            ir!({"answer": agent.make_decision(&decision)})
        })?;
        Ok(out.json(false))
    }

    /// Answers the question: `{"response", "said"}` for Playbook v2 (its answer and its explanation; `"decision"` too when it had the
    /// question's actions listed), `{"decision"}` for a proposal,
    /// `{"error"}` when it failed. Gives the next question, or the answer.
    fn reply(&self, py: Python<'_>, answer: &str) -> PyResult<String> {
        Ok(self.send(py, Order::Reply(read(answer)?))?.json(false))
    }

    /// What broke since the last call (a JSON list, empty when all is well): a panic of the class, whatever it answered after it.
    /// It may be asked in the middle of a decision.
    fn failures(&self) -> String {
        let held = std::mem::take(
            &mut *self
                .failures
                .lock()
                .unwrap_or_else(|held| held.into_inner()),
        );
        Ir::list(held.iter().map(|text| Sym::from(text.as_str()))).json(false)
    }

    /// What the nets of this game do not read, once it is over: `{"mine": {card: [effects]}, "theirs": {card: [effects]}, "net":
    /// [effects]}`, of my deck, of the other player's cards seen, and of no card in particular.
    fn effects_ignored(&self, py: Python<'_>) -> PyResult<String> {
        Ok(self.run(py, TreeAgent::effects_ignored)?.json(false))
    }

    /// `{"explanation", "weighed", "record", "counters", "errors", "planner"}` of the last decision.
    fn told(&self, py: Python<'_>) -> PyResult<String> {
        let out = self.run(py, |agent| {
            ir!({
                "explanation": agent.last_decision_explanation(),
                "weighed": agent.explain().unwrap_or(Ir::Null),
                "record": agent.decision_record().unwrap_or(Ir::Null),
                "counters": Ir::map(agent.value_counters.borrow().clone()),
                "errors": Ir::list(agent.value_errors.borrow().clone()),
                "planner": Ir::map(agent.planner.counters.borrow().clone())
            })
        })?;
        Ok(out.json(false))
    }
}
