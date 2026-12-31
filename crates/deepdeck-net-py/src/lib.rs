//! `deepdeck_net_rs`: the net and the v5 search for DeepDeckLearner's Python.
//!
//! The binding holds what the cores leave out: it turns the caller's Python `step` into a `Breath`, lets
//! other Python threads run while a net is built, and speaks JSON for decks and decisions, a dict of floats
//! for a marking. Nothing is decided here.

mod agent;
mod memory;

use deepdeck_agent_v5::deck::deck_lines::{DeckLines, MAX_LINES};
use deepdeck_agent_v5::race::game::{Leaves, Reading, weigh};
use deepdeck_agent_v5::race::read::{Deck, Reader as Race};
use deepdeck_agent_v5::race::search::brief::glance;
use deepdeck_agent_v5::race::search::decide;
use deepdeck_agent_v5::race::told;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::build::unread;
use deepdeck_net::stop::{Breath, Stop, catching, raise, relieve};
use deepdeck_net::{
    Ir, Live, Map, Marking, PetriNet, Sym, Transition, expr, marking_key, relax, sym,
};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyKeyError, PyMemoryError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::sync::{Arc, Mutex};

create_exception!(deepdeck_net_rs, NetTooLarge, PyException);
create_exception!(deepdeck_net_rs, OutOfTime, PyException);

/// The steps between two calls of the caller's `step`.
const STEPS: usize = 64;

const NO_MEMORY: &str = "the net has no memory left";

fn bad(error: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(error.to_string())
}

fn read(text: &str) -> PyResult<Ir> {
    if !memory::reserve() {
        return Err(PyMemoryError::new_err(NO_MEMORY));
    }
    Ir::parse(text).map_err(bad)
}

/// A `Breath` that calls `step()` now and then; what it raises ends the work and is raised again.
fn breath(step: Option<Py<PyAny>>) -> PyResult<(Breath, Arc<Mutex<Option<PyErr>>>)> {
    relieve();
    if !memory::reserve() {
        return Err(PyMemoryError::new_err(NO_MEMORY));
    }
    let raised = Arc::new(Mutex::new(None));
    let Some(step) = step else {
        return Ok((Breath::default(), raised));
    };
    let (told, count) = (raised.clone(), std::sync::atomic::AtomicUsize::new(0));
    let call = move || {
        if count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % STEPS != 0 {
            return;
        }
        if let Err(error) = Python::attach(|py| step.call0(py).map(|_| ())) {
            *told.lock().expect("no panic holds it") = Some(error);
            raise(Stop::Halted);
        }
    };
    Ok((Breath::new(call), raised))
}

fn stopped(stop: Stop, raised: &Mutex<Option<PyErr>>) -> PyErr {
    match stop {
        Stop::TooLarge(most) => NetTooLarge::new_err(format!("more than {most} transitions")),
        Stop::OutOfTime => OutOfTime::new_err("out of time"),
        Stop::Unwritten => PyRuntimeError::new_err("a creature state the net has no moves for"),
        Stop::OutOfMemory => PyMemoryError::new_err(NO_MEMORY),
        Stop::Halted => raised
            .lock()
            .expect("no panic holds it")
            .take()
            .unwrap_or_else(|| OutOfTime::new_err("halted")),
    }
}

fn marking(given: &Bound<'_, PyDict>) -> PyResult<Marking> {
    given
        .iter()
        .map(|(place, v)| Ok((Sym::new(&place.extract::<String>()?), v.extract::<f64>()?)))
        .collect()
}

fn dict<'py>(py: Python<'py>, held: &Marking) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    held.iter()
        .try_for_each(|(place, v)| out.set_item(place.as_str(), v))?;
    Ok(out)
}

/// The net of a deck pair; any thread may hold it. Each thread asks its questions of its own `Reader`.
#[pyclass(frozen)]
struct Net(Mutex<Live>);

#[pymethods]
impl Net {
    /// `build_petri_net`. The decks are JSON lists of cards with their Engine `rules`.
    #[staticmethod]
    #[pyo3(signature = (deck_a, deck_b, *, zero_test_library=false, known_depth=0, most=None, step=None))]
    fn build(
        py: Python<'_>,
        deck_a: &str,
        deck_b: &str,
        zero_test_library: bool,
        known_depth: usize,
        most: Option<usize>,
        step: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        let (a, b) = (read(deck_a)?, read(deck_b)?);
        let (breath, raised) = breath(step)?;
        py.detach(|| {
            catching(|| {
                let mut net = build_petri_net(
                    a.items(),
                    b.items(),
                    zero_test_library,
                    known_depth,
                    most,
                    &breath,
                );
                net.breath = Breath::default();
                Self(Mutex::new(Live::new(Arc::new(net))))
            })
        })
        .map_err(|stop| stopped(stop, &raised))
    }

