//! The integer net (`netkernel.py`, `_netkernel.pyx`): places as indices, weights as one flat program,
//! transitions as rows of arcs. A call loads a marking into a dense scratch, works on it and writes a
//! marking back: the same float operations in the same order as `PetriNet::enabled` / `fire`, the same
//! key order.
//!
//! `NetKernel` never changes once built and may be shared; `Live` is a net, its kernel and one worker's
//! scratch: what the search holds as `self.net`.

use crate::Map;
use crate::expr::{Expr, Node};
use crate::marking::Marking;
use crate::moves::Order;
use crate::net::{GENERIC_FIRST, NAMING, Op, PetriNet, Transition};
use crate::pynum::{pymax, pymin};
use crate::shields::{Grown, Models, State, grow, written_for};
use crate::sym;
use crate::sym::Sym;
use crate::zones::COLORS;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::ops::Deref;
use std::sync::Arc;

/// Places and weights as ints.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub names: Vec<Sym>,
    pub index: FxHashMap<Sym, u32>,
    nodes: Vec<Weight>,
    pub coef: Vec<f64>,
    pub place: Vec<u32>,
    pub harmful: Vec<bool>,
}

#[derive(Clone, Copy, Debug)]
pub enum Weight {
    Lin {
        constant: f64,
        floor: f64,
        from: u32,
        to: u32,
    },
    Unless {
        place: u32,
        inner: u32,
    },
    Least {
        a: u32,
        b: u32,
    },
}

/// The weights met while a program is written; dropped after.
#[derive(Default)]
pub struct Memo(FxHashMap<Expr, u32>);

/// Bytes held by a list.
fn bytes<T>(list: &Vec<T>) -> usize {
    list.capacity() * size_of::<T>()
}

impl Program {
    fn bytes(&self) -> usize {
        // (an entry of the index: its key, its number and a byte of its table)
        let index = self.index.capacity() * (size_of::<(Sym, u32)>() + 1);
        let terms = bytes(&self.coef) + bytes(&self.place) + bytes(&self.harmful);
        bytes(&self.names) + index + bytes(&self.nodes) + terms
    }
    fn shrink(&mut self) {
        self.nodes.shrink_to_fit();
        self.coef.shrink_to_fit();
        self.place.shrink_to_fit();
        self.harmful.shrink_to_fit();
    }

    pub fn place(&mut self, name: Sym) -> u32 {
        let names = &mut self.names;
        *self.index.entry(name).or_insert_with(|| {
            names.push(name);
            names.len() as u32 - 1
        })
    }

    pub fn weight(&mut self, memo: &mut Memo, e: Expr) -> u32 {
        if let Some(found) = memo.0.get(&e) {
            return *found;
        }
        let node = match e.node() {
            Node::Lin(l) => {
                let from = self.coef.len() as u32;
                for t in &l.terms {
                    self.coef.push(t.coef);
                    let place = self.place(t.place);
                    self.place.push(place);
                    self.harmful.push(t.harmful);
                }
                Weight::Lin {
                    constant: l.constant,
                    floor: l.floor,
                    from,
                    to: self.coef.len() as u32,
                }
            }
            Node::Unless(place, inner) => Weight::Unless {
                place: self.place(*place),
                inner: self.weight(memo, *inner),
            },
            Node::Least(a, b) => Weight::Least {
                a: self.weight(memo, *a),
                b: self.weight(memo, *b),
            },
        };
        self.nodes.push(node);
        let at = self.nodes.len() as u32 - 1;
        memo.0.insert(e, at);
        at
    }

    pub fn node(&self, e: u32) -> Weight {
        self.nodes[e as usize]
    }

    #[inline]
    pub fn value(&self, e: u32, m: &[f64]) -> f64 {
        match self.nodes[e as usize] {
            Weight::Lin {
                constant,
                floor,
                from,
                to,
            } => {
                let mut total = constant;
                for j in from as usize..to as usize {
                    total += self.coef[j] * m[self.place[j] as usize];
                }
                pymax(floor, total)
            }
            Weight::Unless { place, inner } => {
                if m[place as usize] > 0.0 {
                    0.0
                } else {
                    self.value(inner, m)
                }
            }
            Weight::Least { a, b } => pymin(self.value(a, m), self.value(b, m)),
        }
    }

