//! Who arrives first, read on a chain over the renewals instead of a list of ways to draw.
//!
//! The chain of a side holds, renewal by renewal, every situation its attack can be in and its odds: the threats held and in play,
//! the lands, the life taken, and the answers the other side holds against them. A draw goes through each kind of card that counts
//! here, at its exact odds given what was seen; what follows (lands, casts, answers, the attack) is played at once by one fixed
//! policy: the best threat that can be paid for is cast, and what can answer it does. Cards that do the same here are one kind, and
//! two draws that end in the same situation are one.
//!
//! When there are more situations than are kept (`most`), the rarest are given to the two kept ones that would arrive just before
//! and just after them, so that the expected arrival does not move. With `most` large enough nothing is given away.
//!
//! The other side's hidden hand is read by classes: which answers it holds, and whether another card is there to pay for one that
//! takes one with it. Every situation carries its odds for each class at once, so one reading gives the row of all of them, and the
//! value of an unnamed hand is the weighted sum of the row (`Row`): one plan for me, and for the other side the plan that is best
//! with what it holds.
//!
//! A draw that is an answer is no threat. Each reading also tells apart how many answers a side draws in its next `WINDOW` draws:
//! given that number, its threats and its answers are read at the odds that go with it, on both chains.

use super::*;

/// The columns of a reading: a class of the hidden hand with the answers each side draws.
const LABELS: usize = 4;
type Odds = [f32; LABELS];
/// The situations kept: for a value, and to compare plans.
pub const KEPT: usize = 32;
const FEW: usize = 12;
/// The classes of the hidden hand told apart, and those the plans are chosen on.
const HANDS: usize = 10;
const CHOSEN: usize = 2;
/// The draws over which the answers drawn are counted.
const WINDOW: usize = 8;
/// The numbers of answers told apart, mine and the other side's: the last one is that many or more.
const COUNTS: [usize; 2] = [1, 3];
/// The kinds of answers the hidden hand is told by.
const GROUPS: usize = 4;
const HELD: usize = 2;
/// The kinds of threats and of answers one chain tells apart.
const KINDS: usize = 15;
const STOPS: usize = 8;
const UNITS: usize = 8;
const NONE: u8 = 0xff;
/// By class drawn: threats, then lands; then the other side's answers.
const DRAWS: usize = 24;
const THEIRS: usize = 16;
/// What is too rare to follow.
const TRACE: f32 = 1e-7;
/// Plans this close are read again with all the situations.
const NEAR: f64 = 0.1;

/// A situation: all that decides what comes next.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Key {
    /// The threats held, by kind, four bits each.
    held: u64,
    /// The other side's answers, the same way; and the cards it holds that can pay for one.
    stops: u32,
    feed: u8,
    /// The creatures in play: the kind, and the renewal it came on while that matters.
    units: [u8; UNITS],
    /// The life taken, in quarters.
    taken: u16,
    /// Lands drawn, and lands played from the hand.
    drawn: u8,
    played: u8,
    /// By colour short, the lands still missing, two bits each.
    short: u8,
    /// What is paid already of the costs beside the threats, a bit each.
    paid: u8,
    /// Lands the other side took.
    gone: u8,
    /// Cards of the graveyard more or less than expected, from 128.
    yard: u8,
    /// Answers the other side drew since the start.
    asked: u8,
}

#[derive(Clone, Copy)]
struct State {
    key: Key,
    odds: Odds,
    /// All its odds together, and the cards seen of each class, weighted by them.
    mass: f32,
    seen: [f32; DRAWS],
}

/// The room a reading works in, kept from one to the next.
#[derive(Default)]
pub struct Work {
    now: Vec<State>,
    next: Vec<State>,
    table: Vec<u32>,
    order: Vec<(f32, u32)>,
    /// The most situations there were at once, and how many draws were followed.
    pub note: String,
    pub widest: usize,
    pub moves: usize,
    pub chains: usize,
}

