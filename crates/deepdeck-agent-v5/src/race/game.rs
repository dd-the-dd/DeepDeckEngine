//! V(E, P, Q) on the net: the part of the game opened so far, solved for two plans, neither of which sees the other's hand.
//!
//! P and Q are a few classes of hands each, with their exact odds: which card that stops something is held, if any, and one hand
//! that stands for each class (the cards its odds make the most of). My real hand stands for its own class. Every position holds
//! both hands; what a side cannot see is left out of what it can tell apart (`view`), so its plan is the same for all of them.
//! What each believes after a move follows from the plans (`plans::solve`).
//!
//! Every card drawn is a chance branch at its own weight. What is opened next is the way the two plans and chance lead to the most,
//! in proportion and never at random; at the root the two best moves and then the others, by turns. A position not opened yet has
//! the estimate of the routes when it is finished; if not, that of the last finished position before it (`lent`): nothing
//! unfinished is ever read.
//!
//! Told apart: what is proven (the first pass, `search::Proven`) and what is only estimated, which this whole file is.

use super::plans::{Solved, Spot, solve};
use super::read::Reader;
use super::search::{Finished, Kind, Proven, Search};
use deepdeck_net::{Ir, Live, Marking, Sym, ir, sym};
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// The classes of hands kept for each side, at most.
const CLASSES: usize = 3;
/// How much of what is opened follows no plan, so that a move is not left unread because it looked bad once.
const APART: f64 = 0.25;
const QUICK: usize = 60;
const LAST: usize = 400;

struct Place {
    /// Kept until it is opened.
    at: Option<Marking>,
    round: u8,
    spot: Spot,
    names: Vec<Sym>,
    /// Its value while it is not opened, and whether that is another position's.
    value: f64,
    lent: bool,
    stuck: bool,
    /// Nothing under it is left to open.
    done: bool,
    /// The times each branch was gone down.
    gone: Vec<u32>,
}

pub struct Game<'a> {
    net: Rc<Live>,
    reader: &'a Reader,
    moves: Search<'a>,
    rounds: u8,
    places: Vec<Place>,
    known: FxHashMap<u64, u32>,
    sets: FxHashMap<u64, u32>,
    /// By set, its plan when it was last solved.
    plan: Vec<Vec<f64>>,
    solved: Option<Solved>,
    /// The classes of each side: their odds, and the hand that stands for each.
    pub classes: [Vec<(f64, Vec<Sym>)>; 2],
    /// Which of mine is the real one.
    real: usize,
    pub opened: usize,
    pub valued: usize,
    pub merged: usize,
    pub cut: usize,
}

/// `n` cards that stand for all the hands of these: each as many times as its share of them.
fn standing(pool: &[(Sym, i64)], n: usize) -> Vec<Sym> {
    let all: i64 = pool.iter().map(|(_, k)| k).sum();
    let mut parts: Vec<(f64, i64, Sym)> = vec![];
    let mut out = vec![];
    for (card, k) in pool.iter().filter(|(_, k)| *k > 0) {
        let share = (n as i64 * k) as f64 / all.max(1) as f64;
        let whole = share.floor() as i64;
        out.extend((0..whole).map(|_| *card));
        if whole < *k {
            parts.push((share.fract(), *k, *card));
        }
    }
    parts.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    let missing = n.saturating_sub(out.len());
    out.extend(parts.iter().take(missing).map(|p| p.2));
    out.sort_unstable();
    out
}

/// The classes of a hand of `n` cards out of these: none of `stops`, or the first of them it holds.
fn classes(pool: &[(Sym, i64)], n: usize, stops: &[Sym]) -> Vec<(f64, Vec<Sym>)> {
    let size: i64 = pool.iter().map(|(_, k)| k).sum();
    let n = n.min(size as usize);
    // (the likeliest ones; the others count as any card)
    let mut stops: Vec<(Sym, i64)> = pool
        .iter()
        .filter(|(c, _)| stops.contains(c))
        .copied()
        .collect();
    stops.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    stops.truncate(CLASSES - 1);
    let miss = |copies: i64| {
        (0..n as i64).fold(1.0, |all, i| {
            all * (size - copies - i).max(0) as f64 / (size - i) as f64
        })
    };
    let mut out = vec![];
    let rest: Vec<(Sym, i64)> = pool
        .iter()
        .filter(|(c, _)| !stops.iter().any(|(s, _)| s == c))
        .copied()
        .collect();
    let (mut before, mut copies) = (1.0, 0);
    for (card, k) in &stops {
        copies += k;
        let now = miss(copies);
        let mut hand = standing(&rest, n.saturating_sub(1));
        hand.push(*card);
        if n > 0 {
            out.push((before - now, hand));
        }
        before = now;
    }
    out.push((before, standing(&rest, n)));
    out.retain(|(p, hand)| *p > 1e-9 && hand.len() == n);
    let all: f64 = out.iter().map(|c| c.0).sum();
    out.iter_mut().for_each(|c| c.0 /= all);
    out
}

