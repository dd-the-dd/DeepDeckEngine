//! What a value is asked about: what both players see, and what each does not know of the other's hand. A card nobody showed is
//! worth something by itself: the other side has to choose one answer for all the hands it may be.
//!
//! In the letters of the reference equation V(E, P, Q): `seen` is E, `theirs` is P, `mine` is Q.

use deepdeck_net::{Marking, Sym};

/// What one side's hidden hand may be, for the player who does not see it.
#[derive(Clone, Debug, PartialEq)]
pub enum Hidden {
    /// The other side is taken to see it.
    Shown,
    /// So many cards out of these copies, any of them as likely: the exact odds as long as nothing it did says more.
    Counted { cards: usize, among: Vec<(Sym, u8)> },
    /// Classes of hands and their odds, once its plays say more than the counts.
    Classes(Vec<f64>),
}

#[derive(Clone, Debug)]
pub struct Position {
    /// The board, the step, who may play, the stack, what is due.
    pub seen: Marking,
    /// What I know of their hand.
    pub theirs: Hidden,
    /// What they know of mine.
    pub mine: Hidden,
}

/// The other side answers one of my plays, or a threat of its own, without seeing which class my hand is: `odds` are those it
/// gives, `pays[answer][class]` my chance to win. Its answer, the worst for me on average, and what I then win with each class.
pub fn answered<'a>(odds: &[f64], pays: &'a [Vec<f64>]) -> Option<(usize, &'a [f64])> {
    let average = |row: &Vec<f64>| odds.iter().zip(row).map(|(p, v)| p * v).sum::<f64>();
    let rows = pays.iter().enumerate();
    rows.min_by(|a, b| average(a.1).total_cmp(&average(b.1)))
        .map(|(i, row)| (i, row.as_slice()))
}

/// What my secret is worth here: my average chance when it is kept, less the average when each class is shown before the answer.
/// Never negative: the same answer for all classes is one of those it could give to each. For one class alone it may be negative.
pub fn secret_worth(odds: &[f64], pays: &[Vec<f64>]) -> f64 {
    let Some((_, kept)) = answered(odds, pays) else {
        return 0.0;
    };
    let shown = |class: usize| {
        pays.iter()
            .map(|row| row[class])
            .fold(f64::INFINITY, f64::min)
    };
    let each = odds.iter().zip(kept).enumerate();
    each.map(|(class, (p, v))| p * (v - shown(class))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// They hold a card that draws three; I may hold a creature that punishes each card drawn. By answer (they draw, they do not)
    /// and by class (I hold it, I do not): my chance to win.
    #[test]
    fn a_card_they_do_not_see_lures_them_or_scares_them_off() {
        let pays = [vec![0.75, 0.45], vec![0.55, 0.55]];
        let is = |found: f64, expected: f64| assert!((found - expected).abs() < 1e-9, "{found}");
        let told = |q: f64| {
            let odds = [q, 1.0 - q];
            let (answer, mine) = answered(&odds, &pays).expect("two answers");
            (answer, mine.to_vec(), secret_worth(&odds, &pays))
        };
        // it draws as long as the odds of my creature are under one in three
        assert_eq!((told(0.33).0, told(0.34).0), (0, 1));
        // lured: 0.75 with it, where showing it leaves 0.55
        let (_, mine, worth) = told(0.2);
        assert_eq!(mine, [0.75, 0.45]);
        is(worth, 0.2 * (0.75 - 0.55));
        // scared off: 0.55 without it too, where showing that leaves 0.45
        let (_, mine, worth) = told(0.5);
        assert_eq!(mine, [0.55, 0.55]);
        is(worth, 0.5 * (0.55 - 0.45));
        // nothing to hide when the hand is certain
        is(told(0.0).2, 0.0);
        is(told(1.0).2, 0.0);
    }
}
