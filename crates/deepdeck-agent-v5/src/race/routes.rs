//! When a side wins, read from what its routes still need: no turn is played, no card drawn.
//!
//! A route is a list of needs, each a minimum: what is left over of one pays for no other, and what no route uses is worth
//! nothing. A line needs its pieces and their mana, all together: nothing, then all at once, and what it repeats after is not
//! counted. The attack needs threats early enough: each its own mana in one turn, its colours, the creatures and graveyard cards
//! that pay for it. The time is the renewals of the side (untap, draw, a land to play).
//!
//! The cards a side will have seen by its renewal n are counted by classes, lands, each threat, pieces and the rest, with their
//! exact odds (hypergeometric), and all its routes are read on the same cards. The threats are taken best first: the chance that
//! the best one seen is this one, times what it leads to. A threat that cannot be cast in this position is a blank card.
//!
//! An answer is an exchange (`Trade`): it takes something of the other side (a card on its way or in play, a land, the mana of a
//! turn) and costs its own player something (mana, other cards, a land). Both arrivals are then read again from what is left:
//! nothing says what an answer is worth. Those the other side has not shown are ranked too, the worst for this side first, with
//! the exact odds that it has seen them. What has several uses has the best of them for its player (`Plan`).
//!
//! Neither side plans on what it does not see. The other side's plan is the best against the hand it may think I hold, any of my
//! unseen cards as likely as any other (`unseen`); I then answer that plan with the hand I have. Mine is made against its hidden
//! cards, counted the same way.
//!
//! Estimates, and no bounds: the likeliest ways to draw are told apart card by card and the rest of each comes at its middle
//! place; cards that draw or look are so many cards more, taken from the rest of the library even when its top is known; what the answers and the looks still to draw will cost is the mana they cost on average; two colours
//! still missing are found independently; a creature that grows with the graveyard does so at its expected pace; both sides'
//! times are put together as if neither depended on the other. Not read at all: abilities that take life, planeswalkers, what
//! kills a piece of a line, what protects a threat.

use super::bits::{Bits, fields, key};
use super::duel::{
    Begins, Body, Brake, Card, Cost, Grown, Growth, Line, Need, Seat, Table, Unit, When,
};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// The renewals read at most, and the share nobody has won that is small enough to stop.
pub const MOST: usize = 16;
pub(super) const SMALL: f64 = 0.02;
/// The classes of cards told apart, the best first: the others are blank.
const CLASSES: usize = 8;
/// The ways to draw told apart, the likeliest first, for a side's threats and for the other's answers: what a value is made of,
/// what settles two plans that are near each other, and what is enough to leave the others out.
const FINE: (usize, usize) = (48, 100);
const NEAR: (usize, usize) = (48, 16);
const ROUGH: (usize, usize) = (12, 6);
/// Two plans nearer than this on the rough reading are compared on the fine one.
const CLOSE: f64 = 0.06;
const EVENTS: usize = 14;
/// The answers of one way at most.
const DRAWN: usize = 6;
/// The threats of one way, and the answers to them, at most.
const HITS: usize = 24;
const TRADES: usize = 24;
/// What is not worth telling apart.
const RARE: f64 = 2e-3;
/// What a whole race survived is worth beside a win: only to tell apart what the race itself leaves equal.
pub(super) const LATER: f64 = 1e-3;
/// The renewal a side that held everything back attacks on.
const WAIT: usize = MOST / 2;
pub(super) const NEVER: u8 = 100;
const NOBODY: u8 = u8::MAX;

/// What a side does with the cards that have several uses. The best for it is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    /// The first card that can opens what is closed.
    opens: bool,
    /// By place in the hand: this one is not used as an answer. Burn goes at the player, a creature is the threat it is.
    kept: u32,
    /// By rank among its cards: this permanent is not used against the other side. A land then only makes its mana.
    idle: u64,
    /// Cards that draw or look are paid for first.
    digs: bool,
    /// The answers still to draw are cast as answers, before its threats. Off: those that cost mana are not, and its threats have
    /// that mana.
    fights: bool,
    /// Its creatures block: 0 none, 1 those in play, 2 all of them, 3 all of them until renewal `WAIT`; the others attack.
    holds: u8,
}
const FIRST: Plan = Plan {
    opens: false,
    kept: 0,
    idle: 0,
    digs: true,
    fights: true,
    holds: 0,
};

/// What takes the life.
#[derive(Clone, Copy, Debug)]
struct Threat {
    /// Its rank among its side's cards, `NOBODY` for what is no card.
    card: u8,
    cost: Cost,
    body: Option<Body>,
    burn: f64,
    mills: u8,
    grows: Option<Growth>,
    grown: Option<Grown>,
    /// In play already.
    there: bool,
    /// The colours it needs that no land gives yet, by rank in `Sheet::short`.
    wants: u8,
    /// It takes no life, but a blocker no tougher than this out of the way, none of these cards.
    clears: Option<(f64, u64)>,
}
const BLANK: Threat = Threat {
    card: NOBODY,
    cost: Cost {
        mana: 0,
        pips: [0; 5],
        others: 0,
        life: 0,
        helpers: 0,
        creatures: 0,
        lands: 0,
    },
    body: None,
    burn: 0.0,
    mills: 0,
    grows: None,
    grown: None,
    there: false,
    wants: 0,
    clears: None,
};

/// What a threat takes by each renewal, by the one it came on: `[came][by]`.
#[derive(Debug)]
struct Pace {
    dealt: Vec<[f64; MOST]>,
    /// Its body when it has just come, and on the next turn.
    bodies: Vec<[Body; 2]>,
}

/// An exchange: what it takes from the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trade {
    /// A spell on its way, a creature in play, a card held, a land.
    stack: bool,
    board: bool,
    held: bool,
    land: bool,
    /// Only a body no tougher than this, and none of these cards.
    upto: f64,
    misses: u64,
    /// Nothing, when its player pays so much more.
    unless: Option<u8>,
    /// What it takes goes back to the hand: only its mana and its time are gone.
    back: bool,
    /// It stands in the way of one attacker.
    wall: Option<(Body, u8)>,
    /// Once only, before it attacks itself; or until this renewal.
    once: bool,
    until: u8,
    /// One attacker does nothing, turn after turn.
    pin: bool,
    /// All of these cards at once, by rank under 64.
    sweep: u64,
    /// Each creature costs its player so much more a turn.
    rent: u8,
    /// The first renewal it can be there.
    late: u8,
    /// It takes another card with it that is not known to be there; from the renewal `dear` on its mana pays instead.
    pitch: bool,
    dear: u8,
    /// Its own card can pay so for another.
    feeds: bool,
}
const NOTHING: Trade = Trade {
    stack: false,
    board: false,
    held: false,
    land: false,
    upto: f64::INFINITY,
    misses: 0,
    unless: None,
    back: false,
    wall: None,
    once: false,
    until: MOST as u8,
    pin: false,
    sweep: 0,
    rent: 0,
    late: 0,
    pitch: false,
    dear: NEVER,
    feeds: false,
};

/// One way the other side's answers may be, and its odds.
#[derive(Clone, Default)]
struct World {
    odds: f64,
    trades: Vec<Trade>,
    toll: Toll,
}

/// What answers cost the other side in mana: more for its first spell; by renewal, the lands gone and what each creature costs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Toll {
    tax: u8,
    gone: [u8; MOST],
    rent: [u8; MOST],
}

/// A line to the win: the cards that meet each need still open, and what it costs.
#[derive(Debug)]
struct Way {
    needs: Vec<u64>,
    mana: f64,
    /// The renewals between the last piece and the win.
    late: usize,
    /// The cards that replace the piece hardest to find again, once countered.
    again: u64,
}

/// What puts a card in the graveyard for a line.
#[derive(Clone, Copy)]
enum By {
    There,
    Held(u8),
    /// One of these cards, by rank under 64.
    Drawn(u64),
}

/// What the other side stops things with.
#[derive(Debug, Default)]
struct Answers {
    known: Vec<Trade>,
    /// Still to draw: the exchange, its copies, what it costs.
    drawn: Vec<(Trade, usize, u8)>,
    /// The cards that are no answer and can be the other one an answer takes: those held, and the copies still to draw.
    feeds: (u8, usize),
    size: usize,
    hidden: usize,
    /// The mana it has, before its next lands.
    lands: f64,
    /// By how many of its renewals it is behind the side it answers, and the draws it makes before that side's first turn.
    after: usize,
    early: usize,
}

/// What an exchange takes from each hit by a renewal, and the most of these; and the same for each kind of exchange and renewal.
type Loss = ([f64; HITS], f64);
struct Losses {
    /// The play they are read for: the rows of the others are stale.
    play: usize,
    rows: Vec<(usize, Loss)>,
}
static NO_LOSS: Loss = ([0.0; HITS], 0.0);

/// A threat once it is played: which, and when it comes.
#[derive(Clone, Copy, PartialEq)]
struct Hit {
    of: usize,
    from: usize,
    /// The renewal it is there no more.
    to: usize,
}

#[derive(Debug)]
struct Sheet {
    life: f64,
    /// The mana of its lands, and of its first renewal when that one has begun.
    lands: f64,
    now: Option<f64>,
    /// The lands it may still play in its first renewal, and those it holds, by the mana they make, the most first.
    drops: usize,
    held_lands: Vec<u8>,
    /// What it pays beside its threats: how much, from which renewal on; and each turn.
    spent: Vec<(u8, usize)>,
    each_turn: [u8; MOST],
    /// The lands it plays for something else than their mana, first; and what each of its creatures costs it a turn.
    apart_lands: usize,
    rent: [u8; MOST],
    /// The threats in play and held, then one of each class still to draw, the best first; and how each goes.
    threats: Vec<Threat>,
    paces: Vec<Pace>,
    known: usize,
    /// By class still to draw, its copies.
    classes: Vec<usize>,
    ways: Vec<Way>,
    /// Colours short: which, and how many lands that make it are missing.
    short: Vec<(usize, usize)>,
    /// The lands to draw by the colours short they make, and their copies.
    lands_left: Vec<(u8, usize)>,
    land_copies: usize,
    /// By renewal, the cards of the pool seen, and those of them it could take.
    sees: [usize; MOST],
    takes: [usize; MOST],
    pool: Vec<u8>,
    size: usize,
    hidden: usize,
    /// Cards seen more, and taken: once, less those given up, and for each card drawn; the mana the pool costs beside threats.
    more: (f64, f64),
    each: (f64, f64),
    drain: f64,
    yard: f64,
    /// The share of the pool that goes to the graveyard once used.
    fills: f64,
    locked: bool,
    /// The draw steps behind it or known, and whether its attack is behind it.
    drawn_steps: usize,
    attacked: bool,
    answers: Answers,
    /// How many ways to draw are told apart.
    apart: (usize, usize),
}

fields! {
    Threat { card, cost, body, burn, mills, grows, grown, there, wants, clears }
    Pace { dealt, bodies }
    Trade { stack, board, held, land, upto, misses, unless, back, wall, once, until, pin, sweep, rent, late, pitch, dear, feeds }
    Toll { tax, gone, rent }
    Way { needs, mana, late, again }
    Answers { known, drawn, feeds, size, hidden, lands, after, early }
    Sheet { life, lands, now, drops, held_lands, spent, each_turn, apart_lands, rent, threats, paces, known, classes, ways, short, lands_left, land_copies, sees, takes, pool, size, hidden, more, each, drain, yard, fills, locked, drawn_steps, attacked, answers, apart }
}

/// The share of the renewals read before this side arrives.
pub(super) fn lasts(hazard: &[f64; MOST]) -> f64 {
    let left = hazard.iter().scan(1.0, |left, h| {
        *left *= 1.0 - h;
        Some(*left)
    });
    left.sum::<f64>() / MOST as f64
}

fn chosen(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}
/// The chance of `hits` among `seen` cards of `size` that hold `copies`.
pub(super) fn odds(copies: usize, size: usize, seen: usize, hits: usize) -> f64 {
    if hits > copies || hits > seen || seen - hits > size - copies {
        return 0.0;
    }
    chosen(copies, hits) * chosen(size - copies, seen - hits) / chosen(size, seen)
}
pub(super) fn none(copies: usize, size: usize, seen: usize) -> f64 {
    // (one factor a card seen or a copy, whichever is the fewest)
    let (few, many) = (copies.min(seen), copies.max(seen));
    (0..few).fold(1.0, |all, i| {
        all * (size.saturating_sub(many + i)) as f64 / (size - i) as f64
    })
}
pub(super) fn copies_of(pool: &[u8], cards: u64) -> usize {
    let of = pool.iter().take(64).enumerate();
    of.filter(|(c, _)| cards >> c & 1 == 1)
        .map(|(_, n)| usize::from(*n))
        .sum()
}
fn has(mask: u64, card: u8) -> bool {
    card < 64 && mask >> card & 1 == 1
}

pub(super) fn castable(card: &Card) -> bool {
    card.cost.mana < NEVER
}
/// A creature that takes something as it comes: the exchange costs no more than the creature does.
fn both(card: &Card) -> bool {
    card.body.is_some() && card.sends.is_none() && castable(card)
}
/// What a card of the hand takes from the other side, and what that costs.
fn trade(card: &Card) -> Option<(Trade, Cost)> {
    if let Some(cost) = card.sends {
        let back = Trade {
            board: true,
            back: true,
            ..NOTHING
        };
        return Some((back, cost));
    }
    let found = match card.brake.filter(|_| castable(card))? {
        Brake::Counter { unless } => Trade {
            stack: true,
            unless,
            ..NOTHING
        },
        Brake::Kill { upto } => Trade {
            board: true,
            upto,
            ..NOTHING
        },
        Brake::Take => Trade {
            held: true,
            ..NOTHING
        },
    };
    let (misses, pitch) = (card.misses, card.cost.others > 0);
    let found = Trade {
        misses,
        pitch,
        ..found
    };
    Some((found, card.cost))
}
/// The same for a card still to draw: what may be a threat instead is one.
fn to_come(card: &Card, plan: Plan) -> Option<(Trade, Cost)> {
    let used = |cost: Cost| card.sends.is_none() && (plan.fights || cost.mana == 0);
    trade(card).filter(|(_, cost)| used(*cost))
}
/// The cards that can be the other ones an answer takes.
fn fits(card: &Card) -> u64 {
    if card.fits == 0 { u64::MAX } else { card.fits }
}
/// An answer of the hand: its place, what it takes, what it costs, and the places of the other cards it takes.
struct Paid {
    at: usize,
    trade: Trade,
    cost: Cost,
    with: Vec<usize>,
}
/// The answers of the hand its player can pay for: with the cards that do the least here among those that fit, else with mana. One
/// that takes a card nobody named waits for it (`Trade::pitch`).
fn payments(table: &Table, seat: &Seat, plan: Plan) -> Vec<Paid> {
    let card = |at: usize| &table.cards[usize::from(seat.hand[at])];
    let opening = opener(table, &seat.hand, plan);
    let is = |at: usize| Some(at) != opening && used(plan, at) && trade(card(at)).is_some();
    let worth = |at: usize| {
        let known = card(at);
        let rate = known.burn + known.body.map_or(0.0, |b| b.power);
        (known.land, is(at), rate + f64::from(known.sees))
    };
    let mut gone = vec![false; seat.hand.len()];
    let mut out = vec![];
    for at in 0..seat.hand.len() {
        if gone[at] || !is(at) {
            continue;
        }
        let Some((found, cost)) = trade(card(at)) else {
            continue;
        };
        let others = usize::from(cost.others);
        let of = |i: &usize| {
            *i != at && !gone[*i] && Some(*i) != opening && has(fits(card(at)), seat.hand[*i])
        };
        let mut with: Vec<usize> = (0..seat.hand.len()).filter(of).collect();
        with.sort_by(|a, b| {
            let (a, b) = (worth(*a), worth(*b));
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        });
        let (trade, cost, with) = if with.len() >= others {
            with.truncate(others);
            let pitch = false;
            (Trade { pitch, ..found }, cost, with)
        } else if let Some(full) = card(at).full {
            let pitch = false;
            (Trade { pitch, ..found }, full, vec![])
        } else if seat.hidden > 0 {
            (found, cost, vec![])
        } else {
            continue;
        };
        gone[at] = true;
        for i in &with {
            gone[*i] = true;
        }
        out.push(Paid {
            at,
            trade,
            cost,
            with,
        });
    }
    out
}
/// What a permanent takes from the other side for as long as it is there, or as it goes; and the mana that costs, its own apart.
/// Of what it may destroy all at once, the most power among these creatures.
fn grips(card: &Card, units: &[Unit]) -> Option<(Trade, u8)> {
    if card.wastes || card.ties.is_some() {
        let land = Trade {
            land: true,
            ..NOTHING
        };
        return Some((land, card.ties.map_or(0, |c| c.mana)));
    }
    if let Some((cost, misses)) = card.pins {
        let pin = Trade {
            pin: true,
            misses,
            ..NOTHING
        };
        return Some((pin, cost.mana));
    }
    if card.rent > 0 {
        let rent = card.rent;
        return Some((Trade { rent, ..NOTHING }, 0));
    }
    let power = |hits: u64| -> f64 {
        let of = units.iter().filter(|u| has(hits, u.card.unwrap_or(NOBODY)));
        of.map(|u| u.body.power).sum()
    };
    let best = card.sweeps.iter().map(|s| (power(s.hits), s));
    let best = best.max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.before.cmp(&a.1.before)))?;
    let (_, sweep) = Some(best).filter(|(power, _)| *power > 0.0)?;
    let all = Trade {
        sweep: sweep.hits,
        ..NOTHING
    };
    Some((all, sweep.mana.saturating_add(sweep.before)))
}
/// It has a use beside its mana that its player may leave out.
fn special(card: &Card) -> bool {
    card.stays
        && (card.wastes || card.ties.is_some() || card.pins.is_some() || !card.sweeps.is_empty())
        || card.land && card.rent > 0
}
fn idle(plan: Plan, card: u8) -> bool {
    has(plan.idle, card)
}
/// `all`: a creature that takes no life counts too, for what it pays.
fn threat(card: &Card, rank: usize, all: bool) -> Option<Threat> {
    let body = card.body.filter(|b| {
        all || b.power > 0.0 || card.mills > 0 || card.grows.is_some() || card.grown.is_some()
    });
    (castable(card) && !card.land && (body.is_some() || card.burn > 0.0)).then(|| Threat {
        card: u8::try_from(rank).unwrap_or(NOBODY),
        cost: card.cost,
        body,
        burn: card.burn.max(0.0),
        mills: card.mills,
        grows: card.grows,
        grown: card.grown,
        ..BLANK
    })
}

