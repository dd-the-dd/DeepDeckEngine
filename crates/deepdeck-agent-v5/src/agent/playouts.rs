//! Port of `net_playouts.py`: what each move is worth from its playouts, however few there are and however far each one went.

use deepdeck_net::pynum::{first_max, pymax, pymin};
use deepdeck_net::{Map, Set, Sym};

/// The playouts a first score counts for while nothing says how much a playout varies.
pub const PRIOR: f64 = 2.0;
/// What a deal's own worth is held back by when nothing says how much deals differ.
pub const FREE: f64 = 1e-6;
/// The same when deals are worth nothing of their own.
pub const HELD: f64 = 1e9;

#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub mean: f64,
    /// The standard error of `mean`.
    pub error: f64,
    /// The playouts it rests on, cut ones included.
    pub playouts: i64,
}

/// Python's `statistics` counts in fractions and rounds once at the end. Here: two floats added without loss, 106 bits,
/// rounded once at the end.
pub mod exact {
    #[derive(Clone, Copy)]
    struct Pair(f64, f64);

    impl Pair {
        fn of(a: f64, b: f64) -> Self {
            let sum = a + b;
            let part = sum - a;
            Self(sum, (a - (sum - part)) + (b - part))
        }
        fn plus(self, other: Self) -> Self {
            let (high, low) = (Self::of(self.0, other.0), Self::of(self.1, other.1));
            let mid = Self::of(high.0, high.1 + low.0);
            Self::of(mid.0, mid.1 + low.1)
        }
        fn square(self) -> Self {
            let high = self.0 * self.0;
            Self::of(
                high,
                self.0.mul_add(self.0, -high) + 2.0 * self.0 * self.1 + self.1 * self.1,
            )
        }
        fn over(self, n: f64) -> Self {
            let first = self.0 / n;
            let left = Self::of((-first).mul_add(n, self.0), self.1);
            let second = left.0 / n;
            let third = ((-second).mul_add(n, left.0) + left.1) / n;
            let head = Self::of(first, second);
            Self::of(head.0, head.1 + third)
        }
    }

    fn total(values: &[f64]) -> Pair {
        values
            .iter()
            .fold(Pair(0.0, 0.0), |sum, x| sum.plus(Pair(*x, 0.0)))
    }

    fn squares(values: &[f64]) -> Pair {
        let mean = total(values).over(values.len() as f64);
        values.iter().fold(Pair(0.0, 0.0), |sum, x| {
            sum.plus(Pair(*x, 0.0).plus(Pair(-mean.0, -mean.1)).square())
        })
    }

    /// `statistics.mean`
    pub fn mean(values: &[f64]) -> f64 {
        assert!(!values.is_empty(), "mean requires at least one data point");
        total(values).over(values.len() as f64).0
    }
    /// `statistics.variance`
    pub fn variance(values: &[f64]) -> f64 {
        assert!(
            values.len() > 1,
            "variance requires at least two data points"
        );
        squares(values).over((values.len() - 1) as f64).0
    }
    /// `statistics.pvariance`
    pub fn pvariance(values: &[f64]) -> f64 {
        assert!(
            !values.is_empty(),
            "pvariance requires at least one data point"
        );
        squares(values).over(values.len() as f64).0
    }
    /// `statistics.stdev`
    pub fn stdev(values: &[f64]) -> f64 {
        variance(values).sqrt()
    }
}
use exact::{mean, pvariance, variance};

/// (the chance in a playout, what sets the moves apart, how much deals differ), as variances; None with fewer than two
/// moves played on two deals.
pub fn spread(got: &Map<Sym, Vec<f64>>, first: &Map<Sym, f64>) -> Option<(f64, f64, f64)> {
    let n = got.values().map(Vec::len).min().unwrap_or(0);
    if n < 2 || got.len() < 2 {
        return None;
    }
    let rows: Vec<(Sym, &[f64])> = got.iter().map(|(k, v)| (*k, &v[..n])).collect();
    let middle = mean(
        &rows
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .collect::<Vec<f64>>(),
    );
    let deal: Vec<f64> = (0..n)
        .map(|i| mean(&rows.iter().map(|(_, v)| v[i]).collect::<Vec<f64>>()) - middle)
        .collect();
    let mut chance = 0.0;
    for (_, v) in &rows {
        let own = mean(v);
        for (i, x) in v.iter().enumerate() {
            let off = x - own - deal[i];
            chance += off * off;
        }
    }
    chance /= ((rows.len() - 1) * (n - 1)) as f64;
    let away: Vec<f64> = rows
        .iter()
        .map(|(k, v)| {
            let off = mean(v) - first[k];
            off * off
        })
        .collect();
    let apart = mean(&away) - chance / n as f64;
    let firsts: Vec<f64> = first.values().copied().collect();
    Some((
        chance,
        pymax(pymax(apart, pvariance(&firsts)), 1e-9),
        pymax(0.0, variance(&deal) - chance / rows.len() as f64),
    ))
}