    pub fn bound(&self, e: u32, hi: &[f64], lo: &[f64], upper: bool) -> f64 {
        match self.nodes[e as usize] {
            Weight::Lin {
                constant,
                floor,
                from,
                to,
            } => {
                let mut total = constant;
                for j in from as usize..to as usize {
                    if self.harmful[j] {
                        continue;
                    }
                    let (coef, p) = (self.coef[j], self.place[j] as usize);
                    total += coef * if (coef > 0.0) == upper { hi[p] } else { lo[p] };
                }
                pymax(floor, total)
            }
            Weight::Unless { place, inner } => {
                if (if upper { lo } else { hi })[place as usize] > 0.0 {
                    0.0
                } else {
                    self.bound(inner, hi, lo, upper)
                }
            }
            Weight::Least { a, b } => {
                pymin(self.bound(a, hi, lo, upper), self.bound(b, hi, lo, upper))
            }
        }
    }
}

/// Rows of items, one row per transition (or place). One written again goes to the end: what it held stays, `lost`.
#[derive(Clone, Debug)]
pub struct Rows<T> {
    spans: Vec<(u32, u32)>,
    items: Vec<T>,
    lost: usize,
}
impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            spans: vec![],
            items: vec![],
            lost: 0,
        }
    }
}
impl<T> Rows<T> {
    fn add(&mut self, row: impl IntoIterator<Item = T>) -> (u32, u32) {
        let from = self.items.len() as u32;
        self.items.extend(row);
        (from, self.items.len() as u32)
    }
    pub fn push(&mut self, row: impl IntoIterator<Item = T>) {
        let span = self.add(row);
        self.spans.push(span);
    }
    /// Row `i` written again, or the next one.
    pub fn put(&mut self, i: usize, row: impl IntoIterator<Item = T>) {
        if i == self.len() {
            return self.push(row);
        }
        self.lost += self.span(i).len();
        self.spans[i] = self.add(row);
    }
    #[inline]
    pub fn row(&self, i: usize) -> &[T] {
        &self.items[self.span(i)]
    }
    /// Where row `i` lies in `items`.
    #[inline]
    pub fn span(&self, i: usize) -> std::ops::Range<usize> {
        let (from, to) = self.spans[i];
        from as usize..to as usize
    }
    pub fn items(&self) -> &[T] {
        &self.items
    }
    fn bytes(&self) -> usize {
        bytes(&self.spans) + bytes(&self.items)
    }
    fn shrink(&mut self) {
        self.spans.shrink_to_fit();
        self.items.shrink_to_fit();
    }
    pub fn len(&self) -> usize {
        self.spans.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One value per transition: that of row `i` set, or the next one.
fn put<T>(held: &mut Vec<T>, i: usize, value: T) {
    match held.get_mut(i) {
        Some(there) => *there = value,
        None => held.push(value),
    }
}

#[derive(Clone, Copy, Debug)]
struct Arrow {
    place: u32,
    weight: u32,
}

/// How an input arc is taken when its place is taken twice (`_input_takes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Once,
    Fixed,
    Read,
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    place: u32,
    weight: u32,
    op: Op,
}

const NONE: u32 = u32::MAX;

/// The integer net of one `PetriNet`: a row per move, by its row in `Moves`.
#[derive(Clone, Debug, Default)]
pub struct NetKernel {
    program: Program,
    /// Where each row stands among the others: what decides between two moves.
    order: Arc<Order>,
    inputs: Rows<Arrow>,
    /// By the spans of `inputs`.
    turns: Vec<Turn>,
    twice: Vec<bool>,
    reads: Rows<Arrow>,
    outputs: Rows<Arrow>,
    guards: Rows<Bar>,
    resets: Rows<u32>,
    transfers: Rows<(u32, u32)>,
    /// (pool, its six colours) per side that pays a generic cost.
    pools: Vec<(u32, [u32; 6])>,
    sides: Map<Sym, u32>,
    /// (pool, amount) per transition; `NONE` without a generic part.
    generic: Vec<(u32, u32)>,
    /// (most, the place that counts) per transition; -1 without a limit.
    limit: Vec<(f64, u32)>,
    /// The moves that must all be impossible, per transition (`Transition::last_resort`): a row of `takers`, or `NONE`.
    others: Vec<u32>,
    takers: Vec<Vec<u32>>,
    /// The place each row of `takers` is about.
    wanted: Map<Sym, u32>,
    urgent: Vec<bool>,
    priority: Vec<i32>,
    /// The place each transition needs a token from (`anchor`), or `NONE`.
    anchors: Vec<u32>,
    /// The urgent transitions by that place, and those that need none.
    anchored: Rows<u32>,
    always: Vec<u32>,
    /// Every transition by that place, and those that need none.
    by_place: Rows<u32>,
    unanchored: Vec<u32>,
    /// The highest priority of an urgent transition.
    top: Option<i32>,
    /// The places that name a creature state no move was written for (`shields::States`).
    unwritten: Vec<bool>,
    /// Its bytes when it was last written from the start (`grown`).
    whole: usize,
}

impl NetKernel {
    pub fn new(net: &PetriNet) -> Self {
        let mut out = Self::default();
        for place in net.places.keys() {
            out.program.place(*place);
        }
        out.write(net, &[]);
        out.whole = out.bytes();
        out
    }
    /// That of the net this one has grown into: the rows of the moves written again, and those of the new ones. The rows and
    /// the weights written again leave what they were behind them: a kernel twice as large as when it was last written from
    /// the start is written from the start, with the same rows in the same order.
    pub fn grown(&self, net: &PetriNet, grown: &Grown) -> Self {
        if self.bytes() > 2 * self.whole {
            return Self::new(net);
        }
        let mut out = self.clone();
        debug_assert_eq!(out.len(), grown.first as usize);
        net.breath.stage("states: kernel copied", net);
        out.write(net, &grown.changed);
        out
    }

