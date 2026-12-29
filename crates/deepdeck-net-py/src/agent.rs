//! The agent's class: `TreeAgent` on a thread of its own, with its nets made on two others.
//!
//! The agent asks its caller two questions while it decides (Playbook v2's answer, the Engine's answer to a proposal), which
//! Python has to await. So a decision is a conversation: `decide` gives back a question or the answer, `reply` goes on from
//! there. The GIL is free while the agent works.

use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Counted, Made, Want};
use deepdeck_agent_v5::agent::decision::{Decision, Table, attempt};
use deepdeck_agent_v5::agent::tree::{DeckList, TURNS};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_agent_v5::outside::Options;
use deepdeck_net::stop::{Breath, Stop, catching, raise, starved};
use deepdeck_net::{Ir, Map, Sym, ir};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::resume_unwind;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use crate::memory::reserve;
use crate::read;

/// The searches recurse deeply; what is not used of it costs nothing.
const STACK: usize = 256 << 20;

/// What broke in one agent's threads, each with its line of code: a panic, wherever it was caught (`attempt` goes on as Python's
/// `except Exception` does, but Python would not have met it). `PYTHON_S_OWN` is no such break.
type Failures = Arc<Mutex<Vec<String>>>;

/// The one error Python's net raises itself, on a move it cannot make (`PetriNet.fire`): the agent notes it and goes on, as in
/// Python (`value_errors`).
const PYTHON_S_OWN: &str = " is not enabled";

thread_local! {
    static OURS: RefCell<Option<Failures>> = const { RefCell::new(None) };
}

/// From here on, the panics of this thread are this agent's. (A `Stop` is no panic: it unwinds without the hook.)
fn owned_by(failures: &Failures) {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let text = info.payload_as_str().unwrap_or("?");
            let at = info
                .location()
                .map_or_else(String::new, |l| format!(" @ {}:{}", l.file(), l.line()));
            let ours = OURS
                .try_with(|ours| ours.try_borrow().ok().and_then(|ours| ours.clone()))
                .ok()
                .flatten();
            match ours {
                Some(_) if text.ends_with(PYTHON_S_OWN) => {}
                Some(ours) => ours
                    .lock()
                    .unwrap_or_else(|held| held.into_inner())
                    .push(format!("{text}{at}")),
                None => before(info),
            }
        }));
    });
    OURS.with(|ours| *ours.borrow_mut() = Some(failures.clone()));
}

/// Told in `failures` once the agent has run out of memory: it is over, and what it held is given back.
const NO_MEMORY: &str = "MemoryError: the agent has no memory left";

struct Running {
    key: Sym,
    began: Instant,
    /// The seconds it stood still for a reading.
    held: f64,
    cut: Arc<AtomicBool>,
}

#[derive(Default)]
struct Work {
    next: Option<Want>,
    running: Option<Running>,
    done: Vec<Made>,
    last_ms: Option<f64>,
    threaded: bool,
}

/// One line of work beside the decisions (`net_ahead.Ahead`): one thread at a time, none when there is nothing to do.
struct Line {
    work: Mutex<Work>,
    turned: Condvar,
    /// Off while a decision reads.
    free: AtomicBool,
    failures: Failures,
}

