//! What the agent asks of whoever runs it: the time, the work beside its decisions, its options. The core
//! reads no clock, starts no thread and opens no file; the binding implements `Outside` (Python's
//! `net_ahead.Ahead` and `net_store`), a test implements it with a fixed time.

use deepdeck_net::{Ir, Live, Sym};

/// The net of two lists: what a job makes.
#[derive(Clone, Debug)]
pub struct Want {
    pub key: Sym,
    /// Mine, then the opponent's: cards with their Engine `rules`.
    pub mine: Vec<Ir>,
    pub theirs: Vec<Ir>,
    pub depth: usize,
    /// `NetTooLarge` beyond.
    pub most: Option<usize>,
}

/// A net made beside the decisions: it changes threads once, when it is taken.
#[derive(Debug)]
pub struct Made {
    pub key: Sym,
    /// The net, or the name of the error that stopped it.
    pub net: Result<Live, Sym>,
    pub ms: f64,
}

pub trait Outside {
    /// Seconds since any fixed moment (`time.perf_counter`).
    fn now(&self) -> f64;
    /// `Ahead.ask`: the job of `want.key`, waiting, running or finished, else a new one. `now`: the one that
    /// runs, if it is another, stops for it.
    fn ask(&self, want: Want, now: bool);
    /// Whether the job is done, after at most `seconds` in which it is not held.
    fn wait(&self, key: Sym, seconds: f64) -> bool;
    /// The jobs done since the last call, in order: theirs no more.
    fn finished(&self) -> Vec<Made>;
    /// Whether a job other than `key` waits or runs.
    fn busy(&self, key: Sym) -> bool;
    /// The seconds the job still needs, guessed from the last one.
    fn remaining(&self, key: Sym) -> f64;
    /// The seconds given to the job so far.
    fn spent(&self, key: Sym) -> f64;
    /// Forgets every job that is not running.
    fn forget(&self);
}

/// What the environment variables said (the binding reads them); None: the agent's own default.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// `DEEPDECK_NET_VALUE_<NAME>`, by its lower-case name.
    pub value: Vec<(Sym, bool)>,
    /// `DEEPDECK_STOP_AT_STAKE`, in points out of a hundred.
    pub stake: f64,
    pub turn_ms: Option<f64>,
    pub loop_acceleration: Option<bool>,
    pub loop_shortcut: Option<bool>,
    pub proposes_loops: Option<bool>,
    /// Every decision is to be traced: the agent keeps the lines, the caller writes them.
    pub trace: bool,
    /// The race as the value of a position (`race::read`): the turns of each side read, the draws at random, and the turns played
    /// with every draw at its own probability instead (0: at random). None: not read.
    pub race: Option<(usize, usize, usize)>,
}
