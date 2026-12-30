//! The sets of cards a choice allows. Few of them: each is looked at. Many (five cards of a library): none is listed; a set is
//! made card by card, each time the one that leaves the most, then a card or two are exchanged while that is better and time is
//! left. What was looked at is told beside how many sets there are.

use crate::deck::card_sets::{admits, legal_set, may_grow};
use deepdeck_net::pynum::first_max;
use deepdeck_net::{Ir, Map, Set, Sym};

/// The sets looked at one by one at most; and when the work is counted and not timed, those looked at in all.
pub(crate) const LISTED: usize = 200;
/// A set is better than another by more than the rounding of a sum.
const BETTER: f64 = 1e-9;

/// The cards to choose from, cards of one name together, and how many are taken.
pub(crate) struct Among {
    kinds: Vec<Vec<Sym>>,
    least: usize,
    most: usize,
    /// The choice, for what it asks of the set as a whole; null when it asks nothing.
    choice: Ir,
    /// The only sets that may be answered, by their kinds in order, when there are fewer than the choice allows (`offering`).
    offered: Option<Set<Vec<usize>>>,
}

/// The sets looked at, by their kinds in order.
struct Looked<'a> {
    among: &'a Among,
    value: &'a mut dyn FnMut(&[Sym]) -> f64,
    seen: Map<Vec<usize>, f64>,
    /// Those the choice allows, as they were made.
    found: Map<Vec<usize>, (Vec<usize>, f64)>,
}

impl Looked<'_> {
    /// What a set is worth. None when it was not looked at yet and `go` says there is no time to.
    fn at(&mut self, set: &[usize], go: bool) -> Option<f64> {
        let mut key = set.to_vec();
        key.sort_unstable();
        if let Some(known) = self.seen.get(&key) {
            return Some(*known);
        }
        if !go {
            return None;
        }
        let ids = self.among.ids(set);
        let value = (self.value)(&ids);
        if self.among.may_answer(set) {
            self.found.insert(key.clone(), (set.to_vec(), value));
        }
        self.seen.insert(key, value);
        Some(value)
    }
}

impl Among {
    pub(crate) fn new(
        from: &[Sym],
        (least, most): (usize, usize),
        name: &dyn Fn(Sym) -> Sym,
        choice: Ir,
    ) -> Self {
        let mut kinds: Map<Sym, Vec<Sym>> = Map::default();
        for id in from {
            kinds.entry(name(*id)).or_default().push(*id);
        }
        Self {
            kinds: kinds.into_values().collect(),
            least,
            most: most.min(from.len()),
            choice,
            offered: None,
        }
    }

    /// Only these sets may be answered. None when none of them is made of the cards to choose from.
    pub(crate) fn offering(mut self, sets: &[Vec<Sym>]) -> Option<Self> {
        let kinds = self.kinds.iter().enumerate();
        let kind_of: Map<Sym, usize> = kinds
            .flat_map(|(at, kind)| kind.iter().map(move |id| (*id, at)))
            .collect();
        let known = |set: &Vec<Sym>| -> Option<Vec<usize>> {
            let mut kinds: Vec<usize> = set
                .iter()
                .map(|id| kind_of.get(id).copied())
                .collect::<Option<_>>()?;
            kinds.sort_unstable();
            Some(kinds)
        };
        let offered: Set<Vec<usize>> = sets.iter().filter_map(known).collect();
        if offered.is_empty() {
            return None;
        }
        self.offered = Some(offered);
        Some(self)
    }

    /// Whether this set may be answered; one the choice allows may not be offered.
    fn may_answer(&self, set: &[usize]) -> bool {
        if !self.enough(set) {
            return false;
        }
        match &self.offered {
            Some(offered) => {
                let mut kinds = set.to_vec();
                kinds.sort_unstable();
                offered.contains(&kinds)
            }
            None => self.allows(&self.ids(set)),
        }
    }

    pub(crate) fn least(&self) -> usize {
        self.least
    }

    pub(crate) fn most(&self) -> usize {
        self.most
    }