fn named(m: &Marking, zone: &str, q: Sym) -> Vec<(Sym, i64)> {
    let prefix = format!("{zone}:{q}:");
    let mut out: Vec<(Sym, i64)> = m
        .iter()
        .filter(|(_, n)| *n >= 1.0)
        .filter_map(|(p, n)| Some((Sym::new(p.as_str().strip_prefix(&prefix)?), n as i64)))
        .collect();
    out.sort_unstable();
    out
}

/// The position with this hand for `q`, the cards it no longer holds back in its library.
fn holding(m: &Marking, q: Sym, hand: &[Sym]) -> Marking {
    let mut out = m.clone();
    for (card, n) in named(m, "hand", q) {
        out.add(sym!("hand:{q}:{card}"), -(n as f64));
        out.add(sym!("lib:{q}:{card}"), n as f64);
    }
    for card in hand {
        out.add(sym!("hand:{q}:{card}"), 1.0);
        out.add(sym!("lib:{q}:{card}"), -1.0);
    }
    out.compact()
}

/// All that `s` can tell of a position: everything but the names in the other side's hand and library.
fn view(m: &Marking, other: Sym, round: u8, names: &[Sym]) -> u64 {
    let hidden = ["hand", "lib", "top"].map(|zone| format!("{zone}:{other}:"));
    let mut seen: Vec<(Sym, u64)> = m
        .iter()
        .filter(|(p, n)| *n != 0.0 && !hidden.iter().any(|h| p.starts_with(h)))
        .map(|(p, n)| (p, n.to_bits()))
        .collect();
    seen.sort_unstable();
    let mut hasher = FxHasher::default();
    (seen, round, names).hash(&mut hasher);
    hasher.finish()
}

impl<'a> Game<'a> {
    /// `root`: my decision, my library named. `alone`: a single class for me, my real hand, as if the other side saw it.
    pub fn new(net: Rc<Live>, reader: &'a Reader, root: &Marking, rounds: u8, alone: bool) -> Self {
        let players = [reader.player(0), reader.player(1)];
        let moves = Search::new(
            net.clone(),
            reader,
            &reader.asked(root),
            rounds,
            None,
            Proven::default(),
        );
        let start = moves.start().expect("not opened yet");
        let made = [0, 1].map(|s| {
            let q = players[s];
            let held = named(&start, "hand", q);
            let mut pool = named(&start, "lib", q);
            let mut n = start.at(sym!("hand:{q}")) as i64;
            if s == 0 {
                // (as they see it: any of my unseen cards)
                for (card, k) in &held {
                    match pool.iter_mut().find(|(c, _)| c == card) {
                        Some(known) => known.1 += k,
                        None => pool.push((*card, *k)),
                    }
                }
                pool.sort_unstable();
            } else {
                n -= held.iter().map(|(_, k)| k).sum::<i64>();
            }
            let mut all = classes(&pool, n.max(0) as usize, &reader.stoppers(&start, s));
            if s == 1 {
                // (what they are known to hold is in every class)
                let sure = held.iter().flat_map(|(c, k)| (0..*k).map(|_| *c));
                let sure: Vec<Sym> = sure.collect();
                all.iter_mut().for_each(|(_, hand)| hand.extend(&sure));
            }
            all
        });
        let [mut mine, theirs] = made;
        let hand: Vec<Sym> = named(&start, "hand", players[0])
            .into_iter()
            .flat_map(|(c, k)| (0..k).map(move |_| c))
            .collect();
        let stops: Vec<Option<Sym>> = mine
            .iter()
            .map(|(_, h)| h.last().copied().filter(|_| h.len() == hand.len()))
            .collect();
        // (the class of my hand: the first stopper it holds, in the order of the classes; the last class has none)
        let last = mine.len().saturating_sub(1);
        let real = (0..last)
            .find(|i| stops[*i].is_some_and(|c| hand.contains(&c)))
            .unwrap_or(last);
        match mine.get_mut(real) {
            Some(class) => class.1 = hand,
            None => mine.push((1.0, hand)),
        }
        let real = if alone {
            mine = vec![(1.0, mine[real].1.clone())];
            0
        } else {
            real
        };
        let mut out = Self {
            net,
            reader,
            moves,
            rounds,
            places: vec![],
            known: FxHashMap::default(),
            sets: FxHashMap::default(),
            plan: vec![],
            solved: None,
            classes: [mine, theirs],
            real,
            opened: 0,
            valued: 0,
            merged: 0,
            cut: 0,
        };
        out.places.push(Place {
            at: None,
            round: 0,
            spot: Spot::Chance(vec![]),
            names: vec![],
            value: 0.0,
            lent: true,
            stuck: false,
            done: false,
            gone: vec![],
        });
        let mut branches = vec![];
        for (p, mine) in out.classes[0].clone() {
            for (q, theirs) in out.classes[1].clone() {
                let at = holding(&holding(&start, players[0], &mine), players[1], &theirs);
                branches.push((p * q, out.put(at, 0, 0.0)));
            }
        }
        out.places[0].gone = vec![0; branches.len()];
        out.places[0].spot = Spot::Chance(branches);
        out
    }

