//! Two plans, one a side, neither knowing what the other holds: V(E, P, Q) on the part of the game that was opened.
//!
//! The spots are whole positions, hands included. What a side can tell apart is a `set`: all the spots of one set are the same
//! to it, and its plan gives them the same odds. So a plan is one over all my possible hands, one over theirs, and what each
//! believes after a move follows from the plans by itself (the odds with which each spot of a set is reached). A set has to
//! tell what its player did and saw before: two sets of one player never come each before the other (`Solved::forgets`).
//!
//! Solved by regret matching (CFR+, each time guessing that the next gains are the last ones): both plans are improved in turn
//! against each other, over every spot and every chance branch at its own weight. Nothing is drawn at random and the same game
//! gives the same answer. The error left is measured: what each side would gain by the best reply to the other's plan
//! (`Solved::slack`), which is computed exactly. The value of the game is between the two.

/// A spot of the game. Values are won less lost, for the side 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    End(f64),
    Chance(Vec<(f64, u32)>),
    /// The side that chooses, what it can tell of the spot, and where each choice leads, in the same order all over the set.
    Choice {
        side: u8,
        set: u32,
        to: Vec<u32>,
    },
}

/// The two plans found and what they are worth.
#[derive(Clone, Debug, Default)]
pub struct Solved {
    /// By spot, for the side 0, both keeping to their plans.
    pub value: Vec<f64>,
    /// By set, the odds of each choice.
    pub plan: Vec<Vec<f64>>,
    /// By spot, the odds that it is reached.
    pub reached: Vec<f64>,
    /// By spot, for the side 0, when it answers the other's plan the best way.
    pub best: Vec<f64>,
    /// What each side would still gain by the best reply.
    pub slack: [f64; 2],
    /// The most the side 0 would still gain from one of the first positions, whatever its odds: a hand seldom held weighs next
    /// to nothing in `slack`, and may still be played badly.
    pub each: f64,
    /// Ways back to a spot already passed, cut and worth nothing to either side.
    pub cut: usize,
    /// By side, its best reply were all the ends not known yet to go its way: what it chooses by set, and what the game is then
    /// worth to the side 0. The game is worth something between the two, whatever these ends are.
    pub hope: [(Vec<usize>, f64); 2],
    /// Sets that come before themselves for the side that chooses there: it forgot something, and its best reply is not exact.
    pub forgets: usize,
    /// Improvements made of each plan.
    pub rounds: usize,
}

/// How many improvements between two measures of what is left to gain.
const BETWEEN: usize = 25;

/// The plans, kept from one solving to the next: a game with more spots opened starts from them.
#[derive(Default)]
pub struct Plans {
    /// By set, what each choice would have gained so far.
    regret: Vec<Vec<f64>>,
}

/// The spots laid out flat, the last ones first.
struct Laid<'a> {
    spots: &'a [Spot],
    last_first: Vec<u32>,
    /// By side: its spots and its sets, each after all that its best reply depends on.
    replies: [Vec<Step>; 2],
    /// By set, its spots.
    of_set: Vec<Vec<u32>>,
    sides: Vec<u8>,
}
#[derive(Clone, Copy)]
enum Step {
    At(u32),
    Set(u32),
}

fn to_of(spot: &Spot, i: usize) -> Option<u32> {
    match spot {
        Spot::End(_) => None,
        Spot::Chance(to) => to.get(i).map(|t| t.1),
        Spot::Choice { to, .. } => to.get(i).copied(),
    }
}