    /// The bytes of its rows and its weights, those left behind included.
    pub fn bytes(&self) -> usize {
        let arrows = [&self.inputs, &self.reads, &self.outputs];
        let rows = [&self.resets, &self.anchored, &self.by_place];
        arrows.iter().map(|r| r.bytes()).sum::<usize>()
            + rows.iter().map(|r| r.bytes()).sum::<usize>()
            + self.guards.bytes()
            + self.transfers.bytes()
            + bytes(&self.turns)
            + self.program.bytes()
    }
    /// Gives back the room a list takes in advance as it grows.
    fn shrink(&mut self) {
        for rows in [&mut self.inputs, &mut self.reads, &mut self.outputs] {
            rows.shrink();
        }
        for rows in [&mut self.resets, &mut self.anchored, &mut self.by_place] {
            rows.shrink();
        }
        self.guards.shrink();
        self.transfers.shrink();
        self.turns.shrink_to_fit();
        self.program.shrink();
    }

    /// Writes the rows of these moves again, then those of the moves it has none for.
    fn write(&mut self, net: &PetriNet, again: &[u32]) {
        let mut memo = Memo::default();
        let (first, moves) = (self.len(), &net.transitions);
        self.order = moves.order().clone();
        let rows = || again.iter().map(|i| *i as usize).chain(first..moves.len());
        // (by place: the rows that no longer need it, those that now do)
        let mut moved: FxHashMap<u32, (Vec<u32>, Vec<u32>)> = FxHashMap::default();
        for i in rows() {
            net.breath.take();
            let before = self.anchors.get(i).copied();
            let t = moves.at_row(i);
            self.write_row(&mut memo, i, t);
            let now = self.anchors[i];
            if before == Some(now) {
                continue;
            }
            let row = i as u32;
            match before {
                Some(NONE) => {
                    self.unanchored.retain(|held| *held != row);
                    self.always.retain(|held| *held != row);
                }
                Some(place) => moved.entry(place).or_default().0.push(row),
                None => {}
            }
            if now != NONE {
                moved.entry(now).or_default().1.push(row);
                continue;
            }
            self.unanchored.push(row);
            if t.urgent {
                self.always.push(row);
            }
        }
        for place in 0..self.program.names.len() {
            let met = moved.remove(&(place as u32));
            if met.is_none() && place < self.by_place.len() {
                continue;
            }
            let (gone, come) = met.unwrap_or_default();
            let urgent: Vec<u32> = come
                .iter()
                .copied()
                .filter(|i| self.urgent[*i as usize])
                .collect();
            for (held, come) in [(&mut self.by_place, come), (&mut self.anchored, urgent)] {
                let mut row = if place < held.len() {
                    held.row(place).to_vec()
                } else {
                    vec![]
                };
                row.retain(|i| !gone.contains(i));
                row.extend(come);
                held.put(place, row);
            }
        }
        self.write_takers(net, first, again);
        if let Some(states) = &net.states {
            let held = &mut self.unwritten;
            for (i, place) in self.program.names.iter().enumerate() {
                if held.get(i) != Some(&false) {
                    put(held, i, !net.has(*place) && states.is_lacking(*place));
                }
            }
        }
        self.shrink();
    }

