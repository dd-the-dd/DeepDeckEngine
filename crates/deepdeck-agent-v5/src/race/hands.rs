//! The hands a side may hold, as nobody but its player knows them: which there are, and what becomes of each when a card is drawn,
//! seen, given up or played. The positions are the same for all of them (`search::table`); only their odds change.
//!
//! Two cards are of one cell when nothing read tells one from the other: no move needs one of them from a hand or looks for it in
//! a library, and they do the same where everybody sees them. A hand is so many cards of each cell, and those its player knows
//! on top of the library. All the orders of the cards nobody has shown are as likely, so what a hand becomes follows from what is
//! left of the list: exact, nothing is drawn at random.

use super::search::table::{Cards, Change, Top};
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// The hands of one side told apart, at most.
const MOST: usize = 200_000;
/// More hands than this after a card looked at or drawn: they are not followed.
const CROWD: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Class {
    /// By cell, the cards held.
    pub hand: Box<[u8]>,
    /// The cells known on top, from the top down.
    pub top: Vec<u8>,
}

/// What happens to the hidden cards of one side.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// Only for the hands that can do all of `also` and none of `not`.
    Do {
        change: Change,
        also: Vec<Change>,
        not: Vec<Change>,
    },
    Draw,
    /// The next card is looked at; the cards looked at are put in one order, when they are to be ordered after.
    Look(bool),
    /// The next card of the library is of this cell, and all see it.
    Mill(u8),
    /// A card of this cell leaves the hand: seen by all, or back into the library.
    Lose(u8, bool),
    /// Put on top of the library.
    Put(u8),
    /// The cards on top in this order.
    Order(Vec<u8>),
}

/// By pair of hands, before and after, the odds that the one becomes the other.
#[derive(Debug, Default)]
pub struct Moved {
    pub from: Vec<u32>,
    pub to: Vec<u32>,
    pub by: Vec<f64>,
}
/// Where one of the events leads: the hands there may be then, and what is left of the list. No `by`: every hand stays itself.
#[derive(Clone, Debug)]
pub struct Went {
    pub event: usize,
    pub set: u32,
    pub pool: u32,
    pub by: Option<Rc<Moved>>,
}
/// The hands, what is left of the list, the events.
type Asked = (u32, u32, Vec<Event>, bool);

#[derive(Default)]
pub struct Hands {
    /// By rank in the list, its cell; by cell, the first rank, the kind it is of where all see it, and whether it has several names.
    of: Vec<u8>,
    pub stands: Vec<u8>,
    pub kinds: Vec<u8>,
    many: Vec<bool>,
    depth: usize,
    classes: Vec<Class>,
    numbers: FxHashMap<Class, u32>,
    sets: Vec<Rc<[u32]>>,
    set_numbers: FxHashMap<Rc<[u32]>, u32>,
    pools: Vec<Rc<[i64]>>,
    pool_numbers: FxHashMap<Rc<[i64]>, u32>,
    went: FxHashMap<Asked, Rc<Vec<Went>>>,
    /// By class, room for its rank in a set (`after`).
    ranks: Vec<u32>,
    /// By rank, whether some move needs this very card.
    pub matters: Vec<bool>,
    /// One was found since the cells were made: they have to be made again.
    pub more: bool,
    /// Hands were not followed since this was last looked at, there were too many.
    pub crowd: bool,
}

fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}
/// Every way to hold `n` cards of a list, by its copies, and its odds.
pub fn holdings(copies: &[i64], n: i64) -> Vec<(Vec<i64>, f64)> {
    let mut all = vec![(vec![], n, 1.0 / ways(copies.iter().sum(), n))];
    let mut after: i64 = copies.iter().sum();
    for copies in copies {
        after -= copies;
        let mut next = vec![];
        for (hand, left, p) in all {
            for k in (left - after).max(0)..=left.min(*copies) {
                let hand: Vec<i64> = [&hand[..], &[k]].concat();
                next.push((hand, left - k, p * ways(*copies, k)));
            }
        }
        all = next;
    }
    all.into_iter().map(|(hand, _, p)| (hand, p)).collect()
}
fn number<T: Clone + Eq + std::hash::Hash>(
    all: &mut Vec<T>,
    known: &mut FxHashMap<T, u32>,
    one: T,
) -> u32 {
    if let Some(id) = known.get(&one) {
        return *id;
    }
    all.push(one.clone());
    known.insert(one, all.len() as u32 - 1);
    all.len() as u32 - 1
}

