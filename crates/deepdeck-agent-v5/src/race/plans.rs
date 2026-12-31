//! Two plans, one a side, neither knowing what the other holds: V(E, P, Q) on the part of the game that was opened.
//!
//! The spots are whole positions, hands included. What a side can tell apart is a `set`: all the spots of one set are the same
//! to it, and its plan gives them the same odds. So a plan is one over all my possible hands, one over theirs, and what each
//! believes after a move follows from the plans by itself (the odds with which each spot of a set is reached).
//!
//! Solved by regret matching (CFR+): both plans are improved in turn against each other, over every spot and every chance branch
//! at its own weight. Nothing is drawn at random and the same game gives the same answer. The error left is measured: what each
//! side would gain by the best reply to the other's plan (`Solved::slack`).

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

#[derive(Clone, Debug, Default)]
struct Set {
    side: u8,
    regret: Vec<f64>,
    sum: Vec<f64>,
    now: Vec<f64>,
}
impl Set {
    fn plan(of: &[f64]) -> Vec<f64> {
        let all: f64 = of.iter().sum();
        match all > 0.0 {
            true => of.iter().map(|x| x / all).collect(),
            false => vec![1.0 / of.len() as f64; of.len()],
        }
    }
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
    /// By spot, the odds that chance and the other side alone bring to it, for each side.
    pub brought: [Vec<f64>; 2],
    /// By spot, for the side 0, when it answers the other's plan the best way it was found.
    pub best: Vec<f64>,
    /// What each side would still gain by the best reply it was found.
    pub slack: [f64; 2],
}

/// The spots from the last to the first; a way back to a spot on the same way is cut, and worth nothing to either side.
fn order(spots: &mut [Spot], root: u32) -> (Vec<u32>, usize) {
    let mut state = vec![0u8; spots.len()];
    let mut out = vec![];
    let mut cut = 0;
    let mut stack = vec![(root, 0usize)];
    state[root as usize] = 1;
    while let Some((at, next)) = stack.pop() {
        let to = match &spots[at as usize] {
            Spot::End(_) => None,
            Spot::Chance(to) => to.get(next).map(|t| t.1),
            Spot::Choice { to, .. } => to.get(next).copied(),
        };
        let Some(to) = to else {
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
                let last = spots.len() as u32 - 1; // (the spot worth nothing, put there by `solve`)
                match &mut spots[at as usize] {
                    Spot::Chance(all) => all[next].1 = last,
                    Spot::Choice { to, .. } => to[next] = last,
                    Spot::End(_) => {}
                }
                if state[last as usize] == 0 {
                    state[last as usize] = 2;
                    out.push(last);
                }
            }
            _ => {}
        }
    }
    (out, cut)
}

/// Both plans after `rounds` improvements of each, from the spot 0.
pub fn solve(mut spots: Vec<Spot>, rounds: usize) -> (Solved, usize) {
    let known = spots.len();
    spots.push(Spot::End(0.0));
    let (last_first, cut) = order(&mut spots, 0);
    let mut sets: Vec<Set> = vec![];
    for spot in &spots {
        if let Spot::Choice { side, set, to } = spot {
            if sets.len() <= *set as usize {
                sets.resize(*set as usize + 1, Set::default());
            }
            let one = &mut sets[*set as usize];
            if one.regret.is_empty() {
                *one = Set {
                    side: *side,
                    regret: vec![0.0; to.len()],
                    sum: vec![0.0; to.len()],
                    now: Set::plan(&vec![0.0; to.len()]),
                };
            }
            debug_assert_eq!(one.regret.len(), to.len());
        }
    }
    let mut value = vec![0.0; spots.len()];
    for round in 0..rounds {
        for side in 0..2u8 {
            let reach = reaches(&spots, &last_first, &sets);
            values(&spots, &last_first, &sets, &mut value);
            let mut gains: Vec<Vec<f64>> = sets.iter().map(|s| vec![0.0; s.regret.len()]).collect();
            for at in &last_first {
                let at = *at as usize;
                let Spot::Choice {
                    side: whose,
                    set,
                    to,
                } = &spots[at]
                else {
                    continue;
                };
                if *whose != side {
                    continue;
                }
                let sign = if side == 0 { 1.0 } else { -1.0 };
                let weight = sign * reach.cf[usize::from(side)][at];
                let brought = reach.cf[usize::from(side)][at];
                let own = if brought > 0.0 {
                    reach.all[at] / brought
                } else {
                    0.0
                };
                let own = own * (round + 1) as f64;
                let one = &mut sets[*set as usize];
                for (i, next) in to.iter().enumerate() {
                    gains[*set as usize][i] += weight * (value[*next as usize] - value[at]);
                    one.sum[i] += own * one.now[i];
                }
            }
            for (one, gains) in sets.iter_mut().zip(&gains).filter(|(s, _)| s.side == side) {
                for (r, g) in one.regret.iter_mut().zip(gains) {
                    *r = (*r + g).max(0.0);
                }
                if !one.regret.is_empty() {
                    one.now = Set::plan(&one.regret);
                }
            }
        }
    }
    for one in sets.iter_mut().filter(|s| !s.sum.is_empty()) {
        one.now = Set::plan(&one.sum);
    }
    let reach = reaches(&spots, &last_first, &sets);
    values(&spots, &last_first, &sets, &mut value);
    let [(gain, mut best), (other, _)] =
        [0, 1].map(|side| reply(&spots, &last_first, &sets, &reach.cf[side], &value, side));
    let slack = [gain, other];
    best.truncate(known);
    value.truncate(known);
    let Reach { mut all, mut cf } = reach;
    all.truncate(known);
    cf.iter_mut().for_each(|r| r.truncate(known));
    let solved = Solved {
        value,
        plan: sets.into_iter().map(|s| s.now).collect(),
        reached: all,
        brought: cf,
        best,
        slack,
    };
    (solved, cut)
}

