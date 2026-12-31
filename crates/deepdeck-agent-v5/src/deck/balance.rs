//! Whether moves can give back together all they take: `C·x ≥ 0` for some number of each, with a gain and each of the parts named
//! used. Solved exactly as a linear program (simplex, Bland's rule), from the point where nothing is played.

use deepdeck_net::Sym;
use rustc_hash::FxHashMap;

const EPS: f64 = 1e-9;

/// One move: what each place gets or loses, and how much it counts for each part.
pub struct Column<'a> {
    pub change: &'a [(Sym, f64)],
    pub parts: Vec<(usize, f64)>,
}

/// Whether some numbers of these moves leave no place with less, each of the `parts` counted at least once.
pub fn balanced(columns: &[Column], parts: usize) -> bool {
    // rows: a place each (what it loses is no more than what it gets), a part each (t - its moves <= 0), then t <= 1
    let mut rows: FxHashMap<Sym, usize> = FxHashMap::default();
    for (place, by) in columns.iter().flat_map(|c| c.change) {
        if *by < 0.0 {
            let next = rows.len();
            rows.entry(*place).or_insert(next);
        }
    }
    let (height, width) = (rows.len() + parts + 1, columns.len() + 1);
    let mut table = vec![vec![0.0_f64; width + 1]; height]; // (the last column: what is left of each row)
    for (at, column) in columns.iter().enumerate() {
        for (place, by) in column.change {
            if let Some(row) = rows.get(place) {
                table[*row][at] -= by;
            }
        }
        for (part, by) in &column.parts {
            table[rows.len() + part][at] -= by;
        }
    }
    for part in 0..=parts {
        table[rows.len() + part][width - 1] = 1.0;
    }
    table[height - 1][width] = 1.0;
    // the objective is t; the variables outside the basis are the columns, those inside the slacks
    let mut goal = vec![0.0_f64; width + 1];
    goal[width - 1] = 1.0;
    let mut outside: Vec<usize> = (0..width).collect();
    let mut inside: Vec<usize> = (width..width + height).collect();
    loop {
        if -goal[width] > EPS {
            return true; // (t is above 0: the numbers can be made as large as one likes)
        }
        let enters = (0..width)
            .filter(|at| goal[*at] > EPS)
            .min_by_key(|at| outside[*at]);
        let Some(enters) = enters else {
            return false;
        };
        let mut leaves: Option<(f64, usize)> = None;
        for (at, row) in table
            .iter()
            .enumerate()
            .filter(|(_, row)| row[enters] > EPS)
        {
            let ratio = row[width] / row[enters];
            let better = leaves.is_none_or(|(best, held)| {
                ratio < best - EPS || ratio < best + EPS && inside[at] < inside[held]
            });
            if better {
                leaves = Some((ratio, at));
            }
        }
        let Some((_, leaves)) = leaves else {
            return true; // (nothing limits it)
        };
        let by = table[leaves][enters];
        let mut row = std::mem::take(&mut table[leaves]);
        row[enters] = 1.0;
        row.iter_mut().for_each(|x| *x /= by);
        for other in table
            .iter_mut()
            .filter(|other| !other.is_empty())
            .chain([&mut goal])
        {
            let times = std::mem::take(&mut other[enters]);
            if times != 0.0 {
                other
                    .iter_mut()
                    .zip(&row)
                    .for_each(|(x, y)| *x -= times * y);
            }
        }
        table[leaves] = row;
        std::mem::swap(&mut outside[enters], &mut inside[leaves]);
    }
}

#[cfg(test)]
mod tests {
    use super::{Column, balanced};
    use deepdeck_net::Sym;

    fn can(moves: &[(&[(&str, f64)], &[usize])], parts: usize) -> bool {
        let changes: Vec<Vec<(Sym, f64)>> = moves
            .iter()
            .map(|(change, _)| change.iter().map(|(p, n)| (Sym::new(p), *n)).collect())
            .collect();
        let columns = changes
            .iter()
            .zip(moves)
            .map(|(change, (_, parts))| Column {
                change,
                parts: parts.iter().map(|part| (*part, 1.0)).collect(),
            });
        balanced(&columns.collect::<Vec<Column>>(), parts)
    }

    #[test]
    fn moves_that_give_back_what_they_take_balance() {
        let tap: (&[(&str, f64)], &[usize]) =
            (&[("ready", -1.0), ("tapped", 1.0), ("mana", 1.0)], &[0]);
        let dear: (&[(&str, f64)], &[usize]) =
            (&[("tapped", -1.0), ("ready", 1.0), ("mana", -2.0)], &[]);
        let fair: (&[(&str, f64)], &[usize]) =
            (&[("tapped", -1.0), ("ready", 1.0), ("mana", -1.0)], &[]);
        // each place has a move that gives it, and still the mana is one short each time
        assert!(!can(&[tap, dear], 1));
        assert!(can(&[tap, fair], 1));
        // the part no move is of is never used
        assert!(!can(&[tap, fair], 2));
    }
}