    fn write_row(&mut self, memo: &mut Memo, i: usize, t: &Transition) {
        let program = &mut self.program;
        let mut arrows = |arcs: &[(Sym, Expr)]| -> Vec<Arrow> {
            arcs.iter()
                .map(|(p, w)| Arrow {
                    place: program.place(*p),
                    weight: program.weight(memo, *w),
                })
                .collect()
        };
        self.inputs.put(i, arrows(&t.inputs));
        self.reads.put(i, arrows(&t.reads));
        self.outputs.put(i, arrows(&t.outputs));
        let mut twice = false;
        for (place, weight) in &t.inputs {
            let again = t.inputs.iter().filter(|(p, _)| p == place).count() > 1;
            twice |= again;
            self.turns.push(match again {
                false => Turn::Once,
                true if weight.constant().is_some() => Turn::Fixed,
                true => Turn::Read,
            });
        }
        put(&mut self.twice, i, twice);
        let bars = t.guards.iter().map(|g| Bar {
            place: program.place(g.place),
            weight: program.weight(memo, g.rhs),
            op: g.op,
        });
        self.guards.put(i, bars.collect::<Vec<_>>());
        let resets = t.resets.iter().map(|p| program.place(*p));
        self.resets.put(i, resets.collect::<Vec<_>>());
        let transfers = t.transfers.iter();
        let transfers = transfers.map(|(a, b)| (program.place(*a), program.place(*b)));
        self.transfers.put(i, transfers.collect::<Vec<_>>());
        let generic = match t.generic {
            Some((side, amount)) => {
                let pools = &mut self.pools;
                let at = *self.sides.entry(side).or_insert_with(|| {
                    let pool = program.place(sym!("mana:{side}"));
                    let mut colors = [0; 6];
                    for (slot, c) in colors.iter_mut().zip(COLORS.chars()) {
                        *slot = program.place(sym!("mana:{side}:{c}"));
                    }
                    pools.push((pool, colors));
                    pools.len() as u32 - 1
                });
                (at, program.weight(memo, amount))
            }
            None => (NONE, 0),
        };
        put(&mut self.generic, i, generic);
        let limit = t.max_fires.map_or((-1.0, 0), |n| {
            (n as f64, program.place(sym!("fired:{}", t.id)))
        });
        put(&mut self.limit, i, limit);
        let anchor = anchor(t).map_or(NONE, |place| program.place(place));
        put(&mut self.anchors, i, anchor);
        put(&mut self.urgent, i, t.urgent);
        put(&mut self.priority, i, t.priority);
        if t.urgent {
            self.top = self.top.max(Some(t.priority));
        }
    }

    /// The moves that take a token of the place of a last resort: `again` and the rows from `first` on were just written.
    fn write_takers(&mut self, net: &PetriNet, first: usize, again: &[u32]) {
        let moves = &net.transitions;
        let known = self.takers.len();
        for i in first..moves.len() {
            let others = moves.at_row(i).last_resort.map_or(NONE, |place| {
                let next = self.wanted.len() as u32;
                *self.wanted.entry(place).or_insert(next)
            });
            put(&mut self.others, i, others);
        }
        self.takers.resize(self.wanted.len(), vec![]);
        if self.wanted.is_empty() {
            return;
        }
        let changed: FxHashSet<u32> = again.iter().copied().collect();
        if !changed.is_empty() {
            for held in &mut self.takers {
                held.retain(|i| !changed.contains(i));
            }
        }
        // (a place no last resort was about before: its takers are looked for among all the moves)
        let from = if self.takers.len() > known { 0 } else { first };
        let earlier = again.iter().map(|i| *i as usize).filter(|i| *i < from);
        for i in earlier.chain(from..moves.len()) {
            let t = moves.at_row(i);
            if t.last_resort.is_some() {
                continue;
            }
            for (n, (place, _)) in t.inputs.iter().enumerate() {
                let Some(at) = self.wanted.get(place).copied() else {
                    continue;
                };
                let written = i < first && !changed.contains(&(i as u32));
                let met = t.inputs[..n].iter().any(|(p, _)| p == place);
                if !met && !(written && (at as usize) < known) {
                    self.takers[at as usize].push(i as u32);
                }
            }
        }
    }

