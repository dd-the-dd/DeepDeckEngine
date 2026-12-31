//! The two plans over positions already read, neither seeing the other's hand. A plan and what a hand is worth are lists by hand:
//! only the ends are grids. Regret matching (CFR+, guessing each time that the next gains are the last ones), over every hand and
//! every chance at its own weight; what each side could still gain by its best reply is measured.

use super::game::{LAST, SOLVED, off};
use super::hands::Moved;
use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::time::Instant;

/// How many improvements between two measures of what is left to gain.
const BETWEEN: usize = 25;
/// Every hand stays itself.
const SAME: u32 = u32::MAX;

#[derive(Clone)]
pub enum Kind {
    /// The same worth for all the hands: won less lost.
    End(f64),
    /// One of the `Leaf`s.
    Grid(u32),
    /// All the edges happen, each at its odds.
    Chance,
    Choice(usize),
}
pub struct Edge {
    pub to: u32,
    /// By side, what becomes of its hands. None: each stays itself.
    pub by: [Option<Rc<Moved>>; 2],
}
/// A position as the solver is given it: what it is, how many hands each side may hold there, and by move where it leads.
pub struct Given<'g> {
    pub kind: Kind,
    pub hands: [usize; 2],
    pub acts: Vec<&'g [Edge]>,
    /// Only one of its moves is read.
    pub half: bool,
    /// The last plan found here, by hand and move.
    pub plan: &'g [f64],
}

/// What an end is worth to each pair of hands, as far as it is read.
#[derive(Default)]
pub struct Leaf {
    /// By hand of mine, its row; by row, then by hand of theirs, the worth and how well it is known.
    pub row: Vec<u32>,
    pub theirs: usize,
    pub worth: Vec<f64>,
    pub known: Vec<Known>,
    /// The least and the most any of it can be.
    pub between: [f64; 2],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Known {
    /// Nothing: the mean of what is read elsewhere.
    #[default]
    No,
    /// The estimate against a hand of theirs nobody names.
    Roughly,
    Read,
}
impl Leaf {
    /// The worth times the odds of the other side's hands, for each hand of `side`.
    fn against(&self, side: usize, theirs: &[f64], out: &mut [f64], rows: &mut Vec<f64>) {
        rows.clear();
        if side == 0 {
            let row = |row: &[f64]| row.iter().zip(theirs).map(|(v, p)| v * p).sum::<f64>();
            rows.extend(self.worth.chunks(self.theirs).map(row));
            out.iter_mut()
                .zip(&self.row)
                .for_each(|(o, r)| *o = rows[*r as usize]);
            return;
        }
        rows.resize(self.worth.len() / self.theirs, 0.0);
        self.row
            .iter()
            .zip(theirs)
            .for_each(|(r, p)| rows[*r as usize] += p);
        out.fill(0.0);
        for (row, p) in self.worth.chunks(self.theirs).zip(&*rows) {
            out.iter_mut().zip(row).for_each(|(o, v)| *o -= p * v);
        }
    }
}

struct Line {
    to: u32,
    act: u32,
    by: [u32; 2],
}
struct Spot {
    /// Its place among the given ones.
    id: u32,
    half: bool,
    kind: Kind,
    lines: [usize; 2],
    acts: usize,
    /// By side: how many hands, and where they are in the lists.
    size: [usize; 2],
    at: [usize; 2],
    /// Where its moves are in the plans, by hand then by move.
    plan: usize,
}

/// The plans found, and what they are worth; won less lost.
#[derive(Default)]
pub struct Solved {
    /// At the start, by move: the odds the plan of the hand I hold gives it, and what it is worth to this hand against their
    /// plan. No number: it cannot make it.
    pub moves: Vec<(f64, f64)>,
    pub slack: [f64; 2],
    pub each: f64,
    pub rounds: usize,
    /// Ways back to a position already passed: worth nothing to either side.
    pub cut: usize,
    /// How much of what the plans lead to is a game over.
    pub over: f64,
    /// By given position, what it is worth to me on average; no number: the plans do not lead there.
    pub worth: Vec<f32>,
}

#[derive(Default)]
struct Learnt {
    regret: Vec<f64>,
    sum: Vec<f64>,
}

pub struct Plans {
    /// Each before all those it leads to.
    spots: Vec<Spot>,
    lines: Vec<Line>,
    by: Vec<Rc<Moved>>,
    prior: [Vec<f64>; 2],
    /// By side, the odds that each of its hands comes there by chance and by its own plan; their sums by spot and by line.
    odds: [Vec<f64>; 2],
    all: [Vec<f64>; 2],
    brought: [Vec<f64>; 2],
    can: Vec<bool>,
    cut: usize,
    /// The plans to start from, and the last ones found.
    now: Vec<f64>,
    given: usize,
}

/// What `Plans::leads` tells of one of my moves at the start.
pub struct Lead<'l> {
    /// By leaf and pair of hands, and by given position read by halves: the odds to come there.
    pub cells: &'l [Vec<f64>],
    pub halves: &'l [f64],
    /// The odds that all that is met is read.
    pub read: f64,
    /// How much less, and how much more, what is not read may bring, the plans staying as they are.
    pub more: [f64; 2],
}