impl Hands {
    /// `kinds`: by rank, what stands for the card where all see it. The cards that matter are kept from one making to the next.
    pub fn new(kinds: &[u8], matters: Vec<bool>, depth: usize, apart: bool) -> Self {
        let mut out = Self {
            of: vec![0; kinds.len()],
            depth,
            ..Self::default()
        };
        for k in 0..kinds.len() {
            let alone = |k: usize| apart || matters.get(k).copied().unwrap_or(false);
            let same = (0..k).find(|j| !alone(k) && !alone(*j) && kinds[*j] == kinds[k]);
            match same {
                Some(j) => {
                    out.of[k] = out.of[j];
                    out.many[usize::from(out.of[j])] = true;
                }
                None => {
                    out.of[k] = out.stands.len() as u8;
                    out.stands.push(k as u8);
                    out.kinds.push(kinds[k]);
                    out.many.push(false);
                }
            }
        }
        out.matters = matters;
        out.matters.resize(kinds.len(), false);
        out
    }
    pub fn cells(&self) -> usize {
        self.stands.len()
    }
    pub fn cell(&self, rank: usize) -> usize {
        usize::from(self.of[rank])
    }
    pub fn class(&self, id: u32) -> &Class {
        &self.classes[id as usize]
    }
    pub fn set(&self, id: u32) -> Rc<[u32]> {
        self.sets[id as usize].clone()
    }
    pub fn pool(&self, id: u32) -> &[i64] {
        &self.pools[id as usize]
    }
    fn class_of(&mut self, class: Class) -> u32 {
        number(&mut self.classes, &mut self.numbers, class)
    }
    fn set_of(&mut self, set: Vec<u32>) -> u32 {
        number(&mut self.sets, &mut self.set_numbers, set.into())
    }
    fn pool_of(&mut self, pool: Vec<i64>) -> u32 {
        number(&mut self.pools, &mut self.pool_numbers, pool.into())
    }
    fn by_cell(&self, cards: &[i64]) -> Vec<i64> {
        let mut out = vec![0; self.cells()];
        cards
            .iter()
            .enumerate()
            .for_each(|(k, n)| out[self.cell(k)] += n);
        out
    }

    /// All the hands of `n` cards more than those of `held`, out of `all` the cards nobody has shown; and so many cards known on top,
    /// or these ones: which hands, what is left of the list, their odds. None: too many.
    pub fn deal(
        &mut self,
        all: &[i64],
        held: &[i64],
        n: i64,
        top: Result<&[u8], usize>,
    ) -> Option<(u32, u32, Vec<f64>)> {
        let (pool, base) = (self.by_cell(all), self.by_cell(held));
        let fixed: Vec<u8> = top.map_or(vec![], |top| {
            top.iter().map(|k| self.of[usize::from(*k)]).collect()
        });
        let mut free: Vec<i64> = pool.iter().zip(&base).map(|(a, b)| a - b).collect();
        fixed.iter().for_each(|c| free[usize::from(*c)] -= 1);
        let whole = ways(free.iter().sum(), n);
        let mut made: Vec<(Vec<u8>, i64, f64)> = vec![(vec![], n, 1.0)];
        for (c, copies) in free.iter().enumerate() {
            let last = c + 1 == free.len();
            let mut next = vec![];
            for (hand, left, p) in made {
                for k in if last { left } else { 0 }..=left.min(*copies) {
                    let mut hand = hand.clone();
                    hand.push((base[c] + k) as u8);
                    next.push((hand, left - k, p * ways(*copies, k)));
                }
            }
            made = next;
            if made.len() > MOST {
                return None;
            }
        }
        let mut found: Vec<(Class, f64)> = made
            .into_iter()
            .map(|(hand, _, p)| {
                (
                    Class {
                        hand: hand.into(),
                        top: fixed.clone(),
                    },
                    p / whole,
                )
            })
            .collect();
        for _ in 0..top.err().unwrap_or(0) {
            let mut seen = vec![];
            for (class, p) in &found {
                let mut tells = |class: &Class, q: f64| seen.push((class.clone(), p * q));
                let look = Event::Look(false);
                self.goes(class, &pool, &pool, &look, &mut class.clone(), &mut tells);
            }
            found = seen;
            if found.len() > MOST {
                return None;
            }
        }
        let mut all: Vec<(u32, f64)> = found
            .into_iter()
            .map(|(c, p)| (self.class_of(c), p))
            .collect();
        all.sort_unstable_by_key(|c| c.0);
        let set = self.set_of(all.iter().map(|c| c.0).collect());
        Some((
            set,
            self.pool_of(pool),
            all.into_iter().map(|c| c.1).collect(),
        ))
    }

