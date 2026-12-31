//! Port of `combat_search.py`: which creatures attack, and which ones block, read at the declaration itself.
//! The Python module's docstring says what a set is worth and in which order the sets are read.

use crate::search::block_answers::block_parts;
use crate::search::landmarks::Landmarks;
use crate::search::scenarios::{
    Choice, Group, Line, OWN, Scenario, ScenarioSearch, THEIRS, in_time,
};
use crate::search::seat::Seat;
use crate::search::step::Step;
use crate::search::win_share::{
    ATTACKS, Answer, BLOCKED, Event, NATURAL, Reading, VARIANTS, WinShare,
};
use deepdeck_net::holdings::Holdings;
use deepdeck_net::pynum::{first_max, pymax};
use deepdeck_net::{Live, Map, Marking, MarkingKey, Set, Sym, Transition, marking_key, sym};
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;
use std::sync::Arc;

/// The share of the time kept, at its end, for following the best blocks grown before.
pub const FOLLOWED: f64 = 0.5;
/// The set that leads is read again against this many times the blocks it was read against.
pub const WIDER: i64 = 4;

/// A declaration: its moves, the position it leaves, and what is known of its worth.
#[derive(Clone, Debug)]
pub struct Declaration {
    pub steps: Vec<Step>,
    pub position: Marking,
    pub bound: f64,
    /// The most blocks its line was read against (an attack's).
    pub width: i64,
    pub line: Line,
    /// The position its combat ends in, and the one the shares count from then.
    pub end: Option<(Marking, Marking)>,
}

/// The order of the heaps: the lowest rank, then the first made.
#[derive(Clone, Copy, PartialEq)]
struct Rank(f64, i64);
impl Eq for Rank {}
impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Rank {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .partial_cmp(&self.0)
            .expect("a rank")
            .then(other.1.cmp(&self.1))
    }
}

/// A set still to be grown, the highest first, and where the walk of the sets a move away from it is.
struct Open {
    rank: Rank,
    steps: Vec<Step>,
    raw: Marking,
    at: Near,
}
#[derive(Clone, Copy)]
enum Near {
    Fewer(usize),
    More(usize),
    Other(usize, usize),
}
impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.rank == other.rank
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank.cmp(&other.rank)
    }
}

fn without(steps: &[Step], i: usize) -> Vec<Step> {
    steps[..i].iter().chain(&steps[i + 1..]).cloned().collect()
}

fn and(steps: &[Step], id: Sym) -> Vec<Step> {
    steps.iter().cloned().chain([Step::new(id)]).collect()
}

/// What an attack and a block tell the growing of their sets.
trait Declares {
    /// The next set to start from. It is asked for once the ones before it are read.
    fn seed(&mut self) -> Option<Vec<Step>>;
    /// Ends the declaration (None: not a legal one).
    fn close(&self, raw: &Marking) -> Option<Marking>;
    /// Reads it.
    fn worth(&mut self, steps: &[Step], declared: Marking) -> f64;
}

/// Every set of `moves` the net allows from `start`, each once, one a `turn`: the seeds first, then the ones a move
/// away from the best set known (one less, one more, one for another), a better one as soon as it is met.
struct Grown {
    net: Rc<Live>,
    start: Marking,
    moves: Vec<Arc<Transition>>,
    begun: bool,
    seeded: bool,
    count: i64,
    seen: Set<MarkingKey>,
    tried: Set<Vec<Sym>>,
    ahead: BinaryHeap<Open>,
}

impl Grown {
    fn new(net: &Rc<Live>, start: &Marking, moves: &[Arc<Transition>]) -> Self {
        Self {
            net: net.clone(),
            start: start.clone(),
            moves: moves.to_vec(),
            begun: false,
            seeded: false,
            count: 0,
            seen: Set::default(),
            tried: Set::default(),
            ahead: BinaryHeap::new(),
        }
    }