/// The rank of the card a plan opens with.
fn opener(table: &Table, hand: &[u8], plan: Plan) -> Option<usize> {
    let at = hand.iter().position(|c| table.cards[usize::from(*c)].opens);
    at.filter(|_| plan.opens)
}
fn used(plan: Plan, at: usize) -> bool {
    plan.kept >> at.min(31) & 1 == 0
}

impl Answers {
    fn new(
        table: &Table,
        (seat, against): (&Seat, &Seat),
        plan: Plan,
        (after, early): (usize, usize),
        // (it has a land to play before the other side's first renewal)
        drops: bool,
    ) -> Self {
        let lands: f64 = seat.sources.iter().map(|s| f64::from(s.made)).sum();
        let mut out = Self {
            size: seat.pool.iter().map(|n| usize::from(*n)).sum(),
            hidden: seat.hidden,
            lands,
            after,
            early,
            ..Self::default()
        };
        let card = |c: u8| &table.cards[usize::from(c)];
        let late = |mana: u8| (f64::from(mana) - lands).clamp(0.0, 90.0) as u8;
        // (one that attacks can block before: what is there or has just come is not tapped yet)
        let wall = |body: Body, card: u8, late: u8, stays: u8| Trade {
            wall: Some((body, card)),
            once: plan.holds < stays,
            until: if plan.holds == 3 { WAIT + after } else { MOST } as u8,
            late: late + after as u8,
            ..NOTHING
        };
        let there = seat.units.iter().filter(|u| !u.body.apart);
        let there = there.filter(|u| plan.holds > 0 || after > 0 && !u.tapped);
        out.known.extend(there.map(|u| Trade {
            late: 0,
            ..wall(u.body, u.card.unwrap_or(NOBODY), 0, 1)
        }));
        // (the mana left for it once its own is not made; what grows first takes a turn more)
        let ready = |known: &Card, mana: u8| -> u8 {
            let own = known.makes.map_or(0.0, |m| f64::from(m.made));
            let left = (lands - own).max(1.0);
            ((f64::from(mana) / left).ceil() - 1.0).clamp(0.0, 90.0) as u8
        };
        for (c, _) in &seat.play {
            let known = card(*c);
            let used = known.rent > 0 || !idle(plan, *c);
            let found = grips(known, &against.units).filter(|_| used);
            out.known.extend(found.map(|(found, mana)| Trade {
                late: ready(known, mana),
                ..found
            }));
        }
        let mut next = after as u8 + u8::from(!drops && after == 0);
        let opening = opener(table, &seat.hand, plan);
        let paid = payments(table, seat, plan);
        let pitched = |c: &Card| trade(c).is_some_and(|(t, _)| t.pitch);
        let pool = seat.pool.iter().enumerate().filter(|(_, n)| **n > 0);
        let all = pool.map(|(c, _)| &table.cards[c]);
        let all = all.chain(seat.hand.iter().map(|c| card(*c)));
        let paying = all
            .filter(|c| pitched(c))
            .fold(0u64, |all, c| all | fits(c));
        for (i, c) in seat.hand.iter().enumerate() {
            let known = card(*c);
            if Some(i) == opening || paid.iter().any(|p| p.with.contains(&i)) {
                continue;
            }
            if let Some(p) = paid.iter().find(|p| p.at == i) {
                let late = late(p.cost.mana);
                out.known.push(Trade { late, ..p.trade });
                continue;
            }
            if has(paying, *c) {
                out.feeds.0 += 1;
            }
            if let Some(body) = known
                .body
                .filter(|b| !b.apart && !known.land && castable(known))
            {
                out.known.push(wall(body, *c, late(known.cost.mana), 2));
            }
            // (one land a turn)
            let found = grips(known, &against.units).filter(|_| !idle(plan, *c));
            let found = found.filter(|_| known.land || castable(known));
            if let Some((found, mana)) = found {
                let soon = if known.land {
                    next += 1;
                    next - 1
                } else {
                    late(known.cost.mana)
                };
                let late = soon.max(late(mana));
                out.known.push(Trade { late, ..found });
            }
        }
        for (c, n) in seat.pool.iter().enumerate().filter(|(_, n)| **n > 0) {
            let known = &table.cards[c];
            // (what may be a threat instead is one)
            let found = to_come(known, plan);
            let found = found
                .or_else(|| {
                    let used = !idle(plan, u8::try_from(c).unwrap_or(NOBODY));
                    let known_cost = known.cost.mana;
                    let (found, mana) = grips(known, &against.units)
                        .filter(|_| used && (known.land || castable(known)))?;
                    let cost = Cost {
                        mana: known_cost.max(mana),
                        ..Cost::default()
                    };
                    Some((found, cost))
                })
                .or_else(|| {
                    let body = known.body.filter(|_| !known.land)?;
                    castable(known).then_some((
                        wall(body, u8::try_from(c).unwrap_or(NOBODY), 0, 2),
                        known.cost,
                    ))
                });
            let feeds = c < 64 && paying >> c & 1 == 1;
            let body = found.is_none_or(|(t, _)| t.wall.is_some());
            if feeds && body {
                out.feeds.1 += usize::from(*n);
            }
            let Some((found, cost)) = found else { continue };
            let feeds = feeds && !body;
            let dear = known.full.filter(|_| found.pitch);
            let found = Trade {
                feeds,
                dear: dear.map_or(NEVER, |full| late(full.mana)),
                ..found
            };
            // (the same exchange at the same price is one class)
            let same = out
                .drawn
                .iter_mut()
                .find(|(t, _, mana)| *t == found && *mana == cost.mana);
            match same {
                Some((_, copies, _)) => *copies += usize::from(*n),
                None => out.drawn.push((found, usize::from(*n), cost.mana)),
            }
        }
        out
    }
}

impl Answers {
    /// These answers with what pays for the first one that takes another card with it: a card that is no answer, at its exact
    /// odds among the others seen; else another answer that fits; else its mana, once there is enough.
    fn paid(&self, trades: Vec<Trade>, sees: &[usize; MOST]) -> Vec<(f64, Vec<Trade>)> {
        let takes = |t: &Trade| t.pitch && t.late < t.dear;
        let Some(at) = trades.iter().position(takes).filter(|_| self.feeds.0 == 0) else {
            return vec![(1.0, trades)];
        };
        let late = trades[at].late;
        let answers = |t: &&Trade| t.wall.is_none() && t.late <= late;
        let drawn = trades.iter().skip(self.known.len()).filter(answers).count();
        let copies = self.drawn.iter().filter(|d| d.0.wall.is_none());
        let size = self.size - copies.map(|d| d.1).sum::<usize>().min(self.size);
        let seen = sees[usize::from(late).min(MOST - 1)].saturating_sub(drawn);
        let there = 1.0 - none(self.feeds.1.min(size), size.max(1), seen.min(size));
        let mut without = trades.clone();
        let other =
            (0..trades.len()).find(|i| *i != at && trades[*i].feeds && trades[*i].late <= late);
        if let Some(other) = other {
            without.remove(other);
        } else if usize::from(trades[at].dear) < MOST {
            without[at].late = trades[at].dear;
        } else {
            without.remove(at);
        }
        let both = [(there, trades), (1.0 - there, without)];
        both.into_iter().filter(|(odds, _)| *odds > 0.0).collect()
    }
    /// What takes a creature takes what would have blocked too: the best of them it can.
    fn opened(&mut self, by: Trade) {
        if !by.board {
            return;
        }
        let walls = self.known.iter().enumerate();
        let walls = walls.filter_map(|(i, t)| {
            let (body, card) = t.wall.filter(|_| t.late == 0)?;
            let taken = body.toughness <= by.upto && !has(by.misses, card);
            taken.then_some((i, body.power + body.toughness))
        });
        if let Some((i, _)) = walls.max_by(|a, b| a.1.total_cmp(&b.1)) {
            self.known.remove(i);
        }
    }
}

/// The plays being read: the threats and when each is held, when each colour short is there, and when each comes.
struct Reading {
    since: [usize; 3],
    list: Vec<(usize, usize)>,
    hits: Vec<Hit>,
}

/// One way to draw: the cards that count, by class and renewal, and its odds.
#[derive(Clone, Copy)]
struct Draw {
    odds: f64,
    events: [(u8, u8); EVENTS],
    n: usize,
    copies: [u8; CLASSES + 8],
    /// The renewal and the class told next, the cards of that renewal not told yet.
    at: usize,
    class: usize,
    left: usize,
    /// The cards the next ones come from: before that renewal, and once the classes told are out of them.
    whole: usize,
    size: usize,
}

impl Draw {
    fn events(&self) -> &[(u8, u8)] {
        &self.events[..self.n]
    }
    fn add(&mut self, class: usize, from: usize) {
        if self.n < EVENTS {
            self.events[self.n] = (class as u8, from as u8);
            self.n += 1;
        }
    }
    /// To the next class that may be among the cards of a renewal; false: none before the end.
    fn next(&mut self, classes: usize, sees: &[usize; MOST]) -> bool {
        loop {
            if self.left == 0 || self.class == classes {
                if self.at + 1 >= MOST {
                    return false;
                }
                let batch = sees[self.at] - if self.at == 0 { 0 } else { sees[self.at - 1] };
                self.whole -= batch;
                self.at += 1;
                (self.class, self.size) = (0, self.whole);
                self.left = sees[self.at] - sees[self.at - 1];
                continue;
            }
            if self.copies[self.class] > 0 {
                return true;
            }
            self.class += 1;
        }
    }
    /// The rest at its middle place: the copies left of a class spread evenly among the cards left.
    fn spread(&mut self, classes: usize, sees: &[usize; MOST]) {
        let before = if self.at == 0 { 0 } else { sees[self.at - 1] };
        for class in 0..classes {
            let copies = usize::from(self.copies[class]);
            let (start, size) = if class < self.class {
                (sees[self.at], self.whole - (sees[self.at] - before))
            } else {
                (before, self.whole)
            };
            for k in 1..=copies.min(4) {
                let place = start + (k * (size + 1) / (copies + 1)).max(1);
                let Some(from) = (self.at..MOST).find(|i| sees[*i] >= place) else {
                    break;
                };
                self.add(class, from);
            }
        }
        let n = self.n;
        // (in the order they come, the best first among those of a renewal)
        self.events[..n].sort_unstable_by_key(|(class, from)| (*from, *class));
    }
}

/// The ways to draw cards of these classes, so many of `size` seen by each renewal: the likeliest and the soonest are told apart first, card by
/// card with its exact odds, until there are `most` of them; the rest of each is then taken at its middle place.
fn ways_to_draw(copies: &[usize], sees: &[usize; MOST], size: usize, most: usize) -> Rc<Vec<Draw>> {
    type Drawn = FxHashMap<(Vec<usize>, [usize; MOST], usize, usize), Rc<Vec<Draw>>>;
    thread_local! {
        /// (many plans draw the same cards)
        static DRAWN: RefCell<Drawn> = RefCell::default();
    }
    let asked = (copies.to_vec(), *sees, size, most);
    if let Some(known) = DRAWN.with_borrow(|of| of.get(&asked).cloned()) {
        return known;
    }
    let found = Rc::new(draws(copies, sees, size, most));
    DRAWN.with_borrow_mut(|of| {
        // (ten megabytes)
        if of.len() >= 1_000 {
            of.clear();
        }
        of.insert(asked, found.clone());
    });
    found
}
fn draws(copies: &[usize], sees: &[usize; MOST], size: usize, most: usize) -> Vec<Draw> {
    let classes = copies.len().min(CLASSES + 8);
    let mut first = Draw {
        odds: 1.0,
        events: [(0, 0); EVENTS],
        n: 0,
        copies: [0; CLASSES + 8],
        at: 0,
        class: 0,
        left: sees[0],
        whole: size,
        size,
    };
    for (to, n) in first.copies.iter_mut().zip(copies) {
        *to = (*n).min(200) as u8;
    }
    let mut open = Vec::with_capacity(most + 4);
    let mut told: Vec<Draw> = vec![];
    if first.next(classes, sees) {
        open.push(first);
    } else {
        told.push(first);
    }
    let rare = RARE.min(0.2 / most as f64);
    while told.len() + open.len() < most {
        let likeliest = (0..open.len()).filter(|i| open[*i].odds >= rare);
        let likeliest = likeliest.max_by(|a, b| {
            // (a card a renewal later weighs half as much: what is left of it can be told at its middle place)
            let weighs = |i: &usize| -> f64 { open[*i].odds * 0.5f64.powi(open[*i].at as i32) };
            weighs(a).total_cmp(&weighs(b))
        });
        let Some(at) = likeliest else {
            break;
        };
        let from: Draw = open.swap_remove(at);
        let copies = usize::from(from.copies[from.class]);
        for k in 0..=copies.min(from.left) {
            let p = odds(copies, from.size, from.left, k);
            if p <= 0.0 {
                continue;
            }
            let mut to = from;
            to.odds *= p;
            for _ in 0..k {
                to.add(from.class, from.at);
            }
            to.copies[from.class] -= k as u8;
            to.size -= copies;
            to.left -= k;
            to.class += 1;
            if to.next(classes, sees) {
                open.push(to);
            } else {
                told.push(to);
            }
        }
    }
    for mut draw in open {
        draw.spread(classes, sees);
        told.push(draw);
    }
    told
}