    /// The very cards this names have to be told apart.
    fn tells(&mut self, change: &Change) {
        let top = match change.top {
            Top::On(k) | Top::Only(k) => Some(k),
            _ => None,
        };
        let all = [&change.needs, &change.looks, &change.hand, &change.library];
        for k in all.into_iter().flatten().map(|c| c.0).chain(top) {
            let k = usize::from(k);
            if self.many[self.cell(k)] {
                self.matters[k] = true;
                self.more = true;
            }
        }
    }
    fn can(&self, class: &Class, pool: &[i64], change: &Change) -> bool {
        let holds = |all: &Cards, there: &dyn Fn(usize) -> i64| {
            all.iter()
                .all(|(k, n)| there(self.cell(usize::from(*k))) >= i64::from(*n))
        };
        holds(&change.needs, &|c| i64::from(class.hand[c]))
            && holds(&change.looks, &|c| pool[c] - i64::from(class.hand[c]))
    }
    /// The cards of the library its player does not know the place of, by cell.
    fn left<'c>(&self, class: &'c Class, pool: &'c [i64]) -> impl Iterator<Item = i64> + 'c {
        let all = pool.iter().zip(&class.hand).enumerate();
        all.map(|(c, (n, h))| {
            let known = class.top.iter().filter(|t| usize::from(**t) == c).count();
            n - i64::from(*h) - known as i64
        })
    }
    /// Whether this can happen to the hand, and only asks something of it.
    fn asks(&self, class: &Class, pool: &[i64], event: &Event) -> (bool, bool) {
        let Event::Do { change, also, not } = event else {
            return (true, false);
        };
        let can = |c: &Change| self.can(class, pool, c);
        let does = can(change) && also.iter().all(can) && !not.iter().any(can);
        let bare = change.hand.is_empty() && change.library.is_empty() && change.top == Top::Same;
        (does, bare)
    }
    /// What this hand becomes when that can happen to it, and the odds of each, told one after the other with the hand it becomes
    /// (`out`, which is its own again after); `then`: what is left of the list after it.
    fn goes(
        &self,
        class: &Class,
        pool: &[i64],
        then: &[i64],
        event: &Event,
        out: &mut Class,
        tells: &mut dyn FnMut(&Class, f64),
    ) {
        out.hand.copy_from_slice(&class.hand);
        out.top.clone_from(&class.top);
        match event {
            Event::Do { change, .. } => {
                match change.top {
                    Top::Same => {}
                    Top::On(k) => {
                        out.top.insert(0, self.of[usize::from(k)]);
                        out.top.truncate(self.depth);
                    }
                    Top::Only(k) => out.top = vec![self.of[usize::from(k)]],
                    Top::Gone => out.top.clear(),
                }
                for (k, n) in &change.hand {
                    let held = &mut out.hand[usize::from(self.of[usize::from(*k)])];
                    let now = i64::from(*held) + i64::from(*n);
                    if now < 0 {
                        return;
                    }
                    *held = now as u8;
                }
                let on_top = |c: usize| out.top.iter().filter(|t| usize::from(**t) == c).count();
                let mut short = then.iter().zip(&out.hand).enumerate();
                if !short.any(|(c, (n, h))| *n < i64::from(*h) + on_top(c) as i64) {
                    tells(out, 1.0);
                }
            }
            Event::Draw if !class.top.is_empty() => {
                let card = out.top.remove(0);
                out.hand[usize::from(card)] += 1;
                tells(out, 1.0);
            }
            Event::Draw => {
                let all: i64 = self.left(class, pool).sum();
                for (c, n) in self.left(class, pool).enumerate().filter(|c| c.1 > 0) {
                    out.hand[c] += 1;
                    tells(out, n as f64 / all as f64);
                    out.hand[c] -= 1;
                }
            }
            Event::Look(sorts) => {
                let all: i64 = self.left(class, pool).sum();
                for (c, n) in self.left(class, pool).enumerate().filter(|c| c.1 > 0) {
                    out.top.clone_from(&class.top);
                    out.top.push(c as u8);
                    if *sorts {
                        out.top.sort_unstable();
                    }
                    tells(out, n as f64 / all as f64);
                }
            }
            Event::Mill(cell) => match class.top.first() {
                Some(top) if top == cell => {
                    out.top.remove(0);
                    tells(out, 1.0);
                }
                Some(_) => {}
                None => {
                    let all: i64 = self.left(class, pool).sum();
                    let left = self.left(class, pool).nth(usize::from(*cell)).unwrap_or(0);
                    if left > 0 {
                        tells(out, left as f64 / all as f64);
                    }
                }
            },
            Event::Lose(cell, _) | Event::Put(cell) => {
                let held = &mut out.hand[usize::from(*cell)];
                if *held == 0 {
                    return;
                }
                *held -= 1;
                if matches!(event, Event::Put(_)) {
                    out.top.insert(0, *cell);
                    out.top.truncate(self.depth);
                }
                tells(out, 1.0);
            }
            Event::Order(way) => {
                let of = |way: &[u8]| -> Vec<u8> {
                    way.iter()
                        .filter_map(|d| class.top.get(usize::from(*d)).copied())
                        .collect()
                };
                out.top = of(way);
                // (cards of one cell in another order: the first way stands for all)
                let mut before = orders(way.len()).into_iter().take_while(|w| w != way);
                if !before.any(|w| of(&w) == out.top) {
                    tells(out, 1.0);
                }
            }
        }
    }
    /// What is left of the list then.
    fn then(&self, pool: &[i64], event: &Event) -> Vec<i64> {
        let mut out = pool.to_vec();
        match event {
            Event::Mill(c) | Event::Lose(c, true) => out[usize::from(*c)] -= 1,
            Event::Do { change, .. } => {
                for (k, n) in change.hand.iter().chain(&change.library) {
                    out[self.cell(usize::from(*k))] += i64::from(*n);
                }
            }
            _ => {}
        }
        out
    }