    /// The position after `steps`, or None: read before, or the net does not allow it.
    fn made(
        net: &Live,
        start: &Marking,
        tried: &mut Set<Vec<Sym>>,
        steps: &[Step],
    ) -> Option<Marking> {
        let mut key: Vec<Sym> = steps.iter().map(|s| s.transition).collect();
        key.sort();
        if !tried.insert(key) {
            return None;
        }
        let mut raw = start.clone();
        for step in steps {
            raw = net.try_fire(&raw, &net.transitions.need(step.transition))?;
        }
        Some(raw)
    }

    fn offer(
        &mut self,
        e: &WinShare,
        steps: Vec<Step>,
        raw: Marking,
        above: f64,
        on: &mut dyn Declares,
    ) -> bool {
        if !self.seen.insert(marking_key(&raw)) {
            return false;
        }
        e.check();
        let value = on
            .close(&raw)
            .map_or(above, |declared| on.worth(&steps, declared));
        self.ahead.push(Open {
            rank: Rank(-value, self.count),
            steps,
            raw,
            at: Near::Fewer(0),
        });
        self.count += 1;
        true
    }

    /// The next set near the first one of the heap.
    fn near(&mut self) -> Option<(Vec<Step>, Marking)> {
        let Self {
            net,
            start,
            moves,
            tried,
            ahead,
            ..
        } = self;
        let mut best = ahead.peek_mut()?;
        loop {
            match best.at {
                Near::Fewer(i) if i < best.steps.len() => {
                    best.at = Near::Fewer(i + 1);
                    let some = without(&best.steps, i);
                    if let Some(left) = Self::made(net, start, tried, &some) {
                        return Some((some, left));
                    }
                }
                Near::Fewer(_) => best.at = Near::More(0),
                Near::More(j) if j < moves.len() => {
                    best.at = Near::More(j + 1);
                    if let Some(raw) = net.try_fire(&best.raw, &moves[j]) {
                        return Some((and(&best.steps, moves[j].id), raw));
                    }
                }
                Near::More(_) => best.at = Near::Other(0, 0),
                Near::Other(i, _) if i >= best.steps.len() => return None,
                Near::Other(i, j) if j < moves.len() => {
                    best.at = Near::Other(i, j + 1);
                    let swapped = and(&without(&best.steps, i), moves[j].id);
                    if let Some(other) = Self::made(net, start, tried, &swapped) {
                        return Some((swapped, other));
                    }
                }
                Near::Other(i, _) => best.at = Near::Other(i + 1, 0),
            }
        }
    }

