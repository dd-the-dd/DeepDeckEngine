//! Port of `mover.py`: one player's moves in the net, each with the mana that pays for it.
//!
//! A cost, and a kind of mana source, are numbers here (`cost`, `Kinds`): Python's tuples, each kept once per mover.

use crate::search::step::{MAX_BATCH, MarkingKey, Moved, PLENTY, Step, bits, joined, marking_key};
use deepdeck_net::expr::{Node, least, lin, unless};
use deepdeck_net::moves::Numbers;
use deepdeck_net::net::GENERIC_FIRST;
use deepdeck_net::pynum::{first_min, floor_div_f, pymax};
use deepdeck_net::relax::CHOICES;
use deepdeck_net::zones::BATTLEFIELD_ZONES;
use deepdeck_net::{Expr, Live, Map, Marking, Op, PetriNet, Set, Sym, Transition, sym};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;
use std::sync::Arc;

pub const SETTLE_CACHE: usize = 50000;
pub const PAYMENTS: usize = 16;
pub const PAYMENT_SLACK: usize = 2;

/// Each mana ability's class, and each class's abilities.
pub type ManaGroups = (Rc<Map<Sym, usize>>, Rc<Vec<Vec<Arc<Transition>>>>);
/// `ManaClasses`: each player's `mana_classes` in one net, by player and the net's number of transitions. Shared by the
/// movers of a search and of the other seat's.
pub type ManaClasses = Rc<RefCell<Map<(Sym, usize), ManaGroups>>>;
/// What the sources left make now: each kind (a number of this mover), with how many and the abilities of one.
pub type Kinds = Map<u32, (i64, Rc<Vec<Arc<Transition>>>)>;
/// A payment, and whether there are others.
pub type Paid = (Option<Vec<Step>>, bool);

/// The place that counts what was given up for a cast that sacrifices several permanents (`graveyard_casts.rs`).
fn is_offered(place: &str) -> bool {
    place.starts_with("offered:")
}

fn is_choice(t: &Transition) -> bool {
    CHOICES.contains(&t.kind.as_str())
}

fn zone(place: &str) -> &str {
    place.split_once(':').map_or(place, |(z, _)| z)
}

/// `place.split(":", 1)[1]`, empty without a colon.
fn rest(place: &'static str) -> &'static str {
    place.split_once(':').map_or("", |(_, r)| r)
}

fn on_battlefield(place: &str) -> bool {
    BATTLEFIELD_ZONES.contains(&zone(place))
}

pub(crate) fn sorted(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    values
}

/// A move, and the steps after it that say where the Equipment it moves goes: that target is chosen as the ability is
/// activated (CR 602.2b), so both are one move.
pub fn aimed_apart<'a>(net: &PetriNet, steps: &'a [Step]) -> (&'a [Step], &'a [Step]) {
    let answers = steps
        .iter()
        .rev()
        .take_while(|s| net.transitions.need(s.transition).is("attach"))
        .count();
    let answers = if answers < steps.len() { answers } else { 0 };
    steps.split_at(steps.len() - answers)
}

/// What a move is called by: its last step but the choice of its target.
pub fn move_id(net: &PetriNet, steps: &[Step]) -> Sym {
    let (play, _) = aimed_apart(net, steps);
    play[play.len() - 1].transition
}

pub fn held_resolution(t: &Transition) -> bool {
    t.is("resolve") && t.told("pending").truthy()
}

/// `groups`: how much each source of the group takes from every colour, and what each makes, the most first.
pub fn most_left(
    owed: f64,
    spare: &[f64],
    pips: &[i64],
    groups: &[(Vec<i64>, Vec<f64>)],
) -> Vec<f64> {
    struct Tapping<'a> {
        groups: &'a [(Vec<i64>, Vec<f64>)],
        rest: Vec<f64>,
        able: Vec<Vec<i64>>,
        best: Vec<f64>,
    }
    impl Tapping<'_> {
        fn tap(&mut self, i: usize, mut missing: f64, mut left: Vec<f64>, mut short: Vec<i64>) {
            if missing > self.rest[i] || sorted(left.clone()) <= self.best {
                return;
            }
            if short.iter().zip(&self.able[i]).any(|(n, there)| n > there) {
                return;
            }
            let done = |missing: f64, short: &[i64]| {
                missing <= 0.0 && short.iter().copied().max().unwrap_or(0) <= 0
            };
            if done(missing, &short) {
                self.best = sorted(left);
                return;
            }
            let groups = self.groups;
            let (own, made) = &groups[i];
            for one in std::iter::once(None).chain(made.iter().map(Some)) {
                if let Some(one) = one {
                    missing -= one;
                    for (n, each) in left.iter_mut().zip(own) {
                        *n -= *each as f64;
                    }
                    for (n, each) in short.iter_mut().zip(own) {
                        *n -= i64::from(*each > 0);
                    }
                }
                self.tap(i + 1, missing, left.clone(), short.clone());
                if done(missing, &short) {
                    return;
                }
            }
        }
    }
    let mut rest = vec![0.0; groups.len() + 1];
    let mut able = vec![vec![0i64; spare.len()]; groups.len() + 1];
    for i in (0..groups.len()).rev() {
        let (own, made) = &groups[i];
        rest[i] = rest[i + 1] + made.iter().fold(0.0, |a, b| a + b);
        able[i] = able[i + 1]
            .iter()
            .zip(own)
            .map(|(n, each)| n + made.len() as i64 * i64::from(*each > 0))
            .collect();
    }
    let mut tapping = Tapping {
        groups,
        rest,
        able,
        best: vec![-PLENTY],
    };
    tapping.tap(0, owed, spare.to_vec(), pips.to_vec());
    tapping.best
}

/// `_cost`: what of a move a mana ability can change.
#[derive(PartialEq, Eq, Hash)]
struct CostKey {
    arcs: Vec<(bool, usize, usize)>,
    guards: Vec<(usize, bool, usize)>,
    generic: Option<(Sym, Expr)>,
    /// Whether it is paid with convoke, and with that alone.
    convoke: (bool, bool),
    once: Option<Sym>,
}

type Held = Box<[(usize, u64)]>;

/// The kind of a source in `_left`: what it makes now.
#[derive(PartialEq, Eq, Hash)]
struct KindKey {
    places: Vec<Sym>,
    abilities: Vec<(bool, Option<Sym>, Held, Held, Vec<Sym>, Vec<(Sym, Sym)>)>,
}

struct Makes {
    ready: Rc<Vec<Arc<Transition>>>,
    kind: u32,
    colours: Vec<Sym>,
}

/// A permanent that makes mana (`_sources`).
pub struct Source {
    pub places: Vec<Sym>,
    pub abilities: Vec<Arc<Transition>>,
    pub named: bool,
}

/// A position with some sources tapped (`_tapped`).
struct Tapped {
    after: Rc<Marking>,
    kinds: Rc<Kinds>,
    supply: Map<Sym, f64>,
    sources: Vec<(u32, i64)>,
}