fn each(by: Option<&Moved>, size: usize, mut f: impl FnMut(usize, usize, f64)) {
    match by {
        None => (0..size).for_each(|c| f(c, c, 1.0)),
        Some(by) => {
            for ((i, j), p) in by.from.iter().zip(&by.to).zip(&by.by) {
                f(*i as usize, *j as usize, *p);
            }
        }
    }
}

impl Plans {
    pub fn new(given: &[Given], prior: [&[f64]; 2]) -> Self {
        // (what only leads to another position is that one)
        let past = |mut id: u32| {
            for _ in 0..given.len() {
                if given[id as usize].half {
                    break;
                }
                match (&given[id as usize].kind, &given[id as usize].acts[..]) {
                    (Kind::Chance, [edges]) => match edges {
                        [one] if one.by.iter().all(Option::is_none) => id = one.to,
                        _ => break,
                    },
                    _ => break,
                }
            }
            id
        };
        let ways: Vec<Vec<(u32, u32, &Edge)>> = given
            .iter()
            .map(|g| {
                let acts = g.acts.iter().enumerate();
                acts.flat_map(|(a, edges)| edges.iter().map(move |e| (a as u32, e)))
                    .map(|(a, e)| (a, past(e.to), e))
                    .collect()
            })
            .collect();
        // (a way back is cut, the rest put in order)
        const CUT: u32 = u32::MAX;
        let (mut state, mut back) = (
            vec![0u8; given.len()],
            FxHashMap::<(u32, usize), ()>::default(),
        );
        let (mut order, mut stack) = (vec![], vec![(0u32, 0usize)]);
        state[0] = 1;
        while let Some((at, next)) = stack.pop() {
            let Some((_, to, _)) = ways[at as usize].get(next) else {
                state[at as usize] = 2;
                order.push(at);
                continue;
            };
            stack.push((at, next + 1));
            match state[*to as usize] {
                0 => {
                    state[*to as usize] = 1;
                    stack.push((*to, 0));
                }
                1 => {
                    back.insert((at, next), ());
                }
                _ => {}
            }
        }
        order.reverse();
        let mut of = vec![CUT; given.len()];
        order
            .iter()
            .enumerate()
            .for_each(|(k, id)| of[*id as usize] = k as u32);
        let (mut spots, mut lines): (Vec<Spot>, Vec<Line>) = (vec![], vec![]);
        let (mut by, mut known) = (vec![], FxHashMap::default());
        let (mut at, mut plan, mut can, mut now) = ([0; 2], 0, vec![], vec![]);
        for id in &order {
            let g = &given[*id as usize];
            let first = lines.len();
            let acts = g.acts.len();
            for (n, (act, to, edge)) in ways[*id as usize].iter().enumerate() {
                let moved = [0, 1].map(|i| match &edge.by[i] {
                    None => SAME,
                    Some(rc) => *known.entry(Rc::as_ptr(rc)).or_insert_with(|| {
                        by.push(rc.clone());
                        by.len() as u32 - 1
                    }),
                });
                let to = if back.contains_key(&(*id, n)) {
                    CUT
                } else {
                    of[*to as usize]
                };
                lines.push(Line {
                    to,
                    act: *act,
                    by: moved,
                });
            }
            let spot = Spot {
                id: *id,
                half: g.half,
                kind: g.kind.clone(),
                lines: [first, lines.len()],
                acts,
                size: g.hands,
                at,
                plan,
            };
            if let Kind::Choice(side) = g.kind {
                can.resize(plan + g.hands[side] * acts, false);
                for line in &lines[first..] {
                    let by = by.get(line.by[side] as usize).map(|b: &Rc<Moved>| &**b);
                    each(by, g.hands[side], |c, _, _| {
                        can[plan + c * acts + line.act as usize] = true
                    });
                }
                plan = can.len();
                now.resize(plan, 0.0);
                if g.plan.len() == g.hands[side] * acts {
                    now[spot.plan..].copy_from_slice(g.plan);
                }
            }
            (0..2).for_each(|i| at[i] += g.hands[i]);
            spots.push(spot);
        }
        Self {
            odds: at.map(|n| vec![0.0; n]),
            all: [0, 1].map(|_| vec![0.0; spots.len()]),
            brought: [0, 1].map(|_| vec![0.0; lines.len()]),
            prior: prior.map(<[f64]>::to_vec),
            cut: back.len(),
            now,
            given: given.len(),
            spots,
            lines,
            by,
            can,
        }
    }

