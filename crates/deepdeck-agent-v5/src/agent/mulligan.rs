//! Port of `net_mulligan.py`: opening hands weighed on the net. Keep, take a mulligan, and what to put on the bottom.

use crate::agent::playouts::exact::{mean, stdev};
use crate::agent::tree::front;
use crate::agent::value::Found;
use crate::search::turn_tree::{Ordre, TurnTree};
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::cards::cast_profile::matches;
use deepdeck_net::pynum::first_max;
use deepdeck_net::pyrandom::Random;
use deepdeck_net::{Ir, Map, Marking, Set, Sym, sym};
use std::cell::RefCell;
use std::rc::Rc;

pub const HAND: usize = 7;
/// A hand of this size is kept whatever it is worth.
pub const SMALLEST: usize = 5;
/// Turns played out, the two players' together.
pub const TURNS: usize = 1;
/// The deals a hand is played out on, at least; more while it cannot be told from a mulligan and time is left.
pub const PLAYOUTS: usize = 24;
pub const LEAST: usize = 4;
/// The deals each random hand of a mulligan is played out on.
pub const DEALS: usize = 4;
/// The standard errors between a hand and a mulligan from which no more of either is played.
pub const DOUBT: f64 = 2.0;
/// The ways to choose the bottom that are played out; the others are only read as they stand.
pub const SHORTLIST: usize = 3;

/// An average, its standard error, and how far the values are from one another.
#[derive(Clone, Debug, PartialEq)]
pub struct Worth {
    pub mean: f64,
    pub error: f64,
    pub playouts: usize,
    pub spread: f64,
}

impl Worth {
    pub fn of(values: &[f64]) -> Worth {
        let spread = if values.len() > 1 { stdev(values) } else { 1.0 };
        Worth {
            mean: mean(values),
            error: spread / (values.len() as f64).sqrt(),
            playouts: values.len(),
            spread,
        }
    }
}

/// By way to choose the bottom, what each deal gave: the same deals for every way.
type Deals = Vec<Vec<f64>>;

/// What cards are worth with the best of these ways, or `instead` when giving them up is worth more, and how often it is. The
/// choice is made on every other deal and valued on the rest, then the other way round: the best of several averages of the
/// deals it was chosen on is worth less than it looks.
fn valued(deals: &[Vec<f64>], instead: Option<f64>) -> (f64, f64) {
    let first = deals.first().expect("a way");
    if deals.len() == 1 && instead.is_none() {
        return (mean(first), 0.0);
    }
    let part = |way: &Vec<f64>, from: usize| {
        let step = if first.len() < 2 { 1 } else { 2 };
        let from = if first.len() < 2 { 0 } else { from };
        mean(
            &way.iter()
                .skip(from)
                .step_by(step)
                .copied()
                .collect::<Vec<f64>>(),
        )
    };
    let (mut worth, mut given_up) = (0.0, 0.0);
    for half in [0, 1] {
        let looks = |way: &&Vec<f64>| part(way, half);
        let best = first_max(deals.iter(), looks).expect("a way");
        match instead {
            Some(other) if part(best, half) < other => {
                worth += other / 2.0;
                given_up += 0.5;
            }
            _ => worth += part(best, 1 - half) / 2.0,
        }
    }
    (worth, given_up)
}

/// Random hands of seven of one deck, each played out at every size it may be kept at.
pub struct Sevens {
    cards: Vec<Sym>,
    /// The sizes a mulligan may lead to, the largest first.
    sizes: Vec<usize>,
    rng: RefCell<Random>,
    /// By hand and by size.
    hands: RefCell<Vec<Vec<Deals>>>,
}

impl Sevens {
    fn new(deck: &Map<Sym, i64>, seed: i64, sizes: &[usize]) -> Self {
        let mut listed: Vec<(Sym, i64)> = deck.iter().map(|(c, n)| (*c, *n)).collect();
        listed.sort();
        Self {
            cards: listed
                .into_iter()
                .flat_map(|(c, n)| std::iter::repeat_n(c, n as usize))
                .collect(),
            sizes: sizes.to_vec(),
            rng: RefCell::new(Random::new(seed)),
            hands: RefCell::default(),
        }
    }

    fn draw(&self) -> Vec<Sym> {
        self.rng.borrow_mut().sample(&self.cards, HAND)
    }

