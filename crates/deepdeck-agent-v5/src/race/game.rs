//! V(E, P, Q) on the net: every line up to one same moment, solved for two plans, neither of which sees the other's hand.
//!
//! P and Q are exact. Each side holds, for the other, any hand its unseen cards can make, at its own odds. Whoever chooses knows
//! its own hand first; the other one only knows the odds. The cards named are those that matter: some position read could use
//! one from the hand (cast it, play it, pay or be given up with it). All the hands that differ only by the others are one, at the
//! sum of their odds, and so are the cards drawn since (`held::Lots`): nothing read can tell them apart, but for the estimate at
//! the end, which counts the unnamed cards by their odds. A card found to matter while reading makes the reading start again, for
//! the choices before it have to know of it. Mine is two branches: the hand I hold, at the odds they give it, and any hand at
//! all, which is what they plan against. Every position holds what was named so far of both hands; what a side cannot see is
//! left out of what it can tell apart (`view`), so its plan is the same for all of them. What each believes after a move follows
//! from the plans (`plans::Plans`), so two ways to the same position are one only when they say as much of both hands: every
//! choice made by a player who holds something hidden is remembered (`Place::told`), and none made by a player with nothing
//! hidden: it says nothing.
//!
//! Every move is read to the same horizon: the end of this turn, then of the next one, and so on. Only there, nothing waiting on
//! the stack, no choice due, is a position given the estimate of the routes. A horizon has an answer once all of it is read (or
//! once what is left cannot change it, whatever it is worth), and one that is not finished says nothing: the answer is that of
//! the last one finished, with the count of what was met and not read of the next. The order in which a horizon is read, the way the two
//! plans and what each side may still hope lead to the most, only matters for what a proof can leave out.
//!
//! Told apart: what is a game over, and what is only estimated.

use super::plans::{Plans, Solved, Spot};
use super::read::Reader;
use super::search::{Finished, Kind, Mark, Proven, Search, heard, unnamed, view};
use deepdeck_net::{Ir, Live, Map, Marking, Sym, ir, sym};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// How much of what is opened follows no plan, so that a move is not left unread because it looked bad once.
const APART: f64 = 0.25;
/// The odds my real hand gets on top of its own, so that its positions count before it has been dealt.
const NAMED: f64 = 1e-6;
/// The positions opened before the plans are first improved, how many improvements each time, and at most in the end.
const FIRST: usize = 1_000;
const QUICK: usize = 50;
const LAST: usize = 20_000;
/// The plans are solved when neither side can gain more than this, in chance to win.
const SOLVED: f64 = 0.002;

struct Place {
    /// Kept until it is opened.
    at: Option<Marking>,
    mark: Mark,
    round: u8,
    /// The choices made so far that say something of a hidden hand, as both players saw them.
    told: u64,
    spot: Spot,
    names: Vec<Sym>,
    /// Its value when it ends what is read.
    value: Option<f64>,
    /// Nothing under it is left to open.
    done: bool,
    /// The times each branch was gone down.
    gone: [Vec<u32>; 4],
}

/// How one decision is to be read.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    /// The horizons at most: 1, the end of this turn; 2, of the next one.
    pub rounds: u8,
    pub seconds: f64,
    /// The positions of one horizon at most.
    pub positions: usize,
    /// As if the other side saw my hand.
    pub alone: bool,
    /// Every hand is read apart, all its cards named: the same game, to check the other.
    pub apart: bool,
    /// Counts what the positions are made of.
    pub tally: bool,
}

/// What chance decides: the cards of a hand, a card drawn, the top of a library looked at, a card of mine then of theirs that comes with no
/// name where everybody sees it, or anything else; or nothing.
const CAUSES: [&str; 7] = ["hands", "draws", "looks", "mine", "theirs", "other", "none"];

/// The positions as told apart by less and less: all that is in them, without the plays that led there, without what is tapped or
/// floating, without their hand, without mine.
#[derive(Default)]
struct Tally {
    seen: [FxHashSet<u64>; 5],
    /// The choices opened, their moves, and how many are left when the targets, then the ways to pay, are not told apart.
    choices: [usize; 4],
    /// By what chance decides (`CAUSES`): how many times, and the branches.
    chances: [[usize; 2]; 7],
}

