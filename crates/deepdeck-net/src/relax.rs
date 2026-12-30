//! `relaxed.py` and `RelaxKernel`: how far `Victory(me)` is once nothing is ever taken away.
//!
//! The relaxed planning graph with firing budgets, the period jump, the pumps and the FF-style plan
//! extraction. The method and its reasons are in `relaxed.py`'s docstring; the evaluation here follows the
//! compiled kernel (`_netkernel.pyx`), whose layers go through the moves in one fixed order.

use crate::expr::{Expr, Node};
use crate::kernel::{Memo, Program, Rows, Weight};
use crate::marking::Marking;
use crate::moves::optimistic;
use crate::net::{Family, Op, PetriNet, Transition};
use crate::pynum::{first_min, pymax, pymin};
use crate::sym;
use crate::sym::Sym;
use crate::zones::STEPS;
use crate::{Map, Set, constant};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::Arc;

const INF: f64 = f64::INFINITY;
/// `CHOICES`: transitions a player chooses to fire (or that need their choices first).
pub const CHOICES: [&str; 8] = [
    "cast", "land", "mana", "activate", "trigger", "attack", "block", "assign",
];
pub const MAX_LAYERS: i64 = 20_000;

/// How far the layers, the plan's firings and its cost are counted: beyond, a count stays there. Up to it every whole number
/// is exact in a double. The graph's own firings are doubles: they never wrap, and stay in proportion to the amounts they made.
pub const FIRES_CAP: i64 = 1 << 53;

/// `count` (whole, not negative) up to `FIRES_CAP`.
fn counted(count: f64) -> i64 {
    if count >= FIRES_CAP as f64 {
        FIRES_CAP
    } else {
        count as i64
    }
}

/// Why an infinite `h` proves nothing, or why a finite one is not exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capped {
    /// The layer limit stopped the graph.
    Layers,
    /// The round's extrapolation found nothing to unblock while the goal may still grow.
    Extrapolation,
    /// A count reached `FIRES_CAP`: `h` is finite and its plan a guide, not an exact count.
    Fires,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HResult {
    /// Relaxed plan length; infinite when unreachable.
    pub h: f64,
    /// Layer where the goal first holds.
    pub hmax: f64,
    /// Plan length without the control net's passes.
    pub actions: f64,
    pub passes: f64,
    pub plan: Map<Sym, i64>,
    pub relevant_cards: Vec<Sym>,
    pub layers: i64,
    pub jumps: i64,
    pub capped: Option<Capped>,
}

#[derive(Clone, Copy, Debug)]
struct Need {
    place: u32,
    weight: u32,
    value: Option<f64>,
    conserved: bool,
    /// Its blockers: a row of `Relaxation::blockers`.
    blockers: u32,
}