    fn put(&mut self, at: Marking, round: u8, lent: f64) -> u32 {
        let mut hasher = FxHasher::default();
        deepdeck_net::marking_key(&at).hash(&mut hasher);
        round.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(found) = self.known.get(&key) {
            self.merged += 1;
            return *found;
        }
        let id = self.places.len() as u32;
        let mut place = Place {
            round,
            spot: Spot::End(0.0),
            names: vec![],
            value: lent,
            lent: true,
            stuck: false,
            done: false,
            gone: vec![],
            at: None,
        };
        if let Some(value) = self.moves.result(&at) {
            (place.value, place.lent, place.done) = (value, false, true);
        } else {
            if let Ok(done) = Finished::of(&self.net, &at) {
                self.valued += 1;
                if let Some(value) = self.reader.hidden_value(&done) {
                    (place.value, place.lent) = (value, false);
                }
                let last = round + 1 == self.rounds;
                let over = || {
                    self.moves
                        .active(&at)
                        .is_some_and(|(_, step)| step == "cleanup")
                };
                place.done = round >= self.rounds || last && over();
            }
            place.at = (!place.done).then_some(at);
        }
        self.places.push(place);
        self.known.insert(key, id);
        id
    }

    fn open(&mut self, id: u32) {
        let place = &mut self.places[id as usize];
        let (round, lent) = (place.round, place.value);
        let Some(at) = place.at.take() else {
            place.done = true;
            return;
        };
        self.opened += 1;
        let Ok((kind, mut made)) = self.moves.next(&at, (true, None)) else {
            let place = &mut self.places[id as usize];
            (place.stuck, place.done) = (true, true);
            return;
        };
        let side = match kind {
            Kind::Mine => Some(0u8),
            Kind::Theirs => Some(1),
            _ => None,
        };
        if side.is_some() {
            // (the same order wherever the same choices are met, whatever the hand of the other side)
            made.sort_by_key(|(_, _, name, _)| *name);
        }
        let names: Vec<Sym> = made.iter().map(|m| m.2).collect();
        let mut to: Vec<(f64, u32)> = vec![];
        for (p, after, _, _) in made {
            let turned = matches!(
                (round, self.moves.active(&after)),
                (0, Some((1, _))) | (1, Some((0, _)))
            );
            to.push((p, self.put(after, round + u8::from(turned), lent)));
        }
        let spot = match side {
            Some(side) => {
                let other = self.reader.player(1 - usize::from(side));
                let next = self.sets.len() as u32;
                let key = view(&at, other, round, &names);
                let set = *self.sets.entry(key).or_insert(next);
                Spot::Choice {
                    side,
                    set,
                    to: to.into_iter().map(|t| t.1).collect(),
                }
            }
            None => Spot::Chance(to),
        };
        let place = &mut self.places[id as usize];
        place.gone = vec![0; names.len()];
        (place.spot, place.names) = (spot, names);
    }