    /// One more set read; false: there is none left.
    fn turn(&mut self, e: &WinShare, on: &mut dyn Declares) -> bool {
        if !self.begun {
            self.begun = true;
            let start = self.start.clone();
            if self.offer(e, vec![], start, 0.0, on) {
                return true;
            }
        }
        while !self.seeded {
            let Some(seed) = on.seed() else {
                self.seeded = true;
                break;
            };
            let steps: Vec<Step> = seed
                .iter()
                .flat_map(|step| (0..step.times).map(|_| Step::new(step.transition)))
                .collect();
            if let Some(raw) = Self::made(&self.net, &self.start, &mut self.tried, &steps)
                && self.offer(e, steps, raw, 0.0, on)
            {
                return true;
            }
        }
        while let Some(best) = self.ahead.peek() {
            let above = -best.rank.0;
            match self.near() {
                None => drop(self.ahead.pop()), // (still the first: nothing was offered since)
                Some((steps, raw)) => {
                    if self.offer(e, steps, raw, above, on) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// The attack or the block to declare at a position, on a `ScenarioSearch`'s net and evaluator.
pub struct CombatSearch {
    pub s: Rc<ScenarioSearch>,
    pub e: Rc<WinShare>,
    pub end: Cell<Option<f64>>,
}

/// My attack: each set read against few blocks, which bounds it.
struct Attack<'a> {
    s: &'a ScenarioSearch,
    e: &'a WinShare,
    root: &'a Marking,
    seat: Rc<Seat>,
    full: i64,
    seeds: std::vec::IntoIter<Vec<Step>>,
    sets: &'a mut Vec<Declaration>,
}

impl Declares for Attack<'_> {
    fn seed(&mut self) -> Option<Vec<Step>> {
        self.seeds.next()
    }
    fn close(&self, raw: &Marking) -> Option<Marking> {
        // (an attack requirement unmet: the net does not let the declaration end)
        Some(self.seat.declared_attack(raw)?.1)
    }
    fn worth(&mut self, steps: &[Step], declared: Marking) -> f64 {
        let ended = self.e.where_(&declared) != (Some(self.e.player), ATTACKS);
        let whole = match self.seat.attack_pass().filter(|_| ended) {
            Some(passing) => and(steps, passing.id),
            None => steps.to_vec(),
        };
        let label = self.e.label(&whole);
        let label = if label.is_empty() {
            "no attack".into()
        } else {
            label
        };
        let mut line = Line::new(whole, declared.clone(), label);
        // (`choose` puts `block_sets` back whatever stops this)
        let width = self.full.min(NATURAL);
        self.e.block_sets.set(width);
        self.s.read_alone(&mut line, self.root, &[]);
        self.e.block_sets.set(self.full);
        let value = line.value;
        self.sets.push(Declaration {
            steps: steps.to_vec(),
            position: declared,
            bound: value,
            width,
            line,
            end: None,
        });
        value
    }
}

/// Where the seeds of a block are.
enum Seeds {
    Begin,
    Natural(std::vec::IntoIter<Vec<Step>>),
    /// The first cover was asked for.
    Covered,
    /// Each kind of attacker blocked alone: the next move, the one just asked for.
    Alone(usize, Option<usize>),
    Last,
    Over,
}

/// My blocks: each set read at the end of the combat.
struct Block<'a> {
    e: &'a WinShare,
    root: &'a Marking,
    seat: Rc<Seat>,
    tricks: &'a [Group],
    end: Option<f64>,
    sets: &'a mut Vec<Declaration>,
    ends: Map<(MarkingKey, Option<MarkingKey>), usize>,
    waiting: BinaryHeap<(Rank, usize)>,
    worths: Map<Vec<Sym>, f64>,
    /// Reading the sets to start from, which the clock does not cut.
    ready: bool,
    at: Seeds,
    first: Vec<Arc<Transition>>,
    parts: Map<Sym, (Sym, Sym, Sym, Vec<Sym>)>,
    alone: Map<Sym, f64>,
}

impl Block<'_> {
    fn name(&self, steps: &[Step]) -> Sym {
        let label = self.e.label(steps);
        if label.is_empty() {
            "no block".into()
        } else {
            label
        }
    }

    /// A blocker for each attacker, as many as can be, the heaviest attacker first.
    fn cover(&self, weight: &dyn Fn(&Marking, &Transition) -> f64) -> Vec<Step> {
        let (mut raw, mut steps) = (self.root.clone(), vec![]);
        loop {
            let able: Vec<&Arc<Transition>> = self
                .first
                .iter()
                .filter(|t| self.e.net.enabled(&raw, t))
                .collect();
            if able.is_empty() {
                return steps;
            }
            // (the creature that could stop the fewest of the others blocks: the rest stay free for them)
            let pairs: Set<(Sym, Sym)> = able
                .iter()
                .flat_map(|t| {
                    self.parts[&t.id]
                        .3
                        .iter()
                        .map(|b| (self.parts[&t.id].1, *b))
                })
                .collect();
            let mut stops: Map<Sym, i64> = Map::default();
            for (_, b) in pairs {
                *stops.entry(b).or_insert(0) += 1;
            }
            let t = first_max(able, |t| {
                let blockers = &self.parts[&t.id].3;
                (
                    weight(&raw, t),
                    -(blockers.len() as i64),
                    -blockers.iter().map(|b| stops[b]).sum::<i64>(),
                    self.seat.block_trade(&raw, t),
                    t.id,
                )
            })
            .expect("a block");
            raw = self.e.net.fire(&raw, t);
            steps.push(Step::new(t.id));
        }
    }

    fn best(&self) -> f64 {
        self.worths.values().copied().reduce(pymax).unwrap_or(0.0)
    }
}

impl Declares for Block<'_> {
    /// The usual blocks, then, when those lose, the ones that aim at staying alive (`_covers`): a blocker for each
    /// attacker, the strongest first; if that loses too, what each kind of attacker weighs is read from the combat
    /// without it, and the attackers are covered again in that order.
    fn seed(&mut self) -> Option<Vec<Step>> {
        loop {
            match &mut self.at {
                Seeds::Begin => {
                    let none = Landmarks {
                        places: Set::default(),
                        harmful: Set::default(),
                        plan: Set::default(),
                    };
                    let sets = self
                        .seat
                        .natural_block_sets(self.root, &none, &self.seat.blocks);
                    self.at = Seeds::Natural(
                        sets.into_iter()
                            .map(|(steps, _)| steps)
                            .collect::<Vec<_>>()
                            .into_iter(),
                    );
                }
                Seeds::Natural(left) => {
                    if let Some(steps) = left.next() {
                        return Some(steps);
                    }
                    if self.best() <= -1.0 {
                        self.at = Seeds::Covered;
                        let seat = self.seat.clone();
                        return Some(self.cover(&|raw, t| seat.attacker_power(raw, t)));
                    }
                    self.at = Seeds::Last;
                }
                Seeds::Covered => {
                    self.at = if self.best() > -1.0 {
                        Seeds::Last
                    } else {
                        Seeds::Alone(0, None)
                    }
                }
                Seeds::Alone(next, asked) => {
                    let next = *next;
                    if let Some(asked) = asked.take() {
                        let t = self.first[asked].id;
                        let worth = self
                            .worths
                            .get(&vec![t])
                            .copied()
                            .unwrap_or(f64::NEG_INFINITY);
                        self.alone.insert(self.parts[&t].1, worth);
                    }
                    let Some(t) = self.first.get(next).cloned() else {
                        self.at = Seeds::Last;
                        return Some(self.cover(&|_, t| {
                            self.alone
                                .get(&self.parts[&t.id].1)
                                .copied()
                                .unwrap_or(f64::NEG_INFINITY)
                        }));
                    };
                    if !self.alone.contains_key(&self.parts[&t.id].1)
                        && self.e.net.enabled(self.root, &t)
                    {
                        self.at = Seeds::Alone(next + 1, Some(next));
                        return Some(vec![Step::new(t.id)]);
                    }
                    self.at = Seeds::Alone(next + 1, None);
                }
                Seeds::Last => {
                    self.ready = false;
                    self.e.deadline.set(self.end);
                    self.at = Seeds::Over;
                }
                Seeds::Over => return None,
            }
        }
    }

