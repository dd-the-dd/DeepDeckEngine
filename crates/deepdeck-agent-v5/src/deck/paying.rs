//! Whether what a line still asks for can be paid, and by which turn: each card cast, each land played and each ability used
//! on a turn of its own or shared, its mana made by the permanents there that turn, in the colours asked.
//!
//! Exact, for the cards given: which turn pays for what, the colours, one land a turn (and the extra ones), a permanent that
//! taps for its own ability and so makes no mana that turn, one that enters tapped or cannot tap yet, the taxes, more for
//! each other spell of the turn included, and a land given up as a cost (its mana is made first).

use crate::deck::line_odds::Cost;
use deepdeck_net::{Map, Set, Sym};
use std::rc::Rc;

pub const COLOURS: [&str; 5] = ["W", "U", "B", "R", "G"];

/// An amount of mana asked: any mana, and that of each colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Price {
    pub generic: i64,
    pub pips: [i64; 5],
}

impl Price {
    pub fn of(cost: &Cost) -> Self {
        let mut price = Self {
            generic: cost.0,
            ..Self::default()
        };
        for (colour, n) in &cost.1 {
            match COLOURS.iter().position(|c| *c == colour.as_str()) {
                Some(i) => price.pips[i] += n,
                None => price.generic += n,
            }
        }
        price
    }
    pub fn total(&self) -> i64 {
        self.generic + self.pips.iter().sum::<i64>()
    }
    pub fn plus(&self, other: &Price) -> Price {
        let mut sum = *self;
        sum.generic += other.generic;
        (0..5).for_each(|i| sum.pips[i] += other.pips[i]);
        sum
    }
    /// The colours it asks for, one bit each.
    pub fn colours(&self) -> u8 {
        (0..5).fold(0, |all, i| all | u8::from(self.pips[i] > 0) << i)
    }
}

/// What a permanent makes in one use: mana of each colour, other mana, what the use costs, and the restriction on what it may
/// pay for (0: none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Made {
    pub pips: [i64; 5],
    pub other: i64,
    pub owes: Price,
    pub only: u32,
}

impl Made {
    fn total(&self) -> i64 {
        self.other + self.pips.iter().sum::<i64>()
    }
    /// `other` pays for all this one does.
    fn within(&self, other: &Made) -> bool {
        self.total() <= other.total()
            && self.pips.iter().zip(&other.pips).all(|(a, b)| a <= b)
            && other.owes.generic <= self.owes.generic
            && other
                .owes
                .pips
                .iter()
                .zip(&self.owes.pips)
                .all(|(a, b)| a <= b)
            && (other.only == 0 || other.only == self.only)
    }
}

/// A permanent, by the mana it makes: once a turn, in one of these ways (none: a land that makes no mana).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Source {
    pub ways: Vec<Made>,
    pub land: bool,
}

/// The sources met so far, each under a number: what the odds are kept by.
#[derive(Default)]
pub struct Sources {
    known: Map<Source, u16>,
    all: Vec<Rc<Source>>,
    narrowed: Map<(u16, u8), u16>,
    /// The colours some source costs to use.
    owed: u8,
}

/// How many there are of each source, one entry each.
pub type Counted = Vec<(u16, i64)>;

impl Sources {
    pub fn number(&mut self, source: Source) -> u16 {
        let mut ways = source.ways;
        ways.sort_unstable();
        ways.dedup();
        let kept: Vec<Made> = (0..ways.len())
            .filter(|i| {
                !(0..ways.len()).any(|j| {
                    j != *i && ways[*i].within(&ways[j]) && (j < *i || !ways[j].within(&ways[*i]))
                })
            })
            .map(|i| ways[i])
            .collect();
        let source = Source {
            ways: kept,
            land: source.land,
        };
        if let Some(known) = self.known.get(&source) {
            return *known;
        }
        let colours = source.ways.iter().fold(0, |a, w| a | w.owes.colours());
        self.owed |= colours;
        let number = self.all.len() as u16;
        self.all.push(Rc::new(source.clone()));
        self.known.insert(source, number);
        number
    }

    pub fn ways(&self, number: u16) -> Vec<Made> {
        self.all[number as usize].ways.clone()
    }

    pub fn makes(&self, number: u16) -> bool {
        !self.all[number as usize].ways.is_empty()
    }