    fn branches(&self, id: u32) -> Vec<(f64, u32)> {
        match &self.places[id as usize].spot {
            Spot::End(_) => vec![],
            Spot::Chance(to) => to.clone(),
            Spot::Choice { set, to, .. } => {
                let even = 1.0 / to.len() as f64;
                let plan = self.plan.get(*set as usize).filter(|p| p.len() == to.len());
                let odds = |i: usize| plan.map_or(even, |p| (1.0 - APART) * p[i] + APART * even);
                to.iter()
                    .enumerate()
                    .map(|(i, to)| (odds(i), *to))
                    .collect()
            }
        }
    }

    /// Opens one more position; false when all are.
    fn descend(&mut self) -> bool {
        let mut path = vec![0u32];
        loop {
            let here = *path.last().expect("the root");
            let place = &self.places[here as usize];
            if place.done || place.at.is_some() {
                break;
            }
            // (each branch in proportion to its odds: the one the furthest behind its share)
            let behind = |i: usize, p: f64| p / f64::from(place.gone[i] + 1);
            let next = self
                .branches(here)
                .into_iter()
                .enumerate()
                .filter(|(_, (p, to))| {
                    *p > 0.0 && !self.places[*to as usize].done && !path.contains(to)
                })
                .max_by(|a, b| {
                    let (x, y) = (behind(a.0, a.1.0), behind(b.0, b.1.0));
                    x.total_cmp(&y).then(b.0.cmp(&a.0))
                });
            let Some((i, (_, to))) = next else {
                self.places[here as usize].done = true;
                break;
            };
            self.places[here as usize].gone[i] += 1;
            path.push(to);
        }
        let last = *path.last().expect("the root");
        if self.places[last as usize].at.is_some() {
            self.open(last);
        }
        // (nothing left under it: not gone down again)
        for id in path.iter().rev() {
            let all = self.branches(*id);
            let place = &self.places[*id as usize];
            if place.at.is_none() && all.iter().all(|(_, to)| self.places[*to as usize].done) {
                self.places[*id as usize].done = true;
            } else {
                break;
            }
        }
        !self.places[0].done
    }

    fn solve(&mut self, rounds: usize) {
        let spots = self.places.iter().map(|p| match &p.spot {
            Spot::End(_) => Spot::End(p.value),
            spot => spot.clone(),
        });
        let (solved, cut) = solve(spots.collect(), rounds);
        self.cut = cut;
        self.plan = solved.plan.clone();
        self.solved = Some(solved);
    }

    /// Opens and solves until `stop`, or nothing is left to open.
    pub fn run(&mut self, stop: &dyn Fn(&Self) -> bool) {
        let mut next = 200;
        while !stop(self) && self.descend() {
            if self.opened >= next {
                self.solve(QUICK);
                next = self.opened + (self.opened / 4).max(200);
            }
        }
        self.solve(LAST);
    }
    pub fn positions(&self) -> usize {
        self.places.len()
    }

    /// My moves with my real hand: the odds my plan gives each, and my chance to win with it, both keeping to their plans.
    pub fn moves(&self) -> Vec<(Sym, f64, f64)> {
        let (Some(solved), Spot::Chance(roots)) = (&self.solved, &self.places[0].spot) else {
            return vec![];
        };
        let theirs = self.classes[1].len();
        let mine = roots.iter().skip(self.real * theirs).take(theirs);
        let mut out: Vec<(Sym, f64, f64)> = vec![];
        let mut all = 0.0;
        for (p, id) in mine {
            let place = &self.places[*id as usize];
            let Spot::Choice { set, to, .. } = &place.spot else {
                continue;
            };
            all += p;
            for (i, next) in to.iter().enumerate() {
                let value = p * (solved.value[*next as usize] + 1.0) / 2.0;
                match out.iter_mut().find(|m| m.0 == place.names[i]) {
                    Some(known) => known.2 += value,
                    None => out.push((place.names[i], solved.plan[*set as usize][i], value)),
                }
            }
        }
        out.iter_mut().for_each(|m| m.2 /= f64::max(all, 1e-12));
        out.sort_by(|a, b| b.2.total_cmp(&a.2));
        out
    }

