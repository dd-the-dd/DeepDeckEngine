//! V(E, P, Q) on the net: the part of the game opened so far, solved for two plans, neither of which sees the other's hand.
//!
//! P and Q are exact. Each side holds, for the other, any hand its unseen cards can make, at its own odds. A card of it is named
//! only when a play asks for it: where its player has a choice to make, its plays are met the best first, each as the odds to hold
//! what it needs and nothing of those before it. All the hands that differ by a card nothing asked for are one position, at the
//! sum of their odds, and so are the cards drawn since (`held::Lots`). What is given up by it: a player decides on a play before
//! it is told whether it also holds what a worse play or a later one needs. The estimate counts the same cards. Mine is two branches: the hand I hold, at the odds they give it, and any
//! hand at all, which is what they plan against. Every position holds what was named so far of both hands; what a side cannot see is
//! left out of what it can tell apart (`view`), so its plan is the same for all of them. What each believes after a move follows
//! from the plans (`plans::Plans`), so two ways to the same position are one only when they say as much of both hands: every
//! choice made by a player who holds something hidden is remembered (`Place::told`), and none made by a player with nothing
//! hidden: it says nothing.
//!
//! Every card drawn is a chance branch at its own weight. What is opened next is the way the two plans and chance lead to the most,
//! in proportion and never at random: half of it under the hand I hold, which their odds alone would hardly open. A position not opened yet has
//! the estimate of the routes when it is finished; if not, that of the last finished position before it (`lent`): nothing
//! unfinished is ever read.
//!
//! Told apart: what is proven (the first pass, `search::Proven`) and what is only estimated, which this whole file is.

use super::plans::{Plans, Solved, Spot};
use super::read::Reader;
use super::search::{Finished, Kind, Mark, Proven, Search, unnamed, view};
use deepdeck_net::{Ir, Live, Map, Marking, Sym, ir, sym};
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// How much of what is opened follows no plan, so that a move is not left unread because it looked bad once.
const APART: f64 = 0.25;
/// The odds my real hand gets on top of its own, so that its positions count before it has been dealt.
const NAMED: f64 = 1e-6;
/// The improvements of both plans each time more is opened, and at most in the end.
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
    /// Its value while it is not opened, and whether that is another position's.
    value: f64,
    lent: bool,
    /// Nothing under it is left to open.
    done: bool,
    /// What it asks for could not be read: its value stays the one lent.
    unread: bool,
    /// The times each branch was gone down.
    gone: [Vec<u32>; 4],
}

pub struct Game<'a> {
    net: Rc<Live>,
    reader: &'a Reader,
    moves: Search<'a>,
    rounds: u8,
    places: Vec<Place>,
    known: FxHashMap<u64, u32>,
    sets: FxHashMap<u64, u32>,
    /// The estimates made, by position.
    values: FxHashMap<u64, Option<f64>>,
    /// My hand is known to the other side.
    alone: bool,
    plans: Plans,
    solved: Option<Solved>,
    /// What could not be read, by the place that asks.
    pub stuck: Map<Sym, i64>,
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