struct Part {
    bound: Vec<f64>,
    mana: f64,
    order: u64,
    current: Rc<Marking>,
    taps: Vec<Step>,
    kinds: Option<Rc<Kinds>>,
}
impl Ord for Part {
    /// The smallest of Python's heap is the largest here; `order` is unique.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .bound
            .partial_cmp(&self.bound)
            .unwrap_or(Ordering::Equal)
            .then(
                other
                    .mana
                    .partial_cmp(&self.mana)
                    .unwrap_or(Ordering::Equal),
            )
            .then(other.order.cmp(&self.order))
    }
}
impl PartialOrd for Part {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Part {}

/// `mover.py:79`
pub struct Mover {
    pub net: Rc<Live>,
    pub player: Sym,
    pub choices: Vec<Arc<Transition>>,
    pub forced: Vec<Arc<Transition>>,
    pub mana: Vec<Arc<Transition>>,
    pub pending: Map<Sym, Vec<Arc<Transition>>>,
    pub flexibility: Map<Sym, i64>,
    pub mana_places: Set<Sym>,
    pub mana_group: Rc<Map<Sym, usize>>,
    pub groups: Rc<Vec<Vec<Arc<Transition>>>>,
    pub truncated: Cell<i64>,
    pub all_payments: Cell<bool>,
    pub held_back: Cell<bool>,
    pub pips: Map<Sym, Map<Sym, f64>>,
    pub makes: Map<Sym, Vec<Sym>>,
    pub banned: RefCell<Set<Sym>>,
    pub held_out: RefCell<Set<Sym>>,
    pub needs: Map<Sym, Set<Sym>>,
    pub taps: Map<Sym, Sym>,
    pub tapped_by: Map<Sym, Map<usize, Arc<Transition>>>,
    /// By the place that counts them (`offered:side:card`), the permanents that may be given up for a cast.
    offers: Map<Sym, Vec<Arc<Transition>>>,
    pub anchors: Map<Sym, Vec<(usize, Arc<Transition>)>>,
    pub free: Vec<(usize, Arc<Transition>)>,
    pub numbers: Option<Arc<Numbers>>,
    pub orders: Map<Sym, usize>,
    pub first_forced: usize,
    /// The ways to answer an Equipment asked to attach, by the place that asks.
    pub attaches: Map<Sym, Vec<Arc<Transition>>>,
    pub tick: RefCell<Option<Rc<dyn Fn()>>>,
    ways: RefCell<FxHashMap<(u32, Rc<[u64]>, Box<[u64]>, Held), Paid>>,
    paid_for: RefCell<FxHashMap<(u32, Rc<[u64]>, Box<[u64]>), bool>>,
    sources_now: RefCell<Option<Rc<[u64]>>>,
    asked: RefCell<FxHashMap<Option<Sym>, Rc<Map<Sym, f64>>>>,
    shared_at: RefCell<Option<Marking>>,
    tapped: RefCell<FxHashMap<(bool, Rc<[usize]>, Box<[usize]>), Rc<Tapped>>>,
    costs: RefCell<FxHashMap<Sym, u32>>,
    cost_ids: RefCell<FxHashMap<CostKey, u32>>,
    read_by: RefCell<Vec<Rc<[Sym]>>>,
    settled: RefCell<FxHashMap<MarkingKey, Marking>>,
    there: RefCell<FxHashMap<Box<[u64]>, f64>>,
    costly: OnceCell<Map<Sym, Vec<(usize, Arc<Transition>, Vec<(Sym, Expr)>)>>>,
    mana_reads: OnceCell<Vec<Sym>>,
    written: OnceCell<Set<Sym>>,
    sources: OnceCell<Vec<Source>>,
    source_reads: OnceCell<Vec<Vec<Sym>>>,
    makes_now: RefCell<FxHashMap<(usize, bool, bool, Box<[u64]>), Rc<Makes>>>,
    kind_ids: RefCell<FxHashMap<KindKey, u32>>,
    bounds: RefCell<FxHashMap<Vec<u64>, Vec<f64>>>,
}

/// `cache[key] = value`, a full cache being cleared first.
fn keep<K: std::hash::Hash + Eq, V>(cache: &RefCell<FxHashMap<K, V>>, key: K, value: V) {
    let mut cache = cache.borrow_mut();
    if cache.len() >= SETTLE_CACHE {
        cache.clear();
    }
    cache.insert(key, value);
}

impl Mover {
    pub fn new(
        net: Rc<Live>,
        player: Sym,
        relevant: Option<&Set<Sym>>,
        own_turn_moves: bool,
        likely_only: bool,
        classes: Option<&ManaClasses>,
    ) -> Self {
        let listed = || net.transitions.values();
        let choices: Vec<Arc<Transition>> = listed()
            .filter(|t| {
                !t.urgent && t.side == Some(player) && !net.needs_stack.contains(&t.id) // (no target while the stack is empty)
                    && (is_choice(t) && !t.is("mana")
                        && relevant.is_none_or(|r| r.contains(&t.id) || t.is("block"))
                        && !(likely_only && t.told("unlikely").truthy())
                        || held_resolution(t))
            })
            .cloned()
            .collect();
        let forced: Vec<Arc<Transition>> = if own_turn_moves {
            listed()
                .filter(|t| {
                    !t.urgent
                        && !is_choice(t)
                        && !t.is("resolve")
                        && !t.is("offer") // (made with the cast it pays for)
                        && !t.told("edict").truthy()
                        && !t.told("owes").truthy()
                })
                .cloned()
                .collect()
        } else {
            vec![]
        };
        let mut mana: Vec<Arc<Transition>> = listed()
            .filter(|t| !t.urgent && t.is("mana") && t.side == Some(player))
            .cloned()
            .collect();
        mana.sort_by_key(|t| t.id);
        let mut pending: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        let waits = format!("trig:{player}:");
        for t in listed().filter(|t| !t.urgent && t.is("trigger") && t.side == Some(player)) {
            for (place, _) in &t.inputs {
                if place.starts_with(&waits) {
                    pending.entry(*place).or_default().push(t.clone());
                }
            }
        }
        let mut flexibility: Map<Sym, i64> = Map::default();
        for (p, _) in mana
            .iter()
            .flat_map(|m| &m.inputs)
            .filter(|(p, _)| !p.starts_with("mana:"))
        {
            *flexibility.entry(*p).or_insert(0) += 1;
        }
        let pool = sym!("mana:{player}");
        let coloured = format!("mana:{player}:");
        let mana_places: Set<Sym> = net
            .places
            .keys()
            .filter(|p| **p == pool || p.starts_with(&coloured) && p.split(':').count() == 3)
            .copied()
            .collect();
        let size = (player, net.transitions.len());
        let known = classes.and_then(|c| c.borrow().get(&size).cloned());
        let (mana_group, groups) = known.unwrap_or_else(|| {
            let (group, groups) = mana_classes(&net, &mana);
            let found = (Rc::new(group), Rc::new(groups));
            if let Some(classes) = classes {
                classes.borrow_mut().insert(size, found.clone());
            }
            found
        });
        let mut pips: Map<Sym, Map<Sym, f64>> = Map::default();
        for t in listed().filter(|t| t.side == Some(player) && t.is("cast")) {
            let Some(card) = t.card.filter(|c| !c.is_empty()) else {
                continue;
            };
            let need = pips.entry(card).or_default();
            for (p, w) in t.inputs.iter().filter(|(p, _)| p.starts_with(&coloured)) {
                let held = need.entry(*p).or_insert(0.0);
                *held = pymax(*held, w.constant().unwrap_or(0.0));
            }
        }
        let makes: Map<Sym, Vec<Sym>> = mana
            .iter()
            .map(|m| {
                (
                    m.id,
                    m.outputs
                        .iter()
                        .map(|(p, _)| *p)
                        .filter(|p| p.starts_with(&coloured))
                        .collect(),
                )
            })
            .collect();
        let needs: Map<Sym, Set<Sym>> = choices
            .iter()
            .chain(&forced)
            .map(|t| {
                (
                    t.id,
                    t.inputs
                        .iter()
                        .chain(&t.reads)
                        .filter(|(p, w)| {
                            w.constant().unwrap_or(0.0) > 0.0 && !p.starts_with("mana:")
                        })
                        .map(|(p, _)| *p)
                        .collect(),
                )
            })
            .collect();
        let mut taps: Map<Sym, Sym> = Map::default();
        let mut tapped_by: Map<Sym, Map<usize, Arc<Transition>>> = Map::default();
        let on = format!("bf:{player}:");
        for m in &mana {
            let Some(source) = m
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .find(|p| p.starts_with(&on))
            else {
                continue;
            };
            let there = sym!("tapped:{}", rest(source.as_str()));
            if m.outputs.iter().any(|(p, _)| *p == there) && !m.told("convoke").truthy() {
                taps.insert(source, there);
                tapped_by
                    .entry(there)
                    .or_default()
                    .entry(mana_group[&m.id])
                    .or_insert_with(|| m.clone());
            }
        }
        let mut offers: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        for t in listed().filter(|t| t.is("offer") && t.side == Some(player)) {
            for (place, _) in t.outputs.iter().filter(|(p, _)| is_offered(p)) {
                offers.entry(*place).or_default().push(t.clone());
            }
        }
        let mut sharing: FxHashMap<Sym, i64> = FxHashMap::default();
        for t in choices.iter().chain(&forced) {
            for p in &needs[&t.id] {
                *sharing.entry(*p).or_insert(0) += 1;
            }
        }
        let numbers = net.transitions.numbers.clone();
        let mut orders: Map<Sym, usize> = Map::default();
        let mut anchors: Map<Sym, Vec<(usize, Arc<Transition>)>> = Map::default();
        let mut free = Vec::new();
        for (order, t) in choices.iter().chain(&forced).enumerate() {
            if numbers
                .as_ref()
                .is_some_and(|n| n.families.contains_key(&t.id))
            {
                orders.insert(t.id, order);
            }
            let there = needs[&t.id].iter().filter(|p| !offers.contains_key(*p));
            match there.min_by_key(|p| (sharing[*p], **p)) {
                Some(anchor) => anchors.entry(*anchor).or_default().push((order, t.clone())),
                None => free.push((order, t.clone())),
            }
        }
        let first_forced = choices.len();
        let mut attaches: Map<Sym, Vec<Arc<Transition>>> = Map::default();
        for t in listed().filter(|t| !t.urgent && t.is("attach") && t.side == Some(player)) {
            // (a plain `stays` names no creature: no target)
            if t.told("attach").text() == "stays" {
                continue;
            }
            for (place, _) in t.inputs.iter().filter(|(p, _)| p.starts_with("equipReq:")) {
                attaches.entry(*place).or_default().push(t.clone());
            }
        }
        Self {
            player,
            choices,
            forced,
            mana,
            pending,
            flexibility,
            mana_places,
            mana_group,
            groups,
            truncated: Cell::new(0),
            all_payments: Cell::new(true),
            held_back: Cell::new(false),
            pips,
            makes,
            banned: RefCell::default(),
            held_out: RefCell::default(),
            needs,
            taps,
            tapped_by,
            offers,
            anchors,
            free,
            numbers,
            orders,
            first_forced,
            attaches,
            tick: RefCell::default(),
            ways: RefCell::default(),
            paid_for: RefCell::default(),
            sources_now: RefCell::default(),
            asked: RefCell::default(),
            shared_at: RefCell::default(),
            tapped: RefCell::default(),
            costs: RefCell::default(),
            cost_ids: RefCell::default(),
            read_by: RefCell::default(),
            settled: RefCell::default(),
            there: RefCell::default(),
            costly: OnceCell::new(),
            mana_reads: OnceCell::new(),
            written: OnceCell::new(),
            sources: OnceCell::new(),
            source_reads: OnceCell::new(),
            makes_now: RefCell::default(),
            kind_ids: RefCell::default(),
            bounds: RefCell::default(),
            net,
        }
    }

    fn ticks(&self) {
        let tick = self.tick.borrow().clone();
        if let Some(tick) = tick {
            tick();
        }
    }

    fn pool_place(&self) -> Sym {
        sym!("mana:{}", self.player)
    }