impl Sheet {
    fn new(
        tables: [&Table; 2],
        seats: [&Seat; 2],
        begins: Option<Begins>,
        // (the other side has the turn: where it is in it)
        other: Option<Begins>,
        plans: [Plan; 2],
    ) -> Self {
        let ([table, their], [me, it], [plan, its]) = (tables, seats, plans);
        let behind = other.is_some_and(|b| b != Begins::Turn);
        let card = |c: &u8| &table.cards[usize::from(*c)];
        let begun = begins.filter(|b| *b != Begins::Turn);
        let mut lands: f64 = me.sources.iter().map(|s| f64::from(s.made)).sum();
        let mut hand: Vec<(usize, u8)> = me.hand.iter().copied().enumerate().collect();
        let mut spent: Vec<(u8, usize)> = vec![];
        let (mut each_turn, mut rent) = ([0u8; MOST], [0u8; MOST]);
        let mut more = (0.0, 0.0);
        let mut held_lands: Vec<u8> = vec![];
        let opening = opener(table, &me.hand, plan);
        if let Some(at) = opening {
            let (_, known) = hand.remove(at);
            let known = card(&known);
            spent.push((known.face.unwrap_or(known.cost).mana, 0));
        }
        // (the next cards, known: held already)
        hand.extend(me.top.iter().rev().take(2).map(|c| (31, *c)));
        // what its answers cost it: their mana, other cards, lands
        let is_target = |seat: &Seat, table: &Table| {
            let there = !seat.units.is_empty();
            let held = seat.hand.iter().any(|c| {
                let known = &table.cards[usize::from(*c)];
                known.body.is_some() && !known.land
            });
            there || held || seat.hidden > 0
        };
        let targets = is_target(it, their);
        let now = usize::from(it.units.is_empty());
        let paid = payments(table, me, plan);
        let mut stops = {
            // (who has the turn is ahead of the other's answers to come)
            let after = usize::from(begins.is_some());
            let turn = begins.is_none() && !behind;
            let drops = !matches!(
                other,
                Some(Begins::Main { drops: 0 } | Begins::After { drops: 0 })
            );
            Answers::new(their, (it, me), its, (after, usize::from(turn)), drops)
        };
        let mut answers: Vec<usize> = vec![];
        let mut taken: Vec<usize> = vec![];
        for Paid {
            at,
            trade: found,
            cost,
            with,
        } in &paid
        {
            stops.opened(*found);
            answers.push(*at);
            if found.board && !targets || both(card(&me.hand[*at])) {
                continue;
            }
            spent.push((cost.mana, if found.board { now } else { 0 }));
            // (the other cards it takes)
            taken.extend(with);
            // (the land goes back to the hand: one land drop to put it there again)
            lands = (lands - f64::from(cost.lands)).max(0.0);
            held_lands.extend((0..cost.lands).map(|_| 1));
        }
        hand.retain(|(at, _)| !taken.contains(at));
        // what its permanents cost it: the mana they do not make, what each use takes, and what they ask of all creatures
        let drops = match begins {
            Some(Begins::Main { drops } | Begins::After { drops }) => usize::from(drops),
            _ => 1,
        };
        let from = |all: &mut [u8; MOST], at: usize, n: u8| {
            let of = all.iter_mut().skip(at);
            of.for_each(|x| *x = x.saturating_add(n));
        };
        for (c, _) in &me.play {
            let known = card(c);
            from(&mut rent, 0, known.rent);
            let Some((found, mana)) = grips(known, &it.units).filter(|_| !idle(plan, *c)) else {
                continue;
            };
            let own = known.makes.map_or(0, |m| m.made);
            if known.wastes {
                lands = (lands - 1.0).max(0.0);
            } else if found.sweep != 0 {
                lands = (lands - f64::from(own)).max(0.0);
                spent.push((mana, 0));
            } else if found.land || found.pin {
                from(&mut each_turn, 0, mana.saturating_add(own));
            }
        }
        let used_land = |c: &u8| {
            let known = card(c);
            grips(known, &it.units).filter(|_| known.land && !idle(plan, *c))
        };
        let mut apart_lands = 0;
        for (found, mana) in hand.iter().filter_map(|(_, c)| used_land(c)) {
            let at = apart_lands + usize::from(drops == 0);
            apart_lands += 1;
            from(&mut rent, at, found.rent);
            if found.sweep != 0 {
                spent.push((mana, at));
            } else {
                from(&mut each_turn, at, mana);
            }
        }
        // (what is paid with the graveyard is worth nothing while no card goes there)
        let locked = opening.is_none() && me.locks.iter().any(|l| l.graveyard);
        let paid = |c: &Card| c.cost.helpers > 0;
        let pays = table.cards.iter().any(paid);
        let fits = |t: &Threat| {
            let short = usize::from(t.cost.helpers.saturating_sub(t.cost.creatures));
            !locked || short <= me.graveyard.len()
        };
        let mut threats: Vec<Threat> = vec![];
        if matches!(plan.holds, 0 | 3) {
            for u in &me.units {
                let known = u.card.map(|c| card(&c));
                let grown = known.and_then(|c| c.grown);
                threats.push(Threat {
                    card: u.card.unwrap_or(NOBODY),
                    cost: known.map_or(Cost::default(), |c| c.cost),
                    body: Some(u.body),
                    burn: 0.0,
                    mills: 0,
                    grows: known.and_then(|c| c.grows),
                    grown: grown.filter(|g| g.body.power > u.body.power),
                    there: true,
                    ..BLANK
                });
            }
        }
        let mut held: Vec<Threat> = vec![];
        for (at, c) in &hand {
            let known = card(c);
            if known.land {
                if used_land(c).is_some() {
                    continue;
                }
                held_lands.extend(known.makes.map(|m| m.made).filter(|m| *m > 0));
                continue;
            }
            let answers = answers.contains(at);
            if !castable(known) || answers && !both(known) {
                continue;
            }
            let one = threat(known, usize::from(*c), pays).map(|t| Threat {
                burn: if answers { 0.0 } else { t.burn },
                ..t
            });
            held.extend(one.filter(|t| fits(t) && (plan.holds != 2 || t.body.is_none())));
            if known.sees > 0 && plan.digs && known.body.is_none() {
                spent.push((known.cost.mana, 0));
                more.0 += f64::from(known.sees);
                more.1 += f64::from(known.draws.max(1).min(known.sees));
            }
        }
        held_lands.sort_unstable_by(|a, b| b.cmp(a));
        let rate = |t: &Threat| {
            let power = t.body.map_or(0.0, |b| b.power) + t.burn + f64::from(t.mills);
            power / (1.0 + f64::from(t.cost.mana) + f64::from(t.cost.helpers))
        };
        held.sort_by(|a, b| rate(b).total_cmp(&rate(a)));
        threats.extend(held);
        let hand: Vec<u8> = hand.into_iter().map(|(_, c)| c).collect();
        let known = threats.len();
        let ways = Self::ways(table, me, it, &hand, opening.is_none());
        let pieces = ways
            .iter()
            .flat_map(|w| &w.needs)
            .fold(0u64, |all, n| all | n);
        let size: usize = me.pool.iter().map(|n| usize::from(*n)).sum();
        let (mut land_copies, mut each, mut drain, mut fills) = (0, (0.0, 0.0), 0.0, 0.0);
        let mut drawn: Vec<(Threat, usize)> = vec![];
        for (c, n) in me.pool.iter().enumerate().filter(|(_, n)| **n > 0) {
            let known = &table.cards[c];
            let share = f64::from(*n) / size.max(1) as f64;
            fills += if known.bins { share } else { 0.0 };
            if known.land {
                if known.makes.is_some_and(|m| m.made > 0) {
                    land_copies += usize::from(*n);
                }
                continue;
            }
            if !castable(known) {
                continue;
            }
            if known.sees > 0 && known.body.is_none() {
                each.0 += f64::from(known.sees) * share;
                each.1 += f64::from(known.draws.max(1).min(known.sees)) * share;
                drain += f64::from(known.cost.mana) * share;
            }
            let answer = to_come(known, plan);
            if let Some((found, cost)) = answer {
                // (their creatures stay back: it is for one that stands in the way)
                let clears = found.board && its.holds > 0 && known.body.is_none();
                if (!found.board || targets) && !both(known) {
                    drain += if clears {
                        0.0
                    } else {
                        f64::from(cost.mana) * share
                    };
                    // (the cards it takes with it are not there for anything else)
                    each.0 -= f64::from(cost.others) * share;
                    each.1 -= f64::from(cost.others) * share;
                }
                // (a removal that is burn too goes where there is something to remove)
                if known.body.is_none() && targets {
                    let way = Threat {
                        card: u8::try_from(c).unwrap_or(NOBODY),
                        cost,
                        clears: Some((found.upto, found.misses)),
                        ..BLANK
                    };
                    drawn.extend(clears.then_some((way, usize::from(*n))));
                    continue;
                }
            }
            if has(pieces, u8::try_from(c).unwrap_or(NOBODY)) {
                continue;
            }
            let one = threat(known, c, pays);
            let one = one.filter(|t| fits(t) && (plan.holds != 2 || t.body.is_none()));
            drawn.extend(one.map(|t| (t, usize::from(*n))));
        }
        let ready = me.ready.iter().map(|s| f64::from(s.made)).sum();
        let mut out = Self {
            life: it.life,
            lands,
            now: begun.map(|_| ready),
            drops,
            held_lands,
            spent,
            each_turn,
            apart_lands,
            rent,
            threats,
            paces: vec![],
            known,
            classes: vec![],
            ways,
            short: vec![],
            lands_left: vec![],
            land_copies,
            sees: [0; MOST],
            takes: [0; MOST],
            pool: me.pool.clone(),
            size,
            hidden: me.hidden,
            more,
            each: (each.0.clamp(-0.5, 1.0), each.1.clamp(-0.5, 1.0)),
            drain,
            yard: me.graveyard.len() as f64,
            fills: if locked { 0.0 } else { fills },
            locked,
            drawn_steps: usize::from(begun.is_some()) + me.top.len().min(2),
            attacked: matches!(begins, Some(Begins::After { .. })),
            answers: stops,
            apart: FINE,
        };
        out.sees = std::array::from_fn(|n| out.cards(n, out.more.0, out.each.0));
        out.takes = std::array::from_fn(|n| out.cards(n, out.more.1, out.each.1).max(1));
        let wait = if plan.holds == 3 { WAIT } else { 0 };
        out.paces = out
            .threats
            .iter()
            .map(|t| out.pace(t, table, me, &hand, wait))
            .collect();
        // the best first: what each takes by the middle of the race, from the turn it can be paid for
        let mut drawn: Vec<(Threat, usize, Pace, f64)> = drawn
            .into_iter()
            .map(|(t, n)| {
                let pace = out.pace(&t, table, me, &hand, wait);
                let short = (f64::from(t.cost.mana) - out.lands).max(1.0) as usize;
                let from = (short + usize::from(t.cost.helpers > 0)).min(MOST / 2);
                let worth = t.burn + pace.dealt[from][MOST / 2 + 1];
                (t, n, pace, worth)
            })
            .collect();
        // (what opens the way comes after the best of what goes through it)
        let most = drawn.iter().map(|d| d.3).fold(0.0, f64::max);
        for d in drawn.iter_mut().filter(|d| d.0.clears.is_some()) {
            d.3 = most * 0.9;
        }
        drawn.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.0.card.cmp(&b.0.card)));
        for (t, n, pace, _) in drawn.into_iter().take(CLASSES) {
            out.threats.push(t);
            out.paces.push(pace);
            out.classes.push(n);
        }
        out.colours(table, me, &hand);
        out.rank();
        out
    }

    /// The lines that win, from what is there and held: the shortest first, and few of them.
    fn ways(table: &Table, me: &Seat, it: &Seat, hand: &[u8], closes: bool) -> Vec<Way> {
        let closed = me
            .locks
            .iter()
            .filter(|_| closes)
            .fold(0, |all, l| all | l.lines);
        // (no card goes to a closed graveyard)
        let shut = closes && me.locks.iter().any(|l| l.graveyard);
        let mut ways = vec![];
        for (i, line) in table.lines.iter().enumerate().take(64) {
            let ends = line.wins || line.burn >= it.life;
            let big = line
                .body
                .is_some_and(|b| b.power >= it.life && (b.flies || b.apart || it.units.is_empty()));
            if closed >> i & 1 == 1 || !(ends || big) {
                continue;
            }
            let read = |thrown| Self::way(table, me, line, hand, usize::from(!ends), shut, thrown);
            ways.extend(read(None));
            for (at, need) in line.needs.iter().enumerate() {
                if !need.binned.is_empty() && !shut {
                    ways.extend(read(Some(at)));
                }
            }
        }
        ways.sort_by(|a: &Way, b| {
            a.needs
                .len()
                .cmp(&b.needs.len())
                .then(a.mana.total_cmp(&b.mana))
        });
        let mut kept: Vec<Way> = vec![];
        for way in ways {
            if !kept
                .iter()
                .any(|w| w.needs == way.needs && w.late <= way.late)
            {
                kept.push(way);
            }
        }
        kept.truncate(4);
        kept
    }

    /// What a line still needs and costs; None: it cannot be. `thrown`: that need is a card in the graveyard, and one I hold or
    /// have in play goes there.
    fn way(
        table: &Table,
        me: &Seat,
        line: &Line,
        hand: &[u8],
        late: usize,
        shut: bool,
        thrown: Option<usize>,
    ) -> Option<Way> {
        let mut there: Vec<u8> = me.play.iter().map(|p| p.0).collect();
        let mut held = hand.to_vec();
        let mut way = Way {
            needs: vec![],
            mana: 0.0,
            late,
            again: 0,
        };
        let mut rarest = usize::MAX;
        if let Some(at) = thrown {
            let need = &line.needs[at];
            if need.binned.iter().any(|c| me.graveyard.contains(c)) {
                return None;
            }
            let (goes, mana, by) = Self::thrown(table, me, &held, need)?;
            if let Some(i) = held.iter().position(|c| *c == goes) {
                held.remove(i);
            } else if let Some(i) = there.iter().position(|c| *c == goes) {
                there.remove(i);
            }
            way.mana += f64::from(mana);
            match by {
                By::Held(card) => {
                    let i = held.iter().position(|c| *c == card)?;
                    held.remove(i);
                }
                By::There => {}
                By::Drawn(of) => {
                    (rarest, way.again) = (copies_of(&me.pool, of), of);
                    way.needs.push(of);
                }
            }
        }
        for (at, need) in line.needs.iter().enumerate() {
            let meets = |c: &u8| need.ways.iter().any(|w| w.card == *c);
            if thrown == Some(at) || need.binned.iter().any(|c| me.graveyard.contains(c)) {
                continue;
            }
            if shut && !need.binned.is_empty() {
                return None;
            }
            if let Some(at) = there
                .iter()
                .position(|c| need.stays && meets(c) && !need.passing.contains(c))
            {
                there.remove(at);
                continue;
            }
            let of = need.ways.iter().filter(|w| w.card < 64);
            let of = of.fold(0u64, |all, w| all | 1 << w.card);
            let copies = copies_of(&me.pool, of);
            if copies < rarest {
                (rarest, way.again) = (copies, of);
            }
            let cost = need.ways.iter().map(|w| w.cost.mana).min().unwrap_or(0);
            way.mana += f64::from(cost);
            if cost >= NEVER {
                return None;
            }
            if let Some(at) = held.iter().position(meets) {
                held.remove(at);
                continue;
            }
            if copies == 0 {
                return None;
            }
            way.needs.push(of);
        }
        Some(way)
    }

    /// The card of this need that can go to the graveyard for the least mana, what that costs, and what puts it there: something
    /// in play or held if any, else any card still to draw that does.
    fn thrown(table: &Table, me: &Seat, held: &[u8], need: &Need) -> Option<(u8, u8, By)> {
        let mut sure: Option<(u8, u8, By)> = None;
        let mut far: Option<(u8, u8, By)> = None;
        for card in &need.binned {
            let mine = held.contains(card);
            let play = me.play.iter().any(|(c, _)| c == card);
            for (by, known) in table.cards.iter().enumerate().take(64) {
                let by = by as u8;
                for throw in known.throws.iter().filter(|t| t.card == *card) {
                    let first = match throw.from_play {
                        true if play => 0,
                        true if mine => table.cards[usize::from(*card)].cost.mana,
                        false if mine => 0,
                        _ => continue,
                    };
                    let fed = throw.with == 0 || me.graveyard.iter().any(|c| has(throw.with, *c));
                    if first >= NEVER || !fed {
                        continue;
                    }
                    let mana = first.saturating_add(throw.mana);
                    let cast = mana.saturating_add(known.cost.mana);
                    let found = if me.play.iter().any(|(c, _)| *c == by) {
                        (*card, mana, By::There)
                    } else if !castable(known) {
                        continue;
                    } else if held.contains(&by) {
                        (*card, cast, By::Held(by))
                    } else if me.pool.get(usize::from(by)).is_some_and(|n| *n > 0) {
                        // (any of them: at the price of the cheapest)
                        let (mut all, mut least) = (1u64 << by, cast);
                        if let Some((known, price, By::Drawn(of))) = far
                            && known == *card
                        {
                            (all, least) = (all | of, least.min(price));
                        }
                        far = Some((*card, least, By::Drawn(all)));
                        continue;
                    } else {
                        continue;
                    };
                    if sure.is_none_or(|(_, price, _)| found.1 < price) {
                        sure = Some(found);
                    }
                }
            }
        }
        sure.or(far)
    }

    /// The colours a threat needs that the lands there do not give, and which lands to draw would.
    fn colours(&mut self, table: &Table, me: &Seat, hand: &[u8]) {
        let card = |c: &u8| &table.cards[usize::from(*c)];
        let mut there = [0usize; 5];
        let held = hand.iter().map(card).filter(|c| c.land);
        let held = held.filter_map(|c| c.makes);
        for source in me.sources.iter().copied().chain(held) {
            for (c, n) in there.iter_mut().enumerate() {
                *n += usize::from(source.colours >> c & 1);
            }
        }
        for t in self.threats.iter_mut().filter(|t| !t.there) {
            for (c, pips) in t.cost.pips.iter().enumerate() {
                let missing = usize::from(*pips).saturating_sub(there[c]);
                if missing == 0 {
                    continue;
                }
                let known = self.short.iter().position(|of| *of == (c, missing));
                let at = known.unwrap_or_else(|| {
                    self.short.push((c, missing));
                    self.short.len() - 1
                });
                if at < 3 {
                    t.wants |= 1 << at;
                }
            }
        }
        self.short.truncate(3);
        for (c, n) in me.pool.iter().enumerate().filter(|(_, n)| **n > 0) {
            let land = &table.cards[c];
            let Some(makes) = land.makes.filter(|m| land.land && m.made > 0) else {
                continue;
            };
            let short = self.short.iter().enumerate();
            let gives = short.filter(|(_, (of, _))| makes.colours >> of & 1 == 1);
            let gives = gives.fold(0u8, |all, (i, _)| all | 1 << i);
            match self.lands_left.iter_mut().find(|(g, _)| *g == gives) {
                Some((_, copies)) => *copies += usize::from(*n),
                None => self.lands_left.push((gives, usize::from(*n))),
            }
        }
    }

    /// What this threat takes by each renewal, whenever it comes.
    fn pace(&self, t: &Threat, table: &Table, me: &Seat, hand: &[u8], wait: usize) -> Pace {
        let share = |mask: u64| copies_of(&self.pool, mask) as f64 / self.size.max(1) as f64;
        // (the cards that make it grow: those in play that are their own cost, then one held a turn, then those drawn)
        let fed: [f64; MOST] = std::array::from_fn(|i| {
            let Some(growth) = t.grows.filter(|g| !(g.yard && self.locked)) else {
                return 0.0;
            };
            let ready = me
                .play
                .iter()
                .filter(|(c, _)| has(growth.by, *c) && table.cards[usize::from(*c)].bins)
                .count();
            let held = hand.iter().filter(|c| has(growth.by, **c)).count();
            (ready + held.min(i + 1)) as f64 + share(growth.by) * self.seen(i) as f64
        });
        // (the renewal its other body is there: more likely than not by then)
        let reached = t
            .grown
            .map_or(MOST * 2, |g| self.reached(g.when, table, me, hand));
        let body = t.body.unwrap_or_default();
        let at = |from: usize, i: usize| -> Body {
            let mut out = body;
            if let Some(grown) = t.grown {
                let since = match grown.when {
                    When::Types(_) => reached,
                    When::Top(_) => from + reached,
                };
                if i >= since && grown.body.power >= out.power {
                    out = Body {
                        haste: body.haste,
                        ..grown.body
                    };
                }
            }
            if let Some(growth) = t.grows {
                let more = (growth.each * (fed[i] - fed[from]).floor())
                    .min((growth.to - out.power).max(0.0));
                out.power += more;
                out.toughness += more;
            }
            out
        };
        let mut pace = Pace {
            dealt: vec![],
            bodies: vec![],
        };
        for from in 0..MOST {
            let first = (from + usize::from(!(body.haste || t.there))).max(wait);
            let mut sum = 0.0;
            pace.dealt.push(std::array::from_fn(|i| {
                if t.body.is_some() && i >= first && !(self.attacked && i == 0) {
                    sum += at(from, i).power;
                }
                sum
            }));
            pace.bodies
                .push([at(from, from), at(from, (from + 1).min(MOST - 1))]);
        }
        pace
    }

    /// The first renewal this is more likely true than not.
    fn reached(&self, when: When, table: &Table, me: &Seat, hand: &[u8]) -> usize {
        match when {
            When::Top(mask) => {
                let miss = 1.0 - copies_of(&self.pool, mask) as f64 / self.size.max(1) as f64;
                (1..MOST)
                    .find(|k| miss.powi(*k as i32) <= 0.5)
                    .unwrap_or(MOST * 2)
            }
            When::Types(least) => {
                let goes = |c: &Card| c.bins && castable(c);
                let held = hand.iter().map(|c| &table.cards[usize::from(*c)]);
                let there = me.play.iter().map(|(c, _)| &table.cards[usize::from(*c)]);
                let soon = held.chain(there).filter(|c| goes(c));
                let soon = soon.fold(0u16, |all, c| all | c.types);
                let copies: [usize; 16] = std::array::from_fn(|bit| {
                    let of = self.pool.iter().enumerate();
                    let of = of.filter(|(c, _)| {
                        let known = &table.cards[*c];
                        goes(known) && known.types >> bit & 1 == 1
                    });
                    of.map(|(_, n)| usize::from(*n)).sum()
                });
                let enough = |i: usize| {
                    // (by how many types are there, each found as if by itself)
                    let mut count = [0.0; 17];
                    count[0] = 1.0;
                    for (bit, copies) in copies.iter().enumerate() {
                        let sure = me.types >> bit & 1 == 1
                            || i > 0 && !self.locked && soon >> bit & 1 == 1;
                        let p = if sure {
                            1.0
                        } else if self.locked || *copies == 0 {
                            0.0
                        } else {
                            1.0 - none(*copies, self.size, self.seen(i))
                        };
                        for k in (0..16).rev() {
                            count[k + 1] = count[k + 1] * (1.0 - p) + count[k] * p;
                        }
                        count[0] *= 1.0 - p;
                    }
                    count[usize::from(least).min(16)..].iter().sum::<f64>() >= 0.5
                };
                (0..MOST).find(|i| enough(*i)).unwrap_or(MOST * 2)
            }
        }
    }

    /// The cards of its pool it has seen by its renewal `n`, from 0; and those of them it could take.
    fn seen(&self, n: usize) -> usize {
        self.sees[n.min(MOST - 1)]
    }
    fn cards(&self, n: usize, more: f64, each: f64) -> usize {
        let steps = (n + 1).saturating_sub(self.drawn_steps) as f64;
        let paid = self.now.is_none_or(|m| m >= 1.0) && self.lands >= 1.0;
        let (more, each) = if n > 0 || paid {
            (more, each)
        } else {
            (0.0, 0.0)
        };
        let cards = self.hidden as f64 + (steps + more).max(0.0);
        ((cards * (1.0 + each)).round() as usize).min(self.size)
    }
    /// The renewal the `k`th of `of` such cards comes on, `seen` seen in all: its middle place among them.
    fn comes(&self, k: usize, of: usize, seen: usize) -> usize {
        self.when(k * (seen + 1) / (of + 1))
    }
    /// The renewal that card seen comes on, counted from 1.
    fn when(&self, place: usize) -> usize {
        (0..MOST - 1)
            .find(|i| self.seen(*i) >= place)
            .unwrap_or(MOST - 1)
    }

    /// The mana of each renewal when the lands drawn come then, before the lands the other side takes.
    fn mana(&self, lands: &[usize]) -> [f64; MOST] {
        let mut out = [0.0; MOST];
        let (mut played, mut most) = (0, 0);
        let mut owed = 0.0;
        for (i, m) in out.iter_mut().enumerate() {
            let drawn = lands.iter().filter(|from| **from <= i).count();
            most += if i == 0 { self.drops } else { 1 };
            let room = most.saturating_sub(self.apart_lands);
            played = (played + if i == 0 { self.drops } else { 1 })
                .min(self.held_lands.len() + drawn)
                .min(room);
            let held = self.held_lands.iter().take(played);
            let held: f64 = held.map(|m| f64::from(*m)).sum();
            let drops = held + played.saturating_sub(self.held_lands.len()) as f64;
            let there = match self.now {
                Some(ready) if i == 0 => ready,
                _ => self.lands,
            };
            // (what the cards still to draw cost beside the threats)
            let before = if i == 0 { 0 } else { self.seen(i - 1) };
            owed += self.drain * (self.seen(i) - before) as f64;
            let paid = owed.floor().min(there + drops);
            owed -= paid;
            *m = (there + drops - paid - f64::from(self.each_turn[i])).max(0.0);
        }
        out
    }

    /// The same with what these answers leave of it, and what it pays first.
    fn left(&self, mana: &[f64; MOST], gone: &[u8; MOST]) -> [u8; MOST] {
        let mut out: [u8; MOST] =
            std::array::from_fn(|i| (mana[i] - f64::from(gone[i])).clamp(0.0, 200.0) as u8);
        for (price, from) in self.spent.iter().filter(|(p, _)| *p > 0) {
            if let Some(m) = out.iter_mut().skip(*from).find(|m| **m >= *price) {
                *m -= price;
            }
        }
        out
    }

    /// When each of these threats comes: on the first renewal that has the whole of what it costs.
    fn deploy(&self, reading: &mut Reading, toll: &Toll, left: &[u8; MOST]) {
        let (n, mut left, mut tax) = (MOST - 1, *left, toll.tax);
        let mut exiled = 0.0;
        let mut creatures = [0u8; MOST];
        let mut milled = [0u8; MOST];
        reading.hits.clear();
        for late in [false, true] {
            for (of, seen) in &reading.list {
                let t = &self.threats[*of];
                let helped = t.cost.helpers > 0 && !t.there;
                if helped != late {
                    continue;
                }
                let colours = (0..3).filter(|c| t.wants >> c & 1 == 1);
                let colours = colours.map(|c| reading.since[c]).max().unwrap_or(0);
                let seen = colours.max(*seen);
                let from = if t.there {
                    Some(0)
                } else if helped {
                    // (creatures pay for it when it asks for some; what the graveyard pays is there no more for the next one)
                    let (mut bodies, mut cards) = (0, -exiled);
                    let convokes = t.cost.creatures > 0;
                    let from = (0..=n).find(|i| {
                        bodies += creatures[*i];
                        cards += f64::from(milled[*i]);
                        let yard = self.yard + cards + (self.fills * self.seen(*i) as f64).floor();
                        *i >= seen
                            && bodies >= t.cost.creatures
                            && f64::from(if convokes { bodies } else { 0 }) + yard
                                >= f64::from(t.cost.helpers)
                            && left[*i] >= t.cost.mana
                    });
                    if let Some(i) = from {
                        left[i] -= t.cost.mana;
                        let paid = if convokes {
                            bodies.min(t.cost.helpers)
                        } else {
                            0
                        };
                        exiled += f64::from(t.cost.helpers - paid);
                    }
                    from
                } else {
                    // (a tax is paid once, by the first spell that costs something)
                    let price = t.cost.mana + if t.cost.mana > 0 { tax } else { 0 };
                    let from = (seen..=n).find(|i| left[*i] >= price);
                    if let Some(i) = from {
                        left[i] -= price;
                        tax = if t.cost.mana > 0 { 0 } else { tax };
                    }
                    from
                };
                let Some(from) = from else { continue };
                creatures[from] += u8::from(t.body.is_some());
                milled[from] += if self.locked || t.there { 0 } else { t.mills };
                // (what it costs to keep, turn after turn: gone on the first that has not that much)
                let begun = usize::from(!t.there || self.now.is_some());
                let to = (from + begun..MOST).filter(|_| t.body.is_some()).find(|i| {
                    let rent = self.rent[*i].saturating_add(toll.rent[*i]);
                    let gone = left[*i] < rent;
                    left[*i] = left[*i].saturating_sub(rent);
                    gone
                });
                let to = to.unwrap_or(MOST);
                reading.hits.push(Hit { of: *of, from, to });
            }
        }
    }

    /// The life they take by the renewal `n`, these exchanges made: each takes one thing, and all together the most they can.
    /// Told only as `enough` or not, unless that is no number.
    /// `known`: what these exchanges were read to take from these hits before, and which of its rows are theirs.
    fn taken(
        &self,
        hits: &[Hit],
        trades: &[Trade],
        n: usize,
        enough: f64,
        known: Option<(&mut Losses, &[usize])>,
    ) -> f64 {
        let hits = &hits[..hits.len().min(HITS)];
        let trades = &trades[..trades.len().min(TRADES)];
        let mut left = [0.0f64; HITS];
        // (the last turn it takes something, and what it took before a turn)
        let last = |h: &Hit| n.min(h.to.saturating_sub(1));
        let since = |h: &Hit, from: usize, to: usize| -> f64 {
            let dealt = &self.paces[h.of].dealt[h.from];
            let to = to.min(last(h));
            if from > to {
                return 0.0;
            }
            dealt[to] - if from == 0 { 0.0 } else { dealt[from - 1] }
        };
        for (l, h) in left.iter_mut().zip(hits).filter(|(_, h)| h.from <= n) {
            *l = since(h, 0, n) + self.threats[h.of].burn;
        }
        let mut swept = 0u64;
        for trade in trades.iter().filter(|t| t.sweep != 0) {
            let hit = |x: usize, h: &Hit, t: usize| -> f64 {
                let known = has(trade.sweep, self.threats[h.of].card) && swept >> x & 1 == 0;
                if known && h.from <= t {
                    since(h, t, n)
                } else {
                    0.0
                }
            };
            let all =
                |t: usize| -> f64 { hits.iter().enumerate().map(|(x, h)| hit(x, h, t)).sum() };
            let best = (usize::from(trade.late)..=n).max_by(|a, b| all(*a).total_cmp(&all(*b)));
            let Some(at) = best.filter(|t| all(*t) > 0.0) else {
                continue;
            };
            let mut gone = swept;
            for (x, h) in hits.iter().enumerate() {
                let lost = hit(x, h, at);
                if lost > 0.0 {
                    left[x] -= lost;
                    gone |= 1 << x;
                }
            }
            swept = gone;
        }
        let mut sum: f64 = left[..hits.len()].iter().sum();
        if sum < enough {
            return sum;
        }
        // (a blocker stands until it is taken out of the way: the best it can take)
        let mut ends = [0u8; TRADES];
        for (end, trade) in ends.iter_mut().zip(trades) {
            *end = trade.until;
        }
        for h in hits.iter().filter(|h| h.from <= n) {
            let Some((upto, misses)) = self.threats[h.of].clears else {
                continue;
            };
            let walls = trades.iter().zip(&ends).enumerate();
            let walls = walls.filter_map(|(i, (t, end))| {
                let (body, card) = t.wall.filter(|_| *end == t.until)?;
                let takes = body.toughness <= upto && !has(misses, card);
                takes.then_some((i, body.power + body.toughness))
            });
            if let Some((i, _)) = walls.max_by(|a, b| a.1.total_cmp(&b.1)) {
                ends[i] = ends[i].min(trades[i].late.max(h.from as u8));
            }
        }
        let lost = |i: usize, x: usize| -> f64 {
            let (trade, h) = (&trades[i], &hits[x]);
            let (t, pace) = (&self.threats[h.of], &self.paces[h.of]);
            if h.from > n || swept >> x & 1 == 1 || has(trade.misses, t.card) {
                return 0.0;
            }
            let late = usize::from(trade.late);
            if trade.stack || trade.held {
                // (on its way after the answer is there; or still held then)
                let on_time = h.from >= late + usize::from(trade.held);
                return if t.there || !on_time { 0.0 } else { left[x] };
            }
            let start = late.max(h.from);
            if t.body.is_none() {
                return 0.0;
            }
            let [new, next] = pace.bodies[h.from];
            let body = if late > h.from { next } else { new };
            if trade.pin {
                return if body.apart { 0.0 } else { since(h, start, n) };
            }
            if let Some((wall, _)) = trade.wall {
                let free = body.apart || next.flies && !(wall.flies || wall.reaches);
                let end = usize::from(ends[i]);
                if free || start >= end || body.power <= 0.0 && next.power <= 0.0 {
                    return 0.0;
                }
                // (one that dies alone stops one attack)
                let stops = wall.toughness > next.power || wall.power >= next.toughness;
                let all = since(h, start, end - 1);
                // (it is not attacked into: the turn is lost, and no more)
                return match (trade.once, stops) {
                    (true, false) => 0.0,
                    // (it has to be there to attack later)
                    (false, false) if usize::from(trade.until) < MOST => 0.0,
                    (false, true) => all,
                    _ => next.power.min(all),
                };
            }
            if !trade.board || body.apart || body.toughness > trade.upto {
                return 0.0;
            }
            let after = if trade.back && start < n {
                pace.dealt[start + 1][n]
            } else {
                0.0
            };
            (since(h, start, n) - after).max(0.0)
        };
        let row = |i: usize| -> Loss {
            let mut by = [0.0f64; HITS];
            for (x, g) in by.iter_mut().enumerate().take(hits.len()) {
                *g = lost(i, x);
            }
            (by, by.iter().copied().fold(0.0, f64::max))
        };
        let mut own = vec![];
        let answers = trades.iter().enumerate();
        let answers = answers.filter(|(_, t)| usize::from(t.late) <= n && t.sweep == 0);
        let rows: [&Loss; TRADES] = match known {
            Some((of, ranks)) => {
                let at = |i: usize| ranks[i] * MOST + n;
                for (i, _) in answers.clone() {
                    if of.rows[at(i)].0 != of.play {
                        of.rows[at(i)] = (of.play, row(i));
                    }
                }
                let of = &*of;
                let known = |i: &usize| of.rows[at(*i)].0 == of.play;
                std::array::from_fn(|i| {
                    let there = (i < trades.len()).then_some(i).filter(known);
                    there.map_or(&NO_LOSS, |i| &of.rows[at(i)].1)
                })
            }
            None => {
                own.resize(trades.len(), NO_LOSS);
                answers.clone().for_each(|(i, _)| own[i] = row(i));
                std::array::from_fn(|i| own.get(i).unwrap_or(&NO_LOSS))
            }
        };
        let mut could = 0.0;
        for (i, _) in answers.clone() {
            could += rows[i].1;
        }
        // (each answer in its turn takes the best left, or the best one that has another way moves over: the most they can
        // take together)
        let mut by = [NOBODY; HITS];
        for (i, _) in answers {
            // (all that is left taking its best, or none of it, changes nothing)
            if sum < enough || sum - could >= enough {
                break;
            }
            let mut gain = rows[i].0;
            let best =
                (0..hits.len()).fold(
                    (0.0, 0),
                    |best, x| {
                        if gain[x] > best.0 { (gain[x], x) } else { best }
                    },
                );
            could -= best.0;
            if best.0 <= 0.0 {
                continue;
            }
            if by[best.1] == NOBODY {
                by[best.1] = i as u8;
                sum -= best.0;
                continue;
            }
            let mut came = [NOBODY; HITS];
            for _ in 0..hits.len() {
                let mut moved = false;
                for x in 0..hits.len() {
                    if by[x] == NOBODY || gain[x] <= 0.0 {
                        continue;
                    }
                    let owner = &rows[usize::from(by[x])].0;
                    let spare = gain[x] - owner[x];
                    for y in (0..hits.len()).filter(|y| *y != x) {
                        if owner[y] > 0.0 && spare + owner[y] > gain[y] + 1e-9 {
                            (gain[y], came[y], moved) = (spare + owner[y], x as u8, true);
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
            let worth = |x: usize| match by[x] {
                NOBODY => gain[x],
                owner => gain[x] - rows[usize::from(owner)].0[x],
            };
            let end = (0..hits.len()).max_by(|a, b| worth(*a).total_cmp(&worth(*b)));
            let Some(mut x) = end.filter(|x| worth(*x) > 1e-9) else {
                continue;
            };
            sum -= worth(x);
            for _ in 0..hits.len() {
                let from = came[x];
                if from == NOBODY {
                    break;
                }
                by[x] = by[usize::from(from)];
                x = usize::from(from);
            }
            by[x] = i as u8;
        }
        sum
    }

    /// Two answers that do the same to each of these threats, whenever it comes.
    fn alike(&self, a: &Trade, b: &Trade) -> bool {
        let same = Trade {
            upto: b.upto,
            misses: b.misses,
            wall: b.wall,
            // (which of its player's cards pay for it is no matter here, only whether one has to)
            feeds: b.feeds,
            ..*a
        };
        if same != *b || a.wall.is_some() != b.wall.is_some() {
            return false;
        }
        let bodies = |of: usize| {
            let known = self.threats[of].body.is_some();
            let paces = self.paces[of].bodies.iter().take(WAIT);
            paces.filter(move |_| known)
        };
        (0..self.threats.len()).all(|of| {
            let card = self.threats[of].card;
            let does = |t: &Trade, [new, next]: &[Body; 2]| match t.wall {
                Some((wall, _)) => (
                    next.flies && !(wall.flies || wall.reaches),
                    wall.toughness > next.power || wall.power >= next.toughness,
                ),
                None => (new.toughness <= t.upto, next.toughness <= t.upto),
            };
            has(a.misses, card) == has(b.misses, card)
                && bodies(of).all(|pair| does(a, pair) == does(b, pair))
        })
    }

    /// The answers still to draw, the worst for this side first, those that take nothing from it left out.
    fn rank(&mut self) {
        let n = MOST / 2;
        let mut reading = self.reading();
        reading
            .list
            .extend((self.known..self.threats.len()).take(3).map(|of| (of, 1)));
        let mana = self.mana(&[1, 3, 5]);
        let harm = |trade: Trade, reading: &mut Reading| {
            let world = World::of(1.0, &[trade]);
            self.deploy(reading, &world.toll, &self.left(&mana, &world.toll.gone));
            self.taken(&reading.hits, &world.trades, n, f64::NAN, None)
        };
        let alone = harm(NOTHING, &mut reading);
        let mut ranked: Vec<(f64, (Trade, usize, u8))> = vec![];
        for (trade, copies, mana) in &self.answers.drawn {
            let left = harm(*trade, &mut reading);
            // (a line has other needs than the attack: what counters or takes a card counts)
            let line = !self.ways.is_empty() && (trade.stack || trade.held);
            if left < alone || line {
                ranked.push((left, (*trade, *copies, *mana)));
            }
        }
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        // (what does the same here is one class of cards)
        let mut kept: Vec<(Trade, usize, u8)> = vec![];
        for (_, (trade, copies, mana)) in ranked {
            let same = kept
                .iter_mut()
                .find(|(t, _, m)| *m == mana && self.alike(t, &trade));
            match same {
                Some((_, n, _)) => *n += copies,
                None => kept.push((trade, copies, mana)),
            }
        }
        self.answers.drawn = kept;
    }

    /// The answers the other side has and when, the likeliest ways first, with their odds.
    fn worlds(&self) -> Vec<World> {
        let it = &self.answers;
        let copies: Vec<usize> = it.drawn.iter().take(CLASSES).map(|d| d.1).collect();
        let sees = std::array::from_fn(|n| (it.hidden + n + it.early).min(it.size));
        let mut worlds: Vec<World> = vec![];
        for way in ways_to_draw(&copies, &sees, it.size, self.apart.1).iter() {
            let picked = way.events().iter().take(DRAWN).map(|(class, from)| {
                let (trade, _, mana) = it.drawn[usize::from(*class)];
                let paid = (f64::from(mana) - it.lands).max(0.0) as usize;
                // (a creature held is there to block once its player has had a turn)
                let turn = if trade.wall.is_some() && *from == 0 {
                    it.after
                } else {
                    0
                };
                let late = usize::from(*from).max(paid) + turn;
                Trade {
                    late: late.min(MOST) as u8,
                    ..trade
                }
            });
            let trades: Vec<Trade> = it.known.iter().copied().chain(picked).collect();
            for (odds, trades) in it.paid(trades, &sees) {
                let made = World::of(way.odds * odds, &trades);
                // (two that take the same are one)
                let same = worlds
                    .iter_mut()
                    .find(|w| w.trades == made.trades && w.toll == made.toll);
                match same {
                    Some(w) => w.odds += made.odds,
                    None => worlds.push(made),
                }
            }
        }
        worlds
    }

    fn reading(&self) -> Reading {
        Reading {
            since: [0; 3],
            list: (0..self.known).map(|of| (of, 0)).collect(),
            hits: vec![],
        }
    }

    /// The chance that the threats have taken the life on each renewal: each way to draw them against each way the other side
    /// may answer, and the first renewal on which the life is gone.
    fn attack(&self, worlds: &[World]) -> [f64; MOST] {
        let mut out = [0.0; MOST];
        if self.threats.is_empty() {
            return out;
        }
        // (the answers that leave the same mana are read on the same plays)
        let mut groups: Vec<(&Toll, Vec<usize>)> = vec![];
        for (w, world) in worlds.iter().enumerate() {
            let same = groups.iter_mut().find(|(toll, _)| **toll == world.toll);
            match same {
                Some((_, of)) => of.push(w),
                None => groups.push((&world.toll, vec![w])),
            }
        }
        let lands = self.lands_left.len();
        let copies = self.lands_left.iter().map(|l| l.1);
        let copies: Vec<usize> = copies.chain(self.classes.iter().copied()).collect();
        let mut reading = self.reading();
        let mut drawn: Vec<usize> = vec![];
        // (the ways to draw that end in the same plays are read once)
        let mut plays: Vec<Vec<(f64, Vec<Hit>)>> = vec![vec![]; groups.len()];
        for way in ways_to_draw(&copies, &self.sees, self.size, self.apart.0).iter() {
            reading.list.truncate(self.known);
            drawn.clear();
            let mut found = [0usize; 3];
            reading.since = [MOST; 3];
            for (at, (class, from)) in way.events().iter().enumerate() {
                // (no more cards are taken than it could)
                let mut from = usize::from(*from);
                while from < MOST && self.takes[from] <= at {
                    from += 1;
                }
                if from >= MOST {
                    break;
                }
                let class = usize::from(*class);
                if class >= lands {
                    reading.list.push((self.known + class - lands, from));
                    continue;
                }
                drawn.push(from);
                for (i, (_, missing)) in self.short.iter().enumerate() {
                    if self.lands_left[class].0 >> i & 1 == 1 {
                        found[i] += 1;
                        if found[i] == *missing {
                            reading.since[i] = from;
                        }
                    }
                }
            }
            let mana = self.mana(&drawn);
            for ((toll, _), plays) in groups.iter().zip(&mut plays) {
                self.deploy(&mut reading, toll, &self.left(&mana, &toll.gone));
                match plays.iter_mut().find(|(_, hits)| *hits == reading.hits) {
                    Some((odds, _)) => *odds += way.odds,
                    None => plays.push((way.odds, reading.hits.clone())),
                }
            }
        }
        super::probe::add("n plays", plays.iter().map(Vec::len).sum::<usize>() as f64);
        super::probe::add("n groups", groups.len() as f64);
        let trying = std::time::Instant::now();
        // (the same exchange takes the same in every world where none sweeps and nothing clears the way: read once for each play)
        let mut kinds: Vec<Trade> = vec![];
        let mut rank = |trade: &Trade| {
            kinds.iter().position(|t| t == trade).unwrap_or_else(|| {
                kinds.push(*trade);
                kinds.len() - 1
            })
        };
        let ranks = worlds.iter().map(|world| {
            let sweeps = world.trades.iter().any(|t| t.sweep != 0);
            (!sweeps).then(|| world.trades.iter().map(&mut rank).collect())
        });
        let ranks: Vec<Option<Vec<usize>>> = ranks.collect();
        let mut losses = Losses {
            play: 0,
            rows: vec![(0, NO_LOSS); kinds.len() * MOST],
        };
        for ((_, of), plays) in groups.iter().zip(&plays) {
            for (odds, hits) in plays {
                let enough = self.life - 1e-9;
                let bare = |n: &usize| self.taken(hits, &[], *n, enough, None) >= enough;
                let Some(least) = (0..MOST).find(bare) else {
                    continue;
                };
                losses.play += 1;
                let clears = hits.iter().any(|h| self.threats[h.of].clears.is_some());
                for w in of {
                    let (world, ranks) = (&worlds[*w], &ranks[*w]);
                    let mut won = |n: &usize| {
                        let known = ranks.as_ref().filter(|_| !clears);
                        let known = known.map(|ranks| (&mut losses, &ranks[..]));
                        self.taken(hits, &world.trades, *n, enough, known) >= enough
                    };
                    if let Some(n) = (least..MOST).find(|n| won(n)) {
                        out[n] += odds * world.odds;
                    }
                }
            }
        }
        super::probe::add("attack taken", trying.elapsed().as_secs_f64());
        out
    }

    /// The chance that one of the lines is there by the renewal `n`.
    fn lines(&self, n: usize, worlds: &[World]) -> f64 {
        let seen = self.seen(n);
        let dear = self.ways.iter().map(|w| w.mana).fold(0.0, f64::max);
        let read = |mana: &[f64; MOST], size: usize, seen: usize| -> f64 {
            let of = worlds.iter().map(|world| {
                let left = self.left(mana, &world.toll.gone);
                let most = left[..=n].iter().max().copied().unwrap_or(0);
                let mana = f64::from(most) - f64::from(world.toll.tax);
                let stops = world.trades.iter();
                let stops = stops.filter(|t| (t.stack || t.held) && usize::from(t.late) <= n);
                let stops = stops.count();
                if stops == 0 {
                    return world.odds * self.pieced(n, mana, seen, size);
                }
                // (a piece countered or taken has to be found again)
                let ready = self.ways.iter();
                let ready = ready.filter(|w| w.mana <= mana && w.late <= n);
                let ready = ready.map(|w| self.again(w, stops, seen, size));
                world.odds * ready.fold(0.0, f64::max)
            });
            of.sum()
        };
        // (the lands to draw are told apart only when their mana is wanted)
        let bare = self.mana(&[]);
        let spent: u8 = self.spent.iter().map(|(p, _)| *p).sum();
        let taxed = worlds
            .iter()
            .map(|w| w.toll.tax + w.toll.gone[n])
            .max()
            .unwrap_or(0);
        if self.land_copies == 0 || bare[0] >= dear + f64::from(spent) + f64::from(taxed) {
            return read(&bare, self.size, seen);
        }
        let mut out = 0.0;
        for lands in 0..=self.land_copies.min(seen) {
            let p = odds(self.land_copies, self.size, seen, lands);
            if p < RARE {
                continue;
            }
            let from: Vec<usize> = (1..=lands).map(|k| self.comes(k, lands, seen)).collect();
            out += p * read(
                &self.mana(&from),
                self.size - self.land_copies,
                seen - lands,
            );
        }
        out
    }

    /// The chance that this line is there with `stops` pieces countered or taken: the piece hardest to find has to be found so
    /// many times more, the other needs among the other cards.
    fn again(&self, way: &Way, stops: usize, seen: usize, size: usize) -> f64 {
        let copies = copies_of(&self.pool, way.again).min(size);
        let least = stops + usize::from(way.needs.contains(&way.again));
        let rest = way.needs.iter().filter(|n| **n != way.again);
        let rest: Vec<usize> = rest
            .map(|n| copies_of(&self.pool, n & !way.again))
            .collect();
        let found = (least..=copies.min(seen)).map(|k| {
            let (size, seen) = (size - copies, seen - k);
            let mut all = 0.0;
            for missed in 0u32..1 << rest.len().min(6) {
                let of = rest.iter().enumerate();
                let of = of.filter(|(i, _)| missed >> i & 1 == 1);
                let miss: usize = of.map(|(_, n)| *n).sum();
                let sign = if missed.count_ones() % 2 == 0 {
                    1.0
                } else {
                    -1.0
                };
                all += sign * none(miss.min(size), size.max(1), seen.min(size));
            }
            odds(copies, size + copies, seen + k, k) * all
        });
        found.sum()
    }

    /// The chance that every need of one of the lines is met with `seen` cards of the `size` that are no land and no threat.
    fn pieced(&self, n: usize, mana: f64, seen: usize, size: usize) -> f64 {
        let ready = self.ways.iter();
        let ready = ready.filter(|w| w.mana <= mana && w.late <= n);
        let ready: Vec<&Way> = ready.collect();
        let mut out = 0.0;
        for some in 1u32..1 << ready.len() {
            let mut needs: Vec<u64> = vec![];
            for (i, way) in ready.iter().enumerate() {
                for need in way.needs.iter().filter(|_| some >> i & 1 == 1) {
                    if !needs.contains(need) {
                        needs.push(*need);
                    }
                }
            }
            if needs.len() > 6 {
                continue;
            }
            let mut all = 0.0;
            for missed in 0u32..1 << needs.len() {
                let of = needs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| missed >> i & 1 == 1);
                let cards = of.fold(0u64, |all, (_, need)| all | need);
                let copies = copies_of(&self.pool, cards);
                let sign = if missed.count_ones() % 2 == 0 {
                    1.0
                } else {
                    -1.0
                };
                all += sign * none(copies.min(size), size.max(1), seen.min(size));
            }
            out += if some.count_ones() % 2 == 1 {
                all
            } else {
                -all
            };
        }
        out.clamp(0.0, 1.0)
    }

    /// The chance to have won by each of its renewals, the threats and the lines as if they were drawn apart.
    fn by(&self) -> [f64; MOST] {
        let worlds = super::probe::timed("worlds", || self.worlds());
        super::probe::add("n worlds", worlds.len() as f64);
        let mut attack = 0.0;
        let mut line: f64 = 0.0;
        let hits = super::probe::timed("attack", || self.attack(&worlds));
        std::array::from_fn(|n| {
            attack += hits[n];
            if !self.ways.is_empty() {
                line = line.max(super::probe::timed("lines", || self.lines(n, &worlds)));
            }
            1.0 - (1.0 - f64::min(attack, 1.0)) * (1.0 - line)
        })
    }
    #[cfg(test)]
    fn won(&self, n: usize) -> f64 {
        self.by()[n]
    }

    /// The chance to win on each renewal given nobody has.
    fn hazard(&self) -> [f64; MOST] {
        let mut out = [0.0; MOST];
        let mut before: f64 = 0.0;
        for (h, now) in out.iter_mut().zip(self.by()) {
            if 1.0 - before < SMALL {
                *h = 1.0;
                break;
            }
            *h = (now - before) / (1.0 - before);
            before = now;
        }
        out
    }
}

impl World {
    /// What these exchanges leave: the lands and the taxes are mana gone, the others are read against the threats.
    fn of(odds: f64, trades: &[Trade]) -> Self {
        let mut out = Self {
            odds,
            ..Self::default()
        };
        for trade in trades {
            if let Some(more) = trade.unless {
                out.toll.tax = out.toll.tax.saturating_add(more);
            } else if trade.land {
                let late = usize::from(trade.late).min(MOST);
                out.toll.gone[late..].iter_mut().for_each(|n| *n += 1);
            } else if trade.rent > 0 {
                // (a second one of these is the same one again)
                let late = usize::from(trade.late).min(MOST);
                let of = out.toll.rent[late..].iter_mut();
                of.for_each(|n| *n = (*n).max(trade.rent));
            } else {
                out.trades.push(*trade);
            }
        }
        out
    }
}

/// Who arrives first: me, the other, and what is still open past the last renewal read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Arrival {
    pub mine: f64,
    pub theirs: f64,
    pub unread: f64,
}

impl Arrival {
    /// My chance to win given somebody does within what is read; None when next to nothing was read.
    pub fn value(&self) -> Option<f64> {
        let read = self.mine + self.theirs;
        (read > 0.05).then(|| self.mine / read)
    }
}

/// What positions read before left for the next ones, no value being changed: the plan of a side by all it is made from, which
/// is the same whatever the other one really holds; and the chances of a side by all they are read from.
#[derive(Default)]
pub struct Shared {
    plans: RefCell<FxHashMap<u64, Plan>>,
    chances: RefCell<FxHashMap<u64, [f64; MOST]>>,
}
/// How many of each are kept at most: about thirty megabytes.
const KEPT: usize = 150_000;
pub(super) fn shares<T: Copy>(
    of: &RefCell<FxHashMap<u64, T>>,
    key: u64,
    read: impl FnOnce() -> T,
) -> T {
    let known = of.borrow().get(&key).copied();
    known.unwrap_or_else(|| {
        let found = read();
        let mut of = of.borrow_mut();
        if of.len() >= KEPT {
            of.clear();
        }
        of.insert(key, found);
        found
    })
}

/// The race with both sides' plans, each the best found for its side against the other's.
struct Match<'a> {
    tables: [&'a Table; 2],
    seats: [&'a Seat; 2],
    first: usize,
    begins: Begins,
    /// My side as the other sees it. None: it sees my hand.
    seen: Option<Seat>,
    /// How many ways to draw its values tell apart.
    fine: (usize, usize),
    /// What was read of a side for each pair of plans.
    read: RefCell<Vec<Known>>,
    shared: Option<&'a Shared>,
}
type Known = ((usize, [Plan; 2], (usize, usize)), [f64; MOST]);

/// A side as the other sees it: its hand among its unseen cards.
pub fn unseen(seat: &Seat) -> Seat {
    let mut out = seat.clone();
    for card in out.hand.drain(..).chain(out.top.drain(..)) {
        out.pool[usize::from(card)] += 1;
    }
    out.hidden += seat.hand.len();
    out
}

impl Shared {
    pub fn clear(&self) {
        self.plans.borrow_mut().clear();
        self.chances.borrow_mut().clear();
    }
}
impl Match<'_> {
    fn sheet(&self, q: usize, plans: [Plan; 2]) -> Sheet {
        let begins = (q == self.first).then_some(self.begins);
        let of = |x: usize| (self.tables[x], self.seats[x], plans[x]);
        let ((table, seat, plan), (their, it, other)) = (of(q), of(1 - q));
        let their_turn = begins.is_none().then_some(self.begins);
        Sheet::new(
            [table, their],
            [seat, it],
            begins,
            their_turn,
            [plan, other],
        )
    }
    /// Its chance to win on each renewal, so many ways to draw told apart; read once for each pair of plans.
    fn hazard(&self, q: usize, plans: [Plan; 2], apart: (usize, usize)) -> [f64; MOST] {
        let mut of = plans;
        // (what only concerns the other side's own way there)
        of[1 - q].digs = true;
        let key = (q, of, apart);
        let known = self.read.borrow().iter().find(|(k, _)| *k == key).copied();
        known.map(|(_, h)| h).unwrap_or_else(|| {
            let mut sheet = super::probe::timed("sheet", || self.sheet(q, of));
            sheet.apart = apart;
            let hazard = match self.shared {
                Some(of) => {
                    let k = super::probe::timed("key sheet", || {
                        super::bits::key(&|into| sheet.bits(into))
                    });
                    let name = if apart == ROUGH {
                        "hazard rough"
                    } else if apart == NEAR {
                        "hazard near"
                    } else {
                        "hazard fine"
                    };
                    shares(&of.chances, k, || {
                        super::probe::timed(name, || sheet.hazard())
                    })
                }
                None => sheet.hazard(),
            };
            self.read.borrow_mut().push((key, hazard));
            hazard
        })
    }
    fn told(&self, both: &[[f64; MOST]; 2]) -> Arrival {
        let first = self.first;
        let (one, two, unread) = super::opened::in_turn(&both[first], &both[1 - first]);
        let (mine, theirs) = if first == 0 { (one, two) } else { (two, one) };
        Arrival {
            mine,
            theirs,
            unread,
        }
    }
    /// The other uses this side has, given its plan: always as many, so that they can be named by their rank.
    fn others(&self, q: usize, plan: Plan) -> Vec<Plan> {
        let (table, seat, it) = (self.tables[q], self.seats[q], self.seats[1 - q]);
        let card = |c: &u8| &table.cards[usize::from(*c)];
        let any = |of: &dyn Fn(&Card) -> bool| seat.hand.iter().any(|c| of(card(c)));
        let mut out = vec![];
        if !seat.locks.is_empty() && any(&|c| c.opens) {
            out.push(Plan {
                opens: !plan.opens,
                ..plan
            });
        }
        let mut told: Vec<u8> = vec![];
        for (at, c) in seat.hand.iter().enumerate().take(31) {
            // (two of the same card: the first is asked about)
            if trade(card(c)).is_some() && !told.contains(c) {
                told.push(*c);
                out.push(Plan {
                    kept: plan.kept ^ 1 << at,
                    ..plan
                });
            }
        }
        let mut told = 0u64;
        for c in seat.play.iter().map(|(c, _)| c).chain(&seat.hand) {
            if *c < 64 && special(card(c)) && !has(told, *c) {
                told |= 1 << c;
                out.push(Plan {
                    idle: plan.idle ^ 1 << c,
                    ..plan
                });
            }
        }
        if any(&|c| c.sees > 0 && c.body.is_none()) {
            out.push(Plan {
                digs: !plan.digs,
                ..plan
            });
        }
        let there = seat.pool.iter().zip(&table.cards).filter(|(n, _)| **n > 0);
        let stay = |c: &Card| to_come(c, FIRST).is_some_and(|(_, cost)| cost.mana > 0);
        if there.into_iter().any(|(_, c)| stay(c)) {
            out.push(Plan {
                fights: !plan.fights,
                ..plan
            });
        }
        let attacked = it.units.iter().any(|u| u.body.power > 0.0);
        if attacked && !seat.units.is_empty() || any(&|c| c.body.is_some() && !c.land) {
            out.extend([1, 2, 3].map(|more| Plan {
                holds: (plan.holds + more) % 4,
                ..plan
            }));
        }
        out
    }
    fn settle(&self) -> ([Plan; 2], [[f64; MOST]; 2], Arrival) {
        let plans = match &self.seen {
            None => self.improve([FIRST; 2], &[0, 1, 0, 1]),
            // (its plan first, against what it sees of me; then mine, against that plan)
            Some(seen) => {
                let theirs = Match {
                    seats: [seen, self.seats[1]],
                    seen: None,
                    read: RefCell::default(),
                    ..*self
                };
                let plans = theirs.improve([FIRST; 2], &[0, 1, 0, 1]);
                self.improve([FIRST, plans[1]], &[0, 0])
            }
        };
        let both = [0, 1].map(|q| self.hazard(q, plans, self.fine));
        (plans, both, self.told(&both))
    }
    /// Each side in turn, one use at a time: a good answer to the other's plan, not a proof of the best.
    fn improve(&self, mut plans: [Plan; 2], turns: &[usize]) -> [Plan; 2] {
        let lead = |plans: [Plan; 2], q: usize, apart: (usize, usize)| {
            let both = [0, 1].map(|x| self.hazard(x, plans, apart));
            let r = self.told(&both);
            let lead = r.mine - r.theirs;
            // (as likely to win either way: the way where it arrives sooner, or the other side later)
            let lasts = LATER * (lasts(&both[1 - q]) - lasts(&both[q]));
            (if q == 0 { lead } else { -lead }) + lasts
        };
        // (more ways are asked for: to see what they change, the choice of the plans included)
        let near = if self.fine == FINE { NEAR } else { self.fine };
        // (all the plans on few ways to draw; then, for each side's last word, the near ones on all of them)
        let last = |at: usize| !turns[at + 1..].contains(&turns[at]);
        let ends = (0..turns.len()).filter(|at| last(*at));
        let ends: Vec<(usize, bool)> = ends.map(|at| (turns[at], true)).collect();
        let rough = turns.iter().map(|q| (*q, false));
        for (q, fine) in rough.chain(ends) {
            for rank in 0..self.others(q, plans[q]).len() {
                let mut tried = plans;
                tried[q] = self.others(q, plans[q])[rank];
                // (to wait or not turns on what is still to draw: too few ways to draw say nothing of it)
                let waits = tried[q].holds == 3 || plans[q].holds == 3;
                if waits && !fine {
                    continue;
                }
                let more = if waits {
                    0.0
                } else {
                    lead(tried, q, ROUGH) - lead(plans, q, ROUGH)
                };
                let better = if fine {
                    more > -CLOSE && lead(tried, q, near) > lead(plans, q, near) + 1e-9
                } else {
                    more > 1e-9
                };
                if better {
                    plans = tried;
                }
            }
        }
        plans
    }
}

/// The race at a settled position, `first` having the turn or about to.
/// `shown`: the other side sees my hand.
pub fn arrival(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shown: bool,
) -> Arrival {
    let race = Match {
        tables,
        seats,
        first,
        begins,
        seen: (!shown).then(|| unseen(seats[0])),
        fine: FINE,
        read: RefCell::default(),
        shared: None,
    };
    race.settle().2
}

/// Every hand the other side may hold, cards that read the same being one, and its odds. None: more of them than `most`.
fn hands(tables: [&Table; 2], seat: &Seat, most: usize) -> Option<Vec<(f64, Vec<u8>)>> {
    let [mine, table] = tables;
    let mut named = 0u64;
    for need in table.lines.iter().flat_map(|l| &l.needs) {
        let ways = need.ways.iter().flat_map(|w| [Some(w.card), w.finds]);
        let cards = ways.flatten().chain(need.binned.iter().copied());
        named |= cards.filter(|c| *c < 64).fold(0, |all, c| all | 1 << c);
    }
    // (what tells one of its cards from another by rank)
    let marks = |of: &Card| {
        let mut out = vec![of.misses, of.pins.map_or(0, |p| p.1)];
        out.extend(of.sweeps.iter().map(|s| s.hits));
        out
    };
    let mut masks: Vec<u64> = mine.cards.iter().flat_map(marks).collect();
    let with = table.cards.iter().flat_map(|c| &c.throws).map(|t| t.with);
    masks.extend(with.chain([named]));
    masks.extend(table.cards.iter().map(|c| c.fits));
    masks.retain(|m| *m != 0);
    let same = |a: usize, b: usize| {
        let (x, y) = (a as u8, b as u8);
        !has(named, x)
            && table.cards[a] == table.cards[b]
            && masks.iter().all(|m| has(*m, x) == has(*m, y))
    };
    let mut kinds: Vec<Vec<u8>> = vec![];
    for card in (0..seat.pool.len()).filter(|c| seat.pool[*c] > 0) {
        let known = kinds.iter_mut().find(|k| same(usize::from(k[0]), card));
        let copies = (0..seat.pool[card]).map(|_| card as u8);
        match known {
            Some(of) => of.extend(copies),
            None => kinds.push(copies.collect()),
        }
    }
    let size: usize = kinds.iter().map(Vec::len).sum();
    let mut all = vec![(1.0, vec![])];
    let (mut left, dealt) = (size, seat.hidden.min(size));
    for of in &kinds {
        left -= of.len();
        let mut next = vec![];
        for (p, hand) in all {
            let (p, hand): (f64, Vec<u8>) = (p, hand);
            let short = dealt - hand.len();
            for k in short.saturating_sub(left)..=short.min(of.len()) {
                let odds = p * odds(of.len(), of.len() + left, short, k);
                let more = hand.iter().chain(&of[..k]).copied().collect();
                next.push((odds, more));
            }
        }
        if next.len() > most {
            return None;
        }
        all = next;
    }
    Some(all)
}

/// The race with the other side's hidden hand read as each hand it can be, at its exact odds: what the search finds once it
/// has named that hand, on average. The chances are such that `value` is the average of the values, a race nobody is seen to win
/// being worth one half; and how many hands. None: more than `most`. It costs a whole race for each hand.
pub fn arrival_by_hand(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shown: bool,
    most: usize,
) -> Option<(Arrival, usize)> {
    let hands = hands(tables, seats[1], most)?;
    let (mut mine, mut read) = (0.0, 0.0);
    for (odds, hand) in &hands {
        let mut it = seats[1].clone();
        for card in hand {
            it.pool[usize::from(*card)] -= 1;
        }
        it.hidden -= hand.len();
        it.hand.extend(hand);
        let found = arrival(tables, [seats[0], &it], first, begins, shown);
        mine += odds * found.value().unwrap_or(0.5);
        read += odds * (found.mine + found.theirs);
    }
    let found = Arrival {
        mine: read * mine,
        theirs: read * (1.0 - mine),
        unread: 1.0 - read,
    };
    Some((found, hands.len()))
}

/// The same with both hands named: each side plans on what it sees, and the plans then meet.
fn both_as(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
    fine: (usize, usize),
    last: (usize, usize),
) -> Option<f64> {
    let race = |seats| Match {
        tables,
        seats,
        first,
        begins,
        seen: None,
        fine,
        read: RefCell::default(),
        shared: Some(shared),
    };
    let hidden = [unseen(seats[0]), unseen(seats[1])];
    let plan = |q: usize| {
        let mut sees = [&hidden[0], &hidden[1]];
        sees[q] = seats[q];
        let of = super::probe::timed("key plan", || {
            key(&|into| ((q, first, begins), (tables, sees), fine).bits(into))
        });
        let turns = [q, 1 - q, q];
        let made = || super::probe::timed("plan", || race(sees).improve([FIRST; 2], &turns)[q]);
        shares(&shared.plans, of, made)
    };
    let plans = [0, 1].map(plan);
    let real = race(seats);
    let both = [0, 1].map(|q| real.hazard(q, plans, last));
    // (won less lost, and a trace of who lasts longer)
    let value = real.told(&both).value().map(|v| 2.0 * v - 1.0);
    value.map(|v| (1.0 - LATER) * v + LATER * (lasts(&both[1]) - lasts(&both[0])))
}

pub fn both_blind(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
) -> Option<f64> {
    both_as(tables, seats, first, begins, shared, FINE, FINE)
}
pub fn both_rough_fine(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
) -> Option<f64> {
    both_as(tables, seats, first, begins, shared, ROUGH, FINE)
}
pub fn both_fine_rough(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
) -> Option<f64> {
    both_as(tables, seats, first, begins, shared, FINE, ROUGH)
}
pub fn both_rough_near(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
) -> Option<f64> {
    both_as(tables, seats, first, begins, shared, ROUGH, NEAR)
}
pub fn both_rough(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shared: &Shared,
) -> Option<f64> {
    both_as(tables, seats, first, begins, shared, ROUGH, ROUGH)
}
/// A side for the record: its chance to win on each renewal given it has not, and what it does with its cards.
pub struct Told {
    pub hazards: Vec<f64>,
    pub plan: String,
}
impl Told {
    /// The chance to have arrived by each renewal, were it alone.
    pub fn by(&self) -> Vec<f64> {
        let left = self.hazards.iter().scan(1.0, |left, h| {
            *left *= 1.0 - h;
            Some(1.0 - *left)
        });
        left.collect()
    }
}

/// For the record: both sides, mine first.
pub fn told(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shown: bool,
) -> [Told; 2] {
    told_apart(tables, seats, first, begins, shown, FINE).1
}

/// The same with who arrives first, so many ways to draw told apart: how far a value is from what more of them would say.
pub fn told_apart(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shown: bool,
    fine: (usize, usize),
) -> (Arrival, [Told; 2]) {
    let race = Match {
        tables,
        seats,
        first,
        begins,
        seen: (!shown).then(|| unseen(seats[0])),
        fine,
        read: RefCell::default(),
        shared: None,
    };
    let (plans, both, found) = race.settle();
    let told = [0, 1].map(|q| Told {
        hazards: both[q].to_vec(),
        plan: format!("{:?}", plans[q]),
    });
    (found, told)
}

/// Nothing of what this card does is read: it is worth what a blank card is, for want of reading and not by judgement.
pub fn silent(table: &Table, card: usize) -> bool {
    let known = &table.cards[card];
    let piece = table.lines.iter().flat_map(|l| &l.needs);
    let piece = piece
        .flat_map(|n| &n.ways)
        .any(|w| usize::from(w.card) == card);
    let taken = matches!(
        known.brake,
        Some(Brake::Kill { .. } | Brake::Counter { .. })
    );
    let held = known.pins.is_some() || known.rent > 0 || !known.sweeps.is_empty();
    !(known.land
        || taken
        || piece
        || held
        || known.sees > 0
        || known.opens
        || known.sends.is_some())
        && threat(known, card, false).is_none()
}

#[cfg(test)]
mod tests {
    use super::super::duel::{
        Body, Cost, Line, Lock, Need, Source, Sweep, Throw, Unit, Way as Meets,
    };
    use super::*;
    use crate::deck::line_odds::comb;

    /// The other side has the turn, its draw behind it.
    const BEHIND: Option<Begins> = Some(Begins::Main { drops: 1 });
    fn is(found: f64, expected: f64) {
        assert!((found - expected).abs() < 1e-9, "{found}, not {expected}");
    }
    fn seat(lands: usize, pool: &[u8]) -> Seat {
        let one = Source {
            made: 1,
            colours: 8,
            life: 0,
        };
        Seat {
            life: 20.0,
            library: 40,
            pool: pool.to_vec(),
            sources: vec![one; lands],
            ..Seat::default()
        }
    }
    fn piece() -> Card {
        Card {
            cost: Cost {
                mana: 1,
                ..Cost::default()
            },
            stays: true,
            ..Card::default()
        }
    }
    fn wins(needs: &[u8]) -> Line {
        let need = |card: &u8| Need {
            ways: vec![Meets {
                card: *card,
                cost: piece().cost,
                ..Meets::default()
            }],
            stays: true,
            binned: vec![],
            passing: vec![],
        };
        Line {
            needs: needs.iter().map(need).collect(),
            wins: true,
            ..Line::default()
        }
    }

    #[test]
    fn a_threat_paid_with_the_graveyard_is_nothing_while_it_is_closed() {
        // seven helpers, two of them creatures: the rest are cards of the graveyard
        let mut big = Card {
            body: Some(Body {
                power: 8.0,
                toughness: 8.0,
                ..Body::default()
            }),
            stays: true,
            ..Card::default()
        };
        (big.cost.helpers, big.cost.creatures) = (7, 2);
        let land = Card {
            land: true,
            bins: true,
            ..Card::default()
        };
        let table = Table {
            cards: vec![land, big],
            ..Table::default()
        };
        let empty = Table::default();
        let mut me = seat(3, &[20, 20]);
        me.units = vec![there(Body::default()), there(Body::default())];
        me.graveyard = vec![0; 3];
        let it = seat(0, &[]);
        let won =
            |me: &Seat| Sheet::new([&table, &empty], [me, &it], None, BEHIND, [FIRST; 2]).won(8);
        assert!(won(&me) > 0.0);
        me.locks.push(Lock {
            graveyard: true,
            lines: 0,
        });
        is(won(&me), 0.0);
    }

    /// Promise: a piece fetched is worth the needs it takes away, and an arrival already spent takes away none.
    #[test]
    fn the_piece_that_was_missing_changes_the_race_and_the_one_who_fetched_it_does_not() {
        let mut line = wins(&[0, 1]);
        // (the first need is card 2 in the graveyard, which card 0 puts there as it enters)
        (line.needs[0].binned, line.needs[0].passing) = (vec![2], vec![0]);
        let mine = Table {
            cards: vec![piece(); 4],
            lines: vec![line],
        };
        let none = Table {
            cards: vec![Card::default()],
            lines: vec![],
        };
        let (mut me, it) = (seat(4, &[2, 0, 1, 37]), seat(0, &[40]));
        me.play = vec![(0, 0), (1, 0)];
        let won =
            |me: &Seat| Sheet::new([&mine, &none], [me, &it], None, BEHIND, [FIRST; 2]).won(0);
        // one draw, two copies of the card that fetches
        is(won(&me), 2.0 / 40.0);
        me.graveyard = vec![2];
        is(won(&me), 1.0);
    }

    #[test]
    fn a_line_comes_as_often_as_all_its_pieces_are_drawn() {
        let mut mine = Table {
            cards: vec![piece(), piece(), piece(), Card::default()],
            lines: vec![wins(&[0, 1])],
        };
        let none = Table {
            cards: vec![Card::default()],
            lines: vec![],
        };
        let (me, it) = (seat(4, &[4, 4, 4, 28]), seat(0, &[40]));
        let miss = |copies: i64, n: i64| comb(40 - copies, n) as f64 / comb(40, n) as f64;
        let read = |mine: &Table| {
            let sheet = Sheet::new([mine, &none], [&me, &it], None, BEHIND, [FIRST; 2]);
            (0..8).map(|n| sheet.won(n)).collect::<Vec<f64>>()
        };
        for (n, found) in read(&mine).into_iter().enumerate() {
            let n = n as i64 + 1;
            is(found, 1.0 - 2.0 * miss(4, n) + miss(8, n));
        }
        // two lines that share a piece: the same cards, counted once
        mine.lines.push(wins(&[0, 2]));
        for (n, found) in read(&mine).into_iter().enumerate() {
            let n = n as i64 + 1;
            is(found, 1.0 - miss(4, n) - miss(8, n) + miss(12, n));
        }
    }

    #[test]
    fn an_attack_takes_its_time_and_a_blocker_stops_one() {
        let none = Table {
            cards: vec![Card::default()],
            lines: vec![],
        };
        let mut me = seat(0, &[40]);
        me.units = vec![Unit {
            body: Body {
                power: 5.0,
                toughness: 5.0,
                ..Body::default()
            },
            card: None,
            tapped: false,
            since: 0,
        }];
        let mut it = seat(0, &[40]);
        let blocks = Plan { holds: 1, ..FIRST };
        let when = |me: &Seat, it: &Seat| {
            let sheet = Sheet::new([&none, &none], [me, it], None, BEHIND, [FIRST, blocks]);
            sheet.hazard().iter().position(|h| *h >= 1.0)
        };
        assert_eq!(when(&me, &it), Some(3));
        it.units = me.units.clone();
        assert_eq!(when(&me, &it), None);
        // (a small one dies, and stops one attack)
        it.units[0].body = Body {
            power: 1.0,
            toughness: 1.0,
            ..Body::default()
        };
        assert_eq!(when(&me, &it), Some(4));
        me.units[0].body.flies = true;
        assert_eq!(when(&me, &it), Some(3));
    }

    #[test]
    fn what_opens_a_lock_is_used_when_it_is_worth_more_so() {
        // a line that is closed, and the card that opens it is a creature too
        let opener = Card {
            opens: true,
            body: Some(Body {
                power: 1.0,
                toughness: 1.0,
                flies: true,
                ..Body::default()
            }),
            ..piece()
        };
        let mine = Table {
            cards: vec![opener, piece(), Card::default()],
            lines: vec![wins(&[1])],
        };
        let none = Table {
            cards: vec![Card::default()],
            lines: vec![],
        };
        let mut me = seat(3, &[0, 0, 40]);
        me.hand = vec![0, 1];
        me.locks = vec![Lock {
            graveyard: false,
            lines: 1,
        }];
        let it = seat(0, &[40]);
        is(
            arrival([&mine, &none], [&me, &it], 0, Begins::Turn, true).mine,
            1.0,
        );
        // without it: only what the lock leaves
        me.hand = vec![1];
        assert_eq!(
            arrival([&mine, &none], [&me, &it], 0, Begins::Turn, true).value(),
            None
        );
    }

    /// How much more I win than lose with this card added to my hand, less that with a blank one.
    fn worth(cards: [Card; 2], me: &Seat, it: &Seat, their: &Table) -> f64 {
        let table = Table {
            cards: cards.to_vec(),
            lines: vec![],
        };
        let with = |card: u8| {
            let mut me = me.clone();
            me.hand.push(card);
            let found = arrival([&table, their], [&me, it], 0, Begins::Turn, true);
            found.mine - found.theirs
        };
        with(0) - with(1)
    }
    fn beast(power: f64, toughness: f64) -> Body {
        Body {
            power,
            toughness,
            flies: true,
            ..Body::default()
        }
    }
    fn there(body: Body) -> Unit {
        Unit {
            body,
            card: None,
            tapped: false,
            since: 0,
        }
    }
    fn spell(mana: u8) -> Card {
        Card {
            cost: Cost {
                mana,
                ..Cost::default()
            },
            ..Card::default()
        }
    }
    fn plain() -> Table {
        Table {
            cards: vec![Card::default()],
            lines: vec![],
        }
    }

    #[test]
    fn a_removal_is_worth_the_attacker_it_kills_and_nothing_without_one() {
        let bolt = Card {
            burn: 3.0,
            brake: Some(Brake::Kill { upto: 3.0 }),
            ..spell(1)
        };
        let blank = Card::default();
        let mut me = seat(3, &[0, 40]);
        let mut it = seat(3, &[40]);
        me.units = vec![there(beast(3.0, 3.0))];
        // (they are a turn ahead)
        it.units = vec![there(beast(4.0, 3.0))];
        let cards = || [bolt.clone(), blank.clone()];
        assert!(worth(cards(), &me, &it, &plain()) > 0.9);
        // it does not kill that one, and three damage saves no turn
        it.units = vec![there(beast(4.0, 4.0))];
        is(worth(cards(), &me, &it, &plain()), 0.0);
        // at the player it is worth the turn it saves (not the first: their creature is untapped then, and blocks)
        it.life = 12.0;
        me.life = 16.0;
        assert!(worth(cards(), &me, &it, &plain()) > 0.9);
    }

    #[test]
    fn one_answer_more_never_speeds_the_other_side_up() {
        let kill = |upto: f64| Card {
            brake: Some(Brake::Kill { upto }),
            ..spell(1)
        };
        // (a blocker that stops one attack, a removal for the small one, a removal for any)
        let their = Table {
            cards: vec![Card::default(), kill(3.0), kill(9.0)],
            lines: vec![],
        };
        let mut me = seat(0, &[40]);
        me.units = [(2.0, 2.0), (3.0, 3.0), (5.0, 5.0)]
            .map(|(power, toughness)| there(beast(power, toughness)))
            .to_vec();
        let by = |answers: &[u8]| {
            let mut it = seat(3, &[40, 0, 0]);
            it.units = vec![there(beast(1.0, 1.0))];
            it.hand = answers.to_vec();
            let blocks = Plan { holds: 1, ..FIRST };
            let none = plain();
            let sheet = Sheet::new([&none, &their], [&me, &it], None, BEHIND, [FIRST, blocks]);
            (0..MOST).map(|n| sheet.won(n)).collect::<Vec<f64>>()
        };
        for hand in [&[1][..], &[2], &[1, 1], &[1, 2], &[2, 2]] {
            let (fewer, all) = (by(&hand[1..]), by(hand));
            let never = fewer.iter().zip(&all).all(|(a, b)| *b <= a + 1e-9);
            assert!(never, "{hand:?}: {all:?}, {fewer:?} without the first");
        }
    }

    /// Promise: an answer that takes a card with it is held only with a card that fits, at the exact odds of both; with the mana it
    /// needs none.
    #[test]
    fn an_answer_that_takes_a_card_counts_only_with_one_that_fits() {
        let taxed = Cost {
            others: 1,
            ..Cost::default()
        };
        let force = |full: u8| Card {
            cost: taxed,
            // (the second card of the table, and no other)
            fits: 1 << 1,
            full: Some(spell(full).cost),
            brake: Some(Brake::Counter { unless: None }),
            ..Card::default()
        };
        // ten cards unseen, three of them in hand: one such answer, two that fit
        let read = |full: u8| {
            let their = Table {
                cards: vec![force(full), Card::default(), Card::default()],
                lines: vec![],
            };
            let mine = Table {
                cards: vec![piece(), Card::default()],
                lines: vec![wins(&[0])],
            };
            let mut me = seat(1, &[0, 40]);
            me.hand = vec![0];
            let mut it = seat(5, &[1, 2, 7]);
            (it.hidden, it.library) = (3, 7);
            let (tables, seats) = ([&mine, &their], [&me, &it]);
            told(tables, seats, 0, Begins::Turn, true)[0].by()[0]
        };
        // my only piece is stopped as often as both are there
        is(read(60), 1.0 - 0.125);
        is(read(5), 1.0 - 0.3);
    }

    /// Promise: nobody is kept from winning by the removals it may draw later: the mana goes to what wins.
    #[test]
    fn what_is_still_to_draw_does_not_take_the_mana_of_what_wins() {
        let jolt = Card {
            burn: 3.0,
            brake: Some(Brake::Kill { upto: 3.0 }),
            ..spell(1)
        };
        let their = Table {
            cards: vec![jolt],
            lines: vec![],
        };
        let mine = Table {
            cards: vec![Card {
                body: Some(beast(3.0, 3.0)),
                ..spell(3)
            }],
            lines: vec![],
        };
        // one land, one such card held and all the others to draw: enough for three life, and for six
        let (mut me, mut it) = (seat(4, &[5]), seat(1, &[20]));
        (me.hand, it.hand) = (vec![0], vec![0]);
        for life in [3.0, 6.0] {
            me.life = life;
            let found = arrival([&mine, &their], [&me, &it], 1, Begins::Turn, true);
            assert_eq!((found.theirs, life), (1.0, life), "{found:?}");
        }
    }

    /// Promise: what positions read before leave to the next ones changes no value, to the last digit.
    #[test]
    fn a_value_is_the_same_whatever_was_read_before() {
        let their = Table {
            cards: vec![
                Card {
                    burn: 3.0,
                    brake: Some(Brake::Kill { upto: 3.0 }),
                    ..spell(1)
                },
                Card {
                    body: Some(beast(4.0, 4.0)),
                    ..spell(2)
                },
                Card::default(),
            ],
            lines: vec![],
        };
        let mine = Table {
            cards: vec![piece(), their.cards[1].clone(), Card::default()],
            lines: vec![wins(&[0])],
        };
        let hands: [&[u8]; 2] = [&[0, 1], &[1, 2]];
        let of = |hand: &[u8]| {
            let mut seat = seat(2, &[2, 3, 7]);
            for card in hand {
                seat.pool[usize::from(*card)] -= 1;
            }
            seat.hand = hand.to_vec();
            seat
        };
        let shared = Shared::default();
        for (me, it) in hands.iter().flat_map(|me| hands.map(|it| (of(me), of(it)))) {
            let read = |shared: &Shared| {
                let seats = [&me, &it];
                both_blind([&mine, &their], seats, 0, Begins::Turn, shared).map(f64::to_bits)
            };
            assert_eq!(read(&shared), read(&Shared::default()));
        }
        // (two hands each make four plans, and not two for each pair)
        assert_eq!(shared.plans.borrow().len(), 4);
    }

    #[test]
    fn a_removal_still_to_draw_opens_the_way() {
        let mine = |brake| Table {
            cards: vec![Card { brake, ..spell(1) }, Card::default()],
            lines: vec![],
        };
        let (mut me, mut it) = (seat(4, &[10, 30]), seat(4, &[40]));
        me.units = vec![there(beast(4.0, 4.0))];
        it.units = vec![there(beast(5.0, 5.0))];
        let waits = Plan { holds: 2, ..FIRST };
        let won = |table: &Table| {
            let none = plain();
            Sheet::new([table, &none], [&me, &it], None, BEHIND, [FIRST, waits]).won(MOST - 1)
        };
        is(won(&mine(None)), 0.0);
        assert!(won(&mine(Some(Brake::Kill { upto: 5.0 }))) > 0.5);
    }

    #[test]
    fn a_land_slows_the_other_side_by_what_it_takes_away() {
        let land = Card {
            land: true,
            stays: true,
            ..Card::default()
        };
        let sweep = Sweep {
            mana: 1,
            hits: 1,
            ..Sweep::default()
        };
        let lands = [
            Card {
                pins: Some((Cost::default(), 0)),
                ..land.clone()
            },
            Card {
                rent: 1,
                ..land.clone()
            },
            Card {
                sweeps: vec![sweep],
                ..land.clone()
            },
        ];
        let their = Table {
            cards: vec![Card {
                body: Some(beast(4.0, 4.0)),
                ..spell(2)
            }],
            lines: vec![],
        };
        let mut it = seat(0, &[0]);
        it.units = vec![Unit {
            card: Some(0),
            ..there(beast(4.0, 4.0))
        }];
        let value = |of: &Card, play: bool| {
            let mine = Table {
                cards: vec![of.clone(), Card::default()],
                lines: vec![],
            };
            let mut me = seat(2, &[0, 40]);
            me.units = vec![there(beast(1.0, 1.0))];
            if play {
                me.play = vec![(0, 0)];
            } else {
                me.hand = vec![0];
            }
            let found = arrival([&mine, &their], [&me, &it], 0, Begins::Turn, true);
            found.mine - found.theirs
        };
        for of in &lands {
            for play in [true, false] {
                let (with, without) = (value(of, play), value(&land, play));
                assert!(with > without + 0.5, "{of:?} {play}: {with}, {without}");
            }
        }
    }

    #[test]
    fn a_piece_wanted_in_the_graveyard_gets_there_from_the_hand() {
        let mut line = wins(&[0]);
        (line.needs[0].binned, line.needs[0].ways) = (vec![0], vec![]);
        let outlet = Card {
            throws: vec![Throw {
                card: 0,
                ..Throw::default()
            }],
            ..piece()
        };
        let mine = Table {
            cards: vec![Card::default(), outlet, Card::default()],
            lines: vec![line],
        };
        let won = |hand: &[u8], closed: bool| {
            let mut me = seat(4, &[0, 0, 40]);
            me.hand = hand.to_vec();
            let lock = Lock {
                graveyard: true,
                lines: 0,
            };
            me.locks.extend(closed.then_some(lock));
            let (none, it) = (plain(), seat(0, &[40]));
            Sheet::new([&mine, &none], [&me, &it], None, BEHIND, [FIRST; 2]).won(1)
        };
        is(won(&[0, 1], false), 1.0);
        is(won(&[0], false), 0.0);
        is(won(&[0, 1], true), 0.0);
    }

    #[test]
    fn a_hidden_hand_is_worth_the_average_of_the_hands_it_may_be() {
        let their = Table {
            cards: vec![
                Card {
                    burn: 3.0,
                    ..spell(1)
                },
                // (two that do the same)
                spell(2),
                spell(2),
            ],
            lines: vec![],
        };
        let mut me = seat(0, &[40]);
        (me.life, me.units) = (9.0, vec![there(beast(4.0, 4.0))]);
        let it = |hand: &[u8]| {
            let mut it = seat(2, &[6, 4, 10]);
            it.hidden = 2 - hand.len();
            for card in hand {
                it.pool[usize::from(*card)] -= 1;
            }
            it.hand = hand.to_vec();
            it
        };
        let none = plain();
        let read = |it: &Seat| {
            let found = arrival_by_hand([&none, &their], [&me, it], 0, Begins::Turn, true, 100);
            let (found, hands) = found.expect("few hands");
            (found.value().expect("a race"), hands)
        };
        let (value, hands) = read(&it(&[]));
        assert_eq!(hands, 3);
        // 20 cards, 6 of them burn
        let odds = [14.0 * 13.0, 2.0 * 6.0 * 14.0, 6.0 * 5.0].map(|n| n / 380.0);
        let named = [&[1, 2], &[0, 1], &[0, 0]].map(|hand| read(&it(hand)).0);
        is(value, odds.iter().zip(named).map(|(p, v)| p * v).sum());
        assert!(named[0] > named[2] + 0.1);
    }

    #[test]
    fn a_tax_is_worth_something_only_while_it_cannot_be_paid() {
        let tax = Card {
            brake: Some(Brake::Counter { unless: Some(1) }),
            cost: Cost {
                lands: 1,
                ..Cost::default()
            },
            ..Card::default()
        };
        let cards = || [tax.clone(), Card::default()];
        let their = Table {
            cards: vec![
                Card {
                    body: Some(beast(5.0, 5.0)),
                    stays: true,
                    ..spell(3)
                },
                Card::default(),
            ],
            lines: vec![],
        };
        let mut me = seat(3, &[0, 40]);
        me.units = vec![there(beast(4.0, 4.0))];
        // four attacks after the turn it is cast, and I need six in all: one turn late, they lose
        let mut it = seat(3, &[0, 40]);
        it.life = 24.0;
        it.hand = vec![0];
        assert!(worth(cards(), &me, &it, &their) > 0.9);
        it.sources = seat(5, &[]).sources;
        is(worth(cards(), &me, &it, &their), 0.0);
    }

    #[test]
    fn cards_seen_are_worth_what_they_find() {
        let look = Card {
            sees: 3,
            ..spell(1)
        };
        let winner = |card: u8| Table {
            cards: vec![look.clone(), Card::default(), piece()],
            lines: vec![wins(&[card])],
        };
        let mut it = seat(3, &[40]);
        it.units = vec![there(beast(5.0, 5.0))];
        let worth = |table: &Table, me: &Seat| {
            let with = |card: u8| {
                let mut me = me.clone();
                me.hand.push(card);
                arrival([table, &plain()], [&me, &it], 0, Begins::Turn, true).mine
            };
            with(0) - with(1)
        };
        let me = seat(3, &[0, 36, 4]);
        assert!(worth(&winner(2), &me) > 0.1);
        // the piece is held: there is nothing to look for
        let mut me = seat(3, &[0, 36, 4]);
        me.hand = vec![2];
        is(worth(&winner(2), &me), 0.0);
    }

    #[test]
    fn a_countered_line_needs_its_piece_again() {
        let mine = Table {
            cards: vec![piece(), Card::default()],
            lines: vec![wins(&[0])],
        };
        let counter = Card {
            brake: Some(Brake::Counter { unless: None }),
            ..Card::default()
        };
        let their = Table {
            cards: vec![counter, Card::default()],
            lines: vec![],
        };
        let mut me = seat(3, &[4, 36]);
        me.hand = vec![0];
        let mut it = seat(3, &[0, 40]);
        let read =
            |it: &Seat| Sheet::new([&mine, &their], [&me, it], None, BEHIND, [FIRST; 2]).won(0);
        is(read(&it), 1.0);
        it.hand = vec![0];
        is(read(&it), 0.1);
    }

    #[test]
    fn a_plan_against_me_is_made_on_what_is_seen_of_me() {
        // their creature can hold mine back or attack: it attacks when it does not know that I hold the removal
        let bolt = Card {
            brake: Some(Brake::Kill { upto: 3.0 }),
            burn: 3.0,
            ..spell(1)
        };
        let table = Table {
            cards: vec![bolt, Card::default()],
            lines: vec![],
        };
        let ground = |power: f64| {
            there(Body {
                flies: false,
                ..beast(power, 3.0)
            })
        };
        let mut me = seat(3, &[1, 39]);
        me.hand = vec![0];
        me.units = vec![ground(2.0)];
        let mut it = seat(3, &[40]);
        it.units = vec![ground(4.0)];
        for shown in [true, false] {
            let found = arrival([&table, &plain()], [&me, &it], 0, Begins::Turn, shown);
            assert!((found.mine + found.theirs + found.unread - 1.0).abs() < 1e-9);
        }
        let blind = unseen(&me);
        assert_eq!((blind.hand.len(), blind.hidden, blind.pool[0]), (0, 1, 2));
        // it never does better for not seeing
        let value = |shown| {
            let found = arrival([&table, &plain()], [&me, &it], 0, Begins::Turn, shown);
            found.mine - found.theirs
        };
        assert!(value(false) >= value(true) - 1e-9);
    }

    #[test]
    fn the_first_to_arrive_wins_and_a_turn_lost_changes_who_that_is() {
        // on their renewals 3, 4, 5: mine at 50, 30, 20 %, theirs at 20, 40, 40 %
        let hazards = |by: &[f64]| {
            let mut left = 1.0;
            let mut out = [0.0; MOST];
            for (h, p) in out.iter_mut().zip(by) {
                *h = if left > 1e-9 { p / left } else { 0.0 };
                left -= p;
            }
            out
        };
        let mine = hazards(&[0.0, 0.0, 0.5, 0.3, 0.2]);
        let theirs = hazards(&[0.0, 0.0, 0.2, 0.4, 0.4]);
        let slowed = hazards(&[0.0, 0.0, 0.0, 0.2, 0.4, 0.4]);
        let first = super::super::opened::in_turn;
        is(first(&mine, &theirs).0, 0.82);
        is(first(&theirs, &mine).1, 0.52);
        is(first(&slowed, &mine).1, 0.82);
    }

    #[test]
    fn a_hidden_hand_is_there_from_the_start() {
        // the same threat hidden in the hand, or known there: as soon when every card is that one
        let table = Table {
            cards: vec![Card {
                body: Some(beast(5.0, 5.0)),
                ..spell(1)
            }],
            lines: vec![],
        };
        let mut me = seat(3, &[40]);
        me.hidden = 3;
        let it = seat(0, &[40]);
        let read = |me: &Seat| {
            Sheet::new([&table, &plain()], [me, &it], None, BEHIND, [FIRST; 2]).hazard()
        };
        let hidden = read(&me);
        me.hidden = 0;
        me.hand = vec![0; 3];
        assert_eq!(hidden.iter().position(|h| *h >= 1.0), Some(2));
        assert_eq!(read(&me).iter().position(|h| *h >= 1.0), Some(2));
    }

    #[test]
    fn the_best_threat_seen_counts_and_not_their_average() {
        // two big ones and thirty eight that take one: it is as fast as the odds to hold a big one, no faster
        let body = |power| Card {
            body: Some(beast(power, power)),
            ..spell(3)
        };
        let table = Table {
            cards: vec![body(10.0), Card::default()],
            lines: vec![],
        };
        let mut me = seat(3, &[2, 38]);
        me.hidden = 5;
        let it = seat(0, &[40]);
        let sheet = Sheet::new([&table, &plain()], [&me, &it], None, BEHIND, [FIRST; 2]);
        // held or drawn by the first turn, two attacks later
        is(sheet.won(1), 0.0);
        let found = sheet.won(3);
        let by = |n| 1.0 - none(2, 40, n);
        assert!(found > 0.5 * by(6) && found <= by(9) + 1e-9, "{found}");
    }

    #[test]
    fn a_colour_no_land_gives_is_a_need() {
        let mut red = Card {
            body: Some(beast(20.0, 5.0)),
            ..spell(1)
        };
        red.cost.pips[3] = 1;
        let mut land = Card {
            land: true,
            ..Card::default()
        };
        let source = |colours: u8| Source {
            made: 1,
            colours,
            life: 0,
        };
        land.makes = Some(source(8));
        let table = Table {
            cards: vec![red, land, Card::default()],
            lines: vec![],
        };
        let mut me = seat(2, &[0, 10, 30]);
        me.hand = vec![0];
        let it = seat(0, &[40]);
        let read =
            |me: &Seat| Sheet::new([&table, &plain()], [me, &it], None, BEHIND, [FIRST; 2]).won(3);
        is(read(&me), 1.0);
        me.sources = vec![source(1); 2];
        let found = read(&me);
        is(found, 1.0 - none(10, 40, 3));
    }

    #[test]
    fn a_creature_that_grows_is_read_at_the_size_it_reaches() {
        let small = Body {
            power: 1.0,
            toughness: 1.0,
            flies: true,
            ..Body::default()
        };
        let grows = Card {
            body: Some(small),
            grown: Some(Grown {
                body: beast(3.0, 3.0),
                when: When::Types(2),
            }),
            ..spell(1)
        };
        let fuel = |types| Card {
            bins: true,
            types,
            ..spell(1)
        };
        let table = Table {
            cards: vec![grows, fuel(1), fuel(2)],
            lines: vec![],
        };
        let mut me = seat(3, &[0, 20, 20]);
        me.hand = vec![0];
        let mut it = seat(0, &[40]);
        it.life = 14.0;
        let when = |me: &Seat| {
            let sheet = Sheet::new([&table, &plain()], [me, &it], None, BEHIND, [FIRST; 2]);
            sheet.hazard().iter().position(|h| *h >= 1.0)
        };
        let grown = when(&me).expect("it wins");
        assert!(grown < 8, "{grown}");
        // nothing goes to a closed graveyard: fourteen attacks of one
        me.locks.push(Lock {
            graveyard: true,
            lines: 0,
        });
        assert_eq!(when(&me), Some(14));
    }

    #[test]
    fn an_answer_that_takes_a_second_card_is_worth_less_than_one_that_does_not() {
        // both deal with their creature at once; one costs me the threat I hold
        let kill = |others: u8| Card {
            brake: Some(Brake::Kill {
                upto: f64::INFINITY,
            }),
            cost: Cost {
                others,
                ..Cost::default()
            },
            ..Card::default()
        };
        let mine = Table {
            cards: vec![
                kill(0),
                kill(1),
                Card::default(),
                Card {
                    body: Some(beast(4.0, 4.0)),
                    ..spell(1)
                },
            ],
            lines: vec![],
        };
        let their = Table {
            cards: vec![
                Card {
                    body: Some(beast(3.0, 3.0)),
                    ..spell(4)
                },
                Card::default(),
            ],
            lines: vec![],
        };
        let mut it = seat(4, &[6, 34]);
        it.units = vec![there(beast(4.0, 4.0))];
        let worth = |card: u8| {
            let mut me = seat(3, &[0, 0, 40, 0]);
            me.hand = vec![3, card];
            arrival([&mine, &their], [&me, &it], 0, Begins::Turn, true)
        };
        let lead = |a: Arrival| a.mine - a.theirs;
        let (free, dear, none) = (lead(worth(0)), lead(worth(1)), lead(worth(2)));
        assert!(
            free > dear + 0.1 && free > none + 0.1,
            "{free} {dear} {none}"
        );
    }
}
