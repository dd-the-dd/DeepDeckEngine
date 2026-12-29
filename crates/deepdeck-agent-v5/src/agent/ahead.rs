//! The work beside the agent's decisions, as `net_ahead.Ahead` and `net_tree.py` need it: `outside::Outside` with the two
//! lines of work, the ways to make a net and the library's rules. It stays in lot D until the lead merges the two.
//!
//! Two lines of work wait beside the decisions, each with a thread of its own (`near`): the nets of the whole decks,
//! and the smaller nets of the cards at hand, that cannot wait for them. While a decision runs both are held, but for
//! the time of a `wait`.

use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, PetriNet, Sym};
use crate::search::seat::Seat;
use std::rc::Rc;
use std::sync::Arc;

/// The transitions a net with the sideboard's cards may have while it is built; beyond, it is built without them.
pub const WISHES_FIT: usize = 28_000;

/// One way to make the net: with these cards of the opponent's.
#[derive(Clone, Debug)]
pub struct Try {
    pub theirs: Vec<Ir>,
    /// How many of the assumed decks they come from.
    pub limit: i64,
    /// `NetTooLarge` beyond: the last way is taken.
    pub most: Option<usize>,
    /// The transitions it may have once made; beyond, the next way is taken.
    pub fits: Option<usize>,
}

/// A net and the tables both seats read it with.
pub struct Tables {
    pub net: Rc<Live>,
    /// My seat, then the opponent's (`WinShare::seat`), their answers listed (`WinShare::warm`).
    pub seats: [Rc<Seat>; 2],
}

/// `Tables` on their way from the thread that made them (`_fitted`: they take as long as the net's kernel).
pub struct Packed(Tables);

// SAFETY: `pack` makes the whole graph from a `Live` it owns, and hands out no `Rc` of it; `open` consumes it. So every `Rc` inside
// has all its owners inside, and they change threads together. What they hold is `Send` but for those `Rc`s: `Sym` and `Arc`s of
// shared data, caches, and no closure yet (`Mover::tick` and `Seat::block_evaluator` are None until a `WinShare` sets them).
unsafe impl Send for Packed {}

impl std::fmt::Debug for Packed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Packed({} moves)", self.0.net.transitions.len())
    }
}

impl Packed {
    pub fn pack(net: Live) -> Self {
        let net = Rc::new(net);
        let mine = Rc::new(Seat::new(net.clone(), Sym::new("me"), None, None, None));
        let theirs = Rc::new(Seat::new(net.clone(), mine.opponent, None, None, Some(mine.classes.clone())));
        for seat in [&theirs, &mine] {
            seat.reply_mover();
            debug_assert!(seat.reply_mover().tick.borrow().is_none() && seat.block_evaluator.borrow().is_none());
        }
        Self(Tables { net, seats: [mine, theirs] })
    }

    pub fn open(self) -> Tables {
        self.0
    }
}

/// A net made with its tables, and how many assumed decks it had room for, when the first way did not do.
pub type Brought = (Packed, Option<i64>);

/// The net of two lists: what a job makes.
#[derive(Clone, Debug)]
pub struct Want {
    pub key: Sym,
    /// Mine: cards with their Engine `rules`.
    pub mine: Vec<Ir>,
    /// The sideboard's cards a wish can take.
    pub wished: Vec<Ir>,
    /// In order; the last one always stands.
    pub ways: Vec<Try>,
    pub depth: usize,
    /// One of the nets of the cards at hand.
    pub near: bool,
}

/// A net made beside the decisions: it changes threads once, when it is taken.
#[derive(Debug)]
pub struct Made {
    pub key: Sym,
    /// Or the name of the error that stopped it.
    pub net: Result<Brought, Sym>,
    pub ms: f64,
    pub near: bool,
}

impl Want {
    /// Makes the net (`NetPlannerAgent._built`, `_TreePlanner._built`), in whichever thread asks. `breath` may stop it:
    /// `Stop::OutOfTime` and `Stop::Halted` go through.
    pub fn make(&self, breath: &Breath) -> Result<Brought, Sym> {
        let mut at = 0;
        while let Some(way) = self.ways.get(at) {
            let last = at + 1 == self.ways.len();
            match self.with_wishes(way, breath) {
                Some(net) if last || way.fits.is_none_or(|fits| net.transitions.len() <= fits) => {
                    return Ok((Packed::pack(Live::new(Arc::new(net))), (at > 0).then_some(way.limit)));
                }
                Some(_) => at += 1,
                None if last => break,
                None => at = self.ways.len() - 1,
            }
        }
        Err(Sym::new("NetTooLarge"))
    }

    fn with_wishes(&self, way: &Try, breath: &Breath) -> Option<PetriNet> {
        if !self.wished.is_empty() {
            let mine: Vec<Ir> = self.mine.iter().chain(&self.wished).cloned().collect();
            let most = way.most.filter(|n| *n != 0).unwrap_or(WISHES_FIT).min(WISHES_FIT);
            if let Some(net) = self.built(&mine, way, Some(most), breath) {
                return Some(net);
            }
        }
        self.built(&self.mine, way, way.most, breath) // without the sideboard
    }

    fn built(&self, mine: &[Ir], way: &Try, most: Option<usize>, breath: &Breath) -> Option<PetriNet> {
        let made = catching(|| {
            let mut net = build_petri_net(mine, &way.theirs, false, self.depth, most, breath);
            net.breath = Breath::default();
            net
        });
        match made {
            Ok(net) => Some(net),
            Err(Stop::TooLarge(_)) => None,
            Err(stop) => raise(stop),
        }
    }
}

pub trait Ahead {
    /// Seconds since any fixed moment (`time.perf_counter`).
    fn now(&self) -> f64;
    /// `Ahead.ask`: the job of `want.key`, waiting, running or finished, else a new one. `now`: the one of its line that
    /// runs, if it is another, stops for it.
    fn ask(&self, want: Want, now: bool);
    /// Whether the job is done, after at most `seconds` in which it is not held.
    fn wait(&self, key: Sym, seconds: f64) -> bool;
    /// The jobs done since the last call, in order: theirs no more.
    fn finished(&self) -> Vec<Made>;
    /// Whether a job other than `key` waits or runs in that line.
    fn busy(&self, key: Sym, near: bool) -> bool;
    /// The seconds the job still needs, guessed from the last one.
    fn remaining(&self, key: Sym) -> f64;
    /// The seconds given to the job so far.
    fn spent(&self, key: Sym) -> f64;
    /// While `on`, the jobs of both lines stand still, but for the time of a `wait` (`Ahead.held`).
    fn hold(&self, on: bool);
    /// Forgets every job that is not running.
    fn forget(&self);
    /// `Want::make` here and now; `Stop::OutOfTime` once `now()` is past `until`.
    fn make_now(&self, want: &Want, until: Option<f64>) -> Result<Brought, Sym>;
    /// The cards of one of the library's decks, once each, with their Engine rules; None while they are being read.
    /// `wait`: read them now.
    fn rules(&self, deck: Sym, wait: bool) -> Option<Vec<Ir>>;
}

/// A budget in work done, not in time.
#[derive(Clone, Copy, Debug)]
pub struct Counted {
    /// Positions read by the two-turn search of one decision (`WinShare::readings`).
    pub readings: i64,
    /// Turns played by the playouts of one decision (`Partie::avance`).
    pub turns: i64,
    /// Games of the turn played to its end (`_all_in`).
    pub all_in: i64,
    /// Positions the turn's own search goes on from (`_every_move`).
    pub positions: i64,
    /// Playouts of each opening hand.
    pub hands: i64,
}