    /// Rows, each once, in the order of the moves.
    fn in_order(&self, rows: &mut [u32]) {
        if self.order.is_plain() {
            rows.sort_unstable();
        } else {
            rows.sort_unstable_by_key(|t| self.order.place(*t as usize));
        }
    }
    /// What sorts an urgent row, the first to fire first: the highest priority, then its place in the order.
    fn urgency(&self, row: u32) -> (i32, u32) {
        let behind = self.top.unwrap_or_default() - self.priority[row as usize];
        (behind, self.order.place(row as usize) as u32)
    }

    /// Room taken by rows that were written again, in items.
    pub fn lost(&self) -> usize {
        self.inputs.lost
            + self.reads.lost
            + self.outputs.lost
            + self.guards.lost
            + self.resets.lost
            + self.transfers.lost
            + self.anchored.lost
            + self.by_place.lost
    }

    /// How many transitions it was built from.
    pub fn len(&self) -> usize {
        self.urgent.len()
    }
    pub fn is_empty(&self) -> bool {
        self.urgent.is_empty()
    }
}

/// The place a transition needs a token from, a phase, `Alive:` or window place last: it is not enabled while that place is
/// empty.
fn anchor(t: &Transition) -> Option<Sym> {
    let common = |p: &Sym| {
        ["phase:", "Alive:", "window:"]
            .iter()
            .any(|s| p.starts_with(s))
    };
    let needs = || {
        t.inputs
            .iter()
            .chain(&t.reads)
            .copied()
            .chain(
                t.guards
                    .iter()
                    .filter(|g| g.op == Op::Ge)
                    .map(|g| (g.place, g.rhs)),
            )
            .filter(|(_, w)| w.needs())
            .map(|(p, _)| p)
    };
    needs().find(|p| !common(p)).or_else(|| needs().next())
}

/// One worker's scratch: the marking being worked on, dense.
#[derive(Debug, Default)]
pub struct Scratch {
    /// Places of the markings that the net does not have.
    strangers: FxHashMap<Sym, u32>,
    names: Vec<Sym>,
    m: Vec<f64>,
    held: Vec<bool>,
    keys: Vec<u32>,
    values: Vec<f64>,
    saved: Vec<(u32, f64)>,
    candidates: Vec<(i32, u32)>,
    /// A place met that names a state with no moves.
    missed: Option<Sym>,
}

/// A kernel at work on a scratch.
struct Work<'a> {
    k: &'a NetKernel,
    s: &'a mut Scratch,
}

