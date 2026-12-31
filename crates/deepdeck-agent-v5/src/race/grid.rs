//! V(E, P, Q) as grids: the positions both players see are read once, and at each of them every hand of mine meets every hand of
//! theirs. A card seen in passing changes the odds of the hands, not the plays that follow (`search::table`, `hands`).
//!
//! For two fixed plans the value is p^T V q: linear in what each believes. So a plan needs no grid but at the ends: from there up,
//! what each of my hands is worth against all of theirs at once is a list, and so is what each of theirs is. In these lists the
//! hands nothing read below tells apart are one (`asked`): at an end, those no estimate has named yet. A player who chooses
//! picks for each of its own hands, never by the other's. When the odds change the plans are chosen again, never copied: each
//! public history has its own, over the same positions.
//!
//! The plans are found by `solve`, over every hand and every chance at its own weight. What each side could still gain by the best
//! reply is measured (`slack`): the value is between the two.
//!
//! A horizon (the end of this turn, then of the next one) has an answer once all of it is read.

use super::asked::Parts;
use super::game::{Leaves, Reading, off};
use super::hands::ways;
use super::hands::{Event, Hands, Went, orders};
use super::read::Reader;
use super::read::{Position, Shared};
use super::search::table::{Cards, Change, How, Step, Table, To, Top};
use super::search::{Proven, Search};
use super::solve::{Edge, Given, Kind, Leaf, Met, Plan, Plans, Solved, Walk};
use deepdeck_net::{Ir, Live, Map, Marking, MarkingKey, Sym, ir, marking_key, sym};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct Act {
    name: Sym,
    edges: Vec<Edge>,
}
struct Node {
    at: u32,
    sets: [u32; 2],
    pools: [u32; 2],
    told: u64,
    /// None: not read yet.
    kind: Option<Kind>,
    acts: Vec<Act>,
    /// Only its first move is read, the one that lets things go on.
    half: bool,
    /// Too many hands to follow further: it keeps what it was worth, and counts as not read.
    shut: bool,
    plan: Option<Plan>,
    /// How likely it is among all that was found with it; and what it is worth as long as it is not read.
    odds: f64,
    lent: f64,
}
/// An end to be given an estimate: what an estimate asks of the hands of each side (`Parts`), and what has been read of it.
struct End {
    of: Pairs,
    asks: [u32; 2],
    /// Its worth as long as it has no estimate: that of the position it was found from.
    lent: f64,
    rows: Vec<Row>,
    /// Something was read since its grid was made.
    stale: bool,
}
/// What was read for a hand of mine (one of those an estimate tells apart), or for one nobody names (`ANY`): against a hand of
/// theirs nobody names, then against each. No number: not read.
struct Row {
    mine: u32,
    first: f64,
    read: Vec<f64>,
    /// Whether that is the precise estimate.
    sure: Vec<bool>,
}
impl End {
    fn row(&self, mine: u32) -> Option<&Row> {
        self.rows.iter().find(|r| r.mine == mine)
    }
    fn blank(&self) -> bool {
        self.rows.iter().all(|r| r.first.is_nan())
    }
}
/// Something left to read.
#[derive(Clone, Copy)]
enum What {
    /// The other moves of a position.
    Wide(u32),
    /// At an end, the first estimate for a hand of mine; or that against this hand of theirs.
    First(u32, u32),
    Pair(u32, u32, u32),
    /// The precise estimate of what has the quick one.
    Sure(u32, u32, u32),
}

/// A position, then by side the hands (a set of them, or one) and what is left of the list.
type Pairs = (u32, [u32; 2], [u32; 2]);
/// A hand nobody names: its odds are those of what is left of the list.
const ANY: u32 = u32::MAX;
/// The pairs of hands read at all the ends, at most: some eighty megabytes.
const CELLS: usize = 10_000_000;
/// My other hands are each followed when the ends have no more pairs of hands than this; else they are one hand nobody names.
const EACH: usize = 1_000_000;
/// What counts for a move much better read than another, or for the hands I do not hold, before what is behind.
const AFTER: f64 = 0.25;
/// How much better read is much.
const LEVEL: f64 = 0.05;
/// What a chance brings less often than this is only read when its turn comes.
const SELDOM: f64 = 0.03;
/// So much is put in order at a time.
const NEXT: usize = 5_000;
/// How often a move the plans leave out is read all the same.
const TRIES: f64 = 0.1;
/// The plans are improved so many times each time more is read, at most.
const BETWEEN: usize = 25;

/// The searches of this process and the threads that help them, all counted together: a table has one number of cores.
static BUSY: AtomicUsize = AtomicUsize::new(0);
/// So many threads more for a while.
struct Threads(usize);
impl Threads {
    /// As many as `cores` leaves; the search itself is counted (`Grid::new`).
    fn take(cores: usize) -> Self {
        let mut some = 0;
        let _ = BUSY.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |busy| {
            some = cores.saturating_sub(busy);
            Some(busy + some)
        });
        Self(some)
    }
}
impl Drop for Threads {
    fn drop(&mut self) {
        BUSY.fetch_sub(self.0, Ordering::Relaxed);
    }
}

pub struct Grid<'a> {
    /// This search, one of those at work.
    _own: Threads,
    reader: &'a Reader,
    table: Table<'a>,
    read: Reading,
    rounds: u8,
    hands: [Hands; 2],
    /// By side and rank, the cards nobody had shown at the start.
    all: [Vec<i64>; 2],
    /// By side and cell, the rank of the one name it has among those cards. None: several, and a card of it has no name.
    only: [Vec<Option<usize>>; 2],
    nodes: Vec<Node>,
    left: VecDeque<u32>,
    known: FxHashMap<u64, u32>,
    ends: Vec<End>,
    grids: FxHashMap<Pairs, u32>,
    leaves: Vec<Leaf>,
    parts: Parts,
    /// By side and set of hands, what an estimate asks of them.
    asks: FxHashMap<(usize, u32), u32>,
    lends: f64,
    /// The estimates by what the leaf is given: these are kept when the hands are made again.
    values: [FxHashMap<MarkingKey, Option<f64>>; 2],
    /// By all that an estimate reads, for the positions that differ in nothing else. Both: the quick ones, then the precise.
    readings: [FxHashMap<u64, Option<f64>>; 2],
    asked: usize,
    tried: Vec<Marking>,
    /// By move at the start of the hand I hold, how much of what follows is read precisely, and how much quickly only.
    shares: Vec<[f64; 2]>,
    /// How much less and how much more each may be worth by what is not read.
    more: Vec<[f64; 2]>,
    /// How much of the ends the hands I do not hold come to is read: each of them named, and none but theirs.
    others: [f64; 2],
    /// What reading has changed so far, and what it took, as sums and numbers: a first estimate, a better one, the other moves of
    /// a position, a better one for a hand of mine nobody names, the precise one in the place of the quick one.
    change: [(f64, f64); 5],
    took: [(f64, f64); 5],
    /// The most that last one changed.
    furthest: f64,
    cells: usize,
    /// By side, the classes of hands of a position on average and at most, then the hands themselves.
    sizes: [[f64; 4]; 2],
    /// The positions just read with all their moves, and what each was worth before.
    widened: Vec<(u32, f64)>,
    older: Vec<(u32, f64)>,
    /// All my other hands are followed, however many: nothing else is left.
    each: bool,
    /// Nothing is left to read.
    done: bool,
    prior: [Vec<f64>; 2],
    /// Which of my hands is the one I hold.
    mine: usize,
    solved: Option<Solved>,
    stuck: Map<Sym, i64>,
    opened: usize,
    merged: usize,
    /// The pairs of hands given an estimate, and those it could not read.
    valued: [usize; 2],
    /// The names the hands of all the estimates may have, and the most of one.
    names: (usize, usize),
    /// What each thread keeps (`ahead`).
    workers: Vec<Shared>,
    unread: usize,
    /// Hands with no move where one is asked: not exact when it is not 0.
    lost: usize,
    again: usize,
    wasted: usize,
    /// Spent on the precise estimates, on the tree of hands, on the plans, on what is to be read next, on the quick estimates.
    seconds: [f64; 5],
}