    /// `marking` with all the mana there may be.
    fn rich(&self, marking: &Marking) -> Marking {
        let mut rich = marking.clone();
        for place in &self.mana_places {
            rich.set(*place, PLENTY);
        }
        rich
    }

    /// `_all_paid`: `marking` with all the mana `t` could ask, and the creatures it needs tapped for convoke when no mana may
    /// pay for it.
    fn all_paid(&self, marking: &Marking, t: &Transition) -> Marking {
        let mut rich = self.rich(marking);
        for (p, w) in t.inputs.iter().filter(|(p, _)| p.starts_with("cvk:")) {
            rich.set(*p, w.value(marking));
        }
        rich
    }

    /// Whether `t` has a mana cost.
    fn costs_mana(&self, t: &Transition) -> bool {
        t.generic.is_some()
            || t.inputs
                .iter()
                .any(|(p, _)| p.starts_with("mana:") || p.starts_with("cvk:"))
    }

    fn values(marking: &Marking, places: &[Sym]) -> Box<[u64]> {
        places.iter().map(|p| bits(marking.at(*p))).collect()
    }

    /// `mover._sources_now = None`: another position may have been read since.
    pub fn forget_sources(&self) {
        *self.sources_now.borrow_mut() = None;
    }

    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.settled.take());
    }

    pub fn settle(&self, marking: &Marking) -> Marking {
        let key = marking_key(marking);
        if let Some(done) = self.settled.borrow().get(&key) {
            return done.clone();
        }
        let done = self.net.settle(marking);
        keep(&self.settled, key, done.clone());
        done
    }

    pub fn candidates(&self, marking: &Marking, forced: bool) -> Vec<Arc<Transition>> {
        let mut found = self.free.clone();
        for (place, amount) in marking.iter().filter(|(_, v)| *v > 0.0) {
            if let Some(tapped) = self.taps.get(&place).filter(|t| marking.at(**t) <= 0.0) {
                found.extend(self.anchors.get(tapped).into_iter().flatten().cloned());
            }
            if let Some(here) = self.anchors.get(&place) {
                found.extend(here.iter().cloned());
            } else if let Some(numbers) = self.numbers.as_ref().filter(|_| place.contains(":n")) {
                for (family, t) in numbers.at(place) {
                    if let Some(order) = self.orders.get(&family.last.id) {
                        found.push((*order, t));
                    }
                }
            }
        }
        found.sort_by_key(|(order, _)| *order);
        found
            .into_iter()
            .filter(|(order, _)| forced || *order < self.first_forced)
            .map(|(_, t)| t)
            .collect()
    }

    pub fn larger(&self, marking: &Marking, t: &Transition) -> Vec<Arc<Transition>> {
        let (Some(numbers), true) = (&self.numbers, self.orders.contains_key(&t.id)) else {
            return vec![];
        };
        let mut make = numbers.larger(t);
        let Some(first) = make.next().filter(|first| self.can_pay(marking, first)) else {
            return vec![];
        };
        let pool = self.pool_place();
        let cost = |m: &Transition| {
            m.inputs
                .iter()
                .filter(|(p, _)| *p == pool)
                .fold(0.0, |sum, (_, w)| sum + w.value(marking))
                + m.generic.map_or(0.0, |(_, w)| w.value(marking))
        };
        let step = cost(&first) - cost(t);
        let mut ahead = if step <= 0.0 {
            1
        } else {
            (floor_div_f(
                marking.at(pool) + self.mana_there(marking) - cost(&first),
                step,
            ) as i64)
                .max(1) as usize
        };
        let mut found = vec![first];
        let mut paid = 0;
        let mut short: Option<usize> = None;
        while short.is_none_or(|s| s - paid > 1) {
            let mut at = short.map_or(paid + ahead, |s| (paid + s) / 2);
            let missing = (at + 1).saturating_sub(found.len());
            found.extend(make.by_ref().take(missing));
            at = at.min(found.len() - 1);
            if at == paid {
                break;
            }
            if self.can_pay(marking, &found[at]) {
                (paid, ahead) = (at, 1);
            } else {
                short = Some(at);
            }
        }
        found.truncate(paid + 1);
        found
    }

    pub fn can_pay(&self, marking: &Marking, t: &Transition) -> bool {
        if self.sources_now.borrow().is_none() {
            self.read(marking);
        }
        if self.net.enabled(marking, t) {
            return true;
        }
        if !self.net.enabled(&self.all_paid(marking, t), t) {
            return false;
        }
        let now = self.sources_now.borrow().clone().unwrap_or_default();
        self.payable_as(marking, t, now)
    }

    fn payable_as(&self, marking: &Marking, t: &Transition, sources: Rc<[u64]>) -> bool {
        let cost = self.cost(t);
        let reads = self.read_by.borrow()[cost as usize].clone();
        let key = (cost, sources, Self::values(marking, &reads));
        if let Some(known) = self.paid_for.borrow().get(&key) {
            return *known;
        }
        let paid = self.with_mana(marking, t).is_some();
        keep(&self.paid_for, key, paid);
        paid
    }

    pub fn can_pay_now(&self, marking: &Marking, t: &Transition) -> bool {
        self.payable_as(marking, t, Self::values(marking, self.mana_reads()).into())
    }

    pub fn mana_there(&self, marking: &Marking) -> f64 {
        let key = Self::values(marking, self.mana_reads());
        if let Some(known) = self.there.borrow().get(&key) {
            return *known;
        }
        let (kinds, _) = self.left(marking, false, &Set::default());
        let known = kinds.values().fold(0.0, |sum, (copies, abilities)| {
            sum + self.most_made(marking, abilities) * *copies as f64
        });
        keep(&self.there, key, known);
        known
    }

    pub fn most_made(&self, marking: &Marking, abilities: &[Arc<Transition>]) -> f64 {
        let pool = self.pool_place();
        let sum = |arcs: &[(Sym, Expr)]| {
            arcs.iter()
                .filter(|(p, _)| *p == pool)
                .fold(0.0, |s, (_, w)| s + w.value(marking))
        };
        abilities
            .iter()
            .fold(0.0, |most, m| pymax(most, sum(&m.outputs) - sum(&m.inputs)))
    }

    /// `costly`: by where the card must be, (rank, the move, its mana).
    pub fn costly(&self) -> &Map<Sym, Vec<(usize, Arc<Transition>, Vec<(Sym, Expr)>)>> {
        self.costly.get_or_init(|| {
            let mut out: Map<Sym, Vec<_>> = Map::default();
            for (i, t) in self.choices.iter().enumerate() {
                let cost: Vec<(Sym, Expr)> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| p.starts_with("mana:"))
                    .copied()
                    .collect();
                if (t.is("cast") || t.is("activate")) && (!cost.is_empty() || t.generic.is_some()) {
                    let zones: &[&str] = if t.is("cast") {
                        &["hand"]
                    } else {
                        &["bf", "tapped"]
                    };
                    let card = t.card.map_or("None", Sym::as_str);
                    for zone in zones {
                        out.entry(sym!("{zone}:{}:{card}", self.player))
                            .or_default()
                            .push((i, t.clone(), cost.clone()));
                    }
                }
            }
            out
        })
    }

    pub fn triggers_first(&self, marking: &Marking, held: &Set<Sym>) -> Vec<Arc<Transition>> {
        if self.pending.is_empty() {
            return vec![];
        }
        let mut out: Map<Sym, Arc<Transition>> = Map::default();
        for t in held.iter().filter_map(|p| self.pending.get(p)).flatten() {
            if !self.banned.borrow().contains(&t.id)
                && !self.held_out.borrow().contains(&t.id)
                && self.with_mana(marking, t).is_some()
            {
                out.insert(t.id, t.clone());
            }
        }
        let mut out: Vec<_> = out.into_values().collect();
        out.sort_by_key(|t| t.id);
        out
    }

    pub fn with_mana(&self, marking: &Marking, t: &Transition) -> Option<Vec<Step>> {
        if self.net.enabled(marking, t) {
            return Some(vec![]);
        }
        if self.mana.is_empty() || !self.costs_mana(t) {
            return None;
        }
        if !self.net.enabled(&self.all_paid(marking, t), t) {
            return None;
        }
        let mut current = marking.clone();
        let mut steps: Vec<Step> = Vec::new();
        let coloured = format!("mana:{}:", self.player);
        let colours: Vec<(Sym, Expr)> = t
            .inputs
            .iter()
            .filter(|(p, _)| p.starts_with(&coloured))
            .copied()
            .collect();
        let sources: Vec<&Arc<Transition>> = self.sources_of(t).collect();
        // what `t` takes or reads besides mana: a payment that takes it (a land with an ability tapped for its own cost)
        // leaves `t` impossible
        let own: Vec<(Sym, f64)> = t
            .inputs
            .iter()
            .chain(&t.reads)
            .filter(|(p, _)| !p.starts_with("mana:"))
            .map(|(p, w)| (*p, w.value(marking)))
            .collect();
        let no_mana = t.told("noMana").truthy();
        while steps.len() < 40 {
            let missing: Vec<Sym> = colours
                .iter()
                .filter(|(p, w)| current.at(*p) < w.value(&current))
                .map(|(p, _)| *p)
                .collect();
            let lacks = |p: Sym| {
                missing.contains(&p)
                    || p.contains("cvk:")
                        && missing
                            .iter()
                            .any(|m| **m == *p.replacen("cvk:", "mana:", 1))
            };
            let makers: FxHashSet<Sym> = if missing.is_empty() {
                FxHashSet::default()
            } else {
                sources
                    .iter()
                    .filter(|m| m.outputs.iter().any(|(p, _)| lacks(*p)))
                    .map(|m| m.id)
                    .collect()
            };
            let kept: FxHashSet<Sym> = sources
                .iter()
                .filter(|m| makers.contains(&m.id))
                .flat_map(|m| &m.inputs)
                .map(|(p, _)| *p)
                .filter(|p| !p.starts_with("mana:"))
                .collect();
            let spares = |m: &Transition| {
                !m.inputs.iter().any(|(q, taken)| {
                    own.iter()
                        .any(|(p, n)| p == q && current.at(*p) - taken.value(&current) < *n)
                })
            };
            let mut ready: Vec<&Arc<Transition>> = sources
                .iter()
                .copied()
                .filter(|m| self.net.enabled(&current, m) && spares(m))
                .collect();
            if no_mana {
                // each creature pays for a mana still asked, those of a colour first
                let mut asked: Vec<Sym> = t
                    .inputs
                    .iter()
                    .filter(|(p, w)| p.starts_with("cvk:") && current.at(*p) < w.value(&current))
                    .map(|(p, _)| *p)
                    .collect();
                asked.sort_by_key(|p| (std::cmp::Reverse(p.matches(':').count()), *p));
                ready = asked
                    .iter()
                    .map(|p| {
                        ready
                            .iter()
                            .copied()
                            .filter(|m| m.outputs.iter().any(|(q, _)| q == p))
                            .collect::<Vec<_>>()
                    })
                    .find(|able| !able.is_empty())
                    .unwrap_or_default();
            }
            let m = first_min(ready.into_iter(), |m| {
                let pays = m.told("pays");
                (
                    !makers.contains(&m.id),
                    m.told("convoke").truthy(),
                    !(pays.is_null() || *pays == *"generic"),
                    m.inputs.iter().any(|(p, _)| p.starts_with("mana:")),
                    m.inputs.iter().any(|(p, _)| kept.contains(p)),
                    m.inputs
                        .iter()
                        .map(|(p, _)| self.flexibility.get(p).copied().unwrap_or(0))
                        .max()
                        .unwrap_or(0),
                    m.inputs.len(),
                    m.id,
                )
            })?;
            current = self.net.fire(&current, m);
            steps.push(Step::new(m.id));
            if self.net.enabled(&current, t) {
                return Some(steps);
            }
        }
        None
    }

    fn sources_of(&self, t: &Transition) -> impl Iterator<Item = &Arc<Transition>> + '_ {
        let (convoke, no_mana) = (t.told("convoke").truthy(), t.told("noMana").truthy());
        self.mana.iter().filter(move |m| {
            let taps = m.told("convoke").truthy();
            if no_mana { taps } else { convoke || !taps }
        })
    }

    /// `sources(t)`.
    pub fn sources(&self, t: &Transition) -> Vec<Arc<Transition>> {
        self.sources_of(t).cloned().collect()
    }

    pub fn payments(&self, marking: &Marking, t: &Transition) -> Vec<Vec<Step>> {
        let Some(greedy) = self.with_mana(marking, t) else {
            return vec![];
        };
        if greedy.is_empty() {
            return vec![vec![]];
        }
        let mut walk = Payments {
            mover: self,
            marking,
            t,
            may_pay: self.sources_of(t).map(|m| m.id).collect(),
            limit: greedy.len() + PAYMENT_SLACK,
            seen: FxHashSet::from_iter([self.payment_key(&greedy)]),
            out: vec![greedy],
        };
        walk.walk(marking, 0, &[]);
        walk.out
    }

    fn read(&self, marking: &Marking) {
        *self.sources_now.borrow_mut() = Some(Self::values(marking, self.mana_reads()).into());
        if self.shared_at.borrow().as_ref() != Some(marking) {
            *self.shared_at.borrow_mut() = Some(marking.clone());
            self.asked.borrow_mut().clear();
            self.tapped.borrow_mut().clear();
        }
    }

    /// `_cost`, as a number: two moves of one cost are paid in the same ways.
    pub fn cost(&self, t: &Transition) -> u32 {
        if let Some(known) = self.costs.borrow().get(&t.id) {
            return *known;
        }
        let written = self.written();
        let touched =
            |p: Sym, w: Expr| written.contains(&p) || w.reads().iter().any(|q| written.contains(q));
        let mut arcs: Vec<(bool, usize, usize)> = Vec::new();
        for (read, list) in [(false, &t.inputs), (true, &t.reads)] {
            arcs.extend(
                list.iter()
                    .filter(|(p, w)| touched(*p, *w))
                    .map(|(p, w)| (read, p.id(), w.id())),
            );
        }
        arcs.sort_unstable();
        let mut guards: Vec<(usize, bool, usize)> = t
            .guards
            .iter()
            .filter(|g| touched(g.place, g.rhs))
            .map(|g| (g.place.id(), g.op == Op::Ge, g.rhs.id()))
            .collect();
        guards.sort_unstable();
        let key = CostKey {
            arcs,
            guards,
            generic: t.generic,
            convoke: (t.told("convoke").truthy(), t.told("noMana").truthy()),
            once: t.max_fires.map(|_| t.id),
        };
        let known = self.cost_ids.borrow().get(&key).copied();
        let id = known.unwrap_or_else(|| {
            let mut read: Set<Sym> = t.generic.map(|(_, w)| w.reads()).unwrap_or_default();
            let around = t
                .inputs
                .iter()
                .chain(&t.reads)
                .copied()
                .chain(t.guards.iter().map(|g| (g.place, g.rhs)));
            for (p, w) in around.filter(|(p, w)| touched(*p, *w)) {
                read.insert(p);
                read.extend(w.reads());
            }
            read.sort_unstable();
            let mut read_by = self.read_by.borrow_mut();
            read_by.push(read.into_iter().collect());
            let id = (read_by.len() - 1) as u32;
            self.cost_ids.borrow_mut().insert(key, id);
            id
        });
        self.costs.borrow_mut().insert(t.id, id);
        id
    }

    pub fn mana_reads(&self) -> &[Sym] {
        self.mana_reads.get_or_init(|| {
            let mut out: Set<Sym> = self
                .written()
                .iter()
                .chain(&self.mana_places)
                .copied()
                .collect();
            for m in &self.mana {
                let arcs = m.inputs.iter().chain(&m.reads).chain(&m.outputs).copied();
                for (p, w) in arcs.chain(m.guards.iter().map(|g| (g.place, g.rhs))) {
                    out.insert(p);
                    out.extend(w.reads());
                }
                if let Some((_, w)) = m.generic {
                    out.extend(w.reads());
                }
                if m.max_fires.is_some() {
                    out.insert(sym!("fired:{}", m.id));
                }
            }
            out.sort_unstable();
            out.into_iter().collect()
        })
    }

    pub fn written(&self) -> &Set<Sym> {
        self.written.get_or_init(|| {
            self.mana
                .iter()
                .flat_map(|m| {
                    m.inputs
                        .iter()
                        .chain(&m.outputs)
                        .map(|(p, _)| *p)
                        .chain(m.resets.iter().copied())
                        .chain(m.transfers.iter().flat_map(|(a, b)| [*a, *b]))
                })
                .collect()
        })
    }

    /// `_sources`: the permanents that make mana, those my other moves use least first.
    pub fn sources_mover(&self) -> &[Source] {
        self.sources.get_or_init(|| {
            let mut permanents: Map<Vec<Sym>, Vec<Arc<Transition>>> = Map::default();
            for m in &self.mana {
                let mut places: Vec<Sym> = m
                    .inputs
                    .iter()
                    .map(|(p, _)| *p)
                    .filter(|p| !p.starts_with("mana:"))
                    .collect();
                places.sort_unstable();
                if places.is_empty() {
                    places.push(m.id);
                }
                permanents.entry(places).or_default().push(m.clone());
            }
            let mut uses: FxHashMap<Sym, i64> = FxHashMap::default();
            for t in self.choices.iter().filter(|t| !t.is("mana")) {
                for p in &self.needs[&t.id] {
                    *uses.entry(*p).or_insert(0) += 1;
                }
            }
            let used = |places: &[Sym]| {
                places
                    .iter()
                    .map(|p| uses.get(p).copied().unwrap_or(0))
                    .sum::<i64>()
            };
            let mut found: Vec<(Vec<Sym>, Vec<Arc<Transition>>)> = permanents.into_iter().collect();
            found.sort_by_cached_key(|(places, _)| (used(places), places.clone()));
            found
                .into_iter()
                .map(|(places, mut abilities)| {
                    let named = abilities.iter().any(|m| {
                        let card = m.card.map_or("None", Sym::as_str);
                        m.inputs.iter().chain(&m.outputs).any(|(p, _)| {
                            p.split(':').skip(1).any(|part| part == card) && !on_battlefield(p)
                        })
                    });
                    abilities.sort_by_key(|m| m.id);
                    let named = named || places.len() != 1;
                    Source {
                        places,
                        abilities,
                        named,
                    }
                })
                .collect()
        })
    }

    pub fn source_reads(&self) -> &[Vec<Sym>] {
        self.source_reads.get_or_init(|| {
            self.sources_mover()
                .iter()
                .map(|source| {
                    let mut read: Set<Sym> = Set::default();
                    let mut counted: Set<Sym> = Set::default();
                    for m in &source.abilities {
                        for (p, w) in m.inputs.iter().chain(&m.reads) {
                            read.insert(*p);
                            read.extend(w.reads());
                            counted.extend(w.reads());
                        }
                        for g in &m.guards {
                            read.insert(g.place);
                            read.extend(g.rhs.reads());
                            counted.insert(g.place);
                            counted.extend(g.rhs.reads());
                        }
                        for (_, w) in &m.outputs {
                            read.extend(w.reads());
                            counted.extend(w.reads());
                        }
                        if let Some((_, w)) = m.generic {
                            read.extend(w.reads());
                        }
                        if m.max_fires.is_some() {
                            read.insert(sym!("fired:{}", m.id));
                        }
                    }
                    let alone = |p: Sym| {
                        source.places.contains(&p)
                            && !counted.contains(&p)
                            && source
                                .abilities
                                .iter()
                                .flat_map(|m| m.inputs.iter().chain(&m.reads))
                                .all(|(q, w)| *q != p || w.constant().unwrap_or(0.0) == 1.0)
                    };
                    let mut out: Vec<Sym> = read
                        .iter()
                        .copied()
                        .filter(|p| !alone(*p) && !self.mana_places.contains(p))
                        .collect();
                    out.sort_unstable();
                    out
                })
                .collect()
        })
    }

    pub fn left(
        &self,
        current: &Marking,
        convoke: bool,
        last: &Set<Sym>,
    ) -> (Kinds, Map<Sym, f64>) {
        let mut rich: Option<Marking> = None;
        let mut kinds: Kinds = Map::default();
        let mut supply: Map<Sym, f64> = Map::default();
        let reads = self.source_reads();
        for needed in [false, true] {
            for (at, source) in self.sources_mover().iter().enumerate() {
                let Source {
                    places,
                    abilities,
                    named,
                } = source;
                if places.iter().any(|p| last.contains(p)) != needed
                    || places.iter().any(|p| {
                        p.contains(':') && !self.makes.contains_key(p) && current.at(*p) <= 0.0
                    })
                {
                    continue;
                }
                let read = (at, needed, convoke, Self::values(current, &reads[at]));
                let known = self.makes_now.borrow().get(&read).cloned();
                let made = known.unwrap_or_else(|| {
                    let rich = rich.get_or_insert_with(|| self.rich(current));
                    let ready: Vec<Arc<Transition>> = abilities
                        .iter()
                        .filter(|m| {
                            (convoke || !m.told("convoke").truthy()) && self.net.enabled(rich, m)
                        })
                        .cloned()
                        .collect();
                    let values = |arcs: &mut dyn Iterator<Item = &(Sym, Expr)>| -> Held {
                        let mut out: Vec<(usize, u64)> = arcs
                            .map(|(p, w)| (p.id(), bits(w.value(current))))
                            .collect();
                        out.sort_unstable();
                        out.into()
                    };
                    let here = rest(places[0].as_str());
                    let forms = ready
                        .iter()
                        .map(|m| {
                            let mut resets = m.resets.clone();
                            resets.sort_unstable();
                            let mut transfers = m.transfers.clone();
                            transfers.sort_unstable();
                            (
                                m.batch,
                                m.max_fires.filter(|n| *n != 0).map(|_| m.id),
                                values(&mut m.inputs.iter().filter(|(p, _)| !places.contains(p))),
                                values(&mut m.outputs.iter().filter(|(p, _)| {
                                    !on_battlefield(p) || rest(p.as_str()) != here
                                })),
                                resets,
                                transfers,
                            )
                        })
                        .collect();
                    let kind = KindKey {
                        places: if *named || needed {
                            places.clone()
                        } else {
                            vec![]
                        },
                        abilities: forms,
                    };
                    let mut ids = self.kind_ids.borrow_mut();
                    let next = ids.len() as u32;
                    let kind = *ids.entry(kind).or_insert(next);
                    let colours = ready
                        .iter()
                        .flat_map(|m| self.makes[&m.id].iter().copied())
                        .collect();
                    let made = Rc::new(Makes {
                        ready: Rc::new(ready),
                        kind,
                        colours,
                    });
                    keep(&self.makes_now, read, made.clone());
                    made
                });
                if made.ready.is_empty() {
                    continue;
                }
                let copies = if current.has(places[0]) {
                    current.at(places[0]) as i64
                } else {
                    1
                };
                for colour in &made.colours {
                    *supply.entry(*colour).or_insert(0.0) += copies as f64;
                }
                kinds
                    .entry(made.kind)
                    .or_insert_with(|| (0, made.ready.clone()))
                    .0 += copies;
            }
        }
        (kinds, supply)
    }

    pub fn best_payment(&self, marking: &Marking, t: &Transition) -> Paid {
        if self.net.enabled(marking, t) {
            return (Some(vec![]), false);
        }
        if self.mana.is_empty() || !self.costs_mana(t) {
            return (None, false);
        }
        if !self.net.enabled(&self.all_paid(marking, t), t) {
            return (None, false);
        }
        if self.sources_now.borrow().is_none() {
            self.read(marking);
        }
        let card = t.card.filter(|_| t.is("cast"));
        let known = self.asked.borrow().get(&card).cloned();
        let demand = known.unwrap_or_else(|| {
            let demand = Rc::new(self.demand(marking, t));
            self.asked.borrow_mut().insert(card, demand.clone());
            demand
        });
        let cost = self.cost(t);
        let reads = self.read_by.borrow()[cost as usize].clone();
        let mut asked: Vec<(usize, u64)> = demand.iter().map(|(c, n)| (c.id(), bits(*n))).collect();
        asked.sort_unstable();
        let now = self.sources_now.borrow().clone().unwrap_or_default();
        let key = (cost, now, Self::values(marking, &reads), Held::from(asked));
        if let Some(known) = self.ways.borrow().get(&key) {
            return known.clone();
        }
        let found = self.best(marking, t, &demand);
        keep(&self.ways, key, found.clone());
        found
    }

    fn best(&self, marking: &Marking, t: &Transition, demand: &Map<Sym, f64>) -> Paid {
        let Some(greedy) = self.with_mana(marking, t) else {
            return (None, false);
        };
        let convoke = t.told("convoke").truthy();
        let last: Set<Sym> = t
            .inputs
            .iter()
            .chain(&t.reads)
            .map(|(p, _)| *p)
            .filter(|p| !p.starts_with("mana:"))
            .collect();
        let mut last_key: Vec<usize> = last.iter().map(|p| p.id()).collect();
        last_key.sort_unstable();
        let last_key: Rc<[usize]> = last_key.into();
        let pool = self.pool_place();
        let mut taken: FxHashSet<Sym> = FxHashSet::default();
        for x in std::iter::once(t).chain(self.mana.iter().map(|m| &**m)) {
            taken.extend(x.inputs.iter().chain(&x.reads).map(|(p, _)| *p));
            taken.extend(x.guards.iter().map(|g| g.place));
        }
        let spread: Vec<Sym> = self
            .written()
            .iter()
            .copied()
            .filter(|p| {
                !on_battlefield(p)
                    && (taken.contains(p) || *p == pool || !self.mana_places.contains(p))
            })
            .collect();
        let (kinds, _) = self.left(marking, convoke, &last);
        let classes: FxHashSet<usize> = self
            .sources_of(t)
            .filter(|m| {
                self.net.enabled(marking, m) || m.inputs.iter().any(|(p, _)| p.starts_with("mana:"))
            })
            .map(|m| self.mana_group[&m.id])
            .collect();
        let others = classes.len() > 1
            && (kinds.values().map(|(copies, _)| copies).sum::<i64>() > greedy.len() as i64
                || kinds.values().any(|(_, abilities)| abilities.len() > 1)
                || !self.minimal(
                    marking,
                    t,
                    &greedy
                        .iter()
                        .map(|s| self.net.transitions.need(s.transition))
                        .collect::<Vec<_>>(),
                ));
        if demand.is_empty() {
            return (Some(greedy), others);
        }
        let value = self.slack(marking, &greedy, demand);
        let mut seen: FxHashSet<(Vec<(u32, i64)>, Box<[u64]>)> = FxHashSet::default();
        let mut order = 0u64;
        let cost: Option<Vec<Expr>> = (!convoke).then(|| {
            t.inputs
                .iter()
                .filter(|(p, _)| *p == pool)
                .map(|(_, w)| *w)
                .chain(t.generic.map(|(_, w)| w))
                .collect()
        });
        let coloured = format!("{pool}:");
        let pips: Vec<(Sym, Expr)> = if convoke {
            vec![]
        } else {
            t.inputs
                .iter()
                .filter(|(p, _)| p.starts_with(&coloured))
                .copied()
                .collect()
        };
        let mut heap = BinaryHeap::from([Part {
            bound: vec![],
            mana: 0.0,
            order,
            current: Rc::new(marking.clone()),
            taps: vec![],
            kinds: Some(Rc::new(kinds)),
        }]);
        let negated = |left: &[f64]| left.iter().map(|x| -x).collect::<Vec<f64>>();
        while let Some(Part {
            current,
            taps,
            kinds,
            ..
        }) = heap.pop()
        {
            let Some(kinds) = kinds else {
                return (Some(taps), others);
            };
            for m in kinds.values().flat_map(|(_, abilities)| abilities.iter()) {
                if !self.net.enabled(&current, m) {
                    continue;
                }
                self.ticks();
                let steps = joined(&taps, &[Step::new(m.id)]);
                let mut fired: Vec<usize> = steps.iter().map(|s| s.transition.id()).collect();
                fired.sort_unstable();
                let asked = (convoke, last_key.clone(), fired.into_boxed_slice());
                let known = self.tapped.borrow().get(&asked).cloned();
                let known = known.unwrap_or_else(|| {
                    let after = self.net.fire(&current, m);
                    let (kinds, supply) = self.left(&after, convoke, &last);
                    let mut sources: Vec<(u32, i64)> =
                        kinds.iter().map(|(kind, (n, _))| (*kind, *n)).collect();
                    sources.sort_unstable();
                    let known = Rc::new(Tapped {
                        after: Rc::new(after),
                        kinds: Rc::new(kinds),
                        supply,
                        sources,
                    });
                    self.tapped.borrow_mut().insert(asked, known.clone());
                    known
                });
                let after = &known.after;
                if self.net.enabled(after, t) {
                    let left = self.slack(marking, &steps, demand);
                    if left > value {
                        order += 1;
                        heap.push(Part {
                            bound: negated(&left),
                            mana: 0.0,
                            order,
                            current: after.clone(),
                            taps: steps,
                            kinds: None,
                        });
                    }
                    continue;
                }
                if !seen.insert((known.sources.clone(), Self::values(after, &spread))) {
                    continue;
                }
                let owed = cost.as_ref().map_or(0.0, |cost| {
                    cost.iter().fold(0.0, |s, w| s + w.value(&**after)) - after.at(pool)
                });
                let still: Map<Sym, f64> = pips
                    .iter()
                    .map(|(p, w)| (*p, w.value(&**after) - after.at(*p)))
                    .filter(|(_, n)| *n > 0.0)
                    .collect();
                let spare: Map<Sym, f64> = demand
                    .iter()
                    .map(|(c, n)| (*c, known.supply.get(c).copied().unwrap_or(0.0) - n))
                    .collect();
                let left = self.at_best(after, owed, &known.kinds, &spare, &still);
                if left > value {
                    order += 1;
                    heap.push(Part {
                        bound: negated(&left),
                        mana: -after.at(pool),
                        order,
                        current: after.clone(),
                        taps: steps,
                        kinds: Some(known.kinds.clone()),
                    });
                }
            }
        }
        (Some(greedy), others)
    }

    fn at_best(
        &self,
        current: &Marking,
        mut owed: f64,
        kinds: &Kinds,
        spare: &Map<Sym, f64>,
        pips: &Map<Sym, f64>,
    ) -> Vec<f64> {
        let left: Vec<f64> = spare.values().copied().collect();
        if owed <= 0.0 && pips.is_empty() {
            return sorted(left);
        }
        let mut found: Map<Vec<i64>, Vec<f64>> = Map::default();
        let mut most: Map<Sym, f64> = pips.keys().map(|p| (*p, 1.0)).collect();
        for (copies, abilities) in kinds.values() {
            let made = self.most_made(current, abilities);
            if !pips.is_empty() {
                for (p, w) in abilities.iter().flat_map(|m| &m.outputs) {
                    if let Some(held) = most.get_mut(p) {
                        *held = pymax(*held, w.value(current));
                    }
                }
            }
            if made > 0.0 || !pips.is_empty() {
                let mut own = vec![0i64; spare.len()];
                for c in abilities.iter().flat_map(|m| &self.makes[&m.id]) {
                    if let Some(at) = spare.get_index_of(c) {
                        own[at] += 1;
                    }
                }
                found
                    .entry(own)
                    .or_default()
                    .extend(std::iter::repeat_n(made, (*copies).max(0) as usize));
            }
        }
        owed -= found
            .shift_remove(&vec![0i64; spare.len()])
            .unwrap_or_default()
            .iter()
            .fold(0.0, |s, x| s + x);
        let mut groups: Vec<(Vec<i64>, Vec<f64>)> = found
            .into_iter()
            .map(|(own, made)| {
                let mut made = sorted(made);
                made.reverse();
                (own, made)
            })
            .collect();
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        let sources: Vec<i64> = spare
            .keys()
            .map(|c| pips.get(c).map_or(0, |n| (n / most[c]).ceil() as i64))
            .collect();
        let mut key: Vec<u64> = vec![bits(owed)];
        key.extend(left.iter().map(|x| bits(*x)));
        key.extend(sources.iter().map(|n| *n as u64));
        for (own, made) in &groups {
            key.push(made.len() as u64);
            key.extend(own.iter().map(|n| *n as u64));
            key.extend(made.iter().map(|x| bits(*x)));
        }
        if let Some(known) = self.bounds.borrow().get(&key) {
            return known.clone();
        }
        let known = most_left(owed, &left, &sources, &groups);
        keep(&self.bounds, key, known.clone());
        known
    }

    pub fn demand(&self, marking: &Marking, t: &Transition) -> Map<Sym, f64> {
        let p = self.player;
        let mut demand: Map<Sym, f64> = Map::default();
        for (card, need) in &self.pips {
            let mut copies =
                marking.at(sym!("hand:{p}:{card}")) + marking.at(sym!("lib:{p}:{card}"));
            if t.is("cast") && t.card == Some(*card) {
                copies = pymax(0.0, copies - 1.0);
            }
            for (colour, n) in need {
                *demand.entry(*colour).or_insert(0.0) += copies * n;
            }
        }
        demand
    }

    pub fn slack(&self, marking: &Marking, steps: &[Step], demand: &Map<Sym, f64>) -> Vec<f64> {
        let mut current = marking.clone();
        for step in steps {
            current = self
                .net
                .fire(&current, &self.net.transitions.need(step.transition));
        }
        let mut supply: Map<Sym, f64> = Map::default();
        for m in &self.mana {
            let colours = &self.makes[&m.id];
            if !colours.is_empty() && self.net.enabled(&current, m) {
                let count = m
                    .inputs
                    .first()
                    .filter(|(p, _)| current.has(*p))
                    .map_or(1.0, |(p, _)| current.at(*p));
                for colour in colours {
                    *supply.entry(*colour).or_insert(0.0) += count;
                }
            }
        }
        sorted(
            demand
                .iter()
                .map(|(c, n)| supply.get(c).copied().unwrap_or(0.0) - n)
                .collect(),
        )
    }

    pub fn payment_key(&self, steps: &[Step]) -> Vec<usize> {
        let mut key: Vec<usize> = steps
            .iter()
            .map(|s| self.mana_group[&s.transition])
            .collect();
        key.sort_unstable();
        key
    }

    pub fn minimal(&self, marking: &Marking, t: &Transition, taps: &[Arc<Transition>]) -> bool {
        for skip in 0..taps.len() {
            let mut current = marking.clone();
            for (i, m) in taps.iter().enumerate() {
                if i != skip {
                    if let Some(after) = self.net.try_fire(&current, m) {
                        current = after;
                    }
                }
            }
            if self.net.enabled(&current, t) {
                return false;
            }
        }
        true
    }

    pub fn pool(
        &self,
        marking: &Marking,
        choices: Option<&[Arc<Transition>]>,
        forced: bool,
    ) -> (Vec<Arc<Transition>>, Set<Sym>) {
        let pool = match choices {
            None => self.candidates(marking, forced),
            Some(choices) => choices
                .iter()
                .chain(if forced { &self.forced[..] } else { &[] })
                .cloned()
                .collect(),
        };
        let mut held = deepdeck_net::marking::marked(marking);
        let triggers = if choices.is_none() {
            self.triggers_first(marking, &held)
        } else {
            vec![]
        };
        let tapped: Vec<Sym> = held
            .iter()
            .filter_map(|p| self.taps.get(p))
            .copied()
            .collect();
        held.extend(tapped);
        (if triggers.is_empty() { pool } else { triggers }, held)
    }

    pub fn open(&self, t: &Transition, after: Option<Sym>) -> bool {
        let (banned, held_out) = (self.banned.borrow(), self.held_out.borrow());
        if !banned.is_empty() || !held_out.is_empty() {
            let id = t.id.as_str();
            let named = id
                .split_once(GENERIC_FIRST)
                .map_or(t.id, |(plain, _)| Sym::new(plain));
            if banned.contains(&named) || held_out.contains(&named) {
                return false;
            }
        }
        after.is_none_or(|after| !is_choice(t) || t.id > after)
    }

    pub fn first_taps(&self, marking: &Marking, t: &Transition) -> Vec<Moved> {
        let mut ways: Vec<Moved> = vec![(vec![], marking.clone())];
        for place in self.lacking(marking, t) {
            if let Some((_, count)) = t
                .inputs
                .iter()
                .find(|(p, _)| *p == place && self.offers.contains_key(p))
            {
                ways = ways
                    .iter()
                    .flat_map(|(steps, current)| {
                        self.offerings(current, place, count.value(current))
                            .into_iter()
                            .map(|(made, after)| (joined(steps, &made), after))
                    })
                    .collect();
                continue;
            }
            let abilities = self.tapped_by.get(&place);
            ways = ways
                .iter()
                .flat_map(|(steps, current)| {
                    abilities
                        .into_iter()
                        .flat_map(|a| a.values())
                        .filter_map(|m| {
                            Some((
                                joined(steps, &[Step::new(m.id)]),
                                self.net.try_fire(current, m)?,
                            ))
                        })
                })
                .collect();
        }
        ways
    }

    pub fn can(&self, marking: &Marking, t: &Transition) -> bool {
        self.first_taps(marking, t)
            .iter()
            .any(|(_, current)| self.with_mana(current, t).is_some())
    }

    /// Whether all that `t` needs is `held`, but what it is paid with on the way (`offers`).
    pub fn within(&self, t: &Transition, held: &Set<Sym>) -> bool {
        self.needs.get(&t.id).is_none_or(|needs| {
            needs
                .iter()
                .all(|p| held.contains(p) || self.offers.contains_key(p))
        })
    }

    /// The places `t` needs that `marking` does not hold yet: the creatures offered for it count up to those it asks.
    fn lacking(&self, marking: &Marking, t: &Transition) -> Vec<Sym> {
        let least = |p: &Sym| {
            if !self.offers.contains_key(p) {
                return 0.0;
            }
            let asked = t.inputs.iter().find(|(q, _)| q == p);
            asked.map_or(0.0, |(_, w)| w.value(marking) - 0.5)
        };
        let mut lacking: Vec<Sym> = self
            .needs
            .get(&t.id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|p| marking.at(*p) <= least(p))
            .collect();
        lacking.sort_unstable();
        lacking
    }

    /// Every choice of the permanents given up one by one for a cast that sacrifices several (`offered:side:card`), once each.
    fn offerings(&self, marking: &Marking, place: Sym, count: f64) -> Vec<Moved> {
        let mut ways: Vec<Moved> = vec![(vec![], marking.clone())];
        while ways
            .first()
            .is_some_and(|(_, current)| current.at(place) < count)
        {
            let mut reached: FxHashSet<MarkingKey> = FxHashSet::default();
            let mut next: Vec<Moved> = vec![];
            for (steps, current) in &ways {
                for t in self.offers.get(&place).into_iter().flatten() {
                    self.ticks();
                    let Some(after) = self.net.try_fire(current, t) else {
                        continue;
                    };
                    if reached.insert(marking_key(&after)) {
                        next.push((joined(steps, &[Step::new(t.id)]), after));
                    }
                }
            }
            ways = next;
        }
        ways
    }

    pub fn payable(&self, marking: &Marking, forced: bool) -> Vec<Arc<Transition>> {
        let (pool, held) = self.pool(marking, None, forced);
        let found: Vec<Arc<Transition>> = pool
            .into_iter()
            .filter(|t| self.within(t, &held) && self.open(t, None) && self.can(marking, t))
            .collect();
        self.forget_sources();
        let mut out = Vec::new();
        for t in found {
            let larger = self.larger(marking, &t);
            out.push(t);
            out.extend(larger);
        }
        out
    }

    pub fn lone_pass(&self, marking: &Marking) -> bool {
        let (pool, held) = self.pool(marking, None, true);
        let mut found = false;
        for t in &pool {
            if !self.within(t, &held) || !self.open(t, None) || !self.can(marking, t) {
                continue;
            }
            if found || !t.is("pass") {
                return false;
            }
            found = true;
        }
        found
    }

    pub fn moves(
        &self,
        marking: &Marking,
        choices: Option<&[Arc<Transition>]>,
        forced: bool,
        after: Option<Sym>,
        greedy_only: bool,
        larger: bool,
    ) -> Vec<Moved> {
        let mut out: Vec<Moved> = Vec::new();
        self.held_back.set(false);
        self.forget_sources();
        let (pool, held) = self.pool(marking, choices, forced);
        let ids: FxHashSet<&str> = choices
            .into_iter()
            .flatten()
            .map(|t| t.id.as_str())
            .collect();
        let mut assigns: Vec<Arc<Transition>> = Vec::new();
        for t in &pool {
            if t.told("genericFirst").truthy() {
                let plain =
                    t.id.as_str()
                        .rsplit_once(GENERIC_FIRST)
                        .map_or("", |(plain, _)| plain);
                if ids.contains(plain) {
                    continue;
                }
            }
            if !self.within(t, &held) {
                continue;
            }
            self.ticks();
            if t.is("assign") {
                if self.open(t, after) {
                    assigns.push(t.clone());
                }
                continue;
            }
            out.extend(self.offered(marking, t, after, greedy_only));
            if larger && self.orders.contains_key(&t.id) {
                for each in self.larger(marking, t) {
                    out.extend(self.offered(marking, &each, after, greedy_only));
                }
            }
        }
        if !assigns.is_empty() {
            out.extend(self.assignments(marking, &assigns));
        }
        out
    }

    pub fn offered(
        &self,
        marking: &Marking,
        t: &Transition,
        after: Option<Sym>,
        greedy_only: bool,
    ) -> Vec<Moved> {
        if !self.lacking(marking, t).is_empty() {
            let mut floated: Vec<Moved> = Vec::new();
            if self.open(t, after) {
                for (taps, current) in self.first_taps(marking, t) {
                    self.forget_sources();
                    let made = self.offered(&current, t, after, greedy_only);
                    floated.extend(
                        made.into_iter()
                            .map(|(steps, child)| (joined(&taps, &steps), child)),
                    );
                    self.forget_sources();
                }
            }
            return floated;
        }
        let offered = self.open(t, after);
        let mut reached: FxHashSet<MarkingKey> = FxHashSet::default();
        let mut out = if offered {
            self.made(marking, t, greedy_only, &mut reached)
        } else {
            vec![]
        };
        if t.generic
            .is_none_or(|(_, w)| w.constant().unwrap_or(0.0) < 1.0)
        {
            return out;
        }
        let made = !out.is_empty();
        if greedy_only {
            self.held_back.set(self.held_back.get() || made);
        } else if self.all_payments.get()
            && (made || !offered && self.with_mana(marking, t).is_some())
        {
            for paid in self.net.transitions.payments(t) {
                if self.open(&paid, after) {
                    out.extend(self.made(marking, &paid, greedy_only, &mut reached));
                }
            }
        }
        out
    }

    fn made(
        &self,
        marking: &Marking,
        t: &Transition,
        greedy_only: bool,
        reached: &mut FxHashSet<MarkingKey>,
    ) -> Vec<Moved> {
        let mut out: Vec<Moved> = Vec::new();
        let payments: Vec<Vec<Step>> = if self.all_payments.get() && greedy_only {
            let (best, others) = self.best_payment(marking, t);
            self.held_back.set(self.held_back.get() || others);
            best.into_iter().collect()
        } else if self.all_payments.get() {
            self.payments(marking, t)
        } else {
            self.with_mana(marking, t).into_iter().collect()
        };
        let mut current = marking.clone();
        for mana in &payments {
            current = marking.clone();
            for s in mana {
                current = self
                    .net
                    .fire(&current, &self.net.transitions.need(s.transition));
            }
            current = self.net.fire(&current, t);
            let child = self.settle(&current);
            let steps = joined(mana, &[Step::new(t.id)]);
            if let Some(aimed) = self.aimed(t, &steps, &child) {
                out.extend(
                    aimed
                        .into_iter()
                        .filter(|(_, child)| reached.insert(marking_key(child))),
                );
            } else if reached.insert(marking_key(&child)) {
                out.push((steps, child));
            }
        }
        if t.batch && payments.len() == 1 && payments[0].is_empty() {
            for times in 2..=MAX_BATCH {
                let Some(next) = self.net.try_fire(&current, t) else {
                    break;
                };
                current = next;
                out.push((
                    vec![Step {
                        transition: t.id,
                        times,
                    }],
                    self.settle(&current),
                ));
            }
        }
        out
    }

    /// The move of an activated ability that attaches an Equipment, once for each creature it may go to; none when there is
    /// none to go to. No list: the ability `t` asks for no such target.
    fn aimed(&self, t: &Transition, steps: &[Step], child: &Marking) -> Option<Vec<Moved>> {
        if !t.is("activate") {
            return None; // (a trigger's target is chosen as it is put on the stack)
        }
        let (asked, _) = t
            .outputs
            .iter()
            .find(|(p, _)| p.starts_with("equipReq:") && child.at(*p) >= 1.0)?;
        let ways = self.attaches.get(asked)?;
        Some(
            ways.iter()
                .filter_map(|way| {
                    let after = self.net.try_fire(child, way)?;
                    Some((joined(steps, &[Step::new(way.id)]), self.settle(&after)))
                })
                .collect(),
        )
    }

    pub fn assignments(&self, marking: &Marking, assigns: &[Arc<Transition>]) -> Vec<Moved> {
        let mut order: Vec<&Arc<Transition>> = assigns
            .iter()
            .filter(|t| t.told("split").sym().is_none_or(|p| marking.at(p) <= 0.0))
            .collect();
        order.sort_by_key(|t| t.id);
        let mut out: Vec<Moved> = Vec::new();
        let mut seen: FxHashSet<MarkingKey> = FxHashSet::default();
        let mut stack: Vec<(Marking, usize, Vec<Step>)> = vec![(marking.clone(), 0, vec![])];
        while let Some((current, first, steps)) = stack.pop() {
            for (j, t) in order.iter().enumerate().skip(first) {
                let Some(fired) = self.net.try_fire(&current, t) else {
                    continue;
                };
                let chosen = joined(&steps, &[Step::new(t.id)]);
                let child = self.settle(&fired);
                if seen.insert(marking_key(&child)) {
                    out.push((chosen.clone(), child));
                }
                stack.push((fired, j, chosen));
            }
        }
        out.sort_by(|a, b| {
            a.0.iter()
                .map(|s| s.transition)
                .cmp(b.0.iter().map(|s| s.transition))
        });
        out
    }
}

