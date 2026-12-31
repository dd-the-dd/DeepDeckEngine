//! The two plans over positions already read, neither seeing the other's hand. A plan and what a hand is worth are lists by class
//! of hands, those nothing read below tells apart (`asked`): only the ends are grids. Regret matching (CFR+, guessing each time
//! that the next gains are the last ones), over every class and every chance at its own weight; what each side could still gain by
//! its best reply is measured.

use super::asked::{Part, Parts, SAME};
use super::game::{LAST, SOLVED, off};
use super::hands::Moved;
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// How many improvements between two measures of what is left to gain.
const BETWEEN: usize = 25;
/// The classes of hands of all the positions together, and those of a plan by move, at most: with what is found of them, about a
/// gigabyte.
const ROOM: usize = 20_000_000;
/// A way back to a position already passed.
const CUT: u32 = u32::MAX;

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
    pub plan: Option<&'g Plan>,
}
/// The last plan found where a side chooses, by class of its hands then and by move.
pub struct Plan {
    part: Rc<Part>,
    odds: Box<[f64]>,
}

/// What an end is worth to each pair of classes of hands, as far as it is read.
#[derive(Default)]
pub struct Leaf {
    /// By side, the classes (`Parts`): the hands with which it is worth the same.
    pub part: [u32; 2],
    /// By class of mine, then by class of theirs.
    pub worth: Vec<f64>,
}
impl Leaf {
    /// The worth times the odds of the other side's classes, for each class of `side`.
    fn against(&self, side: usize, theirs: &[f64], out: &mut [f64]) {
        if side == 0 {
            for (o, row) in out.iter_mut().zip(self.worth.chunks(theirs.len())) {
                *o = row.iter().zip(theirs).map(|(v, p)| v * p).sum();
            }
            return;
        }
        out.fill(0.0);
        for (row, p) in self.worth.chunks(out.len()).zip(theirs) {
            out.iter_mut().zip(row).for_each(|(o, v)| *o -= p * v);
        }
    }
}

struct Line {
    to: u32,
    act: u32,
    /// By side, what becomes of its classes (`Plans::by`), and of its hands (`Parts`).
    by: [u32; 2],
    each: [u32; 2],
}
struct Spot {
    /// Its place among the given ones.
    id: u32,
    half: bool,
    kind: Kind,
    lines: [usize; 2],
    acts: usize,
    /// By side: how many hands, their classes, how many, and where they are in the lists.
    hands: [usize; 2],
    part: [u32; 2],
    size: [usize; 2],
    at: [usize; 2],
    /// Where its moves are in the plans, by class then by move.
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
    /// By side and class at the start.
    prior: [Vec<f64>; 2],
    /// By side, the odds that each of its classes comes there by chance and by its own plan; their sums by spot and by line.
    odds: [Vec<f64>; 2],
    all: [Vec<f64>; 2],
    brought: [Vec<f64>; 2],
    can: Vec<bool>,
    cut: usize,
    /// The plans to start from, and the last ones found.
    now: Vec<f64>,
    given: usize,
}

