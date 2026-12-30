//! A net that is being made beside the decision is not made a second time by it: the decision waits for that one, and makes it
//! itself only when nobody else does any more.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_agent_v5::agent::ahead::{Ahead, Brought, Made, Want};
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Sym};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

const ELF: Printed = ("Small Elf", "Creature — Elf", "{G}", "1/1", "");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
/// The seconds of a decision, and those of a net: more than the share of the decision a net is first waited for.
const SECONDS: f64 = 2.0;
const NEEDS: f64 = 1.5;

/// One net of the cards at hand at a time, done once it was waited for long enough; those of whole decks never are.
struct Slow {
    began: Instant,
    /// The time that was waited for, beside the clock's.
    waited: Cell<f64>,
    running: RefCell<Option<(Want, f64)>>,
    done: RefCell<Vec<Made>>,
    /// It gives its place: no wait brings it.
    stops: bool,
    /// How often each net was begun, by what it is made of.
    begun: RefCell<BTreeMap<String, usize>>,
}

impl Slow {
    fn new(stops: bool) -> Rc<Self> {
        Rc::new(Self {
            began: Instant::now(),
            waited: Cell::new(0.0),
            running: RefCell::default(),
            done: RefCell::default(),
            stops,
            begun: RefCell::default(),
        })
    }

    fn begins(&self, want: &Want) {
        let names = |cards: &[Ir]| -> Vec<String> {
            let mut names: Vec<String> = cards.iter().map(|c| c.get("name").py_str()).collect();
            names.sort();
            names
        };
        let theirs: Vec<Vec<String>> = want.ways.iter().map(|way| names(&way.theirs)).collect();
        let of = format!("{:?} {theirs:?} {}", names(&want.mine), want.depth);
        *self.begun.borrow_mut().entry(of).or_insert(0) += 1;
    }
}

impl Ahead for Slow {
    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64() + self.waited.get()
    }
    fn ask(&self, want: Want, _: bool) {
        let mut running = self.running.borrow_mut();
        let known = running.as_ref().is_some_and(|(now, _)| now.key == want.key)
            || self.done.borrow().iter().any(|made| made.key == want.key);
        if want.near && !known {
            self.begins(&want);
            *running = Some((want, NEEDS));
        }
    }
    fn wait(&self, key: Sym, seconds: f64) -> bool {
        if self.done.borrow().iter().any(|made| made.key == key) {
            return true;
        }
        let mut running = self.running.borrow_mut();
        let Some((want, left)) = running.take_if(|(want, _)| want.key == key) else {
            return false;
        };
        if self.stops {
            return false;
        }
        self.waited
            .set(self.waited.get() + seconds.max(0.0).min(left));
        if seconds < left {
            *running = Some((want, left - seconds.max(0.0)));
            return false;
        }
        self.done.borrow_mut().push(Made {
            key: want.key,
            net: want.make(&Breath::default()),
            ms: 1000.0 * NEEDS,
            near: true,
        });
        true
    }
    fn finished(&self) -> Vec<Made> {
        self.done.take()
    }
    fn busy(&self, key: Sym, near: bool) -> bool {
        let running = self.running.borrow();
        near && running.as_ref().is_some_and(|(want, _)| want.key != key)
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
        self.begins(want);
        want.make(&Breath::default())
    }
    fn rules(&self, _: Sym, _: bool) -> Option<Vec<Ir>> {
        None
    }
}

/// What the agent plays first, how often the net begun the most was begun by then, and its counters.
fn first_play(stops: bool) -> (String, usize, String) {
    // (every land of my deck is in play: the nets of the cards at hand all have the same cards)
    let cards = Match::new(&[ELF, FOREST], &[FOREST]);
    let forests = |n: usize| vec![at("Forest", json!({})); n];
    // (after combat: the Elf cannot be kept for later in the turn)
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Small Elf", json!({}))], "battlefield": forests(2), "library": forests(12)},
        {"playerId": "opponent", "life": 20, "battlefield": forests(1), "library": forests(12)},
    ]});
    let nets = Slow::new(stops);
    let agent = cards.agent_with(nets.clone(), SECONDS, None);
    let said = RefCell::new(None);
    cards.play(&there, |state, request| {
        if said.borrow().is_none()
            && request.kind == DecisionKind::Priority
            && request.player_id == "me"
        {
            let taken = answer(&agent, state, request);
            *said.borrow_mut() = Some(request.options[taken].label.clone());
            return None;
        }
        Some(nothing(request))
    });
    let begun = nets.begun.borrow().values().copied().max().unwrap_or(0);
    let counters = format!("{:?}", agent.value_counters.borrow());
    (said.take().expect("I may play"), begun, counters)
}

#[test]
fn a_net_on_its_way_is_not_begun_again() {
    let (said, begun, counters) = first_play(false);
    assert_eq!(begun, 1, "{said} {counters}");
    assert!(said.contains("Small Elf"), "{said} {counters}");
}

#[test]
fn a_net_that_gave_its_place_is_made_by_the_decision() {
    let (said, begun, counters) = first_play(true);
    assert_eq!(begun, 2, "{said} {counters}");
    assert!(said.contains("Small Elf"), "{said} {counters}");
}