    /// This hand played out, as `hands` reads its cards: like one that is really held (`Hands::against`), on fewer deals.
    fn play(&self, hands: &OpeningHands, seven: &[Sym]) {
        let from = DEALS * self.hands.borrow().len();
        let at_size = |size: &usize| {
            let ways = hands.splits(seven, *size, SHORTLIST);
            let mut deals: Deals = vec![vec![]; ways.len()];
            (from..from + DEALS).for_each(|n| hands.deal(&ways, &mut deals, n));
            deals
        };
        let played = self.sizes.iter().map(at_size).collect();
        self.hands.borrow_mut().push(played);
    }

    /// What a mulligan to `size` cards is worth: such a hand is kept, or given up for the next size when that is worth more.
    pub fn after(&self, size: usize) -> Option<Worth> {
        let at = self.sizes.iter().position(|s| *s == size)?;
        let next = self.sizes.get(at + 1).and_then(|next| self.after(*next));
        let hands = self.hands.borrow();
        if hands.len() < LEAST {
            return None;
        }
        let instead = next.as_ref().map(|next| next.mean);
        let (values, given_up): (Vec<f64>, Vec<f64>) =
            hands.iter().map(|hand| valued(&hand[at], instead)).unzip();
        let mut worth = Worth::of(&values);
        if let Some(next) = next {
            worth.error = worth.error.hypot(mean(&given_up) * next.error);
        }
        Some(worth)
    }
}

/// The hands of one deck, on the net of that deck alone.
pub struct OpeningHands {
    pub tree: Rc<TurnTree>,
    pub deck: Map<Sym, i64>,
    bare: Marking,
    seed: i64,
    /// The hand the tree's tables are for,
    played: RefCell<Option<Vec<Sym>>>,
    /// and its position: another reader of the same tree makes its own.
    from: RefCell<Option<Rc<Marking>>>,
    cards: Vec<Sym>,
}

fn counted(cards: &[Sym]) -> Map<Sym, i64> {
    let mut out: Map<Sym, i64> = Map::default();
    cards.iter().for_each(|c| *out.entry(*c).or_insert(0) += 1);
    out
}

fn minus(from: &Map<Sym, i64>, less: &Map<Sym, i64>) -> Map<Sym, i64> {
    from.iter()
        .map(|(c, n)| (*c, n - less.get(c).copied().unwrap_or(0)))
        .filter(|(_, n)| *n > 0)
        .collect()
}

fn sorted(cards: &[Sym]) -> Vec<Sym> {
    let mut out = cards.to_vec();
    out.sort();
    out
}

/// `itertools.combinations(range(n), k)`
pub(crate) fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    let mut out = vec![];
    let mut at: Vec<usize> = (0..k).collect();
    if k > n {
        return out;
    }
    loop {
        out.push(at.clone());
        let Some(i) = (0..k).rev().find(|i| at[*i] != i + n - k) else {
            return out;
        };
        at[i] += 1;
        for j in i + 1..k {
            at[j] = at[j - 1] + 1;
        }
    }
}

