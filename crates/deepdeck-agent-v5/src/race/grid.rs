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
use super::solve::{Edge, Given, Kind, Plans, Solved};
use deepdeck_net::{Ir, Live, Map, Marking, Sym, ir, sym};
use rustc_hash::{FxHashMap, FxHasher};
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
}

pub struct Grid<'a> {
    reader: &'a Reader,
    table: Table<'a>,
    read: Reading,
    rounds: u8,
    hands: [Hands; 2],
    /// By side and rank, the cards nobody had shown at the start.
    all: [Vec<i64>; 2],
    nodes: Vec<Node>,
    left: Vec<u32>,
    known: FxHashMap<u64, u32>,
    grids: FxHashMap<(u32, [u32; 2], [u32; 2]), Rc<Vec<f64>>>,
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
            left: vec![],
            known: FxHashMap::default(),
            grids: FxHashMap::default(),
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
        (self.known, self.grids, self.stuck) = Default::default();
        (
            self.opened,
            self.merged,
            self.valued,
            self.unread,
            self.lost,
        ) = (0, 0, 0, 0, 0);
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
            None if here.last => Some(Kind::Grid(self.estimates(at, sets, pools))),
            None => {
                self.left.push(id);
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
        });
        id
    }

    /// The estimate for each pair of hands. A card whose cell is of several names is not named: its odds are those of the list.
    fn estimates(&mut self, at: u32, sets: [u32; 2], pools: [u32; 2]) -> Rc<Vec<f64>> {
        if let Some(known) = self.grids.get(&(at, sets, pools)) {
            return known.clone();
        }
        let began = Instant::now();
        let sides = [0, 1].map(|i| {
            let hands = &self.hands[i];
            let (q, names) = (self.reader.player(i), self.reader.names(i));
            let of = |id: &u32| {
                let class = hands.class(*id);
                let mut out: Vec<(Sym, f64)> = vec![];
                for (k, copies) in self.all[i].iter().enumerate() {
                    let (cell, [hand, library]) = (hands.cell(k), self.table.place(i, k));
                    if hands.many(cell) {
                        out.push((library, *copies as f64));
                        continue;
                    }
                    let held = i64::from(class.hand[cell]);
                    out.push((hand, held as f64));
                    out.push((library, (hands.pool(pools[i])[cell] - held) as f64));
                }
                for (d, cell) in class
                    .top
                    .iter()
                    .enumerate()
                    .filter(|t| !hands.many(usize::from(*t.1)))
                {
                    let name = names[usize::from(hands.stands[usize::from(*cell)])];
                    out.push((sym!("top:{q}:{}:{name}", d + 1), 1.0));
                }
                out.retain(|c| c.1 > 0.0);
                out
            };
            hands.set(sets[i]).iter().map(of).collect::<Vec<_>>()
        });
        let here = &self.table.seen(at).at;
        let mut out = Vec::with_capacity(sides[0].len() * sides[1].len());
        for mine in &sides[0] {
            let mut half = here.clone();
            mine.iter().for_each(|(p, n)| half.set(*p, *n));
            for theirs in &sides[1] {
                let mut m = half.clone();
                theirs.iter().for_each(|(p, n)| m.set(*p, *n));
                let value = self.table.estimate(&m);
                self.unread += usize::from(value.is_none());
                out.push(value.unwrap_or(0.0));
            }
        }
        self.valued += out.len();
        self.seconds[0] += began.elapsed().as_secs_f64();
        let out = Rc::new(out);
        self.grids.insert((at, sets, pools), out.clone());
        out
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

    fn open(&mut self, id: u32) {
        self.opened += 1;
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
                self.nodes[id as usize].kind = Some(Kind::End(0.0));
                return;
            }
            Step::On(to) => acts.push(Act {
                name: sym!("on"),
                edges: self.leads(id, to, told, &NONE, &NONE),
            }),
            Step::Choice { side, moves, quiet } => {
                whose = Some(*side);
                for one in moves {
                    let told = if moves.len() > 1 {
                        self.hears(id, *side, one.name)
                    } else {
                        told
                    };
                    let mut not = NONE;
                    let paid = |needs: &Cards| Change {
                        needs: needs.clone(),
                        ..Change::default()
                    };
                    not[*side].extend(one.unless.iter().map(paid));
                    let edges = self.leads(id, &one.to, told, &NONE, &not);
                    acts.push(Act {
                        name: one.name,
                        edges,
                    });
                }
                acts.retain(|a| !a.edges.is_empty());
                if let (Some(quiet), true) = (quiet, self.shown(*side) && acts.len() < 2) {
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
    }

    /// Reads all there is up to this horizon, then solves it: false when `stop` came first, and nothing can be said of it.
    pub fn reads(&mut self, rounds: u8, stop: &dyn Fn() -> bool, late: &dyn Fn() -> bool) -> bool {
        self.rounds = rounds;
        (self.again, self.wasted) = (0, 0);
        if !self.begins(true) {
            *self.stuck.entry(sym!("too many hands")).or_insert(0) += 1;
            return false;
        }
        let began = Instant::now();
        let before = self.table.seconds + self.seconds[0];
        let whole = loop {
            if self.hands.iter().any(|h| h.more) {
                self.again += 1;
                self.wasted += self.opened;
                if !self.begins(false) {
                    *self.stuck.entry(sym!("too many hands")).or_insert(0) += 1;
                    break false;
                }
            }
            if stop() || self.nodes.len() >= self.read.positions {
                break false;
            }
            let Some(id) = self.left.pop() else {
                break true;
            };
            self.open(id);
        };
        self.seconds[1] +=
            began.elapsed().as_secs_f64() - (self.table.seconds + self.seconds[0] - before);
        if whole {
            let began = Instant::now();
            self.solve(late);
            self.seconds[2] += began.elapsed().as_secs_f64();
        }
        whole
    }

    pub fn over(&self) -> bool {
        self.valued == 0 && self.stuck.is_empty() && self.left.is_empty()
    }

    fn solve(&mut self, late: &dyn Fn() -> bool) {
        let given = self.nodes.iter().map(|n| Given {
            kind: n.kind.clone().unwrap_or(Kind::End(0.0)),
            hands: [0, 1].map(|i| self.hands[i].set(n.sets[i]).len()),
            acts: n.acts.iter().map(|a| &a.edges[..]).collect(),
        });
        let given: Vec<Given> = given.collect();
        let mut plans = Plans::new(&given, [&self.prior[0], &self.prior[1]]);
        self.solved = Some(plans.solve(self.mine, late));
        self.seconds[3] = plans.grids();
    }

    /// My moves with my real hand, the best first: the odds my plan gives each, and my chance to win after it, answering their plan the
    /// best I can.
    pub fn moves(&self) -> Vec<(Sym, f64, f64)> {
        let (Some(solved), Some(root)) = (&self.solved, self.nodes.first()) else {
            return vec![];
        };
        let all = root.acts.iter().zip(&solved.moves);
        let all = all.filter(|(_, (_, value))| !value.is_nan());
        let mut out: Vec<(Sym, f64, f64)> = all
            .map(|(act, (odds, value))| (act.name, *odds, (value + 1.0) / 2.0))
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
        let out = ir!({"horizon": i64::from(self.rounds), "finished": whole, "opened": self.opened as i64,
            "positions": self.nodes.len() as i64, "waiting": self.left.len() as i64, "valued": self.valued as i64,
            "unread": self.unread as i64, "merged": self.merged as i64, "lost": self.lost as i64,
            "stuck": Ir::map(stuck.collect::<Vec<_>>()), "again": self.again as i64, "wasted": self.wasted as i64,
            "matters": list(matters.to_vec()), "myHandOdds": self.prior[0].get(self.mine).copied().unwrap_or(0.0),
            "public": self.table.len() as i64, "publicRead": self.table.read() as i64, "grid": list(most.to_vec()),
            "grids": self.nodes.iter().filter(ends).count() as i64, "apartGrids": self.grids.len() as i64,
            "moved": edges as i64, "time": seconds});
        let Some(solved) = self.solved.as_ref().filter(|_| whole) else {
            return out;
        };
        let moves = self.moves().into_iter();
        let moves = moves.map(
            |(name, odds, value)| ir!({"move": name, "odds": share(odds), "value": share(value)}),
        );
        let odds = self.prior[0][self.mine];
        out.with("moves", list(moves.collect()))
            .with("slack", list(solved.slack.map(|x| share(x / 2.0)).to_vec()))
            .with("off", share(off(solved.slack, solved.each, odds)))
            .with("over", share(solved.over))
            .with("cut", solved.cut as i64)
            .with("rounds", solved.rounds as i64)
    }
}