#[derive(Clone, Copy, Debug)]
struct Gift {
    place: u32,
    weight: u32,
    value: Option<f64>,
    slot: u32,
    /// The `Lin` inside its `Unless`es.
    inner: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Condition {
    /// `lo[place] <= rhs`: a structural guard.
    Below(u32, u32),
    /// `lo[place] >= value`: a need nothing in the relaxation fills.
    Stuck(u32, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ConditionKey {
    Below(Sym, Expr),
    Stuck(Sym, u64),
}

#[derive(Clone, Debug)]
struct Pump {
    id: Sym,
    needs: Vec<u32>,
    places: Vec<u32>,
}

/// Compiled once per net and player; `evaluate` runs per marking.
#[derive(Debug)]
pub struct Relaxation {
    net: Arc<PetriNet>,
    pub player: Sym,
    pub budgets: bool,
    /// `reach`: the places something takes from. Nothing is sure to stay there.
    falling: Option<Set<Sym>>,
    pub max_layers: i64,
    period: usize,
    goal: u32,
    program: Program,
    ids: Vec<Sym>,
    by_id: FxHashMap<Sym, u32>,
    rank: Vec<u32>,
    batch: Vec<bool>,
    most: Vec<Option<i64>>,
    conditions: Vec<Condition>,
    asked: Rows<u32>,
    reads: Rows<Need>,
    ge: Rows<Need>,
    consumed: Rows<Need>,
    outputs: Rows<Gift>,
    transfers: Rows<(u32, u32, u32)>,
    slots: Rows<u32>,
    blockers: Rows<u32>,
    anchored: Rows<(u32, f64)>,
    unanchored: Vec<u32>,
    growing: Vec<(u32, Vec<u32>)>,
    pumps: Vec<Pump>,
    /// Each pump's transitions, all of them.
    pub pump_bodies: Map<Sym, Vec<Sym>>,
    scratch: RefCell<Scratch>,
}

/// `_lowering`: places whose growth can lower the weight's pessimistic bound.
fn lowering(weight: Expr) -> Set<Sym> {
    let mut out = weight.helpful(false);
    match weight.node() {
        Node::Unless(place, inner) => {
            out.insert(*place);
            out.extend(lowering(*inner));
        }
        Node::Least(a, b) => {
            out.extend(lowering(*a));
            out.extend(lowering(*b));
        }
        Node::Lin(_) => {}
    }
    out
}

/// A relevant move, its arcs as the relaxation reads them.
struct Compiled {
    t: Arc<Transition>,
    consumed: Vec<(Sym, Expr, bool)>,
    ge: Vec<(Sym, Expr)>,
    outputs: Vec<(Sym, Expr)>,
    transfers: Vec<(Sym, Sym)>,
}

/// What `Relaxation::reach` goes through.
#[derive(Clone, Copy)]
pub struct Reach<'a> {
    /// The moves that can be made at all, whoever makes them.
    pub made: &'a dyn Fn(&Transition) -> bool,
    /// Those after which the net does not say everything: the goal counts as reached.
    pub beyond: &'a dyn Fn(&Transition) -> bool,
    /// What a move gives that never comes.
    pub withheld: &'a dyn Fn(&Transition, Sym) -> bool,
}

fn compile(
    net: &PetriNet,
    player: Sym,
    goal: Sym,
    reach: Option<Reach>,
) -> (Vec<Compiled>, FxHashMap<Sym, Vec<usize>>) {
    let mut producers: FxHashMap<Sym, Vec<usize>> = FxHashMap::default();
    let beyond = |t: &Transition| reach.is_some_and(|reach| (reach.beyond)(t));
    let given = |t: &Transition, p: Sym| !reach.is_some_and(|reach| (reach.withheld)(t, p));
    for (i, t) in net.transitions.values().enumerate() {
        let left_out = match reach {
            Some(reach) => !(reach.made)(t),
            None => {
                t.side.is_some_and(|s| s != player)
                    && (CHOICES.contains(&t.kind.as_str()) || t.told("unseen").truthy())
            }
        };
        if left_out {
            continue;
        }
        if beyond(t) {
            producers.entry(goal).or_default().push(i);
        }
        for place in t
            .outputs
            .iter()
            .map(|(p, _)| *p)
            .filter(|p| given(t, *p))
            .chain(t.transfers.iter().map(|(_, b)| *b))
        {
            producers.entry(place).or_default().push(i);
        }
    }
    let mut wanted = Set::from_iter([goal]);
    let mut frontier = vec![goal];
    let mut relevant: Set<usize> = Set::default();
    while let Some(place) = frontier.pop() {
        for i in producers.get(&place).into_iter().flatten() {
            if !relevant.insert(*i) {
                continue;
            }
            let t = net.transitions.at(*i);
            let mut needs: Set<Sym> = Set::default(); // set order
            for (p, w) in t.inputs.iter().chain(&t.reads) {
                needs.insert(*p);
                needs.extend(w.helpful(false));
            }
            for g in t.guards.iter().filter(|g| g.op == Op::Ge) {
                needs.insert(g.place);
                needs.extend(g.rhs.helpful(false));
            }
            if let Some((side, amount)) = t.generic {
                needs.insert(sym!("mana:{side}"));
                needs.extend(amount.helpful(false));
            }
            t.outputs
                .iter()
                .for_each(|(_, w)| needs.extend(w.helpful(true)));
            needs.extend(t.transfers.iter().map(|(a, _)| *a));
            frontier.extend(needs.into_iter().filter(|p| wanted.insert(*p)));
        }
    }
    let compiled = relevant
        .into_iter()
        .map(|i| {
            let written = net.transitions.at(i);
            let t = optimistic(net, written).map_or_else(|| written.clone(), Arc::new);
            let request = t.told("request");
            let mut consumed: Vec<(Sym, Expr, bool)> = t
                .inputs
                .iter()
                .map(|(p, w)| {
                    let conserved = net.places.get(p).is_none_or(|held| held.conserved);
                    (*p, *w, conserved && (!request.truthy() || *request == **p))
                })
                .collect();
            if let Some((side, amount)) = t.generic {
                consumed.push((sym!("mana:{side}"), amount, true));
            }
            Compiled {
                consumed,
                ge: t
                    .guards
                    .iter()
                    .filter(|g| g.op == Op::Ge)
                    .map(|g| (g.place, g.rhs))
                    .collect(),
                outputs: t
                    .outputs
                    .iter()
                    .copied()
                    .filter(|(p, _)| wanted.contains(p) && given(written, *p))
                    .chain(beyond(written).then(|| (goal, constant(1.0))))
                    .collect(),
                transfers: t
                    .transfers
                    .iter()
                    .copied()
                    .filter(|(_, b)| wanted.contains(b))
                    .collect(),
                t,
            }
        })
        .collect();
    (compiled, producers)
}

impl Relaxation {
    pub fn new(net: Arc<PetriNet>, player: Sym, budgets: bool) -> Self {
        Self::within(net, player, budgets, None)
    }

    /// The one whose infinite `h` (`capped`: None) is a proof: no order of these moves reaches the goal. Where `new` reads the
    /// least of a place as what it holds at first, this one reads nothing once a move may take from it.
    pub fn reach(net: Arc<PetriNet>, player: Sym, reach: Reach) -> Self {
        Self::within(net, player, true, Some(reach))
    }

    fn within(net: Arc<PetriNet>, player: Sym, budgets: bool, reach: Option<Reach>) -> Self {
        let goal = sym!("Victory:{player}");
        let falling = reach.map(|reach| {
            let made = net.transitions.values().filter(|t| (reach.made)(t));
            let mut falling: Set<Sym> = Set::default();
            for t in made {
                falling.extend(t.inputs.iter().map(|(p, _)| *p));
                falling.extend(t.transfers.iter().map(|(p, _)| *p));
                falling.extend(t.resets.iter().copied());
                falling.extend(t.generic.map(|(side, _)| sym!("mana:{side}")));
            }
            falling
        });
        let (compiled, producers) = compile(&net, player, goal, reach);
        let mut program = Program::default();
        let mut memo = Memo::default();
        net.places.keys().for_each(|p| {
            program.place(*p);
        });
        let ids: Vec<Sym> = compiled.iter().map(|c| c.t.id).collect();
        let mut sorted: Vec<usize> = (0..ids.len()).collect();
        sorted.sort_unstable_by_key(|i| ids[*i]);
        let mut rank = vec![0; ids.len()];
        sorted
            .iter()
            .enumerate()
            .for_each(|(r, i)| rank[*i] = r as u32);
        let mut out = Self {
            period: STEPS.len() * net.players.len(),
            goal: program.place(goal),
            player,
            budgets,
            falling,
            max_layers: MAX_LAYERS,
            by_id: ids
                .iter()
                .enumerate()
                .map(|(i, id)| (*id, i as u32))
                .collect(),
            rank,
            batch: ids
                .iter()
                .map(|id| net.transitions.listed(*id).is_some_and(|t| t.batch))
                .collect(),
            most: compiled.iter().map(|c| c.t.max_fires).collect(),
            ids,
            net,
            program: Program::default(),
            conditions: vec![],
            asked: Rows::default(),
            reads: Rows::default(),
            ge: Rows::default(),
            consumed: Rows::default(),
            outputs: Rows::default(),
            transfers: Rows::default(),
            slots: Rows::default(),
            blockers: Rows::default(),
            anchored: Rows::default(),
            unanchored: vec![],
            growing: vec![],
            pumps: vec![],
            pump_bodies: Map::default(),
            scratch: RefCell::default(),
        };
        let mut known: Map<ConditionKey, u32> = Map::default();
        let mut slots_made = 0;
        for (i, c) in compiled.iter().enumerate() {
            let mut below = Vec::new();
            for g in
                c.t.guards
                    .iter()
                    .filter(|g| g.op == Op::Le && g.family == Family::Structural)
            {
                below.push(ConditionKey::Below(g.place, g.rhs));
            }
            for (p, w) in c
                .consumed
                .iter()
                .map(|(p, w, _)| (p, w))
                .chain(c.t.reads.iter().map(|(p, w)| (p, w)))
            {
                if !producers.contains_key(p) && w.needs() {
                    below.push(ConditionKey::Stuck(
                        *p,
                        w.constant().unwrap_or(0.0).to_bits(),
                    ));
                }
            }
            let mut asked = Vec::new();
            for key in below {
                let next = out.conditions.len() as u32;
                let id = *known.entry(key).or_insert(next);
                if id == next {
                    out.conditions.push(match key {
                        ConditionKey::Below(p, w) => {
                            Condition::Below(program.place(p), program.weight(&mut memo, w))
                        }
                        ConditionKey::Stuck(p, v) => {
                            Condition::Stuck(program.place(p), f64::from_bits(v))
                        }
                    });
                }
                asked.push(id);
            }
            out.asked.push(asked);
            let blockers = &mut out.blockers;
            let mut need = |p: Sym, w: Expr, conserved: bool| {
                let mut lower: Vec<Sym> = lowering(w).into_iter().collect();
                lower.sort_unstable();
                blockers.push(
                    std::iter::once(p)
                        .chain(lower)
                        .map(|q| program.place(q))
                        .collect::<Vec<_>>(),
                );
                Need {
                    place: program.place(p),
                    weight: program.weight(&mut memo, w),
                    value: w.constant(),
                    conserved,
                    blockers: blockers.len() as u32 - 1,
                }
            };
            let reads: Vec<Need> = c.t.reads.iter().map(|(p, w)| need(*p, *w, false)).collect();
            let ge: Vec<Need> = c.ge.iter().map(|(p, w)| need(*p, *w, false)).collect();
            let consumed: Vec<Need> = c
                .consumed
                .iter()
                .map(|(p, w, kept)| need(*p, *w, *kept))
                .collect();
            out.reads.push(reads);
            out.ge.push(ge);
            out.consumed.push(consumed);
            let mut slots: Map<Sym, u32> = Map::default();
            let mut slot = |p: Sym| {
                let next = slots_made + slots.len() as u32;
                *slots.entry(p).or_insert(next)
            };
            let gifts: Vec<Gift> = c
                .outputs
                .iter()
                .map(|(p, w)| {
                    let mut inner = *w;
                    while let Node::Unless(_, held) = inner.node() {
                        inner = *held;
                    }
                    Gift {
                        place: program.place(*p),
                        weight: program.weight(&mut memo, *w),
                        value: w.constant(),
                        slot: slot(*p),
                        inner: inner.as_lin().map(|_| program.weight(&mut memo, inner)),
                    }
                })
                .collect();
            let transfers: Vec<_> = c
                .transfers
                .iter()
                .map(|(a, b)| (program.place(*a), program.place(*b), slot(*b)))
                .collect();
            slots_made += slots.len() as u32;
            out.outputs.push(gifts);
            out.transfers.push(transfers);
            out.slots
                .push(slots.keys().map(|p| program.place(*p)).collect::<Vec<_>>());
            if budgets
                && matches!(c.t.kind.as_str(), "cast" | "activate")
                && c.outputs.iter().any(|(_, w)| w.constant().is_none())
            {
                let raised: Set<Sym> = c
                    .outputs
                    .iter()
                    .filter(|(_, w)| w.constant().is_none())
                    .flat_map(|(_, w)| w.helpful(true))
                    .collect();
                let mut raised: Vec<Sym> = raised.into_iter().collect();
                raised.sort_unstable();
                out.growing.push((
                    i as u32,
                    raised.into_iter().map(|p| program.place(p)).collect(),
                ));
            }
        }
        out.anchor(&program);
        out.program = program;
        out
    }

    /// Each move under one place it needs a constant number of tokens from: the one fewest moves need, most
    /// often empty.
    fn anchor(&mut self, program: &Program) {
        let mut sharing: FxHashMap<u32, usize> = FxHashMap::default();
        let needs: Vec<Vec<(u32, f64)>> = (0..self.ids.len())
            .map(|c| {
                let needs: Vec<(u32, f64)> = self
                    .reads
                    .row(c)
                    .iter()
                    .chain(self.ge.row(c))
                    .chain(self.consumed.row(c))
                    .filter_map(|n| n.value.filter(|v| *v > 0.0).map(|v| (n.place, v)))
                    .collect();
                for place in needs.iter().map(|(p, _)| *p).collect::<Set<_>>() {
                    *sharing.entry(place).or_default() += 1;
                }
                needs
            })
            .collect();
        let mut anchored: FxHashMap<u32, Vec<(u32, f64)>> = FxHashMap::default();
        for (c, needs) in needs.into_iter().enumerate() {
            match first_min(needs, |(p, v)| (sharing[p], -v, program.names[*p as usize])) {
                Some((place, value)) => anchored.entry(place).or_default().push((c as u32, value)),
                None => self.unanchored.push(c as u32),
            }
        }
        for place in 0..program.names.len() as u32 {
            let mut row = anchored.remove(&place).unwrap_or_default();
            row.sort_by(|a, b| a.1.partial_cmp(&b.1).expect("a count"));
            self.anchored.push(row);
        }
    }

    /// The compiled moves' ids (`relaxation.compiled`).
    pub fn compiled(&self) -> &[Sym] {
        &self.ids
    }
    pub fn is_compiled(&self, id: Sym) -> bool {
        self.by_id.contains_key(&id)
    }

    /// `set_pumps`: (id, the body's transitions, the places one iteration grows).
    pub fn set_pumps(&mut self, pumps: impl IntoIterator<Item = (Sym, Vec<Sym>, Vec<Sym>)>) {
        self.pumps.clear();
        self.pump_bodies.clear();
        for (id, body, places) in pumps {
            let moves: Set<Sym> = body
                .into_iter()
                .filter(|t| self.net.transitions.contains(*t))
                .collect();
            let needs: Vec<u32> = moves
                .iter()
                .filter_map(|t| self.by_id.get(t).copied())
                .collect();
            let grows: Set<Sym> = places.into_iter().collect();
            if !needs.is_empty() && !grows.is_empty() && !self.pump_bodies.contains_key(&id) {
                let places = grows.iter().map(|p| self.program.place(*p)).collect();
                self.pumps.push(Pump { id, needs, places });
                self.pump_bodies.insert(id, moves.into_iter().collect());
            }
        }
        *self.scratch.borrow_mut() = Scratch::default(); // the places may have grown
    }

    /// h at `marking`; `omega`: with the pumps.
    pub fn evaluate(&self, marking: &Marking, omega: bool) -> HResult {
        let mut scratch = self.scratch.borrow_mut();
        scratch.size(self);
        let out = Eval {
            r: self,
            s: &mut scratch,
            omega,
        }
        .run(marking);
        scratch.reset(self);
        out
    }

    fn result(
        &self,
        h: f64,
        hmax: f64,
        plan: Map<Sym, i64>,
        layers: i64,
        jumps: i64,
        capped: Option<Capped>,
    ) -> HResult {
        let steps = || {
            plan.iter()
                .filter_map(|(id, n)| self.net.transitions.get(*id).map(|t| (t, *n)))
        };
        let passes = pymin(
            h,
            steps()
                .filter(|(t, _)| t.is("pass"))
                .map(|(_, n)| n)
                .sum::<i64>() as f64,
        );
        let mut cards: Vec<Sym> = steps()
            .filter_map(|(t, _)| t.card)
            .filter(|c| !c.is_empty())
            .collect();
        cards.sort_unstable();
        cards.dedup();
        let known = h != INF;
        HResult {
            h,
            hmax,
            actions: if known { h - passes } else { INF },
            passes: if known { passes } else { INF },
            relevant_cards: cards,
            plan,
            layers,
            jumps,
            capped,
        }
    }
}

/// A dense row of counts that remembers which were touched, in the order they were.
#[derive(Debug, Default)]
struct Dense {
    v: Vec<f64>,
    on: Vec<bool>,
    list: Vec<u32>,
}
impl Dense {
    fn size(&mut self, n: usize) {
        if self.v.len() < n {
            self.v.resize(n, 0.0);
            self.on.resize(n, false);
        }
    }
    #[inline]
    fn at(&self, i: u32) -> f64 {
        self.v[i as usize]
    }
    #[inline]
    fn set(&mut self, i: u32, v: f64) {
        if !self.on[i as usize] {
            self.on[i as usize] = true;
            self.list.push(i);
        }
        self.v[i as usize] = v;
    }
    #[inline]
    fn add(&mut self, i: u32, more: f64) {
        self.set(i, self.v[i as usize] + more);
    }
    fn clear(&mut self) {
        for i in self.list.drain(..) {
            self.v[i as usize] = 0.0;
            self.on[i as usize] = false;
        }
    }
}

/// What one layer grew: places, firings, outputs by slot.
#[derive(Debug, Default)]
struct Layer {
    places: Vec<(u32, f64)>,
    fired: Vec<(u32, f64)>,
    slots: Vec<(u32, f64)>,
}

#[derive(Debug, Default)]
struct Scratch {
    strangers: FxHashMap<Sym, u32>,
    places: usize,
    lo: Dense,
    hi: Dense,
    moved: Dense,
    spent: Dense,
    delta: Dense,
    rate: Dense,
    supply: Dense,
    need: Dense,
    released: Vec<u32>,
    released_list: Vec<u32>,
    blocked: Vec<Vec<u32>>,
    blocked_list: Vec<u32>,
    grown: Vec<u32>,
    grown_list: Vec<u32>,
    verdict: Vec<Option<bool>>,
    held: Vec<Option<bool>>,
    fires: Vec<f64>,
    peak: Vec<f64>,
    /// The first layer it fired in; 0 before.
    first: Vec<i64>,
    fired_list: Vec<u32>,
    plan: Vec<i64>,
    plan_list: Vec<u32>,
    mark: Vec<u64>,
    stamp: u64,
    produced: Vec<f64>,
    now: Dense,
    history: std::collections::VecDeque<Layer>,
}

impl Scratch {
    fn size(&mut self, r: &Relaxation) {
        if self.fires.len() != r.ids.len() || self.places == 0 {
            let n = r.ids.len();
            self.places = r.program.names.len();
            self.verdict = vec![None; n];
            self.held = vec![None; r.conditions.len()];
            (self.fires, self.peak, self.first, self.plan) =
                (vec![0.0; n], vec![0.0; n], vec![0; n], vec![0; n]);
            self.mark = vec![0; n];
            self.produced = vec![0.0; r.slots.items().len()];
            self.now.size(r.slots.items().len());
            self.grow();
        }
    }
    fn grow(&mut self) {
        let n = self.places;
        for row in [
            &mut self.lo,
            &mut self.hi,
            &mut self.moved,
            &mut self.spent,
            &mut self.delta,
            &mut self.rate,
            &mut self.supply,
            &mut self.need,
        ] {
            row.size(n);
        }
        self.released.resize(n, 0);
        self.blocked.resize(n, vec![]);
        self.grown.resize(n, 0);
    }
    fn place(&mut self, r: &Relaxation, name: Sym) -> u32 {
        if let Some(i) = r
            .program
            .index
            .get(&name)
            .or_else(|| self.strangers.get(&name))
        {
            return *i;
        }
        let i = self.places as u32;
        self.strangers.insert(name, i);
        self.places += 1;
        self.grow();
        i
    }
    fn clear_blocked(&mut self) {
        for p in self.blocked_list.drain(..) {
            self.blocked[p as usize].clear();
        }
    }
    fn reset(&mut self, r: &Relaxation) {
        for row in [
            &mut self.lo,
            &mut self.hi,
            &mut self.moved,
            &mut self.spent,
            &mut self.delta,
            &mut self.rate,
            &mut self.supply,
            &mut self.need,
            &mut self.now,
        ] {
            row.clear();
        }
        self.released_list
            .drain(..)
            .for_each(|p| self.released[p as usize] = 0);
        self.clear_blocked();
        self.grown_list
            .drain(..)
            .for_each(|p| self.grown[p as usize] = 0);
        self.verdict.fill(None);
        self.held.fill(None);
        for c in self.fired_list.drain(..) {
            let i = c as usize;
            (self.fires[i], self.peak[i], self.first[i], self.plan[i]) = (0.0, 0.0, 0, 0);
            self.produced[r.slots.span(i)].fill(0.0);
        }
        self.plan_list.clear();
        self.history.clear();
    }
}

struct Eval<'a> {
    r: &'a Relaxation,
    s: &'a mut Scratch,
    omega: bool,
}

/// What a move gives more, for what the marking has become: (move, its output arc, how much).
type Late = Vec<(u32, usize, f64)>;

impl Eval<'_> {
    #[inline]
    fn low(&self, weight: u32) -> f64 {
        self.r
            .program
            .bound(weight, &self.s.hi.v, &self.s.lo.v, false)
    }
    #[inline]
    fn high(&self, weight: u32) -> f64 {
        self.r
            .program
            .bound(weight, &self.s.hi.v, &self.s.lo.v, true)
    }