pub struct Game<'a> {
    reader: &'a Reader,
    net: Rc<Live>,
    moves: Search<'a>,
    read: Reading,
    /// The horizon.
    rounds: u8,
    /// Whose turn it is where it starts.
    first: usize,
    places: Vec<Place>,
    /// Those still to open, when all of them have to be: the last ones first.
    left: Vec<u32>,
    known: FxHashMap<u64, u32>,
    sets: FxHashMap<u64, u32>,
    /// The estimates made, by position.
    values: FxHashMap<u64, Option<f64>>,
    plans: Plans,
    solved: Option<Solved>,
    /// What could not be read, by the place that asks.
    stuck: Map<Sym, i64>,
    /// The odds they give to the very hand I hold.
    mine: f64,
    opened: usize,
    /// The ends given an estimate, and those the estimate could not read.
    valued: usize,
    unread: usize,
    merged: usize,
    /// The times it was read again for a card found to matter, and the positions opened in vain.
    again: usize,
    wasted: usize,
    tally: Tally,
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

/// How far the value of the hand I hold may still be from that of two perfect plans, in chance to win: what it would gain by a
/// better reply, and what they would if all they still have to gain, over all my hands, were against this one alone.
fn off(slack: [f64; 2], each: f64, mine: f64) -> f64 {
    (each + slack[1] / mine) / 2.0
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

impl<'a> Game<'a> {
    /// `root`: my decision, my library named.
    pub fn new(net: Rc<Live>, reader: &'a Reader, root: &Marking, read: Reading) -> Self {
        let asked = reader.asked(root);
        let rounds = read.rounds;
        let mut moves = Search::new(net.clone(), reader, &asked, rounds, None, Proven::default());
        // (what they believe follows from what they do with each hand: the hands are dealt)
        if read.apart {
            moves.deal(read.alone);
        } else {
            moves.ask(read.alone);
        }
        let start = moves.start().expect("not opened yet");
        Self {
            net,
            reader,
            first: moves.active(&start).map_or(0, |a| a.0),
            moves,
            read,
            rounds,
            places: vec![],
            left: vec![],
            known: FxHashMap::default(),
            sets: FxHashMap::default(),
            values: FxHashMap::default(),
            plans: Plans::default(),
            solved: None,
            stuck: Map::default(),
            mine: 1.0,
            opened: 0,
            valued: 0,
            unread: 0,
            merged: 0,
            again: 0,
            wasted: 0,
            tally: Tally::default(),
        }
    }

    /// Nothing read, up to this horizon.
    fn begins(&mut self, rounds: u8) {
        self.moves.again();
        self.rounds = rounds;
        (self.places, self.left) = Default::default();
        (self.known, self.sets) = Default::default();
        (self.plans, self.solved, self.stuck) = Default::default();
        (self.opened, self.valued, self.unread, self.merged) = (0, 0, 0, 0);
        self.tally = Tally::default();
        let me = self.reader.player(0);
        let start = self.moves.start().expect("never opened");
        let known = |mine: bool| Mark {
            dealt: [mine, false],
            ..Mark::default()
        };
        self.places.push(Place {
            at: None,
            mark: known(true),
            round: 0,
            told: 0,
            spot: Spot::Chance(vec![]),
            names: vec![],
            value: None,
            done: false,
            gone: Default::default(),
        });
        let mut branches = vec![];
        if self.read.alone {
            let mark = self.moves.knows(&start, known(true));
            branches.push((1.0, self.put(start, 0, 0, mark)));
        } else {
            let hidden = unnamed(&start, me);
            self.mine = odds(&named(&hidden, "lib", me), &named(&start, "hand", me));
            // (mine is one of the hands dealt, at its odds, and the same position there: named here to be told apart)
            let extra = self.mine.min(NAMED);
            let marks = (
                self.moves.knows(&start, known(true)),
                self.moves.knows(&hidden, known(false)),
            );
            branches.push((extra, self.put(start, 0, 0, marks.0)));
            branches.push((1.0 - extra, self.put(hidden, 0, 0, marks.1)));
        }
        self.places[0].gone = [0; 4].map(|_| vec![0; branches.len()]);
        self.places[0].spot = Spot::Chance(branches);
    }

    fn put(&mut self, at: Marking, round: u8, told: u64, mark: Mark) -> u32 {
        let of = |m: &Marking| {
            let mut hasher = FxHasher::default();
            deepdeck_net::marking_key(m).hash(&mut hasher);
            hasher.finish()
        };
        let mut hasher = FxHasher::default();
        (of(&at), round, told, mark).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(found) = self.known.get(&key) {
            self.merged += 1;
            return *found;
        }
        if self.read.tally {
            self.counts(&at, round, told, mark);
        }
        let id = self.places.len() as u32;
        let mut place = Place {
            mark,
            round,
            told,
            spot: Spot::End(0.0),
            names: vec![],
            value: self.moves.result(&at),
            done: false,
            gone: Default::default(),
            at: None,
        };
        let over = || {
            let step = self.moves.active(&at).map(|a| a.1);
            round >= self.rounds || round + 1 == self.rounds && step == Some("cleanup")
        };
        if place.value.is_some() {
            place.done = true;
        } else if over()
            && mark.deal.is_none()
            && mark.cast[0].is_none()
            && let Ok(done) = Finished::of(&self.net, &at)
        {
            let plain = self.moves.plain(done.marking());
            let value = self.values.entry(of(&plain));
            place.value = *value.or_insert_with(|| {
                let done = Finished::of(&self.net, &plain).ok()?;
                self.reader.hidden_value(&done)
            });
            place.done = true;
            self.valued += 1;
            self.unread += usize::from(place.value.is_none());
        } else {
            place.at = Some(at);
            self.left.push(id);
        }
        self.places.push(place);
        self.known.insert(key, id);
        id
    }

    fn counts(&mut self, at: &Marking, round: u8, told: u64, mark: Mark) {
        let players = [self.reader.player(0), self.reader.player(1)];
        let mut still = at.clone();
        let taps = |p: &Sym| {
            ["tapped", "untapped", "mana:", "paid:"]
                .iter()
                .any(|z| p.starts_with(z))
        };
        let gone: Vec<Sym> = at.iter().map(|c| c.0).filter(taps).collect();
        gone.into_iter().for_each(|p| still.set(p, 0.0));
        let still = still.compact();
        let lots = [mark.lots, [0; 2]];
        let keys = [
            view(at, &[], (round, told, mark)),
            view(at, &[], (round, mark.seen(), lots[0])),
            view(&still, &[], (round, mark.seen(), lots[0])),
            view(&still, &players[1..], (round, mark.seen(), lots[0][0])),
            view(&still, &players, (round, mark.seen(), lots[1])),
        ];
        for (seen, key) in self.tally.seen.iter_mut().zip(keys) {
            seen.insert(key);
        }
    }

    /// Whether what this side does may say something of cards the other does not see.
    fn secret(&self, m: &Marking, side: usize) -> bool {
        let q = self.reader.player(side);
        if side == 0 && self.read.alone
            || m.at(sym!("hand:{q}")) < 1.0 && m.at(sym!("known:{q}")) < 1.0
        {
            return false;
        }
        // (cards all of one name hide nothing)
        let mut names: Vec<Sym> = ["hand", "lib"]
            .iter()
            .flat_map(|zone| named(m, zone, q))
            .map(|c| c.0)
            .collect();
        names.sort_unstable();
        names.dedup();
        names.len() > 1
    }

    fn open(&mut self, id: u32) {
        let place = &mut self.places[id as usize];
        let (round, told, mark) = (place.round, place.told, place.mark);
        let Some(at) = place.at.take() else {
            place.done = true;
            return;
        };
        self.opened += 1;
        let (kind, mut made) = match self.moves.next(&at, mark) {
            Ok(found) => found,
            Err(asks) => {
                *self.stuck.entry(asks).or_insert(0) += 1;
                self.places[id as usize].done = true;
                return;
            }
        };
        let whose = match kind {
            Kind::Mine => Some(0u8),
            Kind::Theirs => Some(1),
            _ => None,
        };
        // (a single move is no choice; it is told all the same, for the other side cannot see that it was the only one)
        let side = whose.filter(|_| made.len() > 1);
        if side.is_some() {
            // (the same order wherever the same choices are met, whatever the hand of the other side)
            made.sort_by_key(|(_, _, name, _)| *name);
        }
        let names: Vec<Sym> = made.iter().map(|m| m.2).collect();
        let players = [self.reader.player(0), self.reader.player(1)];
        let tells = whose.filter(|side| self.secret(&at, usize::from(*side)));
        let shown = [0, 1].map(|i| self.moves.unshown(&at, i));
        let here = tells.map(|_| view(&at, &players, (round, told, mark.seen(), &shown)));
        let mut to: Vec<(f64, u32)> = vec![];
        for (p, after, name, mark) in made {
            let turn = (self.first + usize::from(round)) % 2;
            let turned = self.moves.active(&after).is_some_and(|a| a.0 != turn);
            let told = here.map_or(told, |here| {
                let mut hasher = FxHasher::default();
                (here, heard(name)).hash(&mut hasher);
                hasher.finish()
            });
            to.push((p, self.put(after, round + u8::from(turned), told, mark)));
        }
        if self.read.tally {
            self.tally.moves(whose, &names, &at);
        }
        let spot = match side {
            Some(side) => {
                let other = players[1 - usize::from(side)];
                let next = self.sets.len() as u32;
                let key = view(
                    &at,
                    &[other],
                    (
                        side,
                        round,
                        told,
                        mark.seen(),
                        mark.own(side.into()),
                        &names,
                        &shown,
                    ),
                );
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
        place.gone = [0; 4].map(|_| vec![0; names.len()]);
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
                let plans = self.solved.as_ref().map(|s| &s.plan);
                let plan = plans
                    .and_then(|p| p.get(*set as usize))
                    .filter(|p| p.len() == to.len());
                let odds = |i: usize| plan.map_or(even, |p| (1.0 - APART) * p[i] + APART * even);
                to.iter()
                    .enumerate()
                    .map(|(i, to)| (odds(i), *to))
                    .collect()
            }
        }
    }

    /// The branches as `side` hopes: its choices go where it may still gain by the other's plan.
    fn hoped(&self, id: u32, side: u8) -> Vec<(f64, u32)> {
        // (what they do rests on all the hands I may hold, each at its odds)
        if let (0, Spot::Chance(to)) = (id, &self.places[0].spot) {
            return to.clone();
        }
        let mut all = self.branches(id);
        if let (
            Spot::Choice {
                side: whose, set, ..
            },
            Some(solved),
        ) = (&self.places[id as usize].spot, &self.solved)
        {
            let choices = &solved.hope[usize::from(side)].0;
            let plan = solved
                .plan
                .get(*set as usize)
                .filter(|p| p.len() == all.len());
            for (i, (p, _)) in all.iter_mut().enumerate() {
                // (the others only once nothing is left there)
                *p = match (*whose == side, choices.get(*set as usize), plan) {
                    (true, Some(chosen), Some(_)) => f64::from(u8::from(*chosen == i)).max(1e-6),
                    (false, _, Some(plan)) => plan[i].max(1e-6),
                    _ => *p,
                };
            }
        }
        all
    }

    /// Opens one more position; false when all are. In turn what the plans lead to, what I may still gain, what they may.
    fn descend(&mut self) -> bool {
        let way = self.opened % 4;
        let mut path = vec![0u32];
        loop {
            let here = *path.last().expect("the root");
            let place = &self.places[here as usize];
            if place.done || place.at.is_some() {
                break;
            }
            // (each branch in proportion to its odds: the one the furthest behind its share)
            let behind = |i: usize, p: f64| p / f64::from(place.gone[way][i] + 1);
            let all = match way {
                1 | 3 => self.hoped(here, (way / 2) as u8),
                _ => self.branches(here),
            };
            let next = all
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
            self.places[here as usize].gone[way][i] += 1;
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

    fn solve(&mut self, stop: &mut dyn FnMut(usize, [f64; 2], f64) -> bool) {
        // (one not known is worth nothing to either side here; what it may be is in `Solved::hope`)
        let spots = self.places.iter().map(|p| match &p.spot {
            Spot::End(_) => Spot::End(p.value.unwrap_or(0.0)),
            spot => spot.clone(),
        });
        let ends = self
            .places
            .iter()
            .map(|p| matches!(p.spot, Spot::End(_)) && p.value.is_none());
        let open: Vec<bool> = ends.collect();
        self.solved = Some(self.plans.solve(spots.collect(), &open, stop));
    }

    /// Reads all there is up to this horizon, then solves it: false when `stop` came first, and nothing can be said of it.
    /// `late`: the plans are improved no more.
    pub fn reads(&mut self, rounds: u8, stop: &dyn Fn() -> bool, late: &dyn Fn() -> bool) -> bool {
        (self.again, self.wasted) = (0, 0);
        self.begins(rounds);
        let mut next = FIRST;
        let whole = loop {
            if self.moves.finds_more() {
                self.again += 1;
                self.wasted += self.opened;
                self.begins(rounds);
                next = FIRST;
            }
            if stop() || self.places.len() >= self.read.positions {
                break self.places.iter().all(|p| p.at.is_none());
            }
            // (the order only matters when a proof can leave something out)
            if !(self.read.alone && self.descend()) {
                let Some(id) = self.left.pop() else {
                    break true;
                };
                self.open(id);
                continue;
            }
            if self.opened >= next && !self.moves.finds_more() {
                self.solve(&mut |rounds, _, _| rounds >= QUICK);
                next = 2 * self.opened;
                if self.settled() {
                    break true;
                }
            }
        };
        if whole {
            let mine = self.mine;
            self.solve(&mut |rounds, slack, each| {
                off(slack, each, mine) < SOLVED || rounds >= LAST || late()
            });
        }
        whole
    }
    /// Whether what is not opened can change the value of the game no more. Only when they see my hand: else the value is the
    /// one of all the hands I may hold, and says little of the one I do.
    fn settled(&self) -> bool {
        let gap = |s: &Solved| (s.hope[0].1 - s.hope[1].1) / 2.0;
        self.read.alone && self.solved.as_ref().is_some_and(|s| gap(s) < SOLVED)
    }
    /// Whether every line read ends the game: a later horizon would find nothing more.
    fn over(&self) -> bool {
        self.valued == 0 && self.stuck.is_empty() && self.places.iter().all(|p| p.at.is_none())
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

    /// What most often follows this move with the hand I hold, and what it is worth to me each time.
    fn line(&self, name: Sym) -> Ir {
        let mut out = vec![];
        let Spot::Chance(roots) = &self.places[0].spot else {
            return Ir::list(out);
        };
        let mut at = roots[0].1;
        let mut wanted = Some(name);
        for _ in 0..60 {
            let place = &self.places[at as usize];
            let all = match &place.spot {
                Spot::Chance(to) => to.clone(),
                _ => self.branches(at),
            };
            let asked = wanted.take();
            let next = all
                .iter()
                .zip(&place.names)
                .filter(|(_, name)| asked.is_none_or(|a| a == **name))
                .max_by(|a, b| a.0.0.total_cmp(&b.0.0));
            let Some(((p, to), name)) = next else { break };
            let best = self.solved.as_ref().map_or(0.0, |s| s.best[*to as usize]);
            // (at a choice: who makes it, knowing what, and the other moves)
            let mut told = format!("{name} {p:.2} {:.3}", (best + 1.0) / 2.0);
            if let Spot::Choice { side, set, .. } = &place.spot {
                told += &format!(" | {side} set {set}:");
                for ((p, to), name) in all.iter().zip(&place.names) {
                    let best = self.solved.as_ref().map_or(0.0, |s| s.best[*to as usize]);
                    told += &format!(" {name} {p:.2} {:.3};", (best + 1.0) / 2.0);
                }
            }
            out.push(Ir::from(told));
            at = *to;
        }
        Ir::list(out)
    }

    /// What this horizon says; its moves only when it is finished.
    pub fn told(&self, whole: bool) -> Ir {
        let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
        let matters = self.moves.matters().map(|names| {
            let names: Vec<Ir> = names.iter().map(|c| Ir::from(*c)).collect();
            Ir::list(names)
        });
        let waiting = self.places.iter().filter(|p| p.at.is_some()).count();
        let stuck = self.stuck.iter().map(|(p, n)| (*p, Ir::from(*n)));
        let mut out = ir!({"horizon": i64::from(self.rounds), "finished": whole, "opened": self.opened as i64,
            "positions": self.places.len() as i64, "waiting": waiting as i64, "valued": self.valued as i64,
            "unread": self.unread as i64, "merged": self.merged as i64, "lost": self.moves.lost() as i64,
            "stuck": Ir::map(stuck.collect::<Vec<_>>()), "sets": self.sets.len() as i64, "again": self.again as i64,
            "wasted": self.wasted as i64, "matters": Ir::list(matters.to_vec()), "myHandOdds": self.mine});
        if self.read.tally {
            out = out.with("tally", self.tally.told());
        }
        let Some(solved) = self.solved.as_ref().filter(|_| whole) else {
            return out;
        };
        let moves = self.moves().into_iter().map(
            |(name, odds, value)| ir!({"move": name, "odds": share(odds), "value": share(value), "line": self.line(name)}),
        );
        // (my chance over all the hands I may hold, whatever the positions not read are worth)
        let within = [solved.hope[1].1, solved.hope[0].1].map(|x| share((x + 1.0) / 2.0));
        // (how much of what the plans lead to is a game over)
        let ends = self.places.iter().zip(&solved.reached);
        let ends = ends.filter(|(p, _)| matches!(p.spot, Spot::End(_)));
        let over = |p: &Place| p.value.is_some_and(|v| v.abs() == 1.0);
        let won: f64 = ends.filter(|(p, _)| over(p)).map(|(_, p)| p).sum();
        out.with("moves", Ir::list(moves.collect::<Vec<Ir>>()))
            .with("within", Ir::list(within.to_vec()))
            .with(
                "slack",
                Ir::list(solved.slack.map(|x| share(x / 2.0)).to_vec()),
            )
            .with("off", share(off(solved.slack, solved.each, self.mine)))
            .with("over", share(won))
            .with("cut", solved.cut as i64)
            .with("forgets", solved.forgets as i64)
            .with("rounds", solved.rounds as i64)
    }
}

/// A card of this side lies in its graveyard or in exile with no name.
fn unsaid(m: &Marking, q: &str) -> bool {
    let said = |(_, n): (Sym, i64)| n;
    let there: i64 = named(m, "gy", q.into()).into_iter().map(said).sum();
    m.at(sym!("gy:{q}")) as i64 > there || m.at(sym!("unsaid:{q}")) >= 1.0
}

impl Tally {
    fn moves(&mut self, whose: Option<u8>, names: &[Sym], at: &Marking) {
        if whose.is_none() {
            // (a card of a hand is named as "how many, which")
            let hand = names.first().is_some_and(|name| {
                let count = name.as_str().split(' ').next().unwrap_or("");
                count.parse::<u8>().is_ok()
            });
            let due = |zone: &str| at.iter().any(|(p, n)| n >= 1.0 && p.starts_with(zone));
            let cause = match () {
                () if hand => 0,
                () if names.len() < 2 => 6,
                () if due("lookReq:") => 2,
                () if due("drawReq:") => 1,
                () if unsaid(at, "me") => 3,
                () if unsaid(at, "opponent") => 4,
                () => 5,
            };
            let of = &mut self.chances[cause];
            of[0] += 1;
            of[1] += names.len();
            return;
        }
        let left = |ends: &[char]| {
            let cut = |name: &Sym| {
                let end = name.as_str().find(|c| ends.contains(&c));
                name.as_str()[..end.unwrap_or(name.as_str().len())].to_owned()
            };
            let all: FxHashSet<String> = names.iter().map(cut).collect();
            all.len()
        };
        self.choices[0] += 1;
        self.choices[1] += names.len();
        self.choices[2] += left(&['~']);
        self.choices[3] += left(&['~', '@', '^']);
    }
    fn told(&self) -> Ir {
        let [all, history, taps, theirs, mine] = [0, 1, 2, 3, 4].map(|i| self.seen[i].len() as i64);
        let [choices, moves, unpaid, cards] = self.choices.map(|n| n as i64);
        let chances = CAUSES.iter().zip(self.chances);
        let list = |of: Vec<i64>| Ir::list(of.into_iter().map(Ir::from).collect::<Vec<Ir>>());
        let chances =
            chances.map(|(name, [n, to])| (Sym::new(name), list(vec![n as i64, to as i64])));
        ir!({"positions": all, "withoutHistory": history, "withoutTaps": taps, "withoutTheirHand": theirs,
            "withoutBothHands": mine, "choices": choices, "moves": moves, "movesWithoutPayments": unpaid,
            "movesWithoutTargets": cards,
            "chances": Ir::map(chances.collect::<Vec<_>>())})
    }
}

/// One decision, a horizon after the other as long as the time lasts. The answer is that of the last one finished; `horizons` tells of each.
pub fn weigh(net: &Rc<Live>, reader: &Reader, at: &Marking, read: Reading) -> Ir {
    let began = std::time::Instant::now();
    let mut game = Game::new(net.clone(), reader, at, read);
    // (the last solving has its share of the time)
    let past = |share: f64| began.elapsed().as_secs_f64() >= share * read.seconds;
    let mut answer = ir!({"horizon": 0i64, "moves": Ir::list(Vec::<Ir>::new())});
    let mut horizons = vec![];
    for rounds in 1..=read.rounds {
        let whole = game.reads(rounds, &|| past(0.8), &|| past(1.0));
        let told = game
            .told(whole)
            .with("seconds", began.elapsed().as_secs_f64());
        if whole {
            answer = told.clone();
        }
        horizons.push(told);
        if !whole || game.over() {
            break;
        }
    }
    answer
        .with("horizons", Ir::list(horizons))
        .with("seconds", began.elapsed().as_secs_f64())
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
        let of = |m: &Marking, other: &str| view(m, &[other.into()], 0);
        assert_eq!(of(&bolt, "me"), of(&bear, "me"));
        assert_ne!(of(&bolt, "opponent"), of(&bear, "opponent"));
    }
}
