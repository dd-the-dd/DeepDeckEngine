//! One line of work beside the decisions: a thread that makes nets, and what breaks in it.

use crate::agent::ahead::{Made, Want};
use crate::agent::decision::attempt;
use crate::native::priority::below;
use deepdeck_net::Sym;
use deepdeck_net::stop::{Breath, Stop, catching, raise, starve, starved};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The searches recurse deeply; what is not used of it costs nothing.
pub const STACK: usize = 256 << 20;

/// What broke in one agent's threads, each with its line of code: a panic, wherever it was caught (`attempt` goes on as Python's
/// `except Exception` does, but Python would not have met it). `PYTHON_S_OWN` is no such break.
pub type Failures = Arc<Mutex<Vec<String>>>;

/// The one error Python's net raises itself, on a move it cannot make (`PetriNet.fire`): the agent notes it and goes on, as in
/// Python (`value_errors`).
const PYTHON_S_OWN: &str = " is not enabled";

thread_local! {
    static OURS: RefCell<Option<Failures>> = const { RefCell::new(None) };
}

/// From here on, the panics of this thread are this agent's. (A `Stop` is no panic: it unwinds without the hook.)
pub fn owned_by(failures: &Failures) {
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

pub struct Running {
    pub key: Sym,
    pub began: Instant,
    /// The seconds it stood still for a reading.
    pub held: f64,
    pub cut: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Work {
    pub next: Option<Want>,
    pub running: Option<Running>,
    pub done: Vec<Made>,
    pub last_ms: Option<f64>,
    thread: Option<JoinHandle<()>>,
}

/// Which of an agent's two lines works when both have a job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum First {
    /// Both at once, each on its thread.
    Both,
    /// The net of the whole decks, then the smaller ones.
    Whole,
    /// The smallest net of the cards at hand, then the whole decks', then the wider one of the cards at hand.
    #[default]
    Near,
}

#[derive(Default)]
struct Side {
    works: bool,
    /// A decision reads.
    held: bool,
    /// Its job is the wider net of the cards at hand.
    wide: bool,
}

/// What the two lines of an agent share: one works at a time (`First`), the whole decks' is line 0.
#[derive(Default)]
struct Share {
    first: First,
    sides: Mutex<[Side; 2]>,
    turned: Condvar,
    go: [AtomicBool; 2],
}

impl Share {
    fn sides(&self) -> MutexGuard<'_, [Side; 2]> {
        self.sides.lock().unwrap_or_else(|held| held.into_inner())
    }

    fn set<T>(&self, change: impl FnOnce(&mut [Side; 2]) -> T) -> T {
        let mut sides = self.sides();
        let out = change(&mut sides);
        let rank = |i: usize| match (i, self.first) {
            (0, _) => 1,
            (_, First::Near) if !sides[1].wide => 0,
            _ => 2,
        };
        for i in 0..2 {
            let other = &sides[1 - i];
            let alone = self.first == First::Both || !other.works || other.held;
            let go = !sides[i].held && (alone || rank(i) < rank(1 - i));
            self.go[i].store(go, Ordering::SeqCst);
        }
        drop(sides);
        self.turned.notify_all();
        out
    }
}

/// One line of work beside the decisions (`net_ahead.Ahead`): one thread at a time, none when there is nothing to do.
pub struct Line {
    work: Mutex<Work>,
    turned: Condvar,
    share: Arc<Share>,
    /// Which of the two it is in `share`.
    side: usize,
    failures: Failures,
    /// Holds the reserve of the caller's allocator (`Reserved::reserve`).
    reserve: fn() -> bool,
}

impl Line {
    /// The line of the whole decks' nets, and the one of the nets of the cards at hand.
    pub fn pair(failures: &Failures, reserve: fn() -> bool, first: First) -> [Arc<Self>; 2] {
        let share = Arc::new(Share {
            first,
            ..Share::default()
        });
        share.set(|_| ());
        [0, 1].map(|side| {
            Arc::new(Self {
                work: Mutex::default(),
                turned: Condvar::new(),
                share: share.clone(),
                side,
                failures: failures.clone(),
                reserve,
            })
        })
    }

    /// A line with no other beside it.
    pub fn new(failures: &Failures, reserve: fn() -> bool) -> Arc<Self> {
        let [line, _] = Self::pair(failures, reserve, First::default());
        line
    }