    fn alive(&mut self, c: u32) -> bool {
        if let Some(verdict) = self.s.verdict[c as usize] {
            return verdict;
        }
        let r = self.r;
        let verdict = r.asked.row(c as usize).iter().all(|i| {
            let i = *i as usize;
            if let Some(ok) = self.s.held[i] {
                return ok;
            }
            let ok = match r.conditions[i] {
                Condition::Below(p, w) => self.s.lo.at(p) <= self.high(w),
                Condition::Stuck(p, v) => self.s.hi.at(p) >= v, // (nothing adds to it: what it held at first)
            };
            self.s.held[i] = Some(ok);
            ok
        });
        self.s.verdict[c as usize] = Some(verdict);
        verdict
    }

    /// `_try`: how often `c` fires in this layer, or the row of the places whose growth may let it.
    fn attempt(&self, c: u32) -> Result<f64, Option<u32>> {
        let (r, i) = (self.r, c as usize);
        let fires = self.s.fires[i];
        let mut allowed = INF;
        if let Some(most) = r.most[i] {
            allowed = most as f64 - fires;
            if allowed <= 0.0 {
                return Err(None);
            }
        }
        for n in r.reads.row(i).iter().chain(r.ge.row(i)) {
            if self.s.hi.at(n.place) < n.value.unwrap_or_else(|| self.low(n.weight)) {
                return Err(Some(n.blockers));
            }
        }
        for n in r.consumed.row(i) {
            let (w, have) = (
                n.value.unwrap_or_else(|| self.low(n.weight)),
                self.s.hi.at(n.place),
            );
            if have < w {
                return Err(Some(n.blockers));
            }
            if r.budgets && n.conserved && w > 0.0 && have != INF {
                allowed = pymin(allowed, (have / w + 1e-9).floor() - fires);
                if allowed <= 0.0 {
                    return Err(Some(n.blockers));
                }
            }
        }
        Ok(if allowed == INF || !r.budgets {
            1.0
        } else {
            allowed
        })
    }