/// The spots from the last to the first; a way back to a spot on the same way is cut, and worth nothing to either side.
fn order(spots: &mut [Spot], root: u32) -> (Vec<u32>, usize) {
    let last = spots.len() as u32 - 1; // (the spot worth nothing, put there by `solve`)
    let mut state = vec![0u8; spots.len()];
    state[last as usize] = 2;
    let mut out = vec![last];
    let mut cut = 0;
    let mut stack = vec![(root, 0usize)];
    state[root as usize] = 1;
    while let Some((at, next)) = stack.pop() {
        let Some(to) = to_of(&spots[at as usize], next) else {
            state[at as usize] = 2;
            out.push(at);
            continue;
        };
        stack.push((at, next + 1));
        match state[to as usize] {
            0 => {
                state[to as usize] = 1;
                stack.push((to, 0));
            }
            1 => {
                cut += 1;
                match &mut spots[at as usize] {
                    Spot::Chance(all) => all[next].1 = last,
                    Spot::Choice { to, .. } => to[next] = last,
                    Spot::End(_) => {}
                }
            }
            _ => {}
        }
    }
    (out, cut)
}

/// The spots and the sets of `side`, each after what its best reply needs: a set needs all that follows any of its spots.
fn replies(spots: &[Spot], of_set: &[Vec<u32>], side: u8) -> (Vec<Step>, usize) {
    // (a spot where it chooses waits for its set)
    let set_of = |at: u32| match &spots[at as usize] {
        Spot::Choice {
            side: whose, set, ..
        } if *whose == side => Some(*set),
        _ => None,
    };
    let (mut seen, mut met) = (vec![0u8; spots.len()], vec![0u8; of_set.len()]);
    let (mut out, mut forgets) = (vec![], 0);
    // (a set: which of its spots, which of the choices)
    let mut stack: Vec<(Step, usize, usize)> = vec![(Step::At(0), 0, 0)];
    seen[0] = 1;
    while let Some((step, i, j)) = stack.pop() {
        let next = match step {
            Step::At(at) => {
                if let Some(set) = set_of(at) {
                    if met[set as usize] == 0 {
                        met[set as usize] = 1;
                        stack.push((step, 0, 0));
                        stack.push((Step::Set(set), 0, 0));
                        continue;
                    }
                    forgets += usize::from(met[set as usize] == 1);
                    None
                } else {
                    to_of(&spots[at as usize], i).inspect(|_| stack.push((step, i + 1, 0)))
                }
            }
            Step::Set(set) => {
                let Some(at) = of_set[set as usize].get(i) else {
                    met[set as usize] = 2;
                    out.push(step);
                    continue;
                };
                match to_of(&spots[*at as usize], j) {
                    None => {
                        stack.push((step, i + 1, 0));
                        continue;
                    }
                    Some(to) => {
                        stack.push((step, i, j + 1));
                        Some(to)
                    }
                }
            }
        };
        match next {
            None => out.push(step),
            Some(to) if seen[to as usize] == 0 => {
                seen[to as usize] = 1;
                stack.push((Step::At(to), 0, 0));
            }
            Some(_) => {}
        }
    }
    (out, forgets)
}

fn share(of: &[f64]) -> Vec<f64> {
    let all: f64 = of.iter().sum();
    match all > 0.0 {
        true => of.iter().map(|x| x / all).collect(),
        false => vec![1.0 / of.len() as f64; of.len()],
    }
}