    fn moved(&self, by: u32) -> Option<&Moved> {
        self.by.get(by as usize).map(|b| &**b)
    }
    /// Each hand's shares of these; as much to each move it can make when they are all nothing.
    fn shares(&self, of: &[f64]) -> Vec<f64> {
        let mut out = of.to_vec();
        for spot in &self.spots {
            let Kind::Choice(side) = spot.kind else {
                continue;
            };
            for c in 0..spot.size[side] {
                let here = spot.plan + c * spot.acts..spot.plan + (c + 1) * spot.acts;
                let (out, can) = (&mut out[here.clone()], &self.can[here]);
                let all: f64 = out.iter().sum();
                let some = can.iter().filter(|x| **x).count().max(1) as f64;
                for (o, can) in out.iter_mut().zip(can) {
                    *o = match (all > 0.0, can) {
                        (true, _) => *o / all,
                        (_, true) => 1.0 / some,
                        _ => 0.0,
                    };
                }
            }
        }
        out
    }

    /// The odds of every hand everywhere, both sides keeping to these plans.
    fn brings(&mut self, plan: &[f64]) {
        for side in 0..2 {
            let prior = std::mem::take(&mut self.prior[side]);
            self.bring(side, plan, &prior);
            self.prior[side] = prior;
        }
    }
    fn bring(&mut self, side: usize, plan: &[f64], prior: &[f64]) {
        let mut odds = std::mem::take(&mut self.odds[side]);
        odds.fill(0.0);
        odds[..prior.len()].copy_from_slice(prior);
        for (s, spot) in self.spots.iter().enumerate() {
            let end = spot.at[side] + spot.size[side];
            let (before, after) = odds.split_at_mut(end);
            let here = &before[spot.at[side]..];
            let sum: f64 = here.iter().sum();
            self.all[side][s] = sum;
            let own = matches!(spot.kind, Kind::Choice(whose) if whose == side);
            for l in spot.lines[0]..spot.lines[1] {
                let line = &self.lines[l];
                self.brought[side][l] = 0.0;
                if line.to == u32::MAX || sum <= 0.0 {
                    continue;
                }
                let there = &mut after[self.spots[line.to as usize].at[side] - end..];
                let plan = &plan[spot.plan..];
                let by = self.by.get(line.by[side] as usize).map(|b| &**b);
                let mut all = 0.0;
                each(by, here.len(), |i, j, p| {
                    let odds = here[i]
                        * p
                        * if own {
                            plan[i * spot.acts + line.act as usize]
                        } else {
                            1.0
                        };
                    there[j] += odds;
                    all += odds;
                });
                self.brought[side][l] = all;
            }
        }
        self.odds[side] = odds;
    }