struct Payments<'a> {
    mover: &'a Mover,
    marking: &'a Marking,
    t: &'a Transition,
    may_pay: FxHashSet<Sym>,
    limit: usize,
    seen: FxHashSet<Vec<usize>>,
    out: Vec<Vec<Step>>,
}

impl Payments<'_> {
    fn walk(&mut self, current: &Marking, first: usize, taps: &[Arc<Transition>]) {
        let mover = self.mover;
        mover.ticks();
        for group in first..mover.groups.len() {
            if self.out.len() >= PAYMENTS {
                mover.truncated.set(mover.truncated.get() + 1);
                return;
            }
            let m = mover.groups[group]
                .iter()
                .find(|m| self.may_pay.contains(&m.id) && mover.net.enabled(current, m));
            let Some(m) = m else { continue };
            let after = mover.net.fire(current, m);
            let mut chosen = taps.to_vec();
            chosen.push(m.clone());
            if mover.net.enabled(&after, self.t) {
                let steps: Vec<Step> = chosen.iter().map(|x| Step::new(x.id)).collect();
                let key = mover.payment_key(&steps);
                if !self.seen.contains(&key) && mover.minimal(self.marking, self.t, &chosen) {
                    self.seen.insert(key);
                    self.out.push(steps);
                }
            } else if chosen.len() < self.limit {
                self.walk(&after, group, &chosen);
            }
        }
    }
}