    pub(crate) fn cards(&self) -> impl Iterator<Item = Sym> + '_ {
        self.kinds.iter().flatten().copied()
    }

    pub(crate) fn allows(&self, ids: &[Sym]) -> bool {
        (self.least..=self.most).contains(&ids.len()) && admits(&self.choice, ids)
    }

    /// How many sets there are: those offered, or else what the choice asks of a set as a whole left aside.
    pub(crate) fn count(&self) -> f64 {
        if let Some(offered) = &self.offered {
            return offered.len() as f64;
        }
        let mut ways = vec![0.0; self.most + 1];
        ways[0] = 1.0;
        for kind in &self.kinds {
            for size in (1..=self.most).rev() {
                let more: f64 = (1..=kind.len().min(size)).map(|n| ways[size - n]).sum();
                ways[size] += more;
            }
        }
        ways.iter().skip(self.least).sum()
    }

    /// Every set allowed; of cards of one name, which one is no matter.
    pub(crate) fn all(&self) -> Vec<Vec<Sym>> {
        if let Some(offered) = &self.offered {
            return offered.iter().map(|set| self.ids(set)).collect();
        }
        let mut out = vec![];
        for count in self.least..=self.most {
            each_set(&self.kinds, count, &mut vec![], &mut |ids| {
                if admits(&self.choice, ids) {
                    out.push(ids.to_vec());
                }
            });
        }
        out
    }

    /// The sets of `all` made one at a time, those of the fewest cards first. None in between: a part of a set was looked at, and
    /// whoever asks may see whether there is time for more.
    pub(crate) fn one_by_one(&self) -> impl Iterator<Item = Option<Vec<Sym>>> + '_ {
        let mut sizes = self.least..=self.most;
        let mut size = 0;
        let mut parts: Vec<(usize, Vec<Sym>)> = vec![];
        std::iter::from_fn(move || {
            let Some((kind, taken)) = parts.pop() else {
                size = sizes.next()?;
                parts.push((0, vec![]));
                return Some(None);
            };
            let short = size - taken.len();
            if short == 0 {
                return Some(self.allows(&taken).then_some(taken));
            }
            if self.kinds[kind..].iter().map(Vec::len).sum::<usize>() < short {
                return Some(None);
            }
            let cards = &self.kinds[kind];
            for n in 0..=cards.len().min(short) {
                let more = [&taken[..], &cards[..n]].concat();
                if n == 0 || may_grow(&self.choice, &more) {
                    parts.push((kind + 1, more));
                }
            }
            Some(None)
        })
    }

    /// The set of the cards worth the most by themselves. None when no allowed set was found.
    pub(crate) fn dearest(&self, worth: &dyn Fn(Sym) -> f64) -> Option<Vec<Sym>> {
        let mut cards: Vec<Sym> = self.cards().collect();
        cards.sort_by(|a, b| worth(*b).total_cmp(&worth(*a)));
        let set = legal_set(&self.choice, &cards[..self.most], &cards);
        self.allows(&set).then_some(set)
    }

    /// The cards of a set told by kind, in its order.
    fn ids(&self, set: &[usize]) -> Vec<Sym> {
        set.iter()
            .enumerate()
            .map(|(i, kind)| {
                let before = set[..i].iter().filter(|k| *k == kind).count();
                self.kinds[*kind][before]
            })
            .collect()
    }

    /// Whether there are cards enough for this set.
    fn enough(&self, set: &[usize]) -> bool {
        set.iter()
            .all(|kind| set.iter().filter(|k| *k == kind).count() <= self.kinds[*kind].len())
    }

    /// Whether there are cards enough for this set, and more may still make it an allowed one.
    fn fits(&self, set: &[usize]) -> bool {
        self.enough(set)
            && match &self.offered {
                Some(offered) => {
                    let mut kinds = set.to_vec();
                    kinds.sort_unstable();
                    offered.iter().any(|whole| within(&kinds, whole))
                }
                None => may_grow(&self.choice, &self.ids(set)),
            }
    }

    /// Sets looked at, the best first, each with what it is worth: all of them when they are few. `value` is asked of sets still
    /// too small too. `go`: whether there is time once this share of it is used and so many sets were looked at. The set the
    /// time ends on is completed, so there is one unless the choice allows none.
    pub(crate) fn looked(
        &self,
        value: &mut dyn FnMut(&[Sym]) -> f64,
        go: &dyn Fn(f64, usize) -> bool,
    ) -> Vec<(Vec<Sym>, f64)> {
        let mut out: Vec<(Vec<Sym>, f64)> = vec![];
        if self.count() <= LISTED as f64 {
            for ids in self.all() {
                if !out.is_empty() && !go(1.0, out.len()) {
                    break;
                }
                let worth = value(&ids);
                out.push((ids, worth));
            }
        } else {
            let mut looked = Looked {
                among: self,
                value,
                seen: Map::default(),
                found: Map::default(),
            };
            let (taken, order) = self.grown(&mut looked, go);
            self.completed(&mut looked, &taken, &order);
            self.exchanged(&mut looked, &order, go);
            let found = looked.found.into_values();
            out.extend(found.map(|(set, worth)| (self.ids(&set), worth)));
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    /// A set made card by card; and the kinds, those worth the most alone first.
    fn grown(
        &self,
        looked: &mut Looked,
        go: &dyn Fn(f64, usize) -> bool,
    ) -> (Vec<usize>, Vec<usize>) {
        let mut taken: Vec<usize> = vec![];
        let mut order: Vec<usize> = (0..self.kinds.len()).collect();
        if self.least == 0 {
            looked.at(&[], true);
        }
        let mut time = true;
        while time && taken.len() < self.most {
            let mut next: Vec<(usize, f64)> = vec![];
            for kind in &order {
                let mut set = taken.clone();
                set.push(*kind);
                if !self.fits(&set) {
                    continue;
                }
                let on = go(0.5, looked.seen.len());
                let Some(value) = looked.at(&set, on) else {
                    time = false;
                    break;
                };
                next.push((*kind, value));
            }
            let Some((best, _)) = first_max(next.iter().copied(), |(_, value)| *value) else {
                break;
            };
            if taken.is_empty() {
                next.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut known: Vec<usize> = next.iter().map(|(kind, _)| *kind).collect();
                known.extend(
                    order
                        .iter()
                        .filter(|kind| !next.iter().any(|n| n.0 == **kind)),
                );
                order = known;
            }
            taken.push(best);
        }
        (taken, order)
    }

    /// When no allowed set was looked at yet: one is, made of the cards taken and of the next best ones.
    fn completed(&self, looked: &mut Looked, taken: &[usize], order: &[usize]) {
        if !looked.found.is_empty() {
            return;
        }
        if let Some(offered) = &self.offered {
            // the offered set that holds those taken, and beside them the best ones
            let mut taken = taken.to_vec();
            taken.sort_unstable();
            let rank = |kind: &usize| order.iter().position(|k| k == kind).unwrap_or(0);
            let far = |set: &Vec<usize>| set.iter().map(rank).sum::<usize>();
            let whole = offered.iter().filter(|set| within(&taken, set));
            if let Some(set) = whole.min_by_key(|set| far(set)) {
                looked.at(set, true);
            }
            return;
        }
        let first = self.ids(taken);
        let rest = order.iter().flat_map(|kind| self.kinds[*kind].iter());
        let mut cards = first.clone();
        cards.extend(rest.filter(|id| !first.contains(id)));
        let wanted = &cards[..self.least.max(taken.len())];
        let set = legal_set(&self.choice, wanted, &cards);
        if self.allows(&set) {
            let kind = |id: &Sym| self.kinds.iter().position(|kind| kind.contains(id));
            let set: Vec<usize> = set.iter().filter_map(kind).collect();
            looked.at(&set, true);
        }
    }

    /// The best set, bettered by one card exchanged, added or left out at a time; when none is better, by two exchanged at once
    /// (cards that are worth something together only); until nothing is better or the time is over.
    fn exchanged(&self, looked: &mut Looked, order: &[usize], go: &dyn Fn(f64, usize) -> bool) {
        let Some(mut best) = first_max(looked.found.values(), |(_, v)| *v).cloned() else {
            return;
        };
        while let Some(better) = self
            .one_exchanged(looked, &best, order, go)
            .or_else(|| self.two_exchanged(looked, &best, order, go))
        {
            best = better;
        }
    }

    /// This set when it is allowed and worth more than `than`. An error when the time is over.
    fn better(
        &self,
        looked: &mut Looked,
        set: Vec<usize>,
        than: f64,
        go: &dyn Fn(f64, usize) -> bool,
    ) -> Result<Option<(Vec<usize>, f64)>, ()> {
        if !(self.least..=self.most).contains(&set.len())
            || !self.may_answer(&set)
            || self.offered.is_none() && !self.fits(&set)
        {
            return Ok(None);
        }
        let time = go(1.0, looked.seen.len());
        let value = looked.at(&set, time).ok_or(())?;
        Ok((value > than + BETTER).then_some((set, value)))
    }

    /// The set after each exchange that was better, one after the other. None when there was none.
    fn one_exchanged(
        &self,
        looked: &mut Looked,
        (from, worth): &(Vec<usize>, f64),
        order: &[usize],
        go: &dyn Fn(f64, usize) -> bool,
    ) -> Option<(Vec<usize>, f64)> {
        let (mut best, mut worth, mut any) = (from.clone(), *worth, false);
        let mut at = 0;
        'all: while at <= best.len() {
            for by in order.iter().copied().map(Some).chain([None]) {
                let mut set = best.clone();
                match by {
                    Some(kind) if at < set.len() => set[at] = kind,
                    Some(kind) => set.push(kind),
                    None if at < set.len() => {
                        set.remove(at);
                    }
                    None => continue,
                }
                match self.better(looked, set, worth, go) {
                    Err(()) => break 'all,
                    Ok(None) => {}
                    Ok(Some(better)) => {
                        (best, worth) = better;
                        any = true;
                    }
                }
            }
            at += 1;
        }
        any.then_some((best, worth))
    }

    /// The first set that is better with two cards exchanged.
    fn two_exchanged(
        &self,
        looked: &mut Looked,
        (from, worth): &(Vec<usize>, f64),
        order: &[usize],
        go: &dyn Fn(f64, usize) -> bool,
    ) -> Option<(Vec<usize>, f64)> {
        for (i, one) in order.iter().enumerate() {
            for two in &order[..=i] {
                for b in 1..from.len() {
                    for a in 0..b {
                        let mut set = from.clone();
                        (set[a], set[b]) = (*one, *two);
                        match self.better(looked, set, *worth, go) {
                            Err(()) => return None,
                            Ok(None) => {}
                            found => return found.ok().flatten(),
                        }
                    }
                }
            }
        }
        None
    }
}

