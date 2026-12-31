//! The race: who has won first, and on which of its turns. Plain tables: no net, no clock, no I/O.
//!
//! Each side has a distance left (`Seat::life`, or the pieces a line still misses), a speed (what gets through this turn), and
//! what will change that speed: its hand, its draws, and what the other side holds. A `Duel` is played on turn by turn in the
//! true order, both sides on one table, so that what slows one side acts on the turn that side wins. Nothing is added up card by
//! card: a land counts by what it lets be paid for, a creature by what gets through the blocks or by what it stops, and it does
//! one or the other in a turn, for it taps.
//!
//! What is not known (the hidden hand, the draws) is a chance node: `exact` goes through every one with its probability,
//! `opened::Duel::opened` through the likeliest first, the rest kept as
//! bounds. A draw ends in "this side was first, on that turn", and only the ends
//! are weighed: no distance, speed or hand is averaged on the way.
//!
//! A side plays by a fixed policy with one choice left open, its `Stance`. It is made for all the hidden cards at once, as its
//! player must; the value is that of the game of the two choices. So the numbers are exact for this policy, not for best play.

/// One card of a side, as the race reads it; its rank in `Table::cards` is its name here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub cost: Cost,
    /// Played as the land of the turn.
    pub land: bool,
    /// The mana it makes each turn once in play.
    pub makes: Option<Source>,
    /// Its mana is there from the next turn on.
    pub slow: bool,
    /// More lands a turn.
    pub drops: u8,
    pub body: Option<Body>,
    /// The life the other side loses as it resolves.
    pub burn: f64,
    pub gain: f64,
    pub draws: u8,
    /// The cards of its library it draws or looks at.
    pub sees: u8,
    /// The cards of its own library it puts into the graveyard.
    pub mills: u8,
    pub brake: Option<Brake>,
    /// A permanent: it stays where a line finds it.
    pub stays: bool,
    /// It removes a permanent of the other side that closes something (`Lock`).
    pub opens: bool,
    /// The cost of its other face, when that is the one that does so: the card is spent then.
    pub face: Option<Cost>,
    /// The cost of its other face, when that one sends a creature of the other side back to the hand.
    pub sends: Option<Cost>,
    /// It can be cast from the graveyard too.
    pub returns: bool,
    /// An ability it has in play: its cost, and the life the other side loses each time.
    pub ability: Option<(Cost, f64)>,
    /// In play, it can go with a land of the other side that is `frail`.
    pub wastes: bool,
    /// A land the other side's cards can destroy.
    pub frail: bool,
    /// In play, for this much and itself tapped, a land of the other side makes nothing in its next turn.
    pub ties: Option<Cost>,
    // (what follows is read by the routes alone, `routes`: the race played turn by turn does not know it)
    /// Used, it goes to the graveyard: a spell, or a permanent that is its own cost.
    pub bins: bool,
    /// What it puts in the graveyard, it does on entering and no more: in play, it fills nothing again.
    pub spent: bool,
    /// Its card types, a bit each, in the order of the net's places that count them in a graveyard.
    pub types: u16,
    /// How it grows once in play.
    pub grows: Option<Growth>,
    /// The body it has once something is true.
    pub grown: Option<Grown>,
    /// The cards of the other side it cannot take out of play, by rank under 64.
    pub misses: u64,
    /// In play, for this much and itself tapped, one creature of the other side does nothing that turn; and those it cannot
    /// take, by rank under 64.
    pub pins: Option<(Cost, u64)>,
    /// In play, what each creature of either side costs its player a turn.
    pub rent: u8,
    /// In play, what it destroys all at once, itself with it: one entry for each choice of what.
    pub sweeps: Vec<Sweep>,
    /// The cards of its own side it can put into the graveyard.
    pub throws: Vec<Throw>,
    /// The cards that can be the other ones its cost takes, by rank under 64; none told: any.
    pub fits: u64,
    /// What it costs in mana alone, when its cost takes other cards.
    pub full: Option<Cost>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sweep {
    pub mana: u8,
    /// Mana to pay on an earlier turn, for what grows on it first; and what it has then.
    pub before: u8,
    pub level: u8,
    /// The cards of the other side it destroys, by rank under 64.
    pub hits: u64,
}

/// A card that can go to the graveyard, from the hand or from play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Throw {
    pub card: u8,
    pub mana: u8,
    /// It has to be in play; off: in hand.
    pub from_play: bool,
    /// One of these has to be in the graveyard, by rank under 64; 0: nothing.
    pub with: u64,
}

/// A creature that grows each time one of these cards of its side is used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Growth {
    /// By rank under 64.
    pub by: u64,
    pub each: f64,
    /// The power it does not pass.
    pub to: f64,
    /// It is the graveyard that feeds it: nothing while that is closed.
    pub yard: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// So many card types in its side's graveyard.
    Types(u8),
    /// One of these cards on top of its library, looked at once a turn.
    Top(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grown {
    pub body: Body,
    pub when: When,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cost {
    pub mana: u8,
    /// W, U, B, R, G, counted in `mana` too.
    pub pips: [u8; 5],
    /// Other cards of the hand it takes.
    pub others: u8,
    pub life: u8,
    /// Paid by creatures tapped and cards of the graveyard exiled, so many together, and at least so many creatures.
    pub helpers: u8,
    pub creatures: u8,
    /// Lands of its own that go back to the hand.
    pub lands: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Source {
    pub made: u8,
    /// Bits W, U, B, R, G; none: colourless.
    pub colours: u8,
    /// The life each use costs.
    pub life: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub power: f64,
    pub toughness: f64,
    pub flies: bool,
    /// It can block what flies.
    pub reaches: bool,
    pub haste: bool,
    /// What a line does each turn: it neither blocks nor is blocked.
    pub apart: bool,
}

/// How a card slows the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brake {
    /// Counters a spell, unless its player pays so much more.
    Counter { unless: Option<u8> },
    /// Removes a creature of this toughness at most.
    Kill { upto: f64 },
    /// Takes a card from the hand.
    Take,
}

/// One of the cards that meet a need of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Way {
    pub card: u8,
    /// Paid as the line is played.
    pub cost: Cost,
    /// The turns the card has to have been in play.
    pub delay: u8,
    /// It is no piece itself: it finds this one in the library.
    pub finds: Option<u8>,
    /// What it finds comes into play; off: into the hand.
    pub to_play: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Need {
    pub ways: Vec<Way>,
    /// Met by a permanent; off: the card has to come from the hand.
    pub stays: bool,
    /// Met too with one of these in the graveyard.
    pub binned: Vec<u8>,
    /// The ways that put one there on entering and no more: in play, they meet nothing again.
    pub passing: Vec<u8>,
}

/// Pieces that do something together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub needs: Vec<Need>,
    pub wins: bool,
    pub burn: f64,
    /// What it leaves on the board.
    pub body: Option<Body>,
}

/// What a deck is, whatever the position.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub cards: Vec<Card>,
    pub lines: Vec<Line>,
}

/// What a permanent of the other side closes for as long as it stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lock {
    /// No card reaches the graveyard any more; the ones there stay.
    pub graveyard: bool,
    /// The lines that cannot be played, by rank.
    pub lines: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub body: Body,
    pub card: Option<u8>,
    pub tapped: bool,
    /// Its side's turn when it came (0: before the race begins): it attacks from the next one on.
    pub since: usize,
}