fn hash(key: &Key) -> usize {
    let units = u64::from_le_bytes(key.units);
    let small = u64::from(key.taken)
        | u64::from(key.drawn) << 16
        | u64::from(key.played) << 24
        | u64::from(key.short) << 32
        | u64::from(key.paid) << 40
        | u64::from(key.gone) << 48
        | u64::from(key.yard) << 56;
    let last = u64::from(key.stops) | u64::from(key.feed) << 32 | u64::from(key.asked) << 40;
    let mut h = key.held;
    for x in [units, small, last] {
        h = (h.rotate_left(23) ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    (h ^ h >> 29) as usize
}

impl Work {
    fn clear(&mut self) {
        self.next.clear();
        self.table.fill(0);
    }
    fn push(&mut self, key: &Key, odds: &Odds, seen: &[f32; DRAWS], more: Option<usize>) {
        let mass: f32 = odds.iter().sum();
        if mass <= TRACE {
            return;
        }
        if self.table.len() < 2 * (self.next.len() + 1) {
            let size = (4 * (self.next.len() + 1)).next_power_of_two().max(1024);
            self.table = vec![0; size];
            for (i, s) in self.next.iter().enumerate() {
                let mut at = hash(&s.key) & (size - 1);
                while self.table[at] != 0 {
                    at = (at + 1) & (size - 1);
                }
                self.table[at] = i as u32 + 1;
            }
        }
        self.moves += 1;
        let size = self.table.len();
        let mut at = hash(key) & (size - 1);
        loop {
            let i = self.table[at];
            if i == 0 {
                self.table[at] = self.next.len() as u32 + 1;
                let mut state = State {
                    key: *key,
                    odds: *odds,
                    mass,
                    seen: seen.map(|x| x * mass),
                };
                if let Some(class) = more {
                    state.seen[class] += mass;
                }
                self.next.push(state);
                return;
            }
            let known = &mut self.next[i as usize - 1];
            if known.key == *key {
                known.mass += mass;
                for (a, b) in known.odds.iter_mut().zip(odds) {
                    *a += b;
                }
                for (a, b) in known.seen.iter_mut().zip(seen) {
                    *a += b * mass;
                }
                if let Some(class) = more {
                    known.seen[class] += mass;
                }
                return;
            }
            at = (at + 1) & (size - 1);
        }
    }
    /// What was made is what there is now, no more than `most` of them.
    fn turn(&mut self, most: usize, soon: impl Fn(&Key) -> f32) {
        self.widest = self.widest.max(self.next.len());
        if self.next.len() > most {
            self.cut(most, soon);
        }
        for s in &mut self.next {
            let one = 1.0 / s.mass;
            for x in &mut s.seen {
                *x *= one;
            }
        }
        std::mem::swap(&mut self.now, &mut self.next);
    }
    fn cut(&mut self, most: usize, soon: impl Fn(&Key) -> f32) {
        // (as many on every part of the way, the heaviest there: the rare fast and slow ones have theirs)
        self.order.clear();
        let all = self.next.iter().enumerate();
        self.order
            .extend(all.map(|(i, s)| (soon(&s.key), i as u32)));
        self.order
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let weight = |i: u32| self.next[i as usize].mass.sqrt();
        let step = self.order.iter().map(|o| weight(o.1)).sum::<f32>() / most as f32;
        let mut kept: Vec<(f32, u32)> = Vec::with_capacity(most + 1);
        let (mut sum, mut part) = (0.0, usize::MAX);
        for o in &self.order {
            let at = ((sum + 0.5 * weight(o.1)) / step) as usize;
            sum += weight(o.1);
            match kept.last_mut().filter(|_| at == part) {
                Some(last) if weight(last.1) >= weight(o.1) => {}
                Some(last) => *last = *o,
                None => kept.push(*o),
            }
            part = at;
        }
        let most = kept.len();
        for (when, of) in self.order.iter().copied() {
            if kept.iter().any(|k| k.1 == of) {
                continue;
            }
            let from = self.next[of as usize];
            let at = kept.partition_point(|k| k.0 < when);
            let shares = if at == 0 {
                [(0, 1.0), (0, 0.0)]
            } else if at == most {
                [(most - 1, 1.0), (0, 0.0)]
            } else {
                let (low, high) = (kept[at - 1].0, kept[at].0);
                let up = (when - low) / (high - low).max(1e-6);
                [(at - 1, 1.0 - up), (at, up)]
            };
            for (at, share) in shares.into_iter().filter(|(_, share)| *share > 0.0) {
                let to = &mut self.next[kept[at].1 as usize];
                to.mass += share * from.mass;
                for (a, b) in to.odds.iter_mut().zip(&from.odds) {
                    *a += share * b;
                }
                for (a, b) in to.seen.iter_mut().zip(&from.seen) {
                    *a += share * b;
                }
            }
        }
        let next: Vec<State> = kept.iter().map(|k| self.next[k.1 as usize]).collect();
        self.next.clear();
        self.next.extend(next);
    }
}

fn count(all: u64, kind: usize) -> u64 {
    all >> (4 * kind) & 15
}

/// What the hidden hand may be: of each group of answers so many, and whether a card that can pay for one is there.
#[derive(Clone, Debug)]
pub struct Class {
    pub odds: f64,
    pub held: [u8; GROUPS],
    pub feed: bool,
}
impl Class {
    fn cards(&self) -> usize {
        self.held.iter().map(|n| usize::from(*n)).sum()
    }
}

/// One column: a class of the hidden hand, and the answers each side draws in its next draws.
#[derive(Clone, Copy)]
struct Label {
    class: usize,
    odds: f64,
    drawn: [f32; 2],
}

/// The columns of a match: they do not depend on the plans.
struct Labels {
    /// The groups of the other side's answers, as cards by rank under 64, and their copies among its unseen cards.
    groups: Vec<(u64, usize)>,
    classes: Vec<Class>,
    /// Those of the class being read, and those of all.
    list: Vec<Label>,
    all: Vec<Label>,
    /// One of those answers is a threat too.
    double: bool,
    /// By side: the cards that are answers.
    answers: [u64; 2],
    /// By side: the draws the answers are counted over, 0: not counted.
    window: [usize; 2],
}

/// The answers of this list that are more than a body in the way.
fn real(drawn: &[(Trade, usize, u8, u64)]) -> impl Iterator<Item = &(Trade, usize, u8, u64)> {
    drawn.iter().filter(|d| d.0.wall.is_none() && d.3 != 0)
}

impl Labels {
    /// `against`: by side, the answers met by the attack of the other one.
    fn new(seats: [&Seat; 2], against: [&Answers; 2], counts: [usize; 2]) -> Self {
        let it = against[1];
        let hidden = seats[1].hidden.min(it.size);
        let real_ones: Vec<(u64, usize, bool)> = real(&it.drawn)
            .take(if hidden > 0 { GROUPS } else { 0 })
            .map(|d| (d.3, d.1, d.0.pitch))
            .collect();
        let groups: Vec<(u64, usize)> = real_ones.iter().map(|g| (g.0, g.1)).collect();
        let pitched = real_ones.iter().map(|g| g.2).collect::<Vec<bool>>();
        let inside = groups.iter().fold(0, |all, g| all | g.0);
        // (an answer of another group that can pay is no matter here: it is spent for itself)
        let feeds = copies_of(&seats[1].pool, it.feeds.2 & !inside);
        let mut classes: Vec<Class> = vec![];
        let mut held = [0u8; GROUPS];
        let rest = it.size - groups.iter().map(|g| g.1).sum::<usize>();
        loop {
            let n: usize = held.iter().map(|n| usize::from(*n)).sum();
            if n <= hidden {
                let mut ways = 1.0;
                for (k, (_, copies)) in held.iter().zip(&groups) {
                    ways *= chosen(*copies, usize::from(*k));
                }
                let pays = held.iter().zip(&pitched).any(|(k, p)| *k > 0 && *p);
                let left = hidden - n;
                let all = chosen(rest, left);
                let without = if pays {
                    chosen(rest - feeds, left)
                } else {
                    all
                };
                for (feed, of) in [(false, without), (true, all - without)] {
                    let odds = ways * of / chosen(it.size, hidden);
                    if odds > 0.0 {
                        classes.push(Class { odds, held, feed });
                    }
                }
            }
            // (the next hand, in order; more copies than are told apart go to the last one)
            let Some(at) =
                (0..groups.len()).find(|g| usize::from(held[*g]) < groups[*g].1.min(hidden))
            else {
                break;
            };
            held[at] += 1;
            held[..at].fill(0);
        }
        let counts = [0, 1].map(|s: usize| {
            let some = real(&against[s].drawn).next().is_some();
            if some && against[s].size > seats[s].hidden + WINDOW {
                counts[s].max(1)
            } else {
                1
            }
        });
        // the likeliest are told, the others go to the nearest one that holds no more
        classes.sort_by(|a, b| b.odds.total_cmp(&a.odds).then(a.held.cmp(&b.held)));
        let most = HANDS;
        if let Some(bare) = classes
            .iter()
            .position(|c| c.cards() == 0)
            .filter(|at| *at >= most)
        {
            classes.swap(bare, most - 1);
        }
        let told = |c: &Class| c.held.iter().all(|n| usize::from(*n) <= HELD);
        let (mut kept, mut others): (Vec<Class>, Vec<Class>) = (vec![], vec![]);
        for class in classes {
            if kept.len() < most && (told(&class) || class.cards() == 0) {
                kept.push(class);
            } else {
                others.push(class);
            }
        }
        for class in others {
            let near = |c: &Class| {
                let gaps = c.held.iter().zip(&class.held);
                let gaps = gaps.map(|(a, b)| if a > b { 100 } else { usize::from(b - a) });
                gaps.sum::<usize>() * 2 + usize::from(c.feed != class.feed)
            };
            if let Some(to) = kept.iter_mut().min_by_key(|c| near(c)) {
                to.odds += class.odds;
            }
        }
        let window = counts.map(|n| if n > 1 { WINDOW } else { 0 });
        let mine: usize = real(&against[0].drawn).map(|d| d.1).sum();
        let all: usize = real(&it.drawn).map(|d| d.1).sum();
        let mut list = vec![];
        for (class, c) in kept.iter().enumerate() {
            // (its odds given the hand; a side with no window has one column)
            let of = |s: usize| -> Vec<(f64, f32)> {
                if counts[s] == 1 {
                    return vec![(1.0, 0.0)];
                }
                let (copies, size) = if s == 0 {
                    (mine, against[0].size - seats[0].hidden)
                } else {
                    (all.saturating_sub(c.cards()), it.size - hidden)
                };
                let each = |k: usize| odds(copies.min(size), size, WINDOW, k);
                let mut out: Vec<(f64, f32)> =
                    (0..counts[s] - 1).map(|k| (each(k), k as f32)).collect();
                let last = (counts[s] - 1..=WINDOW).map(|k| (each(k), k as f64 * each(k)));
                let (p, sum) = last.fold((0.0, 0.0), |all, x| (all.0 + x.0, all.1 + x.1));
                if p > 0.0 {
                    out.push((p, (sum / p) as f32));
                }
                out
            };
            for (p, a) in of(0) {
                for (q, b) in of(1) {
                    list.push(Label {
                        class,
                        odds: p * q,
                        drawn: [a, b],
                    });
                }
            }
        }
        list.retain(|l| l.odds > 0.0);
        Self {
            groups,
            classes: kept,
            list: vec![],
            all: list,
            double: false,
            answers: against.map(|a| real(&a.drawn).fold(0, |all, d| all | d.3)),
            window,
        }
    }
    /// The first class with as many answers in hand: for its own attack, which ones is no matter.
    fn alike(&self, class: usize) -> usize {
        let cards = |c: &Class| c.cards();
        let of = cards(&self.classes[class]);
        let first = self.classes.iter().position(|c| cards(c) == of);
        first.filter(|_| !self.double).unwrap_or(class)
    }
    /// The columns of this class.
    fn of(&mut self, class: usize) {
        self.list.clear();
        let of = self.all.iter().filter(|l| l.class == class);
        self.list.extend(of.take(LABELS).copied());
    }
    fn each(&self, of: impl Fn(&Label) -> f32) -> Odds {
        let mut out = [0.0; LABELS];
        for (x, label) in out.iter_mut().zip(&self.list) {
            *x = of(label);
        }
        out
    }
}

/// A kind of threat.
#[derive(Clone, Copy)]
struct Kind {
    of: usize,
    /// The first renewal from which it is as if it had been there from the start, by the one it came on.
    still: [u8; MOST],
    worth: f64,
}

/// A chain ready to be read: the sheet of the side that attacks, by kinds.
struct Chain<'a> {
    sheet: &'a Sheet,
    labels: &'a Labels,
    /// The side that attacks.
    q: usize,
    kinds: Vec<Kind>,
    /// The kinds, the best first.
    order: Vec<usize>,
    /// By class still to draw, its kind; and how many of that class each column leaves to draw.
    classes: Vec<(usize, Odds)>,
    lands: Vec<(u8, Odds)>,
    stops: Vec<(Trade, u8, Odds)>,
    /// What is paid beside the threats on each renewal.
    owed: [u8; MOST],
    /// The mana past which one more does nothing.
    enough: u32,
    gain: f32,
}

impl<'a> Chain<'a> {
    fn new(sheet: &'a Sheet, labels: &'a Labels, q: usize, first: &mut Key) -> (Self, Vec<usize>) {
        let of = |t: usize| (&sheet.threats[t], &sheet.paces[t]);
        let same = |a: usize, b: usize| {
            let ((a, x), (b, y)) = (of(a), of(b));
            a.card == b.card
                && a.there == b.there
                && a.burn == b.burn
                && a.clears == b.clears
                && a.body == b.body
                && (!a.there || x.dealt[0] == y.dealt[0])
        };
        let mut kinds: Vec<Kind> = vec![];
        let mut units = vec![];
        let mut classes = vec![];
        for t in 0..sheet.threats.len() {
            let known = kinds.iter().position(|k: &Kind| same(k.of, t));
            let at = match known {
                Some(at) => at,
                None if kinds.len() < KINDS => {
                    let pace = &sheet.paces[t];
                    let still = std::array::from_fn(|from| {
                        let inc = |f: usize, i: usize| {
                            pace.dealt[f][i] - if i == 0 { 0.0 } else { pace.dealt[f][i - 1] }
                        };
                        let bodies = pace.bodies[from][1] == pace.bodies[0][1];
                        let differs = |i: &usize| !bodies || inc(from, *i) != inc(0, *i);
                        (from + 1..MOST)
                            .rev()
                            .find(differs)
                            .map_or(from + 1, |i| i + 1) as u8
                    });
                    let worth = sheet.threats[t].burn + pace.dealt[1][MOST / 2];
                    kinds.push(Kind {
                        of: t,
                        still,
                        worth,
                    });
                    kinds.len() - 1
                }
                None => continue,
            };
            if t >= sheet.known {
                classes.push((at, sheet.classes[t - sheet.known]));
            } else if sheet.threats[t].there {
                units.push(at as u8);
            } else if count(first.held, at) < 15 {
                first.held += 1 << (4 * at);
            }
        }
        // (what opens the way comes after the best of what goes through it)
        let most = kinds.iter().map(|k| k.worth).fold(0.0, f64::max);
        for k in kinds
            .iter_mut()
            .filter(|k| sheet.threats[k.of].clears.is_some())
        {
            k.worth = most * 0.9;
        }
        let mut order: Vec<usize> = (0..kinds.len()).collect();
        order.sort_by(|a, b| kinds[*b].worth.total_cmp(&kinds[*a].worth));
        let worth = |k: &u8| kinds[usize::from(*k)].worth;
        units.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
        units.truncate(UNITS);
        for (to, kind) in first.units.iter_mut().zip(&units) {
            *to = kind << 4;
        }
        first.units.sort_unstable();
        // the answers: those known, then those to draw, the worst first
        let mut stops: Vec<(Trade, u8, Odds)> = vec![];
        let mut groups = vec![usize::MAX; labels.groups.len()];
        for trade in &sheet.answers.known {
            let at = match stops.iter().position(|s| s.0 == *trade) {
                Some(at) => at,
                None if stops.len() < STOPS => {
                    stops.push((*trade, 0, [0.0; LABELS]));
                    stops.len() - 1
                }
                None => continue,
            };
            if first.stops >> (4 * at) & 15 < 15 {
                first.stops += 1 << (4 * at);
            }
        }
        for (trade, copies, mana, cards) in &sheet.answers.drawn {
            let it = &sheet.answers;
            let paid = (f64::from(*mana) - it.lands).max(0.0) as u8;
            let trade = Trade {
                late: paid,
                ..*trade
            };
            let left = labels.each(|l| {
                let class = &labels.classes[l.class];
                let held = labels.groups.iter().zip(&class.held);
                let held = held.filter(|((of, _), _)| q == 0 && of & cards != 0);
                *copies as f32 - held.map(|(_, n)| f32::from(*n)).sum::<f32>()
            });
            let at = match stops.iter().position(|s| s.0 == trade && s.1 == 0) {
                Some(at) => at,
                None if stops.len() < STOPS => {
                    stops.push((trade, 0, [0.0; LABELS]));
                    stops.len() - 1
                }
                None => continue,
            };
            stops[at].1 = 1;
            stops[at].2 = left;
            if q == 0 {
                for (to, (of, _)) in groups.iter_mut().zip(&labels.groups) {
                    if of & cards != 0 {
                        *to = at;
                    }
                }
            }
        }
        first.feed = sheet.answers.feeds.0.min(3);
        // (its own hidden cards that are both a threat and an answer are known by the class)
        let known = |card: u8, l: &Label| -> f32 {
            let held = labels.groups.iter().zip(&labels.classes[l.class].held);
            let held = held.filter(|((of, _), _)| q == 1 && has(*of, card));
            held.map(|(_, n)| f32::from(*n)).sum()
        };
        let classes: Vec<(usize, Odds)> = classes
            .into_iter()
            .map(|(kind, copies)| {
                let card = sheet.threats[kinds[kind].of].card;
                (kind, labels.each(|l| copies as f32 - known(card, l)))
            })
            .collect();
        if q == 1 {
            // (by group, the kind it is a threat of)
            for (to, (of, _)) in groups.iter_mut().zip(&labels.groups) {
                let kind = classes.iter().find(|(kind, _)| {
                    let t = &sheet.threats[kinds[*kind].of];
                    has(*of, t.card) && t.clears.is_none()
                });
                *to = kind.map_or(usize::MAX, |k| k.0);
            }
        }
        let room = DRAWS - STOPS - classes.len();
        let lands = sheet.lands_left.iter().take(room);
        let lands: Vec<(u8, Odds)> = lands
            .map(|(gives, copies)| (*gives, labels.each(|_| *copies as f32)))
            .collect();
        for (i, (_, missing)) in sheet.short.iter().enumerate() {
            first.short |= ((*missing).min(3) as u8) << (2 * i);
        }
        let mut owed = [0u8; MOST];
        let mut due = 0.0;
        for (i, o) in owed.iter_mut().enumerate() {
            let before = if i == 0 { 0 } else { sheet.sees[i - 1] };
            due += sheet.drain * (sheet.sees[i] - before.min(sheet.sees[i])) as f64;
            let paid = due.floor().min(sheet.lands + i as f64);
            due -= paid;
            *o = paid as u8;
        }
        let mut prices: Vec<u32> = sheet
            .threats
            .iter()
            .map(|t| u32::from(t.cost.mana))
            .collect();
        prices.extend(sheet.spent.iter().map(|s| u32::from(s.0)));
        prices.extend(sheet.ways.iter().map(|w| w.mana as u32));
        prices.sort_unstable_by(|a, b| b.cmp(a));
        let taxes: u32 = stops
            .iter()
            .map(|s| u32::from(s.0.unless.unwrap_or(0)))
            .sum();
        let turn = sheet.each_turn.iter().chain(&sheet.rent).max().copied();
        let enough = prices.iter().take(2).sum::<u32>() + taxes + u32::from(turn.unwrap_or(0)) + 2;
        let size = sheet.size.max(1) as f32;
        let gain = classes.iter().map(|(kind, copies)| {
            let pace = &sheet.paces[kinds[*kind].of];
            let rate = pace.dealt[1][4] - pace.dealt[1][3];
            copies[0] / size * (rate + sheet.threats[kinds[*kind].of].burn / 4.0) as f32
        });
        let gain = gain.sum();
        let chain = Self {
            sheet,
            labels,
            q,
            kinds,
            order,
            classes,
            lands,
            stops,
            owed,
            enough,
            gain,
        };
        (chain, groups)
    }

    fn threat(&self, kind: usize) -> (&Threat, &Pace) {
        let of = self.kinds[kind].of;
        (&self.sheet.threats[of], &self.sheet.paces[of])
    }
    /// What a creature takes on renewal `i`.
    fn hit(&self, unit: u8, i: usize) -> f64 {
        let pace = self.threat(usize::from(unit >> 4)).1;
        let dealt = &pace.dealt[usize::from(unit & 15)];
        dealt[i] - if i == 0 { 0.0 } else { dealt[i - 1] }
    }
    fn body(&self, unit: u8, i: usize) -> Body {
        let pace = self.threat(usize::from(unit >> 4)).1;
        let from = usize::from(unit & 15);
        pace.bodies[from][usize::from(i > from)]
    }
    /// What it may still take from renewal `i` on: what tells the best one.
    fn left(&self, unit: u8, i: usize) -> f64 {
        let pace = self.threat(usize::from(unit >> 4)).1;
        let dealt = &pace.dealt[usize::from(unit & 15)];
        dealt[(i + 4).min(MOST - 1)] - if i == 0 { 0.0 } else { dealt[i - 1] }
    }
    /// The mana of renewal `i` when so many lands of the hand are played.
    fn mana(&self, i: usize, played: usize) -> i32 {
        let sheet = self.sheet;
        let held: u32 = (sheet.held_lands.iter().take(played))
            .map(|m| u32::from(*m))
            .sum();
        let drops = held as f64 + played.saturating_sub(sheet.held_lands.len()) as f64;
        let there = match sheet.now {
            Some(ready) if i == 0 => ready,
            _ => sheet.lands,
        };
        (there + drops) as i32 - i32::from(self.owed[i]) - i32::from(sheet.each_turn[i])
    }

    /// One answer of these that can be used on renewal `i`: what it is, taken from those held with what pays for it.
    fn uses(&self, key: &mut Key, i: usize, of: impl Fn(&Trade) -> bool) -> Option<Trade> {
        for (at, (trade, ..)) in self.stops.iter().enumerate() {
            if key.stops >> (4 * at) & 15 == 0 || usize::from(trade.late) > i || !of(trade) {
                continue;
            }
            if trade.pitch && usize::from(trade.dear) > i {
                if key.feed > 0 {
                    key.feed -= 1;
                } else {
                    // (another answer that can pay for it, itself or another copy)
                    let other = self.stops.iter().enumerate().position(|(b, (t, ..))| {
                        t.feeds && key.stops >> (4 * b) & 15 > u32::from(b == at)
                    });
                    let Some(other) = other else { continue };
                    key.stops -= 1 << (4 * other);
                }
            }
            key.stops -= 1 << (4 * at);
            return Some(*trade);
        }
        None
    }

    /// This side holds a better one that comes soon and that this answer takes: it is kept for that one.
    fn better(&self, key: &Key, i: usize, worth: f64, by: &Trade) -> bool {
        let sheet = self.sheet;
        let mana = self.mana((i + 1).min(MOST - 1), usize::from(key.played) + 1);
        let yard = sheet.yard as i32 + i32::from(key.yard) - 128;
        self.kinds.iter().enumerate().any(|(kind, known)| {
            let t = &sheet.threats[known.of];
            let body = t.body.unwrap_or_default();
            let apart = by.board && (t.body.is_none() || body.apart || body.toughness > by.upto);
            count(key.held, kind) > 0
                && known.worth > 1.25 * worth
                && !apart
                && !has(by.misses, t.card)
                && i32::from(t.cost.mana) <= mana
                && i32::from(t.cost.helpers) <= yard + 4
        })
    }

    /// The renewal `i` of this side, its draw behind it: lands, casts, the answers to them, the attack.
    fn play(&self, key: &mut Key, i: usize) {
        let sheet = self.sheet;
        let answers = key.stops != 0;
        if answers {
            while self.uses(key, i, |t| t.land).is_some() {
                key.gone = (key.gone + 1).min(9);
            }
            loop {
                let best = (0..self.kinds.len()).filter(|k| count(key.held, *k) > 0);
                let best =
                    best.max_by(|a, b| self.kinds[*a].worth.total_cmp(&self.kinds[*b].worth));
                let Some(best) = best else { break };
                if self.uses(key, i, |t| t.held).is_none() {
                    break;
                }
                key.held -= 1 << (4 * best);
            }
        }
        let new = if i == 0 { sheet.drops } else { 1 };
        let most = (sheet.drops + i).saturating_sub(sheet.apart_lands);
        let holds = sheet.held_lands.len() + usize::from(key.drawn);
        key.played = (usize::from(key.played) + new).min(holds).min(most) as u8;
        let mut left = self.mana(i, usize::from(key.played)) - i32::from(key.gone);
        for (at, (price, from)) in sheet.spent.iter().enumerate().take(8) {
            let due = key.paid >> at & 1 == 0 && *price > 0 && *from <= i;
            if due && left >= i32::from(*price) {
                left -= i32::from(*price);
                key.paid |= 1 << at;
            }
        }
        let tax = |key: &Key| -> i32 {
            let of = self.stops.iter().enumerate();
            let of = of.filter(|(_, (t, ..))| t.unless.is_some() && usize::from(t.late) <= i);
            let of = of.map(|(at, (t, ..))| {
                (key.stops >> (4 * at) & 15) as i32 * i32::from(t.unless.unwrap_or(0))
            });
            of.sum()
        };
        for helped in [false, true] {
            for kind in self.order.iter().copied() {
                let t = &sheet.threats[self.kinds[kind].of];
                if (t.cost.helpers > 0) != helped {
                    continue;
                }
                while count(key.held, kind) > 0 {
                    if (0..3).any(|c| t.wants >> c & 1 == 1 && key.short >> (2 * c) & 3 > 0) {
                        break;
                    }
                    let more = if answers && t.cost.mana > 0 {
                        tax(key)
                    } else {
                        0
                    };
                    if left < i32::from(t.cost.mana) + more {
                        break;
                    }
                    let bodies = key.units.iter().filter(|u| **u != NONE).count();
                    let mut exiled = 0;
                    if helped {
                        let convokes = t.cost.creatures > 0;
                        let yard = sheet.yard + (sheet.fills * sheet.seen(i) as f64).floor();
                        let yard = yard as i32 + i32::from(key.yard) - 128;
                        let paid = if convokes {
                            bodies.min(t.cost.helpers.into())
                        } else {
                            0
                        };
                        exiled = i32::from(t.cost.helpers) - paid as i32;
                        if bodies < usize::from(t.cost.creatures) || exiled > yard {
                            break;
                        }
                    }
                    let wall = |key: &Key| {
                        let (upto, misses) = t.clears?;
                        let walls = self.stops.iter().enumerate().filter(|(at, (s, ..))| {
                            key.stops >> (4 * at) & 15 > 0
                                && s.wall
                                    .is_some_and(|(b, c)| b.toughness <= upto && !has(misses, c))
                        });
                        let size = |s: &Trade| s.wall.map_or(0.0, |(b, _)| b.power + b.toughness);
                        walls
                            .max_by(|a, b| size(&a.1.0).total_cmp(&size(&b.1.0)))
                            .map(|w| w.0)
                    };
                    if t.clears.is_some() && wall(key).is_none() {
                        break;
                    }
                    left -= i32::from(t.cost.mana) + more;
                    key.held -= 1 << (4 * kind);
                    key.yard = (i32::from(key.yard) - exiled).clamp(0, 255) as u8;
                    if more > 0 {
                        for (at, (s, ..)) in self.stops.iter().enumerate() {
                            if s.unless.is_some() && usize::from(s.late) <= i {
                                key.stops &= !(15 << (4 * at));
                            }
                        }
                    }
                    let after = *key;
                    let stopped = answers
                        && self
                            .uses(key, i, |s| {
                                s.stack
                                    && s.unless.is_none()
                                    && !has(s.misses, t.card)
                                    && !self.better(&after, i, self.kinds[kind].worth, s)
                            })
                            .is_some();
                    if stopped {
                        continue;
                    }
                    if let Some(at) = wall(key) {
                        key.stops -= 1 << (4 * at);
                    }
                    key.taken += (4.0 * t.burn).round() as u16;
                    if t.body.is_some() {
                        self.enters(key, (kind as u8) << 4 | i as u8, i);
                    }
                    if !sheet.locked && t.mills > 0 && sheet.fed() {
                        key.yard = key.yard.saturating_add(t.mills);
                    }
                }
            }
        }
        if answers {
            self.removes(key, i);
        }
        // what they cost to keep
        let rents = self.stops.iter().enumerate();
        let rents = rents.filter(|(at, (t, ..))| {
            t.rent > 0 && key.stops >> (4 * at) & 15 > 0 && usize::from(t.late) <= i
        });
        let rent = rents.map(|(_, (t, ..))| t.rent).max().unwrap_or(0);
        let rent = i32::from(rent) + i32::from(sheet.rent[i]);
        if rent > 0 && (i > 0 || sheet.now.is_none()) {
            for u in &mut key.units {
                if *u == NONE || usize::from(*u & 15) == i && !self.threat((*u >> 4).into()).0.there
                {
                    continue;
                }
                if left < rent {
                    *u = NONE;
                } else {
                    left -= rent;
                }
            }
            key.units.sort_unstable();
        }
        self.attacks(key, i);
        // (what makes no difference from now on is told no more)
        for u in &mut key.units {
            if *u != NONE {
                let still = self.kinds[usize::from(*u >> 4)].still[usize::from(*u & 15)];
                if usize::from(still) <= i + 1 {
                    *u &= 0xf0;
                }
            }
        }
        key.units.sort_unstable();
        key.drawn = key
            .drawn
            .min(key.played.saturating_sub(sheet.held_lands.len() as u8) + 15 - i as u8);
    }

    fn enters(&self, key: &mut Key, unit: u8, i: usize) {
        if key.units[UNITS - 1] == NONE {
            key.units[UNITS - 1] = unit;
        } else {
            let least = (0..UNITS).min_by(|a, b| {
                self.left(key.units[*a], i)
                    .total_cmp(&self.left(key.units[*b], i))
            });
            if let Some(at) = least.filter(|at| self.left(key.units[*at], i) < self.left(unit, i)) {
                key.units[at] = unit;
            }
        }
        key.units.sort_unstable();
    }

    /// What takes creatures takes them at once, the best first.
    fn removes(&self, key: &mut Key, i: usize) {
        loop {
            let mut units: Vec<usize> = (0..UNITS).filter(|u| key.units[*u] != NONE).collect();
            units.sort_by(|a, b| {
                self.left(key.units[*b], i)
                    .total_cmp(&self.left(key.units[*a], i))
            });
            let mut done = true;
            for at in units {
                let unit = key.units[at];
                let body = self.body(unit, i);
                let card = self.threat(usize::from(unit >> 4)).0.card;
                if body.apart || self.left(unit, i) <= 0.0 {
                    continue;
                }
                let after = *key;
                let worth = self.kinds[usize::from(unit >> 4)].worth;
                let by = self.uses(key, i, |t| {
                    t.board
                        && body.toughness <= t.upto
                        && !has(t.misses, card)
                        && !self.better(&after, i, worth, t)
                });
                let Some(by) = by else { continue };
                key.units[at] = NONE;
                if by.back {
                    let kind = usize::from(unit >> 4);
                    // (one that was there has the same card in hand, when that is a kind of its own)
                    let of = (0..self.kinds.len()).find(|k| {
                        let t = self.threat(*k).0;
                        !t.there && t.card == card && t.card != NOBODY
                    });
                    let back = if self.threat(kind).0.there {
                        of
                    } else {
                        Some(kind)
                    };
                    if let Some(k) = back.filter(|k| count(key.held, *k) < 15) {
                        key.held += 1 << (4 * k);
                    }
                }
                key.units.sort_unstable();
                done = false;
                break;
            }
            if done {
                break;
            }
        }
        for (at, (trade, ..)) in self.stops.iter().enumerate() {
            if trade.sweep == 0 || key.stops >> (4 * at) & 15 == 0 || usize::from(trade.late) > i {
                continue;
            }
            let hit =
                |u: u8| u != NONE && has(trade.sweep, self.threat(usize::from(u >> 4)).0.card);
            if key.units.iter().any(|u| hit(*u) && self.left(*u, i) > 0.0) {
                key.stops -= 1 << (4 * at);
                for u in &mut key.units {
                    *u = if hit(*u) { NONE } else { *u };
                }
                key.units.sort_unstable();
            }
        }
    }

    fn attacks(&self, key: &mut Key, i: usize) {
        let mut hits = [(0.0f64, NONE); UNITS];
        for (hit, unit) in hits.iter_mut().zip(&key.units).filter(|(_, u)| **u != NONE) {
            *hit = (self.hit(*unit, i), *unit);
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (at, (trade, ..)) in self.stops.iter().enumerate() {
            let n = key.stops >> (4 * at) & 15;
            if n == 0 || usize::from(trade.late) > i || i >= usize::from(trade.until) {
                continue;
            }
            for _ in 0..n {
                if trade.pin {
                    let hit = hits.iter_mut().find(|(d, u)| {
                        *d > 0.0
                            && !self.body(*u, i).apart
                            && !has(trade.misses, self.threat(usize::from(*u >> 4)).0.card)
                    });
                    if let Some(hit) = hit {
                        hit.0 = 0.0;
                    }
                } else if let Some((wall, _)) = trade.wall {
                    let hit = hits.iter_mut().find(|(d, u)| {
                        *d > 0.0 && {
                            let body = self.body(*u, i);
                            !(body.apart || body.flies && !(wall.flies || wall.reaches))
                        }
                    });
                    let Some(hit) = hit else { break };
                    let body = self.body(hit.1, i);
                    let stops = wall.toughness > body.power || wall.power >= body.toughness;
                    let waits = usize::from(trade.until) < MOST;
                    match (trade.once, stops) {
                        // (it is not attacked into, turn after turn)
                        (false, true) => hit.0 = 0.0,
                        // (it has to be there to attack itself)
                        (true, false) => {}
                        (false, false) if waits => {}
                        // (one attack, and no more)
                        _ => {
                            hit.0 = 0.0;
                            key.stops -= 1 << (4 * at);
                        }
                    }
                }
            }
        }
        let all: f64 = hits.iter().map(|h| h.0).sum();
        key.taken = key.taken.saturating_add((4.0 * all).round() as u16);
    }

    /// The renewal this situation would win on if nothing but the expected came, `i` the next one to play.
    fn soon(&self, key: &Key, i: usize) -> f32 {
        let life = (4.0 * self.sheet.life) as f32 / 4.0;
        let mut left = life - f32::from(key.taken) / 4.0;
        let mut rates = [(0.0f32, 0.0f32); 24];
        let mut n = 0;
        let next = (i + 1).min(MOST - 1);
        for u in key.units.iter().filter(|u| **u != NONE) {
            rates[n] = (self.hit(*u, next) as f32, 0.0);
            n += 1;
        }
        let mana = self.mana(i, usize::from(key.played) + 1) - i32::from(key.gone);
        let mana = mana.max(1) as f32;
        let mut cost = 0.0;
        for kind in self.order.iter().copied() {
            let known = &self.kinds[kind];
            for _ in 0..count(key.held, kind) {
                let t = &self.sheet.threats[known.of];
                cost += f32::from(t.cost.mana);
                let dealt = &self.sheet.paces[known.of].dealt[1];
                let rate = (dealt[4] - dealt[3]) as f32;
                let short = (0..3).any(|c| t.wants >> c & 1 == 1 && key.short >> (2 * c) & 3 > 0);
                left -= t.burn as f32 * if short { 0.5 } else { 1.0 };
                if n < rates.len() {
                    rates[n] = (rate, (cost / mana).ceil() + if short { 3.0 } else { 0.0 });
                    n += 1;
                }
            }
        }
        // (each answer held deals with the best one)
        let mut stops = 0;
        for (at, (t, ..)) in self.stops.iter().enumerate() {
            let one = t.board || t.stack && t.unless.is_none() || t.pin || t.sweep != 0;
            stops += if one { key.stops >> (4 * at) & 15 } else { 0 };
        }
        let rates = &mut rates[..n];
        for _ in 0..stops.min(n as u32) {
            let best = (0..n).max_by(|a, b| rates[*a].0.total_cmp(&rates[*b].0));
            rates[best.unwrap_or(0)].0 = 0.0;
        }
        let small = 0.01 * f32::from(key.played) + 0.02 * f32::from(key.drawn);
        let mut new = [0.0f32; 20];
        for (rate, from) in rates.iter() {
            new[(from.ceil() as usize).min(19)] += rate;
        }
        let gain = self.gain * if stops > n as u32 { 0.5 } else { 1.0 };
        let mut step = 0.0;
        for (t, new) in new.iter().enumerate() {
            step += new + if t > 0 { gain } else { 0.0 };
            if step >= left {
                return (i + t) as f32 + (left / step.max(1e-3)).max(0.0) - small;
            }
            left -= step;
        }
        (i + 20) as f32 + 0.05 * left - small
    }

    /// The odds of each column over the situations of `now` after one draw of this side. `at`: a hidden card, else how many draws
    /// were made since.
    fn draws(&self, work: &mut Work, hidden: Option<usize>, at: usize, i: usize, before: usize) {
        let labels = self.labels;
        let sheet = self.sheet;
        let q = self.q;
        let inside: usize = labels.groups.iter().map(|g| g.1).sum();
        let left = sheet.size.saturating_sub(before).max(1) as f32;
        // (by column, how much likelier a card is one that is no answer)
        let factor = labels.each(|l| {
            let class = &labels.classes[l.class];
            match hidden {
                Some(slot) if q == 1 => {
                    let open = slot < sheet.hidden - class.cards().min(sheet.hidden);
                    let among = (sheet.size - inside) as f32 / sheet.size as f32;
                    if open { 1.0 / among } else { 0.0 }
                }
                None if at < labels.window[q] => {
                    let size = (sheet.size - sheet.hidden) as f32;
                    let answers = copies_of(&sheet.pool, labels.answers[q]) as f32;
                    let answers = answers - if q == 1 { class.cards() as f32 } else { 0.0 };
                    let share = l.drawn[q] / labels.window[q] as f32;
                    (1.0 - share) / (1.0 - answers / size).max(1e-6)
                }
                _ => 1.0,
            }
        });
        // (a class that is an answer too: by the class of the hand when hidden, else as often as the answers)
        let as_answer = |kind: usize| -> bool { has(labels.answers[q], self.threat(kind).0.card) };
        work.clear();
        let now = std::mem::take(&mut work.now);
        for s in &now {
            let mut rest = s.odds;
            let taken: f32 = s.seen[..THEIRS].iter().sum();
            let room = taken < sheet.takes[i] as f32 - 0.5;
            let base = sheet.held_lands.len() as u32 + u32::from(s.key.drawn);
            let rich = sheet.lands as u32 + base >= self.enough && s.key.short == 0
                || usize::from(s.key.drawn) + sheet.held_lands.len()
                    >= usize::from(s.key.played) + MOST - i;
            let lands = self.classes.len();
            for (class, copies) in (self.classes.iter().map(|c| &c.1))
                .chain(self.lands.iter().map(|l| &l.1))
                .enumerate()
            {
                if !room {
                    break;
                }
                let mut key = s.key;
                let mut full = false;
                let mut flat = false;
                if class < lands {
                    let kind = self.classes[class].0;
                    if count(key.held, kind) >= 4 {
                        full = true;
                    } else {
                        key.held += 1 << (4 * kind);
                    }
                    flat = as_answer(kind);
                } else {
                    if rich {
                        full = true;
                    } else {
                        key.drawn += 1;
                    }
                    for c in 0..3 {
                        let missing = key.short >> (2 * c) & 3;
                        if self.lands[class - lands].0 >> c & 1 == 1 && missing > 0 {
                            key.short -= 1 << (2 * c);
                        }
                    }
                }
                if full {
                    continue;
                }
                let seen = s.seen[class];
                let mut odds = [0.0; LABELS];
                for x in 0..LABELS {
                    let times = if !flat {
                        factor[x]
                    } else if hidden.is_some() && q == 1 {
                        0.0
                    } else {
                        1.0
                    };
                    let p = ((copies[x] - seen).max(0.0) / left * times).min(1.0);
                    odds[x] = (s.odds[x] * p).min(rest[x]);
                    rest[x] -= odds[x];
                }
                work.push(&key, &odds, &s.seen, Some(class));
            }
            work.push(&s.key, &rest, &s.seen, None);
        }
        work.now = now;
    }

    /// The same after one draw of the other side: an answer, a card that pays for one, or nothing here.
    fn answered(&self, work: &mut Work, hidden: Option<usize>, at: usize) {
        let labels = self.labels;
        let it = &self.sheet.answers;
        let d = 1 - self.q;
        let inside: usize = if d == 1 {
            labels.groups.iter().map(|g| g.1).sum()
        } else {
            0
        };
        let grouped = labels.groups.iter().fold(0, |all, g| all | g.0);
        let size = it.size.max(1);
        let base = labels.each(|l| match hidden {
            Some(slot) if d == 1 => {
                let open = slot < it.hidden - labels.classes[l.class].cards().min(it.hidden);
                let among = size.saturating_sub(inside + slot).max(1) as f32;
                if open { 1.0 / among } else { 0.0 }
            }
            Some(slot) => 1.0 / size.saturating_sub(slot).max(1) as f32,
            None => 1.0 / size.saturating_sub(it.hidden + at).max(1) as f32,
        });
        let answers = labels.each(|l| {
            let held = if d == 1 {
                labels.classes[l.class].cards() as f32
            } else {
                0.0
            };
            real(&it.drawn).map(|d| d.1 as f32).sum::<f32>() - held
        });
        let counted = hidden.is_none() && at < labels.window[d];
        let pitches = self.stops.iter().any(|s| s.0.pitch);
        let feeds = labels.each(|l| {
            // (a class that holds one has it from the start)
            let held = f32::from(u8::from(d == 1 && labels.classes[l.class].feed));
            it.feeds.1 as f32 - held
        });
        work.clear();
        let now = std::mem::take(&mut work.now);
        for s in &now {
            let mut rest = s.odds;
            let asked = f32::from(s.key.asked);
            let factor = if counted {
                let left = (labels.window[d] - at) as f32;
                let mut out = [0.0; LABELS];
                for x in 0..labels.list.len() {
                    let among = ((answers[x] - asked).max(0.0) * base[x]).max(1e-6);
                    out[x] = ((labels.list[x].drawn[d] - asked) / left).clamp(0.0, 1.0) / among;
                }
                out
            } else {
                [1.0; LABELS]
            };
            for (stop, (trade, fresh, copies)) in self.stops.iter().enumerate() {
                if *fresh == 0 {
                    continue;
                }
                let answer = trade.wall.is_none();
                // (those the hand is told by are not among its other cards)
                if hidden.is_some() && d == 1 && answer {
                    let cards = it.drawn.iter().filter(|x| {
                        Trade {
                            late: trade.late,
                            ..x.0
                        } == *trade
                    });
                    if cards.fold(0, |all, x| all | x.3) & grouped != 0 {
                        continue;
                    }
                }
                let mut key = s.key;
                if key.stops >> (4 * stop) & 15 < 6 {
                    key.stops += 1 << (4 * stop);
                }
                key.asked = (key.asked + u8::from(answer && counted)).min(15);
                let seen = s.seen[THEIRS + stop];
                let mut odds = [0.0; LABELS];
                for x in 0..LABELS {
                    let times = if answer { factor[x] } else { 1.0 };
                    let p = ((copies[x] - seen).max(0.0) * base[x] * times).min(1.0);
                    odds[x] = (s.odds[x] * p).min(rest[x]);
                    rest[x] -= odds[x];
                }
                work.push(&key, &odds, &s.seen, Some(THEIRS + stop));
            }
            if pitches && it.feeds.1 > 0 && s.key.feed < 2 {
                let mut key = s.key;
                key.feed += 1;
                let mut odds = [0.0; LABELS];
                // (the class of the hand already says whether one is there)
                let told = hidden.is_some() && d == 1;
                for x in 0..LABELS {
                    let p = if told {
                        0.0
                    } else {
                        (feeds[x].max(0.0) * base[x]).min(1.0)
                    };
                    odds[x] = (s.odds[x] * p).min(rest[x]);
                    rest[x] -= odds[x];
                }
                work.push(&key, &odds, &s.seen, None);
            }
            work.push(&s.key, &rest, &s.seen, None);
        }
        work.now = now;
    }

    /// By column, the odds that the life is gone on each renewal.
    fn read(&self, first: Key, groups: &[usize], most: usize, work: &mut Work) -> Vec<Odds> {
        let labels = self.labels;
        let sheet = self.sheet;
        let it = &sheet.answers;
        let mut out = vec![[0.0; LABELS]; MOST];
        work.chains += 1;
        if sheet.threats.is_empty() {
            return out;
        }
        work.clear();
        for (x, label) in labels.list.iter().enumerate() {
            let mut key = first;
            let class = &labels.classes[label.class];
            for (n, to) in class
                .held
                .iter()
                .zip(groups)
                .filter(|(_, to)| **to != usize::MAX)
            {
                if self.q == 0 {
                    key.stops += u32::from(*n) << (4 * to);
                } else {
                    key.held += u64::from(*n) << (4 * to);
                }
            }
            key.feed += u8::from(self.q == 0 && class.feed);
            let mut odds = [0.0; LABELS];
            odds[x] = label.odds as f32;
            work.push(&key, &odds, &[0.0; DRAWS], None);
        }
        work.turn(most, |k| self.soon(k, 0));
        let batch = |i: usize| {
            if i == 0 {
                sheet.sees[0]
            } else {
                sheet.sees[i] - sheet.sees[i - 1].min(sheet.sees[i])
            }
        };
        let hidden = sheet.hidden.min(sheet.sees[0]);
        if !self.classes.is_empty() || !self.lands.is_empty() {
            for slot in 0..hidden {
                self.draws(work, Some(slot), 0, 0, slot);
                work.turn(most, |k| self.soon(k, 0));
            }
        }
        let grouped = labels.groups.iter().fold(0, |all, g| all | g.0);
        let others = it.drawn.iter().any(|d| self.q == 1 || d.3 & grouped == 0);
        let news = self.stops.iter().any(|s| s.1 > 0);
        if others && news {
            for slot in 0..it.hidden.min(it.size) {
                self.answered(work, Some(slot), 0);
                work.turn(most, |k| self.soon(k, 0));
            }
        }
        let life = (4.0 * sheet.life - 1e-6).ceil().max(0.0) as u16;
        let (mut seen, mut drawn) = (hidden, 0);
        for i in 0..MOST {
            let more = if i == 0 { batch(0) - hidden } else { batch(i) };
            for _ in 0..more {
                self.draws(work, None, seen - hidden, i, seen);
                work.turn(most, |k| self.soon(k, i));
                seen += 1;
            }
            let more = if i == 0 { it.early } else { 1 };
            for _ in 0..if news { more } else { 0 } {
                if it.hidden + drawn < it.size {
                    self.answered(work, None, drawn);
                    work.turn(most, |k| self.soon(k, i));
                }
                drawn += 1;
            }
            work.clear();
            let now = std::mem::take(&mut work.now);
            let mut alive = 0.0;
            for s in &now {
                let mut key = s.key;
                self.play(&mut key, i);
                if key.taken >= life {
                    for (a, b) in out[i].iter_mut().zip(&s.odds) {
                        *a += b;
                    }
                } else {
                    alive += s.mass;
                    work.push(&key, &s.odds, &s.seen, None);
                }
            }
            work.now = now;
            if alive < if most > FEW { 1e-3 } else { 1e-2 } {
                break;
            }
            work.turn(most, |k| self.soon(k, i + 1));
        }
        out
    }

    /// By renewal and column, the chance that one of the lines is there by then.
    fn lines(&self, first: &Key, groups: &[usize]) -> Vec<Odds> {
        let sheet = self.sheet;
        let labels = self.labels;
        let mut out = vec![[0.0; LABELS]; MOST];
        if sheet.ways.is_empty() {
            return out;
        }
        let it = &sheet.answers;
        let slows = |t: &Trade| t.stack && t.unless.is_none() || t.held;
        // (a piece can be stopped by those already there, and by those drawn since)
        let there = |label: &Label, n: usize| -> (usize, u8) {
            let class = &labels.classes[label.class];
            let (mut stops, mut tax) = (0, 0u8);
            for (at, (t, ..)) in self.stops.iter().enumerate() {
                let groups = groups
                    .iter()
                    .zip(&class.held)
                    .filter(|(g, _)| self.q == 0 && **g == at);
                let held = groups.map(|(_, n)| usize::from(*n)).sum::<usize>()
                    + (first.stops >> (4 * at) & 15) as usize;
                let pays = !t.pitch || usize::from(t.dear) <= n || class.feed || first.feed > 0;
                if held == 0 || usize::from(t.late) > n || !pays {
                    continue;
                }
                stops += if slows(t) { held } else { 0 };
                tax += t.unless.unwrap_or(0) * held.min(3) as u8;
            }
            (stops, tax)
        };
        let copies: f64 = self
            .stops
            .iter()
            .filter(|s| s.1 > 0 && slows(&s.0))
            .map(|s| f64::from(s.2[0]))
            .sum();
        let blind = if self.q == 1 { it.hidden } else { 0 };
        let bare = sheet.mana(&[]);
        let dear = sheet.ways.iter().map(|w| w.mana).fold(0.0, f64::max);
        let spent: u8 = sheet.spent.iter().map(|(p, _)| *p).sum();
        let plenty = sheet.land_copies == 0 || bare[0] >= dear + f64::from(spent) + 2.0;
        let mut last = [0.0f32; LABELS];
        for n in 0..MOST {
            let seen = sheet.seen(n);
            let size = it.size - (it.hidden - blind).min(it.size);
            let drawn = (blind + n + it.early).min(size);
            let more: [f64; 3] =
                std::array::from_fn(|k| odds((copies as usize).min(size), size, drawn, k));
            let mut told: Vec<((usize, u8), f64)> = vec![];
            for (x, label) in labels.list.iter().enumerate() {
                let (stops, tax) = there(label, n);
                let mut all = 0.0;
                for (k, p) in more.iter().enumerate() {
                    let p = if k == 2 { 1.0 - more[0] - more[1] } else { *p };
                    if p < RARE {
                        continue;
                    }
                    let of = (stops + k, tax);
                    let known = told.iter().find(|t| t.0 == of).map(|t| t.1);
                    let value = known.unwrap_or_else(|| {
                        let value = if plenty {
                            self.line(n, &bare, of, sheet.size, seen)
                        } else {
                            let mut sum = 0.0;
                            for lands in 0..=sheet.land_copies.min(seen) {
                                let p = odds(sheet.land_copies, sheet.size, seen, lands);
                                if p < 10.0 * RARE {
                                    continue;
                                }
                                let from: Vec<usize> =
                                    (1..=lands).map(|k| sheet.comes(k, lands, seen)).collect();
                                let size = sheet.size - sheet.land_copies;
                                sum += p * self.line(n, &sheet.mana(&from), of, size, seen - lands);
                            }
                            sum
                        };
                        told.push((of, value));
                        value
                    });
                    all += p * value;
                }
                last[x] = last[x].max(all as f32);
            }
            out[n] = last;
        }
        out
    }
    fn line(
        &self,
        n: usize,
        mana: &[f64; MOST],
        (stops, tax): (usize, u8),
        size: usize,
        seen: usize,
    ) -> f64 {
        let sheet = self.sheet;
        let left = sheet.left(mana, &[0; MOST]);
        let most = left[..=n].iter().max().copied().unwrap_or(0);
        let mana = f64::from(most) - f64::from(tax);
        if stops == 0 {
            return sheet.pieced(n, mana, seen, size);
        }
        let ready = sheet.ways.iter().filter(|w| w.mana <= mana && w.late <= n);
        ready
            .map(|w| sheet.again(w, stops, seen, size))
            .fold(0.0, f64::max)
    }
}

impl Sheet {
    /// A threat is paid for with the graveyard.
    fn fed(&self) -> bool {
        self.threats.iter().any(|t| t.cost.helpers > 0)
    }
}

const START: Key = Key {
    held: 0,
    stops: 0,
    feed: 0,
    units: [NONE; UNITS],
    taken: 0,
    drawn: 0,
    played: 0,
    short: 0,
    paid: 0,
    gone: 0,
    yard: 128,
    asked: 0,
};

/// By column of a class, the chance to win on each renewal given nobody has.
type Hazards = Vec<(f64, [f64; MOST])>;

/// One entry of the row: what the other side holds, how likely, and who arrives first then.
#[derive(Clone, Debug)]
pub struct Entry {
    pub odds: f64,
    /// Of each of `Row::groups`, how many it holds; and whether it holds another card that pays for one that takes one.
    pub held: Vec<u8>,
    pub feed: bool,
    pub found: Arrival,
    pub plan: String,
}
impl Entry {
    /// My chance to win; a race nobody is seen to win is worth one half.
    pub fn value(&self) -> f64 {
        self.found.value().unwrap_or(0.5)
    }
}

/// The race by what the other side may hold.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// Cards of the other side that are the same answer here, by rank under 64.
    pub groups: Vec<u64>,
    pub entries: Vec<Entry>,
    pub plan: String,
    /// By side, the chance to have arrived by each renewal, over all entries.
    pub arrives: [Vec<f64>; 2],
    /// The chains read, the draws followed, the most situations at once.
    pub work: [usize; 3],
    pub note: String,
}
impl Row {
    /// The value of the hand nobody named: the weighted sum of the row. None: next to nothing was read.
    pub fn value(&self) -> Option<f64> {
        let read = |e: &Entry| e.odds * (e.found.mine + e.found.theirs);
        let read: f64 = self.entries.iter().map(read).sum();
        (read > 0.05).then(|| self.entries.iter().map(|e| e.odds * e.value()).sum())
    }
}

/// What was read of a side: for which of them, its plans, the situations kept, the world and the class.
type Asked = (usize, [Plan; 2], usize, bool, usize);

struct Field<'a> {
    race: Match<'a>,
    /// My side as the other sees it.
    blind: Match<'a>,
    labels: Labels,
    known: Vec<(Asked, Hazards)>,
    sheets: Vec<((usize, [Plan; 2], bool), Sheet)>,
}