impl Laid<'_> {
    /// The odds that chance and the other side bring to each spot, then those `side` gives itself, the other side left out
    /// (each of its choices as likely): what its own plan is weighed by, wherever the other side goes.
    fn brought(&self, now: &[Vec<f64>], side: u8) -> (Vec<f64>, Vec<f64>) {
        let (mut others, mut own) = (vec![0.0; self.spots.len()], vec![0.0; self.spots.len()]);
        (others[0], own[0]) = (1.0, 1.0);
        for at in self.last_first.iter().rev() {
            let at = *at as usize;
            let (a, b) = (others[at], own[at]);
            match &self.spots[at] {
                Spot::End(_) => {}
                Spot::Chance(to) => {
                    for (p, next) in to {
                        others[*next as usize] += p * a;
                        own[*next as usize] += p * b;
                    }
                }
                Spot::Choice {
                    side: whose,
                    set,
                    to,
                } => {
                    let even = 1.0 / to.len() as f64;
                    for (p, next) in now[*set as usize].iter().zip(to) {
                        let (x, y) = if *whose == side {
                            (1.0, *p)
                        } else {
                            (*p, even)
                        };
                        others[*next as usize] += x * a;
                        own[*next as usize] += y * b;
                    }
                }
            }
        }
        (others, own)
    }
    fn reached(&self, now: &[Vec<f64>]) -> Vec<f64> {
        let mut all = vec![0.0; self.spots.len()];
        all[0] = 1.0;
        for at in self.last_first.iter().rev() {
            let here = all[*at as usize];
            match &self.spots[*at as usize] {
                Spot::End(_) => {}
                Spot::Chance(to) => to.iter().for_each(|(p, n)| all[*n as usize] += p * here),
                Spot::Choice { set, to, .. } => {
                    let odds = now[*set as usize].iter().zip(to);
                    odds.for_each(|(p, n)| all[*n as usize] += p * here);
                }
            }
        }
        all
    }
    fn value(&self, at: u32, now: &[Vec<f64>], value: &[f64]) -> f64 {
        match &self.spots[at as usize] {
            Spot::End(v) => *v,
            Spot::Chance(to) => to.iter().map(|(p, n)| p * value[*n as usize]).sum(),
            Spot::Choice { set, to, .. } => {
                let odds = now[*set as usize].iter().zip(to);
                odds.map(|(p, n)| p * value[*n as usize]).sum()
            }
        }
    }
    fn values(&self, now: &[Vec<f64>], value: &mut [f64]) {
        for at in &self.last_first {
            value[*at as usize] = self.value(*at, now, value);
        }
    }
    /// The best reply of `side` to the plan of the other: one choice for a whole set, taken once all that follows it is known.
    /// By spot, its value; what reaches a set is what chance and the other side bring.
    /// `open`: the ends taken to go its way.
    fn reply(&self, now: &[Vec<f64>], side: u8, open: &[bool]) -> (Vec<f64>, Vec<usize>) {
        let (others, _) = self.brought(now, side);
        let sign = if side == 0 { 1.0 } else { -1.0 };
        let mut best = vec![0.0; self.spots.len()];
        let mut choices = vec![0; self.of_set.len()];
        for step in &self.replies[usize::from(side)] {
            match step {
                Step::At(at) => {
                    let own = matches!(&self.spots[*at as usize], Spot::Choice { side: whose, .. } if *whose == side);
                    if open.get(*at as usize).is_some_and(|open| *open) {
                        best[*at as usize] = sign;
                    } else if !own {
                        best[*at as usize] = self.value(*at, now, &best);
                    }
                }
                Step::Set(set) => {
                    let all = &self.of_set[*set as usize];
                    let mut gains = vec![0.0; now[*set as usize].len()];
                    for at in all {
                        for (i, gain) in gains.iter_mut().enumerate() {
                            let to = to_of(&self.spots[*at as usize], i).expect("as many choices");
                            *gain += sign * others[*at as usize] * best[to as usize];
                        }
                    }
                    let most = gains.iter().copied().fold(f64::MIN, f64::max);
                    let chosen = gains.iter().position(|g| *g >= most).unwrap_or(0);
                    choices[*set as usize] = chosen;
                    for at in all {
                        let to = to_of(&self.spots[*at as usize], chosen).expect("a choice");
                        best[*at as usize] = best[to as usize];
                    }
                }
            }
        }
        (best, choices)
    }
}