/// What `Plans::walks` meets. By lead: one of my moves at the start with the hand I hold, then all the other hands I may hold.
pub enum Met<'m> {
    /// A given position read by halves: the odds to come there by lead, and with any hand.
    Half(u32, &'m [f64], f64),
    /// The game is over, or nothing is to be read: the odds to come there past nothing read by halves, by lead.
    Over(&'m [f64]),
    End(&'m There<'m>),
}
/// The end of what is read, and who comes there.
pub struct There<'m> {
    pub leaf: u32,
    /// The odds of each hand of theirs; by lead those of mine, and the share of the ways there past nothing read by halves.
    pub theirs: &'m [f64],
    pub mine: &'m [Vec<(u32, f64)>],
    pub clear: &'m [f64],
    /// The odds that I come there, whatever my hand.
    pub any: f64,
}
/// Whom `Plans::walks` follows.
pub struct Walk<'w> {
    /// Their hands at the start, and which of mine is the one I hold.
    pub prior: &'w [f64],
    pub mine: usize,
    /// The moves at the start that are leads; and all my other hands when they are one, their odds at the start.
    pub acts: &'w [usize],
    pub others: Option<&'w [f64]>,
    /// Each move is made so often whatever the plans.
    pub tries: f64,
}
/// What `Plans::walks` brings to a position: the odds of their hands, of mine by lead (few of them, or all), and by lead those of
/// the ways past nothing read by halves.
#[derive(Default)]
struct Brought {
    /// (one list for all the positions between which it does not change)
    theirs: Rc<Vec<f64>>,
    few: Vec<(u32, u32, f64)>,
    others: Rc<Vec<f64>>,
    clear: Vec<f64>,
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
    /// None: too many classes of hands to keep.
    pub fn new(
        given: &[Given],
        prior: [&[f64]; 2],
        leaves: &[Leaf],
        parts: &mut Parts,
    ) -> Option<Self> {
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
        // (what is asked of the hands, from the ends up)
        let mut asked = vec![[0u32; 2]; given.len()];
        for id in &order {
            let g = &given[*id as usize];
            asked[*id as usize] = [0, 1].map(|i| match g.kind {
                Kind::End(_) => parts.one(g.hands[i]),
                Kind::Grid(leaf) => leaves[leaf as usize].part[i],
                _ => {
                    let mut all = parts.one(g.hands[i]);
                    for (n, (_, to, edge)) in ways[*id as usize].iter().enumerate() {
                        let after = match back.contains_key(&(*id, n)) {
                            true => parts.one(given[*to as usize].hands[i]),
                            false => asked[*to as usize][i],
                        };
                        let by = parts.rank(edge.by[i].as_ref());
                        let before = parts.before(by, g.hands[i], after);
                        all = parts.both(all, before);
                    }
                    all
                }
            });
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
            let part = asked[*id as usize];
            let size = part.map(|p| parts.size(p));
            let first = lines.len();
            let acts = g.acts.len();
            for (n, (act, to, edge)) in ways[*id as usize].iter().enumerate() {
                let cut = back.contains_key(&(*id, n));
                let each = [0, 1].map(|i| parts.rank(edge.by[i].as_ref()));
                let moved = [0, 1].map(|i| {
                    let after = match cut {
                        true => parts.one(given[*to as usize].hands[i]),
                        false => asked[*to as usize][i],
                    };
                    let lump = parts.lump(each[i], part[i], after);
                    lump.map_or(SAME, |rc| {
                        *known.entry(Rc::as_ptr(&rc)).or_insert_with(|| {
                            by.push(rc.clone());
                            by.len() as u32 - 1
                        })
                    })
                });
                lines.push(Line {
                    to: if cut { CUT } else { of[*to as usize] },
                    act: *act,
                    by: moved,
                    each,
                });
            }
            let spot = Spot {
                id: *id,
                half: g.half,
                kind: g.kind.clone(),
                lines: [first, lines.len()],
                acts,
                hands: g.hands,
                part,
                size,
                at,
                plan,
            };
            if let Kind::Choice(side) = g.kind {
                can.resize(plan + size[side] * acts, false);
                for line in &lines[first..] {
                    let by = by.get(line.by[side] as usize).map(|b: &Rc<Moved>| &**b);
                    each(by, size[side], |c, _, _| {
                        can[plan + c * acts + line.act as usize] = true
                    });
                }
                now.resize(can.len(), 0.0);
                let last = g
                    .plan
                    .filter(|p| p.odds.len() == p.part.firsts.len() * acts);
                for (c, hand) in parts.get(part[side]).firsts.iter().enumerate() {
                    if let Some(last) = last {
                        let was = last.part.of[*hand as usize] as usize * acts;
                        now[plan + c * acts..][..acts].copy_from_slice(&last.odds[was..][..acts]);
                    }
                }
                plan = can.len();
            }
            (0..2).for_each(|i| at[i] += size[i]);
            spots.push(spot);
            if at[0] + at[1] + plan > ROOM {
                return None;
            }
        }
        let start = [0, 1].map(|i| {
            let mut all = vec![0.0; spots[0].size[i]];
            let of = &parts.get(spots[0].part[i]).of;
            of.iter()
                .zip(prior[i])
                .for_each(|(c, p)| all[*c as usize] += p);
            all
        });
        Some(Self {
            odds: at.map(|n| vec![0.0; n]),
            all: [0, 1].map(|_| vec![0.0; spots.len()]),
            brought: [0, 1].map(|_| vec![0.0; lines.len()]),
            prior: start,
            cut: back.len(),
            now,
            given: given.len(),
            spots,
            lines,
            by,
            can,
        })
    }

