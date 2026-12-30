//! The work beside the agent's decisions, as `net_ahead.Ahead` and `net_tree.py` need it: `outside::Outside` with the two
//! lines of work, the ways to make a net and the library's rules. It stays in lot D until the lead merges the two.
//!
//! Two lines of work wait beside the decisions, each with a thread of its own (`near`): the nets of the whole decks,
//! and the smaller nets of the cards at hand, that cannot wait for them. While a decision runs both are held, but for
//! the time of a `wait`.

use crate::search::seat::Seat;
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::stop::{Breath, Stop, catching, raise};
use deepdeck_net::{Ir, Live, PetriNet, Sym};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// The transitions a net with the sideboard's cards may have while it is built; beyond, it is built without them.
pub const WISHES_FIT: usize = 28_000;

/// One way to make the net: with these cards of the opponent's.
#[derive(Clone, Debug)]
pub struct Try {
    pub theirs: Vec<Ir>,
    /// How many of the assumed decks they come from.
    pub limit: i64,
    /// `NetTooLarge` beyond: the last way is taken.
    pub most: usize,
    /// The transitions it may have once made; beyond, the next way is taken. None: it has the cards seen alone.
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
        let theirs = Rc::new(Seat::new(
            net.clone(),
            mine.opponent,
            None,
            None,
            Some(mine.classes.clone()),
        ));
        for seat in [&theirs, &mine] {
            seat.reply_mover();
            debug_assert!(
                seat.reply_mover().tick.borrow().is_none()
                    && seat.block_evaluator.borrow().is_none()
            );
        }
        Self(Tables {
            net,
            seats: [mine, theirs],
        })
    }

    pub fn open(self) -> Tables {
        self.0
    }
}

/// A net made with its tables, and how many assumed decks it had room for, when the first way did not do.
pub type Brought = (Packed, Option<i64>);