    fn join(&mut self, c: u32, into: &mut Vec<u32>) {
        if self.s.mark[c as usize] != self.s.stamp {
            self.s.mark[c as usize] = self.s.stamp;
            into.push(c);
        }
    }

    fn release(&mut self, p: u32, amount: f64, into: &mut Vec<u32>) {
        let r = self.r;
        if p as usize >= r.anchored.len() {
            return;
        }
        let row = r.anchored.row(p as usize);
        let from = self.s.released[p as usize] as usize;
        let to = from
            + row[from..]
                .iter()
                .take_while(|(_, need)| *need <= amount)
                .count();
        if to > from {
            row[from..to].iter().for_each(|(c, _)| self.join(*c, into));
            if from == 0 {
                self.s.released_list.push(p);
            }
            self.s.released[p as usize] = to as u32;
        }
    }

    fn block(&mut self, p: u32, c: u32) {
        let held = &mut self.s.blocked[p as usize];
        if held.is_empty() {
            self.s.blocked_list.push(p);
        }
        held.push(c);
    }
    fn block_on(&mut self, blockers: Option<u32>, c: u32) {
        let r = self.r;
        if let Some(row) = blockers {
            r.blockers
                .row(row as usize)
                .iter()
                .for_each(|p| self.block(*p, c));
        }
    }
    fn unblock(&mut self, p: u32, into: &mut Vec<u32>) {
        let mut held = std::mem::take(&mut self.s.blocked[p as usize]);
        for c in held.drain(..) {
            self.join(c, into);
        }
        self.s.blocked[p as usize] = held;
    }