/// Card `a` renamed to card `b` and back.
#[derive(Clone, Copy)]
struct Swap {
    a: Sym,
    b: Sym,
}

pub fn swap(place: Sym, a: Sym, b: Sym) -> Sym {
    if a == b || !place.split(':').any(|x| a == *x || b == *x) {
        return place;
    }
    let parts: Vec<&str> = place
        .split(':')
        .map(|x| {
            if a == *x {
                b.as_str()
            } else if b == *x {
                a.as_str()
            } else {
                x
            }
        })
        .collect();
    Sym::from(parts.join(":"))
}

/// `_form`'s `weight`: the weight with every place renamed (Python renames in its text).
fn renamed(w: Expr, a: Sym, b: Sym) -> Expr {
    if a == b || !w.reads().iter().any(|p| swap(*p, a, b) != *p) {
        return w;
    }
    match w.node() {
        Node::Lin(l) => lin(
            l.constant,
            l.terms
                .iter()
                .map(|t| (t.coef, swap(t.place, a, b), t.harmful)),
            l.floor,
        ),
        Node::Unless(place, inner) => unless(swap(*place, a, b), renamed(*inner, a, b)),
        Node::Least(x, y) => least(renamed(*x, a, b), renamed(*y, a, b)),
    }
}

/// `_form`: a move without its id. The arcs are sorted by number, not by text: only equality is asked.
#[derive(PartialEq, Eq, Hash)]
pub struct Form {
    kind: Sym,
    side: Option<Sym>,
    urgent: bool,
    priority: i32,
    batch: bool,
    max_fires: Option<i64>,
    generic: Option<(Sym, Expr)>,
    arcs: Vec<(u8, usize, usize, u8)>,
}

