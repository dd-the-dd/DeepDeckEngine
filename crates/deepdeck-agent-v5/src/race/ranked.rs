//! What is worth the most, times the chance to have it: one computation for the cards I draw or look at and for the plays the other
//! side may hold.
//!
//! The outcomes are ranked, the best for who chooses first. The chance that the best one available is this one is the chance to
//! have what it needs and nothing of what is ranked before it, counted exactly in the cards not seen. The value is the sum of
//! these chances times what each leads to, and the rest times what happens with none of them. No hand is ever made up: only the
//! cards the outcomes name are told apart, all the others are one lot.
//!
//! It is the value of choosing once, now, the best of what is there. What is kept for later is another outcome to rank ("none
//! now"), and the choice after this one is the same question on the cards that are left (`Unseen::without`).

/// Cards nobody has named: `cards` of them are held or seen, out of `size`; `copies` of each name.
#[derive(Clone, Debug, PartialEq)]
pub struct Unseen {
    pub copies: Vec<u8>,
    pub size: usize,
    pub cards: usize,
}

/// What an outcome needs: these cards, by name, a name twice for two copies (a counterspell and the card it is paid with).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Need(pub Vec<usize>);

/// An outcome and what it is worth to who chooses: what is proven of it at least and at most.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub need: Need,
    pub worth: (f64, f64),
}

/// The ranking read: the odds of each outcome, in the order given, of none of them, and the value's bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub odds: Vec<f64>,
    pub none: f64,
    pub value: (f64, f64),
}

impl Need {
    fn met(&self, held: &[usize]) -> bool {
        self.0
            .iter()
            .all(|card| held[*card] >= self.0.iter().filter(|c| *c == card).count())
    }
}

fn ways(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}

impl Unseen {
    /// None of these many copies is among the cards.
    fn none(&self, copies: usize) -> f64 {
        let (few, many) = (copies.min(self.cards), copies.max(self.cards));
        (0..few).fold(1.0, |all, i| {
            all * self.size.saturating_sub(many + i) as f64 / (self.size - i) as f64
        })
    }

    /// The same once this card is known to be there and is used: one card and one copy fewer.
    pub fn without(&self, card: usize) -> Self {
        let mut out = self.clone();
        out.copies[card] = out.copies[card].saturating_sub(1);
        out.size = out.size.saturating_sub(1);
        out.cards = out.cards.saturating_sub(1);
        out
    }

    /// By rank, the chance that the need is met and none before it is.
    pub fn firsts(&self, needs: &[&Need]) -> Vec<f64> {
        if needs.iter().all(|n| n.0.len() == 1) {
            // (one card each: nothing but how many copies are ranked so far)
            let mut met: Vec<usize> = vec![];
            let (mut copies, mut before) = (0, 1.0);
            let chance = |need: &&Need| {
                let card = need.0[0];
                if !met.contains(&card) {
                    met.push(card);
                    copies += usize::from(self.copies[card]);
                }
                let now = self.none(copies);
                std::mem::replace(&mut before, now) - now
            };
            return needs.iter().map(chance).collect();
        }
        // (the names that matter one by one, every other card together)
        let mut names: Vec<usize> = needs.iter().flat_map(|n| n.0.iter().copied()).collect();
        names.sort_unstable();
        names.dedup();
        let mut out = vec![0.0; needs.len()];
        let mut held = vec![0usize; self.copies.len()];
        let told: usize = names.iter().map(|c| usize::from(self.copies[*c])).sum();
        self.counts(
            &names,
            self.size - told,
            self.cards,
            1.0,
            &mut held,
            &mut |held, p| {
                let meets = |need: &&Need| need.met(held);
                if let Some(first) = needs.iter().position(meets) {
                    out[first] += p;
                }
            },
        );
        let all = ways(self.size, self.cards);
        out.iter_mut().for_each(|p| *p /= all);
        out
    }

    fn counts(
        &self,
        names: &[usize],
        others: usize,
        left: usize,
        weight: f64,
        held: &mut Vec<usize>,
        seen: &mut dyn FnMut(&[usize], f64),
    ) {
        let Some((name, rest)) = names.split_first() else {
            seen(held, weight * ways(others, left));
            return;
        };
        let copies = usize::from(self.copies[*name]);
        for k in 0..=copies.min(left) {
            held[*name] = k;
            self.counts(rest, others, left - k, weight * ways(copies, k), held, seen);
        }
        held[*name] = 0;
    }