    fn close(&self, raw: &Marking) -> Option<Marking> {
        let declared = self.seat.their_moves.settle(raw);
        // a declaration that leaves a block requirement unmet is not legal (CR 509.1c)
        self.seat
            .must_block
            .iter()
            .all(|g| g.holds(&declared))
            .then_some(declared)
    }

    fn worth(&mut self, steps: &[Step], declared: Marking) -> f64 {
        let e = self.e;
        let (end, start) = e.fight(e.opponent, &declared, self.root);
        let value = e.signed(&start, &end, e.player);
        let mut lost = 1.0;
        if !(value > -1.0) {
            for (place, bound) in &e.routes[&e.player] {
                lost = pymax(lost, end.at(*place) / pymax(1.0, bound.value(&end)));
            }
        }
        let key = (
            marking_key(&end),
            (!self.tricks.is_empty()).then(|| marking_key(&declared)),
        );
        let block = |label: Sym| Event {
            side: e.player,
            what: "block".into(),
            label,
            steps: steps.to_vec(),
            answer: None,
        };
        match self.ends.get(&key).copied() {
            None => {
                let label = self.name(steps);
                // (what is known until it is followed, should the clock stop here)
                let reading = Reading {
                    value,
                    events: vec![block(label)],
                    bounded: true,
                    unread: true,
                    taken: value,
                };
                let line = Line {
                    value,
                    taken: value,
                    scenarios: vec![Scenario::alone(value, reading)],
                    ..Line::new(vec![], self.root.clone(), label)
                };
                let one = self.sets.len();
                self.ends.insert(key, one);
                self.sets.push(Declaration {
                    steps: steps.to_vec(),
                    position: declared,
                    bound: value,
                    width: e.block_sets.get(),
                    line,
                    end: Some((end, start)),
                });
                self.waiting.push((Rank(-value, one as i64), one));
            }
            Some(known) if steps.len() < self.sets[known].steps.len() => {
                // (the same end with fewer creatures)
                let label = self.name(steps);
                let known = &mut self.sets[known];
                known.steps = steps.to_vec();
                known.position = declared;
                known.line.label = label;
                for scenario in &mut known.line.scenarios {
                    scenario.reading.events[0] = block(label);
                }
            }
            Some(_) => {}
        }
        // (blocks that all lose are not worth the same to grow: the nearest to staying alive goes first)
        let found = if value > -1.0 { value } else { -lost };
        self.worths
            .insert(steps.iter().map(|s| s.transition).collect(), found);
        found
    }
}