    fn gap(&self, need: f64, p: u32, w: f64) -> f64 {
        let gap = w - self.s.hi.at(p);
        if gap <= 0.0 {
            need
        } else if self.s.rate.at(p) <= 0.0 {
            INF
        } else {
            pymax(need, (gap / self.s.rate.at(p) - 1e-9).ceil())
        }
    }

    /// `_periods_to_next`: whole periods until some move that never fired becomes applicable.
    fn periods(&mut self, alive: &[u32]) -> f64 {
        let r = self.r;
        for layer in &self.s.history {
            layer
                .places
                .iter()
                .for_each(|(p, amount)| self.s.rate.add(*p, *amount));
        }
        let mut best = INF;
        for c in alive
            .iter()
            .map(|c| *c as usize)
            .filter(|c| self.s.fires[*c] <= 0.0)
        {
            let mut need = 1.0;
            for n in r
                .reads
                .row(c)
                .iter()
                .chain(r.ge.row(c))
                .chain(r.consumed.row(c))
            {
                need = self.gap(need, n.place, self.low(n.weight));
                if need == INF {
                    break;
                }
            }
            best = pymin(best, need);
        }
        self.s.rate.clear();
        best
    }

    /// `_late_growth`: what the firings so far of each cast or activation would give more had they waited.
    fn late_growth(&mut self) -> Late {
        let r = self.r;
        let mut out = Vec::new();
        for (c, _) in &r.growing {
            let i = *c as usize;
            if self.s.fires[i] <= 0.0 {
                continue;
            }
            let gifts = r.outputs.row(i);
            // what its output places got without it: a firing never reads what it gives itself
            let mut own: Vec<(u32, f64)> = Vec::new();
            for g in gifts {
                let have = self.s.hi.at(g.place);
                if have != INF && !own.iter().any(|(p, _)| *p == g.place) {
                    own.push((g.place, have));
                    self.s.hi.v[g.place as usize] = have - self.s.produced[g.slot as usize];
                }
            }
            for (j, g) in gifts.iter().enumerate() {
                if g.value.is_some()
                    || gifts[..j]
                        .iter()
                        .any(|h| h.slot == g.slot && h.value.is_none())
                {
                    continue;
                }
                let mut total = 0.0;
                for h in gifts.iter().filter(|h| h.slot == g.slot) {
                    total += h.value.unwrap_or_else(|| self.high(h.weight));
                }
                let more = total * self.s.fires[i] - self.s.produced[g.slot as usize];
                if more > 1e-9 {
                    out.push((*c, j, more));
                }
            }
            own.into_iter()
                .for_each(|(p, v)| self.s.hi.v[p as usize] = v);
        }
        out
    }