    /// The source as a cost that asks for these colours alone tells it from the others.
    pub fn narrowed(&mut self, number: u16, colours: u8) -> u16 {
        let colours = colours | self.owed;
        if let Some(known) = self.narrowed.get(&(number, colours)) {
            return *known;
        }
        let mut source = (*self.all[number as usize]).clone();
        for way in &mut source.ways {
            for i in (0..5).filter(|i| colours >> i & 1 == 0) {
                way.other += std::mem::take(&mut way.pips[i]);
            }
        }
        let narrow = self.number(source);
        self.narrowed.insert((number, colours), narrow);
        narrow
    }

    /// Whether these sources, each used once at most, pay for `price`; `may`: the restricted mana it may be paid with.
    fn pays(&self, price: &Price, may: u32, sources: &[(u16, i64)]) -> bool {
        let need = price.total();
        if need <= 0 {
            return true;
        }
        let usable = |way: &&Made| way.only & !may == 0;
        let (mut first, mut then): (Vec<(Vec<Made>, i64)>, Vec<(Vec<Made>, i64)>) =
            Default::default();
        let mut most = 0;
        for (number, n) in sources.iter().filter(|(_, n)| *n > 0) {
            let ways: Vec<Made> = self.all[*number as usize]
                .ways
                .iter()
                .filter(usable)
                .copied()
                .collect();
            let best = ways.iter().map(|w| w.total() - w.owes.total()).max();
            most += best.unwrap_or(0).max(0) * n;
            if ways.iter().any(|w| w.owes.total() > 0) {
                first.push((ways, *n));
            } else if !ways.is_empty() {
                then.push((ways, *n));
            }
        }
        if most < need {
            return false;
        }
        if first.is_empty() && price.colours() == 0 {
            return true;
        }
        // what is still owed after each source: those that cost mana come first, so that the others pay for them
        let paid = |left: &Price| left.generic <= 0 && left.colours() == 0;
        let mut left: Vec<Price> = vec![*price];
        for (ways, n) in first.iter().chain(&then) {
            for _ in 0..*n {
                let mut reached: Set<Price> = left.iter().copied().collect();
                for owed in &left {
                    for way in ways {
                        let mut next = owed.plus(&way.owes);
                        next.generic -= way.other;
                        for i in 0..5 {
                            let used = next.pips[i].min(way.pips[i]);
                            next.pips[i] -= used;
                            next.generic -= way.pips[i] - used;
                        }
                        reached.insert(next);
                    }
                }
                left = reached.into_iter().collect();
                if left.iter().any(paid) {
                    return true;
                }
            }
        }
        false
    }
}

/// What a card does for a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Act {
    Cast,
    /// Played as a land.
    Land,
    /// Its ability, from play.
    Use,
    /// Nothing but turns to wait.
    Ready,
}

/// One thing to do for a line: what it asks for as printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    pub card: Sym,
    pub act: Act,
    pub price: Price,
    /// The turns since the step before it.
    pub wait: i64,
    /// `Use`: its cost taps the card or gives it up. `Ready`: it has to be able to tap.
    pub taps: bool,
    /// The other cards' steps of a lower rank are done by then: 0 for what comes first, 1 for what needs it (a card brought back
    /// from the graveyard), 2 for what completes the line.
    pub rank: u8,
    /// Its rank among the steps whose price the position may change.
    pub toll: u16,
}

impl Step {
    pub fn new(card: Sym, act: Act, price: Price) -> Self {
        Self {
            card,
            act,
            price,
            wait: 0,
            taps: false,
            rank: 0,
            toll: 0,
        }
    }
}

/// What a position adds to the price of a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Toll {
    pub more: i64,
    /// For each other spell cast before it that turn.
    pub each: i64,
    /// The restricted mana it may be paid with.
    pub may: u32,
    /// The lands given up to cast it.
    pub gives: i64,
}

/// A step at a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Job {
    pub act: Act,
    pub price: Price,
    pub toll: Toll,
    pub wait: i64,
    pub taps: bool,
    pub rank: u8,
    /// The source its card is, and whether it enters tapped.
    pub source: Option<(u16, bool)>,
}

/// A land that may be played: its source, whether it enters tapped, how many.
pub type Playable = (u16, bool, i64);

/// The turns a line is paid over.
#[derive(Clone, Copy)]
pub struct Plan<'a> {
    pub sources: &'a Sources,
    pub chains: &'a [Rc<[Job]>],
    pub drops: i64,
    /// The last turn: all of it is done by its end.
    pub last: i64,
}