impl<'a> Grid<'a> {
    pub fn new(net: Rc<Live>, reader: &'a Reader, root: &Marking, read: Reading) -> Self {
        let asked = reader.asked(root);
        let moves = Search::new(net, reader, &asked, read.rounds, None, Proven::default());
        BUSY.fetch_add(1, Ordering::Relaxed);
        Self {
            _own: Threads(1),
            reader,
            table: Table::new(moves, reader, read.alone),
            read,
            rounds: 0,
            hands: Default::default(),
            all: Default::default(),
            only: Default::default(),
            nodes: vec![],
            left: VecDeque::new(),
            known: FxHashMap::default(),
            ends: vec![],
            grids: FxHashMap::default(),
            leaves: vec![],
            parts: Parts::default(),
            asks: FxHashMap::default(),
            lends: 0.0,
            values: Default::default(),
            readings: Default::default(),
            asked: 0,
            tried: vec![],
            took: Default::default(),
            furthest: 0.0,
            cells: 0,
            sizes: Default::default(),
            others: Default::default(),
            widened: vec![],
            older: vec![],
            each: false,
            done: false,
            shares: vec![],
            more: vec![],
            change: Default::default(),
            prior: Default::default(),
            mine: 0,
            solved: None,
            stuck: Map::default(),
            opened: 0,
            merged: 0,
            valued: [0; 2],
            names: (0, 0),
            workers: vec![],
            unread: 0,
            lost: 0,
            again: 0,
            wasted: 0,
            seconds: [0.0; 5],
        }
    }

    /// Nothing read of the hands; the positions already read are kept. False: too many hands.
    fn begins(&mut self, new: bool) -> bool {
        if new {
            self.table.start(self.rounds);
        }
        let (root, cards, tops) = self.table.begins();
        (self.nodes, self.left, self.solved) = Default::default();
        (self.widened, self.older) = Default::default();
        (self.known, self.grids, self.stuck) = Default::default();
        (self.ends, self.leaves, self.parts, self.asks) = Default::default();
        (self.shares, self.lends, self.cells) = Default::default();
        (self.each, self.done) = (false, false);
        (self.opened, self.merged, self.lost) = (0, 0, 0);
        if new {
            (self.valued, self.unread, self.furthest) = ([0; 2], 0, 0.0);
            (self.values, self.readings, self.asked) = Default::default();
            self.names = (0, 0);
            (self.change, self.took) = Default::default();
        }
        let (mut sets, mut pools) = ([0; 2], [0; 2]);
        for i in 0..2 {
            let matters = std::mem::take(&mut self.hands[i].matters);
            let mut hands = Hands::new(&self.table.kinds[i], matters, self.table.depth, false);
            let [all, held] = &cards[i];
            let none = vec![0; held.len()];
            let size: i64 = held.iter().sum();
            let hidden = i64::from(self.table.seen(root).cards[i][0]) - size;
            // (what I know of my own cards is not known to them; what I know of theirs is counted as known to both)
            let dealt = match i == 0 && !self.read.alone {
                true => hands.deal(all, &none, size + hidden, Err(tops[i].len())),
                false => hands.deal(all, held, hidden, Ok(&tops[i])),
            };
            let Some((set, pool, prior)) = dealt else {
                return false;
            };
            if i == 0 {
                let mine = hands
                    .deal(all, held, hidden, Ok(&tops[i]))
                    .expect("one hand")
                    .0;
                let mine = hands.set(mine)[0];
                self.mine = hands
                    .set(set)
                    .iter()
                    .position(|c| *c == mine)
                    .expect("one of them");
            }
            (sets[i], pools[i], self.prior[i]) = (set, pool, prior);
            self.all[i].clone_from(all);
            let of = &hands;
            let ranks = |cell| (0..all.len()).filter(move |k| of.cell(*k) == cell);
            let only = (0..hands.cells()).map(|cell| {
                let mut there = ranks(cell).filter(|k| all[*k] > 0);
                match (there.next(), there.next()) {
                    (_, Some(_)) => None,
                    (one, _) => Some(one.unwrap_or(usize::from(hands.stands[cell]))),
                }
            });
            self.only[i] = only.collect();
            self.hands[i] = hands;
        }
        self.put(root, sets, pools, 0, 1.0);
        true
    }

    fn put(&mut self, at: u32, sets: [u32; 2], pools: [u32; 2], told: u64, odds: f64) -> u32 {
        let at = self.table.follow(at);
        let mut hasher = FxHasher::default();
        (at, sets, pools, told).hash(&mut hasher);
        let next = self.nodes.len() as u32;
        let id = *self.known.entry(hasher.finish()).or_insert(next);
        if id < next {
            self.merged += 1;
            self.nodes[id as usize].odds += odds;
            return id;
        }
        let here = self.table.seen(at);
        let kind = match here.over {
            Some(value) => Some(Kind::End(value)),
            None if here.last => {
                let next = self.ends.len() as u32;
                let id = *self.grids.entry((at, sets, pools)).or_insert(next);
                if id == next {
                    let asks = [0, 1].map(|i| self.asks_of(i, sets[i]));
                    self.ends.push(End {
                        of: (at, sets, pools),
                        asks,
                        lent: self.lends,
                        rows: vec![],
                        stale: true,
                    });
                    self.leaves.push(Leaf::default());
                }
                Some(Kind::Grid(id))
            }
            None => {
                self.left.push_back(id);
                None
            }
        };
        self.nodes.push(Node {
            at,
            sets,
            pools,
            told,
            kind,
            acts: vec![],
            half: false,
            shut: false,
            plan: None,
            odds,
            lent: self.lends,
        });
        id
    }

    /// What an estimate asks of the hands of this set: the cards that have a name, held or known on top.
    fn asks_of(&mut self, i: usize, set: u32) -> u32 {
        if let Some(known) = self.asks.get(&(i, set)) {
            return *known;
        }
        let _t = super::probe::Until("asks", Instant::now());
        let hands = &self.hands[i];
        let named = |cell: usize| self.only[i][cell].is_some();
        let marks = hands.set(set);
        let marks = marks.iter().map(|id| {
            let class = hands.class(*id);
            let mut hasher = FxHasher::default();
            let held = class.hand.iter().enumerate();
            held.filter(|(cell, _)| named(*cell))
                .for_each(|(_, n)| n.hash(&mut hasher));
            for (d, cell) in class.top.iter().enumerate() {
                (named(usize::from(*cell)).then_some(*cell), d).hash(&mut hasher);
            }
            hasher.finish()
        });
        let id = self.parts.by(marks);
        self.asks.insert((i, set), id);
        id
    }