impl CombatSearch {
    pub fn new(scenarios: Rc<ScenarioSearch>) -> Self {
        Self {
            e: scenarios.e.clone(),
            s: scenarios,
            end: Cell::new(None),
        }
    }

    /// The best declaration at `marking`: my blocks (`blocks`) or my attack. Python's default: 1 second.
    pub fn choose(
        &self,
        marking: &Marking,
        holdings: Option<&Holdings>,
        blocks: bool,
        max_seconds: f64,
    ) -> Choice {
        let e = &*self.e;
        let (began, before, width) = (e.now(), e.readings.get(), e.block_sets.get());
        // (the clock starts to count once there is something to choose between: `attack`, `block`)
        e.deadline.set(None);
        self.end.set(Some(began + max_seconds));
        e.sides.again();
        let mut sets: Vec<Declaration> = vec![];
        let mut root = marking.clone();
        let mut standing = 0.0;
        let finished = in_time(|| {
            root = e.net.settle(marking);
            standing = e.standing(&root, None);
            if blocks {
                self.block(&root, holdings, &mut sets)
            } else {
                self.attack(&root, holdings, &mut sets)
            }
        })
        .is_some();
        e.deadline.set(None);
        e.block_sets.set(width);
        // among equals, the fewest creatures: the others risk nothing for nothing
        let mut read: Vec<&Declaration> = sets.iter().filter(|x| x.line.weighed).collect();
        if read.iter().all(|x| x.line.value <= -1.0) {
            read = sets.iter().collect(); // (nothing read whole, or all of it lost: what is only begun may not be)
        }
        let best = first_max(read, |x| {
            (
                Choice::rank(&x.line),
                -x.steps.iter().map(|step| step.times).sum::<i64>(),
            )
        })
        .map(|x| x.line.clone());
        Choice {
            player: e.player,
            lines: sets.into_iter().map(|x| x.line).collect(),
            best,
            seconds: e.now() - began,
            readings: e.readings.get() - before,
            standing,
            root,
            width,
            cut: !finished,
            limits: if finished {
                Set::default()
            } else {
                Set::from_iter(["clock"])
            },
            passes: i64::from(finished),
            reach: Map::default(),
            deeper: false,
        }
    }

    // -- my attack