    /// What each hand of `side` is worth to it everywhere, against all the hands of the other at their odds, by this plan or by the
    /// best reply; `learnt`: the plan is improved on the way, this improvement counting so much. The worth of the moves at the start.
    fn weighs(
        &self,
        leaves: &[Leaf],
        side: usize,
        plan: &mut [f64],
        best: bool,
        learnt: Option<(&mut Learnt, f64)>,
        worth: &mut Vec<f64>,
    ) -> Vec<f64> {
        let (sign, other) = (if side == 0 { 1.0 } else { -1.0 }, 1 - side);
        worth.clear();
        worth.resize(self.odds[side].len(), 0.0);
        let mut learnt = learnt;
        let (mut values, mut rows): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
        for (s, spot) in self.spots.iter().enumerate().rev() {
            let (size, all) = (spot.size[side], self.all[other][s]);
            let own = matches!(spot.kind, Kind::Choice(whose) if whose == side);
            if all <= 0.0 && (!own || self.all[side][s] <= 0.0) {
                continue;
            }
            let end = spot.at[side] + size;
            let (before, after) = worth.split_at_mut(end);
            let here = &mut before[spot.at[side]..];
            match &spot.kind {
                Kind::End(value) => {
                    here.fill(sign * value * all);
                    continue;
                }
                Kind::Grid(leaf) => {
                    let theirs = &self.odds[other][spot.at[other]..][..spot.size[other]];
                    leaves[*leaf as usize].against(side, theirs, here, &mut rows);
                    continue;
                }
                _ => {}
            }
            let acts = if own { spot.acts } else { 1 };
            values.clear();
            values.resize(size * acts, 0.0);
            for l in spot.lines[0]..spot.lines[1] {
                let (line, brought) = (&self.lines[l], self.brought[other][l]);
                if line.to == u32::MAX || brought <= 0.0 {
                    continue;
                }
                // (this way there is a share of all the ways there: what is believed is the same by each)
                let to = line.to as usize;
                let share = brought / self.all[other][to];
                let act = if own { line.act as usize } else { 0 };
                let there = &after[self.spots[to].at[side] - end..];
                each(self.moved(line.by[side]), size, |i, j, p| {
                    values[i * acts + act] += share * p * there[j]
                });
            }
            if !own {
                here.copy_from_slice(&values);
                continue;
            }
            for (c, here) in here.iter_mut().enumerate() {
                let of = spot.plan + c * acts..spot.plan + (c + 1) * acts;
                let (values, can, plan) = (
                    &values[c * acts..][..acts],
                    &self.can[of.clone()],
                    &mut plan[of.clone()],
                );
                *here = match best {
                    true => values
                        .iter()
                        .zip(can)
                        .filter(|v| *v.1)
                        .map(|v| *v.0)
                        .reduce(f64::max)
                        .unwrap_or(0.0),
                    false => values.iter().zip(&*plan).map(|(v, p)| v * p).sum(),
                };
                if let Some((learnt, weight)) = &mut learnt {
                    let weight = *weight * self.odds[side][spot.at[side] + c];
                    let (regret, sum) = (&mut learnt.regret[of.clone()], &mut learnt.sum[of]);
                    let mut all = 0.0;
                    for a in (0..acts).filter(|a| can[*a]) {
                        sum[a] += weight * plan[a];
                        let gain = values[a] - *here;
                        regret[a] = (regret[a] + gain).max(0.0);
                        plan[a] = (regret[a] + gain).max(0.0);
                        all += plan[a];
                    }
                    let some = can.iter().filter(|x| **x).count() as f64;
                    for a in (0..acts).filter(|a| can[*a]) {
                        plan[a] = if all > 0.0 { plan[a] / all } else { 1.0 / some };
                    }
                }
            }
        }
        values
    }