/// Each way to take `count` cards, so many of each kind.
fn each_set(kinds: &[Vec<Sym>], count: usize, taken: &mut Vec<Sym>, found: &mut dyn FnMut(&[Sym])) {
    if count == 0 {
        found(taken);
        return;
    }
    let Some((kind, rest)) = kinds.split_first() else {
        return;
    };
    if kinds.iter().map(Vec::len).sum::<usize>() < count {
        return;
    }
    for n in (0..=kind.len().min(count)).rev() {
        taken.extend(&kind[..n]);
        each_set(rest, count - n, taken, found);
        taken.truncate(taken.len() - n);
    }
}

/// Whether all of `part` is in `whole`, both in order.
fn within(part: &[usize], whole: &[usize]) -> bool {
    let mut rest = whole.iter();
    part.iter().all(|kind| rest.any(|k| k == kind))
}

/// How many sets, as it is said.
pub(crate) fn told(count: f64) -> String {
    if count < 1e9 {
        format!("{count:.0}")
    } else {
        format!("{count:.0e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepdeck_net::ir;

    /// Cards `a1`, `a2`, `b1`...: the letter is the name.
    fn among(cards: &[&str], bounds: (usize, usize), choice: Ir) -> Among {
        let from: Vec<Sym> = cards.iter().map(|c| Sym::new(c)).collect();
        Among::new(
            &from,
            bounds,
            &|id| Sym::new(id.as_str().trim_end_matches(|c: char| c.is_ascii_digit())),
            choice,
        )
    }

    fn many(kinds: usize) -> Vec<String> {
        (0..kinds).map(|k| format!("card{k}x")).collect()
    }

    fn number(id: &Sym) -> usize {
        let digits: String = id.as_str().chars().filter(char::is_ascii_digit).collect();
        digits.parse().expect("a number")
    }

    #[test]
    fn equal_cards_count_once() {
        let sets = among(&["a1", "a2", "b1", "c1"], (2, 2), Ir::Null);
        let seen: Vec<String> = sets
            .all()
            .iter()
            .map(|ids| ids.iter().map(Sym::to_string).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(seen, ["a1 a2", "a1 b1", "a1 c1", "b1 c1"]);
        assert_eq!(sets.count(), 4.0);
        assert_eq!(among(&["a1", "a2", "b1"], (0, 3), Ir::Null).count(), 6.0);
    }

    #[test]
    fn five_of_many_cards_are_found_without_listing_them() {
        let cards = many(35);
        let cards: Vec<&str> = cards.iter().map(String::as_str).collect();
        let sets = among(&cards, (5, 5), Ir::Null);
        assert_eq!(sets.count(), 324_632.0);
        // two cards worth little alone win together
        let mut asked = 0;
        let mut worth = |ids: &[Sym]| {
            asked += 1;
            let of: Vec<usize> = ids.iter().map(number).collect();
            let pair = of.contains(&3) && of.contains(&4);
            of.iter().map(|n| *n as f64).sum::<f64>() + if pair { 500.0 } else { 0.0 }
        };
        let found = sets.looked(&mut worth, &|_, _| true);
        let mut best: Vec<usize> = found[0].0.iter().map(number).collect();
        best.sort_unstable();
        assert_eq!(best.len(), 5);
        assert_eq!(best, [3, 4, 32, 33, 34]);
        assert!(asked < 20_000, "{asked} looked at");
        assert!(found.windows(2).all(|two| two[0].1 >= two[1].1));
    }

    #[test]
    fn there_is_a_whole_set_when_there_is_no_time() {
        let cards = many(35);
        let cards: Vec<&str> = cards.iter().map(String::as_str).collect();
        let sets = among(&cards, (5, 5), Ir::Null);
        let found = sets.looked(&mut |_| 0.0, &|_, _| false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.len(), 5);
        let some = sets.looked(&mut |ids| ids.len() as f64, &|_, seen| seen < 50);
        assert!(!some.is_empty() && some.iter().all(|(ids, _)| ids.len() == 5));
    }

    #[test]
    fn what_the_choice_asks_of_the_set_holds() {
        let cards = many(30);
        let values: Vec<(Sym, Ir)> = cards
            .iter()
            .map(|c| (Sym::new(c), Ir::Int(number(&Sym::new(c)) as i64)))
            .collect();
        let rule = ir!({"kind": "totalAtMost", "value": 20_i64})
            .with("values", Ir::map(values.into_iter().collect::<Map<_, _>>()));
        let choice =
            ir!({"minimum": 0_i64, "maximum": 4_i64}).with("setConstraints", Ir::list([rule]));
        let cards: Vec<&str> = cards.iter().map(String::as_str).collect();
        let sets = among(&cards, (0, 4), choice);
        let sum = |ids: &[Sym]| ids.iter().map(number).sum::<usize>() as f64;
        let found = sets.looked(&mut |ids| sum(ids), &|_, _| true);
        assert!(found.iter().all(|(ids, _)| sum(ids) <= 20.0));
        assert_eq!(found[0].1, 20.0);
        let dearest = sets.dearest(&|id| number(&id) as f64).expect("a set");
        assert!(sum(&dearest) <= 20.0);
    }

    #[test]
    fn the_sets_made_one_by_one_are_all_the_sets() {
        let values = ir!({"a1": 1_i64, "a2": 1_i64, "b1": 2_i64, "c1": 3_i64});
        let rule = ir!({"kind": "totalAtLeast", "value": 3_i64}).with("values", values);
        let asked = ir!({"kind": "cardSelection"}).with("setConstraints", Ir::list([rule]));
        for choice in [Ir::Null, asked] {
            let among = among(&["a1", "a2", "b1", "c1"], (1, 3), choice);
            let ordered = |sets: Vec<Vec<Sym>>| -> Vec<Vec<Sym>> {
                let mut sets = sets;
                sets.iter_mut().for_each(|set| set.sort());
                sets.sort();
                sets
            };
            let made: Vec<Vec<Sym>> = among.one_by_one().flatten().collect();
            assert!(made.is_sorted_by_key(Vec::len));
            assert_eq!(ordered(made), ordered(among.all()));
        }
    }

    /// Of thirty cards any number may be taken, and only the sets of three that begin with one of the first ten are offered.
    #[test]
    fn only_the_sets_offered_are_answered() {
        let cards = many(30);
        let cards: Vec<&str> = cards.iter().map(String::as_str).collect();
        let mut offered = vec![];
        for a in 0..10 {
            for b in a + 1..30 {
                for c in b + 1..30 {
                    offered.push([a, b, c].map(|k| Sym::new(cards[k])).to_vec());
                }
            }
        }
        let is_offered = |ids: &[Sym]| {
            let of: Vec<usize> = ids.iter().map(number).collect();
            of.len() == 3 && of.iter().any(|n| *n < 10)
        };
        let sets = among(&cards, (0, 30), Ir::Null).offering(&offered);
        let sets = sets.expect("sets");
        assert_eq!(sets.count(), offered.len() as f64);
        let mut worth = |ids: &[Sym]| ids.iter().map(number).sum::<usize>() as f64;
        let found = sets.looked(&mut worth, &|_, _| true);
        assert!(found.iter().all(|(ids, _)| is_offered(ids)));
        assert_eq!(found[0].1, 9.0 + 28.0 + 29.0);
        let found = sets.looked(&mut worth, &|_, _| false);
        assert!(found.len() == 1 && is_offered(&found[0].0));
        let none = among(&cards[..2], (0, 2), Ir::Null).offering(&offered[5..6]);
        assert!(none.is_none());
    }
}