/// How much deals differ, those included that only the best moves were tried on: the ones after the deals every move had are
/// where two moves of the same worth would be told apart by nothing but which of them was tried more often.
fn between(got: &Map<Sym, Vec<f64>>, chance: f64) -> f64 {
    let common = got.values().map(Vec::len).min().unwrap_or(0);
    let most = got.values().map(Vec::len).max().unwrap_or(0);
    let own: Vec<(&Vec<f64>, f64)> = got.values().map(|v| (v, mean(&v[..common]))).collect();
    let (mut deals, mut read) = (vec![], 0.0);
    for n in 0..most {
        let here = own
            .iter()
            .filter_map(|(v, own)| Some(v.get(n)? - own))
            .collect::<Vec<f64>>();
        read += 1.0 / here.len() as f64;
        deals.push(mean(&here));
    }
    pymax(0.0, variance(&deals) - chance * read / most as f64)
}

/// The scores, and how they err together: two moves tried on the same deals err alike, their gap less than each.
pub struct Fit {
    pub scores: Map<Sym, Score>,
    /// The variance of one whole playout, its deal's own worth left out; 0 when nothing varied, or nothing says it.
    pub chance: f64,
    /// Whether two moves at least were played to the depth reached on two deals: else `chance` was not read.
    pub varied: bool,
    pub inverse: Vec<Vec<f64>>,
}

impl Fit {
    /// The standard error of the gap between two moves.
    pub fn apart(&self, one: Sym, other: Sym) -> f64 {
        let at = |k: Sym| self.scores.get_index_of(&k).expect("a move scored") + 1;
        let (i, j, inverse) = (at(one), at(other), &self.inverse);
        pymax(
            0.0,
            self.chance * (inverse[i][i] + inverse[j][j] - inverse[i][j] - inverse[j][i]),
        )
        .sqrt()
    }

    /// What stopping here is expected to cost, on the values' scale: over the other moves, how far each may be above the best
    /// one, times the odds of it, for the error left in their gap. 0 when more playouts cannot tell them apart, or when one is
    /// far ahead.
    pub fn at_stake(&self) -> f64 {
        let (best, top) =
            first_max(self.scores.iter(), |(_, x)| x.mean).expect("two moves at least");
        self.scores
            .iter()
            .filter(|(k, _)| *k != best)
            .fold(0.0, |sum, (k, x)| {
                sum + above(top.mean - x.mean, self.apart(*best, *k))
            })
    }
}

