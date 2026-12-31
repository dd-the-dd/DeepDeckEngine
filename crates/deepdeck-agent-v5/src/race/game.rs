//! V(E, P, Q) on the net: the part of the game opened so far, solved for two plans, neither of which sees the other's hand.
//!
//! P and Q are exact. Each side holds, for the other, any hand its unseen cards can make, at its own odds; it is dealt card by card
//! only where its player has a choice to make, and until then it stays counted, in the moves (none is made with a card that is not
//! named) and in the estimate, which counts the same cards. Mine is two branches: the hand I hold, at the odds they give it, and any
//! hand at all, which is what they plan against. Every position holds what was named so far of both hands; what a side cannot see is
//! left out of what it can tell apart (`view`), so its plan is the same for all of them. What each believes after a move follows
//! from the plans (`plans::solve`).
//!
//! Every card drawn is a chance branch at its own weight. What is opened next is the way the two plans and chance lead to the most,
//! in proportion and never at random: half of it under the hand I hold, which their odds alone would hardly open. A position not opened yet has
//! the estimate of the routes when it is finished; if not, that of the last finished position before it (`lent`): nothing
//! unfinished is ever read.
//!
//! Told apart: what is proven (the first pass, `search::Proven`) and what is only estimated, which this whole file is.

use super::plans::{Solved, Spot, solve};
use super::read::Reader;
use super::search::{DEEP, Finished, Kind, Mark, Proven, Search};
use deepdeck_net::{Ir, Live, Marking, Sym, ir, sym};
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// How much of what is opened follows no plan, so that a move is not left unread because it looked bad once.
const APART: f64 = 0.25;
const QUICK: usize = 60;
const LAST: usize = 400;

struct Place {
    /// Kept until it is opened.
    at: Option<Marking>,
    mark: Mark,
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
    /// The odds they give to the very hand I hold.
    pub mine: f64,
    pub opened: usize,
    pub valued: usize,
    pub merged: usize,
    pub cut: usize,
}

fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}
/// The odds of these very cards among all the hands of that many out of `pool`, themselves in it.
fn odds(pool: &[(Sym, i64)], hand: &[(Sym, i64)]) -> f64 {
    let size: i64 = pool.iter().map(|(_, k)| k).sum();
    let cards: i64 = hand.iter().map(|(_, k)| k).sum();
    let copies = |c: &Sym| pool.iter().find(|(x, _)| x == c).map_or(0, |x| x.1);
    let all: f64 = hand.iter().map(|(c, k)| ways(copies(c), *k)).product();
    all / ways(size, cards)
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

/// The position with nothing of this hand named, its cards back among the unseen ones.
fn unnamed(m: &Marking, q: Sym) -> Marking {
    let mut out = m.clone();
    for (card, n) in named(m, "hand", q) {
        out.add(sym!("hand:{q}:{card}"), -(n as f64));
        out.add(sym!("lib:{q}:{card}"), n as f64);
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
        let mut moves = Search::new(
            net.clone(),
            reader,
            &reader.asked(root),
            rounds,
            None,
            Proven::default(),
        );
        // (what they believe follows from what they do with each hand: the hands are dealt)
        moves.deal();
        let start = moves.start().expect("not opened yet");
        let hidden = unnamed(&start, players[0]);
        let pool = named(&hidden, "lib", players[0]);
        let mine = if alone {
            1.0
        } else {
            odds(&pool, &named(&start, "hand", players[0]))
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
            mine,
            opened: 0,
            valued: 0,
            merged: 0,
            cut: 0,
        };
        let known = |mine: bool| Mark {
            dealt: [mine, false],
            deal: None,
            cast: [None; DEEP],
        };
        out.places.push(Place {
            at: None,
            mark: known(true),
            round: 0,
            spot: Spot::Chance(vec![]),
            names: vec![],
            value: 0.0,
            lent: true,
            stuck: false,
            done: false,
            gone: vec![],
        });
        // (any hand holds mine too, at these odds: counted twice, and next to nothing)
        let mut branches = vec![(mine, out.put(start, 0, 0.0, known(true)))];
        if !alone {
            branches.push((1.0 - mine, out.put(hidden, 0, 0.0, known(false))));
        }
        out.places[0].gone = vec![0; branches.len()];
        out.places[0].spot = Spot::Chance(branches);
        out
    }

    fn put(&mut self, at: Marking, round: u8, lent: f64, mark: Mark) -> u32 {
        let mut hasher = FxHasher::default();
        deepdeck_net::marking_key(&at).hash(&mut hasher);
        (round, mark).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(found) = self.known.get(&key) {
            self.merged += 1;
            return *found;
        }
        let id = self.places.len() as u32;
        let mut place = Place {
            mark,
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
            // (a hand half dealt is no position yet)
            if mark.deal.is_none()
                && mark.cast[0].is_none()
                && let Ok(done) = Finished::of(&self.net, &at)
            {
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
        let (round, lent, mark) = (place.round, place.value, place.mark);
        let Some(at) = place.at.take() else {
            place.done = true;
            return;
        };
        self.opened += 1;
        let Ok((kind, mut made)) = self.moves.next(&at, mark) else {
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
        for (p, after, _, mark) in made {
            let turned = matches!(
                (round, self.moves.active(&after)),
                (0, Some((1, _))) | (1, Some((0, _)))
            );
            to.push((p, self.put(after, round + u8::from(turned), lent, mark)));
        }
        let spot = match side {
            Some(side) => {
                let other = self.reader.player(1 - usize::from(side));
                let next = self.sets.len() as u32;
                // (what is announced is seen by both, though it is still among the cards of the hand)
                let announced: Vec<Sym> = names
                    .iter()
                    .copied()
                    .chain(mark.cast.into_iter().flatten())
                    .collect();
                let key = view(&at, other, round, &announced);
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
            // (the hand I hold and any hand: as much is opened under each)
            Spot::Chance(to) if id == 0 => to.iter().map(|(_, to)| (0.5, *to)).collect(),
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

    /// My moves with my real hand: the odds my plan gives each, and my chance to win after it, answering their plan the best I can.
    pub fn moves(&self) -> Vec<(Sym, f64, f64)> {
        let Some(solved) = &self.solved else {
            return vec![];
        };
        let Spot::Chance(roots) = &self.places[0].spot else {
            return vec![];
        };
        let place = &self.places[roots[0].1 as usize];
        let Spot::Choice { set, to, .. } = &place.spot else {
            return vec![];
        };
        // (what I can make of it against their plan, whatever my own plan does after a move it never makes)
        let chance = |to: u32| (solved.best[to as usize] + 1.0) / 2.0;
        let plan = &solved.plan[*set as usize];
        let all = place.names.iter().zip(plan).zip(to);
        let mut out: Vec<(Sym, f64, f64)> = all
            .map(|((name, odds), to)| (*name, *odds, chance(*to)))
            .collect();
        out.sort_by(|a, b| b.2.total_cmp(&a.2));
        out
    }

    /// By position, whether it is under the hand I hold.
    fn under(&self) -> Vec<bool> {
        let mut out = vec![false; self.places.len()];
        let mut stack: Vec<u32> = match &self.places[0].spot {
            Spot::Chance(to) => to.iter().take(1).map(|t| t.1).collect(),
            _ => vec![],
        };
        while let Some(id) = stack.pop() {
            if !std::mem::replace(&mut out[id as usize], true) {
                stack.extend(self.branches(id).iter().map(|b| b.1));
            }
        }
        out
    }

    pub fn told(&self) -> Ir {
        let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
        let count =
            |of: &dyn Fn(&Place) -> bool| self.places.iter().filter(|p| of(p)).count() as i64;
        // (how much of what is reached with these plans rests on a position of its own, on one lent, on a game over)
        let mut rests = [[0.0; 3]; 2];
        if let Some(solved) = &self.solved {
            let under = self.under();
            for (i, place) in self.places.iter().enumerate() {
                if matches!(place.spot, Spot::End(_)) {
                    let over = place.done && place.at.is_none() && place.value.abs() == 1.0;
                    let kind = if place.lent {
                        1
                    } else if over {
                        2
                    } else {
                        0
                    };
                    rests[usize::from(!under[i])][kind] += solved.reached[i];
                }
            }
        }
        let [held, any] = rests.map(|r| {
            let all: f64 = r.iter().sum();
            Ir::list(r.map(|x| share(x / f64::max(all, 1e-300))).to_vec())
        });
        let slack = self.solved.as_ref().map_or([0.0; 2], |s| s.slack);
        let moves = self.moves().into_iter().map(
            |(name, odds, value)| ir!({"move": name, "odds": share(odds), "value": share(value)}),
        );
        ir!({"moves": Ir::list(moves.collect::<Vec<Ir>>()), "opened": self.opened as i64, "positions": self.places.len() as i64,
            "valued": self.valued as i64, "merged": self.merged as i64, "cut": self.cut as i64,
            "waiting": count(&|p| p.at.is_some()), "stuck": count(&|p| p.stuck), "sets": self.sets.len() as i64,
            // (of what the plans lead to: read by the estimate, lent by a position before it, games over)
            "underMine": held, "underAny": any,
            "slack": Ir::list(slack.iter().map(|x| share(x / 2.0)).collect::<Vec<Ir>>()),
            "myHandOdds": self.mine})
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
    fn the_hand_i_hold_has_the_odds_of_its_cards() {
        let of = |n: &str| Sym::new(n);
        let pool = [(of("Bolt"), 4), (of("Land"), 20), (of("Bear"), 16)];
        let found = odds(&pool, &[(of("Bolt"), 1), (of("Land"), 2)]);
        assert!((found - 4.0 * 190.0 / 9880.0).abs() < 1e-12, "{found}");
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