    /// `_goal_may_grow`: the closure of the places that may still grow. `need` marks them (it is unused
    /// before the extraction, which does not run after this).
    fn goal_may_grow(&mut self, alive: &[u32]) -> bool {
        let r = self.r;
        self.s.clear_blocked();
        self.s.stamp += 1;
        let mut queue = Vec::new();
        for c in alive {
            match self.attempt(*c) {
                Ok(_) => self.open_growth(*c, &mut queue),
                Err(blockers) => self.block_on(blockers, *c),
            }
        }
        for (c, places) in &r.growing {
            if self.s.fires[*c as usize] > 0.0 {
                places.iter().for_each(|p| self.block(*p, *c));
            }
        }
        while let Some(p) = queue.pop() {
            for c in std::mem::take(&mut self.s.blocked[p as usize]) {
                if self.s.mark[c as usize] != self.s.stamp {
                    self.open_growth(c, &mut queue);
                }
            }
        }
        self.s.need.on[r.goal as usize]
    }

    fn open_growth(&mut self, c: u32, queue: &mut Vec<u32>) {
        let (r, i) = (self.r, c as usize);
        self.s.mark[i] = self.s.stamp;
        let grown = r
            .outputs
            .row(i)
            .iter()
            .filter(|g| g.value.is_none_or(|v| v > 0.0))
            .map(|g| g.place);
        for p in grown.chain(r.transfers.row(i).iter().map(|(_, to, _)| *to)) {
            if !self.s.need.on[p as usize] {
                self.s.need.set(p, 0.0);
                queue.push(p);
            }
        }
    }

    // -- the plan, extracted backwards

    fn preconditions(&self, c: u32, reps: i64, queue: &mut Vec<(u32, f64)>) {
        let (r, i) = (self.r, c as usize);
        for n in r.consumed.row(i) {
            let w = self.low(n.weight);
            if w > 0.0 {
                queue.push((
                    n.place,
                    if r.budgets && n.conserved {
                        w * reps as f64
                    } else {
                        w
                    },
                ));
            }
        }
        for n in r.reads.row(i) {
            let w = self.low(n.weight);
            if w > 0.0 {
                queue.push((n.place, w));
            }
        }
        queue.extend(r.ge.row(i).iter().map(|n| (n.place, self.low(n.weight))));
    }

    fn output_needs(&self, c: u32, place: u32, amount: f64, queue: &mut Vec<(u32, f64)>) {
        let (r, i) = (self.r, c as usize);
        queue.extend(
            r.transfers
                .row(i)
                .iter()
                .filter(|(_, to, _)| *to == place)
                .map(|(from, _, _)| (*from, amount)),
        );
        for g in r
            .outputs
            .row(i)
            .iter()
            .filter(|g| g.place == place && g.value.is_none())
        {
            let Some(Weight::Lin {
                constant, from, to, ..
            }) = g.inner.map(|e| r.program.node(e))
            else {
                continue;
            };
            let terms: Vec<(f64, u32)> = (from as usize..to as usize)
                .filter(|j| r.program.coef[*j] > 0.0 && !r.program.harmful[*j])
                .map(|j| (r.program.coef[j], r.program.place[j]))
                .collect();
            let mut total = 0.0;
            for (coef, p) in &terms {
                total += coef * self.s.hi.at(*p);
            }
            if total <= 0.0 {
                continue;
            }
            let need = pymax(0.0, amount - constant);
            if total == INF {
                if let Some((coef, p)) = terms.iter().find(|(_, p)| self.s.hi.at(*p) == INF) {
                    queue.push((*p, need / coef));
                }
                continue;
            }
            for (coef, p) in terms {
                let share = coef * self.s.hi.at(p) / total;
                if share > 0.0 {
                    queue.push((p, need * share / coef));
                }
            }
        }
    }