    /// Where these events lead, for who does not see which of them it was: the hands after it are those after any of them.
    /// `split`: the hand is known to all, and each it becomes is told apart.
    pub fn after(&mut self, set: u32, pool: u32, events: Vec<Event>, split: bool) -> Rc<Vec<Went>> {
        for event in &events {
            if let Event::Do { change, also, not } = event {
                for change in [change].into_iter().chain(also).chain(not) {
                    self.tells(change);
                }
            }
        }
        let asked = (set, pool, events, split);
        if let Some(known) = self.went.get(&asked) {
            return known.clone();
        }
        let (from, left) = (self.set(set), self.pools[pool as usize].clone());
        let most = CROWD.max(from.len());
        // (all the ways, one after the other, and where those of each event begin)
        let mut found: Vec<(u32, u32, f64)> = vec![];
        let mut firsts = vec![];
        let mut out = Class {
            hand: vec![0; self.cells()].into(),
            top: vec![],
        };
        let mut then = None;
        for event in &asked.2 {
            firsts.push(found.len());
            let after = self.then(&left, event);
            // (too many to follow: known before they are made)
            if matches!(event, Event::Draw | Event::Look(_)) {
                let size = |id: &u32| {
                    let class = &self.classes[*id as usize];
                    match event {
                        Event::Draw if !class.top.is_empty() => 1,
                        _ => self.left(class, &left).filter(|n| *n > 0).count(),
                    }
                };
                self.crowd |= found.len() + from.iter().map(size).sum::<usize>() > most;
            }
            for (i, id) in from.iter().enumerate() {
                if self.crowd || found.len() > most {
                    self.crowd = true;
                    return Rc::default();
                }
                let class = &self.classes[*id as usize];
                match self.asks(class, &left, event) {
                    (false, _) => continue,
                    (true, true) => found.push((i as u32, *id, 1.0)),
                    _ => {
                        let mut new = vec![];
                        let mut tells = |class: &Class, p: f64| {
                            let id = self.numbers.get(class).copied();
                            found.push((i as u32, id.unwrap_or(u32::MAX), p));
                            if id.is_none() {
                                new.push((found.len() - 1, class.clone()));
                            }
                        };
                        self.goes(class, &left, &after, event, &mut out, &mut tells);
                        for (at, class) in new {
                            found[at].1 = self.class_of(class);
                        }
                    }
                }
            }
            then.get_or_insert(after);
        }
        if found.len() > most {
            self.crowd = true;
            return Rc::default();
        }
        firsts.push(found.len());
        let then = self.pool_of(then.unwrap_or_else(|| left.to_vec()));
        // (by class, its rank among those there may be then)
        self.ranks.resize(self.classes.len(), u32::MAX);
        let mut to: Vec<u32> = vec![];
        for (_, class, _) in &found {
            let rank = &mut self.ranks[*class as usize];
            if *rank == u32::MAX {
                *rank = 0;
                to.push(*class);
            }
        }
        to.sort_unstable();
        let parts: Vec<Vec<u32>> = if split {
            to.into_iter().map(|c| vec![c]).collect()
        } else {
            vec![to]
        };
        let mut out = vec![];
        for part in parts.iter().filter(|part| !part.is_empty()) {
            for (rank, class) in part.iter().enumerate() {
                self.ranks[*class as usize] = rank as u32;
            }
            let next = self.set_of(part.clone());
            for event in 0..asked.2.len() {
                let of = &found[firsts[event]..firsts[event + 1]];
                let mut by = Moved::default();
                for (i, class, p) in of {
                    // (each hand it becomes is told apart: one of them at a time)
                    if !split || *class == part[0] {
                        by.from.push(*i);
                        by.to.push(self.ranks[*class as usize]);
                        by.by.push(*p);
                    }
                }
                if by.from.is_empty() {
                    continue;
                }
                let same = next == set
                    && by.from == by.to
                    && by.from.len() == part.len()
                    && by.by.iter().all(|p| *p == 1.0);
                out.push(Went {
                    event,
                    set: next,
                    pool: then,
                    by: (!same).then(|| Rc::new(by)),
                });
            }
        }
        let gone = parts.iter().flatten();
        gone.for_each(|class| self.ranks[*class as usize] = u32::MAX);
        let out = Rc::new(out);
        self.went.insert(asked, out.clone());
        out
    }
}