    /// This pair of hands as the leaf is given it. A card whose cell has several names left in the list has one of them all the same:
    /// one position for each, and its odds. Only a hand that is not named at all, and a card known on top, stay without a name:
    /// their odds are those of the list.
    fn named(&self, pair: Pairs) -> Vec<(Marking, f64)> {
        let (at, classes, pools) = pair;
        let mut m = self.table.seen(at).at.clone();
        // (by cell, so many held out of these cards)
        let mut free: Vec<(usize, i64, Vec<usize>)> = vec![];
        for i in 0..2 {
            let hands = &self.hands[i];
            let (q, names) = (self.reader.player(i), self.reader.names(i));
            let class = (classes[i] != ANY).then(|| hands.class(classes[i]));
            for (k, copies) in self.all[i].iter().enumerate() {
                let (cell, [hand, library]) = (hands.cell(k), self.table.place(i, k));
                let held = class.map_or(0, |class| i64::from(class.hand[cell]));
                match self.only[i][cell] {
                    None => {
                        m.set(library, *copies as f64);
                        if held > 0 && *copies > 0 {
                            match free.iter_mut().find(|f| f.0 == 2 * cell + i) {
                                Some(of) => of.2.push(k),
                                None => free.push((2 * cell + i, held, vec![k])),
                            }
                        }
                        continue;
                    }
                    Some(one) if one != k => {
                        m.set(library, 0.0);
                        continue;
                    }
                    _ => {}
                }
                m.set(hand, held as f64);
                m.set(library, (hands.pool(pools[i])[cell] - held) as f64);
            }
            let top = class.map_or(&[][..], |class| &class.top);
            for (d, cell) in top.iter().enumerate() {
                let Some(one) = self.only[i][usize::from(*cell)] else {
                    continue;
                };
                let name = names[one];
                m.set(sym!("top:{q}:{}:{name}", d + 1), 1.0);
            }
        }
        let mut all = vec![(m, 1.0)];
        for (of, held, ranks) in free {
            let i = of % 2;
            let copies = |k: &usize| self.all[i][*k];
            let whole = ways(ranks.iter().map(copies).sum(), held);
            let mut ends: Vec<(Vec<i64>, i64, f64)> = vec![(vec![], held, 1.0 / whole)];
            for (n, k) in ranks.iter().enumerate() {
                let last = n + 1 == ranks.len();
                let more = ends.iter().flat_map(|(hand, left, p)| {
                    let least = if last { *left } else { 0 };
                    (least..=(*left).min(copies(k))).map(move |h| {
                        let hand = hand.iter().copied().chain([h]).collect();
                        (hand, left - h, p * ways(copies(k), h))
                    })
                });
                ends = more.collect();
            }
            let named = all.iter().flat_map(|(m, p)| {
                ends.iter().map(|(hand, _, q)| {
                    let mut m = m.clone();
                    for (k, h) in ranks.iter().zip(hand).filter(|x| *x.1 > 0) {
                        let [hand, library] = self.table.place(i, *k);
                        m.set(hand, *h as f64);
                        m.set(library, (copies(k) - h) as f64);
                    }
                    (m, p * q)
                })
            });
            all = named.collect();
        }
        all
    }
    fn estimate(&mut self, pair: Pairs, sure: bool) -> f64 {
        let began = Instant::now();
        self.asked += 1;
        let named = self.named(pair);
        self.names.0 += named.len();
        self.names.1 = self.names.1.max(named.len());
        let value = named.iter().map(|(m, p)| p * self.value(m, sure)).sum();
        self.seconds[if sure { 0 } else { 4 }] += began.elapsed().as_secs_f64();
        value
    }
    fn value(&mut self, m: &Marking, sure: bool) -> f64 {
        let which = usize::from(sure);
        let near = matches!(self.read.leaves, Leaves::Near | Leaves::NearBoth);
        let value = *self.values[which].entry(marking_key(m)).or_insert_with(|| {
            let reading = self.table.reading(m);
            *self.readings[which].entry(reading).or_insert_with(|| {
                let value = self.table.estimate(m, sure, near);
                self.unread += usize::from(value.is_none());
                self.valued[which] += 1;
                if self.valued[1 - which] == 0 {
                    self.tried.push(m.clone());
                }
                value
            })
        });
        value.unwrap_or(0.0)
    }

    /// What the first of these ask of the leaf, read by several threads as far as other searches leave some free (`Threads`): each
    /// finds its value then as it would have made it. How many of them.
    fn ahead(&mut self, order: &[(f32, What)]) -> usize {
        let threads = Threads::take(self.read.cores);
        if threads.0 == 0 {
            return 1;
        }
        let most = 8 * (threads.0 + 1);
        let began = Instant::now();
        let mut found: Vec<(bool, u64, Position)> = vec![];
        let mut n = 0;
        for (_, what) in order.iter().take(most) {
            let (l, mine, theirs, again) = match *what {
                What::Wide(_) => {
                    n += 1;
                    continue;
                }
                What::First(l, mine) => (l, mine, None, false),
                What::Pair(l, mine, theirs) => (l, mine, Some(theirs), false),
                What::Sure(l, mine, theirs) => (l, mine, Some(theirs), true),
            };
            n += 1;
            let sure = again || self.read.leaves == Leaves::Precise;
            for (m, _) in self.named(self.pair(l as usize, mine, theirs)) {
                let which = usize::from(sure);
                if self.values[which].contains_key(&marking_key(&m)) {
                    continue;
                }
                let reading = self.table.reading(&m);
                if !self.readings[which].contains_key(&reading)
                    && !found.iter().any(|f| (f.0, f.1) == (sure, reading))
                {
                    found.push((sure, reading, self.reader.position(&m)));
                }
            }
        }
        let next = AtomicUsize::new(0);
        self.workers.resize_with(threads.0 + 1, Default::default);
        let (found, near) = (
            &found,
            matches!(self.read.leaves, Leaves::Near | Leaves::NearBoth),
        );
        let work = |own: &mut Shared| {
            let mut out = vec![];
            while let Some((sure, reading, at)) = found.get(next.fetch_add(1, Ordering::Relaxed)) {
                out.push((*sure, *reading, own.value(at, *sure, near)));
            }
            out
        };
        let work = &work;
        let values = std::thread::scope(|scope| {
            let all: Vec<_> = self
                .workers
                .iter_mut()
                .map(|own| scope.spawn(move || work(own)))
                .collect();
            let all = all
                .into_iter()
                .flat_map(|t| t.join().expect("no estimate stops"));
            all.collect::<Vec<_>>()
        });
        for (sure, reading, value) in values {
            let which = usize::from(sure);
            self.unread += usize::from(value.is_none());
            self.valued[which] += 1;
            self.readings[which].insert(reading, value);
        }
        self.seconds[0] += began.elapsed().as_secs_f64();
        n.max(1)
    }

    fn shown(&self, i: usize) -> bool {
        i == 0 && self.read.alone
    }
    /// What the other side hears of a choice, added to what was heard before; nothing when its player hides nothing.
    fn hears(&self, id: u32, side: usize, said: Sym) -> u64 {
        let node = &self.nodes[id as usize];
        if self.shown(side) || self.hands[side].set(node.sets[side]).len() < 2 {
            return node.told;
        }
        let mut hasher = FxHasher::default();
        (node.at, node.pools, node.told, said).hash(&mut hasher);
        hasher.finish()
    }
    fn stays(&self, id: u32, i: usize) -> Rc<Vec<Went>> {
        let node = &self.nodes[id as usize];
        Rc::new(vec![Went {
            event: 0,
            set: node.sets[i],
            pool: node.pools[i],
            by: None,
        }])
    }
    fn happens(&mut self, id: u32, i: usize, events: Vec<Event>) -> Rc<Vec<Went>> {
        let node = &self.nodes[id as usize];
        let (set, pool, split) = (node.sets[i], node.pools[i], self.shown(i));
        self.hands[i].after(set, pool, events, split)
    }
    fn edges(&mut self, id: u32, at: u32, both: [&[Went]; 2], told: u64) -> Vec<Edge> {
        let (odds, sets) = (self.nodes[id as usize].odds, self.nodes[id as usize].sets);
        let share = [0, 1].map(|i| 1.0 / self.hands[i].set(sets[i]).len() as f64);
        // (a hand that cannot make a move is no less likely for it: only a chance is)
        let comes = |i: usize, went: &Went| match &went.by {
            Some(by) if by.by.iter().any(|p| *p < 1.0) => by.by.iter().sum::<f64>() * share[i],
            _ => 1.0,
        };
        let _t = super::probe::Until("edges", Instant::now());
        let mut out = vec![];
        for a in both[0] {
            for b in both[1] {
                let odds = odds * comes(0, a) * comes(1, b);
                let to = self.put(at, [a.set, b.set], [a.pool, b.pool], told, odds);
                out.push(Edge {
                    to,
                    by: [a.by.clone(), b.by.clone()],
                });
            }
        }
        out
    }
    /// The edges of a move of the net: to the first of its ends each pair of hands can come to.
    fn leads(
        &mut self,
        id: u32,
        to: &To,
        told: u64,
        also: &[Vec<Change>; 2],
        not: &[Vec<Change>; 2],
    ) -> Vec<Edge> {
        let both = [0, 1].map(|i| {
            let change = to.change[i].clone();
            if change == Change::default() && also[i].is_empty() && not[i].is_empty() {
                return self.stays(id, i);
            }
            let (also, not) = (also[i].clone(), not[i].clone());
            self.happens(id, i, vec![Event::Do { change, also, not }])
        });
        let mut out = self.edges(id, to.at, [&both[0], &both[1]], told);
        let asks = |i: usize| {
            let change = &to.change[i];
            let (needs, looks) = (change.needs.clone(), change.looks.clone());
            (!needs.is_empty() || !looks.is_empty()).then(|| Change {
                needs,
                looks,
                ..Change::default()
            })
        };
        if let Some(or) = &to.or {
            let first = asks(0);
            if let Some(change) = &first {
                let mut not = not.clone();
                not[0].push(change.clone());
                out.extend(self.leads(id, or, told, also, &not));
            }
            if let Some(change) = asks(1) {
                let (mut also, mut not) = (also.clone(), not.clone());
                also[0].extend(first);
                not[1].push(change);
                out.extend(self.leads(id, or, told, &also, &not));
            }
        }
        out
    }