#[derive(Clone)]
struct State {
    /// Per chain: the steps done, and the turn of the last one.
    done: Vec<(usize, i64)>,
    pool: Vec<Playable>,
    there: Counted,
    once: Counted,
    /// The lands among `there` that are pieces of the line.
    kept: Counted,
}

fn add(counts: &mut Counted, number: u16, n: i64) {
    match counts.iter_mut().find(|(known, _)| *known == number) {
        Some((_, held)) => *held += n,
        None => counts.push((number, n)),
    }
}

fn count(counts: &Counted, number: u16) -> i64 {
    counts
        .iter()
        .find(|(known, _)| *known == number)
        .map_or(0, |(_, n)| *n)
}

/// Every way to take `n` things or fewer (`all`: exactly `n`, or all there are) among these counts.
fn picks(counts: &[i64], n: i64, all: bool) -> Vec<Vec<i64>> {
    let mut out: Vec<Vec<i64>> = vec![vec![]];
    for held in counts {
        out = out
            .into_iter()
            .flat_map(|taken| {
                let room = n - taken.iter().sum::<i64>();
                (0..=room.min(*held).max(0)).map(move |k| {
                    let mut taken = taken.clone();
                    taken.push(k);
                    taken
                })
            })
            .collect();
    }
    if all {
        let most = n.min(counts.iter().sum());
        out.retain(|taken| taken.iter().sum::<i64>() == most);
    }
    out.sort_by_key(|taken| taken.iter().sum::<i64>());
    out
}