    /// The classes of my hands at the start.
    pub fn starts(&self) -> u32 {
        self.spots[0].part[0]
    }
    /// By side, the classes of hands at a position on average and at most, and the same for the hands.
    pub fn sizes(&self) -> [[f64; 4]; 2] {
        let n = self.spots.len() as f64;
        [0, 1].map(|i| {
            let of = |f: &dyn Fn(&Spot) -> usize| {
                let all = self.spots.iter().map(f);
                [
                    all.clone().sum::<usize>() as f64 / n,
                    all.max().unwrap_or(0) as f64,
                ]
            };
            let ([a, b], [c, d]) = (of(&|s| s.size[i]), of(&|s| s.hands[i]));
            [a, b, c, d]
        })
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
                if line.to == CUT || sum <= 0.0 {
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
        let mut values: Vec<f64> = vec![];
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
                    leaves[*leaf as usize].against(side, theirs, here);
                    continue;
                }
                _ => {}
            }
            let acts = if own { spot.acts } else { 1 };
            values.clear();
            values.resize(size * acts, 0.0);
            for l in spot.lines[0]..spot.lines[1] {
                let (line, brought) = (&self.lines[l], self.brought[other][l]);
                if line.to == CUT || brought <= 0.0 {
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

    /// `mine`: the class at the start of the hand I hold. It starts from the last plans found, and improves them `most` times.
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
            let ends = hurry || off(slack, each, odds) < SOLVED / 4.0 || round >= most.min(LAST);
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
    pub fn found<'p>(&'p self, parts: &'p Parts) -> impl Iterator<Item = (u32, Plan)> + 'p {
        self.spots.iter().filter_map(|spot| match spot.kind {
            Kind::Choice(side) => Some((
                spot.id,
                Plan {
                    part: parts.get(spot.part[side]).clone(),
                    odds: self.now[spot.plan..][..spot.size[side] * spot.acts].into(),
                },
            )),
            _ => None,
        })
    }

    /// Goes down hand by hand from the start by the last plans, and tells `sees` what is met.
    pub fn walks(&mut self, parts: &Parts, walk: &Walk, sees: &mut dyn FnMut(Met)) {
        let Walk {
            prior,
            mine,
            acts,
            others,
            tries,
        } = *walk;
        let even = self.shares(&vec![0.0; self.can.len()]);
        let mut plan = self.shares(&self.now);
        plan.iter_mut()
            .zip(&even)
            .for_each(|(p, e)| *p += tries * (e - *p));
        let start = std::mem::take(&mut self.prior[0]);
        self.bring(0, &plan, &start);
        self.prior[0] = start;
        let leads = acts.len() + usize::from(others.is_some());
        let chooses = matches!(self.spots[0].kind, Kind::Choice(0));
        let mut there: Vec<Brought> = self.spots.iter().map(|_| Brought::default()).collect();
        there[0] = Brought {
            theirs: Rc::new(prior.to_vec()),
            few: (0..acts.len())
                .map(|l| (l as u32, mine as u32, 1.0))
                .collect(),
            others: Rc::new(others.map_or(vec![], <[f64]>::to_vec)),
            clear: vec![1.0; leads],
        };
        for (s, spot) in self.spots.iter().enumerate() {
            let mut here = std::mem::take(&mut there[s]);
            let theirs: f64 = here.theirs.iter().sum();
            if theirs <= 0.0 {
                continue;
            }
            here.few.sort_unstable_by_key(|f| (f.0, f.1));
            here.few.dedup_by(|a, b| {
                let same = (a.0, a.1) == (b.0, b.1);
                b.2 += if same { a.2 } else { 0.0 };
                same
            });
            let mut mass = vec![0.0; leads];
            here.few.iter().for_each(|f| mass[f.0 as usize] += f.2);
            if others.is_some() {
                mass[leads - 1] = here.others.iter().sum();
            }
            mass.iter_mut().for_each(|m| *m *= theirs);
            here.clear.resize(leads, 0.0);
            let any = self.all[0][s];
            match spot.kind {
                _ if spot.half => sees(Met::Half(spot.id, &mass, any * theirs)),
                Kind::End(_) => sees(Met::Over(&here.clear)),
                Kind::Grid(leaf) => {
                    let mut own = vec![vec![]; acts.len()];
                    for (l, hand, p) in &here.few {
                        own[*l as usize].push((*hand, *p));
                    }
                    if others.is_some() {
                        let all = here.others.iter().enumerate().filter(|p| *p.1 > 0.0);
                        own.push(all.map(|(h, p)| (h as u32, *p)).collect());
                    }
                    let clear = here.clear.iter().zip(&mass);
                    let clear = clear.map(|(c, m)| if *m > 0.0 { c / m } else { 0.0 });
                    sees(Met::End(&There {
                        leaf,
                        theirs: &here.theirs,
                        mine: &own,
                        clear: &clear.collect::<Vec<f64>>(),
                        any,
                    }));
                }
                _ => {}
            }
            // (the share of its hand's plan a move has)
            let odds = |side: usize, hand: u32, act: u32| match spot.kind {
                Kind::Choice(whose) if whose == side => {
                    let class = parts.get(spot.part[side]).of[hand as usize] as usize;
                    plan[spot.plan + class * spot.acts + act as usize]
                }
                _ => 1.0,
            };
            for line in &self.lines[spot.lines[0]..spot.lines[1]] {
                if line.to == CUT {
                    continue;
                }
                let next = &self.spots[line.to as usize];
                let to = &mut there[line.to as usize];
                let moved = line.each.map(|by| parts.moved(by).map(|b| &**b));
                let goes = |side: usize, from: &Rc<Vec<f64>>, to: &mut Rc<Vec<f64>>| {
                    let own = matches!(spot.kind, Kind::Choice(whose) if whose == side);
                    if moved[side].is_none() && !own && to.is_empty() {
                        *to = from.clone();
                        return from.iter().sum();
                    }
                    let to = Rc::make_mut(to);
                    to.resize(next.hands[side], 0.0);
                    let mut all = 0.0;
                    each(moved[side], from.len(), |i, j, p| {
                        if from[i] > 0.0 {
                            let p = from[i] * p * odds(side, i as u32, line.act);
                            to[j] += p;
                            all += p;
                        }
                    });
                    all
                };
                let q = goes(1, &here.theirs, &mut to.theirs);
                to.clear.resize(leads, 0.0);
                let mut mine = vec![0.0; leads];
                for (l, hand, p) in &here.few {
                    let p = p * match s == 0 && chooses {
                        true => f64::from(u8::from(acts[*l as usize] == line.act as usize)),
                        false => odds(0, *hand, line.act),
                    };
                    let mut adds = |h: u32, p: f64| {
                        if p > 0.0 {
                            to.few.push((*l, h, p));
                            mine[*l as usize] += p;
                        }
                    };
                    match moved[0] {
                        None => adds(*hand, p),
                        Some(by) => by.from(*hand).for_each(|(h, q)| adds(h, p * q)),
                    }
                }
                if others.is_some() {
                    mine[leads - 1] = goes(0, &here.others, &mut to.others);
                }
                if !spot.half {
                    for l in (0..leads).filter(|l| mass[*l] > 0.0) {
                        to.clear[l] += here.clear[l] / mass[l] * mine[l] * q;
                    }
                }
            }
        }
    }
}
