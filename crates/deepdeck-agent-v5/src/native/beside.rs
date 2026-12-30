//! The nets made beside an agent's decisions, on threads of their own (`Ahead` for a native caller).

use crate::agent::ahead::{Ahead, Brought, Made, Want};
use crate::native::line::{Failures, First, Line};
use deepdeck_net::stop::{Breath, Stop, raise};
use deepdeck_net::{Ir, Sym};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The cards of one of the library's decks, once each, with their Engine rules.
pub type Loads = Arc<dyn Fn(Sym) -> Option<Vec<Ir>> + Send + Sync>;

/// The nets made beside the decisions, and the library's rules.
pub struct Beside {
    began: Instant,
    whole: Arc<Line>,
    near: Arc<Line>,
    /// A budget in work done: every net is waited for.
    counted: bool,
    /// Called on a thread of its own.
    loads: Option<Loads>,
    rules: Arc<Mutex<HashMap<Sym, Option<Vec<Ir>>>>>,
}

impl Beside {
    pub fn new(
        failures: &Failures,
        reserve: fn() -> bool,
        first: First,
        counted: bool,
        loads: Option<Loads>,
    ) -> Self {
        let [whole, near] = Line::pair(failures, reserve, first);
        Self {
            began: Instant::now(),
            whole,
            near,
            counted,
            loads,
            rules: Arc::default(),
        }
    }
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
            line.cut(&work);
            drop(work);
            line.free(true);
        }
    }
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
            let found = loads(deck);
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
