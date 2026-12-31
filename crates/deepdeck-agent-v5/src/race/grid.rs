//! V(E, P, Q) as grids: the positions both players see are read once, and at each of them every hand of mine meets every hand of
//! theirs. A card seen in passing changes the odds of the hands, not the plays that follow (`search::table`, `hands`).
//!
//! For two fixed plans the value is p^T V q: linear in what each believes. So a plan needs no grid but at the ends: from there up,
//! what each of my hands is worth against all of theirs at once is a list, and so is what each of theirs is. A player who chooses
//! picks for each of its own hands, never by the other's. When the odds change the plans are chosen again, never copied: each
//! public history has its own, over the same positions.
//!
//! The plans are found by `solve`, over every hand and every chance at its own weight. What each side could still gain by the best
//! reply is measured (`slack`): the value is between the two.
//!
//! A horizon (the end of this turn, then of the next one) has an answer once all of it is read.

use super::game::{Reading, off};
use super::hands::{Event, Hands, Went, orders};
use super::read::Reader;
use super::search::table::{Cards, Change, How, Step, Table, To, Top};
use super::search::{Proven, Search};
use super::solve::{Edge, Given, Kind, Known, Leaf, Plans, Solved};
use deepdeck_net::{Ir, Live, Map, Marking, MarkingKey, Sym, ir, marking_key, sym};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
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
    plan: Box<[f64]>,
}

/// A position, then by side the hands (a set of them, or one) and what is left of the list.
type Pairs = (u32, [u32; 2], [u32; 2]);
/// A hand nobody names: its odds are those of what is left of the list.
const ANY: u32 = u32::MAX;
/// So many hands of mine have each its own estimates at an end; when there are more, only what the hand I hold can become does,
/// and the others share those of a hand nobody names.
const ROWS: usize = 16;
/// The pairs of hands of all the ends, at most: half a gigabyte.
const CELLS: usize = 10_000_000;
/// The hands of all the positions, at most: some lists of as many numbers.
const HELD: usize = 15_000_000;
/// How often a move the plans leave out is read all the same.
const TRIES: f64 = 0.1;
/// The plans are improved so many times each time more is read, at most.
const BETWEEN: usize = 25;

pub struct Grid<'a> {
    reader: &'a Reader,
    table: Table<'a>,
    read: Reading,
    rounds: u8,
    hands: [Hands; 2],
    /// By side and rank, the cards nobody had shown at the start.
    all: [Vec<i64>; 2],
    nodes: Vec<Node>,
    left: VecDeque<u32>,
    known: FxHashMap<u64, u32>,
    /// The ends to be given an estimate: the position, the hands there may be, what is left of the lists; and their worth.
    ends: Vec<Pairs>,
    grids: FxHashMap<Pairs, u32>,
    leaves: Vec<Leaf>,
    /// By row of a leaf, the hand of mine it is for (`ANY`: the others, not named).
    rows: Vec<Vec<u32>>,
    /// By end, its worth as long as it has no estimate: that of the position it was found from.
    lent: Vec<f64>,
    lends: f64,
    /// The estimates by pair of hands, and by what the leaf is given: these are kept when the hands are made again.
    pairs: FxHashMap<Pairs, f64>,
    values: FxHashMap<MarkingKey, Option<f64>>,
    /// By all that an estimate reads, for the positions that differ in nothing else.
    readings: FxHashMap<u64, Option<f64>>,
    asked: usize,
    /// By move at the start of the hand I hold, how much of what follows is read.
    shares: Vec<f64>,
    /// How much less and how much more each may be worth by what is not read.
    more: Vec<[f64; 2]>,
    /// What reading has changed so far, and what it took, as sums and numbers: a first estimate, a better one, the other moves of
    /// a position.
    change: [(f64, f64); 3],
    took: [(f64, f64); 3],
    cells: usize,
    held: usize,
    /// The positions just read with all their moves, and what each was worth before.
    widened: Vec<(u32, f64)>,
    older: Vec<(u32, f64)>,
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
    valued: usize,
    unread: usize,
    /// Hands with no move where one is asked: not exact when it is not 0.
    lost: usize,
    again: usize,
    wasted: usize,
    /// Spent on the estimates, on the tree of hands, on the plans, and on the grids alone in one improvement.
    seconds: [f64; 4],
}