/// One side of a position.
#[derive(Clone, Debug, Default)]
pub struct Seat {
    pub life: f64,
    /// The cards held and known.
    pub hand: Vec<u8>,
    /// The cards held that nobody named.
    pub hidden: usize,
    /// By card, the copies among the hidden cards and the library together.
    pub pool: Vec<u8>,
    /// The cards of the library.
    pub library: usize,
    pub graveyard: Vec<u8>,
    /// The permanents, and its side's turn when they came.
    pub play: Vec<(u8, usize)>,
    pub units: Vec<Unit>,
    pub sources: Vec<Source>,
    /// The mana it can still make before it untaps.
    pub ready: Vec<Source>,
    /// What the other side's permanents close.
    pub locks: Vec<Lock>,
    /// The cards on top of the library that are known, the next one last. They are not in `pool`.
    pub top: Vec<u8>,
    /// The card types its graveyard holds (`Card::types`).
    pub types: u16,
}

impl Seat {
    fn buries(&mut self, card: u8) {
        if !self.locks.iter().any(|l| l.graveyard) {
            self.graveyard.push(card);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Begins {
    /// It untaps and draws first.
    #[default]
    Turn,
    /// In its main phase, with so many lands still to play.
    Main { drops: u8 },
    /// The same, its attack behind it.
    After { drops: u8 },
}

#[derive(Clone, Copy, Debug)]
pub struct Duel<'a> {
    pub tables: [&'a Table; 2],
    pub seats: [&'a Seat; 2],
    /// Whose turn it is.
    pub first: usize,
    pub begins: Begins,
    /// The turns read, of each side.
    pub turns: usize,
}

/// What a side does first with its mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    /// Its own threats; what is left slows the other side.
    Race,
    /// What slows the other side, a counterspell's mana kept.
    Slow,
}
const STANCES: [Stance; 2] = [Stance::Race, Stance::Slow];

/// The side that was first and its turn, from 0; None: neither within the turns read.
pub type End = Option<(usize, usize)>;

/// Who is first, with what probability, on which turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Race {
    /// By side and turn: nobody was first before, and this side is then.
    pub first: [Vec<f64>; 2],
    /// Neither side within the turns read. Given to nobody.
    pub open: f64,
    /// The draws not looked at (`Duel::opened`), and how much of them each side may still win at the very most.
    pub unseen: f64,
    pub more: [f64; 2],
    /// The turns played to read it.
    pub plays: usize,
    /// By side and turn, the life its turn took from the other: the least, the tenth, the middle, the ninth tenth, the most.
    pub speed: [Vec<[f64; 5]>; 2],
    /// How often each side goes for `Stance::Slow`.
    pub slows: [f64; 2],
}

impl Race {
    pub fn chance(&self, side: usize) -> f64 {
        self.first[side].iter().sum()
    }
    /// The chance to be first less the other's; the open part is in neither (`bounds`).
    pub fn value(&self, side: usize) -> f64 {
        self.chance(side) - self.chance(1 - side)
    }
    /// What the value can be, whatever the draws not looked at: a proof for this policy, not an estimate.
    pub fn interval(&self, side: usize) -> (f64, f64) {
        let value = self.value(side);
        (value - self.more[1 - side], value + self.more[side])
    }
    /// The same said turn by turn: by side and turn, the chance to win on it when nobody has yet, `leads` playing first. Read off the
    /// ends of whole games, so what one side does to the other is in it.
    pub fn given(&self, leads: usize) -> [Vec<f64>; 2] {
        let mut left = 1.0;
        let mut out = [vec![], vec![]];
        for t in 0..self.first[0].len() {
            for side in [leads, 1 - leads] {
                let won = self.first[side][t];
                out[side].push(if left > 1e-12 { won / left } else { 0.0 });
                left -= won;
            }
        }
        out
    }
    /// The value with the open part all lost, then all won.
    pub fn bounds(&self, side: usize) -> (f64, f64) {
        let value = self.value(side);
        (value - self.open, value + self.open)
    }
    /// A chance node, or a mixed choice: the ends weighed, never what leads to them.
    pub fn mixed(parts: &[(f64, &Race)]) -> Race {
        let turns = |side: usize| {
            parts
                .iter()
                .map(|(_, r)| r.first[side].len())
                .max()
                .unwrap_or(0)
        };
        let mut out = Race {
            first: [vec![0.0; turns(0)], vec![0.0; turns(1)]],
            ..Race::default()
        };
        for (weight, race) in parts {
            out.open += weight * race.open;
            out.unseen += weight * race.unseen;
            out.plays += race.plays;
            for side in 0..2 {
                out.more[side] += weight * race.more[side];
                out.slows[side] += weight * race.slows[side];
                for (sum, p) in out.first[side].iter_mut().zip(&race.first[side]) {
                    *sum += weight * p;
                }
            }
        }
        out
    }
}

/// Two times that do not depend on each other, given by the chance to win on each turn; I play first when `leads`: (I am first,
/// the other is, neither). The three add up to 1.
pub fn apart(mine: &[f64], theirs: &[f64], leads: bool) -> (f64, f64, f64) {
    let (mut left, mut right) = (1.0, 1.0);
    let (mut won, mut lost) = (0.0, 0.0);
    for t in 0..mine.len().max(theirs.len()) {
        let at = |curve: &[f64]| curve.get(t).copied().unwrap_or(0.0);
        if !leads {
            lost += at(theirs) * left;
            right -= at(theirs);
        }
        won += at(mine) * right;
        left -= at(mine);
        if leads {
            lost += at(theirs) * left;
            right -= at(theirs);
        }
    }
    (won, lost, left * right)
}

/// The least and the most the chance that I am first can be with these two times, however they depend on each other.
pub fn whatever_ties(mine: &[f64], theirs: &[f64], leads: bool) -> (f64, f64) {
    let turns = mine.len().max(theirs.len());
    let by = |curve: &[f64], t: usize| curve.iter().take(t).sum::<f64>();
    let (mut low, mut high): (f64, f64) = (0.0, by(mine, turns));
    for t in 1..=turns {
        let (before, own) = if leads { (t - 1, t) } else { (t, t - 1) };
        low = low.max(by(mine, t) - by(theirs, before)); // (I by my t-th turn, the other not before it)
        high = high.min(1.0 - (by(theirs, t) - by(mine, own))); // (the other by its t-th turn, I not before it)
    }
    (low, high)
}

/// The simple formula: the first turn t with `speed` t + `more` t (t - 1) / 2 at least `distance`; None: not in these turns.
pub fn simple_turn(distance: f64, speed: f64, more: f64, turns: usize) -> Option<usize> {
    (1..=turns).find(|t| {
        let t = *t as f64;
        speed * t + more * t * (t - 1.0) / 2.0 >= distance - 1e-9
    })
}

/// What answers "which card is it?": the hidden cards of a side, then its draws.
pub(super) trait Chance {
    fn draw(&mut self, side: usize) -> Option<u8>;
    /// This card is taken from the library, if it is there.
    fn take(&mut self, side: usize, card: u8) -> bool;
    /// The library is shuffled with this card in it again.
    fn back(&mut self, _side: usize, _card: u8) {}
}

/// Every draw, one path at a time: `path` says which of the cards left came at each one.
pub(super) struct Listed {
    pub(super) pools: [Vec<u8>; 2],
    /// (the choice made, how many there were)
    pub(super) path: Vec<(usize, usize)>,
    pub(super) at: usize,
    pub(super) weight: f64,
}

/// The next path; false when all were taken.
pub(super) fn next_path(path: &mut Vec<(usize, usize)>) -> bool {
    while let Some((choice, of)) = path.pop() {
        if choice + 1 < of {
            path.push((choice + 1, of));
            return true;
        }
    }
    false
}

impl Chance for Listed {
    fn draw(&mut self, side: usize) -> Option<u8> {
        let pool = &mut self.pools[side];
        let total: u32 = pool.iter().map(|n| u32::from(*n)).sum();
        let of = pool.iter().filter(|n| **n > 0).count();
        if of == 0 {
            return None;
        }
        if self.at == self.path.len() {
            self.path.push((0, of));
        }
        let choice = self.path[self.at].0;
        self.at += 1;
        let card = (0..pool.len()).filter(|c| pool[*c] > 0).nth(choice)?;
        self.weight *= f64::from(pool[card]) / f64::from(total);
        pool[card] -= 1;
        Some(card as u8)
    }
    fn take(&mut self, side: usize, card: u8) -> bool {
        let Some(n) = self.pools[side].get_mut(card as usize).filter(|n| **n > 0) else {
            return false;
        };
        *n -= 1;
        true
    }
    fn back(&mut self, side: usize, card: u8) {
        self.pools[side][card as usize] += 1;
    }
}

/// The mana of a turn: what there is and what was spent, by the colours each unit can be.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Mana {
    pub(super) total: u32,
    /// The units that cost no life.
    pub(super) free: u32,
    /// By set of colours, the units that can be one of them.
    pub(super) by: [u8; 32],
    pub(super) spent: u32,
    pub(super) pips: [u8; 5],
}

impl Mana {
    pub(super) fn of(sources: &[Source]) -> Self {
        let mut out = Self::default();
        sources.iter().for_each(|s| out.add(s));
        out
    }
    fn add(&mut self, source: &Source) {
        self.total += u32::from(source.made);
        if source.life == 0 {
            self.free += u32::from(source.made);
        }
        for (set, n) in self.by.iter_mut().enumerate() {
            if set as u8 & source.colours != 0 {
                *n += source.made;
            }
        }
    }
    fn left(&self) -> u32 {
        self.total.saturating_sub(self.spent)
    }
    /// Whether this can be paid on top of what was, with `kept` left over. Exact (Hall): every set of colours has as many units
    /// as it is asked for, and all of them pay for the whole.
    fn pays(&self, cost: &Cost, kept: u32) -> bool {
        if u32::from(cost.mana) + kept > self.left() {
            return false;
        }
        if cost.pips == [0; 5] {
            return true;
        }
        let asked: [u8; 5] = std::array::from_fn(|i| self.pips[i] + cost.pips[i]);
        (1..32usize).all(|set| {
            let sum: u8 = (0..5).filter(|i| set >> i & 1 == 1).map(|i| asked[i]).sum();
            sum <= self.by[set] || (0..5).any(|i| set >> i & 1 == 1 && asked[i] == 0)
        })
    }
    /// The life it costs.
    fn pay(&mut self, cost: &Cost) -> f64 {
        let paid = |spent: u32, free: u32| spent.saturating_sub(free);
        let before = paid(self.spent, self.free);
        self.spent += u32::from(cost.mana);
        (0..5).for_each(|i| self.pips[i] += cost.pips[i]);
        // (one life a unit: what two of Ancient Tomb's cost together)
        f64::from(paid(self.spent, self.free) - before) + f64::from(cost.life)
    }
}

fn together(sum: Cost, more: &Cost) -> Cost {
    Cost {
        mana: sum.mana.saturating_add(more.mana),
        pips: std::array::from_fn(|i| sum.pips[i].saturating_add(more.pips[i])),
        others: sum.others.saturating_add(more.others),
        life: sum.life.saturating_add(more.life),
        helpers: sum.helpers.saturating_add(more.helpers),
        lands: sum.lands.saturating_add(more.lands),
        creatures: sum.creatures.saturating_add(more.creatures),
    }
}

/// The turns until `speed` a turn covers `distance`.
fn clock(speed: f64, distance: f64) -> f64 {
    if speed <= 0.0 {
        f64::INFINITY
    } else {
        (distance / speed - 1e-9).ceil().max(1.0)
    }
}

/// What an attack does.
#[derive(Default)]
struct Fight {
    /// The life it takes.
    through: f64,
    /// Attackers stopped for nothing: they die and kill nothing.
    wasted: Vec<usize>,
    dead: [Vec<usize>; 2],
}

/// The blocks: each creature at home stops one attacker, the strongest first, when it lives through it or trades with one at
/// least as strong; when the attack would kill, any block that is left.
fn fight(attackers: &[Unit], home: &[Unit], life: f64) -> Fight {
    let mut order: Vec<usize> = (0..attackers.len()).collect();
    order.sort_by(|a, b| {
        attackers[*b]
            .body
            .power
            .total_cmp(&attackers[*a].body.power)
    });
    let mut used = vec![false; home.len()];
    let mut out = Fight::default();
    let mut open = vec![];
    for i in order {
        let a = attackers[i].body;
        let can = |used: &[bool], j: usize| {
            let b = home[j].body;
            !used[j]
                && !home[j].tapped
                && !a.apart
                && !b.apart
                && b.toughness > 0.0
                && (!a.flies || b.reaches || b.flies)
        };
        // (kills and lives, lives, trades up; then the least power)
        let best = (0..home.len())
            .filter(|j| can(&used, *j))
            .filter_map(|j| {
                let b = home[j].body;
                let (lives, kills) = (b.toughness > a.power, b.power >= a.toughness);
                let good = lives || kills && b.power <= a.power;
                good.then_some((j, (!(lives && kills), !lives), b.power))
            })
            .min_by(|x, y| x.1.cmp(&y.1).then(x.2.total_cmp(&y.2)));
        let Some((j, ..)) = best else {
            out.through += a.power;
            open.push(i);
            continue;
        };
        used[j] = true;
        let b = home[j].body;
        let (died, kills) = (b.toughness <= a.power, b.power >= a.toughness);
        if died {
            out.dead[1].push(j);
        }
        if kills {
            out.dead[0].push(i);
            if !died {
                out.wasted.push(i);
            }
        }
    }
    for i in open {
        if out.through < life {
            break;
        }
        let a = attackers[i].body;
        let chump = (0..home.len()).find(|j| {
            let b = home[*j].body;
            !used[*j]
                && !home[*j].tapped
                && !a.apart
                && !b.apart
                && b.toughness > 0.0
                && (!a.flies || b.reaches || b.flies)
        });
        if let Some(j) = chump {
            used[j] = true;
            out.through -= a.power;
            out.dead[1].push(j);
            if home[j].body.power >= a.toughness {
                out.dead[0].push(i);
            }
        }
    }
    out
}

/// A side as the turns go by.
#[derive(Clone)]
pub(super) struct Player {
    pub(super) seat: Seat,
    pub(super) mana: Mana,
    pub(super) stance: Stance,
    /// Its turns begun.
    pub(super) turn: usize,
    pub(super) drops: u8,
    /// The lines that did their thing.
    pub(super) done: Vec<bool>,
    /// Its lands that make nothing in its next turn.
    pub(super) tied: u8,
}

impl Player {
    /// The counterspell it can cast now, against a player who can pay `spare` more: its place in the hand.
    fn counter(&self, table: &Table, spare: u32) -> Option<usize> {
        let held = self.seat.hand.iter().enumerate();
        held.filter_map(|(at, card)| {
            let card = &table.cards[*card as usize];
            let Some(Brake::Counter { unless }) = card.brake else {
                return None;
            };
            let able = usize::from(card.cost.others) < self.seat.hand.len()
                && f64::from(card.cost.life) < self.seat.life
                && unless.is_none_or(|n| spare < u32::from(n))
                && self.mana.pays(&card.cost, 0);
            able.then_some((card.cost.others, card.cost.mana, at))
        })
        .min()
        .map(|(.., at)| at)
    }
    /// The mana it keeps for a counterspell.
    fn kept(&self, table: &Table) -> u32 {
        if self.stance == Stance::Race {
            return 0;
        }
        let held = self.seat.hand.iter().map(|c| &table.cards[*c as usize]);
        held.filter(|c| matches!(c.brake, Some(Brake::Counter { .. })))
            .map(|c| u32::from(c.cost.mana))
            .min()
            .unwrap_or(0)
    }
    fn pay(&mut self, cost: &Cost) {
        self.seat.life -= self.mana.pay(cost);
        // (cards first, then the weakest creatures)
        let most = usize::from(cost.helpers - cost.creatures.min(cost.helpers));
        let cards = most.min(self.seat.graveyard.len());
        for _ in 0..cards {
            self.seat.graveyard.pop();
        }
        for _ in cards..usize::from(cost.helpers) {
            let units = self.seat.units.iter_mut().filter(|u| !u.tapped);
            if let Some(unit) = units.min_by(|a, b| a.body.power.total_cmp(&b.body.power)) {
                unit.tapped = true;
            }
        }
    }
    fn helped(&self, cost: &Cost, itself: usize) -> bool {
        let units = self
            .seat
            .units
            .iter()
            .filter(|u| !u.tapped && !u.body.apart);
        let units = units.count();
        cost.helpers == 0
            || units >= usize::from(cost.creatures)
                && units + self.seat.graveyard.len() - itself >= usize::from(cost.helpers)
    }
    /// The other cards a cost takes: lands, then what does the least.
    fn pitch(&mut self, table: &Table, n: u8) {
        for _ in 0..n {
            let least = (0..self.seat.hand.len()).min_by(|a, b| {
                let worth = |i: &usize| {
                    let c = &table.cards[self.seat.hand[*i] as usize];
                    (c.brake.is_some(), c.burn + c.body.map_or(0.0, |b| b.power))
                };
                let (a, b) = (worth(a), worth(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            if let Some(at) = least {
                let card = self.seat.hand.remove(at);
                self.seat.buries(card);
            }
        }
    }
    /// A card of its own comes into play, or is done with.
    fn arrives(&mut self, table: &Table, card: u8) {
        let known = &table.cards[card as usize];
        if known.stays {
            self.seat.play.push((card, self.turn));
        } else {
            self.seat.buries(card);
        }
        if let Some(body) = known.body {
            self.seat.units.push(Unit {
                body,
                card: Some(card),
                tapped: false,
                since: self.turn,
            });
        }
        if let Some(source) = known.makes {
            self.seat.sources.push(source);
            if !known.slow {
                self.mana.add(&source);
            }
        }
        self.drops += known.drops;
        self.seat.life += known.gain;
    }
    /// A permanent that is no creature leaves play.
    fn goes(&mut self, table: &Table, card: u8) {
        if let Some(at) = self.seat.play.iter().position(|(c, _)| *c == card) {
            self.seat.play.remove(at);
        }
        let made = table.cards[card as usize].makes;
        if let Some(at) = made.and_then(|made| self.seat.sources.iter().position(|s| *s == made)) {
            self.seat.sources.remove(at);
        }
        self.seat.buries(card);
    }
    fn loses(&mut self, table: &Table, unit: usize) {
        let unit = self.seat.units.remove(unit);
        let Some(card) = unit.card else { return };
        if let Some(at) = self.seat.play.iter().position(|(c, _)| *c == card) {
            self.seat.play.remove(at);
        }
        let made = table.cards[card as usize].makes;
        if let Some(at) = made.and_then(|made| self.seat.sources.iter().position(|s| *s == made)) {
            self.seat.sources.remove(at);
        }
        self.seat.buries(card);
    }
    /// What the line needs and is neither in play, nor held, nor in the graveyard: the ranks of the needs.
    pub(super) fn missing(&self, line: &Line) -> Vec<usize> {
        let mut hand = self.seat.hand.clone();
        let mut play: Vec<u8> = self.seat.play.iter().map(|(c, _)| *c).collect();
        let used = |cards: &mut Vec<u8>, need: &Need, there: bool| {
            let meets = |c: &u8| {
                need.ways.iter().any(|w| w.card == *c && w.finds.is_none())
                    && (!there || !need.passing.contains(c))
            };
            let at = cards.iter().position(meets);
            at.map(|at| cards.remove(at)).is_some()
        };
        (0..line.needs.len())
            .filter(|i| {
                let need = &line.needs[*i];
                !(need.binned.iter().any(|c| self.seat.graveyard.contains(c))
                    || need.stays && used(&mut play, need, true)
                    || used(&mut hand, need, false))
            })
            .collect()
    }
}

/// What a line takes to be played now.
struct Ready {
    cost: Cost,
    /// The cards of the hand it plays, by place, and the ways they are played.
    cards: Vec<(usize, Way)>,
}

/// One thing a side may do with its mana.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Play {
    /// The card at this place of the hand; the creature it removes.
    Cast(usize, Option<usize>),
    /// The same, for the piece it finds.
    Find(usize, Way),
    /// The other face of the card at this place of the hand, which removes what closes something.
    Open(usize),
    /// The card at this place of the graveyard.
    Return(usize),
    /// The ability of a permanent.
    Use(Cost, f64),
    /// This permanent goes with a land of the other side.
    Waste(u8),
    /// A land of the other side is held tapped.
    Tie(Cost),
}

pub(super) struct Game<'a, C> {
    pub(super) tables: [&'a Table; 2],
    pub(super) players: [Player; 2],
    pub(super) chance: C,
    pub(super) turns: usize,
    /// By side and turn, the life taken.
    pub(super) taken: [Vec<f64>; 2],
}

impl<C: Chance> Game<'_, C> {
    fn draw(&mut self, q: usize) -> bool {
        let seat = &mut self.players[q].seat;
        if seat.library == 0 {
            return false;
        }
        seat.library -= 1;
        // (a card nobody can name does nothing)
        let card = seat.top.pop().or_else(|| self.chance.draw(q));
        self.players[q].seat.hand.extend(card);
        true
    }

    /// This card is taken out of the library, which is shuffled.
    fn searched(&mut self, q: usize, card: u8) -> bool {
        let top = &mut self.players[q].seat.top;
        if let Some(at) = top.iter().position(|c| *c == card) {
            top.remove(at);
        } else if !self.chance.take(q, card) {
            return false;
        }
        for card in std::mem::take(&mut self.players[q].seat.top) {
            self.chance.back(q, card);
        }
        true
    }

    /// The spell `q` casts is countered: the other side answers when it can, and `q` may answer that.
    fn countered(&mut self, q: usize) -> bool {
        let (o, spare) = (1 - q, self.players[q].mana.left());
        let table = self.tables[o];
        let Some(at) = self.players[o].counter(table, spare) else {
            return false;
        };
        let it = &mut self.players[o];
        let card = it.seat.hand.remove(at);
        let cost = table.cards[card as usize].cost;
        it.pay(&cost);
        it.pitch(table, cost.others);
        it.seat.buries(card);
        !self.countered(o)
    }

    fn hurts(&mut self, q: usize, life: f64) {
        self.players[1 - q].seat.life -= life;
        if let Some(last) = self.taken[q].last_mut() {
            *last += life;
        }
    }
    fn over(&self) -> Option<usize> {
        // (both at once: the player who acts pays first)
        (0..2)
            .find(|q| self.players[*q].seat.life <= 0.0)
            .map(|q| 1 - q)
    }

    /// What the line takes now; None: a piece is missing, too young, or not paid for.
    fn ready(&self, q: usize, line: &Line) -> Option<Ready> {
        let me = &self.players[q];
        let table = self.tables[q];
        let mut play: Vec<(u8, usize)> = me.seat.play.clone();
        let mut held: Vec<Option<u8>> = me.seat.hand.iter().map(|c| Some(*c)).collect();
        let mut drops = me.drops;
        let mut out = Ready {
            cost: Cost::default(),
            cards: vec![],
        };
        for need in &line.needs {
            if need.binned.iter().any(|c| me.seat.graveyard.contains(c)) {
                continue;
            }
            if !need.binned.is_empty() && me.seat.locks.iter().any(|l| l.graveyard) {
                return None; // (what would fill it does not)
            }
            let there = play.iter().position(|(card, since)| {
                need.stays
                    && !need.passing.contains(card)
                    && need.ways.iter().any(|w| {
                        w.card == *card
                            && w.finds.is_none()
                            && me.turn >= since + usize::from(w.delay)
                    })
            });
            if let Some(at) = there {
                play.remove(at);
                continue;
            }
            let mut best: Option<(u8, usize, Way)> = None;
            for (at, card) in held.iter().enumerate() {
                let Some(card) = card else { continue };
                for way in need.ways.iter().filter(|w| w.card == *card && w.delay == 0) {
                    let land = table.cards[*card as usize].land;
                    if land && drops == 0 || best.is_some_and(|(mana, ..)| mana <= way.cost.mana) {
                        continue;
                    }
                    if way
                        .finds
                        .is_some_and(|piece| me.seat.library == 0 || !self.maybe(q, piece))
                    {
                        continue;
                    }
                    best = Some((way.cost.mana, at, *way));
                }
            }
            let (_, at, way) = best?;
            held[at] = None;
            drops -= u8::from(table.cards[way.card as usize].land);
            out.cost = together(out.cost, &way.cost);
            out.cards.push((at, way));
        }
        let able = me.mana.pays(&out.cost, 0)
            && me.helped(&out.cost, 0)
            && usize::from(out.cost.others) + out.cards.len() <= me.seat.hand.len()
            && f64::from(out.cost.life) < me.seat.life;
        able.then_some(out)
    }

    /// Whether the piece can still be found.
    fn maybe(&self, q: usize, piece: u8) -> bool {
        self.players[q]
            .seat
            .pool
            .get(piece as usize)
            .is_some_and(|n| *n > 0)
    }

    /// The first line of `q` that can be played is; true when one was tried.
    fn line(&mut self, q: usize) -> bool {
        let table = self.tables[q];
        for (i, line) in table.lines.iter().enumerate() {
            let closed = self.players[q]
                .seat
                .locks
                .iter()
                .any(|l| l.lines >> i & 1 == 1);
            if self.players[q].done[i] || closed {
                continue;
            }
            let Some(ready) = self.ready(q, line) else {
                continue;
            };
            let spell = ready
                .cards
                .iter()
                .find(|(_, w)| !table.cards[w.card as usize].land)
                .copied();
            self.players[q].pay(&ready.cost);
            let mut played: Vec<(usize, Way)> = ready.cards;
            if let Some(spell) = spell
                && self.countered(q)
            {
                // (the rest of it is still held: the piece has to be found again)
                played = vec![spell];
            } else {
                self.players[q].done[i] = true;
            }
            let done = self.players[q].done[i];
            played.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
            for (at, way) in played {
                let me = &mut self.players[q];
                let card = me.seat.hand.remove(at);
                if !done {
                    me.seat.buries(card);
                    continue;
                }
                let land = table.cards[card as usize].land;
                me.drops -= u8::from(land);
                me.arrives(table, card);
                if let Some(piece) = way.finds
                    && self.searched(q, piece)
                {
                    let me = &mut self.players[q];
                    me.seat.library = me.seat.library.saturating_sub(1);
                    me.arrives(table, piece);
                }
            }
            let me = &mut self.players[q];
            me.pitch(table, ready.cost.others);
            if done {
                if let Some(body) = line.body {
                    let since = me.turn;
                    me.seat.units.push(Unit {
                        body,
                        card: None,
                        tapped: false,
                        since,
                    });
                }
                let life = self.players[1 - q].seat.life;
                self.hurts(
                    q,
                    if line.wins {
                        life.max(line.burn)
                    } else {
                        line.burn
                    },
                );
            }
            return true;
        }
        false
    }

    /// The land of the turn: the mana the hand is short of, a colour it is short of, a piece, then the most mana.
    fn land(&mut self, q: usize) -> bool {
        let table = self.tables[q];
        let me = &self.players[q];
        if me.drops == 0 {
            return false;
        }
        let spells = || {
            me.seat
                .hand
                .iter()
                .map(|c| &table.cards[*c as usize])
                .filter(|c| !c.land)
        };
        let made: u32 = me.seat.sources.iter().map(|s| u32::from(s.made)).sum();
        let colours = me.seat.sources.iter().fold(0, |all, s| all | s.colours);
        let short = spells()
            .map(|c| u32::from(c.cost.mana))
            .max()
            .unwrap_or(0)
            .saturating_sub(made);
        let asked = spells().fold(0u8, |all, c| {
            (0..5)
                .filter(|i| c.cost.pips[*i] > 0)
                .fold(all, |all, i| all | 1 << i)
        }) & !colours;
        let best = (0..me.seat.hand.len())
            .filter(|at| table.cards[me.seat.hand[*at] as usize].land)
            .max_by_key(|at| {
                let card = me.seat.hand[*at];
                let known = &table.cards[card as usize];
                let source = known.makes.unwrap_or_default();
                let piece = self.piece(q, card);
                (
                    u32::from(source.made).min(short),
                    (source.colours & asked).count_ones(),
                    piece,
                    !known.slow,
                    source.made,
                    source.colours.count_ones(),
                    std::cmp::Reverse(*at),
                )
            });
        let Some(at) = best else { return false };
        let me = &mut self.players[q];
        let card = me.seat.hand.remove(at);
        me.drops -= 1;
        me.arrives(table, card);
        true
    }

    /// Whether a line of several cards still to be played needs this one in play, and none is there.
    fn piece(&self, q: usize, card: u8) -> bool {
        let me = &self.players[q];
        !me.seat.play.iter().any(|(c, _)| *c == card)
            && self.tables[q]
                .lines
                .iter()
                .zip(&me.done)
                .any(|(line, done)| {
                    let needs = |need: &Need| {
                        need.stays
                            && need
                                .ways
                                .iter()
                                .any(|w| w.card == card && w.finds.is_none())
                    };
                    !done && line.needs.len() > 1 && line.needs.iter().any(needs)
                })
    }

    /// The turns the race still lasts as both boards stand, for a side at its turn `t`.
    fn lasts(&self, q: usize) -> f64 {
        let power = |q: usize| {
            self.players[q]
                .seat
                .units
                .iter()
                .map(|u| u.body.power)
                .sum::<f64>()
        };
        let mine = clock(power(q), self.players[1 - q].seat.life);
        let theirs = clock(power(1 - q), self.players[q].seat.life);
        mine.min(theirs)
            .min((self.turns + 1 - self.players[q].turn.min(self.turns)) as f64)
    }

    /// The next thing to do: by what the stance puts first, then by the life it takes from the other side or saves.
    fn choose(&self, q: usize, finishing: bool) -> Option<Play> {
        let (me, it, table) = (&self.players[q], &self.players[1 - q], self.tables[q]);
        let kept = if finishing { 0 } else { me.kept(table) };
        let lasts = self.lasts(q);
        let slow = me.stance == Stance::Slow && !finishing;
        // (`itself`: a card of the hand is no other card to pay its own cost with)
        let pays = |cost: &Cost, itself: usize| {
            me.mana.pays(cost, kept)
                && usize::from(cost.others) + itself <= me.seat.hand.len()
                && f64::from(cost.life) < me.seat.life
                && me.helped(cost, 0)
        };
        let able = |cost: &Cost| pays(cost, 1);
        let uses = |cost: &Cost| pays(cost, 0);
        let waits = me.seat.hand.iter().any(|c| {
            let c = &table.cards[*c as usize];
            !c.land && u32::from(c.cost.mana) > me.mana.total
        });
        let mut best: Option<((u8, f64), Play)> = None;
        let mut offer = |tier: u8, worth: f64, play: Play| {
            if best.is_none_or(|(known, _)| tier < known.0 || tier == known.0 && worth > known.1) {
                best = Some(((tier, worth), play));
            }
        };
        for (at, card) in me.seat.hand.iter().enumerate() {
            let known = &table.cards[*card as usize];
            if known.land || me.seat.hand[..at].contains(card) || !able(&known.cost) {
                continue;
            }
            if let Some(Brake::Kill { upto }) = known.brake {
                let target = it
                    .seat
                    .units
                    .iter()
                    .enumerate()
                    .filter(|(_, u)| {
                        !u.body.apart && u.body.power > 0.0 && u.body.toughness <= upto
                    })
                    .max_by(|a, b| a.1.body.power.total_cmp(&b.1.body.power));
                if let Some((unit, u)) = target {
                    let saved = (u.body.power * lasts).min(me.seat.life);
                    offer(if slow { 1 } else { 5 }, saved, Play::Cast(at, Some(unit)));
                }
            }
            if known.opens && known.face.is_none() && !me.seat.locks.is_empty() {
                offer(1, 0.0, Play::Cast(at, None));
            }
            if known.brake == Some(Brake::Take) && !it.seat.hand.is_empty() {
                offer(if slow { 1 } else { 5 }, 0.0, Play::Cast(at, None));
            }
            let power = known.body.map_or(0.0, |b| b.power);
            let turns = lasts - f64::from(u8::from(known.body.is_some_and(|b| !b.haste)));
            let taken = known.burn + power * turns.max(0.0);
            if finishing && known.burn > 0.0 {
                offer(0, known.burn, Play::Cast(at, None));
            } else if known.burn > 0.0 || power > 0.0 {
                offer(3, taken, Play::Cast(at, None));
            } else if self.piece(q, *card) {
                offer(3, 0.0, Play::Cast(at, None));
            } else if known.makes.is_some() || known.drops > 0 {
                offer(if waits { 2 } else { 6 }, 0.0, Play::Cast(at, None));
            } else if known.mills > 0 && !me.seat.locks.iter().any(|l| l.graveyard) {
                offer(3, 0.0, Play::Cast(at, None));
            } else if known.draws > 0 && me.seat.library > usize::from(known.draws) {
                offer(4, f64::from(known.draws), Play::Cast(at, None));
            } else if known.body.is_some() || known.ability.is_some() || known.gain > 0.0 {
                offer(6, known.gain, Play::Cast(at, None));
            }
        }
        for (at, card) in me.seat.hand.iter().enumerate() {
            let face = table.cards[usize::from(*card)].face;
            if !me.seat.locks.is_empty() && face.is_some_and(|cost| able(&cost)) {
                offer(1, 0.0, Play::Open(at));
            }
        }
        for (at, card) in me.seat.graveyard.iter().enumerate() {
            let known = &table.cards[usize::from(*card)];
            if known.returns && pays(&known.cost, 0) && me.helped(&known.cost, 1) {
                offer(3, known.body.map_or(0.0, |b| b.power), Play::Return(at));
            }
        }
        for (line, _) in table
            .lines
            .iter()
            .zip(&me.done)
            .filter(|(l, done)| !**done && l.needs.len() > 1)
        {
            for need in me.missing(line) {
                for way in line.needs[need].ways.iter().filter(|w| w.finds.is_some()) {
                    let at = me.seat.hand.iter().position(|c| *c == way.card);
                    if let Some(at) = at.filter(|_| {
                        able(&table.cards[way.card as usize].cost)
                            && way.finds.is_some_and(|piece| self.maybe(q, piece))
                    }) {
                        offer(3, 0.0, Play::Find(at, *way));
                    }
                }
            }
        }
        for (card, _) in &me.seat.play {
            let known = &table.cards[*card as usize];
            // (its own mana goes with it)
            let itself = Cost {
                mana: 1,
                ..Cost::default()
            };
            if slow && known.wastes && self.frail(1 - q).is_some() && uses(&itself) {
                offer(1, 0.0, Play::Waste(*card));
            }
            if let Some(cost) = known.ties.map(|c| together(c, &itself)).filter(&uses) {
                let ties = |c: &&(u8, usize)| table.cards[c.0 as usize].ties.is_some();
                let tied = usize::from(it.tied);
                if slow
                    && tied
                        < me.seat
                            .play
                            .iter()
                            .filter(ties)
                            .count()
                            .min(it.seat.sources.len())
                {
                    offer(8, 0.0, Play::Tie(cost));
                }
            }
            if let Some((cost, life)) = known.ability.filter(|(c, _)| c.mana > 0 && uses(c)) {
                offer(if finishing { 0 } else { 7 }, life, Play::Use(cost, life));
            }
        }
        best.map(|(_, play)| play)
    }

    /// The land of `q` that can be destroyed and makes the most.
    fn frail(&self, q: usize) -> Option<u8> {
        let table = self.tables[q];
        let known = |c: &u8| &table.cards[*c as usize];
        let play = self.players[q].seat.play.iter().map(|(c, _)| *c);
        play.filter(|c| known(c).frail && known(c).makes.is_some())
            .max_by_key(|c| {
                let made = known(c).makes.unwrap_or_default();
                (made.made, made.colours.count_ones(), std::cmp::Reverse(*c))
            })
    }

    fn does(&mut self, q: usize, play: Play) {
        let (o, table) = (1 - q, self.tables[q]);
        let (at, target, way) = match play {
            Play::Use(cost, life) => {
                self.players[q].pay(&cost);
                self.hurts(q, life);
                return;
            }
            Play::Waste(card) => {
                let itself = Cost {
                    mana: 1,
                    ..Cost::default()
                };
                self.players[q].pay(&itself);
                self.players[q].goes(table, card);
                if let Some(land) = self.frail(o) {
                    self.players[o].goes(self.tables[o], land);
                }
                return;
            }
            Play::Tie(cost) => {
                self.players[q].pay(&cost);
                self.players[o].tied += 1;
                return;
            }
            Play::Open(at) => {
                let me = &mut self.players[q];
                let card = me.seat.hand.remove(at);
                me.pay(&table.cards[usize::from(card)].face.unwrap_or_default());
                if !self.countered(q) {
                    self.players[q].seat.locks.pop();
                }
                return;
            }
            Play::Return(at) => {
                let me = &mut self.players[q];
                let card = me.seat.graveyard.remove(at);
                me.pay(&table.cards[usize::from(card)].cost);
                if self.countered(q) {
                    self.players[q].seat.buries(card);
                } else {
                    self.players[q].arrives(table, card);
                }
                return;
            }
            Play::Cast(at, target) => (at, target, None),
            Play::Find(at, way) => (at, None, Some(way)),
        };
        let threat = target.is_none() && {
            let card = &table.cards[self.players[q].seat.hand[at] as usize];
            card.burn > 0.0
                || card.body.is_some_and(|b| b.power > 0.0)
                || way.is_some()
                || self.piece(q, self.players[q].seat.hand[at])
        };
        let me = &mut self.players[q];
        let card = me.seat.hand.remove(at);
        let known = &table.cards[card as usize];
        me.pay(&known.cost);
        me.pitch(table, known.cost.others);
        if threat && self.countered(q) {
            self.players[q].seat.buries(card);
            return;
        }
        self.players[q].arrives(table, card);
        if let Some(way) = way
            && let Some(piece) = way.finds
            && self.searched(q, piece)
        {
            let me = &mut self.players[q];
            me.seat.library = me.seat.library.saturating_sub(1);
            if way.to_play {
                me.arrives(table, piece);
            } else {
                me.seat.hand.push(piece);
            }
        }
        if known.opens && known.face.is_none() && target.is_none() {
            self.players[q].seat.locks.pop();
        }
        match (target, known.brake) {
            (Some(unit), _) => self.players[o].loses(self.tables[o], unit),
            (None, Some(Brake::Take)) => self.takes(o),
            _ => self.hurts(q, known.burn),
        }
        for _ in 0..known.mills {
            let seat = &mut self.players[q].seat;
            if seat.library == 0 {
                break;
            }
            seat.library -= 1;
            if let Some(card) = seat.top.pop().or_else(|| self.chance.draw(q)) {
                self.players[q].seat.buries(card);
            }
        }
        for _ in 0..known.draws {
            self.draw(q);
        }
    }

    /// The best card of `o`'s hand is discarded: a counterspell, a piece, then the strongest.
    fn takes(&mut self, o: usize) {
        let table = self.tables[o];
        let hand = &self.players[o].seat.hand;
        let best = (0..hand.len())
            .filter(|at| !table.cards[hand[*at] as usize].land)
            .max_by(|a, b| {
                let worth = |at: &usize| {
                    let c = &table.cards[hand[*at] as usize];
                    let first =
                        matches!(c.brake, Some(Brake::Counter { .. })) || self.piece(o, hand[*at]);
                    (first, c.burn + c.body.map_or(0.0, |b| b.power))
                };
                let (a, b) = (worth(a), worth(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
        if let Some(at) = best {
            let seat = &mut self.players[o].seat;
            let card = seat.hand.remove(at);
            seat.buries(card);
        }
    }

    /// Whether the burn it can pay for and its attack take all that is left.
    fn finishes(&self, q: usize, attacks: bool) -> bool {
        let (me, it, table) = (&self.players[q], &self.players[1 - q], self.tables[q]);
        let able: Vec<Unit> = me
            .seat
            .units
            .iter()
            .filter(|u| attacks && may_attack(u, me.turn))
            .copied()
            .collect();
        let left = it.seat.life - fight(&able, &it.seat.units, f64::INFINITY).through;
        if left <= 0.0 {
            return true;
        }
        let mut burns: Vec<&Card> = me
            .seat
            .hand
            .iter()
            .map(|c| &table.cards[*c as usize])
            .filter(|c| c.burn > 0.0)
            .collect();
        burns.sort_by(|a, b| {
            let rate = |c: &Card| c.burn / f64::from(c.cost.mana.max(1));
            rate(b).total_cmp(&rate(a))
        });
        let (mut mana, mut dealt) = (me.mana, 0.0);
        for card in burns {
            if mana.pays(&card.cost, 0) {
                mana.pay(&card.cost);
                dealt += card.burn;
            }
        }
        dealt > 0.0 && dealt >= left
    }

    /// Who attacks: as few stay at home as let the attack win the race of the two boards as they stand; when no number does, as
    /// many as hold the longest. A creature that attacks is tapped in the other's turn.
    fn attack(&mut self, q: usize, finishing: bool) {
        let (me, it) = (&self.players[q], &self.players[1 - q]);
        let mut able: Vec<usize> = (0..me.seat.units.len())
            .filter(|i| may_attack(&me.seat.units[*i], me.turn))
            .collect();
        if able.is_empty() {
            return;
        }
        let units = |of: &[usize]| of.iter().map(|i| me.seat.units[*i]).collect::<Vec<Unit>>();
        // (the strongest attack; what a line does each turn always does)
        able.sort_by(|a, b| {
            let body = |i: &usize| me.seat.units[*i].body;
            body(b)
                .apart
                .cmp(&body(a).apart)
                .then(body(b).power.total_cmp(&body(a).power))
        });
        let mut best: Option<(f64, usize)> = None;
        let always = able
            .iter()
            .filter(|i| me.seat.units[**i].body.apart)
            .count();
        for stay in 0..=able.len() - always {
            let out = &able[..able.len() - stay];
            let through = fight(&units(out), &it.seat.units, it.seat.life).through;
            let mine = clock(through, it.seat.life);
            let home: Vec<Unit> = (0..me.seat.units.len())
                .filter(|i| !out.contains(i))
                .map(|i| me.seat.units[i])
                .collect();
            let next: Vec<Unit> = it
                .seat
                .units
                .iter()
                .map(|u| Unit {
                    tapped: false,
                    ..*u
                })
                .collect();
            let theirs = clock(fight(&next, &home, me.seat.life).through, me.seat.life);
            if mine <= theirs || finishing {
                best = Some((theirs, stay));
                break;
            }
            if best.is_none_or(|(known, _)| theirs > known) {
                best = Some((theirs, stay));
            }
        }
        let stay = best.map_or(0, |(_, stay)| stay);
        able.truncate(able.len() - stay);
        let found = fight(&units(&able), &it.seat.units, it.seat.life);
        // (who would only die stays, unless the others then get less through)
        let kept: Vec<usize> = able
            .iter()
            .enumerate()
            .filter(|(n, _)| !found.wasted.contains(n))
            .map(|(_, i)| *i)
            .collect();
        let fewer = fight(&units(&kept), &it.seat.units, it.seat.life);
        let (out, found) = if fewer.through >= found.through {
            (kept, fewer)
        } else {
            (able, found)
        };
        let (tables, mut lost) = (self.tables, found.dead);
        for i in &out {
            self.players[q].seat.units[*i].tapped = !self.players[q].seat.units[*i].body.apart;
        }
        let mut mine: Vec<usize> = lost[0].iter().map(|n| out[*n]).collect();
        mine.sort_unstable();
        lost[1].sort_unstable();
        mine.iter()
            .rev()
            .for_each(|i| self.players[q].loses(tables[q], *i));
        lost[1]
            .iter()
            .rev()
            .for_each(|i| self.players[1 - q].loses(tables[1 - q], *i));
        self.hurts(q, found.through);
    }

    /// A turn of `q`; the side that has won by its end.
    pub(super) fn turn(&mut self, q: usize, begins: Begins) -> Option<usize> {
        let me = &mut self.players[q];
        me.turn += 1;
        self.taken[q].push(0.0);
        match begins {
            Begins::Turn => {
                me.seat.units.iter_mut().for_each(|u| u.tapped = false);
                let mut sources = me.seat.sources.clone();
                sources.sort_by_key(|s| std::cmp::Reverse((s.made, s.colours.count_ones())));
                me.mana = Mana::of(&sources[usize::from(me.tied).min(sources.len())..]);
                me.tied = 0;
                me.drops = 1 + me
                    .seat
                    .play
                    .iter()
                    .map(|(c, _)| self.tables[q].cards[*c as usize].drops)
                    .sum::<u8>();
                if !self.draw(q) {
                    return Some(1 - q);
                }
            }
            Begins::Main { drops } | Begins::After { drops } => {
                me.mana = Mana::of(&me.seat.ready);
                me.drops = drops;
            }
        }
        let mut finishing = false;
        let attacks = !matches!(begins, Begins::After { .. });
        // (each play takes a card of the hand or mana: this ends)
        loop {
            finishing = finishing || self.finishes(q, attacks);
            if !self.line(q) && !self.land(q) {
                let Some(play) = self.choose(q, finishing) else {
                    break;
                };
                self.does(q, play);
            }
            if let Some(winner) = self.over() {
                return Some(winner);
            }
        }
        if attacks {
            self.attack(q, finishing);
        }
        self.over()
    }
}

fn may_attack(unit: &Unit, turn: usize) -> bool {
    !unit.tapped && unit.body.power > 0.0 && (unit.since < turn || unit.body.haste)
}

type Cell = Vec<(End, f64, [Vec<f64>; 2])>;

impl Duel<'_> {
    fn play<C: Chance>(&self, stances: [Stance; 2], chance: C) -> (End, [Vec<f64>; 2], C) {
        let player = |q: usize| Player {
            seat: self.seats[q].clone(),
            mana: Mana::of(&self.seats[q].ready),
            stance: stances[q],
            turn: 0,
            drops: 0,
            done: vec![false; self.tables[q].lines.len()],
            tied: 0,
        };
        let mut game = Game {
            tables: self.tables,
            players: [player(0), player(1)],
            chance,
            turns: self.turns,
            taken: [vec![], vec![]],
        };
        for q in 0..2 {
            for _ in 0..self.seats[q].hidden {
                let card = game.chance.draw(q);
                game.players[q].seat.hand.extend(card);
            }
        }
        let mut begins = self.begins;
        for t in 0..self.turns {
            for q in [self.first, 1 - self.first] {
                if let Some(winner) = game.turn(q, begins) {
                    // (the other's turn t came before it, or not yet)
                    return (Some((winner, t)), game.taken, game.chance);
                }
                begins = Begins::Turn;
            }
        }
        (None, game.taken, game.chance)
    }

    /// The stances open to a side: one is enough for a deck that slows nobody.
    pub(super) fn stances(&self, q: usize) -> &'static [Stance] {
        let (table, seat) = (self.tables[q], self.seats[q]);
        let held = seat.hand.iter().chain(seat.play.iter().map(|(c, _)| c));
        let held = held.map(|c| *c as usize);
        let may = seat
            .pool
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(c, _)| c);
        if held.chain(may).any(|c| {
            let card = &table.cards[c];
            card.brake.is_some() || card.wastes || card.ties.is_some()
        }) {
            &STANCES
        } else {
            &STANCES[..1]
        }
    }

    /// The race over every draw; None past `most` of them.
    pub fn exact(&self, most: usize) -> Option<Race> {
        self.read(|stances| {
            let mut cell: Cell = vec![];
            let mut path = vec![];
            loop {
                let listed = Listed {
                    pools: [self.seats[0].pool.clone(), self.seats[1].pool.clone()],
                    path,
                    at: 0,
                    weight: 1.0,
                };
                let (end, taken, listed) = self.play(stances, listed);
                cell.push((end, listed.weight, taken));
                path = listed.path;
                if cell.len() > most {
                    return None;
                }
                if !next_path(&mut path) {
                    return Some(cell);
                }
            }
        })
    }

    fn read(&self, cell: impl Fn([Stance; 2]) -> Option<Cell>) -> Option<Race> {
        self.chosen(|stances| Some(self.gathered(&cell(stances)?)))
    }

    /// The game of the two stances, each pair of them read by `cell`.
    pub(super) fn chosen(&self, cell: impl Fn([Stance; 2]) -> Option<Race>) -> Option<Race> {
        let ways = [self.stances(0), self.stances(1)];
        let mut cells: Vec<Vec<Race>> = vec![];
        for mine in ways[0] {
            let mut row = vec![];
            for theirs in ways[1] {
                row.push(cell([*mine, *theirs])?);
            }
            cells.push(row);
        }
        let values: Vec<Vec<f64>> = cells
            .iter()
            .map(|row| row.iter().map(|r| r.value(0)).collect())
            .collect();
        let [mine, theirs] = settled(&values);
        let mut parts = vec![];
        for (i, row) in cells.iter().enumerate() {
            for (j, race) in row.iter().enumerate() {
                if mine[i] * theirs[j] > 0.0 {
                    parts.push((mine[i] * theirs[j], race));
                }
            }
        }
        let mut out = Race::mixed(&parts);
        out.slows = [mine[1], theirs[1]];
        // (the game of the lowest values, and of the highest: that of the true ones is in between, whatever the stances then are)
        if out.unseen > 0.0 {
            let side = |high: bool| {
                let of = |r: &Race| {
                    let (low, top) = r.interval(0);
                    if high { top } else { low }
                };
                let values: Vec<Vec<f64>> = cells
                    .iter()
                    .map(|row| row.iter().map(of).collect())
                    .collect();
                let [p, q] = settled(&values);
                let each = values.iter().zip(p);
                each.map(|(row, p)| p * row.iter().zip(q).map(|(v, q)| v * q).sum::<f64>())
                    .sum::<f64>()
            };
            let value = out.value(0);
            out.more = [side(true) - value, value - side(false)];
        }
        if let Some((_, most)) = parts.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
            out.speed = most.speed.clone();
        }
        Some(out)
    }

    fn gathered(&self, cell: &Cell) -> Race {
        let mut out = Race {
            first: [vec![0.0; self.turns], vec![0.0; self.turns]],
            ..Race::default()
        };
        for (end, weight, _) in cell {
            match end {
                Some((side, turn)) => out.first[*side][*turn] += weight,
                None => out.open += weight,
            }
        }
        {
            for side in 0..2 {
                out.speed[side] = (0..self.turns)
                    .map_while(|t| {
                        let seen: Vec<(f64, f64)> = cell
                            .iter()
                            .filter_map(|(_, w, taken)| Some((*taken[side].get(t)?, *w)))
                            .collect();
                        (!seen.is_empty()).then(|| spread(seen))
                    })
                    .collect();
            }
        }
        out
    }
}

/// Of these numbers and their weights: the least, the tenth, the middle, the ninth tenth, the most.
pub(super) fn spread(mut seen: Vec<(f64, f64)>) -> [f64; 5] {
    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    let all: f64 = seen.iter().map(|(_, w)| w).sum();
    [0.0, 0.1, 0.5, 0.9, 1.0].map(|part| {
        let mut sum = 0.0;
        let found = seen.iter().find(|(_, w)| {
            sum += w;
            sum >= part * all - 1e-12
        });
        found.or(seen.last()).map_or(0.0, |(v, _)| *v)
    })
}

/// How often each player of a game of two choices each at most goes for each of them, best play on both sides: `values` are the
/// first one's.
pub(super) fn settled(values: &[Vec<f64>]) -> [[f64; 2]; 2] {
    let (rows, columns) = (values.len(), values[0].len());
    let worst = |i: usize| values[i].iter().copied().fold(f64::INFINITY, f64::min);
    let best = |j: usize| {
        values
            .iter()
            .map(|row| row[j])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let i = (0..rows)
        .rev()
        .max_by(|a, b| worst(*a).total_cmp(&worst(*b)))
        .unwrap_or(0);
    let j = (0..columns)
        .rev()
        .min_by(|a, b| best(*a).total_cmp(&best(*b)))
        .unwrap_or(0);
    let pure = |k: usize| if k == 0 { [1.0, 0.0] } else { [0.0, 1.0] };
    if worst(i) >= best(j) - 1e-12 {
        return [pure(i), pure(j)];
    }
    let (a, b, c, d) = (values[0][0], values[0][1], values[1][0], values[1][1]);
    let sum = a - b - c + d;
    let (p, q) = ((d - c) / sum, (d - b) / sum);
    [[p, 1.0 - p], [q, 1.0 - q]]
}