/// The mean of what a normal of mean `-gap` and this error has above 0.
fn above(gap: f64, error: f64) -> f64 {
    if error <= 0.0 {
        return 0.0;
    }
    let z = gap / error;
    error
        * ((-z * z / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
            - z * libm::erfc(z / 2.0_f64.sqrt()) / 2.0)
}

/// Each move's score (`fitted`); None when fewer than two moves were played.
pub fn scores(
    ends: &Map<Sym, Map<i64, Vec<f64>>>,
    over: &Map<Sym, Set<i64>>,
    prior: &Map<Sym, f64>,
    turns: i64,
) -> Option<Map<Sym, Score>> {
    fitted(ends, over, prior, turns).map(|found| found.scores)
}

/// Each move's score. `ends`: by move and deal, the value read after each turn played; `over`: the deals played to the end;
/// `prior`: the first scores; `turns`: the length of a whole playout. None when fewer than two moves were played.
pub fn fitted(
    ends: &Map<Sym, Map<i64, Vec<f64>>>,
    over: &Map<Sym, Set<i64>>,
    prior: &Map<Sym, f64>,
    turns: i64,
) -> Option<Fit> {
    let mut played: Map<Sym, Map<i64, Vec<f64>>> = prior
        .keys()
        .map(|k| {
            (
                *k,
                ends.get(k)
                    .into_iter()
                    .flatten()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(n, v)| (*n, v.clone()))
                    .collect(),
            )
        })
        .collect();
    if played.values().filter(|deals| !deals.is_empty()).count() < 2 {
        return None;
    }
    for (k, deals) in &mut played {
        for n in over.get(k).into_iter().flatten() {
            if let Some(v) = deals.get_mut(n) {
                let last = v[v.len() - 1]; // (a game over stays so)
                v.resize(v.len().max(turns.max(0) as usize), last);
            }
        }
    }
    let every: Vec<&Vec<f64>> = played.values().flat_map(|deals| deals.values()).collect();
    let deepest = every.iter().map(|v| v.len()).max().unwrap_or(0);
    let mut rest = vec![0.0; deepest + 1]; // what the turns after the t-th change on average
    for t in (1..deepest).rev() {
        let changed: Vec<f64> = every
            .iter()
            .filter(|v| v.len() > t)
            .map(|v| v[t] - v[t - 1])
            .collect();
        rest[t] = rest[t + 1] + mean(&changed);
    }
    let read: Map<Sym, Map<i64, (f64, f64)>> = played
        .iter()
        .map(|(k, deals)| {
            (
                *k,
                deals
                    .iter()
                    .map(|(n, v)| {
                        (
                            *n,
                            (
                                v[v.len() - 1] + rest[v.len()],
                                v.len() as f64 / turns as f64,
                            ),
                        )
                    })
                    .collect(),
            )
        })
        .collect();

    let centre = mean(&prior.values().copied().collect::<Vec<f64>>());
    let mut whole: Map<Sym, Vec<f64>> = Map::default();
    for (k, placed) in &read {
        let mut row = vec![];
        while let Some(value) = placed
            .get(&(row.len() as i64))
            .filter(|_| played[k][&(row.len() as i64)].len() >= deepest)
        {
            row.push(value.0);
        }
        if row.len() >= 2 {
            whole.insert(*k, row);
        }
    }
    let common = whole.values().map(Vec::len).min().unwrap_or(0);
    let (mut about, mut held) = (0.0, 0.0);
    if !whole.is_empty() {
        about = mean(
            &whole
                .values()
                .flat_map(|v| v[..common].iter().copied())
                .collect::<Vec<f64>>(),
        );
        held = mean(&whole.keys().map(|k| prior[k]).collect::<Vec<f64>>());
    }
    let varied = spread(
        &whole,
        &whole
            .keys()
            .map(|k| (*k, prior[k] - held + about))
            .collect(),
    );
    let (mut draw, mut free, mut chance) = (PRIOR, FREE, 0.0);
    if let Some((in_playout, apart, _)) = varied {
        let between = between(&whole, in_playout);
        chance = in_playout;
        draw = chance / apart;
        free = if between > 0.0 {
            pymin(HELD, chance / between)
        } else {
            HELD
        };
    }
    (draw, free) = (pymax(draw, 1e-9), pymax(free, FREE));

    // y = level + first score + u (the move, held to 0 by `draw`) + b (the deal, held to 0 by `free`): least squares, the
    // deals eliminated
    let keys: Vec<Sym> = prior.keys().copied().collect();
    let size = keys.len() + 1;
    let mut left = vec![vec![0.0; size]; size];
    let mut right = vec![0.0; size];
    let mut deals: Vec<i64> = read
        .values()
        .flat_map(|deals| deals.keys().copied())
        .collect::<Set<i64>>()
        .into_iter()
        .collect();
    deals.sort_unstable();
    for n in deals {
        let here: Vec<(usize, f64, f64)> = keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| read[k].get(&n).map(|(y, w)| (i + 1, *y, *w)))
            .collect();
        let weight = here.iter().fold(0.0, |sum, (_, _, w)| sum + w);
        let total = weight + free;
        let gone = here.iter().fold(0.0, |sum, (i, y, w)| {
            sum + w * (y - prior[&keys[i - 1]] + centre)
        }) / total;
        let kept = free / total;
        left[0][0] += weight * kept;
        for (i, y, w) in &here {
            let residue = w * (y - prior[&keys[i - 1]] + centre - gone);
            right[0] += residue;
            right[*i] += residue;
            left[0][*i] += w * kept;
            left[*i][0] += w * kept;
            left[*i][*i] += w;
            for (j, _, other) in &here {
                left[*i][*j] -= w * other / total;
            }
        }
    }
    for (i, row) in left.iter_mut().enumerate().skip(1) {
        row[i] += draw;
    }
    let inverse = inverse(&left);
    let fit: Vec<f64> = inverse
        .iter()
        .map(|row| row.iter().zip(&right).fold(0.0, |sum, (a, b)| sum + a * b))
        .collect();
    let scores = keys
        .iter()
        .enumerate()
        .map(|(at, k)| {
            let i = at + 1;
            (
                *k,
                Score {
                    mean: fit[0] + prior[k] - centre + fit[i],
                    error: pymax(0.0, chance * inverse[i][i]).sqrt(),
                    playouts: played[k].len() as i64,
                },
            )
        })
        .collect();
    Some(Fit {
        scores,
        chance,
        varied: varied.is_some(),
        inverse,
    })
}