    /// `wide`: all the moves. Else only the first one where there are others: it says what comes when nobody does more.
    fn open(&mut self, id: u32, wide: bool) {
        self.opened += 1;
        let mut half = false;
        let (at, pools) = (self.nodes[id as usize].at, self.nodes[id as usize].pools);
        let step = self.table.step(at);
        const NONE: [Vec<Change>; 2] = [vec![], vec![]];
        let told = self.nodes[id as usize].told;
        let mut acts: Vec<Act> = vec![];
        let mut whose = None;
        let pair = |i: usize, own: Rc<Vec<Went>>, other: Rc<Vec<Went>>| {
            if i == 0 { [own, other] } else { [other, own] }
        };
        match &*step {
            Step::Stuck(place) => {
                *self.stuck.entry(*place).or_insert(0) += 1;
                // (not read by this search: it keeps what it was worth, and is not counted as read)
                let node = &mut self.nodes[id as usize];
                node.kind = Some(Kind::End(self.lends));
                (node.half, node.shut) = (true, true);
                return;
            }
            Step::On(to) => acts.push(Act {
                name: sym!("on"),
                edges: self.leads(id, to, told, &NONE, &NONE),
            }),
            Step::Choice { side, moves, quiet } => {
                whose = Some(*side);
                let paid = |needs: &Cards| Change {
                    needs: needs.clone(),
                    ..Change::default()
                };
                let first = moves.first().is_some_and(|m| {
                    let free = |c: &Change| c.needs.is_empty() && c.looks.is_empty();
                    m.unless.is_empty() && m.to.or.is_none() && m.to.change.iter().all(free)
                });
                for one in moves.iter().skip(1).filter(|_| first && !wide) {
                    let event = Event::Do {
                        change: one.to.change[*side].clone(),
                        also: vec![],
                        not: one.unless.iter().map(paid).collect(),
                    };
                    half |= one.to.or.is_some() || !self.happens(id, *side, vec![event]).is_empty();
                }
                for one in moves.iter().take(if half { 1 } else { usize::MAX }) {
                    let told = if moves.len() > 1 {
                        self.hears(id, *side, one.name)
                    } else {
                        told
                    };
                    let mut not = NONE;
                    not[*side].extend(one.unless.iter().map(paid));
                    let edges = self.leads(id, &one.to, told, &NONE, &not);
                    acts.push(Act {
                        name: one.name,
                        edges,
                    });
                }
                acts.retain(|a| !a.edges.is_empty());
                if let (Some(quiet), true) = (quiet, self.shown(*side) && acts.len() < 2 && !half) {
                    acts = vec![Act {
                        name: sym!("on"),
                        edges: self.leads(id, quiet, told, &NONE, &NONE),
                    }];
                }
            }
            Step::Draw(i, to) | Step::Look(i, to, _) => {
                let event = match &*step {
                    Step::Look(_, _, orders) => Event::Look(*orders),
                    _ => Event::Draw,
                };
                let both = pair(*i, self.happens(id, *i, vec![event]), self.stays(id, 1 - i));
                let edges = self.edges(id, *to, [&both[0], &both[1]], told);
                acts.push(Act {
                    name: sym!("a card"),
                    edges,
                });
            }
            Step::Mill(i, kinds) | Step::Lose(i, How::Seen, kinds) => {
                let gives = matches!(&*step, Step::Lose(..));
                let mut edges = vec![];
                for cell in 0..self.hands[*i].cells() {
                    let (kind, rank) = (self.hands[*i].kinds[cell], self.hands[*i].stands[cell]);
                    let to = match &kinds[..] {
                        [only] => Some(only.1),
                        _ => kinds.iter().find(|k| k.0 == kind).map(|k| k.1),
                    };
                    let (Some(to), true) = (to, self.hands[*i].pool(pools[*i])[cell] > 0) else {
                        continue;
                    };
                    let name = self.reader.names(*i)[usize::from(rank)];
                    let event = if gives {
                        Event::Lose(cell as u8, true)
                    } else {
                        Event::Mill(cell as u8)
                    };
                    let told = if gives {
                        self.hears(id, *i, name)
                    } else {
                        told
                    };
                    let both = pair(*i, self.happens(id, *i, vec![event]), self.stays(id, 1 - i));
                    let more = self.edges(id, to, [&both[0], &both[1]], told);
                    if gives && !more.is_empty() {
                        acts.push(Act { name, edges: more });
                    } else {
                        edges.extend(more);
                    }
                }
                if gives {
                    whose = Some(*i);
                } else {
                    acts.push(Act {
                        name: sym!("a card"),
                        edges,
                    });
                }
            }
            Step::Lose(i, How::Back, _) | Step::Put(i, _) | Step::Order(i, _, _) => {
                whose = Some(*i);
                let node = &self.nodes[id as usize];
                let there = self.hands[*i].set(node.sets[*i])[0];
                let ways = orders(self.hands[*i].class(there).top.len());
                let cells = 0..self.hands[*i].cells() as u8;
                let (to, said, events): (u32, &str, Vec<Event>) = match &*step {
                    Step::Lose(_, _, to) => (
                        to[0].1,
                        "puts a card back",
                        cells.map(|c| Event::Lose(c, false)).collect(),
                    ),
                    Step::Put(_, to) => (*to, "puts a card back", cells.map(Event::Put).collect()),
                    Step::Order(_, to, _) => (
                        *to,
                        "an order",
                        ways.into_iter().map(Event::Order).collect(),
                    ),
                    _ => unreachable!("one of the three"),
                };
                let heard = self.hears(id, *i, sym!("{said}"));
                let wents = self.happens(id, *i, events);
                for went in wents.iter() {
                    let both = pair(*i, Rc::new(vec![went.clone()]), self.stays(id, 1 - i));
                    let edges = self.edges(id, to, [&both[0], &both[1]], heard);
                    acts.push(Act {
                        name: sym!("{said} {}", went.event),
                        edges,
                    });
                }
                if let Step::Order(_, _, Some(shuffled)) = &*step {
                    let heard = self.hears(id, *i, sym!("shuffle"));
                    let change = Change {
                        top: Top::Gone,
                        ..Change::default()
                    };
                    let (also, not) = (vec![], vec![]);
                    let own = self.happens(id, *i, vec![Event::Do { change, also, not }]);
                    let both = pair(*i, own, self.stays(id, 1 - i));
                    let edges = self.edges(id, *shuffled, [&both[0], &both[1]], heard);
                    acts.push(Act {
                        name: sym!("shuffle"),
                        edges,
                    });
                }
            }
        }
        if self.hands.iter().any(|h| h.crowd) {
            self.hands.iter_mut().for_each(|h| h.crowd = false);

            *self
                .stuck
                .entry(sym!("too many hands after a card"))
                .or_insert(0) += 1;
            let node = &mut self.nodes[id as usize];
            node.kind = node.kind.take().or(Some(Kind::End(self.lends)));
            (node.half, node.shut) = (true, true);
            return;
        }
        // (each hand has a move, or something happens to it)
        for i in 0..2 {
            let size = self.hands[i].set(self.nodes[id as usize].sets[i]).len();
            let mut edges = acts.iter().flat_map(|a| &a.edges);
            if edges.any(|e| e.by[i].is_none()) {
                continue;
            }
            let mut met = vec![false; size];
            for edge in acts.iter().flat_map(|a| &a.edges) {
                match &edge.by[i] {
                    None => met.iter_mut().for_each(|m| *m = true),
                    Some(by) => by.from.iter().for_each(|c| met[*c as usize] = true),
                }
            }
            self.lost += met.iter().filter(|m| !**m).count();
        }
        let node = &mut self.nodes[id as usize];
        node.kind = Some(match whose {
            _ if acts.is_empty() => Kind::End(0.0),
            Some(side) if acts.len() > 1 => Kind::Choice(side),
            _ => Kind::Chance,
        });
        node.acts = acts;
        node.half = half;
    }

