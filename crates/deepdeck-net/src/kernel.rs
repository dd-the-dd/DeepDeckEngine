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
use crate::net::{Op, PetriNet, Transition};
use crate::pynum::{pymax, pymin};
use crate::shields::{Models, written_for};
use crate::sym;
use crate::sym::Sym;
use crate::zones::COLORS;
use rustc_hash::FxHashMap;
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

impl Program {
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

    /// The places a weight reads.
    fn places(&self, e: u32, out: &mut Vec<u32>) {
        match self.nodes[e as usize] {
            Weight::Lin { from, to, .. } => {
                out.extend(&self.place[from as usize..to as usize]);
            }
            Weight::Unless { place, inner } => {
                out.push(place);
                self.places(inner, out);
            }
            Weight::Least { a, b } => {
                self.places(a, out);
                self.places(b, out);
            }
        }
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

/// Rows of items, one row per transition (or place).
#[derive(Clone, Debug)]
pub struct Rows<T> {
    head: Vec<u32>,
    items: Vec<T>,
}
impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            head: vec![0],
            items: vec![],
        }
    }
}
impl<T> Rows<T> {
    pub fn push(&mut self, row: impl IntoIterator<Item = T>) {
        self.items.extend(row);
        self.head.push(self.items.len() as u32);
    }
    #[inline]
    pub fn row(&self, i: usize) -> &[T] {
        &self.items[self.span(i)]
    }
    /// Where row `i` lies in `items`.
    #[inline]
    pub fn span(&self, i: usize) -> std::ops::Range<usize> {
        self.head[i] as usize..self.head[i + 1] as usize
    }
    pub fn items(&self) -> &[T] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.head.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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

/// The integer net of one `PetriNet`.
#[derive(Debug, Default)]
pub struct NetKernel {
    program: Program,
    inputs: Rows<Arrow>,
    turns: Vec<Turn>,
    twice: Vec<bool>,
    reads: Rows<Arrow>,
    outputs: Rows<Arrow>,
    guards: Rows<Bar>,
    resets: Rows<u32>,
    transfers: Rows<(u32, u32)>,
    /// (pool, its six colours) per side that pays a generic cost.
    pools: Vec<(u32, [u32; 6])>,
    /// (pool, amount) per transition; `NONE` without a generic part.
    generic: Vec<(u32, u32)>,
    /// (most, the place that counts) per transition; -1 without a limit.
    limit: Vec<(f64, u32)>,
    /// The moves that must all be impossible, per transition (`Transition::last_resort`).
    others: Rows<u32>,
    urgent: Vec<bool>,
    priority: Vec<i32>,
    /// The urgent transitions, and those with no anchor, each by its rank among the urgent ones.
    urgents: Vec<u32>,
    always: Vec<u32>,
    anchored: Rows<u32>,
    /// Every transition, by the place it needs a token from (`anchor`), and those that need none.
    by_place: Rows<u32>,
    unanchored: Vec<u32>,
    /// Every transition by each place `enabled` reads, whatever it asks of it (a token, none, at most some, an amount); the
    /// urgent ones again, by their rank among them.
    readers: Rows<u32>,
    urgent_readers: Rows<u32>,
    top: i32,
    /// The places that name a creature state no move was written for (`shields::States`).
    unwritten: Vec<bool>,
}

impl NetKernel {
    pub fn new(net: &PetriNet) -> Self {
        let mut out = Self::default();
        let mut memo = Memo::default();
        let mut program = Program::default();
        for place in net.places.keys() {
            program.place(*place);
        }
        let mut sides: Map<Sym, u32> = Map::default();
        let mut anchors: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        let mut by_place: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        for (i, t) in net.transitions.values().enumerate() {
            net.breath.take();
            let mut arrows = |arcs: &[(Sym, Expr)]| -> Vec<Arrow> {
                arcs.iter()
                    .map(|(p, w)| Arrow {
                        place: program.place(*p),
                        weight: program.weight(&mut memo, *w),
                    })
                    .collect()
            };
            out.inputs.push(arrows(&t.inputs));
            out.reads.push(arrows(&t.reads));
            out.outputs.push(arrows(&t.outputs));
            let mut twice = false;
            for (place, weight) in &t.inputs {
                let again = t.inputs.iter().filter(|(p, _)| p == place).count() > 1;
                twice |= again;
                out.turns.push(match again {
                    false => Turn::Once,
                    true if weight.constant().is_some() => Turn::Fixed,
                    true => Turn::Read,
                });
            }
            out.twice.push(twice);
            out.guards.push(
                t.guards
                    .iter()
                    .map(|g| Bar {
                        place: program.place(g.place),
                        weight: program.weight(&mut memo, g.rhs),
                        op: g.op,
                    })
                    .collect::<Vec<_>>(),
            );
            out.resets.push(
                t.resets
                    .iter()
                    .map(|p| program.place(*p))
                    .collect::<Vec<_>>(),
            );
            out.transfers.push(
                t.transfers
                    .iter()
                    .map(|(a, b)| (program.place(*a), program.place(*b)))
                    .collect::<Vec<_>>(),
            );
            out.generic.push(match t.generic {
                Some((side, amount)) => {
                    let pools = &mut out.pools;
                    let at = *sides.entry(side).or_insert_with(|| {
                        let pool = program.place(sym!("mana:{side}"));
                        let mut colors = [0; 6];
                        for (slot, c) in colors.iter_mut().zip(COLORS.chars()) {
                            *slot = program.place(sym!("mana:{side}:{c}"));
                        }
                        pools.push((pool, colors));
                        pools.len() as u32 - 1
                    });
                    (at, program.weight(&mut memo, amount))
                }
                None => (NONE, 0),
            });
            out.limit.push(t.max_fires.map_or((-1.0, 0), |n| {
                (n as f64, program.place(sym!("fired:{}", t.id)))
            }));
            out.urgent.push(t.urgent);
            out.priority.push(t.priority);
            let anchor = anchor(t).map(|place| program.place(place));
            match anchor {
                Some(place) => by_place.entry(place).or_default().push(i as u32),
                None => out.unanchored.push(i as u32),
            }
            if t.urgent {
                let u = out.urgents.len() as u32;
                out.top = if u == 0 {
                    t.priority
                } else {
                    out.top.max(t.priority)
                };
                out.urgents.push(i as u32);
                match anchor {
                    Some(place) => anchors.entry(place).or_default().push(u),
                    None => out.always.push(u),
                }
            }
        }
        let mut takers: FxHashMap<Sym, Vec<u32>> = net
            .transitions
            .values()
            .filter_map(|t| Some((t.last_resort?, vec![])))
            .collect();
        if !takers.is_empty() {
            for (i, t) in net.transitions.values().enumerate() {
                if t.last_resort.is_some() {
                    continue;
                }
                let mut places: Vec<Sym> = t.inputs.iter().map(|(p, _)| *p).collect();
                places.sort();
                places.dedup();
                for place in places {
                    if let Some(held) = takers.get_mut(&place) {
                        held.push(i as u32);
                    }
                }
            }
        }
        for t in net.transitions.values() {
            let others = t.last_resort.map(|place| takers[&place].clone());
            out.others.push(others.unwrap_or_default());
        }
        for place in 0..program.names.len() as u32 {
            out.anchored
                .push(anchors.remove(&place).unwrap_or_default());
            out.by_place
                .push(by_place.remove(&place).unwrap_or_default());
        }
        if let Some(states) = &net.states {
            let names = program.names.iter();
            out.unwritten = names
                .map(|p| !net.has(*p) && states.is_lacking(*p))
                .collect();
        }
        out.program = program;
        out.write_readers();
        out
    }