pub fn inverse(matrix: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let size = matrix.len();
    let mut rows: Vec<Vec<f64>> = matrix
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter()
                .copied()
                .chain((0..size).map(|j| if i == j { 1.0 } else { 0.0 }))
                .collect()
        })
        .collect();
    for i in 0..size {
        let mut pivot = i;
        for r in i + 1..size {
            if rows[r][i].abs() > rows[pivot][i].abs() {
                pivot = r;
            }
        }
        rows.swap(i, pivot);
        let head = rows[i][i];
        rows[i].iter_mut().for_each(|x| *x /= head);
        let pivoted = rows[i].clone();
        for (r, row) in rows.iter_mut().enumerate() {
            let by = row[i];
            if r != i && by != 0.0 {
                row.iter_mut().zip(&pivoted).for_each(|(x, y)| *x -= by * y);
            }
        }
    }
    rows.into_iter().map(|row| row[size..].to_vec()).collect()
}

// Not used by v5, not ported: trust

#[cfg(test)]
mod tests {
    use super::*;

    const TURNS: usize = 4;

    fn fit(moves: &[(&str, &[f64])]) -> Fit {
        let ends = moves
            .iter()
            .map(|(k, v)| {
                (
                    Sym::new(k),
                    v.iter()
                        .enumerate()
                        .map(|(n, x)| (n as i64, vec![*x; TURNS]))
                        .collect(),
                )
            })
            .collect();
        let over = moves
            .iter()
            .map(|(k, v)| (Sym::new(k), (0..v.len() as i64).collect()))
            .collect();
        let prior = moves.iter().map(|(k, _)| (Sym::new(k), 0.0)).collect();
        fitted(&ends, &over, &prior, TURNS as i64).expect("two moves were played")
    }

    #[test]
    fn nothing_is_at_stake_when_every_deal_says_the_same_of_both_moves() {
        let deals = [0.9, -0.8, 0.1, 0.4, -0.3];
        let fit = fit(&[("a", &deals), ("b", &deals)]);
        assert!(fit.varied && fit.at_stake().abs() < 1e-6);
    }

    #[test]
    fn a_move_is_not_worth_less_for_having_been_tried_on_two_more_bad_deals() {
        let good = [0.45; 11];
        let more = [&good[..], &[0.0, 0.0]].concat();
        let fit = fit(&[("idle", &good), ("pass", &more), ("worst", &[-0.99; 3])]);
        let mean = |k: &str| fit.scores[&Sym::new(k)].mean;
        assert!(
            (mean("idle") - mean("pass")).abs() < 1e-3,
            "{} and {}",
            mean("idle"),
            mean("pass")
        );
    }

    #[test]
    fn less_is_at_stake_with_a_clearer_lead() {
        let (noise, other) = (
            [0.2, -0.1, 0.05, -0.2, 0.1, 0.0],
            [-0.1, 0.15, -0.2, 0.1, 0.0, 0.05],
        );
        let drawn = |lead: f64| fit(&[("a", &noise.map(|x| x + lead)), ("b", &other)]).at_stake();
        assert!(drawn(0.6) < drawn(0.1));
    }

    #[test]
    fn the_gap_of_moves_tried_on_the_same_deals_errs_less_than_their_scores() {
        let luck = [0.8, -0.8, 0.5, -0.5, 0.7, -0.7];
        let more = [0.82, -0.8, 0.51, -0.5, 0.72, -0.69];
        assert!(fit(&[("a", &more), ("b", &luck)]).apart(Sym::new("a"), Sym::new("b")) < 0.05);
    }
}