    /// Reads up to this horizon what counts most first, until `stop` comes or all is read (`done`). A position nobody has read all
    /// the moves of is worth what comes when nobody does more: the estimate at the end of it. False: nothing can be said.
    pub fn reads(&mut self, rounds: u8, stop: &dyn Fn() -> bool, late: &dyn Fn() -> bool) -> bool {
        self.rounds = rounds;
        (self.again, self.wasted) = (0, 0);
        let mut more = self.begins(true);
        let mut spent = 0.0;
        while more {
            if !self.follows(late) {
                return false;
            }
            if self.hands.iter().any(|h| h.more) {
                self.again += 1;
                self.wasted += self.opened;
                more = self.begins(false);
                continue;
            }
            let began = Instant::now();
            if self.parts.full() {
                self.parts = Parts::default();
                self.asks.clear();
                for l in 0..self.ends.len() {
                    let sets = self.ends[l].of.1;
                    self.ends[l].asks = [0, 1].map(|i| self.asks_of(i, sets[i]));
                    self.ends[l].stale = true;
                }
            }
            super::probe::timed("lays", || self.lays());
            let given = self.nodes.iter().map(|n| Given {
                kind: n.kind.clone().unwrap_or(Kind::End(n.lent)),
                hands: [0, 1].map(|i| self.hands[i].set(n.sets[i]).len()),
                acts: n.acts.iter().map(|a| &a.edges[..]).collect(),
                half: n.half || n.kind.is_none(),
                plan: n.plan.as_ref(),
            });
            let given: Vec<Given> = given.collect();
            let prior = [&self.prior[0][..], &self.prior[1]];
            let one = Instant::now();
            let mut plans = Plans::new(&given, prior, &self.leaves, &mut self.parts);
            super::probe::add("plans new", one.elapsed().as_secs_f64());
            drop(given);
            self.sizes = plans.sizes();
            let mine = self.parts.get(plans.starts()).of[self.mine] as usize;
            // (less on the plans than on reading)
            let share = f64::max(0.05, 0.25 * spent);
            let hurry = || began.elapsed().as_secs_f64() > share || stop() || late();
            let one = Instant::now();
            let mut solved = plans.solve(&self.leaves, mine, BETWEEN, &hurry);
            super::probe::add("plans solve", one.elapsed().as_secs_f64());
            super::probe::add("n rounds", solved.rounds as f64);
            // (what a new move leads to has its first estimates one reading later)
            let before = std::mem::replace(&mut self.older, std::mem::take(&mut self.widened));
            for (id, before) in before {
                let now = f64::from(solved.worth[id as usize]);
                if !now.is_nan() {
                    self.change[2] = (
                        self.change[2].0 + (now - before).abs(),
                        self.change[2].1 + 1.0,
                    );
                }
            }
            self.shares = vec![[0.0; 2]; self.nodes[0].acts.len().max(1)];
            self.more = vec![[2.0; 2]; self.shares.len()];
            self.solved = Some(solved);
            self.reads_shares(&mut plans);
            self.seconds[2] += began.elapsed().as_secs_f64();
            let began = Instant::now();
            let mut order = self.order(&mut plans);
            if order.is_empty() && !std::mem::replace(&mut self.each, true) {
                order = self.order(&mut plans);
            }
            self.seconds[3] += began.elapsed().as_secs_f64();
            self.done = order.is_empty() && !self.nodes.iter().any(|n| n.shut);
            if order.is_empty() || stop() {
                let began = Instant::now();
                solved = super::probe::timed("plans last", || {
                    plans.solve(&self.leaves, mine, usize::MAX, late)
                });
                self.solved = Some(solved);
                self.reads_shares(&mut plans);
                self.seconds[2] += began.elapsed().as_secs_f64();
                return true;
            }
            for (id, plan) in plans.found(&self.parts) {
                self.nodes[id as usize].plan = Some(plan);
            }
            drop(plans);
            let share = f64::max(0.05, 0.5 * spent);
            let began = Instant::now();
            let mut ready = 0;
            for (n, (_, what)) in order.iter().enumerate() {
                if began.elapsed().as_secs_f64() > share
                    || stop()
                    || self.hands.iter().any(|h| h.more)
                {
                    break;
                }
                if self.read.cores > 1 && n >= ready {
                    ready = n + self.ahead(&order[n..]);
                }
                let one = Instant::now();
                let what = match *what {
                    What::Wide(id) => self.widens(id, late),
                    What::First(end, mine) => self.values(end as usize, mine, None, false),
                    What::Pair(end, mine, theirs) => {
                        self.values(end as usize, mine, Some(theirs), false)
                    }
                    What::Sure(end, mine, theirs) => {
                        self.values(end as usize, mine, Some(theirs), true)
                    }
                };
                self.took[what] = (
                    self.took[what].0 + one.elapsed().as_secs_f64(),
                    self.took[what].1 + 1.0,
                );
            }
            spent += began.elapsed().as_secs_f64();
        }
        *self.stuck.entry(sym!("too many hands")).or_insert(0) += 1;
        false
    }

    /// Goes on to the end from all the positions just found.
    fn follows(&mut self, late: &dyn Fn() -> bool) -> bool {
        let began = Instant::now();
        let before = self.table.seconds;
        while let Some(id) = self.left.pop_front() {
            if self.nodes[id as usize].odds < SELDOM {
                continue;
            }
            if late() {
                return false;
            }
            self.open(id, false);
            if self.hands.iter().any(|h| h.more) {
                break;
            }
        }
        self.seconds[1] += began.elapsed().as_secs_f64() - (self.table.seconds - before);
        true
    }
    /// All the moves of a position of which one was read; or that one, when none was.
    fn widens(&mut self, id: u32, late: &dyn Fn() -> bool) -> usize {
        let worth = self
            .solved
            .as_ref()
            .map_or(f32::NAN, |s| s.worth[id as usize]);
        if !worth.is_nan() {
            self.lends = f64::from(worth);
            self.widened.push((id, self.lends));
        }
        let node = &mut self.nodes[id as usize];
        node.odds = 1.0;
        let wide = node.kind.is_some();
        self.open(id, wide);
        self.follows(late);
        2
    }