impl Field<'_> {
    fn hazards(&mut self, work: &mut Work, asked: Asked) -> usize {
        let (q, mut of, most, blind, class) = asked;
        of[1 - q].digs = true;
        let class = if q == 1 {
            self.labels.alike(class)
        } else {
            class
        };
        let asked = (q, of, most, blind, class);
        if let Some(at) = self.known.iter().position(|(k, _)| *k == asked) {
            return at;
        }
        let at = match self.sheets.iter().position(|(k, _)| *k == (q, of, blind)) {
            Some(at) => at,
            None => {
                let race = if blind { &self.blind } else { &self.race };
                self.sheets.push(((q, of, blind), race.sheet(q, of)));
                self.sheets.len() - 1
            }
        };
        self.labels.of(class);
        let mut first = START;
        let (chain, groups) = Chain::new(&self.sheets[at].1, &self.labels, q, &mut first);
        let attack = chain.read(first, &groups, most, work);
        let lines = chain.lines(&first, &groups);
        if class == 0 && most > FEW {
            use std::fmt::Write;
            let show = |of: &[Odds]| -> Vec<i32> {
                of.iter()
                    .take(9)
                    .map(|o| (100.0 * o.iter().sum::<f32>()) as i32)
                    .collect()
            };
            let _ = writeln!(
                work.note,
                "TRACE q{q} {:?} first {first:?}\n attack {:?} lines {:?} owed {:?} sees {:?} life {} lands {} now {:?} held_lands {:?} yard {} fills {}",
                of[q],
                show(&attack),
                show(&lines),
                chain.owed,
                chain.sheet.sees,
                chain.sheet.life,
                chain.sheet.lands,
                chain.sheet.now,
                chain.sheet.held_lands,
                chain.sheet.yard,
                chain.sheet.fills
            );
            for (i, k) in chain.kinds.iter().enumerate() {
                let (t, p) = chain.threat(i);
                let left = chain.classes.iter().find(|c| c.0 == i).map(|c| c.1[0]);
                let _ = writeln!(
                    work.note,
                    "  kind {i} worth {:.1} left {left:?} {t:?} dealt0 {:?} dealt1 {:?}",
                    k.worth,
                    &p.dealt[0][..6],
                    &p.dealt[1][..6]
                );
            }
            for stop in &chain.stops {
                let _ = writeln!(work.note, "  stop {stop:?}");
            }
        }
        let mut out = vec![];
        for (x, label) in self.labels.list.iter().enumerate() {
            let mut hazard = [0.0; MOST];
            let (mut sum, mut before) = (0.0, 0.0f64);
            for (n, h) in hazard.iter_mut().enumerate() {
                sum += f64::from(attack[n][x]) / label.odds;
                let line = f64::from(lines[n][x]).clamp(0.0, 1.0);
                let now = 1.0 - (1.0 - f64::min(sum, 1.0)) * (1.0 - line);
                if 1.0 - before < 1e-4 {
                    *h = 1.0;
                    break;
                }
                *h = ((now - before) / (1.0 - before)).clamp(0.0, 1.0);
                before = before.max(now);
            }
            out.push((label.odds, hazard));
        }
        self.known.push((asked, out));
        self.known.len() - 1
    }
    /// With this hidden hand, who arrives first, and what tells equal ones apart.
    fn arrival(
        &mut self,
        work: &mut Work,
        blind: bool,
        plans: [Plan; 2],
        most: usize,
        class: usize,
    ) -> (Arrival, f64) {
        let at = [0, 1].map(|q| self.hazards(work, (q, plans, most, blind, class)));
        let (mut sum, mut late) = (Arrival::default(), 0.0);
        for (one, two) in self.known[at[0]].1.iter().zip(&self.known[at[1]].1) {
            let share = one.0;
            let found = self.race.told(&[one.1, two.1]);
            sum.mine += share * found.mine;
            sum.theirs += share * found.theirs;
            sum.unread += share * found.unread;
            late += share * LATER * (lasts(&two.1) - lasts(&one.1));
        }
        (sum, late)
    }
    fn lead(
        &mut self,
        work: &mut Work,
        blind: bool,
        plans: [Plan; 2],
        most: usize,
        class: usize,
    ) -> f64 {
        let (found, late) = self.arrival(work, blind, plans, most, class);
        found.mine - found.theirs + late
    }
    /// My lead over the first classes, each with the plan the other side has for it.
    fn over(
        &mut self,
        work: &mut Work,
        blind: bool,
        mine: Plan,
        theirs: &[Plan],
        most: usize,
    ) -> f64 {
        let of = theirs.iter().take(CHOSEN).enumerate();
        of.map(|(class, plan)| {
            let odds = self.labels.classes[class].odds;
            odds * self.lead(work, blind, [mine, *plan], most, class)
        })
        .sum()
    }
}