impl Line {
    fn new(failures: &Failures) -> Arc<Self> {
        Arc::new(Self {
            work: Mutex::default(),
            turned: Condvar::new(),
            free: AtomicBool::new(true),
            failures: failures.clone(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(|held| held.into_inner())
    }

    fn free(&self, on: bool) -> bool {
        let before = self.free.swap(on, Ordering::SeqCst);
        drop(self.lock()); // (one about to stand still sees it, or is woken)
        self.turned.notify_all();
        before
    }

    fn ask(self: &Arc<Self>, want: Want, now: bool) {
        let mut work = self.lock();
        let runs = work
            .running
            .as_ref()
            .is_some_and(|r| r.key == want.key && !r.cut.load(Ordering::SeqCst));
        if runs
            || work.next.as_ref().is_some_and(|w| w.key == want.key)
            || work.done.iter().any(|m| m.key == want.key)
        {
            return;
        }
        if let Some(running) = work.running.as_ref().filter(|_| now) {
            running.cut.store(true, Ordering::SeqCst);
        }
        work.next = Some(want);
        if !work.threaded {
            work.threaded = true;
            let line = self.clone();
            let made = std::thread::Builder::new()
                .name("net-ahead".into())
                .stack_size(STACK)
                .spawn(move || {
                    owned_by(&line.failures);
                    line.work()
                });
            work.threaded = made.is_ok();
        }
        drop(work);
        self.turned.notify_all();
    }

    fn work(self: Arc<Self>) {
        loop {
            let (want, cut) = {
                let mut work = self.lock();
                let Some(want) = work.next.take() else {
                    work.threaded = false;
                    return;
                };
                let cut = Arc::new(AtomicBool::new(false));
                work.running = Some(Running {
                    key: want.key,
                    began: Instant::now(),
                    held: 0.0,
                    cut: cut.clone(),
                });
                (want, cut)
            };
            let (line, stop) = (self.clone(), cut.clone());
            let breath = Breath::new(move || line.stands(&stop));
            let net = attempt(|| catching(|| want.make(&breath)));
            let mut work = self.lock();
            let running = work.running.take().expect("it runs");
            let ms = 1000.0 * (running.began.elapsed().as_secs_f64() - running.held);
            let net = match net {
                Ok(Err(Stop::Halted)) if cut.load(Ordering::SeqCst) => None,
                Ok(Ok(net)) => Some(net),
                Ok(Err(stop)) => Some(Err(Sym::from(format!("{stop:?}")))),
                Err(error) => Some(Err(Sym::from(error))),
            };
            if let Some(net) = net {
                work.done.push(Made {
                    key: want.key,
                    net,
                    ms,
                    near: want.near,
                });
                work.last_ms = Some(ms);
            }
            drop(work);
            if starved() {
                reserve();
                self.failures
                    .lock()
                    .unwrap_or_else(|held| held.into_inner())
                    .push("MemoryError: a net had no memory left".into());
                self.lock().threaded = false;
                self.turned.notify_all();
                return;
            }
            self.turned.notify_all();
        }
    }

    /// Between two steps of a job: it stops, or stands still while a decision reads.
    fn stands(&self, cut: &AtomicBool) {
        if cut.load(Ordering::Relaxed) {
            raise(Stop::Halted);
        }
        if self.free.load(Ordering::Relaxed) {
            return;
        }
        let began = Instant::now();
        let mut work = self.lock();
        while !self.free.load(Ordering::SeqCst) {
            work = self
                .turned
                .wait(work)
                .unwrap_or_else(|held| held.into_inner());
        }
        if let Some(running) = &mut work.running {
            running.held += began.elapsed().as_secs_f64();
        }
    }

    fn wait(&self, key: Sym, seconds: Option<f64>) -> bool {
        let before = self.free(true);
        let until = seconds.map(|s| Instant::now() + Duration::from_secs_f64(s.clamp(0.0, 1e6)));
        let mut work = self.lock();
        let over = loop {
            if work.done.iter().any(|m| m.key == key) {
                break true;
            }
            if work.next.as_ref().is_none_or(|w| w.key != key)
                && work.running.as_ref().is_none_or(|r| r.key != key)
            {
                break false; // (it gave its place)
            }
            work = match until {
                None => self
                    .turned
                    .wait(work)
                    .unwrap_or_else(|held| held.into_inner()),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break false;
                    }
                    self.turned
                        .wait_timeout(work, left)
                        .unwrap_or_else(|held| held.into_inner())
                        .0
                }
            };
        };
        drop(work);
        self.free(before);
        over
    }
}

/// The nets made beside the decisions, and the library's rules.
struct Beside {
    began: Instant,
    whole: Arc<Line>,
    near: Arc<Line>,
    /// A budget in work done: every net is waited for.
    counted: bool,
    /// `rules(deck) -> JSON list of cards`, called on a thread of its own.
    loads: Option<Arc<Py<PyAny>>>,
    rules: Arc<Mutex<HashMap<Sym, Option<Vec<Ir>>>>>,
}

impl Beside {
    fn lines(&self) -> [&Arc<Line>; 2] {
        [&self.whole, &self.near]
    }
    fn of(&self, near: bool) -> &Arc<Line> {
        if near { &self.near } else { &self.whole }
    }
    /// The line this job is in: a name is in one only.
    fn holding(&self, key: Sym) -> &Arc<Line> {
        let near = {
            let work = self.near.lock();
            work.next.as_ref().is_some_and(|w| w.key == key)
                || work.running.as_ref().is_some_and(|r| r.key == key)
                || work.done.iter().any(|m| m.key == key)
        };
        self.of(near)
    }
}

impl Drop for Beside {
    /// The agent is gone: what is being made for it stops.
    fn drop(&mut self) {
        for line in self.lines() {
            let mut work = line.lock();
            work.next = None;
            if let Some(running) = &work.running {
                running.cut.store(true, Ordering::SeqCst);
            }
            drop(work);
            line.free(true);
        }
    }
}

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

impl Ahead for Beside {
    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }
    fn ask(&self, want: Want, now: bool) {
        self.of(want.near).ask(want, now);
    }
    fn wait(&self, key: Sym, seconds: f64) -> bool {
        self.holding(key)
            .wait(key, (!self.counted).then_some(seconds))
    }
    fn finished(&self) -> Vec<Made> {
        self.lines()
            .into_iter()
            .flat_map(|line| std::mem::take(&mut line.lock().done))
            .collect()
    }
    fn busy(&self, key: Sym, near: bool) -> bool {
        let work = self.of(near).lock();
        work.next.as_ref().is_some_and(|w| w.key != key)
            || work.running.as_ref().is_some_and(|r| r.key != key)
    }
    fn remaining(&self, key: Sym) -> f64 {
        let work = self.holding(key).lock();
        if self.counted || work.done.iter().any(|m| m.key == key) {
            return 0.0;
        }
        let Some(each) = work.last_ms.map(|ms| ms / 1000.0) else {
            return 0.0;
        };
        match &work.running {
            None => each,
            Some(running) => {
                let left = (each - (running.began.elapsed().as_secs_f64() - running.held)).max(0.0);
                if running.key == key {
                    left
                } else {
                    left + each
                }
            }
        }
    }
    fn spent(&self, key: Sym) -> f64 {
        let work = self.holding(key).lock();
        work.running
            .as_ref()
            .filter(|r| r.key == key && !self.counted)
            .map_or(0.0, |r| r.began.elapsed().as_secs_f64() - r.held)
    }
    fn hold(&self, on: bool) {
        self.lines().into_iter().for_each(|line| {
            line.free(!on);
        });
    }
    fn forget(&self) {
        for line in self.lines() {
            let mut work = line.lock();
            work.next = None;
            work.done.clear();
        }
    }
    fn make_now(&self, want: &Want, until: Option<f64>) -> Result<Brought, Sym> {
        let began = self.began;
        want.make(&until.map_or_else(Breath::default, |until| {
            Breath::new(move || {
                if began.elapsed().as_secs_f64() > until {
                    raise(Stop::OutOfTime);
                }
            })
        }))
    }
    fn rules(&self, deck: Sym, wait: bool) -> Option<Vec<Ir>> {
        let loads = self.loads.clone()?;
        let mut held = self.rules.lock().unwrap_or_else(|held| held.into_inner());
        if let Some(found) = held.get(&deck) {
            return found.clone();
        }
        held.insert(deck, None);
        drop(held);
        let rules = self.rules.clone();
        let run = move || {
            let found = load(&loads, deck);
            rules
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .insert(deck, found.clone());
            found
        };
        if wait || self.counted {
            return run();
        }
        std::thread::spawn(run);
        None
    }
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
    });
    let agent = make(caller.clone());
    loop {
        let instead = caller.instead.borrow_mut().take();
        let order = match instead {
            Some(order) => order,
            None => match caller.orders.recv() {
                Ok(order) => order,
                Err(_) => return,
            },
        };
        let done = match order {
            Order::Run(task) => attempt(|| task(&agent)),
            Order::Reply(_) => Err("nothing was asked".into()),
        };
        if starved() {
            drop(agent);
            reserve();
            failures
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .push(NO_MEMORY.into());
            let _ = caller.said.send(Said::Done(Err(NO_MEMORY.into())));
            return;
        }
        if caller.instead.borrow().is_none() && caller.said.send(Said::Done(done)).is_err() {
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
        let value = options
            .entries()
            .iter()
            .filter(|(name, _)| *name != *"stake")
            .map(|(name, on)| (*name, on.truthy()))
            .collect();
        let options = Options {
            value,
            stake,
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
        reserve();
        let (ours, lines) = (failures.clone(), failures.clone());
        let make = move |caller: Rc<Caller>| {
            let beside = Beside {
                began: Instant::now(),
                whole: Line::new(&lines),
                near: Line::new(&lines),
                counted: budget.is_some(),
                loads: rules.map(Arc::new),
                rules: Arc::default(),
            };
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