    /// The conserved places `c` spends, with how much each firing takes of them.
    fn spends(&self, c: u32) -> Vec<(u32, f64)> {
        self.r
            .consumed
            .row(c as usize)
            .iter()
            .filter(|n| n.conserved)
            .map(|n| (n.place, n.value.unwrap_or_else(|| self.low(n.weight))))
            .filter(|(p, w)| *w > 0.0 && self.s.hi.at(*p) != INF)
            .collect()
    }

    fn extract(&mut self) {
        let r = self.r;
        // (place, first layer, -what a firing gives, rank, move)
        let mut achievers: Vec<(u32, i64, f64, u32, u32)> = Vec::new();
        for c in &self.s.fired_list {
            let i = *c as usize;
            let n = self.s.fires[i];
            for s in r.slots.span(i).filter(|_| n > 0.0) {
                let amount = self.s.produced[s];
                if amount > 0.0 {
                    achievers.push((
                        r.slots.items()[s],
                        self.s.first[i],
                        -amount / n,
                        r.rank[i],
                        *c,
                    ));
                }
            }
        }
        achievers.sort_by(|a, b| a.partial_cmp(b).expect("counts"));
        let mut queue = vec![(r.goal, 1.0)];
        let mut steps = 0;
        while steps < 200_000 {
            let Some((place, want)) = queue.pop() else {
                break;
            };
            steps += 1;
            let base = self.s.lo.at(place);
            let asked = if self.s.need.on[place as usize] {
                self.s.need.at(place)
            } else {
                base
            };
            if want <= pymax(base, asked) + 1e-9 {
                continue;
            }
            self.s.need.set(place, want);
            let mut deficit = want - base - self.s.supply.at(place);
            let pump = self.s.grown[place as usize];
            if deficit > 1e-9 && pump > 0 {
                self.s.plan_list.push(r.ids.len() as u32 + pump - 1);
                r.pumps[pump as usize - 1]
                    .places
                    .iter()
                    .for_each(|p| self.s.supply.set(*p, INF));
                continue;
            }
            let from = achievers.partition_point(|a| a.0 < place);
            for (_, _, given, _, c) in achievers[from..].iter().take_while(|a| a.0 == place) {
                if deficit <= 1e-9 {
                    break;
                }
                let (per, c, i) = (-given, *c, *c as usize);
                let mut room = counted(self.s.fires[i]) - self.s.plan[i];
                if r.budgets && room > 0 {
                    for (p, w) in self.spends(c) {
                        let left = ((self.s.hi.at(p) - self.s.spent.at(p)) / w + 1e-9).floor();
                        if left < room as f64 {
                            room = left as i64;
                        }
                    }
                }
                if room <= 0 {
                    continue;
                }
                let wanted = deficit / per - 1e-9;
                let add = if wanted >= room as f64 {
                    room
                } else {
                    (wanted.ceil() as i64).max(1)
                };
                if self.s.plan[i] == 0 {
                    self.s.plan_list.push(c);
                }
                self.s.plan[i] += add;
                if r.budgets {
                    self.spends(c)
                        .into_iter()
                        .for_each(|(p, w)| self.s.spent.add(p, w * add as f64));
                }
                let n = self.s.fires[i];
                for s in r.slots.span(i) {
                    let (amount, p) = (self.s.produced[s], r.slots.items()[s]);
                    // a transfer supplies only the place it was chosen for (its source is then asked)
                    if amount > 0.0
                        && (p == place || !r.transfers.row(i).iter().any(|(_, to, _)| *to == p))
                    {
                        self.s.supply.add(p, amount / n * add as f64);
                    }
                }
                self.preconditions(c, self.s.plan[i], &mut queue);
                self.output_needs(c, place, pymin(per, deficit / add as f64), &mut queue);
                deficit -= per * add as f64;
            }
        }
    }