/// The orders of so many cards.
pub fn orders(n: usize) -> Vec<Vec<u8>> {
    let mut out = vec![vec![]];
    for k in 0..n as u8 {
        let longer = out.iter().flat_map(|way: &Vec<u8>| {
            (0..=way.len()).map(|at| {
                let mut way = way.clone();
                way.insert(at, k);
                way
            })
        });
        out = longer.collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_counterspell_is_there_for_the_hands_that_can_pay_it() {
        // ten cards not seen, three in hand: one Force, two other blue cards, seven that are not. Of the 120 hands, 36 hold the
        // Force and 15 of these another blue card; a second Force pays for the first
        let pays = |all: &[i64]| {
            let mut hands = Hands::new(&[0, 1, 2], vec![true; 3], 0, false);
            let (set, pool, odds) = hands.deal(all, &[0; 3], 3, Err(0)).expect("few hands");
            let with = |needs: Cards| Change {
                needs,
                ..Change::default()
            };
            let [itself, other] = [with(vec![(0, 2)]), with(vec![(0, 1), (1, 1)])];
            let holds = |change: Change, not| Event::Do {
                change,
                also: vec![],
                not,
            };
            let mut sum = 0.0;
            for event in [holds(other.clone(), vec![]), holds(itself, vec![other])] {
                for went in hands.after(set, pool, vec![event], false).iter() {
                    let by = went.by.as_ref().expect("not for all the hands");
                    sum += by.from.iter().map(|i| odds[*i as usize]).sum::<f64>();
                }
            }
            120.0 * sum
        };
        assert!((pays(&[1, 2, 7]) - 15.0).abs() < 1e-9);
        assert!((pays(&[2, 0, 8]) - 8.0).abs() < 1e-9);
    }

    #[test]
    fn a_milled_card_changes_the_odds_of_a_hand_as_counted_by_hand() {
        // two Forces among six cards, two in hand; one Force is milled: one is left among five
        let mut hands = Hands::new(&[0, 1], vec![true, false], 0, false);
        let (set, pool, odds) = hands.deal(&[2, 4], &[0, 0], 2, Err(0)).expect("few hands");
        let went = hands.after(set, pool, vec![Event::Mill(0)], false);
        let by = went[0].by.clone().expect("odds");
        let mut now = [0.0; 3];
        for ((i, j), p) in by.from.iter().zip(&by.to).zip(&by.by) {
            let held = hands.class(hands.set(went[0].set)[*j as usize]).hand[0];
            now[usize::from(held)] += p * odds[*i as usize];
        }
        let all: f64 = now.iter().sum();
        assert!(
            (all - 1.0 / 3.0).abs() < 1e-12 && (now[1] / all - 2.0 / 5.0).abs() < 1e-12,
            "{now:?}"
        );
        assert_eq!(hands.pool(went[0].pool), [1, 4]);
    }
}