    pub fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(|held| held.into_inner())
    }

    pub fn free(&self, on: bool) -> bool {
        self.share
            .set(|sides| !std::mem::replace(&mut sides[self.side].held, !on))
    }

    /// Stops what runs: it is of no use any more.
    pub fn cut(&self, work: &Work) {
        if let Some(running) = &work.running {
            running.cut.store(true, Ordering::SeqCst);
            self.share.set(|_| ()); // (it may stand still)
        }
    }

    pub fn ask(self: &Arc<Self>, want: Want, now: bool) {
        let mut work = self.lock();
        let runs = work
            .running
            .as_ref()
            .is_some_and(|r| r.key == want.key && !r.cut.load(Ordering::SeqCst));
        if runs
            || work.next.as_ref().is_some_and(|w| w.key == want.key)
            || work.done.iter().any(|m| m.key == want.key)
        {
            if !want.wide {
                self.not_wide(&mut work, runs);
            }
            return;
        }
        if now {
            self.cut(&work);
        }
        work.next = Some(want);
        if work.thread.is_none() {
            let line = self.clone();
            let made = std::thread::Builder::new()
                .name("net-ahead".into())
                .stack_size(STACK)
                .spawn(move || {
                    owned_by(&line.failures);
                    line.work()
                });
            if let Ok(thread) = &made {
                below(thread, true);
            }
            work.thread = made.ok();
        }
        drop(work);
        self.turned.notify_all();
    }

    /// The job under way was asked as the wider net, and is now the one a decision needs first: it no longer goes after the
    /// whole decks' net.
    fn not_wide(&self, work: &mut Work, runs: bool) {
        if runs {
            self.share.set(|sides| sides[self.side].wide = false);
        }
        if let Some(next) = work.next.as_mut().filter(|_| !runs) {
            next.wide = false;
        }
    }

    fn work(self: Arc<Self>) {
        loop {
            let (want, cut) = {
                let mut work = self.lock();
                let Some(want) = work.next.take() else {
                    work.thread = None;
                    return;
                };
                let wide = want.wide;
                self.share.set(|sides| {
                    sides[self.side] = Side {
                        works: true,
                        wide,
                        held: sides[self.side].held,
                    }
                });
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
            let net = attempt(|| {
                if (self.reserve)() {
                    catching(|| want.make(&breath))
                } else {
                    starve();
                    Err(Stop::OutOfMemory)
                }
            });
            self.share.set(|sides| sides[self.side].works = false);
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
                (self.reserve)();
                self.failures
                    .lock()
                    .unwrap_or_else(|held| held.into_inner())
                    .push("MemoryError: a net had no memory left".into());
                self.lock().thread = None;
                self.turned.notify_all();
                return;
            }
            self.turned.notify_all();
        }
    }

    /// Between two steps of a job: it stops, or stands still while a decision reads or the other line works.
    fn stands(&self, cut: &AtomicBool) {
        if cut.load(Ordering::Relaxed) {
            raise(Stop::Halted);
        }
        let go = &self.share.go[self.side];
        if go.load(Ordering::Relaxed) {
            return;
        }
        let began = Instant::now();
        let mut sides = self.share.sides();
        while !go.load(Ordering::SeqCst) && !cut.load(Ordering::SeqCst) {
            sides = self
                .share
                .turned
                .wait(sides)
                .unwrap_or_else(|held| held.into_inner());
        }
        drop(sides);
        if cut.load(Ordering::SeqCst) {
            raise(Stop::Halted);
        }
        if let Some(running) = &mut self.lock().running {
            running.held += began.elapsed().as_secs_f64();
        }
    }

    /// The job's thread among the others while a decision waits for it.
    fn hurry(&self, work: &Work, on: bool) {
        if let Some(thread) = &work.thread {
            below(thread, !on);
        }
    }

    pub fn wait(&self, key: Sym, seconds: Option<f64>) -> bool {
        let before = self.free(true);
        let until = seconds.map(|s| Instant::now() + Duration::from_secs_f64(s.clamp(0.0, 1e6)));
        let mut work = self.lock();
        self.hurry(&work, true);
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
        self.hurry(&work, false);
        drop(work);
        self.free(before);
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(works: bool, held: bool, wide: bool) -> Side {
        Side { works, held, wide }
    }

    /// Whether the whole decks' line goes on, and the one of the cards at hand.
    fn go(first: First, sides: [Side; 2]) -> [bool; 2] {
        let share = Share {
            first,
            ..Share::default()
        };
        share.set(|now| *now = sides);
        [0, 1].map(|i| share.go[i].load(Ordering::SeqCst))
    }

    #[test]
    fn one_line_works_at_a_time() {
        for wide in [false, true] {
            let both = || [side(true, false, false), side(true, false, wide)];
            assert_eq!(go(First::Both, both()), [true, true]);
            assert_eq!(go(First::Whole, both()), [true, false]);
            assert_eq!(go(First::Near, both()), [wide, !wide]);
        }
    }

    #[test]
    fn a_line_goes_on_when_the_other_has_nothing_to_do_or_stands_still() {
        for first in [First::Whole, First::Near] {
            for wide in [false, true] {
                let idle = side(false, false, false);
                assert!(go(first, [idle, side(true, false, wide)])[1]);
                let near_held = [side(true, false, false), side(true, true, wide)];
                assert_eq!(go(first, near_held), [true, false]);
                let whole_held = [side(true, true, false), side(true, false, wide)];
                assert_eq!(go(first, whole_held), [false, true]);
            }
        }
    }

    /// The wider net is under way or next, behind the whole decks' net; then a decision asks for the same one as the net it
    /// needs first.
    #[test]
    fn a_wider_net_a_decision_needs_first_goes_first() {
        let want = |wide| Want {
            key: "net:1".into(),
            mine: vec![],
            wished: vec![],
            ways: vec![],
            depth: 0,
            near: true,
            wide,
            refused: Arc::default(),
        };
        let [_, line] = Line::pair(&Failures::default(), || true, First::Near);
        line.share
            .set(|now| *now = [side(true, false, false), side(true, false, true)]);
        line.lock().running = Some(Running {
            key: "net:1".into(),
            began: Instant::now(),
            held: 0.0,
            cut: Arc::default(),
        });
        let goes = |i: usize| line.share.go[i].load(Ordering::SeqCst);
        line.ask(want(true), false);
        assert_eq!([goes(0), goes(1)], [true, false]);
        line.ask(want(false), false);
        assert_eq!([goes(0), goes(1)], [false, true]);

        let mut work = line.lock();
        (work.running, work.next) = (None, Some(want(true)));
        drop(work);
        line.ask(want(false), false);
        let next = line.lock().next.take();
        assert!(next.is_some_and(|next| !next.wide));
    }
}