pub fn form(net: &PetriNet, t: &Transition, a: Sym, b: Sym) -> Form {
    net.breath.take();
    let mut arcs: Vec<(u8, usize, usize, u8)> = Vec::new();
    for (at, list) in [(0u8, &t.inputs), (1, &t.reads), (2, &t.outputs)] {
        arcs.extend(
            list.iter()
                .map(|(p, w)| (at, swap(*p, a, b).id(), renamed(*w, a, b).id(), 0)),
        );
    }
    arcs.extend(t.guards.iter().map(|g| {
        let family = 2 * (g.family as u8) + u8::from(g.op == Op::Ge);
        (
            3,
            swap(g.place, a, b).id(),
            renamed(g.rhs, a, b).id(),
            family,
        )
    }));
    arcs.extend(t.resets.iter().map(|p| (4, swap(*p, a, b).id(), 0, 0)));
    arcs.extend(
        t.transfers
            .iter()
            .map(|(x, y)| (5, swap(*x, a, b).id(), swap(*y, a, b).id(), 0)),
    );
    arcs.sort_unstable();
    Form {
        kind: t.kind,
        side: t.side,
        urgent: t.urgent,
        priority: t.priority,
        batch: t.batch,
        max_fires: t.max_fires,
        generic: t.generic.map(|(side, w)| (side, renamed(w, a, b))),
        arcs,
    }
}

