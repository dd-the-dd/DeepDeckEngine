//! Whether enough games were played to choose a move: what choosing the best one could still cost, by a test that holds however
//! often it is read.

use deepdeck_net::{Map, Set, Sym};

/// The gap between two moves that is not worth more games: values go from -1 to 1, so one chance to win in a hundred.
pub const NEGLIGIBLE: f64 = 0.02;
/// The chance of stopping although another move is better than the best one by more than `NEGLIGIBLE`.
const WRONG: f64 = 0.05;
/// The share of what is won so far that each bet puts at stake: the large ones settle a wide gap in a few games, the small
/// ones a narrow gap between moves whose games vary. None can lose more than all, a gap being of 2 at most.
const BETS: [f64; 6] = [0.5, 0.25, 0.125, 0.0625, 0.03125, 0.015625];

/// The games that are over of each move, by deal.
type Over<'a> = &'a Map<Sym, Set<i64>>;
type Ends<'a> = &'a Map<Sym, Map<i64, Vec<f64>>>;

/// The best move so far, and the one that may still be better than it by the most, when one may by more than `gap`.
pub struct Standing {
    pub best: Sym,
    pub open: Option<Sym>,
}

/// Each other move is compared with the best one on the deals both were played on. For each, bets are laid that it is not
/// better by `gap`: if it is, their winnings have no reason to grow, and the chance that they ever reach x is 1/x at most,
/// whenever one looks (Ville's inequality). The bets on every pair count, the best move being known only by its games.
pub fn standing(ends: Ends, over: Over, got: &Map<Sym, Vec<f64>>, gap: f64) -> Option<Standing> {
    let mean = |k: &Sym| got[k].iter().sum::<f64>() / got[k].len() as f64;
    let mut best: Option<(f64, Sym)> = None;
    for k in got.keys().filter(|k| !got[*k].is_empty()) {
        let worth = mean(k);
        if best.is_none_or(|(most, _)| worth > most) {
            best = Some((worth, *k));
        }
    }
    let (_, best) = best?;
    let pairs = (got.len() * (got.len() - 1)).max(1) as f64;
    let enough = (pairs / WRONG).ln();
    let last = |k: Sym, n: i64| ends[&k][&n].last().copied();
    let mut open: Option<(f64, Sym)> = None;
    for k in got.keys().filter(|k| **k != best) {
        let mut won = [0.0_f64; BETS.len()];
        for n in over[k].iter().filter(|n| over[&best].contains(*n)) {
            let (Some(x), Some(y)) = (last(*k, *n), last(best, *n)) else {
                continue;
            };
            let short = gap - (x - y).clamp(-2.0, 2.0);
            for (won, bet) in won.iter_mut().zip(BETS) {
                *won += (1.0 + bet * short).ln();
            }
        }
        // (the mean of the bets, by its logarithm)
        let most = won.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let sum: f64 = won.iter().map(|w| (w - most).exp()).sum();
        let held = most + (sum / BETS.len() as f64).ln();
        if held < enough && open.is_none_or(|(least, _)| held < least) {
            open = Some((held, *k));
        }
    }
    Some(Standing {
        best,
        open: open.map(|(_, k)| k),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The number of deals after which the choice between moves of these values, one per deal, is made; None: never.
    fn stops(most: i64, moves: &[&dyn Fn(i64) -> f64]) -> Option<i64> {
        let keys: Vec<Sym> = (0..moves.len()).map(|i| format!("m{i}").into()).collect();
        let mut ends: Map<Sym, Map<i64, Vec<f64>>> =
            keys.iter().map(|k| (*k, Map::default())).collect();
        let mut over: Map<Sym, Set<i64>> = keys.iter().map(|k| (*k, Set::default())).collect();
        let mut got: Map<Sym, Vec<f64>> = keys.iter().map(|k| (*k, vec![])).collect();
        for n in 0..most {
            for (k, value) in keys.iter().zip(moves) {
                ends[k].insert(n, vec![value(n)]);
                over[k].insert(n);
                got[k].push(value(n));
            }
            let standing = standing(&ends, &over, &got, NEGLIGIBLE).expect("games");
            if standing.open.is_none() {
                return Some(n + 1);
            }
        }
        None
    }

    /// A chance of `percent` in a hundred to win, the same games at each run.
    fn luck(percent: u64, salt: u64) -> impl Fn(i64) -> f64 {
        move |n| {
            let mut x = (n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            if (x ^ (x >> 31)) % 100 < percent {
                1.0
            } else {
                -1.0
            }
        }
    }

    #[test]
    fn a_move_that_wins_every_game_stands_out_at_once() {
        let many = stops(400, &[&|_| 1.0, &|_| -1.0]).expect("a choice");
        assert!((8..30).contains(&many), "{many}");
    }

    #[test]
    fn a_narrow_lead_is_not_a_proof() {
        assert_eq!(stops(400, &[&luck(55, 1), &luck(50, 2)]), None);
    }

    /// Two moves that always bring the same are no reason to play for ever.
    #[test]
    fn moves_worth_the_same_do_not_ask_for_games_for_ever() {
        let same = luck(50, 3);
        let many = stops(3000, &[&same, &same]).expect("a choice");
        assert!(many > 400, "{many}");
    }

    /// Read after every game, the test seldom takes the lesser move for the best one.
    #[test]
    fn looking_often_does_not_deceive() {
        let mut wrong = 0;
        for salt in 0..200 {
            let (good, bad) = (luck(55, 2 * salt + 10), luck(50, 2 * salt + 11));
            for many in [10, 20, 40, 80, 160, 320] {
                let mut ends: Map<Sym, Map<i64, Vec<f64>>> = Map::default();
                let mut over: Map<Sym, Set<i64>> = Map::default();
                let mut got: Map<Sym, Vec<f64>> = Map::default();
                for (k, value) in [("good", &good as &dyn Fn(i64) -> f64), ("bad", &bad)] {
                    ends.insert(k.into(), (0..many).map(|n| (n, vec![value(n)])).collect());
                    over.insert(k.into(), (0..many).collect());
                    got.insert(k.into(), (0..many).map(value).collect());
                }
                let standing = standing(&ends, &over, &got, NEGLIGIBLE).expect("games");
                if standing.open.is_none() && standing.best == "bad" {
                    wrong += 1;
                    break;
                }
            }
        }
        assert!(wrong <= 10, "{wrong} of 200");
    }
}
