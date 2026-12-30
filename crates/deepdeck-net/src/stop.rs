//! Python's exceptions that end a long computation (`NetTooLarge`, `OutOfTime`), as an unwinding.
//!
//! The deep loops raise them from anywhere, as the Python does; the caller of the whole computation
//! catches them (`catching`). No clock is read here: the caller's `Breath` says when to stop.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// `NetTooLarge`: the net being built has more transitions than this.
    TooLarge(usize),
    /// `OutOfTime`: the caller's budget is over.
    OutOfTime,
    /// The caller gave the computation up.
    Halted,
    /// The net has no move for a state a creature of the position is in (`shields::States::missed`).
    Unwritten,
    /// `MemoryError`: the thread has asked for memory there was not (`starve`).
    OutOfMemory,
}

thread_local! {
    static STARVED: Cell<bool> = const { Cell::new(false) };
}

/// This thread has run out of memory: its work ends at its next step, and at each one after it, whatever was caught. For the
/// caller's allocator: it allocates nothing.
pub fn starve() {
    let _ = STARVED.try_with(|starved| starved.set(true));
}
/// The memory was given back: this thread may work again.
pub fn relieve() {
    STARVED.with(|starved| starved.set(false));
}
pub fn starved() -> bool {
    STARVED.with(Cell::get)
}
/// One step of a long loop: ends it when there is no memory left.
#[inline]
pub fn fed() {
    if starved() {
        raise(Stop::OutOfMemory);
    }
}

/// `raise`: ends the computation up to the `catching` around it. It runs no panic hook.
pub fn raise(stop: Stop) -> ! {
    resume_unwind(Box::new(stop))
}

/// `try: work() except Stop`. A real panic goes on. As in Python, what the work changed before it
/// stopped stays changed: write a table once its value is whole.
pub fn catching<T>(work: impl FnOnce() -> T) -> Result<T, Stop> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|held| match held.downcast::<Stop>() {
        Ok(stop) => *stop,
        Err(other) => resume_unwind(other),
    })
}

/// What a long loop calls once per step (`pace.breathe`, `check`): the caller's function may wait,
/// count, or `raise`.
#[derive(Clone, Default)]
pub struct Breath(Option<Arc<dyn Fn() + Send + Sync>>, Option<Arc<Look>>);
/// What looks at a net being built, after each stage of its build.
pub type Look = dyn Fn(&'static str, &crate::net::PetriNet) + Send + Sync;

impl Breath {
    pub fn new(step: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(step)), None)
    }
    /// The same, `look` called after each stage of a build.
    pub fn looking(
        mut self,
        look: impl Fn(&'static str, &crate::net::PetriNet) + Send + Sync + 'static,
    ) -> Self {
        self.1 = Some(Arc::new(look));
        self
    }
    pub fn stage(&self, name: &'static str, net: &crate::net::PetriNet) {
        if let Some(look) = &self.1 {
            look(name, net);
        }
    }
    #[inline]
    pub fn take(&self) {
        fed();
        if let Some(step) = &self.0 {
            step();
        }
    }
}

impl std::fmt::Debug for Breath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Breath(set)"
        } else {
            "Breath"
        })
    }
}