    pub fn told(&self) -> Ir {
        let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
        let count =
            |of: &dyn Fn(&Place) -> bool| self.places.iter().filter(|p| of(p)).count() as i64;
        let side = |s: usize| {
            let all = self.classes[s].iter().map(|(p, hand)| {
                let hand = hand.iter().map(|c| Ir::Str(*c)).collect::<Vec<Ir>>();
                ir!({"odds": share(*p), "hand": Ir::list(hand)})
            });
            Ir::list(all.collect::<Vec<Ir>>())
        };
        // (how much of what is reached with these plans rests on a position of its own, on one lent, on a game over)
        let mut rests = [0.0; 3];
        if let Some(solved) = &self.solved {
            for (place, reached) in self.places.iter().zip(&solved.reached) {
                if matches!(place.spot, Spot::End(_)) {
                    let over = place.done && place.at.is_none() && place.value.abs() == 1.0;
                    rests[if place.lent {
                        1
                    } else if over {
                        2
                    } else {
                        0
                    }] += reached;
                }
            }
        }
        let slack = self.solved.as_ref().map_or([0.0; 2], |s| s.slack);
        let moves = self.moves().into_iter().map(
            |(name, odds, value)| ir!({"move": name, "odds": share(odds), "value": share(value)}),
        );
        ir!({"moves": Ir::list(moves.collect::<Vec<Ir>>()), "opened": self.opened as i64, "positions": self.places.len() as i64,
            "valued": self.valued as i64, "merged": self.merged as i64, "cut": self.cut as i64,
            "waiting": count(&|p| p.at.is_some()), "stuck": count(&|p| p.stuck), "sets": self.sets.len() as i64,
            "read": share(rests[0]), "lent": share(rests[1]), "over": share(rests[2]),
            "slack": Ir::list(slack.iter().map(|x| share(x / 2.0)).collect::<Vec<Ir>>()),
            "mine": side(0), "theirs": side(1), "real": self.real as i64})
    }
}

/// One decision read for `seconds`: `alone` as if the other side saw my hand.
pub fn weigh(
    net: &Rc<Live>,
    reader: &Reader,
    at: &Marking,
    rounds: u8,
    seconds: f64,
    positions: usize,
    alone: bool,
) -> Ir {
    let began = std::time::Instant::now();
    let mut game = Game::new(net.clone(), reader, at, rounds, alone);
    // (the last solving has its share of the time)
    game.run(&|g| began.elapsed().as_secs_f64() >= 0.85 * seconds || g.positions() >= positions);
    game.told().with("seconds", began.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_is_put_in_classes_with_its_exact_odds() {
        let of = |n: &str| Sym::new(n);
        let pool = [(of("Bolt"), 4), (of("Land"), 20), (of("Bear"), 16)];
        let made = classes(&pool, 3, &[of("Bolt")]);
        let none = 36.0 * 35.0 * 34.0 / (40.0 * 39.0 * 38.0);
        assert_eq!(made.len(), 2);
        assert!((made[0].0 - (1.0 - none)).abs() < 1e-12 && (made[1].0 - none).abs() < 1e-12);
        assert_eq!(made[0].1.last(), Some(&of("Bolt")));
        assert!(made.iter().all(|(_, hand)| hand.len() == 3));
        assert!(!made[1].1.contains(&of("Bolt")));
        // nothing that stops anything: one class
        assert_eq!(classes(&pool, 3, &[]).len(), 1);
    }

    #[test]
    fn what_a_side_cannot_see_is_not_in_its_view() {
        let position = |hand: &str| {
            let mut m = Marking::new();
            for (place, n) in [
                ("hand:me", 1.0),
                ("hand:opponent", 1.0),
                ("bf:me:Bear", 1.0),
            ] {
                m.set(Sym::new(place), n);
            }
            m.set(sym!("hand:me:{hand}"), 1.0);
            m
        };
        let (bolt, bear) = (position("Bolt"), position("Bear"));
        assert_eq!(
            view(&bolt, "me".into(), 0, &[]),
            view(&bear, "me".into(), 0, &[])
        );
        let mine = |m: &Marking| view(m, "opponent".into(), 0, &[]);
        assert_ne!(mine(&bolt), mine(&bear));
    }
}