impl OpeningHands {
    /// `position`: a first turn with any hand, whose cards are replaced; `first`: I play first, so my first turn starts
    /// after its draw.
    pub fn new(
        tree: Rc<TurnTree>,
        position: &Marking,
        deck: &Map<Sym, i64>,
        seed: i64,
        first: bool,
    ) -> Self {
        let deck: Map<Sym, i64> = deck
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(c, n)| (*c, *n))
            .collect();
        let mut bare: Marking = position
            .iter()
            .filter(|(p, _)| !p.starts_with("hand:me") && !p.starts_with("lib:me"))
            .collect();
        if first {
            bare = bare
                .iter()
                .filter(|(p, _)| !p.starts_with("phase:") && !p.starts_with("window:"))
                .collect();
            set_phase(
                &mut bare,
                &[Sym::new("me"), Sym::new("opponent")],
                Sym::new("me"),
                Sym::new("main1"),
            );
        }
        let mut cards: Vec<(Sym, i64)> = deck.iter().map(|(c, n)| (*c, *n)).collect();
        cards.sort();
        Self {
            tree,
            bare,
            seed,
            played: RefCell::default(),
            from: RefCell::default(),
            cards: cards
                .into_iter()
                .flat_map(|(c, n)| std::iter::repeat_n(c, n as usize))
                .collect(),
            deck,
        }
    }

    /// The first turn with this hand, every other card of the deck in the library.
    pub fn marking(&self, hand: &[Sym]) -> Marking {
        let held = counted(hand);
        let left = self.cards.len() as f64 - hand.len() as f64;
        let mut out = self.bare.clone();
        out.set(Sym::new("hand:me"), hand.len() as f64);
        out.set(Sym::new("lib:me"), left);
        if out.has(Sym::new("libSize:me")) {
            out.set(Sym::new("libSize:me"), left);
        }
        held.iter()
            .for_each(|(name, n)| out.set(sym!("hand:me:{name}"), *n as f64));
        minus(&self.deck, &held)
            .iter()
            .for_each(|(name, n)| out.set(sym!("lib:me:{name}"), *n as f64));
        out
    }

    /// The hand played out on the n-th order of the library (the same for every hand that has these cards).
    fn play(&self, hand: &[Sym], bottom: &[Sym], n: usize) -> f64 {
        let left = minus(&minus(&self.deck, &counted(hand)), &counted(bottom));
        let mut order: Vec<Sym> = left
            .iter()
            .flat_map(|(c, n)| std::iter::repeat_n(*c, *n as usize))
            .collect();
        order.sort();
        Random::new(1000 * self.seed + n as i64).shuffle(&mut order);
        let root = self.root(hand);
        let orders: Ordre = [(Sym::new("me"), order), (Sym::new("opponent"), vec![])]
            .into_iter()
            .collect();
        self.tree.tours(&root, &root, &orders, TURNS).0
    }

    /// The hand as it stands, nothing played.
    fn read(&self, hand: &[Sym]) -> f64 {
        let root = self.root(hand);
        self.tree.note(&root, &root, Sym::new("me"))
    }

    pub fn root(&self, hand: &[Sym]) -> Rc<Marking> {
        let root = Rc::new(self.marking(hand));
        let key = sorted(hand);
        let theirs = self
            .from
            .borrow()
            .as_ref()
            .is_some_and(|from| Rc::ptr_eq(from, &self.tree.root.borrow()));
        if self.played.borrow().as_ref() != Some(&key) || !theirs {
            self.tree.notes.borrow_mut().clear(); // (the values are counted from the first turn of one hand)
            self.tree.coups.borrow_mut().clear();
            *self.tree.root.borrow_mut() = root.clone();
            *self.from.borrow_mut() = Some(root.clone());
            *self.played.borrow_mut() = Some(key);
        }
        root
    }

    /// The best-looking ways to keep `size` of these cards: (kept, put on the bottom).
    pub fn splits(&self, cards: &[Sym], size: usize, most: usize) -> Vec<(Vec<Sym>, Vec<Sym>)> {
        if size >= cards.len() {
            return vec![(cards.to_vec(), vec![])];
        }
        let mut found: Map<Vec<Sym>, (Vec<Sym>, Vec<Sym>)> = Map::default();
        for out in combinations(cards.len(), cards.len() - size) {
            let kept: Vec<Sym> = cards
                .iter()
                .enumerate()
                .filter(|(i, _)| !out.contains(i))
                .map(|(_, c)| *c)
                .collect();
            found
                .entry(sorted(&kept))
                .or_insert_with(|| (kept, out.iter().map(|i| cards[*i]).collect()));
        }
        let mut ranked: Vec<(f64, Vec<Sym>, (Vec<Sym>, Vec<Sym>))> = found
            .into_iter()
            .map(|(key, split)| (-self.read(&split.0), key, split))
            .collect();
        ranked.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .expect("a value")
                .then_with(|| a.1.cmp(&b.1))
        });
        ranked
            .into_iter()
            .take(most)
            .map(|(_, _, split)| split)
            .collect()
    }

    /// Each of these ways played out on the n-th deal.
    fn deal(&self, ways: &[(Vec<Sym>, Vec<Sym>)], deals: &mut Deals, n: usize) {
        for ((kept, bottom), values) in ways.iter().zip(deals) {
            values.push(self.play(kept, bottom, n));
        }
    }
}