    fn reader(&self) -> Reader {
        Reader(self.0.lock().expect("no panic holds it").fork())
    }

    /// The whole net as JSON, as Python's `to_dict` (the comparison's dump).
    fn dump(&self) -> String {
        let net = self.0.lock().expect("no panic holds it").net().clone();
        net.to_ir().json(false)
    }

    fn __len__(&self) -> usize {
        self.0.lock().expect("no panic holds it").transitions.len()
    }
}

/// One thread's hand on a net.
#[pyclass(unsendable)]
struct Reader(Live);

impl Reader {
    fn step(&self, id: &str) -> PyResult<Arc<Transition>> {
        self.0
            .transitions
            .get(Sym::new(id))
            .ok_or_else(|| PyKeyError::new_err(id.to_owned()))
    }
}

#[pymethods]
impl Reader {
    fn enabled(&self, m: &Bound<'_, PyDict>, id: &str) -> PyResult<bool> {
        Ok(self.0.enabled(&marking(m)?, &*self.step(id)?))
    }
    fn enabled_transitions(&self, m: &Bound<'_, PyDict>) -> PyResult<Vec<&'static str>> {
        Ok(self
            .0
            .enabled_transitions(&marking(m)?)
            .iter()
            .map(|t| t.id.as_str())
            .collect())
    }
    fn fire<'py>(
        &self,
        py: Python<'py>,
        m: &Bound<'py, PyDict>,
        id: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let (held, t) = (marking(m)?, self.step(id)?);
        let after = self
            .0
            .try_fire(&held, &t)
            .ok_or_else(|| PyValueError::new_err(format!("{id} is not enabled")))?;
        dict(py, &after)
    }
    fn settle<'py>(&self, py: Python<'py>, m: &Bound<'py, PyDict>) -> PyResult<Bound<'py, PyDict>> {
        dict(py, &self.0.settle(&marking(m)?))
    }
    fn resolve_held<'py>(
        &self,
        py: Python<'py>,
        m: &Bound<'py, PyDict>,
    ) -> PyResult<Bound<'py, PyDict>> {
        dict(py, &self.0.resolve_held(&marking(m)?))
    }
    /// `marking_from_decision`; `decision` is JSON, `decks` a JSON object of card lists by side.
    #[pyo3(signature = (decision, decks=None))]
    fn marking<'py>(
        &self,
        py: Python<'py>,
        decision: &str,
        decks: Option<&str>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let decks = decks.map(read).transpose()?;
        let decks: Option<Map<Sym, Vec<Ir>>> = decks.map(|d| {
            d.entries()
                .iter()
                .map(|(side, cards)| (*side, cards.items().to_vec()))
                .collect()
        });
        // the reader registers no kind: it takes a copy only because Python's asks the net for a place
        let mut net = PetriNet::clone(self.0.net());
        dict(
            py,
            &marking_from_decision(&mut net, &read(decision)?, decks.as_ref()),
        )
    }
    /// The race at a position, as JSON: `decks` is the JSON object of card lists by side, an entry a copy. `cards`: with what is
    /// read of each card.
    #[pyo3(signature = (m, decks, *, turns=4, opens=256, cards=false))]
    fn race(
        &self,
        m: &Bound<'_, PyDict>,
        decks: &str,
        turns: usize,
        opens: usize,
        cards: bool,
    ) -> PyResult<String> {
        let (decks, marking) = (read(decks)?, marking(m)?);
        let found = catching(|| {
            let made = racing(std::rc::Rc::new(self.0.fork()), &decks);
            let mut out = made.told(&marking, turns, opens);
            if cards {
                out = out.with("mine", made.cards(&marking, 0));
                out = out.with("theirs", made.cards(&marking, 1));
            }
            out.json(false)
        });
        found.map_err(|_| bad("the race was not read"))
    }
    /// The chance of each side to win on each of its turns when it has not yet, as JSON: a list by position, of what each number of
    /// `opens` gives, with its `seconds`.
    #[pyo3(signature = (positions, decks, *, turns=4, opens=vec![256]))]
    fn hazards(
        &self,
        positions: Vec<Bound<'_, PyDict>>,
        decks: &str,
        turns: usize,
        opens: Vec<usize>,
    ) -> PyResult<String> {
        let decks = read(decks)?;
        let positions = positions.iter().map(marking);
        let positions: Vec<Marking> = positions.collect::<PyResult<_>>()?;
        let found = catching(|| {
            let made = racing(std::rc::Rc::new(self.0.fork()), &decks);
            let one = |m: &Marking, opens: usize| {
                let began = std::time::Instant::now();
                let told = made.hazards_told(m, turns, opens);
                told.with("seconds", began.elapsed().as_secs_f64())
            };
            let each =
                |m: &Marking| Ir::list(opens.iter().map(|n| one(m, *n)).collect::<Vec<Ir>>());
            Ir::list(positions.iter().map(each).collect::<Vec<Ir>>()).json(false)
        });
        found.map_err(|_| bad("the hazards were not read"))
    }
    /// Who arrives first from each of these positions, as JSON: the estimate of a leaf of the search, and its cost.
    #[pyo3(signature = (positions, decks, *, shown=false, apart=None, hands=0))]
    fn arrivals(
        &self,
        positions: Vec<Bound<'_, PyDict>>,
        decks: &str,
        shown: bool,
        apart: Option<(usize, usize)>,
        hands: usize,
    ) -> PyResult<String> {
        let decks = read(decks)?;
        let positions = positions.iter().map(marking);
        let positions: Vec<Marking> = positions.collect::<PyResult<_>>()?;
        let found = catching(|| {
            let made = racing(std::rc::Rc::new(self.0.fork()), &decks);
            let told = positions
                .iter()
                .map(|m| made.arrival_told(m, shown, apart, hands));
            Ir::list(told.collect::<Vec<Ir>>()).json(false)
        });
        found.map_err(|_| bad("the arrivals were not read"))
    }
    /// What the cards of each side take away from the other, as JSON, mine first.
    fn cuts(&self, decks: &str) -> PyResult<String> {
        let decks = read(decks)?;
        let found = catching(|| {
            let made = racing(std::rc::Rc::new(self.0.fork()), &decks);
            Ir::tuple([0, 1].map(|side| made.cuts(side).told())).json(false)
        });
        found.map_err(|_| bad("the cuts were not read"))
    }
    /// The first look at each move there, as JSON: only the cards that cut something, and the combat.
    #[pyo3(signature = (m, decks, *, seconds=5.0, positions=300_000))]
    fn glance(
        &self,
        m: &Bound<'_, PyDict>,
        decks: &str,
        seconds: f64,
        positions: usize,
    ) -> PyResult<String> {
        let (decks, marking) = (read(decks)?, marking(m)?);
        let found = catching(|| {
            let net = std::rc::Rc::new(self.0.fork());
            let reader = racing(net.clone(), &decks);
            glance(&net, &reader, &marking, seconds, positions).json(false)
        });
        found.map_err(|_| bad("the look was stopped"))
    }
    /// The exact search of `rounds` turns (mine, then theirs) from a position where I have the turn, as JSON: for `seconds`, or
    /// until `positions` were made.
    #[pyo3(signature = (m, decks, *, rounds=2, seconds=5.0, positions=300_000))]
    fn search(
        &self,
        m: &Bound<'_, PyDict>,
        decks: &str,
        rounds: u8,
        seconds: f64,
        positions: usize,
    ) -> PyResult<String> {
        let (decks, marking) = (read(decks)?, marking(m)?);
        let found = catching(|| {
            let net = std::rc::Rc::new(self.0.fork());
            let reader = racing(net.clone(), &decks);
            decide(&net, &reader, &marking, rounds, seconds, positions).json(false)
        });
        found.map_err(|_| bad("the search was stopped"))
    }
    /// The same decision with one plan a side, neither seeing the other's hand, as JSON. `alone`: as if my hand was seen.
    /// `apart`: every hand read apart, to check that hands read together are worth the same.
    /// The horizons 1 to `rounds` are read one after the other: the answer is that of the last one finished.
    #[pyo3(signature = (m, decks, *, rounds=2, seconds=5.0, positions=150_000, alone=false, apart=false, leaves="precise", cores=1))]
    #[allow(clippy::too_many_arguments)]
    fn plans(
        &self,
        m: &Bound<'_, PyDict>,
        decks: &str,
        rounds: u8,
        seconds: f64,
        positions: usize,
        alone: bool,
        apart: bool,
        leaves: &str,
        cores: usize,
    ) -> PyResult<String> {
        let leaves = match leaves {
            "quick" => Leaves::Quick,
            "both" => Leaves::Both,
            "precise" => Leaves::Precise,
            _ => return Err(bad("quick, both or precise")),
        };
        let (decks, marking) = (read(decks)?, marking(m)?);
        let found = catching(|| {
            let net = std::rc::Rc::new(self.0.fork());
            let reader = racing(net.clone(), &decks);
            let read = Reading {
                rounds,
                seconds,
                positions,
                alone,
                apart,
                leaves,
                cores,
            };
            weigh(&net, &reader, &marking, read).json(false)
        });
        found.map_err(|_| bad("the search was stopped"))
    }
    /// (h, hmax, actions, the plan) of the relaxation for `player`.
    fn relaxed(
        &self,
        m: &Bound<'_, PyDict>,
        player: &str,
    ) -> PyResult<(f64, f64, f64, Vec<(&'static str, i64)>)> {
        let found = relax::Relaxation::new(self.0.net().clone(), Sym::new(player), true)
            .evaluate(&marking(m)?, true);
        Ok((
            found.h,
            found.hmax,
            found.actions,
            found.plan.iter().map(|(id, n)| (id.as_str(), *n)).collect(),
        ))
    }
}