    fn write_readers(&mut self) {
        let known = self.program.names.len();
        let mut readers: Vec<Vec<u32>> = vec![vec![]; known];
        let mut urgent: Vec<Vec<u32>> = vec![vec![]; known];
        let own: Vec<Vec<u32>> = (0..self.len()).map(|t| self.read_by(t)).collect();
        let mut rank = 0;
        for t in 0..self.len() {
            let mut places = own[t].clone();
            for other in self.others.row(t) {
                places.extend(&own[*other as usize]);
            }
            places.sort_unstable();
            places.dedup();
            for p in places {
                readers[p as usize].push(t as u32);
                if self.urgent[t] {
                    urgent[p as usize].push(rank);
                }
            }
            rank += u32::from(self.urgent[t]);
        }
        readers.into_iter().for_each(|row| self.readers.push(row));
        urgent
            .into_iter()
            .for_each(|row| self.urgent_readers.push(row));
    }
    /// The places `enabled` reads for this move, but for those of the moves it is the last resort of.
    fn read_by(&self, t: usize) -> Vec<u32> {
        let mut out = vec![];
        let program = &self.program;
        for a in self.inputs.row(t).iter().chain(self.reads.row(t)) {
            out.push(a.place);
            program.places(a.weight, &mut out);
        }
        for g in self.guards.row(t) {
            out.push(g.place);
            program.places(g.weight, &mut out);
        }
        let (side, amount) = self.generic[t];
        if side != NONE {
            out.push(self.pools[side as usize].0);
            program.places(amount, &mut out);
        }
        let (most, fired) = self.limit[t];
        if most >= 0.0 {
            out.push(fired);
        }
        out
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
    /// Markings whose enabled moves are known, and markings no urgent move is enabled in.
    asked: Bases,
    rests: Bases,
    /// The moves met since `turn` last grew.
    met: Vec<u32>,
    turn: u32,
    /// A place met that names a state with no moves.
    missed: Option<Sym>,
}

/// A marking, and the moves enabled in it.
#[derive(Debug, Default)]
struct Base {
    m: Vec<f64>,
    keys: Vec<u32>,
    found: Vec<usize>,
}
impl Base {
    /// The places that hold another number now.
    fn changed(&self, m: &[f64], held: &[bool], keys: &[u32], out: &mut Vec<u32>) {
        let known = self.m.len();
        out.clear();
        for i in keys.iter().filter(|i| (**i as usize) < known) {
            if m[*i as usize].to_bits() != self.m[*i as usize].to_bits() {
                out.push(*i);
            }
        }
        for i in &self.keys {
            if !held[*i as usize] && self.m[*i as usize].to_bits() != 0 {
                out.push(*i);
            }
        }
    }
    fn hold(&mut self, known: usize, m: &[f64], keys: &[u32], found: Vec<usize>) {
        self.m.resize(known, 0.0);
        for i in self.keys.drain(..) {
            self.m[i as usize] = 0.0;
        }
        self.keys
            .extend(keys.iter().filter(|i| (**i as usize) < known));
        for i in &self.keys {
            self.m[*i as usize] = m[*i as usize];
        }
        self.found = found;
    }
}
#[derive(Debug, Default)]
struct Bases {
    held: Vec<Base>,
    next: usize,
}
impl Bases {
    /// The one the fewest moves read a change from: which, how many, and the places.
    fn nearest(
        &self,
        readers: &Rows<u32>,
        m: &[f64],
        held: &[bool],
        keys: &[u32],
    ) -> Option<(usize, usize, Vec<u32>)> {
        let mut best: Option<(usize, usize, Vec<u32>)> = None;
        let mut changed = vec![];
        for (n, base) in self.held.iter().enumerate() {
            base.changed(m, held, keys, &mut changed);
            let cost: usize = changed
                .iter()
                .map(|p| readers.span(*p as usize).len())
                .sum();
            if best.as_ref().is_none_or(|(_, least, _)| cost < *least) {
                best = Some((n, cost, std::mem::take(&mut changed)));
            }
        }
        best
    }
    /// One more, in place of the oldest.
    fn hold(&mut self, most: usize, known: usize, m: &[f64], keys: &[u32], found: Vec<usize>) {
        if self.held.len() < most {
            self.next = self.held.len();
            self.held.push(Base::default());
        } else {
            self.held.truncate(most);
            self.next = (self.next + 1) % most;
        }
        self.held[self.next].hold(known, m, keys, found);
    }
}

/// MEASURE ONLY: 3 tests only the moves that read a place that changed since a marking whose moves are known, 4 since the
/// nearest of eight such markings. How many are kept, for a way (2 compares them too).
fn kept(way: u8) -> usize {
    match way {
        3 => 1,
        2 | 4 => 8,
        _ => 0,
    }
}
/// MEASURE ONLY: 0 sorts the candidates before they are tested, 1 does not, 2 does both, compares them and counts.
pub static WAY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Settles, their steps, urgent candidates, those tested sorted, tested unsorted; readies, moves asked, moves enabled;
/// readies from a known marking, moves tested there, steps from a known marking, urgent moves tested there.
pub static SEEN: [std::sync::atomic::AtomicU64; 12] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 12];
fn way() -> u8 {
    WAY.load(std::sync::atomic::Ordering::Relaxed)
}
fn saw(what: usize, n: usize) {
    SEEN[what].fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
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
        }) && k.others.row(t).iter().all(|u| !self.enabled(*u as usize))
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

    /// Which of the readers of these places were not met yet, once each.
    fn each_once(&mut self, readers: &Rows<u32>, changed: &[u32], most: usize) -> Vec<u32> {
        let s = &mut *self.s;
        if s.met.len() < most {
            s.met.resize(most, 0);
        }
        s.turn = s.turn.wrapping_add(1);
        if s.turn == 0 {
            s.met.fill(0);
            s.turn = 1;
        }
        let mut out = vec![];
        for p in changed {
            for t in readers.row(*p as usize) {
                if s.met[*t as usize] != s.turn {
                    s.met[*t as usize] = s.turn;
                    out.push(*t);
                }
            }
        }
        out
    }
    /// How many moves are asked when none is known: those of the held places.
    fn asks(&self, rows: &Rows<u32>, always: usize) -> usize {
        let held = self
            .s
            .keys
            .iter()
            .filter(|i| self.s.m[**i as usize] > 0.0 && (**i as usize) < rows.len());
        always + held.map(|i| rows.span(*i as usize).len()).sum::<usize>()
    }
    /// `ready`, from a marking whose moves are known: the moves that read no changed place are as they were.
    fn ready_since(&mut self, way: u8) -> Option<Vec<usize>> {
        let k = self.k;
        let s = &*self.s;
        let near = s.asked.nearest(&k.readers, &s.m, &s.held, &s.keys);
        let (n, cost, changed) = near?;
        if cost >= self.asks(&k.by_place, k.unanchored.len()) {
            return None;
        }
        let again = self.each_once(&k.readers, &changed, k.len());
        let s = &*self.s;
        let mut found: Vec<usize> = s.asked.held[n]
            .found
            .iter()
            .copied()
            .filter(|t| s.met[*t] != s.turn)
            .collect();
        if way == 2 {
            saw(8, 1);
            saw(9, again.len());
        }
        for t in again {
            if self.enabled(t as usize) {
                found.push(t as usize);
            }
        }
        found.sort_unstable();
        Some(found)
    }

    /// The enabled transitions, in order.
    fn ready(&mut self) -> Vec<usize> {
        let way = way();
        let most = kept(way);
        let since = if most > 0 {
            self.ready_since(way)
        } else {
            None
        };
        let found = match since {
            Some(found) if way > 2 => found,
            since => {
                let found = self.ready_of_all();
                if let Some(since) = since {
                    assert_eq!(
                        found, since,
                        "the moves that are ready, from a known marking"
                    );
                }
                found
            }
        };
        if most > 0 {
            let s = &mut *self.s;
            let known = self.k.readers.len();
            s.asked.hold(most, known, &s.m, &s.keys, found.clone());
        }
        found
    }

    /// The enabled transitions, in order: only those of the held places are asked.
    fn ready_of_all(&mut self) -> Vec<usize> {
        let k = self.k;
        let mut asked = k.unanchored.clone();
        for i in &self.s.keys {
            if self.s.m[*i as usize] > 0.0 && (*i as usize) < k.by_place.len() {
                asked.extend(k.by_place.row(*i as usize));
            }
        }
        let way = way();
        let n = asked.len();
        let unsorted: Option<Vec<usize>> = (way > 0).then(|| {
            let mut found: Vec<usize> = asked
                .iter()
                .map(|t| *t as usize)
                .filter(|t| self.enabled(*t))
                .collect();
            found.sort_unstable();
            found
        });
        let found: Vec<usize> = match unsorted {
            Some(found) if way != 2 => found,
            other => {
                asked.sort_unstable();
                let found: Vec<usize> = asked
                    .into_iter()
                    .map(|t| t as usize)
                    .filter(|t| self.enabled(*t))
                    .collect();
                if let Some(other) = other {
                    assert_eq!(found, other, "the moves that are ready");
                    saw(5, 1);
                    saw(6, n);
                    saw(7, found.len());
                }
                found
            }
        };
        debug_assert!(
            (0..k.len())
                .filter(|t| self.enabled(*t))
                .eq(found.iter().copied()),
            "an enabled move whose place is empty"
        );
        found
    }

    /// Nothing urgent is enabled here.
    fn rest(&mut self, most: usize) {
        if most > 0 {
            let s = &mut *self.s;
            let known = self.k.readers.len();
            s.rests.hold(most, known, &s.m, &s.keys, vec![]);
        }
    }
    /// The next urgent move (or that there is none), from a marking that had none: only one that reads a changed place can be
    /// enabled now. `None` when no such marking is near.
    fn urgent_since(&mut self, way: u8) -> Option<Option<usize>> {
        let k = self.k;
        let s = &*self.s;
        let near = s.rests.nearest(&k.urgent_readers, &s.m, &s.held, &s.keys);
        let (_, cost, changed) = near?;
        if cost >= self.asks(&k.anchored, k.always.len()) {
            return None;
        }
        let again = self.each_once(&k.urgent_readers, &changed, k.len());
        let mut best: Option<(i32, u32)> = None;
        let mut tested = 0;
        for u in again {
            let t = k.urgents[u as usize] as usize;
            let one = (k.top - k.priority[t], u);
            if best.is_none_or(|best| one < best) {
                tested += 1;
                if self.enabled(t) {
                    best = Some(one);
                }
            }
        }
        if way == 2 {
            saw(10, 1);
            saw(11, tested);
        }
        Some(best.map(|(_, u)| k.urgents[u as usize] as usize))
    }

    /// Fires urgent transitions until none is enabled: whether any fired.
    fn settle(&mut self) -> bool {
        let k = self.k;
        let rank = |u: u32| (k.top - k.priority[k.urgents[u as usize] as usize], u);
        let way = way();
        if way == 2 {
            saw(0, 1);
        }
        let most = kept(way);
        for step in 0..100_000 {
            let since = if most > 0 {
                self.urgent_since(way)
            } else {
                None
            };
            if let Some(pick) = since
                && way > 2
            {
                let Some(t) = pick else {
                    self.rest(most);
                    return step > 0;
                };
                self.fire(t);
                self.compact();
                if self.s.missed.is_some() {
                    return true;
                }
                continue;
            }
            let mut found = std::mem::take(&mut self.s.candidates);
            found.clear();
            found.extend(k.always.iter().map(|u| rank(*u)));
            for i in &self.s.keys {
                if self.s.m[*i as usize] > 0.0 && (*i as usize) < k.anchored.len() {
                    found.extend(k.anchored.row(*i as usize).iter().map(|u| rank(*u)));
                }
            }
            // the first of those enabled: only one before the best so far is worth a test
            let mut best: Option<(i32, u32)> = None;
            let mut tested = 0;
            if way > 0 {
                for one in &found {
                    if best.is_none_or(|best| *one < best) {
                        tested += 1;
                        if self.enabled(k.urgents[one.1 as usize] as usize) {
                            best = Some(*one);
                        }
                    }
                }
            }
            let best = best.map(|(_, u)| k.urgents[u as usize] as usize);
            let pick = if way != 0 && way != 2 {
                best
            } else {
                found.sort_unstable();
                let mut sorted = 0;
                let pick = found
                    .iter()
                    .map(|(_, u)| k.urgents[*u as usize] as usize)
                    .find(|t| {
                        sorted += 1;
                        self.enabled(*t)
                    });
                if way == 2 {
                    assert_eq!(pick, best, "the urgent move");
                    saw(1, 1);
                    saw(2, found.len());
                    saw(3, sorted);
                    saw(4, tested);
                }
                pick
            };
            self.s.candidates = found;
            if let Some(since) = since {
                assert_eq!(pick, since, "the urgent move, from a known marking");
            }
            let Some(t) = pick else {
                self.rest(most);
                return step > 0;
            };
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
        let kernel = Arc::new(NetKernel::new(&net));
        Self {
            net,
            kernel,
            scratch: RefCell::default(),
        }
    }
    /// The same net with the creature states a position held and it has no moves for (`Stop::Unwritten`).
    pub fn grown(&self) -> Self {
        let states = self.net.states.as_ref();
        Self::new(states.map_or_else(|| self.net.clone(), |s| Arc::new(s.grown(&[]))))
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
        self.net
            .transitions
            .index_of(t.id)
            .filter(|i| std::ptr::eq(Arc::as_ptr(self.net.transitions.at(*i)), t))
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
            .map(|t| self.net.transitions.at(t).clone())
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