impl Plan<'_> {
    /// Whether every chain is done by the last turn, from turn `first`, with these permanents, these used up as they make mana,
    /// and these lands to play; `kept`: the lands in play that are pieces of the line.
    pub fn works(
        &self,
        first: i64,
        pool: Vec<Playable>,
        there: &Counted,
        once: &Counted,
        kept: Counted,
    ) -> bool {
        self.from(
            first,
            &State {
                done: vec![(0, 0); self.chains.len()],
                pool,
                there: there.clone(),
                once: once.clone(),
                kept,
            },
        )
    }

    /// How far each chain may go this turn, its price and its land left aside.
    fn reach(&self, turn: i64, state: &State) -> Vec<usize> {
        self.chains
            .iter()
            .zip(&state.done)
            .map(|(chain, (at, when))| {
                let mut to = *at;
                let mut when = *when;
                while to < chain.len() && when + chain[to].wait <= turn {
                    when = turn;
                    to += 1;
                }
                to
            })
            .collect()
    }

    fn from(&self, turn: i64, state: &State) -> bool {
        let whole = |at: &[usize]| at.iter().zip(self.chains).all(|(to, c)| *to == c.len());
        let at: Vec<usize> = state.done.iter().map(|(to, _)| *to).collect();
        if whole(&at) {
            return true;
        }
        if turn > self.last {
            return false;
        }
        let far = self.reach(turn, state);
        let ends = turn == self.last;
        let mut aims: Vec<Vec<usize>> = if whole(&far) {
            vec![far.clone()] // (all of it at once, if it can be paid, needs nothing else read)
        } else {
            vec![]
        };
        if ends && aims.is_empty() {
            return false;
        }
        if !ends {
            let mut all: Vec<Vec<usize>> = vec![vec![]];
            for (from, to) in at.iter().zip(&far) {
                all = all
                    .into_iter()
                    .flat_map(|aim| (*from..=*to).map(move |k| [&aim[..], &[k]].concat()))
                    .collect();
            }
            all.sort_by_key(|aim| std::cmp::Reverse(aim.iter().sum::<usize>()));
            aims = all;
        }
        let before = |chain: &[Job], rank: u8| {
            chain
                .iter()
                .rposition(|job| job.rank < rank)
                .map_or(0, |i| i + 1)
        };
        // (the steps, the lands given up and the mana used up of what was tried already: less of it for no more left is no use)
        let mut tried: Vec<(Vec<usize>, i64, Vec<i64>, (i64, usize))> = vec![];
        for aim in aims {
            let new: Vec<Job> = (0..aim.len())
                .flat_map(|i| self.chains[i][at[i]..aim[i]].iter().copied())
                .collect();
            let ready = (0..aim.len()).all(|i| {
                let ranks = self.chains[i][at[i]..aim[i]].iter().map(|job| job.rank);
                let rank = ranks.max().unwrap_or(0);
                (0..aim.len()).all(|j| j == i || aim[j] >= before(&self.chains[j], rank))
            });
            let drops = self.drops - new.iter().filter(|j| j.act == Act::Land).count() as i64;
            if !ready || drops < 0 {
                continue;
            }
            let mut price = new
                .iter()
                .fold(Price::default(), |sum, job| sum.plus(&job.price));
            let spells = new.iter().filter(|j| j.act == Act::Cast).count() as i64;
            let each = new.iter().map(|j| j.toll.each).max().unwrap_or(0);
            price.generic += each * spells * (spells - 1) / 2;
            let may = new
                .iter()
                .filter(|j| j.price.total() > 0)
                .fold(u32::MAX, |may, j| may & j.toll.may);
            let gives: i64 = new.iter().map(|j| j.toll.gives).sum();
            let counts: Vec<i64> = state.pool.iter().map(|(_, _, n)| *n).collect();
            for (nth, played) in picks(&counts, drops, true).into_iter().enumerate() {
                let (mut there, mut kept) = (state.there.clone(), state.kept.clone());
                let mut later: Counted = vec![];
                for ((source, tapped, _), n) in state.pool.iter().zip(&played) {
                    add(if *tapped { &mut later } else { &mut there }, *source, *n);
                }
                for job in new.iter().filter(|j| j.act == Act::Land) {
                    if let Some((source, tapped)) = job.source {
                        add(if tapped { &mut later } else { &mut there }, source, 1);
                        add(&mut kept, source, 1);
                    }
                }
                let mut now = there.clone();
                for job in new.iter().filter(|j| j.act == Act::Use && j.taps) {
                    if let Some((source, _)) = job.source {
                        add(&mut now, source, -1);
                    }
                }
                let held: Vec<i64> = state.once.iter().map(|(_, n)| *n).collect();
                for used in picks(&held, held.iter().sum(), false) {
                    let less = tried.iter().any(|(more, lands, spent, n)| {
                        *n == (drops, nth)
                            && *lands == gives
                            && more.iter().zip(&aim).all(|(a, b)| a >= b)
                            && spent.iter().zip(&used).all(|(a, b)| a <= b)
                    });
                    if less {
                        continue;
                    }
                    let mut all = now.clone();
                    for ((source, _), n) in state.once.iter().zip(&used) {
                        add(&mut all, *source, *n);
                    }
                    if !self.sources.pays(&price, may, &all) {
                        continue;
                    }
                    if ends || whole(&aim) {
                        // (a land to give up is there: what the line needs none of, or one that made its mana)
                        if gives == 0 || !self.given(&there, &later, &kept, gives).is_empty() {
                            return true;
                        }
                        continue;
                    }
                    tried.push((aim.clone(), gives, used.clone(), (drops, nth)));
                    let mut pool = state.pool.clone();
                    pool.iter_mut().zip(&played).for_each(|(p, n)| p.2 -= n);
                    let mut once = state.once.clone();
                    once.iter_mut().zip(&used).for_each(|(o, n)| o.1 -= n);
                    let done = (0..aim.len())
                        .map(|i| {
                            if aim[i] > at[i] {
                                (aim[i], turn)
                            } else {
                                state.done[i]
                            }
                        })
                        .collect();
                    let next = State {
                        done,
                        pool,
                        there: there.clone(),
                        once,
                        kept: kept.clone(),
                    };
                    let left = if gives == 0 {
                        let mut left = there.clone();
                        later.iter().for_each(|(s, n)| add(&mut left, *s, *n));
                        vec![left]
                    } else {
                        self.given(&there, &later, &kept, gives)
                    };
                    for there in left {
                        let next = State {
                            there,
                            ..next.clone()
                        };
                        if self.from(turn + 1, &next) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// What is left in play once `gives` lands are given up, for each choice of them: no piece of the line.
    fn given(&self, there: &Counted, later: &Counted, kept: &Counted, gives: i64) -> Vec<Counted> {
        let mut all = there.clone();
        later.iter().for_each(|(s, n)| add(&mut all, *s, *n));
        let free: Vec<i64> = all
            .iter()
            .map(|(s, n)| {
                if self.sources.all[*s as usize].land {
                    (n - count(kept, *s)).max(0)
                } else {
                    0
                }
            })
            .collect();
        if free.iter().sum::<i64>() < gives {
            return vec![];
        }
        picks(&free, gives, true)
            .into_iter()
            .map(|taken| {
                let left = all.iter().zip(taken).map(|((s, n), k)| (*s, n - k));
                left.collect()
            })
            .collect()
    }
}