    fn run(&mut self, marking: &Marking) -> HResult {
        let r = self.r;
        let pumps: &[Pump] = if self.omega { &r.pumps } else { &[] };
        let mut running = vec![false; pumps.len()];
        self.s.stamp += 1;
        let falls = |name: Sym| r.falling.as_ref().is_some_and(|held| held.contains(&name));
        let mut start: Vec<(u32, f64)> = Vec::new();
        for (name, v) in marking.iter() {
            let p = self.s.place(r, name);
            self.s
                .lo
                .set(p, if falls(name) { pymin(0.0, v) } else { v });
            self.s.hi.set(p, v);
            start.push((p, v));
        }
        let mut agenda = Vec::new();
        r.unanchored.iter().for_each(|c| self.join(*c, &mut agenda));
        for (p, v) in start.into_iter().filter(|(_, v)| *v > 0.0) {
            self.release(p, v, &mut agenda);
        }
        let (mut layer, mut computed, mut jumps, mut quiet) = (0i64, 0i64, 0i64, 0usize);
        let mut alive: Option<Vec<u32>> = None;
        while self.s.hi.at(r.goal) < 1.0 {
            if computed >= r.max_layers {
                return r.result(
                    INF,
                    INF,
                    Map::default(),
                    computed,
                    jumps,
                    Some(Capped::Layers),
                );
            }
            layer += 1;
            computed += 1;
            let late = self.late_growth();
            let mut batch: Vec<(u32, f64)> = Vec::new();
            for c in std::mem::take(&mut agenda) {
                if !self.alive(c) {
                    continue;
                }
                match self.attempt(c) {
                    Ok(k) => batch.push((c, k)),
                    Err(blockers) => self.block_on(blockers, c),
                }
            }
            if batch.is_empty() && late.is_empty() {
                return r.result(INF, INF, Map::default(), computed, jumps, None);
            }
            let new = self.fire_layer(layer, &late, &batch);
            self.s.stamp += 1;
            batch.iter().for_each(|(c, _)| self.join(*c, &mut agenda));
            let grown: Vec<(u32, f64)> = self
                .s
                .delta
                .list
                .iter()
                .map(|p| (*p, self.s.delta.at(*p)))
                .collect();
            for (p, amount) in &grown {
                self.s.hi.add(*p, *amount);
                self.unblock(*p, &mut agenda);
                self.release(*p, self.s.hi.at(*p), &mut agenda);
            }
            if new {
                for (u, pump) in pumps.iter().enumerate() {
                    if running[u] || pump.needs.iter().any(|c| self.s.fires[*c as usize] <= 0.0) {
                        continue;
                    }
                    // every move of the pump has fired: it can run any number of times
                    running[u] = true;
                    for p in &pump.places {
                        if self.s.grown[*p as usize] == 0 {
                            self.s.grown[*p as usize] = u as u32 + 1;
                            self.s.grown_list.push(*p);
                        }
                        self.s.hi.set(*p, INF);
                        self.unblock(*p, &mut agenda);
                        self.release(*p, INF, &mut agenda);
                    }
                }
            }
            if self.s.history.len() == r.period {
                self.s.history.pop_front();
            }
            let slots = self
                .s
                .now
                .list
                .iter()
                .map(|s| (*s, self.s.now.at(*s)))
                .collect();
            self.s.history.push_back(Layer {
                places: grown,
                fired: batch,
                slots,
            });
            self.s.now.clear();
            self.s.delta.clear();
            quiet = if new { 0 } else { quiet + 1 };
            if quiet < r.period || self.s.hi.at(r.goal) >= 1.0 {
                continue;
            }
            if alive.is_none() {
                alive = Some((0..r.ids.len() as u32).filter(|c| self.alive(*c)).collect());
            }
            let all = alive.as_deref().unwrap_or_default();
            let periods = self.periods(all);
            if periods == INF {
                // a proof only when the period grew nothing or nothing leads to the goal now
                let grew = self
                    .s
                    .history
                    .iter()
                    .any(|l| l.places.iter().any(|(_, amount)| *amount > 0.0));
                let unsure = grew && self.goal_may_grow(all);
                return r.result(
                    INF,
                    INF,
                    Map::default(),
                    computed,
                    jumps,
                    unsure.then_some(Capped::Extrapolation),
                );
            }
            if periods > 1.0 {
                let skip = periods.floor() - 1.0;
                for l in std::mem::take(&mut self.s.history) {
                    l.places
                        .iter()
                        .for_each(|(p, amount)| self.s.hi.add(*p, amount * skip));
                    l.fired
                        .iter()
                        .for_each(|(c, k)| self.s.fires[*c as usize] += k * skip);
                    l.slots
                        .iter()
                        .for_each(|(s, amount)| self.s.produced[*s as usize] += amount * skip);
                }
                layer = counted(layer as f64 + skip * r.period as f64);
                jumps += 1;
                self.s.stamp += 1;
                agenda.clear();
                all.iter().for_each(|c| self.join(*c, &mut agenda));
                self.s.clear_blocked();
            }
            self.s.history.clear();
            quiet = 0;
        }
        self.extract();
        let (mut plan, mut cost): (Map<Sym, i64>, i64) = (Map::default(), 0);
        for c in &self.s.plan_list {
            let i = *c as usize;
            if i >= r.ids.len() {
                plan.insert(pumps[i - r.ids.len()].id, 1); // a pump: one action
                cost += 1;
                continue;
            }
            let n = self.s.plan[i];
            plan.insert(r.ids[i], n);
            cost += if r.batch[i] {
                (n as f64 / self.s.peak[i].max(1.0)).ceil() as i64
            } else {
                n
            };
        }
        let inexact = layer >= FIRES_CAP
            || cost >= FIRES_CAP
            || self
                .s
                .fired_list
                .iter()
                .any(|c| self.s.fires[*c as usize] >= FIRES_CAP as f64);
        r.result(
            cost.min(FIRES_CAP) as f64,
            layer as f64,
            plan,
            computed,
            jumps,
            inexact.then_some(Capped::Fires),
        )
    }

    /// Fires one layer into `delta`, `now` and `produced`: whether a move fired for the first time.
    fn fire_layer(&mut self, layer: i64, late: &Late, batch: &[(u32, f64)]) -> bool {
        let r = self.r;
        let mut new = false;
        for (c, j, amount) in late {
            let g = r.outputs.row(*c as usize)[*j];
            self.s.delta.add(g.place, *amount);
            self.s.produced[g.slot as usize] += amount;
            self.s.now.set(g.slot, *amount);
        }
        let mut drained = Vec::new();
        for (c, k) in batch {
            let i = *c as usize;
            if self.s.first[i] == 0 {
                self.s.fired_list.push(*c);
            }
            for g in r.outputs.row(i) {
                let amount = g.value.unwrap_or_else(|| self.high(g.weight)) * *k;
                if amount > 0.0 {
                    self.s.delta.add(g.place, amount);
                    self.s.produced[g.slot as usize] += amount;
                    self.s.now.add(g.slot, amount);
                }
            }
            for (from, to, slot) in r.transfers.row(i) {
                // every transfer of the layer reads what its source held before the layer
                let amount = self.s.hi.at(*from) - self.s.moved.at(*from);
                if amount > 0.0 {
                    drained.push(*from);
                    self.s.delta.add(*to, amount);
                    self.s.produced[*slot as usize] += amount;
                    self.s.now.add(*slot, amount);
                }
            }
            self.s.fires[i] += *k;
            self.s.peak[i] = self.s.peak[i].max(*k);
            if self.s.first[i] == 0 {
                self.s.first[i] = layer;
                new = true;
            }
        }
        for p in drained {
            self.s.moved.set(p, self.s.hi.at(p));
        }
        new
    }
}
