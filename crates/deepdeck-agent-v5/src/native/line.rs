//! One line of work beside the decisions: a thread that makes nets, and what breaks in it.

use crate::agent::ahead::{Made, Want};
use crate::agent::decision::attempt;
use deepdeck_net::Sym;
use deepdeck_net::stop::{Breath, Stop, catching, raise, starve, starved};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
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
    threaded: bool,
}

/// One line of work beside the decisions (`net_ahead.Ahead`): one thread at a time, none when there is nothing to do.
pub struct Line {
    work: Mutex<Work>,
    turned: Condvar,
    /// Off while a decision reads.
    free: AtomicBool,
    failures: Failures,
    /// Holds the reserve of the caller's allocator (`Reserved::reserve`).
    reserve: fn() -> bool,
}

impl Line {
    pub fn new(failures: &Failures, reserve: fn() -> bool) -> Arc<Self> {
        Arc::new(Self {
            work: Mutex::default(),
            turned: Condvar::new(),
            free: AtomicBool::new(true),
            failures: failures.clone(),
            reserve,
        })
    }

    pub fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(|held| held.into_inner())
    }

    pub fn free(&self, on: bool) -> bool {
        let before = self.free.swap(on, Ordering::SeqCst);
        drop(self.lock()); // (one about to stand still sees it, or is woken)
        self.turned.notify_all();
        before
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
            let net = attempt(|| {
                if (self.reserve)() {
                    catching(|| want.make(&breath))
                } else {
                    starve();
                    Err(Stop::OutOfMemory)
                }
            });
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

    pub fn wait(&self, key: Sym, seconds: Option<f64>) -> bool {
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