pub fn names(place: Sym, a: Sym, b: Sym) -> bool {
    swap(place, a, b) != place
}

pub fn own_image(t: &Transition, a: Sym, b: Sym) -> bool {
    let named = |p: Sym| names(p, a, b);
    let read = |w: Expr| w.reads().iter().any(|q| named(*q));
    let arcs = || t.inputs.iter().chain(&t.reads).chain(&t.outputs);
    if arcs().any(|(p, _)| named(*p))
        || arcs().any(|(_, w)| read(*w))
        || t.guards.iter().any(|g| named(g.place) || read(g.rhs))
        || t.generic.is_some_and(|(_, w)| read(w))
    {
        return false;
    }
    let same = |mut x: Vec<(Sym, Sym)>| {
        let mut y: Vec<(Sym, Sym)> = x
            .iter()
            .map(|(p, q)| (swap(*p, a, b), swap(*q, a, b)))
            .collect();
        x.sort_unstable();
        y.sort_unstable();
        x == y
    };
    same(
        t.resets
            .iter()
            .filter(|p| named(**p))
            .map(|p| (*p, *p))
            .collect(),
    ) && same(
        t.transfers
            .iter()
            .filter(|(x, y)| named(*x) || named(*y))
            .copied()
            .collect(),
    )
}