    fn attack(&self, root: &Marking, holdings: Option<&Holdings>, sets: &mut Vec<Declaration>) {
        let (s, e) = (&*self.s, &*self.e);
        let seat = e.seat(e.player);
        let theirs = s.answers(e.opponent, root, holdings, &THEIRS);
        let mine = s.answers(e.player, root, None, &OWN);
        let everybody = seat.all_out_attack(root);
        let seeds: Vec<Vec<Step>> = everybody
            .into_iter()
            .map(|(mut steps, _)| {
                steps.retain(|s| e.net.transitions.need(s.transition).is("attack"));
                steps
            })
            .collect();
        let first = seeds.len();
        let mut on = Attack {
            s,
            e,
            root,
            seat: seat.clone(),
            full: e.block_sets.get(),
            seeds: seeds.into_iter(),
            sets,
        };
        let mut grown = Grown::new(&e.net, root, &seat.attack_moves());
        while grown.turn(e, &mut on) {
            if on.sets.len() > first {
                e.deadline.set(self.end.get());
                // (once one is read against more blocks than any other, sets are grown again: a clock that stops this
                // stops it with several attacks read, and the best of them read the most)
                self.stands(on.sets, root, &theirs, &mine, true);
            }
        }
        let sets = on.sets;
        self.stands(sets, root, &theirs, &mine, false);
        let mut left: Vec<usize> = (0..sets.len())
            .filter(|i| !mine.is_empty() && !sets[*i].line.weighed)
            .collect();
        left.sort_by(|a, b| {
            Choice::rank(&sets[*b].line)
                .partial_cmp(&Choice::rank(&sets[*a].line))
                .expect("a value")
        });
        for one in left {
            self.whole(&mut sets[one], root, &theirs, &mine);
        }
        // the best attack is read against more blocks while some are left out and there is time
        loop {
            let Some(top) = first_max(0..sets.len(), |i| {
                (sets[*i].line.weighed, Choice::rank(&sets[*i].line))
            }) else {
                return;
            };
            let one = &mut sets[top];
            if !one.line.bounded {
                return;
            }
            let wider = one.width.saturating_mul(WIDER);
            e.block_sets.set(wider);
            e.blocks_left.set(false);
            self.whole(one, root, &theirs, &mine);
            one.width = wider;
            if !e.blocks_left.get() {
                return;
            }
        }
    }

    fn whole(&self, one: &mut Declaration, root: &Marking, theirs: &[Group], mine: &[Group]) {
        let mut fresh = Line::new(one.line.steps.clone(), one.position.clone(), one.line.label);
        self.s.read_alone(&mut fresh, root, mine);
        self.s.weigh(&mut fresh, root, theirs, mine);
        one.line = fresh;
    }

    /// Read the set that may be the best against more blocks, then whole, until it is and stays above every bound. The value
    /// of an attack read against few blocks is a bound: the defender may have better ones. `once`: until the best one is
    /// read against more blocks than any was, or whole.
    fn stands(
        &self,
        sets: &mut [Declaration],
        root: &Marking,
        theirs: &[Group],
        mine: &[Group],
        once: bool,
    ) {
        let e = &*self.e;
        let full = e.block_sets.get();
        let widest = |sets: &[Declaration]| sets.iter().map(|x| x.width).max().unwrap_or(full);
        let before = widest(sets);
        loop {
            // (no set at all: Python's `max` of nothing raises too)
            let top = first_max(0..sets.len(), |i| {
                (Choice::rank(&sets[*i].line), sets[*i].line.weighed)
            })
            .expect("combat_search.py:213: no legal attack declaration was read");
            let one = &mut sets[top];
            if one.line.weighed || once && one.width > before {
                return;
            }
            let wider = one.width.max(1).saturating_mul(WIDER);
            if !one.line.bounded || wider >= full {
                self.whole(one, root, theirs, mine);
                one.width = full;
                continue;
            }
            let mut fresh = Line::new(one.line.steps.clone(), one.position.clone(), one.line.label);
            // (`choose` puts `block_sets` back whatever stops this)
            e.block_sets.set(wider);
            self.s.read_alone(&mut fresh, root, &[]);
            e.block_sets.set(full);
            (one.line, one.width) = (fresh, wider);
        }
    }