impl Work<'_> {
    fn load(&mut self, marking: &Marking, net: &PetriNet) {
        let known = self.k.program.names.len();
        if self.s.m.len() < known {
            self.s.m.resize(known, 0.0);
            self.s.held.resize(known, false);
        }
        for (place, v) in marking.iter() {
            let i = match self.k.program.index.get(&place) {
                Some(i) => *i,
                None => {
                    if v != 0.0 && net.states.as_ref().is_some_and(|s| s.is_lacking(place)) {
                        self.s.missed = Some(place);
                    }
                    let s = &mut *self.s;
                    *s.strangers.entry(place).or_insert_with(|| {
                        s.names.push(place);
                        s.m.push(0.0);
                        s.held.push(false);
                        s.m.len() as u32 - 1
                    })
                }
            };
            self.s.m[i as usize] = v;
            self.s.held[i as usize] = true;
            self.s.keys.push(i);
        }
    }

    fn clear(&mut self) {
        for i in self.s.keys.drain(..) {
            self.s.m[i as usize] = 0.0;
            self.s.held[i as usize] = false;
        }
    }

    fn dump(&self) -> Marking {
        let known = self.k.program.names.len();
        self.s
            .keys
            .iter()
            .filter(|i| self.s.m[**i as usize] != 0.0)
            .map(|i| {
                let i = *i as usize;
                (
                    if i < known {
                        self.k.program.names[i]
                    } else {
                        self.s.names[i - known]
                    },
                    self.s.m[i],
                )
            })
            .collect()
    }

    #[inline]
    fn write(&mut self, p: u32, v: f64) {
        let i = p as usize;
        if !self.s.held[i] {
            self.s.held[i] = true;
            self.s.keys.push(p);
        }
        self.s.m[i] = v;
        if v != 0.0 && self.k.unwritten.get(i) == Some(&true) {
            self.s.missed = Some(self.k.program.names[i]);
        }
    }

    #[inline]
    fn read(&self, p: u32) -> f64 {
        self.s.m[p as usize]
    }

    #[inline]
    fn weigh(&self, w: u32) -> f64 {
        self.k.program.value(w, &self.s.m)
    }

    fn compact(&mut self) {
        let s = &mut *self.s;
        let (m, held) = (&mut s.m, &mut s.held);
        s.keys.retain(|i| {
            let kept = m[*i as usize] != 0.0;
            if !kept {
                m[*i as usize] = 0.0;
                held[*i as usize] = false;
            }
            kept
        });
    }

    /// `_input_takes`, each take into `values[n + arc]` when `n` is given; the marking is put back.
    fn takes(&mut self, t: usize, n: Option<usize>) -> bool {
        let k = self.k;
        let mut enough = true;
        self.s.saved.clear();
        'rounds: for round in [Turn::Fixed, Turn::Read] {
            for (at, j) in k.inputs.span(t).enumerate() {
                if k.turns[j] != round {
                    continue;
                }
                let arc = k.inputs.items()[j];
                let (take, have) = (self.weigh(arc.weight), self.read(arc.place));
                if have < take {
                    enough = false;
                    break 'rounds;
                }
                if let Some(n) = n {
                    self.s.values[n + at] = take;
                }
                self.s.saved.push((arc.place, have));
                self.s.m[arc.place as usize] = have - take;
            }
        }
        while let Some((p, v)) = self.s.saved.pop() {
            self.s.m[p as usize] = v;
        }
        enough
    }

    fn enabled(&mut self, t: usize) -> bool {
        let k = self.k;
        let (most, fired) = k.limit[t];
        if most >= 0.0 && self.read(fired) >= most {
            return false;
        }
        if k.inputs
            .row(t)
            .iter()
            .any(|a| self.read(a.place) < self.weigh(a.weight))
        {
            return false;
        }
        if k.twice[t] && !self.takes(t, None) {
            return false;
        }
        if k.reads
            .row(t)
            .iter()
            .any(|a| self.read(a.place) < self.weigh(a.weight))
        {
            return false;
        }
        let (side, amount) = k.generic[t];
        if side != NONE {
            let pool = k.pools[side as usize].0;
            let mut pips = 0.0;
            for a in k.inputs.row(t).iter().filter(|a| a.place == pool) {
                pips += self.weigh(a.weight);
            }
            if self.read(pool) - pips < self.weigh(amount) {
                return false;
            }
        }
        k.guards.row(t).iter().all(|g| {
            let (left, right) = (self.read(g.place), self.weigh(g.weight));
            if g.op == Op::Ge {
                left >= right
            } else {
                left <= right
            }
        }) && (k.others[t] == NONE
            || k.takers[k.others[t] as usize]
                .iter()
                .all(|u| !self.enabled(*u as usize)))
    }

    fn fire(&mut self, t: usize) {
        let k = self.k;
        self.s.values.clear();
        for a in k.outputs.row(t).iter().chain(k.inputs.row(t)) {
            let v = self.weigh(a.weight);
            self.s.values.push(v);
        }
        let given = k.outputs.row(t).len();
        if k.twice[t] {
            self.takes(t, Some(given));
        }
        let (side, amount) = k.generic[t];
        let owed = if side == NONE {
            0.0
        } else {
            self.weigh(amount)
        };
        for (j, a) in k.inputs.row(t).iter().enumerate() {
            self.write(a.place, self.read(a.place) - self.s.values[given + j]);
        }
        if side != NONE {
            let (pool, colors) = k.pools[side as usize];
            // colourless first, then the most plentiful colour (WUBRG order on ties)
            let mut order = [5usize, 0, 1, 2, 3, 4];
            let have = colors.map(|p| self.read(p));
            order[1..].sort_by(|a, b| (-have[*a]).partial_cmp(&-have[*b]).expect("a count"));
            let mut left = owed;
            for c in order {
                if left <= 0.0 {
                    break;
                }
                let take = pymin(left, self.read(colors[c]));
                self.write(colors[c], self.read(colors[c]) - take);
                left -= take;
            }
            self.write(pool, self.read(pool) - owed);
        }
        for (from, to) in k.transfers.row(t) {
            let moved = self.read(*from);
            self.write(*from, 0.0);
            self.write(*to, self.read(*to) + moved);
        }
        for p in k.resets.row(t) {
            self.write(*p, 0.0);
        }
        for (j, a) in k.outputs.row(t).iter().enumerate() {
            self.write(a.place, self.read(a.place) + self.s.values[j]);
        }
        let (most, fired) = k.limit[t];
        if most >= 0.0 {
            self.write(fired, self.read(fired) + 1.0);
        }
    }

    /// The enabled transitions, in order: only those of the held places are asked.
    fn ready(&mut self) -> Vec<usize> {
        let k = self.k;
        let mut asked = k.unanchored.clone();
        for i in &self.s.keys {
            if self.s.m[*i as usize] > 0.0 && (*i as usize) < k.by_place.len() {
                asked.extend(k.by_place.row(*i as usize));
            }
        }
        k.in_order(&mut asked);
        let found: Vec<usize> = asked
            .into_iter()
            .map(|t| t as usize)
            .filter(|t| self.enabled(*t))
            .collect();
        debug_assert!(
            (0..k.len())
                .map(|place| k.order.row(place))
                .filter(|t| self.enabled(*t))
                .eq(found.iter().copied()),
            "an enabled move whose place is empty"
        );
        found
    }

    /// Fires urgent transitions until none is enabled: whether any fired.
    fn settle(&mut self) -> bool {
        let k = self.k;
        for step in 0..100_000 {
            let mut found = std::mem::take(&mut self.s.candidates);
            found.clear();
            found.extend(k.always.iter().map(|u| k.urgency(*u)));
            for i in &self.s.keys {
                if self.s.m[*i as usize] > 0.0 && (*i as usize) < k.anchored.len() {
                    found.extend(k.anchored.row(*i as usize).iter().map(|u| k.urgency(*u)));
                }
            }
            found.sort_unstable();
            let pick = found
                .iter()
                .map(|(_, place)| k.order.row(*place as usize))
                .find(|t| self.enabled(*t));
            self.s.candidates = found;
            let Some(t) = pick else { return step > 0 };
            self.fire(t);
            self.compact();
            if self.s.missed.is_some() {
                return true;
            }
        }
        true
    }
}