    /// The grids of the ends of which something was read: the hands with which an end is worth the same are one there.
    fn lays(&mut self) {
        let bits = |of: &mut dyn Iterator<Item = f64>| {
            let mut hasher = FxHasher::default();
            of.for_each(|v| v.to_bits().hash(&mut hasher));
            hasher.finish()
        };
        for (end, leaf) in self.ends.iter_mut().zip(&mut self.leaves) {
            if !std::mem::take(&mut end.stale) {
                continue;
            }
            let any = end.row(ANY);
            // (as near to these two hands as has been read)
            let worth = |row: Option<&Row>, theirs: usize| {
                let of = |row: Option<&Row>| {
                    let row = row?;
                    let read = row.read.get(theirs).copied().unwrap_or(f64::NAN);
                    [read, row.first].into_iter().find(|v| !v.is_nan())
                };
                of(row).or_else(|| of(any)).unwrap_or(end.lent)
            };
            let [mine, theirs] = end.asks.map(|p| self.parts.size(p));
            let mut rows: Vec<Option<&Row>> = vec![any; mine];
            for row in end.rows.iter().filter(|r| r.mine != ANY) {
                rows[row.mine as usize] = Some(row);
            }
            let read = end.rows.iter().any(|r| !r.read.is_empty());
            let hers: Vec<u64> = (0..theirs)
                .map(|t| {
                    let all = end.rows.iter().map(|r| worth(Some(r), t));
                    bits(&mut all.take(if read { usize::MAX } else { 0 }))
                })
                .collect();
            let rest = bits(&mut (0..theirs).map(|t| worth(any, t)));
            let mut own = vec![rest; mine];
            for row in end.rows.iter().filter(|r| r.mine != ANY) {
                own[row.mine as usize] = bits(&mut (0..theirs).map(|t| worth(Some(row), t)));
            }
            leaf.part = [
                self.parts.merge(end.asks[0], &own),
                self.parts.merge(end.asks[1], &hers),
            ];
            let first = [0, 1].map(|i| {
                let asks = &self.parts.get(end.asks[i]).of;
                let firsts = self.parts.get(leaf.part[i]).firsts.iter();
                firsts
                    .map(|h| asks[*h as usize] as usize)
                    .collect::<Vec<usize>>()
            });
            leaf.worth.clear();
            for h in &first[0] {
                leaf.worth
                    .extend(first[1].iter().map(|t| worth(rows[*h], *t)));
            }
        }
    }