/// The cards of the deck that this card's own rules can search its owner's library for.
pub fn cards_it_finds(definition: &Ir, deck: &[Ir]) -> Set<Sym> {
    fn walk(node: &Ir, asked: &mut Vec<Ir>) {
        if node.is_map() {
            if *node.get("kind") == *"cards" && *node.get("zone").get("kind") == *"library" {
                asked.push(node.get("where").clone());
            }
            node.entries()
                .iter()
                .for_each(|(_, part)| walk(part, asked));
        } else {
            node.items().iter().for_each(|part| walk(part, asked));
        }
    }
    let mut asked = vec![];
    walk(definition.get("rules"), &mut asked);
    let found = |card: &&Ir| {
        asked
            .iter()
            .any(|where_| matches(card, if where_.is_map() { where_ } else { &Ir::Null }))
    };
    deck.iter()
        .filter(found)
        .map(|c| Sym::from(c.get("name").py_str()))
        .collect()
}

/// For the names in a hand, the playouts on the net of what it can reach and the position of a first turn.
pub type HandNet<'a> = &'a dyn Fn(&Set<Sym>) -> Found<(Rc<TurnTree>, Marking)>;

/// The hands of a deck whose whole net is too large, each on a net of the cards that hand can reach (its own, the deck's lands,
/// what they search for: `HandNet`). The other cards of the library are drawn as cards the net does not know. A mulligan is
/// worth what such hands are worth, read the same way: the two sides of the comparison miss the same things.
pub struct HandsAtHand {
    pub deck: Map<Sym, i64>,
    first: bool,
    seed: i64,
}

impl HandsAtHand {
    pub fn new(deck: &Map<Sym, i64>, seed: i64, first: bool) -> Self {
        let deck = deck
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(c, n)| (*c, *n))
            .collect();
        Self { deck, first, seed }
    }

    pub fn of(&self, cards: &[Sym], made: HandNet) -> Found<OpeningHands> {
        let (tree, position) = made(&cards.iter().copied().collect())?;
        Ok(OpeningHands::new(
            tree, &position, &self.deck, self.seed, self.first,
        ))
    }
}

/// How the opening hands of my deck are read: on its whole net, or on a net each.
pub enum Reader {
    Whole(OpeningHands),
    AtHand(HandsAtHand),
}

/// The opening hands of one deck, and what its mulligans are worth.
pub struct Hands {
    reader: Reader,
    sevens: Sevens,
}

/// Cards kept, against a mulligan.
pub struct Weighed {
    pub worth: Worth,
    pub bottom: Vec<Sym>,
    pub mulligan: Option<Worth>,
}

/// Random hands played out for every player's start (`ways`), each hand on the same net: `most` of them, at most. The hands no
/// net could be made for are left out: how many.
pub fn prepare(
    ways: &[Hands],
    seconds: f64,
    most: usize,
    now: &dyn Fn() -> f64,
    made: HandNet,
) -> usize {
    let until = now() + seconds;
    let (mut n, mut without) = (0, 0);
    while n < most && now() < until {
        let seven = ways[0].sevens.draw();
        if ways.iter().any(|way| way.try_out(&seven, made).is_err()) {
            without += 1; // (the net is that of the cards, whoever begins)
        }
        n += 1;
    }
    without
}

impl Hands {
    /// `sizes`: those a mulligan may lead to, the largest first.
    pub fn new(reader: Reader, seed: i64, sizes: &[usize]) -> Self {
        let deck = match &reader {
            Reader::Whole(hands) => &hands.deck,
            Reader::AtHand(hands) => &hands.deck,
        };
        let sevens = Sevens::new(deck, seed, sizes);
        Self { reader, sevens }
    }
    pub fn deck(&self) -> &Map<Sym, i64> {
        match &self.reader {
            Reader::Whole(hands) => &hands.deck,
            Reader::AtHand(hands) => &hands.deck,
        }
    }
    /// A card as my deck names it: one with two faces is "Front // Back" there, and shows its front in a hand.
    pub fn named(&self, shown: Sym) -> Sym {
        let deck = self.deck();
        if deck.contains_key(&shown) {
            return shown;
        }
        let same = |c: &&Sym| front(c) == front(&shown);
        deck.keys().find(same).copied().unwrap_or(shown)
    }
    /// What a mulligan to `size` cards is worth.
    pub fn after(&self, size: usize) -> Option<Worth> {
        self.sevens.after(size)
    }