impl Plans {
    /// Both plans improved until `stop` says so, asked now and then with the improvements made and what is still to gain.
    /// The spot 0 is where the game starts. `open`: the ends whose value is not known yet.
    pub fn solve(
        &mut self,
        mut spots: Vec<Spot>,
        open: &[bool],
        stop: &mut dyn FnMut(usize, [f64; 2], f64) -> bool,
    ) -> Solved {
        let known = spots.len();
        spots.push(Spot::End(0.0));
        let (last_first, cut) = order(&mut spots, 0);
        let (mut of_set, mut sides): (Vec<Vec<u32>>, Vec<u8>) = (vec![], vec![]);
        for at in &last_first {
            if let Spot::Choice { side, set, to } = &spots[*at as usize] {
                let set = *set as usize;
                if of_set.len() <= set {
                    of_set.resize(set + 1, vec![]);
                    sides.resize(set + 1, 0);
                }
                if self.regret.len() <= set {
                    self.regret.resize(set + 1, vec![]);
                }
                if self.regret[set].len() != to.len() {
                    self.regret[set] = vec![0.0; to.len()];
                }
                sides[set] = *side;
                of_set[set].push(*at);
            }
        }
        // (a set nothing leads to any more keeps its place)
        self.regret
            .resize(self.regret.len().max(of_set.len()), vec![]);
        of_set.resize(self.regret.len(), vec![]);
        sides.resize(self.regret.len(), 0);
        let ((mine, a), (theirs, b)) = (replies(&spots, &of_set, 0), replies(&spots, &of_set, 1));
        let laid = Laid {
            spots: &spots,
            last_first,
            replies: [mine, theirs],
            of_set,
            sides,
        };
        // (the values under a set have moved since: what was learnt weighs less)
        self.regret.iter_mut().flatten().for_each(|r| *r *= 0.1);
        let mut now: Vec<Vec<f64>> = self.regret.iter().map(|r| share(r)).collect();
        let mut sum: Vec<Vec<f64>> = now.iter().map(|r| vec![0.0; r.len()]).collect();
        let mut value = vec![0.0; spots.len()];
        let mut best: Option<Solved> = None;
        for round in 1.. {
            for side in 0..2u8 {
                let sign = if side == 0 { 1.0 } else { -1.0 };
                let (others, own) = laid.brought(&now, side);
                laid.values(&now, &mut value);
                for (set, all) in laid.of_set.iter().enumerate() {
                    if laid.sides[set] != side || now[set].len() < 2 {
                        continue;
                    }
                    let mut gains = vec![0.0; now[set].len()];
                    let mut mine = 0.0;
                    for at in all {
                        let at = *at as usize;
                        mine += own[at];
                        for (i, gain) in gains.iter_mut().enumerate() {
                            let to =
                                to_of(&spots[at], i).expect("as many choices all over the set");
                            *gain += sign * others[at] * (value[to as usize] - value[at]);
                        }
                    }
                    // (the later plans weigh more: the first ones know nothing)
                    let weight = mine * (round * round) as f64;
                    let regret = &mut self.regret[set];
                    for i in 0..gains.len() {
                        sum[set][i] += weight * now[set][i];
                        regret[i] = (regret[i] + gains[i]).max(0.0);
                    }
                    let guess: Vec<f64> = regret
                        .iter()
                        .zip(&gains)
                        .map(|(r, g)| (r + g).max(0.0))
                        .collect();
                    now[set] = share(&guess);
                }
            }
            if round % BETWEEN != 0 {
                continue;
            }
            let plan: Vec<Vec<f64>> = sum.iter().map(|s| share(s)).collect();
            laid.values(&plan, &mut value);
            let (mine, theirs) = (laid.reply(&plan, 0, &[]).0, laid.reply(&plan, 1, &[]).0);
            let slack = [
                (mine[0] - value[0]).max(0.0),
                (value[0] - theirs[0]).max(0.0),
            ];
            let gain = |to: u32| mine[to as usize] - value[to as usize];
            let each = match &spots[0] {
                Spot::Chance(to) => to.iter().map(|t| gain(t.1)).fold(0.0, f64::max),
                _ => slack[0],
            };
            // (the last ones when they are what was asked for, unless they are worse all over)
            let ends = stop(round, slack, each);
            let all = |s: [f64; 2]| s[0] + s[1];
            let better = best.as_ref().is_none_or(|b| {
                all(slack) + each < all(b.slack) + b.each || ends && all(slack) < all(b.slack)
            });
            if better {
                best = Some(Solved {
                    value: value[..known].to_vec(),
                    reached: laid.reached(&plan)[..known].to_vec(),
                    plan,
                    best: mine[..known].to_vec(),
                    slack,
                    each,
                    hope: Default::default(),
                    cut,
                    forgets: a + b,
                    rounds: round,
                });
            }
            if ends {
                break;
            }
        }
        let mut best = best.expect("measured before it stops");
        best.hope = [0, 1].map(|side| {
            let (value, choices) = laid.reply(&best.plan, side, open);
            (choices, value[0])
        });
        best
    }
}