/// The cards of a net that was too large (each with whose it is), the known depth and the size.
pub type TooLarge = (Vec<(&'static str, Sym)>, usize, usize);
/// With more cards they would be too large again, whichever thread asks.
pub type Refused = Arc<Mutex<Vec<TooLarge>>>;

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
    /// The wider one of them.
    pub wide: bool,
    pub refused: Refused,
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
            let there = if way.fits.is_none() {
                self.cards(way)
            } else {
                vec![]
            };
            if way.fits.is_none() && self.was_refused(&there, way.most) {
                break;
            }
            let began = std::time::Instant::now();
            match self.with_wishes(way, breath) {
                Some(net) if last || way.fits.is_none_or(|fits| net.transitions.len() <= fits) => {
                    let ms = 1000.0 * began.elapsed().as_secs_f64();
                    self.tell_growth(&net, self.cards(way), ms);
                    return Ok((
                        Packed::pack(Live::new(Arc::new(net))),
                        (at > 0).then_some(way.limit),
                    ));
                }
                Some(_) => at += 1,
                None if way.fits.is_none() => {
                    self.refused
                        .lock()
                        .unwrap_or_else(|held| held.into_inner())
                        .push((there, self.depth, way.most));
                    break;
                }
                None if last => break,
                None => at = self.ways.len() - 1,
            }
        }
        Err(Sym::new("NetTooLarge"))
    }

    /// Temporary: of the nets made just before, by any player, the one that shares the most moves with this one: how many
    /// of its moves are here unchanged.
    fn tell_growth(&self, net: &deepdeck_net::PetriNet, cards: Vec<(&'static str, Sym)>, ms: f64) {
        use std::collections::HashMap;
        use std::hash::{DefaultHasher, Hash, Hasher};
        type Seen = (Vec<(&'static str, Sym)>, HashMap<Sym, u64>);
        static BEFORE: std::sync::Mutex<Vec<Seen>> = std::sync::Mutex::new(vec![]);
        let moves: HashMap<Sym, u64> = net
            .transitions
            .iter()
            .map(|(id, t)| {
                let mut hash = DefaultHasher::new();
                t.to_ir().json(false).hash(&mut hash);
                (id, hash.finish())
            })
            .collect();
        // of the same cards with the same names: what tells two nets apart
        type Text = (
            Vec<(&'static str, Sym)>,
            usize,
            String,
            HashMap<Sym, String>,
        );
        static TEXTS: std::sync::Mutex<Vec<Text>> = std::sync::Mutex::new(vec![]);
        if moves.len() < 5000 {
            let texts: HashMap<Sym, String> = net
                .transitions
                .iter()
                .map(|(id, t)| (id, t.to_ir().json(false)))
                .collect();
            let given: String = (self.mine.iter())
                .chain(self.ways.iter().flat_map(|way| way.theirs.iter()))
                .map(|c| c.json(false) + "\n")
                .collect();
            let mut held = TEXTS.lock().expect("told");
            for (_, depth, was, old) in held.iter().filter(|t| t.0 == cards) {
                let apart: Vec<String> = texts
                    .iter()
                    .filter(|(id, text)| old.get(*id).is_some_and(|o| o != *text))
                    .take(2)
                    .map(|(id, text)| format!("{id}: {} => {text}", old[id]))
                    .collect();
                if apart.is_empty() && old.len() == texts.len() {
                    continue;
                }
                let lines = |a: &str, b: &str| {
                    let gone = a.lines().filter(|l| !b.lines().any(|x| x == *l));
                    gone.take(3)
                        .map(|l| l.chars().take(1500).collect::<String>())
                        .collect::<Vec<_>>()
                };
                println!(
                    "APART|near {} depth {depth} => {} ways {:?} moves {} => {}\nAPART|moves {apart:?}\nAPART|cards before {:?}\nAPART|cards after {:?}",
                    self.near,
                    self.depth,
                    self.ways
                        .iter()
                        .map(|w| (w.limit, w.most))
                        .collect::<Vec<_>>(),
                    old.len(),
                    texts.len(),
                    lines(was, &given),
                    lines(&given, was)
                );
            }
            if held.len() == 40 {
                held.remove(0);
            }
            held.push((cards.clone(), self.depth, given, texts));
        }
        let mut before = BEFORE.lock().expect("told");
        let near = before
            .iter()
            .map(|(held, old)| {
                let kept = moves
                    .iter()
                    .filter(|(id, h)| old.get(id) == Some(h))
                    .count();
                let changed = moves
                    .iter()
                    .filter(|(id, h)| old.get(id).is_some_and(|o| o != *h));
                let gone = old.keys().filter(|id| !moves.contains_key(id)).count();
                let added = cards.iter().filter(|c| !held.contains(c)).count();
                let left = held.iter().filter(|c| !cards.contains(c)).count();
                (kept, changed.count(), gone, added, left, old.len())
            })
            .max();
        println!(
            "GREW|{{\"near\":{},\"job\":\"{}\",\"depth\":{},\"thread\":\"{}\",\"list\":{},\"ms\":{ms:.0},\"cards\":{},\"moves\":{},\"old\":{}}}",
            self.near,
            self.key,
            self.depth,
            std::thread::current().name().unwrap_or("?"),
            {
                let mut hash = DefaultHasher::new();
                cards.iter().for_each(|(whose, name)| (whose, name.as_str()).hash(&mut hash));
                hash.finish() >> 12
            },
            cards.len(),
            moves.len(),
            near.map_or("null".into(), |(k, c, g, a, l, n)| format!(
                "{{\"kept\":{k},\"changed\":{c},\"gone\":{g},\"cardsAdded\":{a},\"cardsLeft\":{l},\"moves\":{n}}}"
            ))
        );
        if before.len() == 8 {
            before.remove(0);
        }
        before.push((cards, moves));
    }

    /// What a way makes the net from, sorted.
    fn cards(&self, way: &Try) -> Vec<(&'static str, Sym)> {
        let name = |c: &Ir| Sym::from(c.get("name").py_str());
        let mine = self.mine.iter().map(|c| {
            (
                if c.get("isToken").truthy() {
                    "mine"
                } else {
                    "deck"
                },
                name(c),
            )
        });
        let mut out: Vec<(&'static str, Sym)> = mine
            .chain(way.theirs.iter().map(|c| ("seen", name(c))))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether a net of some of these cards was too large already.
    fn was_refused(&self, there: &[(&'static str, Sym)], most: usize) -> bool {
        self.refused
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .iter()
            .any(|(less, known, size)| {
                *known <= self.depth
                    && most <= *size
                    && less.iter().all(|c| there.binary_search(c).is_ok())
            })
    }

    fn with_wishes(&self, way: &Try, breath: &Breath) -> Option<PetriNet> {
        if !self.wished.is_empty() {
            let mine: Vec<Ir> = self.mine.iter().chain(&self.wished).cloned().collect();
            let most = way.most.min(WISHES_FIT);
            if let Some(net) = self.built(&mine, way, most, breath) {
                return Some(net);
            }
        }
        self.built(&self.mine, way, way.most, breath) // without the sideboard
    }

    fn built(&self, mine: &[Ir], way: &Try, most: usize, breath: &Breath) -> Option<PetriNet> {
        let made = catching(|| {
            let mut net = build_petri_net(mine, &way.theirs, false, self.depth, Some(most), breath);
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
