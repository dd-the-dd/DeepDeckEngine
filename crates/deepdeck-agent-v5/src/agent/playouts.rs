//! Port of `net_playouts.py`: what each move is worth from its playouts, however few there are and however far each one went.

use deepdeck_net::pynum::{pymax, pymin};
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
            Self::of(high, self.0.mul_add(self.0, -high) + 2.0 * self.0 * self.1 + self.1 * self.1)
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
        values.iter().fold(Pair(0.0, 0.0), |sum, x| sum.plus(Pair(*x, 0.0)))
    }

    fn squares(values: &[f64]) -> Pair {
        let mean = total(values).over(values.len() as f64);
        values.iter().fold(Pair(0.0, 0.0), |sum, x| sum.plus(Pair(*x, 0.0).plus(Pair(-mean.0, -mean.1)).square()))
    }

    /// `statistics.mean`
    pub fn mean(values: &[f64]) -> f64 {
        assert!(!values.is_empty(), "mean requires at least one data point");
        total(values).over(values.len() as f64).0
    }
    /// `statistics.variance`
    pub fn variance(values: &[f64]) -> f64 {
        assert!(values.len() > 1, "variance requires at least two data points");
        squares(values).over((values.len() - 1) as f64).0
    }
    /// `statistics.pvariance`
    pub fn pvariance(values: &[f64]) -> f64 {
        assert!(!values.is_empty(), "pvariance requires at least one data point");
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
    let middle = mean(&rows.iter().flat_map(|(_, v)| v.iter().copied()).collect::<Vec<f64>>());
    let deal: Vec<f64> = (0..n).map(|i| mean(&rows.iter().map(|(_, v)| v[i]).collect::<Vec<f64>>()) - middle).collect();
    let mut chance = 0.0;
    for (_, v) in &rows {
        let own = mean(v);
        for (i, x) in v.iter().enumerate() {
            let off = x - own - deal[i];
            chance += off * off;
        }
    }
    chance /= ((rows.len() - 1) * (n - 1)) as f64;
    let away: Vec<f64> = rows.iter().map(|(k, v)| {
        let off = mean(v) - first[k];
        off * off
    }).collect();
    let apart = mean(&away) - chance / n as f64;
    let firsts: Vec<f64> = first.values().copied().collect();
    Some((chance, pymax(pymax(apart, pvariance(&firsts)), 1e-9), pymax(0.0, variance(&deal) - chance / rows.len() as f64)))
}

/// Each move's score. `ends`: by move and deal, the value read after each turn played; `over`: the deals played to the end;
/// `prior`: the first scores; `turns`: the length of a whole playout. None when fewer than two moves were played.
pub fn scores(ends: &Map<Sym, Map<i64, Vec<f64>>>, over: &Map<Sym, Set<i64>>, prior: &Map<Sym, f64>, turns: i64)
    -> Option<Map<Sym, Score>> {
    let mut played: Map<Sym, Map<i64, Vec<f64>>> = prior.keys()
        .map(|k| (*k, ends.get(k).into_iter().flatten().filter(|(_, v)| !v.is_empty()).map(|(n, v)| (*n, v.clone())).collect()))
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
        let changed: Vec<f64> = every.iter().filter(|v| v.len() > t).map(|v| v[t] - v[t - 1]).collect();
        rest[t] = rest[t + 1] + mean(&changed);
    }
    let read: Map<Sym, Map<i64, (f64, f64)>> = played.iter()
        .map(|(k, deals)| (*k, deals.iter().map(|(n, v)| (*n, (v[v.len() - 1] + rest[v.len()], v.len() as f64 / turns as f64))).collect()))
        .collect();

    let centre = mean(&prior.values().copied().collect::<Vec<f64>>());
    let mut whole: Map<Sym, Vec<f64>> = Map::default();
    for (k, placed) in &read {
        let mut row = vec![];
        while let Some(value) = placed.get(&(row.len() as i64)).filter(|_| played[k][&(row.len() as i64)].len() >= deepest) {
            row.push(value.0);
        }
        if row.len() >= 2 {
            whole.insert(*k, row);
        }
    }
    let common = whole.values().map(Vec::len).min().unwrap_or(0);
    let (mut about, mut held) = (0.0, 0.0);
    if !whole.is_empty() {
        about = mean(&whole.values().flat_map(|v| v[..common].iter().copied()).collect::<Vec<f64>>());
        held = mean(&whole.keys().map(|k| prior[k]).collect::<Vec<f64>>());
    }
    let varied = spread(&whole, &whole.keys().map(|k| (*k, prior[k] - held + about)).collect());
    let (mut draw, mut free, mut chance) = (PRIOR, FREE, 0.0);
    if let Some((in_playout, apart, between)) = varied {
        chance = in_playout;
        draw = chance / apart;
        free = if between > 0.0 { pymin(HELD, chance / between) } else { HELD };
    }
    (draw, free) = (pymax(draw, 1e-9), pymax(free, FREE));

    // y = level + first score + u (the move, held to 0 by `draw`) + b (the deal, held to 0 by `free`): least squares, the
    // deals eliminated
    let keys: Vec<Sym> = prior.keys().copied().collect();
    let size = keys.len() + 1;
    let mut left = vec![vec![0.0; size]; size];
    let mut right = vec![0.0; size];
    let mut deals: Vec<i64> = read.values().flat_map(|deals| deals.keys().copied()).collect::<Set<i64>>().into_iter().collect();
    deals.sort_unstable();
    for n in deals {
        let here: Vec<(usize, f64, f64)> =
            keys.iter().enumerate().filter_map(|(i, k)| read[k].get(&n).map(|(y, w)| (i + 1, *y, *w))).collect();
        let weight = here.iter().fold(0.0, |sum, (_, _, w)| sum + w);
        let total = weight + free;
        let gone = here.iter().fold(0.0, |sum, (i, y, w)| sum + w * (y - prior[&keys[i - 1]] + centre)) / total;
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
    let fit: Vec<f64> = inverse.iter().map(|row| row.iter().zip(&right).fold(0.0, |sum, (a, b)| sum + a * b)).collect();
    Some(keys.iter().enumerate()
        .map(|(at, k)| {
            let i = at + 1;
            (*k, Score {
                mean: fit[0] + prior[k] - centre + fit[i],
                error: pymax(0.0, chance * inverse[i][i]).sqrt(),
                playouts: played[k].len() as i64,
            })
        })
        .collect())
}

pub fn inverse(matrix: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let size = matrix.len();
    let mut rows: Vec<Vec<f64>> = matrix.iter().enumerate()
        .map(|(i, row)| row.iter().copied().chain((0..size).map(|j| if i == j { 1.0 } else { 0.0 })).collect()).collect();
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