impl<'a> Game<'a> {
    /// `root`: my decision, my library named. `alone`: a single class for me, my real hand, as if the other side saw it.
    /// `apart`: every hand is read apart, all its cards named at the first choice. The same game, to check the other.
    pub fn new(
        net: Rc<Live>,
        reader: &'a Reader,
        root: &Marking,
        rounds: u8,
        alone: bool,
        apart: bool,
    ) -> Self {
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
        if apart {
            moves.deal(alone);
        } else {
            moves.ask(alone);
        }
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
            values: FxHashMap::default(),
            alone,
            plans: Plans::default(),
            solved: None,
            stuck: Map::default(),
            mine,
            opened: 0,
            valued: 0,
            merged: 0,
            cut: 0,
        };
        let known = |mine: bool| Mark {
            dealt: [mine, false],
            ..Mark::default()
        };
        out.places.push(Place {
            at: None,
            mark: known(true),
            round: 0,
            told: 0,
            spot: Spot::Chance(vec![]),
            names: vec![],
            value: 0.0,
            lent: true,
            done: false,
            unread: false,
            gone: Default::default(),
        });
        // (mine is one of the hands dealt, at its odds, and the same position there: named here only to be opened first)
        let extra = if alone { 1.0 } else { mine.min(NAMED) };
        let mut branches = vec![(extra, out.put(start, 0, 0, 0.0, known(true)))];
        if !alone {
            branches.push((1.0 - extra, out.put(hidden, 0, 0, 0.0, known(false))));
        }
        out.places[0].gone = [0; 4].map(|_| vec![0; branches.len()]);
        out.places[0].spot = Spot::Chance(branches);
        out
    }

    fn put(&mut self, at: Marking, round: u8, told: u64, lent: f64, mark: Mark) -> u32 {
        let mut hasher = FxHasher::default();
        deepdeck_net::marking_key(&at).hash(&mut hasher);
        (round, told, mark).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(found) = self.known.get(&key) {
            self.merged += 1;
            return *found;
        }
        let id = self.places.len() as u32;
        let mut place = Place {
            mark,
            round,
            told,
            spot: Spot::End(0.0),
            names: vec![],
            value: lent,
            lent: true,
            done: false,
            unread: false,
            gone: Default::default(),
            at: None,
        };
        if let Some(value) = self.moves.result(&at) {
            (place.value, place.lent, place.done) = (value, false, true);
        } else {
            // (a hand half dealt is no position yet)
            if mark.deal.is_none()
                && mark.cast[0].is_none()
                && !mark.asking()
                && let Ok(done) = Finished::of(&self.net, &at)
            {
                let mut hasher = FxHasher::default();
                deepdeck_net::marking_key(&at).hash(&mut hasher);
                let value = *self.values.entry(hasher.finish()).or_insert_with(|| {
                    self.valued += 1;
                    self.reader.hidden_value(&done)
                });
                if let Some(value) = value {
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

    /// Whether what this side does may say something of cards the other does not see.
    fn secret(&self, m: &Marking, side: usize) -> bool {
        let q = self.reader.player(side);
        if side == 0 && self.alone || m.at(sym!("hand:{q}")) < 1.0 && m.at(sym!("known:{q}")) < 1.0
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
        let (round, told, lent, mark) = (place.round, place.told, place.value, place.mark);
        let Some(at) = place.at.take() else {
            place.done = true;
            return;
        };
        self.opened += 1;
        let (kind, mut made) = match self.moves.next(&at, mark) {
            Ok(found) => found,
            Err(asks) => {
                *self.stuck.entry(asks).or_insert(0) += 1;
                let place = &mut self.places[id as usize];
                (place.done, place.unread) = (true, true);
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
        let here = tells.map(|_| view(&at, &players, (round, told, mark.seen())));
        let mut to: Vec<(f64, u32)> = vec![];
        for (p, after, name, mark) in made {
            let turned = matches!(
                (round, self.moves.active(&after)),
                (0, Some((1, _))) | (1, Some((0, _)))
            );
            // (what it is asked of its own hand and answers no to, nobody else sees)
            let told = here.filter(|_| !mark.asking()).map_or(told, |here| {
                let mut hasher = FxHasher::default();
                (here, name).hash(&mut hasher);
                hasher.finish()
            });
            to.push((
                p,
                self.put(after, round + u8::from(turned), told, lent, mark),
            ));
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

    fn solve(&mut self, stop: &mut dyn FnMut(usize, [f64; 2]) -> bool) {
        let spots = self.places.iter().map(|p| match &p.spot {
            Spot::End(_) => Spot::End(p.value),
            spot => spot.clone(),
        });
        let open: Vec<bool> = self
            .places
            .iter()
            .map(|p| p.at.is_some() || p.unread)
            .collect();
        let solved = self.plans.solve(spots.collect(), &open, stop);
        self.cut = solved.cut;
        self.solved = Some(solved);
    }

    /// Opens and solves until `stop`, or nothing is left to open; then solves until the plans are, or `late`.
    pub fn run(&mut self, stop: &dyn Fn(&Self) -> bool, late: &dyn Fn() -> bool) {
        let mut next = 200;
        while !stop(self) && !self.settled() && self.descend() {
            if self.opened >= next {
                self.solve(&mut |rounds, slack| {
                    rounds >= QUICK && slack.iter().all(|x| x / 2.0 < SOLVED) || rounds >= 4 * QUICK
                });
                next = self.opened + (self.opened / 4).max(200);
            }
        }
        self.solve(&mut |rounds, slack| {
            slack.iter().all(|x| x / 2.0 < SOLVED) || rounds >= LAST || late()
        });
    }
    /// Whether what is not opened could change the value of the game no more.
    fn settled(&self) -> bool {
        self.solved
            .as_ref()
            .is_some_and(|s| (s.hope[0].1 - s.hope[1].1) / 2.0 < 2.0 * SOLVED)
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
        // (my chance over all the hands I may hold, whatever the positions not opened are worth)
        let within = self
            .solved
            .as_ref()
            .map_or([-1.0, 1.0], |s| [s.hope[1].1, s.hope[0].1]);
        let within = within.map(|x| share((x + 1.0) / 2.0));
        let moves = self.moves().into_iter().map(
            |(name, odds, value)| ir!({"move": name, "odds": share(odds), "value": share(value), "line": self.line(name)}),
        );
        ir!({"moves": Ir::list(moves.collect::<Vec<Ir>>()), "opened": self.opened as i64, "positions": self.places.len() as i64,
            "valued": self.valued as i64, "merged": self.merged as i64, "cut": self.cut as i64,
            "lost": self.moves.lost() as i64, "waiting": count(&|p| p.at.is_some()), "stuck": Ir::map(self.stuck.iter().map(|(p, n)| (*p, Ir::from(*n))).collect::<Vec<_>>()),
            "sets": self.sets.len() as i64, "forgets": self.solved.as_ref().map_or(0, |s| s.forgets) as i64,
            "rounds": self.solved.as_ref().map_or(0, |s| s.rounds) as i64,
            // (of what the plans lead to: read by the estimate, lent by a position before it, games over)
            "underMine": held, "underAny": any,
            "slack": Ir::list(slack.iter().map(|x| share(x / 2.0)).collect::<Vec<Ir>>()),
            "within": Ir::list(within.to_vec()), "myHandOdds": self.mine})
    }
}

/// One decision read for `seconds`: `alone` as if the other side saw my hand, `apart` with every hand read apart.
#[allow(clippy::too_many_arguments)]
pub fn weigh(
    net: &Rc<Live>,
    reader: &Reader,
    at: &Marking,
    rounds: u8,
    seconds: f64,
    positions: usize,
    alone: bool,
    apart: bool,
) -> Ir {
    let began = std::time::Instant::now();
    let mut game = Game::new(net.clone(), reader, at, rounds, alone, apart);
    // (the last solving has its share of the time)
    let past = |share: f64| began.elapsed().as_secs_f64() >= share * seconds;
    game.run(&|g| past(0.7) || g.positions() >= positions, &|| past(1.0));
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
        let of = |m: &Marking, other: &str| view(m, &[other.into()], 0);
        assert_eq!(of(&bolt, "me"), of(&bear, "me"));
        assert_ne!(of(&bolt, "opponent"), of(&bear, "opponent"));
    }
}