    /// The value for who chooses the best of these outcomes, or `rest` when it has none of them or likes none of them better.
    pub fn best(&self, outcomes: &[Outcome], rest: (f64, f64)) -> Ranked {
        let odds = |end: &dyn Fn(&(f64, f64)) -> f64| {
            let mut order: Vec<usize> = (0..outcomes.len()).collect();
            order.retain(|i| end(&outcomes[*i].worth) > end(&rest));
            order.sort_by(|a, b| {
                let worth = |i: &usize| end(&outcomes[*i].worth);
                worth(b).total_cmp(&worth(a)).then(a.cmp(b))
            });
            let needs: Vec<&Need> = order.iter().map(|i| &outcomes[*i].need).collect();
            let mut odds = vec![0.0; outcomes.len()];
            for (i, p) in order.iter().zip(self.firsts(&needs)) {
                odds[*i] = p;
            }
            let none = (1.0 - odds.iter().sum::<f64>()).max(0.0);
            let value = outcomes.iter().zip(&odds);
            let value: f64 = value.map(|(o, p)| p * end(&o.worth)).sum();
            (odds, none, value + none * end(&rest))
        };
        // (each end ranked by itself: the most it can be, and what it is at least)
        let (_, _, low) = odds(&|w| w.0);
        let (_, _, high) = odds(&|w| w.1);
        let (odds, none, _) = odds(&|w| (w.0 + w.1) / 2.0);
        Ranked {
            odds,
            none,
            value: (low, high),
        }
    }

    /// The outcome to read next: the largest chance times what is not known of it. None: all is known.
    pub fn next(&self, outcomes: &[Outcome], ranked: &Ranked) -> Option<usize> {
        let open = |i: usize| ranked.odds[i] * (outcomes[i].worth.1 - outcomes[i].worth.0);
        let all = (0..outcomes.len()).filter(|i| open(*i) > 1e-12);
        all.max_by(|a, b| open(*a).total_cmp(&open(*b)).then(b.cmp(a)))
    }
}