/// The race at a settled position as a row over what the other side may hold; `most`: the situations kept.
pub fn row(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    (first, begins): (usize, Begins),
    shown: bool,
    most: usize,
    counts: Option<[usize; 2]>,
) -> Row {
    let hidden = unseen(seats[0]);
    let race = |mine| Match {
        tables,
        seats: [mine, seats[1]],
        first,
        begins,
        seen: None,
        fine: FINE,
        read: RefCell::default(),
    };
    let (race, blind) = (race(seats[0]), race(if shown { seats[0] } else { &hidden }));
    let sheets = [0, 1].map(|q| race.sheet(q, [FIRST; 2]));
    let mut labels = Labels::new(
        seats,
        [&sheets[1].answers, &sheets[0].answers],
        counts.unwrap_or(COUNTS),
    );
    let own = |t: &Threat| t.clears.is_none() && labels.groups.iter().any(|g| has(g.0, t.card));
    labels.double = sheets[1].threats.iter().any(own);
    let mut all = Field {
        race,
        blind,
        labels,
        known: vec![],
        sheets: vec![],
    };
    let mut work = Work::default();
    let few = most.min(FEW);
    let classes = all.labels.classes.len();
    let mut theirs = vec![FIRST; classes];
    // what the other side does, by what it holds, against what it sees of me: my own plan there first
    let mut mine = FIRST;
    let mut best = all.over(&mut work, true, mine, &theirs, few);
    for rank in 0..all.blind.others(0, mine).len() {
        let tried = all.blind.others(0, mine)[rank];
        let lead = all.over(&mut work, true, tried, &theirs, few);
        if lead > best + 1e-6 {
            (mine, best) = (tried, lead);
        }
    }
    for (class, plan) in theirs.iter_mut().enumerate().take(CHOSEN) {
        let mut best = all.lead(&mut work, true, [mine, *plan], few, class);
        for rank in 0..all.blind.others(1, *plan).len() {
            let tried = all.blind.others(1, *plan)[rank];
            let lead = all.lead(&mut work, true, [mine, tried], few, class);
            if lead < best - 1e-6 {
                (*plan, best) = (tried, lead);
            }
        }
    }
    // (the rarer hands: the best of those plans)
    let found: Vec<Plan> = theirs.iter().take(CHOSEN).copied().collect();
    if found.iter().any(|p| *p != found[0]) {
        for (class, plan) in theirs.iter_mut().enumerate().skip(CHOSEN) {
            let leads = found
                .iter()
                .map(|p| (all.lead(&mut work, true, [mine, *p], few, class), *p));
            let best = leads.min_by(|a, b| a.0.total_cmp(&b.0));
            *plan = best.map_or(found[0], |b| b.1);
        }
    } else {
        theirs.fill(found[0]);
    }
    // then mine, one for all it may hold: the closest ones are read again with all the situations
    let mut mine = FIRST;
    let mut seen = vec![(all.over(&mut work, false, mine, &theirs, few), mine)];
    for rank in 0..all.race.others(0, FIRST).len() {
        let tried = all.race.others(0, mine)[rank];
        let lead = all.over(&mut work, false, tried, &theirs, few);
        if lead > seen[0].0 + 1e-6 {
            mine = tried;
            seen.insert(0, (lead, tried));
        } else {
            seen.push((lead, tried));
        }
    }
    if most > few {
        seen.sort_by(|a, b| b.0.total_cmp(&a.0));
        let least = seen[0].0 - NEAR;
        let near = seen.into_iter().take(3).filter(|s| s.0 >= least);
        let near = near.map(|(_, plan)| (all.over(&mut work, false, plan, &theirs, most), plan));
        let best = near.fold(None, |best: Option<(f64, Plan)>, one| match best {
            Some(known) if known.0 >= one.0 - 1e-6 => Some(known),
            _ => Some(one),
        });
        mine = best.map_or(mine, |b| b.1);
    }
    let mut arrives = [vec![0.0; MOST], vec![0.0; MOST]];
    let mut entries: Vec<Entry> = vec![];
    for (class, plan) in theirs.iter().enumerate() {
        let plans = [mine, *plan];
        let found = all.arrival(&mut work, false, plans, most, class).0;
        let of = all.labels.classes[class].clone();
        for (q, sum) in arrives.iter_mut().enumerate() {
            let at = all.hazards(&mut work, (q, plans, most, false, class));
            for (odds, hazard) in &all.known[at].1 {
                let mut left = 1.0;
                for (sum, h) in sum.iter_mut().zip(hazard) {
                    left *= 1.0 - h;
                    *sum += of.odds * odds * (1.0 - left);
                }
            }
        }
        entries.push(Entry {
            odds: of.odds,
            held: of.held[..all.labels.groups.len()].to_vec(),
            feed: of.feed,
            found,
            plan: format!("{plan:?}"),
        });
    }
    Row {
        groups: all.labels.groups.iter().map(|g| g.0).collect(),
        entries,
        plan: format!("{mine:?}"),
        arrives,
        work: [work.chains, work.moves, work.widest],
        note: work.note,
    }
}
