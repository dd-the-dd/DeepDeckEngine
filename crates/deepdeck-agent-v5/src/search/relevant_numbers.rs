//! Port of `relevant_numbers.py`: the numbers worth trying first for a move that chooses one (an X), read backward from what
//! it is for.

use crate::search::mover::Mover;
use crate::search::relevant::bills;
use crate::search::step::PLENTY;
use deepdeck_net::moves::{OPEN, template};
use deepdeck_net::pynum::first_min;
use deepdeck_net::{Expr, Live, Map, Marking, Op, Set, Sym, Transition, sym};
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What a move nobody chooses to make waits for.
#[derive(Clone, Copy, Debug)]
pub enum Condition {
    Guard(Sym, Op, Expr),
    /// As much asked for as there is (a discard of X cards, from a hand of fewer): (place asking, tokens it gives for one,
    /// place asked, what one takes there).
    Asks(Sym, f64, Sym, f64),
}

pub fn met(condition: &Condition, marking: &Marking) -> bool {
    match *condition {
        Condition::Asks(place, amount, source, taken) => {
            marking.at(place) * taken >= marking.at(source) * amount
        }
        Condition::Guard(place, Op::Ge, amount) => marking.at(place) >= amount.value(marking),
        Condition::Guard(place, Op::Le, amount) => marking.at(place) <= amount.value(marking),
    }
}

/// What a net does by itself when a place changes: the conditions of its moves nobody chooses to make (a death, a loss), and
/// of those that answer a request (cards to discard), by the places they read. A condition is its rank in `conditions`.
#[derive(Default)]
pub struct Watch {
    pub conditions: Vec<Condition>,
    pub by_place: Map<Sym, Vec<usize>>,
    seen: FxHashSet<(Sym, bool, usize, [u64; 2], Option<Sym>)>,
}

impl Watch {
    pub fn new(net: &Live) -> Self {
        let mut out = Self::default();
        for t in net.transitions.values() {
            if t.urgent {
                for (p, w) in t.inputs.iter().chain(&t.reads) {
                    out.guard(*p, Op::Ge, *w);
                }
                for g in &t.guards {
                    out.guard(g.place, g.op, g.rhs);
                }
            }
            if t.urgent
                || t.told("request").truthy()
                || t.is("discard")
                || t.is("draw")
                || t.is("trigger")
            {
                let fixed: Vec<(Sym, f64)> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| !p.starts_with("mana:"))
                    .map(|(p, w)| (*p, w.constant().unwrap_or(0.0)))
                    .collect();
                for (asked, each) in &fixed {
                    for (source, taken) in &fixed {
                        if asked != source
                            && *each > 0.0
                            && *taken > 0.0
                            && out.seen.insert((
                                *asked,
                                true,
                                0,
                                [each.to_bits(), taken.to_bits()],
                                Some(*source),
                            ))
                        {
                            out.by_place
                                .entry(*asked)
                                .or_default()
                                .push(out.conditions.len());
                            out.conditions
                                .push(Condition::Asks(*asked, *each, *source, *taken));
                        }
                    }
                }
            }
        }
        out
    }

    fn guard(&mut self, place: Sym, op: Op, amount: Expr) {
        if !self
            .seen
            .insert((place, op == Op::Ge, amount.id(), [0; 2], None))
        {
            return;
        }
        let places: Set<Sym> = std::iter::once(place).chain(amount.reads()).collect();
        for read in places {
            self.by_place
                .entry(read)
                .or_default()
                .push(self.conditions.len());
        }
        self.conditions.push(Condition::Guard(place, op, amount));
    }
}

/// The first number from `least` to `most` where `holds` is not what it is at `least`; None when it never changes (a condition
/// on amounts that grow evenly changes once).
fn changes(least: i64, most: i64, holds: impl Fn(i64) -> bool) -> Option<i64> {
    let first = holds(least);
    if holds(most) == first {
        return None;
    }
    let (mut low, mut high) = (least, most);
    while high - low > 1 {
        let middle = (low + high).div_euclid(2);
        if holds(middle) == first {
            low = middle
        } else {
            high = middle
        }
    }
    Some(high)
}

/// The letter a move names its number by, None for a choice with a maximum.
fn letter(t: &Transition) -> Option<char> {
    t.told(OPEN).text().chars().next()
}

/// The places a move writes, whatever its number names them after.
fn written(t: &Transition, n: i64) -> Set<Sym> {
    let named = |p: Sym| letter(t).map_or(p, |letter| template(&p, letter, n));
    t.outputs.iter().map(|(p, _)| named(*p)).collect()
}

/// A number kept because all the mana there is, less what it takes, is enough for some `bills`. Its payment may leave less (a
/// colour short): the number that does leave enough is then a smaller one, read once this one is paid.
#[derive(Clone, Debug)]
pub struct Doubt {
    pub moves: Rc<Map<i64, Arc<Transition>>>,
    pub number: i64,
    pub bills: Vec<Arc<Transition>>,
}