/// The outcomes ranked worst first for me: the same, my values turned around.
pub fn worst(of: &Unseen, outcomes: &[Outcome], rest: (f64, f64)) -> Ranked {
    let turned = |(low, high): (f64, f64)| (-high, -low);
    let theirs: Vec<Outcome> = outcomes
        .iter()
        .map(|o| Outcome {
            need: o.need.clone(),
            worth: turned(o.worth),
        })
        .collect();
    let mut found = of.best(&theirs, turned(rest));
    found.value = turned(found.value);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(found: f64, expected: f64) {
        assert!((found - expected).abs() < 1e-12, "{found}, not {expected}");
    }
    fn one(card: usize) -> Need {
        Need(vec![card])
    }
    fn sure(need: Need, worth: f64) -> Outcome {
        Outcome {
            need,
            worth: (worth, worth),
        }
    }

    /// Every hand of the deck, card by card: the best worth each allows. And how many hands there are.
    fn all_hands(of: &Unseen, outcomes: &[Outcome], rest: f64) -> (f64, usize) {
        let deck: Vec<usize> = of
            .copies
            .iter()
            .enumerate()
            .flat_map(|(c, n)| vec![c; usize::from(*n)])
            .collect();
        assert_eq!(deck.len(), of.size);
        let (mut sum, mut hands) = (0.0, 0);
        for chosen in 0u32..1 << of.size {
            if chosen.count_ones() as usize != of.cards {
                continue;
            }
            let hand: Vec<usize> = (0..of.size)
                .filter(|i| chosen >> i & 1 == 1)
                .map(|i| deck[i])
                .collect();
            let mut held = vec![0; of.copies.len()];
            hand.iter().for_each(|c| held[*c] += 1);
            let worths = outcomes
                .iter()
                .filter(|o| o.need.met(&held))
                .map(|o| o.worth.0);
            sum += worths.fold(rest, f64::max);
            hands += 1;
        }
        (sum / hands as f64, hands)
    }

    #[test]
    fn the_ranking_is_worth_what_all_the_hands_are() {
        // 16 cards, 5 of them held: two counterspells, one of which wants another blue card, a removal, a bounce, and lands
        let of = Unseen {
            copies: vec![2, 1, 3, 2, 8],
            size: 16,
            cards: 5,
        };
        let pitch = |with: usize| Need(vec![0, with]);
        for rest in [-0.5, 0.0, 0.35] {
            let outcomes = [
                sure(pitch(0), 0.9),
                sure(pitch(1), 0.95),
                sure(pitch(3), 0.8),
                sure(one(1), 0.4),
                sure(one(2), 0.6),
                sure(one(3), 0.2),
            ];
            let found = of.best(&outcomes, rest.into_pair());
            let (value, hands) = all_hands(&of, &outcomes, rest);
            assert_eq!(hands, 4368);
            is(found.value.0, value);
            is(found.value.1, value);
            is(found.odds.iter().sum::<f64>() + found.none, 1.0);
            // (and the plays of the other side: the same, worst for me first)
            let mine: Vec<Outcome> = outcomes
                .iter()
                .map(|o| sure(o.need.clone(), -o.worth.0))
                .collect();
            is(worst(&of, &mine, (-rest).into_pair()).value.0, -value);
        }
        // one card each: the short way and the long one agree
        let needs = [one(2), one(0), one(3)];
        let short = of.firsts(&needs.iter().collect::<Vec<_>>());
        let (few, many) = (
            Need(vec![4, 4, 4, 4, 4, 4]),
            needs.iter().collect::<Vec<_>>(),
        );
        let long = of.firsts(&[&few].into_iter().chain(many).collect::<Vec<_>>());
        for (a, b) in short.iter().zip(&long[1..]) {
            is(*a, *b);
        }
    }

    trait Pair {
        fn into_pair(self) -> (f64, f64);
    }
    impl Pair for f64 {
        fn into_pair(self) -> (f64, f64) {
            (self, self)
        }
    }

    #[test]
    fn three_cards_seen_and_one_kept_is_exact() {
        // 40 cards, four winners and ten that are nearly as good: the odds of the best of three
        let of = Unseen {
            copies: vec![4, 10, 26],
            size: 40,
            cards: 3,
        };
        let found = of.best(&[sure(one(1), 0.7), sure(one(0), 1.0)], (0.2, 0.2));
        let miss = |n: usize| {
            (0..3)
                .map(|i| (40 - n - i) as f64 / (40 - i) as f64)
                .product::<f64>()
        };
        is(found.odds[1], 1.0 - miss(4));
        is(found.odds[0], miss(4) - miss(14));
        is(found.none, miss(14));
        // a search in the library sees them all: the best one, for sure
        let search = Unseen { cards: 40, ..of };
        is(
            search
                .best(&[sure(one(1), 0.7), sure(one(0), 1.0)], (0.2, 0.2))
                .odds[1],
            1.0,
        );
    }

    #[test]
    fn what_is_not_read_keeps_its_share_open_and_is_read_by_chance_times_width() {
        let of = Unseen {
            copies: vec![1, 4, 35],
            size: 40,
            cards: 5,
        };
        let open = |card: usize| Outcome {
            need: one(card),
            worth: (0.0, 1.0),
        };
        let outcomes = [open(0), open(1)];
        let found = of.best(&outcomes, (0.0, 0.0));
        is(found.value.0, 0.0);
        is(found.value.1, 1.0 - of.none(5));
        // (both as good so far: the likelier one is read first)
        assert_eq!(of.next(&outcomes, &found), Some(1));
        let read = [open(0), sure(one(1), 0.5)];
        let after = of.best(&read, (0.0, 0.0));
        assert!(after.value.1 - after.value.0 < found.value.1 - found.value.0);
        assert_eq!(of.next(&read, &after), Some(0));
        let known = [sure(one(0), 0.3), sure(one(1), 0.5)];
        assert_eq!(of.next(&known, &of.best(&known, (0.0, 0.0))), None);
    }

    #[test]
    fn the_second_answer_is_the_same_question_on_the_cards_left() {
        // one answer used, the odds of another copy among the cards that stay: as over all the hands that held one
        let of = Unseen {
            copies: vec![3, 9],
            size: 12,
            cards: 4,
        };
        let second = of.without(0);
        assert_eq!((second.size, second.cards, second.copies[0]), (11, 3, 2));
        let named = second.firsts(&[&one(0)])[0];
        is(named, 1.0 - 9.0 * 8.0 * 7.0 / (11.0 * 10.0 * 9.0));
    }
}