/// (names kept, their bytes, weights kept): the shared tables, never freed.
#[pyfunction]
fn kept() -> (usize, usize, usize) {
    let (names, bytes) = sym::interned();
    (names, bytes, expr::kept())
}

/// The parts of a card its net neither plays nor tells of (`build::unread::silent_parts`): the card and the cards around it,
/// as JSON with their Engine `rules`.
#[pyfunction]
#[pyo3(signature = (card, around, *, step=None))]
fn silent_parts(
    py: Python<'_>,
    card: &str,
    around: &str,
    step: Option<Py<PyAny>>,
) -> PyResult<Vec<String>> {
    let (card, around) = (read(card)?, read(around)?);
    let (breath, raised) = breath(step)?;
    py.detach(|| {
        catching(|| {
            let parts = unread::silent_parts(&card, around.items(), &breath);
            parts.iter().map(ToString::to_string).collect()
        })
    })
    .map_err(|stop| stopped(stop, &raised))
}

/// The two decks read for the race, mine then the other's.
fn racing(net: std::rc::Rc<Live>, decks: &Ir) -> Race {
    let began = std::time::Instant::now();
    let clock = || began.elapsed().as_secs_f64();
    let deck = |side: &str| {
        let list = decks.get(side).items();
        let mut counts: Map<Sym, i64> = Map::default();
        for card in list {
            *counts
                .entry(Sym::from(card.get("name").py_str()))
                .or_insert(0) += 1;
        }
        Deck {
            cards: list.to_vec(),
            counts,
            lines: Some(DeckLines::of_deck(list, MAX_LINES, 5.0, &clock)),
        }
    };
    Race::new(net, "me".into(), [&deck("me"), &deck("opponent")])
}