impl Doubt {
    /// The other moves to read: for each bill that `number` does not leave enough for, the last that does.
    pub fn settle(&self, mover: &Mover, marking: &Marking) -> Vec<Arc<Transition>> {
        let mut numbers: Vec<i64> = self.moves.keys().copied().collect();
        numbers.sort_unstable();
        mover.forget_sources(); // (other positions may have been read since)
        let pays = |n: usize, bill: &Transition| {
            let chosen = &self.moves[&numbers[n]];
            let mut current = marking.clone();
            for step in mover.best_payment(marking, chosen).0.unwrap_or_default() {
                current = mover
                    .net
                    .fire(&current, &mover.net.transitions.need(step.transition));
            }
            mover.can_pay_now(&done(mover, &current, chosen), bill)
        };
        let mut out: Map<i64, Arc<Transition>> = Map::default();
        for bill in &self.bills {
            // one by one, from the most the mana there is allows: a payment that taps a land making a lot may leave less for
            // a number than for the next
            let mut n = numbers
                .iter()
                .position(|n| *n == self.number)
                .expect("a number of the choice");
            while n > 0 && !pays(n, bill) {
                n -= 1;
            }
            if numbers[n] != self.number {
                out.insert(numbers[n], self.moves[&numbers[n]].clone());
            }
        }
        out.into_values().collect()
    }
}

/// The moves of a position in the order to read them: those that matter, then the others.
#[derive(Clone, Debug, Default)]
pub struct Order {
    pub first: Vec<Arc<Transition>>,
    pub later: Vec<Arc<Transition>>,
    /// By move of `first`, what its payment may show missing (`Doubt::settle`).
    pub doubts: Map<Sym, Doubt>,
}

/// The position once `chosen`, payable at `marking`, has done what it does, before anything follows.
fn done(mover: &Mover, marking: &Marking, chosen: &Transition) -> Marking {
    let net = &mover.net;
    let current = net.fire(marking, chosen);
    let resolved = net.waiting(&current).first().and_then(|place| {
        net.resolving(*place)
            .into_iter()
            .find(|t| net.enabled(&current, t))
    });
    match resolved {
        Some(t) => net.fire(&current, &t),
        None => current,
    }
}

/// Of the `moves` of one choice of a number, all payable at `marking`, the numbers that matter there. None is paid for: what it
/// changes does not depend on the sources tapped, and the mana left is the mana there is less its cost.
pub fn relevant(
    mover: &Mover,
    watch: &Watch,
    marking: &Marking,
    moves: &Rc<Map<i64, Arc<Transition>>>,
    taxes: &[i64],
) -> (Vec<i64>, Vec<Doubt>) {
    let mut numbers: Vec<i64> = moves.keys().copied().collect();
    numbers.sort_unstable();
    if numbers.len() < 3 {
        return (numbers, vec![]);
    }
    let (least, most) = (numbers[0], numbers[numbers.len() - 1]);
    let mut kept: Set<i64> = [least, most].into_iter().collect();
    let mut rich = marking.clone();
    mover.mana_places.iter().for_each(|p| rich.set(*p, PLENTY));
    let pool = sym!("mana:{}", mover.player);
    let read: RefCell<Map<i64, Rc<Marking>>> = RefCell::default();
    let after = |n: i64| -> Rc<Marking> {
        let n = first_min(numbers.iter().copied(), |x| ((x - n).abs(), *x)).unwrap_or(n);
        if let Some(known) = read.borrow().get(&n) {
            return known.clone();
        }
        let found = Rc::new(done(mover, &rich, &moves[&n]));
        read.borrow_mut().insert(n, found.clone());
        found
    };
    let (low, high) = (after(least), after(most));
    let places: Set<Sym> = low.iter().chain(high.iter()).map(|(p, _)| p).collect();
    let moved: Vec<Sym> = places
        .into_iter()
        .filter(|p| !mover.mana_places.contains(p) && low.at(*p) != high.at(*p))
        .collect();
    // a number that writes other places than the one before (a lock on one mana value), or the first that gives any
    let written: Vec<Set<Sym>> = numbers.iter().map(|n| written(&moves[n], *n)).collect();
    kept.extend(
        (1..numbers.len())
            .filter(|i| written[i - 1] != written[*i])
            .map(|i| numbers[i]),
    );
    for place in moved
        .iter()
        .copied()
        .filter(|p| low.at(*p) <= 0.0 || high.at(*p) <= 0.0)
    {
        kept.extend(changes(least, most, |x| after(x).at(place) > 0.0));
    }
    let conditions: Set<usize> = moved
        .iter()
        .filter_map(|p| watch.by_place.get(p))
        .flatten()
        .copied()
        .collect();
    for condition in conditions {
        kept.extend(changes(least, most, |x| {
            met(&watch.conditions[condition], &after(x))
        }));
    }
    // the mana there is once the move is paid for and done, whatever its colours
    let left = |n: i64| {
        let then = after(n);
        let mut there = (*then).clone();
        mover
            .mana_places
            .iter()
            .for_each(|p| there.set(*p, marking.at(*p)));
        marking.at(pool) + then.at(pool) - PLENTY + mover.mana_there(&there)
    };
    let known = |n: i64| {
        numbers
            .iter()
            .copied()
            .filter(|x| *x <= n)
            .max()
            .unwrap_or(least)
    };
    let mut doubts: Map<i64, Doubt> = Map::default();
    for bill in bills(mover, &low, taxes) {
        let due = bill
            .inputs
            .iter()
            .filter(|(p, _)| *p == pool)
            .fold(0.0, |sum, (_, w)| sum + w.value(&*low))
            + bill.generic.map_or(0.0, |(_, w)| w.value(&*low));
        let n = match changes(least, most, |x| left(x) >= due) {
            Some(n) => n - 1,
            None if left(most) >= due => most,
            None => least,
        };
        let n = known(n);
        kept.insert(n);
        if n > least {
            doubts
                .entry(n)
                .or_insert_with(|| Doubt {
                    moves: moves.clone(),
                    number: n,
                    bills: vec![],
                })
                .bills
                .push(bill);
        }
    }
    let mut kept: Vec<i64> = kept
        .into_iter()
        .flat_map(|n| [n, known(n)])
        .filter(|n| moves.contains_key(n))
        .collect();
    kept.sort_unstable();
    kept.dedup();
    (kept, doubts.into_values().collect())
}