    fn try_out(&self, seven: &[Sym], made: HandNet) -> Found<()> {
        match &self.reader {
            Reader::Whole(hands) => self.sevens.play(hands, seven),
            Reader::AtHand(hands) => self.sevens.play(&hands.of(seven, made)?, seven),
        }
        Ok(())
    }

    /// These cards with `size` of them kept, against a mulligan to `next` cards (None: they are kept whatever they are worth).
    /// After `playouts` deals, more of the side that is known the least, until the two can be told apart or `seconds` have
    /// passed; no more with `counted`. The net of the hand is made on the same time, a third of which is left at least.
    /// None when the time was too short to say.
    #[allow(clippy::too_many_arguments)]
    pub fn against(
        &self,
        cards: &[Sym],
        size: usize,
        next: Option<usize>,
        seconds: f64,
        (playouts, counted): (usize, bool),
        now: &dyn Fn() -> f64,
        made: HandNet,
    ) -> Found<Option<Weighed>> {
        let until = now() + seconds;
        let own;
        let hands = match &self.reader {
            Reader::Whole(hands) => hands,
            Reader::AtHand(hands) => {
                own = hands.of(cards, made)?;
                &own
            }
        };
        let until = until.max(now() + seconds / 3.0);
        let ways = hands.splits(cards, size, SHORTLIST);
        let mut deals: Deals = vec![vec![]; ways.len()];
        let mut without = 0;
        let mut n = 0;
        while now() < until {
            if n >= playouts {
                let mulligan = next.and_then(|next| self.after(next));
                let Some(mulligan) = mulligan.filter(|_| !counted) else {
                    break;
                };
                let worth = held(&deals);
                let doubt = DOUBT * worth.error.hypot(mulligan.error);
                if (worth.mean - mulligan.mean).abs() >= doubt {
                    break;
                }
                if mulligan.error > worth.error && without < LEAST {
                    if self.try_out(&self.sevens.draw(), made).is_err() {
                        without += 1;
                    }
                    continue;
                }
            }
            hands.deal(&ways, &mut deals, n);
            n += 1;
        }
        if n < LEAST.min(playouts) || n == 0 {
            return Ok(None);
        }
        let best = first_max(0..ways.len(), |way: &usize| mean(&deals[*way]));
        Ok(Some(Weighed {
            worth: held(&deals),
            bottom: ways[best.expect("a way")].1.clone(),
            mulligan: next.and_then(|next| self.after(next)),
        }))
    }

    /// The best-looking cards to put on the bottom.
    pub fn bottom(&self, cards: &[Sym], size: usize, made: HandNet) -> Found<Vec<Sym>> {
        let mut splits = match &self.reader {
            Reader::Whole(hands) => hands.splits(cards, size, 1),
            Reader::AtHand(hands) => hands.of(cards, made)?.splits(cards, size, 1),
        };
        Ok(splits.swap_remove(0).1)
    }
}

/// What cards played out on these deals are worth.
fn held(deals: &[Vec<f64>]) -> Worth {
    let best = first_max(deals.iter(), |way: &&Vec<f64>| mean(way));
    Worth {
        mean: valued(deals, None).0,
        ..Worth::of(best.expect("a way"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ways that are each as good as the other: the better average on two deals is luck.
    #[test]
    fn the_best_of_two_ways_is_not_valued_on_the_deals_it_was_chosen_on() {
        let deals = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        assert_eq!(valued(&deals, None).0, 0.0);
        assert_eq!(valued(&[vec![0.5, 0.25]], None), (0.375, 0.0));
    }

    /// Hands of six worth 1 or -1, of five worth 0: the bad ones are given up.
    #[test]
    fn a_mulligan_counts_the_right_to_take_another() {
        let deck: Map<Sym, i64> = [(Sym::new("Island"), 20)].into_iter().collect();
        let sevens = Sevens::new(&deck, 1, &[6, 5]);
        assert_eq!(sevens.after(6), None);
        for n in 0..8 {
            let six = if n % 2 == 0 { 1.0 } else { -1.0 };
            let played = vec![vec![vec![six; DEALS]], vec![vec![0.0; DEALS]]];
            sevens.hands.borrow_mut().push(played);
        }
        assert_eq!(sevens.after(5).map(|w| w.mean), Some(0.0));
        assert_eq!(sevens.after(6).map(|w| w.mean), Some(0.5));
    }
}