impl<'a> Grid<'a> {
    pub fn new(net: Rc<Live>, reader: &'a Reader, root: &Marking, read: Reading) -> Self {
        let asked = reader.asked(root);
        let moves = Search::new(net, reader, &asked, read.rounds, None, Proven::default());
        Self {
            reader,
            table: Table::new(moves, reader, read.alone),
            read,
            rounds: 0,
            hands: Default::default(),
            all: Default::default(),
            nodes: vec![],
            left: VecDeque::new(),
            known: FxHashMap::default(),
            ends: vec![],
            grids: FxHashMap::default(),
            leaves: vec![],
            rows: vec![],
            lent: vec![],
            lends: 0.0,
            pairs: FxHashMap::default(),
            values: FxHashMap::default(),
            readings: FxHashMap::default(),
            asked: 0,
            took: Default::default(),
            cells: 0,
            held: 0,
            widened: vec![],
            older: vec![],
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
            valued: 0,
            unread: 0,
            lost: 0,
            again: 0,
            wasted: 0,
            seconds: [0.0; 4],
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
        (
            self.ends,
            self.leaves,
            self.rows,
            self.pairs,
            self.shares,
            self.lent,
            self.lends,
            self.cells,
            self.held,
            self.done,
        ) = Default::default();
        (self.opened, self.merged, self.lost) = (0, 0, 0);
        if new {
            (self.valued, self.unread) = (0, 0);
            (self.values, self.readings, self.asked) = Default::default();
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
            self.hands[i] = hands;
        }
        self.put(root, sets, pools, 0);
        true
    }

    fn put(&mut self, at: u32, sets: [u32; 2], pools: [u32; 2], told: u64) -> u32 {
        let at = self.table.follow(at);
        let mut hasher = FxHasher::default();
        (at, sets, pools, told).hash(&mut hasher);
        let next = self.nodes.len() as u32;
        let id = *self.known.entry(hasher.finish()).or_insert(next);
        if id < next {
            self.merged += 1;
            return id;
        }
        let here = self.table.seen(at);
        let kind = match here.over {
            Some(value) => Some(Kind::End(value)),
            None if here.last => {
                let next = self.ends.len() as u32;
                let id = *self.grids.entry((at, sets, pools)).or_insert(next);
                if id == next {
                    self.ends.push((at, sets, pools));
                    self.lent.push(self.lends);
                }
                Some(Kind::Grid(id))
            }
            None => {
                self.left.push_back(id);
                None
            }
        };
        self.held += (0..2)
            .map(|i| self.hands[i].set(sets[i]).len())
            .sum::<usize>();
        self.nodes.push(Node {
            at,
            sets,
            pools,
            told,
            kind,
            acts: vec![],
            half: false,
            shut: false,
            plan: Box::default(),
        });
        id
    }

    /// The estimate for this pair of hands. A card whose cell is of several names is not named: its odds are those of the list, and so
    /// are all those of a hand that is not named.
    fn estimate(&mut self, pair: Pairs) -> f64 {
        if let Some(known) = self.pairs.get(&pair) {
            return *known;
        }
        let began = Instant::now();
        let (at, classes, pools) = pair;
        let mut m = self.table.seen(at).at.clone();
        for i in 0..2 {
            let hands = &self.hands[i];
            let (q, names) = (self.reader.player(i), self.reader.names(i));
            let class = (classes[i] != ANY).then(|| hands.class(classes[i]));
            for (k, copies) in self.all[i].iter().enumerate() {
                let (cell, [hand, library]) = (hands.cell(k), self.table.place(i, k));
                if hands.many(cell) {
                    m.set(library, *copies as f64);
                    continue;
                }
                let held = class.map_or(0, |class| i64::from(class.hand[cell]));
                m.set(hand, held as f64);
                m.set(library, (hands.pool(pools[i])[cell] - held) as f64);
            }
            let top = class.map_or(&[][..], |class| &class.top);
            for (d, cell) in top
                .iter()
                .enumerate()
                .filter(|t| !hands.many(usize::from(*t.1)))
            {
                let name = names[usize::from(hands.stands[usize::from(*cell)])];
                m.set(sym!("top:{q}:{}:{name}", d + 1), 1.0);
            }
        }
        self.asked += 1;
        let value = *self.values.entry(marking_key(&m)).or_insert_with(|| {
            let reading = self.table.reading(&m);
            if let Some(same) = self.readings.get(&reading) {
                return *same;
            }
            let value = self.table.estimate(&m);
            self.unread += usize::from(value.is_none());
            self.valued += 1;
            self.readings.insert(reading, value);
            value
        });
        let value = value.unwrap_or(0.0);
        self.pairs.insert(pair, value);
        self.seconds[0] += began.elapsed().as_secs_f64();
        value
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
    fn edges(&mut self, at: u32, both: [&[Went]; 2], told: u64) -> Vec<Edge> {
        let mut out = vec![];
        for a in both[0] {
            for b in both[1] {
                let to = self.put(at, [a.set, b.set], [a.pool, b.pool], told);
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
        let mut out = self.edges(to.at, [&both[0], &both[1]], told);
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
                let edges = self.edges(*to, [&both[0], &both[1]], told);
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
                    let more = self.edges(to, [&both[0], &both[1]], told);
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
                    let edges = self.edges(to, [&both[0], &both[1]], heard);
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
                    let edges = self.edges(*shuffled, [&both[0], &both[1]], heard);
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
            let given = self.nodes.iter().map(|n| Given {
                kind: n.kind.clone().unwrap_or(Kind::End(0.0)),
                hands: [0, 1].map(|i| self.hands[i].set(n.sets[i]).len()),
                acts: n.acts.iter().map(|a| &a.edges[..]).collect(),
                half: n.half || n.kind.is_none(),
                plan: &n.plan,
            });
            let given: Vec<Given> = given.collect();
            let mut plans = Plans::new(&given, [&self.prior[0], &self.prior[1]]);
            drop(given);
            self.lays(&mut plans);
            // (as long on the plans as on reading)
            let share = f64::max(0.05, 0.7 * spent);
            let hurry = || began.elapsed().as_secs_f64() > share || stop() || late();
            let mut solved = plans.solve(&self.leaves, self.mine, BETWEEN, &hurry);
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
            self.shares = vec![0.0; self.nodes[0].acts.len().max(1)];
            self.more = vec![[2.0; 2]; self.shares.len()];
            self.solved = Some(solved);
            self.reads_shares(&mut plans);
            let order = self.order(&mut plans);
            self.done = order.is_empty() && !self.nodes.iter().any(|n| n.shut);
            if order.is_empty() || stop() {
                solved = plans.solve(&self.leaves, self.mine, usize::MAX, late);
                self.solved = Some(solved);
                self.reads_shares(&mut plans);
                self.seconds[3] = plans.grids(&self.leaves);
                self.seconds[2] += began.elapsed().as_secs_f64();
                return true;
            }
            for (id, plan) in plans.found() {
                self.nodes[id as usize].plan = plan.into();
            }
            drop(plans);
            self.seconds[2] += began.elapsed().as_secs_f64();
            let began = Instant::now();
            for (_, leaf, of) in order {
                if began.elapsed().as_secs_f64() > share
                    || stop()
                    || self.hands.iter().any(|h| h.more)
                {
                    break;
                }
                let one = Instant::now();
                let what = if leaf == u32::MAX {
                    self.widens(of, late)
                } else {
                    self.values(leaf as usize, of as usize)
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
            if late() {
                return false;
            }
            if self.held >= HELD {
                *self.stuck.entry(sym!("too many positions")).or_insert(0) = 1;
                let node = &mut self.nodes[id as usize];
                node.kind = Some(Kind::End(self.lends));
                (node.half, node.shut) = (true, true);
                continue;
            }
            self.open(id, false);
            if self.hands.iter().any(|h| h.more) {
                break;
            }
        }
        self.seconds[1] += began.elapsed().as_secs_f64() - (self.table.seconds - before);
        true
    }
    /// All the moves of a position of which one was read.
    fn widens(&mut self, id: u32, late: &dyn Fn() -> bool) -> usize {
        let worth = self
            .solved
            .as_ref()
            .map_or(f32::NAN, |s| s.worth[id as usize]);
        if !worth.is_nan() {
            self.lends = f64::from(worth);
            self.widened.push((id, self.lends));
        }
        self.open(id, true);
        self.follows(late);
        2
    }

    /// The rows of the ends found since, or that the hand I hold comes to in another way.
    fn lays(&mut self, plans: &mut Plans) {
        let becomes = plans.becomes(self.mine, self.ends.len());
        for (end, mine) in becomes.into_iter().enumerate() {
            let (at, sets, pools) = self.ends[end];
            let set = self.hands[0].set(sets[0]);
            let few = set.len() <= ROWS;
            let own = (0..set.len()).filter(|c| few || mine.get(*c) == Some(&true));
            let own: Vec<usize> = own.collect();
            let mut rows: Vec<u32> = own.iter().map(|c| set[*c]).collect();
            if own.len() < set.len() {
                rows.push(ANY);
            }
            if self.rows.get(end) == Some(&rows) {
                continue;
            }
            let mut row = vec![own.len() as u32; set.len()];
            own.iter().enumerate().for_each(|(r, c)| row[*c] = r as u32);
            let hers = self.hands[1].set(sets[1]);
            let mut leaf = Leaf {
                row,
                theirs: hers.len(),
                worth: vec![],
                known: vec![],
                between: self.table.between(at),
            };
            for mine in &rows {
                let rough = self.pairs.get(&(at, [*mine, ANY], pools));
                for theirs in hers.iter() {
                    let (worth, known) =
                        match (self.pairs.get(&(at, [*mine, *theirs], pools)), rough) {
                            (Some(read), _) => (*read, Known::Read),
                            (None, Some(rough)) => (*rough, Known::Roughly),
                            (None, None) => (self.lent[end], Known::No),
                        };
                    leaf.worth.push(worth);
                    leaf.known.push(known);
                }
            }
            self.cells += leaf.worth.len();
            if end < self.leaves.len() {
                self.cells -= self.leaves[end].worth.len();
                (self.leaves[end], self.rows[end]) = (leaf, rows);
            } else {
                self.leaves.push(leaf);
                self.rows.push(rows);
            }
        }
    }

    /// Whether a later horizon has nothing to add, or is not to be read yet.
    pub fn over(&self) -> bool {
        !self.done || (self.ends.is_empty() && self.stuck.is_empty())
    }
    /// How much of what follows my moves is read, the least of those that may still be the best.
    pub fn share(&self) -> f64 {
        let all = self.contenders().into_iter().map(|a| self.shares[a]);
        all.fold(1.0, f64::min)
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

    fn reads_shares(&mut self, plans: &mut Plans) {
        let acts: Vec<usize> = (0..self.shares.len()).collect();
        let (mut shares, mut more) = (vec![], vec![]);
        plans.leads(&self.leaves, self.mine, 0.0, &acts, &mut |lead| {
            shares.push(lead.read);
            more.push(lead.more);
        });
        shares.truncate(acts.len());
        (self.shares, self.more) = (shares, more);
    }

    /// What is left to read, first what can still change most which of my moves is the best: the odds to come there after the move
    /// that leads there most, times what reading such a thing has changed so far, by the time it took. By leaf and pair of hands
    /// (the first of a row: a hand of theirs not named), or by position when there is no leaf.
    fn order(&mut self, plans: &mut Plans) -> Vec<(f32, u32, u32)> {
        let mut due: Vec<Vec<f64>> = self
            .leaves
            .iter()
            .map(|l| vec![0.0; l.worth.len()])
            .collect();
        let mut halves = vec![0.0; self.nodes.len()];
        let most = |due: &mut [f64], odds: &[f64]| {
            due.iter_mut().zip(odds).for_each(|(d, o)| *d = d.max(*o))
        };
        plans.leads(
            &self.leaves,
            self.mine,
            TRIES,
            &self.contenders(),
            &mut |lead| {
                due.iter_mut()
                    .zip(lead.cells)
                    .for_each(|(due, odds)| most(due, odds));
                most(&mut halves, lead.halves);
            },
        );
        // (as if each had once changed everything: a few that changed nothing do not say that none ever will)
        let gain = [0, 1, 2].map(|k| {
            let ((change, n), (took, times)) = (self.change[k], self.took[k]);
            (change + 1.0) / (n + 1.0) / ((took + 1e-3) / (times + 1.0))
        });
        let mut order: Vec<(f32, u32, u32)> = vec![];
        for (l, leaf) in self.leaves.iter().enumerate() {
            let wide = (leaf.between[1] - leaf.between[0]) / 2.0;
            for (row, known) in leaf.known.chunks(leaf.theirs).enumerate() {
                let from = row * leaf.theirs;
                let due = &due[l][from..][..leaf.theirs];
                if known.contains(&Known::No) {
                    let due = wide * gain[0] * due.iter().sum::<f64>();
                    order.push((due as f32, l as u32, from as u32));
                } else {
                    let left = known
                        .iter()
                        .zip(due)
                        .enumerate()
                        .filter(|(_, k)| *k.0 != Known::Read);
                    let left = left.map(|(c, (_, due))| {
                        ((wide * gain[1] * due) as f32, l as u32, (from + c) as u32)
                    });
                    order.extend(left);
                }
            }
        }
        // (what I do now is first worth what comes when I do nothing)
        let root = self.nodes[0].half;
        let first = root && self.leaves.iter().any(|l| l.known.contains(&Known::No));
        if self.cells < CELLS && self.held < HELD && self.nodes.len() < self.read.positions {
            let half = self.nodes.iter().enumerate();
            let half = half.filter(|n| n.1.half && !n.1.shut && !first);
            order.extend(half.map(|(id, _)| ((gain[2] * halves[id]) as f32, u32::MAX, id as u32)));
        } else if self.nodes.iter().any(|n| n.half) {
            *self.stuck.entry(sym!("too many positions")).or_insert(0) = 1;
        }
        // (and then my moves are found before anything else is read)
        if let Some(moves) = order
            .iter_mut()
            .find(|o| root && (o.1, o.2) == (u32::MAX, 0))
        {
            moves.0 = f32::INFINITY;
        }
        order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        order
    }

    /// The estimate for this pair of hands of a leaf, or the first one for its row.
    fn values(&mut self, l: usize, cell: usize) -> usize {
        let (at, sets, pools) = self.ends[l];
        let size = self.leaves[l].theirs;
        let (row, c) = (cell / size, cell % size);
        let first = self.leaves[l].known[cell] == Known::No;
        let mine = self.rows[l][row];
        let hers = self.hands[1].set(sets[1]);
        // (one hand of theirs: nothing to be rough about)
        let (cells, known, theirs) = match first && size > 1 {
            true => (row * size..(row + 1) * size, Known::Roughly, ANY),
            false => (cell..cell + 1, Known::Read, hers[c]),
        };
        let value = self.estimate((at, [mine, theirs], pools));
        let leaf = &mut self.leaves[l];
        let change = &mut self.change[usize::from(!first)];
        *change = (change.0 + (value - leaf.worth[cell]).abs(), change.1 + 1.0);
        for cell in cells {
            (leaf.worth[cell], leaf.known[cell]) = (value, known);
        }
        usize::from(!first)
    }

    /// My moves with my real hand, the best first: the odds my plan gives each, and my chance to win after it, answering their plan the
    /// best I can; and how much of what follows is read.
    pub fn moves(&self) -> Vec<(Sym, f64, f64, f64)> {
        let (Some(solved), Some(root)) = (&self.solved, self.nodes.first()) else {
            return vec![];
        };
        let all = root.acts.iter().zip(&solved.moves).zip(&self.shares);
        let all = all.filter(|((_, (_, value)), _)| !value.is_nan());
        let mut out: Vec<(Sym, f64, f64, f64)> = all
            .map(|((act, (odds, value)), read)| (act.name, *odds, (value + 1.0) / 2.0, *read))
            .collect();
        out.sort_by(|a, b| b.2.total_cmp(&a.2));
        out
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
            .values()
            .flatten()
            .map(|v| v.to_bits())
            .collect();
        let stuck = self.stuck.iter().map(|(p, n)| (*p, Ir::from(*n)));
        let sizes = self
            .nodes
            .iter()
            .map(|n| [0, 1].map(|i| self.hands[i].set(n.sets[i]).len()));
        let sizes: Vec<[usize; 2]> = sizes.collect();
        let most = [0, 1].map(|i| Ir::from(sizes.iter().map(|s| s[i]).max().unwrap_or(0) as i64));
        let edges = self
            .nodes
            .iter()
            .flat_map(|n| &n.acts)
            .flat_map(|a| &a.edges);
        let edges: usize = edges
            .map(|e| e.by.iter().flatten().map(|by| by.from.len()).sum::<usize>())
            .sum();
        let ends = |n: &&Node| matches!(n.kind, Some(Kind::Grid(_)));
        let seconds = ir!({"net": self.table.seconds, "estimates": self.seconds[0], "hands": self.seconds[1],
            "plans": self.seconds[2], "gridsOnce": self.seconds[3]});
        let out = ir!({"horizon": i64::from(self.rounds), "finished": self.done, "opened": self.opened as i64,
            "positions": self.nodes.len() as i64, "waiting": self.nodes.iter().filter(|n| n.half).count() as i64, "valued": self.valued as i64,
            "unread": self.unread as i64, "merged": self.merged as i64, "lost": self.lost as i64,
            "stuck": Ir::map(stuck.collect::<Vec<_>>()), "again": self.again as i64, "wasted": self.wasted as i64,
            "matters": list(matters.to_vec()), "myHandOdds": self.prior[0].get(self.mine).copied().unwrap_or(0.0),
            "change": list(self.change.map(|(sum, n)| share(sum / n.max(1.0) / 2.0)).to_vec()),
            "cells": self.cells as i64, "asked": self.asked as i64, "differentPositions": self.values.len() as i64,
            "differentValues": different.len() as i64, "held": self.held as i64, "public": self.table.len() as i64, "publicRead": self.table.read() as i64, "grid": list(most.to_vec()),
            "grids": self.nodes.iter().filter(ends).count() as i64, "apartGrids": self.grids.len() as i64,
            "took": list(self.took.map(|(sum, n)| Ir::from(sum / n.max(1.0))).to_vec()), "moved": edges as i64, "time": seconds});
        let Some(solved) = self.solved.as_ref().filter(|_| whole) else {
            return out;
        };
        let moves = self.moves().into_iter();
        let moves = moves.map(|(name, odds, value, read)| ir!({"move": name, "odds": share(odds), "value": share(value), "read": share(read)}),
        );
        let odds = self.prior[0][self.mine];
        out.with("moves", list(moves.collect()))
            .with("slack", list(solved.slack.map(|x| share(x / 2.0)).to_vec()))
            .with("read", share(self.share()))
            .with("off", share(off(solved.slack, solved.each, odds)))
            .with("over", share(solved.over))
            .with("cut", solved.cut as i64)
            .with("rounds", solved.rounds as i64)
    }
}