/// (the choice a move belongs to, the number it chose), for a choice with no maximum.
pub fn number_of(t: &Transition) -> Option<(Sym, i64)> {
    let letter = letter(t)?;
    let n = t
        .told(if letter == 'n' { "chosen" } else { "x" })
        .num()
        .expect("the number a move chose") as i64;
    Some((template(&t.id, letter, n), n))
}

/// The moves of `pool` that matter at `marking`, each choice of a number by its relevant ones, and the others: the numbers in
/// between. No move is paid for yet: `Order.doubts` says what paying for one may change.
pub fn order(
    mover: &Mover,
    watch: &Watch,
    marking: &Marking,
    pool: &[Arc<Transition>],
    taxes: &[i64],
) -> Order {
    let mut families: Map<Sym, Map<i64, Arc<Transition>>> = Map::default();
    for t in pool {
        if let Some((name, n)) = number_of(t) {
            families.entry(name).or_default().insert(n, t.clone());
        }
    }
    if families.is_empty() {
        return Order {
            first: pool.to_vec(),
            ..Order::default()
        };
    }
    let mut later: Set<Sym> = Set::default();
    let mut more: Map<Sym, Vec<Arc<Transition>>> = Map::default();
    let mut doubts: Map<Sym, Doubt> = Map::default();
    mover.forget_sources();
    let mut rich = marking.clone();
    mover.mana_places.iter().for_each(|p| rich.set(*p, PLENTY));
    for moves in families.values() {
        // (more of a number costs more: those below one that is paid for are; `bisect_left`, probe for probe)
        // One that no mana would allow (0, with a permanent that counters the spells of mana value 0) says nothing of the others
        let mut numbers: Vec<i64> = moves
            .iter()
            .filter(|(_, t)| mover.net.enabled(&rich, t))
            .map(|(n, _)| *n)
            .collect();
        if numbers.is_empty() {
            continue;
        }
        numbers.sort_unstable();
        let (mut low, mut high) = (0, numbers.len());
        while low < high {
            let middle = (low + high) / 2;
            if mover.can_pay(marking, &moves[&numbers[middle]]) {
                low = middle + 1
            } else {
                high = middle
            }
        }
        let mut paid: Map<i64, Arc<Transition>> = numbers[..low]
            .iter()
            .map(|n| (*n, moves[n].clone()))
            .collect();
        if low == numbers.len() {
            let most = &moves[&numbers[low - 1]];
            let larger = mover.larger(marking, most);
            paid.extend(
                larger
                    .iter()
                    .map(|t| (number_of(t).expect("a number").1, t.clone())),
            );
            more.insert(most.id, larger);
        }
        let paid = Rc::new(paid);
        let (kept, unsure) = relevant(mover, watch, marking, &paid, taxes);
        // (`{**moves, **paid}`: a number of both is the one paid for)
        let every = moves
            .iter()
            .map(|(n, t)| (n, paid.get(n).unwrap_or(t)))
            .chain(&*paid);
        later.extend(every.filter(|(n, _)| !kept.contains(n)).map(|(_, t)| t.id));
        doubts.extend(unsure.into_iter().map(|d| (paid[&d.number].id, d)));
    }
    let every = pool
        .iter()
        .flat_map(|t| std::iter::once(t).chain(more.get(&t.id).into_iter().flatten()));
    let (later, first) = every.cloned().partition(|t| later.contains(&t.id));
    Order {
        first,
        later,
        doubts,
    }
}

// Not used by v5, not ported: split