pub type Shape = (
    Sym,
    Option<Sym>,
    bool,
    i32,
    bool,
    Option<i64>,
    bool,
    [usize; 6],
);

pub fn shape(t: &Transition) -> Shape {
    (
        t.kind,
        t.side,
        t.urgent,
        t.priority,
        t.batch,
        t.max_fires,
        t.generic.is_none(),
        [
            t.inputs.len(),
            t.reads.len(),
            t.outputs.len(),
            t.guards.len(),
            t.resets.len(),
            t.transfers.len(),
        ],
    )
}

pub fn mana_classes(
    net: &PetriNet,
    mana: &[Arc<Transition>],
) -> (Map<Sym, usize>, Vec<Vec<Arc<Transition>>>) {
    let mut abilities: Map<Sym, Vec<Arc<Transition>>> = Map::default();
    for m in mana {
        abilities
            .entry(m.card.filter(|c| !c.is_empty()).unwrap_or(m.id))
            .or_default()
            .push(m.clone());
    }
    let by_name: FxHashMap<&str, Sym> = abilities.keys().map(|c| (c.as_str(), *c)).collect();
    let mut parts: FxHashMap<Sym, Vec<Sym>> = FxHashMap::default();
    let mut touching: FxHashMap<Sym, Set<Sym>> = FxHashMap::default();
    let mut shapes: FxHashMap<Shape, Vec<&Arc<Transition>>> = FxHashMap::default();
    if !abilities.is_empty() {
        for t in net.transitions.values() {
            net.breath.take();
            let mut places: FxHashSet<Sym> = FxHashSet::default();
            for (p, w) in t.inputs.iter().chain(&t.reads).chain(&t.outputs) {
                places.insert(*p);
                places.extend(w.reads());
            }
            // (a guard's weight is not looked at: `mover.py:992`)
            places.extend(t.guards.iter().map(|g| g.place));
            places.extend(t.resets.iter().copied());
            places.extend(t.transfers.iter().flat_map(|(x, y)| [*x, *y]));
            for p in places {
                let named = parts.entry(p).or_insert_with(|| {
                    p.as_str()
                        .split(':')
                        .filter_map(|part| by_name.get(part).copied())
                        .collect()
                });
                for card in named.iter() {
                    touching.entry(*card).or_default().insert(t.id);
                }
            }
            shapes.entry(shape(t)).or_default().push(t);
        }
    }
    let nothing: Set<Sym> = Set::default();
    let mut known: FxHashMap<Shape, FxHashSet<Form>> = FxHashMap::default();
    let mut has_image = |t: &Transition, a: Sym, b: Sym| {
        if own_image(t, a, b) {
            return true;
        }
        let shape = shape(t);
        let forms = known.entry(shape).or_insert_with(|| {
            shapes[&shape]
                .iter()
                .map(|x| form(net, x, t.kind, t.kind))
                .collect()
        });
        forms.contains(&form(net, t, a, b))
    };
    let mut same = |a: Sym, b: Sym| {
        let (x, y) = (
            touching.get(&a).unwrap_or(&nothing),
            touching.get(&b).unwrap_or(&nothing),
        );
        x.iter()
            .chain(y.iter().filter(|i| !x.contains(*i)))
            .all(|i| has_image(&net.transitions.need(*i), a, b))
    };
    let mut group: Map<Sym, usize> = Map::default();
    let mut groups: Vec<Vec<Arc<Transition>>> = Vec::new();
    let mut representatives: Vec<Sym> = Vec::new();
    let mut cards: Vec<Sym> = abilities.keys().copied().collect();
    cards.sort_by_key(|c| abilities[c].iter().map(|m| m.id).min());
    for card in cards {
        let mut own = abilities[&card].clone();
        own.sort_by_key(|m| m.id);
        let twin = representatives.iter().copied().find(|r| same(*r, card));
        if twin.is_none() {
            representatives.push(card);
        }
        for m in own {
            // the twin's ability that this one maps to under the swap
            let found = twin.and_then(|twin| {
                let image = form(net, &m, card, twin);
                abilities[&twin]
                    .iter()
                    .find(|x| form(net, x, card, card) == image)
            });
            match found {
                Some(found) => {
                    let at = group[&found.id];
                    group.insert(m.id, at);
                    groups[at].push(m);
                }
                None => {
                    group.insert(m.id, groups.len());
                    groups.push(vec![m]);
                }
            }
        }
    }
    (group, groups)
}

// Not ported: unlockers (only the proof search's filtered mover, `SearchState.my_moves`, asks for it).