    /// Whether a later horizon has nothing to add, or is not to be read yet.
    pub fn over(&self) -> bool {
        !self.done || (self.ends.is_empty() && self.stuck.is_empty())
    }
    /// How much of what follows my moves is read, the least of those that may still be the best.
    pub fn share(&self) -> f64 {
        self.least()[0] + self.least()[1]
    }
    /// The same, precisely and quickly.
    fn least(&self) -> [f64; 2] {
        let all = self.contenders().into_iter().map(|a| self.shares[a]);
        all.min_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])))
            .unwrap_or([1.0, 0.0])
    }

    /// The moves of the hand I hold that may still be the best one: the most it can be is not under the least of another, by the
    /// present plans.
    fn contenders(&self) -> Vec<usize> {
        let Some(solved) = &self.solved else {
            return vec![];
        };
        if solved.moves.is_empty() {
            return vec![0];
        }
        let of = |a: usize, k: usize, sign: f64| solved.moves[a].1 + sign * self.more[a][k];
        let there: Vec<usize> = (0..solved.moves.len())
            .filter(|a| !solved.moves[*a].1.is_nan())
            .collect();
        let best = there
            .iter()
            .map(|a| of(*a, 0, -1.0))
            .fold(f64::NEG_INFINITY, f64::max);
        there
            .into_iter()
            .filter(|a| of(*a, 1, 1.0) >= best)
            .collect()
    }

    /// What an estimate makes of these odds of theirs, hand by hand.
    fn hers(&self, end: &End, theirs: &[f64]) -> Vec<f64> {
        let part = self.parts.get(end.asks[1]);
        let mut out = vec![0.0; part.firsts.len()];
        part.of
            .iter()
            .zip(theirs)
            .for_each(|(c, p)| out[*c as usize] += p);
        out
    }
    /// My hands but the one I hold, when there are and when each can be followed.
    fn others(&self) -> Option<Vec<f64>> {
        let left = 1.0 - self.prior[0][self.mine];
        let pairs = self.ends.iter().map(|e| {
            let [mine, theirs] = e.asks.map(|p| self.parts.size(p));
            mine * theirs
        });
        (left > 1e-12 && (self.each || pairs.sum::<usize>() <= EACH)).then(|| {
            let mut all: Vec<f64> = self.prior[0].iter().map(|p| p / left).collect();
            all[self.mine] = 0.0;
            all
        })
    }

    fn reads_shares(&mut self, plans: &mut Plans) {
        let acts: Vec<usize> = (0..self.shares.len()).collect();
        let n = acts.len();
        let (mut read, mut left, mut more) = (vec![[0.0; 2]; n], vec![0.0; n], vec![[0.0; 2]; n]);
        // (how far a quick estimate is from the precise one, by those that have both: won less lost)
        let (sum, both) = self.change[4];
        let off = if both > 0.0 { sum / both } else { 2.0 };
        let (mut any, mut named, mut each) = (0.0, 0.0, 0.0);
        let others = self.others();
        let walk = Walk {
            prior: &self.prior[1],
            mine: self.mine,
            acts: &acts,
            others: others.as_deref(),
            tries: 0.0,
        };
        plans.walks(&self.parts, &walk, &mut |met| match met {
            Met::Half(..) => {}
            Met::Over(clear) => read.iter_mut().zip(clear).for_each(|(r, c)| r[0] += c),
            Met::End(there) => {
                let end = &self.ends[there.leaf as usize];
                let hers = self.hers(end, there.theirs);
                let asks = self.parts.get(end.asks[0]);
                let is = |row: Option<&Row>, t: usize| {
                    row.is_some_and(|r| r.read.get(t).is_some_and(|v| !v.is_nan()))
                };
                let all: f64 = hers.iter().sum();
                let rest = end.row(if asks.firsts.len() > 1 { ANY } else { 0 });
                any += there.any * all;
                let seen = |row| {
                    let hers = hers.iter().enumerate().filter(|(t, _)| is(row, *t));
                    hers.map(|(_, q)| q).sum::<f64>()
                };
                named += there.any * seen(rest);
                for (l, (mine, clear)) in there.mine.iter().zip(there.clear).enumerate() {
                    for (hand, p) in mine {
                        let row = end.row(asks.of[*hand as usize]);
                        if l == n {
                            each += p * seen(row);
                            continue;
                        }
                        for (t, q) in hers.iter().enumerate().filter(|q| *q.1 > 0.0) {
                            let odds = clear * p * q;
                            if is(row, t) {
                                let sure = row.is_some_and(|r| r.sure[t]);
                                read[l][usize::from(!sure)] += odds;
                                if !sure
                                    && matches!(self.read.leaves, Leaves::Both | Leaves::NearBoth)
                                {
                                    more[l].iter_mut().for_each(|m| *m += odds * off);
                                }
                                continue;
                            }
                            let near =
                                |row: Option<&Row>| row.map(|r| r.first).filter(|v| !v.is_nan());
                            let worth = near(row).or_else(|| near(rest)).unwrap_or(end.lent);
                            left[l] += odds;
                            more[l][0] += odds * (worth + 1.0);
                            more[l][1] += odds * (1.0 - worth);
                        }
                    }
                }
            }
        });
        // (what lies past something read by halves may be anything)
        for l in 0..n {
            let past = 2.0 * (1.0 - read[l][0] - read[l][1] - left[l]).max(0.0);
            more[l].iter_mut().for_each(|m| *m += past);
        }
        (self.shares, self.more) = (read, more);
        self.others = [each, named / f64::max(any, 1e-12)];
    }

    /// What is left to read, first what can still change most which of my moves is the best: the odds to come there after the move
    /// that leads there most, times what reading such a thing has changed so far, by the time it took. The moves that may be the
    /// best are kept as well read as one another.
    fn order(&mut self, plans: &mut Plans) -> Vec<(f32, What)> {
        let acts = self.contenders();
        let share = |a: &usize| self.shares[*a][0] + self.shares[*a][1];
        let least = acts.iter().map(share).fold(1.0, f64::min);
        let mut counts: Vec<f64> = acts
            .iter()
            .map(|a| if share(a) > least + LEVEL { AFTER } else { 1.0 })
            .collect();
        counts.push(AFTER);
        let leads = counts.len();
        // (by end and hand of mine, then by lead and hand of theirs)
        let mut due: FxHashMap<(u32, u32), Vec<f64>> = FxHashMap::default();
        let mut halves = vec![0.0f64; self.nodes.len()];
        let others = self.others();
        let walk = Walk {
            prior: &self.prior[1],
            mine: self.mine,
            acts: &acts,
            others: others.as_deref(),
            tries: TRIES,
        };
        plans.walks(&self.parts, &walk, &mut |met| match met {
            Met::Over(_) => {}
            Met::Half(id, odds, any) => {
                let most = odds.iter().zip(&counts).map(|(o, c)| o * c);
                halves[id as usize] = most.fold(AFTER * any, f64::max);
            }
            Met::End(there) => {
                let end = &self.ends[there.leaf as usize];
                let hers = self.hers(end, there.theirs);
                let asks = self.parts.get(end.asks[0]);
                let mut adds = |mine: u32, l: usize, p: f64| {
                    let of = due.entry((there.leaf, mine));
                    let of = of.or_insert_with(|| vec![0.0; leads * hers.len()]);
                    let of = &mut of[l * hers.len()..][..hers.len()];
                    of.iter_mut().zip(&hers).for_each(|(o, q)| *o += p * q);
                };
                for (l, mine) in there.mine.iter().enumerate() {
                    for (hand, p) in mine {
                        adds(asks.of[*hand as usize], l, *p);
                    }
                }
                if asks.firsts.len() > 1 && there.any > 0.0 && others.is_none() {
                    adds(ANY, leads - 1, there.any);
                }
            }
        });
        // (as if each had once changed everything: a few that changed nothing do not say that none ever will)
        let gain = [0, 1, 2, 3, 4].map(|k| {
            let ((change, n), (took, times)) = (self.change[k], self.took[k]);
            (change + 1.0) / (n + 1.0) / ((took + 1e-3) / (times + 1.0))
        });
        let mut order: Vec<(f32, What)> = vec![];
        for ((l, mine), odds) in due {
            let end = &self.ends[l as usize];
            let size = odds.len() / leads;
            let most = |t: usize| {
                let all = odds[t..].iter().step_by(size).zip(&counts);
                all.map(|(o, c)| o * c).fold(0.0, f64::max)
            };
            let row = end.row(mine);
            let Some(row) = row.filter(|r| !r.first.is_nan()) else {
                let all: f64 = (0..size).map(most).sum();
                order.push(((gain[0] * all) as f32, What::First(l, mine)));
                continue;
            };
            // (a move already chosen is not made better)
            let sure =
                matches!(self.read.leaves, Leaves::Both | Leaves::NearBoth) && acts.len() > 1;
            for t in (0..row.sure.len()).filter(|t| sure && !row.sure[*t] && !row.read[*t].is_nan())
            {
                let odds = most(t);
                if odds > 0.0 {
                    order.push(((gain[4] * odds) as f32, What::Sure(l, mine, t as u32)));
                }
            }
            let gain = if mine == ANY { gain[3] } else { gain[1] };
            for t in (0..size).filter(|t| row.read.get(*t).is_none_or(|v| v.is_nan())) {
                let odds = most(t);
                if odds > 0.0 {
                    order.push(((gain * odds) as f32, What::Pair(l, mine, t as u32)));
                }
            }
        }
        // (what I do now is first worth what comes when I do nothing)
        let root = self.nodes[0].half;
        let first = root && self.ends.iter().any(End::blank);
        let half = self.nodes.iter().enumerate();
        let mut half = half.filter(|n| (n.1.half || n.1.kind.is_none()) && !n.1.shut);
        if self.cells < CELLS && self.nodes.len() < self.read.positions {
            let half = half.filter(|_| !first);
            order
                .extend(half.map(|(id, _)| ((gain[2] * halves[id]) as f32, What::Wide(id as u32))));
        } else if half.next().is_some() {
            *self.stuck.entry(sym!("too many positions")).or_insert(0) = 1;
        }
        // (and then my moves are found before anything else is read)
        if let Some(moves) = order
            .iter_mut()
            .find(|o| root && matches!(o.1, What::Wide(0)))
        {
            moves.0 = f32::INFINITY;
        }
        if order.len() > NEXT {
            order.select_nth_unstable_by(NEXT, |a, b| b.0.total_cmp(&a.0));
            order.truncate(NEXT);
        }
        order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        order
    }

    /// The hands of an end these two classes stand for.
    fn pair(&self, l: usize, mine: u32, theirs: Option<u32>) -> Pairs {
        let end = &self.ends[l];
        let ((at, sets, pools), size) = (end.of, self.parts.size(end.asks[1]));
        let named = |i: usize, class: u32| {
            let first = self.parts.get(end.asks[i]).firsts[class as usize];
            self.hands[i].set(sets[i])[first as usize]
        };
        let theirs = theirs.or((size == 1).then_some(0));
        let mine = if mine == ANY { ANY } else { named(0, mine) };
        (at, [mine, theirs.map_or(ANY, |t| named(1, t))], pools)
    }
    /// The estimate at an end for this hand of mine and this one of theirs, or the first one; `sure`: the precise one instead of
    /// the quick one it has.
    fn values(&mut self, l: usize, mine: u32, theirs: Option<u32>, sure: bool) -> usize {
        let size = self.parts.size(self.ends[l].asks[1]);
        // (one hand of theirs: nothing to be rough about)
        let theirs = theirs.or((size == 1).then_some(0));
        let pair = self.pair(l, mine, theirs);
        let again = sure;
        let sure = sure || self.read.leaves == Leaves::Precise;
        let value = self.estimate(pair, sure);
        let end = &mut self.ends[l];
        end.stale = true;
        let was = |row: &Row| {
            if row.first.is_nan() {
                end.lent
            } else {
                row.first
            }
        };
        let before = match (again, end.row(mine), theirs) {
            (true, Some(row), Some(theirs)) => row.read[theirs as usize],
            _ => end.row(mine).or(end.row(ANY)).map_or(end.lent, was),
        };
        let at = end.rows.iter().position(|r| r.mine == mine);
        let at = at.unwrap_or_else(|| {
            end.rows.push(Row {
                mine,
                first: f64::NAN,
                read: vec![],
                sure: vec![],
            });
            end.rows.len() - 1
        });
        let row = &mut end.rows[at];
        let kind = match row.first.is_nan() {
            _ if again => 4,
            true => 0,
            false if mine == ANY => 3,
            false => 1,
        };
        if kind == 0 {
            row.first = value;
        }
        if let Some(theirs) = theirs {
            if row.read.is_empty() {
                row.read = vec![f64::NAN; size];
                row.sure = vec![false; size];
                self.cells += size;
            }
            row.read[theirs as usize] = value;
            row.sure[theirs as usize] = sure;
        }
        if again {
            self.furthest = self.furthest.max((value - before).abs());
        }
        let change = &mut self.change[kind];
        *change = (change.0 + (value - before).abs(), change.1 + 1.0);
        kind
    }

    /// My moves with my real hand, the best first: the odds my plan gives each, and my chance to win after it, answering their plan the
    /// best I can; and how much of what follows is read.
    pub fn moves(&self) -> Vec<(Sym, f64, f64, [f64; 2])> {
        let (Some(solved), Some(root)) = (&self.solved, self.nodes.first()) else {
            return vec![];
        };
        let all = root.acts.iter().zip(&solved.moves).zip(&self.shares);
        let all = all.filter(|((_, (_, value)), _)| !value.is_nan());
        let mut out: Vec<(Sym, f64, f64, [f64; 2])> = all
            .map(|((act, (odds, value)), read)| (act.name, *odds, (value + 1.0) / 2.0, *read))
            .collect();
        out.sort_by(|a, b| b.2.total_cmp(&a.2));
        out
    }

    /// (measure, not kept)
    fn measured(&self) -> Ir {
        use super::probe;
        let say = |of: Vec<(&'static str, f64, u64)>| {
            Ir::map(
                of.into_iter()
                    .map(|(n, s, k)| {
                        (
                            Sym::from(n),
                            Ir::list(vec![Ir::from(1e3 * s), Ir::from(k as i64)]),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let search = say(probe::take());
        let every = (self.tried.len() / 300).max(1);
        let some: Vec<&Marking> = self.tried.iter().step_by(every).collect();
        let mut out = vec![
            ("search".into(), search),
            ("n".into(), Ir::from(some.len() as i64)),
        ];
        let mut values = vec![];
        for (k, name) in [
            "old",
            "new",
            "old alone",
            "new alone",
            "rough",
            "rough alone",
            "rough fine",
            "fine rough",
            "rough near",
        ]
        .into_iter()
        .enumerate()
        {
            if k == 3 && some.len() > 150 {
                continue;
            }
            self.reader.forget();
            let v: Vec<Ir> = some
                .iter()
                .map(|m| {
                    self.reader
                        .probed(m, k as u8)
                        .map_or(Ir::Null, |v| Ir::from((1e4 * v).round() / 1e4))
                })
                .collect();
            if ![2, 3, 5].contains(&k) {
                values.push(Ir::list(vec![Ir::from(name), Ir::list(v)]));
            }
            out.push((sym!("t {name}"), say(probe::take())));
        }
        out.push(("values".into(), Ir::list(values)));
        // a card without a name against the mean of its names
        self.reader.forget();
        let mut gaps = vec![];
        for m in some.iter().step_by((some.len() / 60).max(1)) {
            for i in 0..2 {
                let q = self.reader.player(i);
                let free: Vec<(usize, i64)> = (0..self.all[i].len())
                    .filter(|k| self.only[i][self.hands[i].cell(*k)].is_none())
                    .map(|k| (k, m.at(self.table.place(i, k)[1]) as i64))
                    .filter(|f| f.1 > 0)
                    .collect();
                let named: f64 = (0..self.all[i].len())
                    .map(|k| m.at(self.table.place(i, k)[0]))
                    .sum();
                let n = (m.at(sym!("hand:{q}")) - named) as i64;
                if n <= 0 || free.is_empty() {
                    continue;
                }
                let mut all: Vec<(Marking, i64, f64)> = vec![((*m).clone(), n, 1.0)];
                for (at, (k, copies)) in free.iter().enumerate() {
                    let last = at + 1 == free.len();
                    let mut next = vec![];
                    for (m, left, p) in all {
                        for h in if last { left } else { 0 }..=left.min(*copies) {
                            let ways =
                                (0..h).fold(1.0, |w, j| w * (copies - j) as f64 / (j + 1) as f64);
                            let [hand, library] = self.table.place(i, *k);
                            let mut m = m.clone();
                            m.set(hand, h as f64);
                            m.set(library, (copies - h) as f64);
                            next.push((m, left - h, p * ways));
                        }
                    }
                    all = next;
                    if all.len() > 200 {
                        break;
                    }
                }
                if all.len() > 200 || all.iter().any(|a| a.1 > 0) || all.is_empty() {
                    gaps.push(Ir::list(vec![Ir::from(i as i64), Ir::from(-1i64)]));
                    continue;
                }
                let value = |m: &Marking| self.reader.probed(m, 1).unwrap_or(0.0);
                let whole: f64 = all.iter().map(|a| a.2).sum();
                let mean: f64 = all.iter().map(|a| a.2 / whole * value(&a.0)).sum();
                gaps.push(Ir::list(vec![
                    Ir::from(i as i64),
                    Ir::from(all.len() as i64),
                    Ir::from(value(m)),
                    Ir::from(mean),
                ]));
            }
        }
        out.push(("unnamed".into(), Ir::list(gaps)));
        Ir::map(out)
    }
    /// What this horizon says; its moves only when it is finished.
    pub fn told(&self, whole: bool) -> Ir {
        let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
        let list = |of: Vec<Ir>| Ir::list(of);
        let matters = [0, 1].map(|i| {
            let names = self.reader.names(i).iter().zip(&self.hands[i].matters);
            list(names.filter(|n| *n.1).map(|n| Ir::from(*n.0)).collect())
        });
        let different: FxHashSet<u64> = self
            .readings
            .iter()
            .flat_map(FxHashMap::values)
            .flatten()
            .map(|v| v.to_bits())
            .collect();
        let stuck = self.stuck.iter().map(|(p, n)| (*p, Ir::from(*n)));
        let most = [0, 1].map(|i| {
            let sizes = self
                .nodes
                .iter()
                .map(|n| self.hands[i].set(n.sets[i]).len());
            Ir::from(sizes.max().unwrap_or(0) as i64)
        });
        let ends = |n: &&Node| matches!(n.kind, Some(Kind::Grid(_)));
        let seconds = ir!({"net": self.table.seconds, "estimates": self.seconds[0], "quick": self.seconds[4], "hands": self.seconds[1],
            "plans": self.seconds[2], "next": self.seconds[3]});
        let measured = if std::env::var("DDMEASURE").is_ok() {
            self.measured()
        } else {
            Ir::Null
        };
        let out = ir!({"measure": measured, "horizon": i64::from(self.rounds), "finished": self.done, "opened": self.opened as i64,
            "positions": self.nodes.len() as i64, "waiting": self.nodes.iter().filter(|n| n.half || n.kind.is_none()).count() as i64, "valued": self.valued[1] as i64, "valuedQuick": self.valued[0] as i64, "furthest": share(self.furthest / 2.0), "names": self.names.0 as f64 / self.asked.max(1) as f64, "mostNames": self.names.1 as i64,
            "unread": self.unread as i64, "merged": self.merged as i64, "lost": self.lost as i64,
            "stuck": Ir::map(stuck.collect::<Vec<_>>()), "again": self.again as i64, "wasted": self.wasted as i64,
            "matters": list(matters.to_vec()), "myHandOdds": self.prior[0].get(self.mine).copied().unwrap_or(0.0),
            "change": list(self.change.map(|(sum, n)| share(sum / n.max(1.0) / 2.0)).to_vec()),
            "cells": self.cells as i64, "asked": self.asked as i64, "differentPositions": self.values.iter().map(FxHashMap::len).sum::<usize>() as i64,
            "differentValues": different.len() as i64, "public": self.table.len() as i64, "publicRead": self.table.read() as i64, "grid": list(most.to_vec()),
            "classes": list(self.sizes.map(|of| list(of.map(share).to_vec())).to_vec()),
            "others": list(self.others.map(share).to_vec()),
            "grids": self.nodes.iter().filter(ends).count() as i64, "apartGrids": self.grids.len() as i64,
            "took": list(self.took.map(|(sum, n)| Ir::from(sum / n.max(1.0))).to_vec()), "time": seconds});
        let Some(solved) = self.solved.as_ref().filter(|_| whole) else {
            return out;
        };
        let moves = self.moves().into_iter();
        let moves = moves.map(|(name, odds, value, read)| ir!({"move": name, "odds": share(odds), "value": share(value), "read": share(read[0]), "readQuick": share(read[1])}),
        );
        // (what is left to read may still put any of these first)
        let tied = self.contenders().into_iter();
        let tied: Vec<Ir> = match self.nodes[0].acts.len() {
            0 | 1 => vec![],
            _ => tied.map(|a| Ir::from(self.nodes[0].acts[a].name)).collect(),
        };
        let odds = self.prior[0][self.mine];
        out.with("moves", list(moves.collect()))
            .with("slack", list(solved.slack.map(|x| share(x / 2.0)).to_vec()))
            .with("read", share(self.least()[0]))
            .with("readQuick", share(self.least()[1]))
            .with("tied", list(tied))
            .with("off", share(off(solved.slack, solved.each, odds)))
            .with("over", share(solved.over))
            .with("cut", solved.cut as i64)
            .with("rounds", solved.rounds as i64)
    }
}