/// The race of two plain sides (`race::told::case`), as JSON.
#[pyfunction]
fn race(case: &str) -> PyResult<String> {
    let case = read(case)?;
    catching(|| told::case(&case).json(false)).map_err(|_| bad("the race was not read"))
}

/// A marking's key, for the comparison: two markings are one position when it is the same.
#[pyfunction]
fn key(m: &Bound<'_, PyDict>) -> PyResult<Vec<(&'static str, f64)>> {
    Ok(marking_key(&marking(m)?)
        .iter()
        .map(|(place, v)| (place.as_str(), v))
        .collect())
}

/// What a caller may count on in `Agent`, one more each time that changes. 1: an answer is always one the Engine offers.
/// 2: no decision is weighed on a net that lacks a card of the position; `record` says `lacks`, `unread` and `setAside` by name.
/// 3: `effects_ignored` says what the nets of the game leave out of the cards.
const AGENT_REVISION: i64 = 3;

#[pymodule]
fn deepdeck_net_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Net>()?;
    m.add_class::<Reader>()?;
    m.add_class::<agent::Agent>()?;
    m.add("AGENT_REVISION", AGENT_REVISION)?;
    m.add("NetTooLarge", m.py().get_type::<NetTooLarge>())?;
    m.add("OutOfTime", m.py().get_type::<OutOfTime>())?;
    m.add_function(wrap_pyfunction!(kept, m)?)?;
    m.add_function(wrap_pyfunction!(silent_parts, m)?)?;
    m.add_function(wrap_pyfunction!(race, m)?)?;
    m.add_function(wrap_pyfunction!(key, m)?)
}