/// A net a search works on: its semantics through the kernel, with a scratch of its own. Another worker
/// takes another one (`fork`): the net and the kernel are shared.
#[derive(Debug)]
pub struct Live {
    net: Arc<PetriNet>,
    kernel: Arc<NetKernel>,
    scratch: RefCell<Scratch>,
}

impl Deref for Live {
    type Target = PetriNet;
    fn deref(&self) -> &PetriNet {
        &self.net
    }
}

impl Live {
    /// A net with model kinds is first written for no state (`shields::written_for`).
    pub fn new(net: Arc<PetriNet>) -> Self {
        let models = if net.states.is_none() {
            Models::new(&net).map(Arc::new)
        } else {
            None
        };
        let net = models.map_or_else(|| net.clone(), |m| Arc::new(written_for(&net, &m, &[])));
        let kernel = NetKernel::new(&net);
        Self::of(net, kernel)
    }
    fn of(net: Arc<PetriNet>, kernel: NetKernel) -> Self {
        Self {
            net,
            kernel: Arc::new(kernel),
            scratch: RefCell::default(),
        }
    }
    /// The same net with the creature states a position held and it has no moves for (`Stop::Unwritten`).
    pub fn grown(&self) -> Self {
        self.grown_with(&[])
    }
    /// `grown`, with these states too.
    pub fn grown_with(&self, more: &[State]) -> Self {
        if self.net.states.is_none() {
            return Self::new(self.net.clone());
        }
        let (net, grown) = grow(&self.net, more);
        // (one pruned grows from the net it was pruned from: other rows)
        let kernel = if self.net.full.is_none() {
            self.kernel.grown(&net, &grown)
        } else {
            NetKernel::new(&net)
        };
        net.breath.stage("states: kernel", &net);
        Self::of(Arc::new(net), kernel)
    }
    /// Room the rows written again took in the kernel, in items.
    pub fn lost(&self) -> usize {
        self.kernel.lost()
    }
    /// The bytes of its kernel (`NetKernel::bytes`).
    pub fn kernel_bytes(&self) -> usize {
        self.kernel.bytes()
    }
    pub fn fork(&self) -> Self {
        Self {
            net: self.net.clone(),
            kernel: self.kernel.clone(),
            scratch: RefCell::default(),
        }
    }
    pub fn net(&self) -> &Arc<PetriNet> {
        &self.net
    }