    /// `mine`: which of my hands is the one I hold. It starts from the last plans found, and improves them `most` times.
    pub fn solve(
        &mut self,
        leaves: &[Leaf],
        mine: usize,
        most: usize,
        late: &dyn Fn() -> bool,
    ) -> Solved {
        let odds = self.prior[0][mine];
        let nothing = vec![0.0; self.can.len()];
        let mut now = self.shares(&self.now);
        let mut learnt = Learnt {
            regret: nothing.clone(),
            sum: nothing,
        };
        let mut found = Solved::default();
        let mut worth = vec![];
        for round in 1.. {
            for side in 0..2 {
                self.brings(&now);
                self.weighs(
                    leaves,
                    side,
                    &mut now,
                    false,
                    Some((&mut learnt, (round * round) as f64)),
                    &mut worth,
                );
            }
            let hurry = late();
            if round % BETWEEN != 0 && !hurry {
                continue;
            }
            let mut plan = self.shares(&learnt.sum);
            self.brings(&plan);
            let (mut slack, mut each, mut moves) = ([0.0; 2], 0.0, vec![]);
            let mut there = vec![];
            for side in 0..2 {
                self.weighs(leaves, side, &mut plan, false, None, &mut worth);
                let value = worth[..self.prior[side].len()].to_vec();
                if side == 0 {
                    there = vec![f32::NAN; self.given];
                    for (s, spot) in self.spots.iter().enumerate() {
                        let mass = self.all[0][s] * self.all[1][s];
                        if mass > 0.0 {
                            let of = spot.at[0]..spot.at[0] + spot.size[0];
                            let all = self.odds[0][of.clone()].iter().zip(&worth[of]);
                            there[spot.id as usize] =
                                (all.map(|(p, w)| p * w).sum::<f64>() / mass) as f32;
                        }
                    }
                }
                let first = self.weighs(leaves, side, &mut plan, true, None, &mut worth);
                let gains = worth.iter().zip(&value).map(|(a, b)| (a - b).max(0.0));
                slack[side] = gains
                    .clone()
                    .zip(&self.prior[side])
                    .map(|(g, p)| g * p)
                    .sum();
                if side == 0 {
                    each = gains.clone().nth(mine).unwrap_or(0.0);
                    if let Kind::Choice(0) = self.spots[0].kind {
                        let of = mine * self.spots[0].acts..(mine + 1) * self.spots[0].acts;
                        let all = plan[of.clone()]
                            .iter()
                            .zip(&first[of.clone()])
                            .zip(&self.can[of]);
                        moves = all
                            .map(|((p, v), can)| (*p, if *can { *v } else { f64::NAN }))
                            .collect();
                    }
                }
            }
            let ends = hurry || off(slack, each, odds) < SOLVED || round >= most.min(LAST);
            if ends
                || found.rounds == 0
                || off(slack, each, odds) < off(found.slack, found.each, odds)
            {
                let over = self
                    .spots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| matches!(s.kind, Kind::End(v) if v.abs() == 1.0));
                let over = over.map(|(s, _)| self.all[0][s] * self.all[1][s]).sum();
                found = Solved {
                    moves,
                    slack,
                    each,
                    rounds: round,
                    cut: self.cut,
                    over,
                    worth: there,
                };
                self.now = plan;
            }
            if ends {
                break;
            }
        }
        found
    }

    /// The last plan found at each given position where a side chooses.
    pub fn found(&self) -> impl Iterator<Item = (u32, &[f64])> {
        self.spots.iter().filter_map(|spot| match spot.kind {
            Kind::Choice(side) => Some((
                spot.id,
                &self.now[spot.plan..][..spot.size[side] * spot.acts],
            )),
            _ => None,
        })
    }

    /// Which of my hands at each leaf the one I hold can have become.
    pub fn becomes(&mut self, mine: usize, leaves: usize) -> Vec<Vec<bool>> {
        let even = self.shares(&vec![0.0; self.can.len()]);
        let mut from = vec![0.0; self.prior[0].len()];
        from[mine] = 1.0;
        self.bring(0, &even, &from);
        let mut out = vec![vec![]; leaves];
        for spot in &self.spots {
            if let Kind::Grid(leaf) = spot.kind {
                let mine: &mut Vec<bool> = &mut out[leaf as usize];
                mine.resize(spot.size[0], false);
                let odds = &self.odds[0][spot.at[0]..];
                mine.iter_mut().zip(odds).for_each(|(m, p)| *m |= *p > 0.0);
            }
        }
        out
    }

    /// The odds of every pair of hands at every leaf, by the last plans, each move being tried `tries` of the time all the same:
    /// for my hand after each of these moves of the start, then for the other hands I may hold (when there is one). Told to `sees`
    /// one after the other.
    pub fn leads(
        &mut self,
        leaves: &[Leaf],
        mine: usize,
        tries: f64,
        acts: &[usize],
        sees: &mut dyn FnMut(&Lead),
    ) {
        let even = self.shares(&vec![0.0; self.can.len()]);
        let mut plan = self.shares(&self.now);
        plan.iter_mut()
            .zip(&even)
            .for_each(|(p, e)| *p += tries * (e - *p));
        self.brings(&plan);
        let mut from = vec![0.0; self.prior[0].len()];
        from[mine] = 1.0;
        let first =
            matches!(self.spots[0].kind, Kind::Choice(0)).then(|| mine * self.spots[0].acts);
        let mut asked: Vec<(Vec<f64>, Option<usize>)> =
            acts.iter().map(|a| (from.clone(), Some(*a))).collect();
        let others = 1.0 - self.prior[0][mine];
        if others > 1e-12 {
            let mut all: Vec<f64> = self.prior[0].iter().map(|p| p / others).collect();
            all[mine] = 0.0;
            asked.push((all, None));
        }
        let mut out: Vec<Vec<f64>> = leaves.iter().map(|l| vec![0.0; l.worth.len()]).collect();
        let mut halves = vec![0.0; self.given];
        let mut clear = vec![0.0; self.spots.len()];
        for (from, act) in asked {
            let mut plan = plan.clone();
            if let (Some(act), Some(first)) = (act, first) {
                plan[first..first + self.spots[0].acts].fill(0.0);
                plan[first + act] = 1.0;
            }
            self.bring(0, &plan, &from);
            out.iter_mut().for_each(|o| o.fill(0.0));
            halves.fill(0.0);
            clear.fill(0.0);
            clear[0] = self.all[0][0] * self.all[1][0];
            let (mut read, mut left, mut more) = (0.0, 0.0, [0.0; 2]);
            for (s, spot) in self
                .spots
                .iter()
                .enumerate()
                .filter(|(s, _)| self.all[0][*s] > 0.0)
            {
                // (the share of the ways here that pass by nothing read by halves)
                let mass = self.all[0][s] * self.all[1][s];
                let share = if mass > 0.0 { clear[s] / mass } else { 0.0 };
                if spot.half {
                    halves[spot.id as usize] = mass;
                } else {
                    for l in
                        (spot.lines[0]..spot.lines[1]).filter(|l| self.lines[*l].to != u32::MAX)
                    {
                        clear[self.lines[l].to as usize] +=
                            share * self.brought[0][l] * self.brought[1][l];
                    }
                }
                match spot.kind {
                    Kind::End(_) if !spot.half => read += clear[s],
                    Kind::Grid(leaf) => {
                        let (leaf, out) = (&leaves[leaf as usize], &mut out[leaf as usize]);
                        let theirs = &self.odds[1][spot.at[1]..][..spot.size[1]];
                        for (row, p) in leaf
                            .row
                            .iter()
                            .zip(&self.odds[0][spot.at[0]..])
                            .filter(|r| *r.1 > 0.0)
                        {
                            let of = *row as usize * leaf.theirs..(*row as usize + 1) * leaf.theirs;
                            let known = leaf.known[of.clone()].iter().zip(&leaf.worth[of.clone()]);
                            for ((o, q), (known, worth)) in
                                out[of].iter_mut().zip(theirs).zip(known)
                            {
                                *o += p * q;
                                if *known == Known::Read {
                                    read += share * p * q;
                                } else {
                                    left += share * p * q;
                                    more[0] += share * p * q * (worth - leaf.between[0]);
                                    more[1] += share * p * q * (leaf.between[1] - worth);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            // (what lies past something read by halves may be anything)
            let past = 2.0 * (1.0 - read - left).max(0.0);
            sees(&Lead {
                cells: &out,
                halves: &halves,
                read,
                more: more.map(|m| m + past),
            });
        }
    }

    /// How long the products of all the grids take, once for each side.
    pub fn grids(&self, leaves: &[Leaf]) -> f64 {
        let began = Instant::now();
        let (mut out, mut rows) = (vec![], vec![]);
        for spot in &self.spots {
            if let Kind::Grid(leaf) = spot.kind {
                for side in 0..2 {
                    out.clear();
                    out.resize(spot.size[side], 0.0);
                    let theirs = &self.odds[1 - side][spot.at[1 - side]..][..spot.size[1 - side]];
                    leaves[leaf as usize].against(side, theirs, &mut out, &mut rows);
                    std::hint::black_box(&out);
                }
            }
        }
        began.elapsed().as_secs_f64()
    }
}
