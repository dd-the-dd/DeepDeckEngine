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
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const HAND: usize = 7;
/// A hand of this size is kept whatever it is worth.
pub const SMALLEST: usize = 5;
/// Turns played out, the two players' together.
pub const TURNS: usize = 1;
pub const PLAYOUTS: usize = 24;
pub const LEAST: usize = 4;
/// The standard errors by which a hand must be worse than the mulligan to be given up,
pub const DOUBT: f64 = 2.0;
/// and the part of the spread of the mulligan's hands.
pub const CLEAR: f64 = 0.75;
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

pub fn clearly_worse(hand: &Worth, mulligan: &Worth) -> bool {
    hand.mean + DOUBT * hand.error.hypot(mulligan.error) + CLEAR * mulligan.spread < mulligan.mean
}

/// The hands of one deck, on the net of that deck alone.
pub struct OpeningHands {
    pub tree: Rc<TurnTree>,
    pub deck: Map<Sym, i64>,
    /// By number of cards kept: what a mulligan to it is worth.
    pub after: RefCell<Map<usize, Worth>>,
    bare: Marking,
    seed: i64,
    /// The hand the tree's tables are for,
    played: RefCell<Option<Vec<Sym>>>,
    /// and its position: another reader of the same tree makes its own.
    from: RefCell<Option<Rc<Marking>>>,
    cards: Vec<Sym>,
    /// The mulligans tried by `prepare`, at most.
    pub most: Cell<usize>,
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
            after: RefCell::default(),
            bare,
            seed,
            played: RefCell::default(),
            from: RefCell::default(),
            cards: cards
                .into_iter()
                .flat_map(|(c, n)| std::iter::repeat_n(c, n as usize))
                .collect(),
            deck,
            most: Cell::new(100),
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

    /// (what these cards are worth with `size` of them kept, the cards to put on the bottom); None when the time was too
    /// short to say.
    pub fn weigh(
        &self,
        cards: &[Sym],
        size: usize,
        seconds: f64,
        playouts: usize,
        now: &dyn Fn() -> f64,
    ) -> Option<(Worth, Vec<Sym>)> {
        let until = now() + seconds;
        let ways = self.splits(cards, size, SHORTLIST);
        let mut got: Vec<Vec<f64>> = vec![vec![]; ways.len()];
        for n in 0..playouts {
            for ((kept, bottom), values) in ways.iter().zip(&mut got) {
                if now() >= until {
                    break;
                }
                values.push(self.play(kept, bottom, n));
            }
        }
        let first = got[0].len();
        let done: Vec<(Worth, &Vec<Sym>)> = got
            .iter()
            .zip(&ways)
            .filter(|(v, _)| v.len() == first && !v.is_empty())
            .map(|(v, way)| (Worth::of(v), &way.1))
            .collect();
        if done
            .first()
            .is_none_or(|(worth, _)| worth.playouts < LEAST.min(playouts))
        {
            return None;
        }
        first_max(done, |x| x.0.mean).map(|(worth, bottom)| (worth, bottom.clone()))
    }

    /// What a mulligan to each size is worth: random hands, each played out once.
    pub fn prepare(&self, seconds: f64, now: &dyn Fn() -> f64) {
        let mut rng = Random::new(self.seed);
        for (size, part) in [(HAND - 1, 0.6), (HAND - 2, 0.4)] {
            let until = now() + part * seconds;
            let mut values = vec![];
            while now() < until && values.len() < self.most.get() {
                let (kept, bottom) = self
                    .splits(&rng.sample(&self.cards, HAND), size, 1)
                    .swap_remove(0);
                values.push(self.play(&kept, &bottom, values.len()));
            }
            if values.len() >= LEAST {
                self.after.borrow_mut().insert(size, Worth::of(&values));
            }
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
    pub after: RefCell<Map<usize, Worth>>,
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
        Self {
            deck,
            after: RefCell::default(),
            first,
            seed,
        }
    }

    pub fn of(&self, cards: &[Sym], made: HandNet) -> Found<OpeningHands> {
        let (tree, position) = made(&cards.iter().copied().collect())?;
        Ok(OpeningHands::new(
            tree, &position, &self.deck, self.seed, self.first,
        ))
    }
}

/// `OpeningHands::prepare` for hands that each need a net: every random hand serves both players' starts (`ways`) and both sizes.
/// `most`: the hands tried, at most. The hands no net could be made for are left out: how many.
pub fn prepare_at_hand(
    ways: &[HandsAtHand],
    seconds: f64,
    most: usize,
    now: &dyn Fn() -> f64,
    made: HandNet,
) -> usize {
    let (mut rng, until) = (Random::new(ways[0].seed), now() + seconds);
    let mut listed: Vec<(Sym, i64)> = ways[0].deck.iter().map(|(c, n)| (*c, *n)).collect();
    listed.sort();
    let cards: Vec<Sym> = listed
        .into_iter()
        .flat_map(|(c, n)| std::iter::repeat_n(c, n as usize))
        .collect();
    let mut values: Map<(usize, usize), Vec<f64>> = (0..ways.len())
        .flat_map(|i| [HAND - 1, HAND - 2].map(|size| ((i, size), vec![])))
        .collect();
    let (mut n, mut without) = (0, 0);
    while n < most && now() < until {
        let seven = rng.sample(&cards, HAND);
        for (i, way) in ways.iter().enumerate() {
            let Ok(hands) = way.of(&seven, made) else {
                without += 1;
                break; // (the net is that of the cards, whoever begins)
            };
            for size in [HAND - 1, HAND - 2] {
                let (kept, bottom) = hands.splits(&seven, size, 1).swap_remove(0);
                values[&(i, size)].push(hands.play(&kept, &bottom, n));
            }
        }
        n += 1;
    }
    for ((i, size), found) in values.iter().filter(|(_, found)| found.len() >= LEAST) {
        ways[*i].after.borrow_mut().insert(*size, Worth::of(found));
    }
    without
}

/// How the opening hands of my deck are read: on its whole net, or on a net each.
pub enum Hands {
    Whole(OpeningHands),
    AtHand(HandsAtHand),
}

impl Hands {
    pub fn deck(&self) -> &Map<Sym, i64> {
        match self {
            Self::Whole(hands) => &hands.deck,
            Self::AtHand(hands) => &hands.deck,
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
        match self {
            Self::Whole(hands) => &hands.after,
            Self::AtHand(hands) => &hands.after,
        }
        .borrow()
        .get(&size)
        .cloned()
    }
    /// The net of the hand is made on the same time, a third of which is left at least.
    pub fn weigh(
        &self,
        cards: &[Sym],
        size: usize,
        seconds: f64,
        playouts: usize,
        now: &dyn Fn() -> f64,
        made: HandNet,
    ) -> Found<Option<(Worth, Vec<Sym>)>> {
        Ok(match self {
            Self::Whole(hands) => hands.weigh(cards, size, seconds, playouts, now),
            Self::AtHand(hands) => {
                let until = now() + seconds;
                let hands = hands.of(cards, made)?;
                hands.weigh(
                    cards,
                    size,
                    (until - now()).max(seconds / 3.0),
                    playouts,
                    now,
                )
            }
        })
    }
    /// The best-looking cards to put on the bottom.
    pub fn bottom(&self, cards: &[Sym], size: usize, made: HandNet) -> Found<Vec<Sym>> {
        let mut splits = match self {
            Self::Whole(hands) => hands.splits(cards, size, 1),
            Self::AtHand(hands) => hands.of(cards, made)?.splits(cards, size, 1),
        };
        Ok(splits.swap_remove(0).1)
    }
}