/// The odds of each spot: with both plans, then what chance and the other side alone bring to it, for each side.
#[derive(Default)]
struct Reach {
    all: Vec<f64>,
    cf: [Vec<f64>; 2],
}

fn reaches(spots: &[Spot], last_first: &[u32], sets: &[Set]) -> Reach {
    let zero = vec![0.0; spots.len()];
    let mut out = Reach {
        all: zero.clone(),
        cf: [zero.clone(), zero],
    };
    out.all[0] = 1.0;
    out.cf.iter_mut().for_each(|r| r[0] = 1.0);
    for at in last_first.iter().rev() {
        let at = *at as usize;
        let (all, cf) = (out.all[at], [out.cf[0][at], out.cf[1][at]]);
        let mut gives = |next: u32, p: f64, side: Option<u8>| {
            let next = next as usize;
            out.all[next] += p * all;
            for s in 0..2 {
                // (its own choice does not count for it)
                out.cf[s][next] += cf[s] * if side == Some(s as u8) { 1.0 } else { p };
            }
        };
        match &spots[at] {
            Spot::End(_) => {}
            Spot::Chance(to) => to.iter().for_each(|(p, next)| gives(*next, *p, None)),
            Spot::Choice { side, set, to } => {
                let now = &sets[*set as usize].now;
                now.iter()
                    .zip(to)
                    .for_each(|(p, next)| gives(*next, *p, Some(*side)));
            }
        }
    }
    out
}

fn values(spots: &[Spot], last_first: &[u32], sets: &[Set], value: &mut [f64]) {
    for at in last_first {
        value[*at as usize] = match &spots[*at as usize] {
            Spot::End(v) => *v,
            Spot::Chance(to) => to.iter().map(|(p, next)| p * value[*next as usize]).sum(),
            Spot::Choice { set, to, .. } => {
                let now = &sets[*set as usize].now;
                now.iter()
                    .zip(to)
                    .map(|(p, next)| p * value[*next as usize])
                    .sum()
            }
        };
    }
}

/// What `side` gains by the best reply found to the other's plan: one choice for a whole set, improved until it stands.
fn reply(
    spots: &[Spot],
    last_first: &[u32],
    sets: &[Set],
    brought: &[f64],
    value: &[f64],
    side: usize,
) -> (f64, Vec<f64>) {
    let mut sets = sets.to_vec();
    let mut best = value.to_vec();
    let sign = if side == 0 { 1.0 } else { -1.0 };
    for _ in 0..20 {
        let mut gains: Vec<Vec<f64>> = sets.iter().map(|s| vec![0.0; s.now.len()]).collect();
        for at in last_first {
            if let Spot::Choice {
                side: whose,
                set,
                to,
            } = &spots[*at as usize]
                && usize::from(*whose) == side
            {
                for (i, next) in to.iter().enumerate() {
                    let weight = brought[*at as usize];
                    gains[*set as usize][i] += sign * weight * best[*next as usize];
                }
            }
        }
        for (one, gains) in sets.iter_mut().zip(&gains) {
            if usize::from(one.side) == side && !gains.is_empty() {
                let most = gains.iter().copied().fold(f64::MIN, f64::max);
                let at = gains.iter().position(|g| *g >= most).unwrap_or(0);
                one.now
                    .iter_mut()
                    .enumerate()
                    .for_each(|(i, p)| *p = f64::from(u8::from(i == at)));
            }
        }
        let before = best[0];
        values(spots, last_first, &sets, &mut best);
        if (best[0] - before).abs() < 1e-12 {
            break;
        }
    }
    ((sign * (best[0] - value[0])).max(0.0), best)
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
}