    // -- my blocks

    fn block(&self, root: &Marking, holdings: Option<&Holdings>, sets: &mut Vec<Declaration>) {
        let e = &*self.e;
        let seat = e.seat(e.opponent);
        let moves = seat.able_blocks(&seat.blocks, root);
        let tricks = self.s.answers(e.opponent, root, holdings, &[BLOCKED]);
        let end = self.end.get();
        let mut on = Block {
            e,
            root,
            seat,
            tricks: &tricks,
            end,
            sets,
            ends: Map::default(),
            waiting: BinaryHeap::new(),
            worths: Map::default(),
            ready: true,
            at: Seeds::Begin,
            first: moves
                .iter()
                .filter(|t| !t.id.contains("#help"))
                .cloned()
                .collect(),
            parts: moves.iter().map(|t| (t.id, block_parts(t))).collect(),
            alone: Map::default(),
        };
        let mut grown = Grown::new(&e.net, root, &moves);
        let began = e.now();
        let turn = end.map_or(f64::INFINITY, |end| {
            began + (end - began) * (1.0 - FOLLOWED)
        });
        let mut more = true;
        while more || !on.waiting.is_empty() {
            if more && (on.waiting.is_empty() || on.ready || e.now() < turn) {
                more = grown.turn(e, &mut on);
                continue;
            }
            let (_, one) = on.waiting.pop().expect("a set waiting");
            self.follow(&mut on.sets[one], root, &tricks);
        }
    }

    /// What the block is worth once my next attack is read too, over what the attacker may hold.
    fn follow(&self, one: &mut Declaration, root: &Marking, tricks: &[Group]) {
        let e = &*self.e;
        let block = Event {
            side: e.player,
            what: "block".into(),
            label: one.line.label,
            steps: one.steps.clone(),
            answer: None,
        };
        let reading = |end: &Marking, start: &Marking, made: Option<Event>| {
            let (value, after, left, taken) = e.after(e.opponent, end, start, 2, &[]);
            let events = [block.clone()]
                .into_iter()
                .chain(made)
                .chain(after)
                .collect();
            Reading {
                value: -value + 0.0,
                events,
                bounded: left.any,
                unread: left.theirs,
                taken,
            }
        };
        let (end, start) = one.end.as_ref().expect("a combat that was fought");
        let base = reading(end, start, None);
        let least = base.value;
        // (an answer over the cap is not read here)
        let mut unread = base.unread || self.s.answers_left_out();
        let mut scenarios = vec![Scenario::new(1, None, 1.0, base.value, base)];
        for group in tricks {
            let found = group.at_worst(|answers| {
                let mut worst: Option<Reading> = None;
                for answer in answers {
                    let ways = e.ways(answer, &one.position);
                    unread |= ways.len() >= VARIANTS;
                    for (steps, child) in ways {
                        let (end, start) = e.fight(e.opponent, &child, root);
                        let found = reading(&end, &start, Some(made(e, answer, &steps)));
                        unread |= found.unread;
                        if worst.as_ref().is_none_or(|w| found.value < w.value) {
                            worst = Some(found);
                        }
                    }
                }
                worst.filter(|w| w.value < least).map(|w| (w, ()))
            });
            for (holds, worst, ()) in found {
                let label = Some(group.label);
                scenarios.push(Scenario::new(2, label, holds, worst.value, worst));
            }
        }
        one.line.unread = unread;
        ScenarioSearch::expected(&mut one.line, scenarios);
    }
}

pub fn made(e: &WinShare, answer: &Answer, steps: &[Step]) -> Event {
    let label = e.label(steps);
    Event {
        side: answer.side,
        what: "answer".into(),
        label: if label.is_empty() {
            answer.label
        } else {
            label
        },
        steps: steps.to_vec(),
        answer: Some(answer.clone()),
    }
}