    /// The row of a listed move: None for a payment, a name, a larger number, or a move of another net.
    fn row(&self, t: &Transition) -> Option<usize> {
        let moves = &self.net.transitions;
        let row = moves.row_of(t.id);
        if let Some(row) = row
            && std::ptr::eq(Arc::as_ptr(moves.at_row(row)), t)
        {
            return Some(row);
        }
        if self.net.states.is_some() {
            // (a payment and a name are made from the move their id begins with, a larger number from the last ones written)
            let of = || {
                let id = t.id.as_str();
                let id = id.split_once(NAMING).map_or(id, |(plain, _)| plain);
                let plain = id.rsplit_once(GENERIC_FIRST).map_or(id, |(plain, _)| plain);
                let plain = Sym::new(plain);
                let listed = moves.listed(plain).cloned();
                listed.or_else(|| moves.numbers.as_ref()?.make(plain))
            };
            let now = row.map(|row| moves.at_row(row).clone()).or_else(of);
            let now = now.map(|now| now.age.0);
            let old = matches!((t.age.0, now), (Some(was), Some(Some(now))) if was < now);
            assert!(
                !old,
                "{} was listed before a creature state was written: the moves are to be listed again",
                t.id
            );
        }
        None
    }

    fn work<T>(&self, marking: &Marking, on: impl FnOnce(&mut Work) -> T) -> T {
        let mut scratch = self.scratch.borrow_mut();
        let mut work = Work {
            k: &self.kernel,
            s: &mut scratch,
        };
        work.load(marking, &self.net);
        let out = on(&mut work);
        work.clear();
        let missed = scratch.missed.take();
        drop(scratch);
        match (missed, &self.net.states) {
            (Some(place), Some(states)) => states.miss(place),
            _ => out,
        }
    }

    pub fn enabled(&self, marking: &Marking, t: &Transition) -> bool {
        match self.row(t) {
            Some(row) => self.work(marking, |w| w.enabled(row)),
            None => self.net.enabled(marking, t),
        }
    }

    /// The listed moves enabled; only the urgent ones of the highest priority while any is.
    pub fn enabled_transitions(&self, marking: &Marking) -> Vec<Arc<Transition>> {
        let rows = self.work(marking, |w| {
            let mut ready = w.ready();
            let top = ready
                .iter()
                .filter(|t| w.k.urgent[**t])
                .map(|t| w.k.priority[*t])
                .max();
            if let Some(top) = top {
                ready.retain(|t| w.k.urgent[*t] && w.k.priority[*t] == top);
            }
            ready
        });
        rows.into_iter()
            .map(|t| self.net.transitions.at_row(t).clone())
            .collect()
    }

    /// The marking after `t` fires, which must be enabled (`enabled` is tested, as in Python).
    #[track_caller]
    pub fn fire(&self, marking: &Marking, t: &Transition) -> Marking {
        match self.row(t) {
            Some(row) => {
                let after = self.work(marking, |w| {
                    w.enabled(row).then(|| {
                        w.fire(row);
                        w.dump()
                    })
                });
                // (said here, not in the work: the line that asked is the one told)
                assert!(after.is_some(), "{} is not enabled", t.id);
                after.expect("an enabled move")
            }
            None => self.checked(self.net.fire(marking, t)),
        }
    }
    /// A marking not made by the kernel: every state it holds has its moves, or the computation ends.
    pub fn checked(&self, marking: Marking) -> Marking {
        if let Some(states) = &self.net.states {
            let lacking =
                |(p, v): &(Sym, f64)| *v != 0.0 && !self.net.has(*p) && states.is_lacking(*p);
            if let Some((place, _)) = marking.iter().find(lacking) {
                states.miss(place);
            }
        }
        marking
    }

    /// `if enabled: fire`, on one load.
    pub fn try_fire(&self, marking: &Marking, t: &Transition) -> Option<Marking> {
        match self.row(t) {
            Some(row) => self.work(marking, |w| {
                w.enabled(row).then(|| {
                    w.fire(row);
                    w.dump()
                })
            }),
            None => self
                .net
                .enabled(marking, t)
                .then(|| self.checked(self.net.fire(marking, t))),
        }
    }

    /// Fires urgent transitions until none is enabled.
    pub fn settle(&self, marking: &Marking) -> Marking {
        self.work(marking, |w| w.settle().then(|| w.dump()))
            .unwrap_or_else(|| marking.clone())
    }

    /// The marking once every move waiting on the stack has resolved, the last one first.
    pub fn resolve_held(&self, marking: &Marking) -> Marking {
        let mut current = self.settle(marking);
        for _ in 0..64 {
            let Some(first) = self.net.waiting(&current).first().copied() else {
                break;
            };
            let Some(step) = self
                .net
                .resolving(first)
                .into_iter()
                .find(|t| self.enabled(&current, t))
            else {
                break;
            };
            current = self.settle(&self.fire(&current, &step));
        }
        current
    }
}