/// Both plans after about `rounds` improvements of each, from the spot 0.
#[cfg(test)]
pub fn solve(spots: Vec<Spot>, rounds: usize) -> (Solved, usize) {
    let solved = Plans::default().solve(spots, &[], &mut |round, _, _| round >= rounds);
    let cut = solved.cut;
    (solved, cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From a chance to win to won less lost, and back.
    fn end(chance: f64) -> Spot {
        Spot::End(2.0 * chance - 1.0)
    }
    fn chance(value: f64) -> f64 {
        (value + 1.0) / 2.0
    }
    fn is(found: f64, expected: f64) {
        assert!((found - expected).abs() < 2e-3, "{found}, not {expected}");
    }

    /// Bowmasters: they may draw three or not. I hold the creature that punishes it with odds q; they do not see it.
    fn bowmasters(q: f64, told: bool) -> f64 {
        let set = |hand: u32| if told { hand } else { 0 };
        let choice = |hand: u32, at: u32| Spot::Choice {
            side: 1,
            set: set(hand),
            to: vec![at, at + 1],
        };
        let spots = vec![
            Spot::Chance(vec![(q, 1), (1.0 - q, 2)]),
            choice(0, 3),
            choice(1, 5),
            end(0.75),
            end(0.55),
            end(0.45),
            end(0.55),
        ];
        chance(solve(spots, 400).0.value[0])
    }

    #[test]
    fn what_they_do_not_see_lures_them_or_scares_them_off() {
        is(bowmasters(0.2, false), 0.51);
        is(bowmasters(0.5, false), 0.55);
        // (seen, they draw only when I do not hold it)
        is(bowmasters(0.2, true), 0.2 * 0.55 + 0.8 * 0.45);
        is(bowmasters(0.5, true), 0.5);
    }

    #[test]
    fn two_answers_as_likely_leave_one_play_one_half() {
        // each of my two plays beats one of their two hands; I do not see which it is
        let play = |set: u32, at: u32| Spot::Choice {
            side: 0,
            set,
            to: vec![at, 7 - at],
        };
        let game = |seen: bool| {
            vec![
                Spot::Chance(vec![(0.5, 1), (0.5, 2)]),
                play(0, 3),
                play(u32::from(seen), 4),
                end(1.0),
                end(0.0),
            ]
        };
        is(chance(solve(game(false), 400).0.value[0]), 0.5);
        is(chance(solve(game(true), 400).0.value[0]), 1.0);
    }

    #[test]
    fn a_bluff_is_as_frequent_as_it_pays() {
        // I hold the winning hand half the time and may raise 1 on a pot of 2; they call or fold without knowing. I bluff with
        // one losing hand in three, and win two thirds of the pot on average
        let call = |at: u32| Spot::Choice {
            side: 1,
            set: 2,
            to: vec![at, at + 1],
        };
        let raise = |set: u32, to: Vec<u32>| Spot::Choice { side: 0, set, to };
        // (values: my share of the pot, less 1)
        let spots = vec![
            Spot::Chance(vec![(0.5, 1), (0.5, 2)]),
            raise(0, vec![3, 5]),
            raise(1, vec![4, 6]),
            call(7),
            call(9),
            Spot::End(1.0),
            Spot::End(-1.0),
            Spot::End(2.0),
            Spot::End(1.0),
            Spot::End(-2.0),
            Spot::End(1.0),
        ];
        let (found, cut) = solve(spots, 4000);
        assert_eq!(cut, 0);
        assert!(
            (found.value[0] - 1.0 / 3.0).abs() < 1e-2,
            "{}",
            found.value[0]
        );
        assert!(
            (found.plan[1][0] - 1.0 / 3.0).abs() < 2e-2,
            "{:?}",
            found.plan
        );
        assert!(
            found.slack[0] < 1e-2 && found.slack[1] < 1e-2,
            "{:?}",
            found.slack
        );
    }

    #[test]
    fn a_way_back_is_cut_and_the_rest_still_read() {
        let spots = vec![
            Spot::Choice {
                side: 0,
                set: 0,
                to: vec![1, 2],
            },
            Spot::Chance(vec![(1.0, 0)]),
            Spot::End(0.5),
        ];
        let (found, cut) = solve(spots, 400);
        assert_eq!(cut, 1);
        assert!((found.value[0] - 0.5).abs() < 1e-2);
    }

    #[test]
    fn a_hand_they_do_not_see_is_never_worth_less() {
        // every game of two hands, two moves each and two replies, won or lost: whatever I hold, what I can make of it against a
        // plan that does not know it is at least what I get when it is known
        let mut more = 0;
        for all in 0u32..256 {
            let won = |h: u32, m: u32, r: u32| {
                if all >> (4 * h + 2 * m + r) & 1 == 1 {
                    1.0
                } else {
                    -1.0
                }
            };
            let mut spots = vec![
                Spot::Chance(vec![(0.5, 1), (0.5, 2)]),
                Spot::Choice {
                    side: 0,
                    set: 0,
                    to: vec![3, 4],
                },
                Spot::Choice {
                    side: 0,
                    set: 1,
                    to: vec![5, 6],
                },
            ];
            for (h, m) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let first = 7 + 4 * h + 2 * m;
                spots.push(Spot::Choice {
                    side: 1,
                    set: 2 + m,
                    to: vec![first, first + 1],
                });
            }
            for i in 0..8 {
                spots.push(Spot::End(won(i / 4, i / 2 % 2, i % 2)));
            }
            let (solved, _) = solve(spots, 400);
            for h in 0..2 {
                let known = |m| won(h, m, 0).min(won(h, m, 1));
                let known = known(0).max(known(1));
                let hidden = solved.best[1 + h as usize];
                assert!(
                    hidden >= known - 1e-9,
                    "game {all}, hand {h}: {hidden} under {known}"
                );
                more += usize::from(hidden > known + 0.1);
            }
        }
        assert!(more > 0);
    }

    #[test]
    fn a_hidden_answer_is_worth_what_they_spend_without_knowing() {
        // They may spend their land now to grow. By hand, my chance to win: with the answer 1 if they spend it (I answer the
        // sacrifice, before it has grown) and 1/4 if they keep it (they answer mine with it); without, 0 and 1/2.
        // Known, they choose for each hand: 1/4 with the answer, 0 without. Hidden, held q of the time, spending leaves me q and
        // keeping q/4 + (1 - q)/2: at q = 1/5 that is 0.2 against 0.45, they spend and the answer is worth 1. At q = 3/5 it is 0.6
        // against 0.35, they keep it and hiding is worth nothing: 1/4 again.
        let game = |q: f64, known: bool| {
            let theirs = |set: u32, first: u32| Spot::Choice {
                side: 1,
                set: if known { set } else { 0 },
                to: vec![first, first + 1],
            };
            let ends = [1.0, 0.25, 0.0, 0.5].map(end);
            let mut spots = vec![
                Spot::Chance(vec![(q, 1), (1.0 - q, 2)]),
                theirs(0, 3),
                theirs(1, 5),
            ];
            spots.extend(ends);
            let solved = solve(spots, 4000).0;
            [chance(solved.best[0]), chance(solved.best[1])]
        };
        let near = |found: [f64; 2], expected: [f64; 2]| {
            for (a, b) in found.iter().zip(expected) {
                assert!((a - b).abs() < 2e-3, "{found:?}, not {expected:?}");
            }
        };
        near(game(0.2, true), [0.05, 0.25]);
        near(game(0.2, false), [0.2, 1.0]);
        near(game(0.6, true), [0.15, 0.25]);
        near(game(0.6, false), [0.35, 0.25]);
    }

    /// A game of `depth` moves each, in turn, both hands dealt first and seen by their player alone; the ends are given by a
    /// fixed rule on the hands and the moves.
    fn deep(hands: u32, depth: u32) -> Vec<Spot> {
        let mut spots = vec![Spot::End(0.0)];
        let mut sets = std::collections::HashMap::new();
        let mut roots = vec![];
        for mine in 0..hands {
            for theirs in 0..hands {
                let mut open = vec![(spots.len() as u32, 1u32, 0u32)];
                roots.push((1.0 / f64::from(hands * hands), spots.len() as u32));
                spots.push(Spot::End(0.0));
                while let Some((at, way, made)) = open.pop() {
                    if made == 2 * depth {
                        let mix = (way * 7_919 + mine * 4_057 + theirs * 6_553) * 31 % 1_009;
                        spots[at as usize] = Spot::End(f64::from(mix) / 504.0 - 1.0);
                        continue;
                    }
                    let side = made % 2;
                    let hand = if side == 0 { mine } else { theirs };
                    let next = sets.len() as u32;
                    let set = *sets.entry((side, hand, way)).or_insert(next);
                    let first = spots.len() as u32;
                    for i in 0..2 {
                        spots.push(Spot::End(0.0));
                        open.push((first + i, 2 * way + i, made + 1));
                    }
                    spots[at as usize] = Spot::Choice {
                        side: side as u8,
                        set,
                        to: vec![first, first + 1],
                    };
                }
            }
        }
        spots[0] = Spot::Chance(roots);
        spots
    }

    #[test]
    fn long_games_with_two_hidden_hands_are_solved_too() {
        for (hands, depth) in [(1, 6), (2, 5), (4, 4)] {
            let mut left = [1.0; 2];
            let solved = Plans::default().solve(deep(hands, depth), &[], &mut |round, slack, _| {
                left = slack;
                slack[0] + slack[1] < 0.01 || round >= 4000
            });
            assert_eq!((solved.cut, solved.forgets), (0, 0));
            let told = format!(
                "{hands} hands, {depth} moves: {left:?} after {}",
                solved.rounds
            );
            assert!(solved.slack[0] + solved.slack[1] < 0.01, "{told}");
        }
    }

    #[test]
    fn an_end_not_known_is_told_as_long_as_it_may_change_the_game() {
        // they choose between an end worth nothing to either and one not known, lent as good for me: it may be their win
        let game = |lent: f64| {
            let to = vec![1, 2];
            let choice = Spot::Choice {
                side: 1,
                set: 0,
                to,
            };
            let spots = vec![choice, Spot::End(0.0), Spot::End(lent)];
            let open = [false, false, true];
            Plans::default().solve(spots, &open, &mut |round, _, _| round >= 100)
        };
        let solved = game(0.9);
        assert!(solved.slack[0] + solved.slack[1] < 0.01);
        assert_eq!((solved.hope[1].0[0], solved.hope[1].1), (1, -1.0));
        assert!(
            solved.hope[0].1 < 0.01,
            "never more than what they have for sure: {:?}",
            solved.hope
        );
    }

    #[test]
    fn plans_are_kept_when_more_of_the_game_is_opened() {
        // the same game solved again from the plans it had: no longer than the first time
        let mut plans = Plans::default();
        let mut rounds = [0; 2];
        for made in &mut rounds {
            let solved = plans.solve(deep(3, 4), &[], &mut |round, slack, _| {
                slack[0] + slack[1] < 0.02 || round >= 4000
            });
            assert!(
                solved.slack[0] + solved.slack[1] < 0.02,
                "{:?}",
                solved.slack
            );
            *made = solved.rounds;
        }
        assert!(rounds[1] <= rounds[0], "{rounds:?}");
    }

    #[test]
    fn a_set_that_comes_before_itself_is_told() {
        let choice = |to: Vec<u32>| Spot::Choice {
            side: 0,
            set: 0,
            to,
        };
        let spots = vec![choice(vec![1, 2]), choice(vec![2, 3]), end(0.0), end(1.0)];
        assert_eq!(solve(spots, 50).0.forgets, 1);
    }
}
