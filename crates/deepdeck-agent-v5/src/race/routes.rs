//! When a side wins, read from what its routes still need: no turn is played, no card drawn.
//!
//! A route is a list of needs, each a minimum: what is left over of one pays for no other, and what no route uses is worth
//! nothing. A line needs its pieces and their mana, all together: nothing, then all at once, and what it repeats after is not
//! counted. The attack needs enough creatures for long enough. The time is the renewals of the side (untap, draw, a land to play).
//!
//! The cards a side will have seen by its renewal n are counted by classes, lands, threats, pieces and the rest, with their exact
//! odds (hypergeometric), and all its routes are read on the same cards.
//!
//! What slows the other side is read through its arrival: a removal takes the attacks of one creature it can kill, a counterspell
//! one spell to come, a tax adds its mana to the first spell, each once. What has several uses has the best of them for its
//! player, and pays its own price (`Plan`).
//!
//! Neither side plans on what it does not see. The other side's plan is the best against the hand it may think I hold, any of my
//! unseen cards as likely as any other (`unseen`); I then answer that plan with the hand I have. Mine is made against its hidden
//! cards, counted the same way.
//!
//! Estimates, and no bounds: the threats still to draw count as their average and come evenly spread, cards that draw or look are
//! so many cards more, colours are not looked at, the other side blocks with what it has now. Not read at all: discard, abilities
//! that take life, lands destroyed, what puts a blocker in the air.

use super::duel::{Begins, Body, Brake, Card, Seat, Table};

/// The renewals read at most, and the share nobody has won that is small enough to stop.
pub const MOST: usize = 16;
const SMALL: f64 = 0.02;
/// The answers still to draw that are told apart.
const DRAWN: usize = 3;
/// What a whole race survived is worth beside a win: only to tell apart what the race itself leaves equal.
const LATER: f64 = 1e-3;
const NEVER: u8 = 100;

/// What a side does with the cards that have several uses. The best for it is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    /// The first card that can opens what is closed.
    opens: bool,
    /// Burn and what sends back go at creatures; off: burn at the player, and the card is the threat it is.
    shoots: bool,
    /// Taxes are used, at their price.
    taxes: bool,
    /// Cards that draw or look are paid for first.
    digs: bool,
    /// Its creatures block; off: they attack.
    holds: bool,
}
const FIRST: Plan = Plan {
    opens: false,
    shoots: false,
    taxes: true,
    digs: true,
    holds: false,
};

#[derive(Clone, Copy, Debug, Default)]
struct Threat {
    cost: f64,
    power: f64,
    toughness: f64,
    burn: f64,
    free: bool,
    haste: bool,
    mills: f64,
    /// Paid by creatures and graveyard cards: so many, and so many creatures at least.
    helpers: (f64, f64),
    /// In play already.
    there: bool,
}

/// What it does once the time is known.
#[derive(Clone, Copy, Debug, Default)]
struct Hits {
    attacks: f64,
    power: f64,
    toughness: f64,
    burn: f64,
    free: bool,
    there: bool,
}
impl Hits {
    fn all(&self) -> f64 {
        self.power * self.attacks + self.burn
    }
}

/// A line to the win: the cards that meet each need still open, and what it costs.
struct Way {
    needs: Vec<u64>,
    mana: f64,
    /// The renewals between the last piece and the win.
    late: usize,
    /// The cards that replace the piece hardest to find again, once countered.
    again: u64,
}

/// What the other side stops things with.
#[derive(Default)]
struct Answers {
    /// Held: the toughness each kills, and the renewal it can be paid on.
    kills: Vec<(f64, f64)>,
    counters: usize,
    tax: f64,
    sends: bool,
    /// Still to draw, by copies, and the toughness killed on average.
    drawn_kills: usize,
    drawn_counters: usize,
    drawn_upto: f64,
    size: usize,
    hidden: usize,
    blockers: Vec<Body>,
}

struct Sheet {
    life: f64,
    lands: f64,
    /// The mana of its first renewal, when that one has begun.
    now: Option<f64>,
    spent: f64,
    held_lands: usize,
    threats: Vec<Threat>,
    /// The average threat of the pool.
    drawn: Option<Threat>,
    ways: Vec<Way>,
    /// By class, the copies in the pool, and all of it.
    land_copies: usize,
    threat_copies: usize,
    pool: Vec<u8>,
    size: usize,
    hidden: usize,
    /// Cards seen more: once, less those given up, and for each card drawn.
    more: f64,
    each: f64,
    yard: f64,
    locked: bool,
    /// The draw steps behind it or known, and whether its attack is behind it.
    drawn_steps: usize,
    attacked: bool,
    answers: Answers,
}

/// The share of the renewals read before this side arrives.
fn lasts(hazard: &[f64; MOST]) -> f64 {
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
fn odds(copies: usize, size: usize, seen: usize, hits: usize) -> f64 {
    if hits > copies || hits > seen || seen - hits > size - copies {
        return 0.0;
    }
    chosen(copies, hits) * chosen(size - copies, seen - hits) / chosen(size, seen)
}
fn none(copies: usize, size: usize, seen: usize) -> f64 {
    // (one factor a card seen or a copy, whichever is the fewest)
    let (few, many) = (copies.min(seen), copies.max(seen));
    (0..few).fold(1.0, |all, i| {
        all * (size.saturating_sub(many + i)) as f64 / (size - i) as f64
    })
}
fn copies_of(pool: &[u8], cards: u64) -> usize {
    let of = pool.iter().take(64).enumerate();
    of.filter(|(c, _)| cards >> c & 1 == 1)
        .map(|(_, n)| usize::from(*n))
        .sum()
}

fn castable(card: &Card) -> bool {
    card.cost.mana < NEVER
}
/// It is used at creatures or not, as its player likes.
fn turns(card: &Card) -> bool {
    card.sends.is_some() || card.burn > 0.0 && matches!(card.brake, Some(Brake::Kill { .. }))
}
fn threat(card: &Card) -> Option<Threat> {
    let body = card.body.filter(|b| b.power > 0.0);
    (castable(card)
        && !card.land
        && (body.is_some() || card.burn > 0.0 || card.mills > 0 && card.body.is_some()))
    .then(|| Threat {
        cost: f64::from(card.cost.mana),
        power: body.map_or(0.0, |b| b.power),
        toughness: card.body.map_or(0.0, |b| b.toughness),
        burn: card.burn.max(0.0),
        free: body.is_some_and(|b| b.flies || b.apart),
        haste: body.is_some_and(|b| b.haste),
        mills: f64::from(card.mills),
        helpers: (f64::from(card.cost.helpers), f64::from(card.cost.creatures)),
        there: false,
    })
}

/// The rank of the card a plan opens with.
fn opener(table: &Table, hand: &[u8], plan: Plan) -> Option<usize> {
    let at = hand.iter().position(|c| table.cards[usize::from(*c)].opens);
    at.filter(|_| plan.opens)
}

impl Answers {
    fn new(table: &Table, seat: &Seat, plan: Plan) -> Self {
        let mana: f64 = seat.sources.iter().map(|s| f64::from(s.made)).sum();
        let mut out = Self {
            size: seat.pool.iter().map(|n| usize::from(*n)).sum(),
            hidden: seat.hidden,
            ..Self::default()
        };
        if plan.holds {
            let there = seat.units.iter().filter(|u| !u.body.apart);
            out.blockers = there.map(|u| u.body).collect();
        }
        let opening = opener(table, &seat.hand, plan);
        for (i, c) in seat.hand.iter().enumerate() {
            let card = &table.cards[usize::from(*c)];
            if Some(i) == opening || !castable(card) && card.sends.is_none() {
                continue;
            }
            if turns(card) && !plan.shoots {
                continue;
            }
            match card.brake {
                _ if card.sends.is_some() => out.sends = true,
                Some(Brake::Kill { upto }) => {
                    let late = (f64::from(card.cost.mana) - mana).max(0.0);
                    out.kills.push((upto, late));
                }
                Some(Brake::Counter { unless: None }) => out.counters += 1,
                Some(Brake::Counter { unless: Some(n) }) if plan.taxes => {
                    out.tax += f64::from(n);
                }
                _ => {}
            }
        }
        let mut upto = 0.0;
        for (c, n) in seat.pool.iter().enumerate().filter(|(_, n)| **n > 0) {
            let card = &table.cards[c];
            match card.brake.filter(|_| castable(card)) {
                Some(Brake::Kill { upto: one }) if !turns(card) || plan.shoots => {
                    out.drawn_kills += usize::from(*n);
                    upto += f64::from(*n) * one.min(20.0);
                }
                Some(Brake::Counter { unless: None }) => out.drawn_counters += usize::from(*n),
                _ => {}
            }
        }
        out.drawn_upto = upto / out.drawn_kills.max(1) as f64;
        out
    }
}

impl Sheet {
    fn new(
        tables: [&Table; 2],
        seats: [&Seat; 2],
        begins: Option<Begins>,
        plans: [Plan; 2],
    ) -> Self {
        let ([table, their], [me, it], [plan, other]) = (tables, seats, plans);
        let card = |c: &u8| &table.cards[usize::from(*c)];
        let begun = begins.filter(|b| *b != Begins::Turn);
        let made: f64 = me.sources.iter().map(|s| f64::from(s.made)).sum();
        let ties = it
            .play
            .iter()
            .filter(|(c, _)| their.cards[usize::from(*c)].ties.is_some());
        let mut lands = (made - ties.count() as f64).max(0.0);
        let mut hand = me.hand.clone();
        let (mut spent, mut more, mut held_lands) = (0.0, 0.0, 0);
        let opening = opener(table, &hand, plan);
        if let Some(at) = opening {
            let known = card(&hand.remove(at));
            spent += f64::from(known.face.unwrap_or(known.cost).mana);
        }
        // (the next cards, known: held already)
        hand.extend(me.top.iter().rev().take(2));
        let target = |upto: f64| it.units.iter().any(|u| u.body.toughness <= upto);
        let mut threats: Vec<Threat> = vec![];
        if !plan.holds {
            let there = me.units.iter().filter(|u| u.body.power > 0.0);
            threats.extend(there.map(|u| {
                Threat {
                    cost: u
                        .card
                        .map_or(0.0, |c| f64::from(card(&c).cost.mana.min(20))),
                    power: u.body.power,
                    toughness: u.body.toughness,
                    free: u.body.flies || u.body.apart,
                    haste: true,
                    there: true,
                    ..Threat::default()
                }
            }));
        }
        // (what is paid with the graveyard is worth nothing while no card goes there)
        let locked = opening.is_none() && me.locks.iter().any(|l| l.graveyard);
        let fits = |t: &Threat| !locked || t.helpers.0 <= t.helpers.1;
        let mut held: Vec<Threat> = vec![];
        for known in hand.iter().map(card) {
            held_lands += usize::from(known.land);
            let price = f64::from(known.cost.mana);
            if known.land || !castable(known) {
                continue;
            }
            if turns(known) && plan.shoots {
                spent += known.sends.map_or(price, |c| f64::from(c.mana));
                continue;
            }
            held.extend(threat(known).filter(fits));
            match known.brake {
                Some(Brake::Kill { upto }) if !turns(known) && target(upto) => spent += price,
                Some(Brake::Counter { unless }) if unless.is_none() || plan.taxes => {
                    spent += price;
                    more -= f64::from(known.cost.others);
                    // (the land goes back to the hand: one land drop to put it there again)
                    lands = (lands - f64::from(known.cost.lands)).max(0.0);
                    held_lands += usize::from(known.cost.lands);
                }
                _ => {}
            }
            if known.sees > 0 && plan.digs && known.body.is_none() {
                spent += price;
                more += f64::from(known.sees);
            }
        }
        let rate = |t: &Threat| (t.power + t.burn + t.mills) / (1.0 + t.cost + t.helpers.0);
        held.sort_by(|a, b| rate(b).total_cmp(&rate(a)));
        threats.extend(held);
        // the lines, and the cards that are their pieces
        let closed = me
            .locks
            .iter()
            .filter(|_| opening.is_none())
            .fold(0, |all, l| all | l.lines);
        let mut pieces = 0u64;
        let mut ways = vec![];
        for (i, line) in table.lines.iter().enumerate().take(64) {
            let ends = line.wins || line.burn >= it.life;
            let big = line
                .body
                .is_some_and(|b| b.power >= it.life && (b.flies || b.apart || it.units.is_empty()));
            if closed >> i & 1 == 1 || !(ends || big) {
                continue;
            }
            let mut there: Vec<u8> = me.play.iter().map(|p| p.0).collect();
            let mut held = hand.clone();
            let mut way = Way {
                needs: vec![],
                mana: spent,
                late: usize::from(!ends),
                again: 0,
            };
            let mut possible = true;
            let mut rarest = usize::MAX;
            for need in &line.needs {
                let meets = |c: &u8| need.ways.iter().any(|w| w.card == *c);
                if need.binned.iter().any(|c| me.graveyard.contains(c)) {
                    continue;
                }
                if let Some(at) = there.iter().position(|c| need.stays && meets(c)) {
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
                possible &= cost < NEVER;
                if let Some(at) = held.iter().position(meets) {
                    held.remove(at);
                    continue;
                }
                possible &= copies > 0;
                way.needs.push(of);
            }
            if possible {
                ways.push(way);
            }
        }
        // (the shortest lines first, and few of them)
        ways.sort_by(|a, b| {
            a.needs
                .len()
                .cmp(&b.needs.len())
                .then(a.mana.total_cmp(&b.mana))
        });
        ways.truncate(4);
        ways.iter().flat_map(|w| &w.needs).for_each(|n| pieces |= n);
        let (mut land_copies, mut many, mut free, mut each) = (0, 0, 0, 0.0);
        let mut sum = Threat::default();
        for (c, n) in me.pool.iter().enumerate().filter(|(_, n)| **n > 0) {
            let known = &table.cards[c];
            let (copies, n) = (usize::from(*n), f64::from(*n));
            if castable(known) {
                each += f64::from(known.sees) * n;
            }
            if c < 64 && pieces >> c & 1 == 1 {
                continue;
            }
            if known.land {
                land_copies += copies;
            } else if let Some(one) =
                threat(known).filter(|t| fits(t) && !(turns(known) && plan.shoots))
            {
                many += copies;
                free += if one.free { copies } else { 0 };
                sum.cost += n * one.cost;
                sum.power += n * one.power;
                sum.toughness += n * one.toughness;
                sum.burn += n * one.burn;
                sum.mills += n * one.mills;
                sum.helpers.0 += n * one.helpers.0;
                sum.helpers.1 += n * one.helpers.1;
            }
        }
        let drawn = (many > 0).then(|| {
            let n = many as f64;
            Threat {
                cost: sum.cost / n,
                power: sum.power / n,
                toughness: sum.toughness / n,
                burn: sum.burn / n,
                mills: sum.mills / n,
                helpers: (sum.helpers.0 / n, sum.helpers.1 / n),
                free: 2 * free > many,
                ..Threat::default()
            }
        });
        let size: usize = me.pool.iter().map(|n| usize::from(*n)).sum();
        let ready = me.ready.iter().map(|s| f64::from(s.made)).sum();
        Self {
            life: it.life,
            lands,
            now: begun.map(|_| ready),
            spent,
            held_lands,
            threats,
            drawn,
            ways,
            land_copies,
            threat_copies: many,
            pool: me.pool.clone(),
            size,
            hidden: me.hidden,
            more,
            each: each / size.max(1) as f64,
            yard: me.graveyard.len() as f64,
            locked,
            drawn_steps: usize::from(begun.is_some()) + me.top.len().min(2),
            attacked: matches!(begins, Some(Begins::After { .. })),
            answers: Answers::new(their, it, other),
        }
    }

    /// The cards of its pool it has seen by its renewal `n`, from 0.
    fn seen(&self, n: usize) -> usize {
        let steps = (n + 1).saturating_sub(self.drawn_steps) as f64;
        let paid = self.now.is_none_or(|m| m >= 1.0) && self.lands >= 1.0;
        let more = if n > 0 || paid { self.more } else { 0.0 };
        let cards = self.hidden as f64 + (steps + more).max(0.0) * (1.0 + self.each).min(2.0);
        (cards.round() as usize).min(self.size)
    }

    /// The mana of its renewal `i` when `lands` of them were drawn by `n`.
    fn mana(&self, i: usize, n: usize, lands: usize) -> f64 {
        let drops = (self.held_lands + lands * (i + 1) / (n + 1)).min(i + 1) as f64;
        match self.now {
            Some(ready) if i == 0 => ready + drops,
            _ => self.lands + drops,
        }
    }

    /// What each threat does by the renewal `n`: those there, those held, then `most` in all.
    fn hits(&self, n: usize, lands: usize, most: usize) -> Vec<Hits> {
        let known = self.threats.len();
        let (mut spent, mut creatures, mut yard) = (self.spent, 0.0, self.yard);
        let mut tax = self.answers.tax;
        let mut all = [0.0; MOST];
        let mut sum = 0.0;
        for (i, total) in all.iter_mut().enumerate().take(n + 1) {
            sum += self.mana(i, n, lands);
            *total = sum;
        }
        // (sent back: the strongest there, paid for again)
        let strongest = |of: &[Threat]| {
            let there = of.iter().enumerate().filter(|(_, t)| t.there);
            there
                .max_by(|a, b| a.1.power.total_cmp(&b.1.power))
                .map(|(x, _)| x)
        };
        let back = if self.answers.sends {
            strongest(&self.threats)
        } else {
            None
        };
        let mut out = Vec::with_capacity(most);
        for x in 0..most {
            let Some(one) = self.threats.get(x).copied().or(self.drawn) else {
                break;
            };
            let there = one.there && back != Some(x);
            let mut from = 0;
            if !there {
                spent += one.cost;
                if one.cost > 0.0 {
                    spent += std::mem::take(&mut tax);
                }
                let drawn = (x + 1).saturating_sub(known);
                let all_drawn = most.saturating_sub(known).max(1);
                from = if drawn > 0 {
                    (drawn * (n + 1)).div_ceil(all_drawn + 1)
                } else {
                    0
                };
                while from <= n && all[from] < spent {
                    from += 1;
                }
                if one.helpers.0 > 0.0 {
                    // (what is short comes with the creatures and the cards of the renewals to come)
                    let short = (one.helpers.0 - creatures - yard).max(one.helpers.1 - creatures);
                    let pace = if self.locked { 0.5 } else { 1.5 };
                    from = from.max((short.max(0.0) / pace).ceil() as usize);
                }
                if from > n {
                    out.push(Hits::default());
                    continue;
                }
            }
            let haste = one.haste && (there || !one.there);
            creatures += f64::from(u8::from(one.power > 0.0));
            if !self.locked {
                yard += one.mills;
            }
            let gone = usize::from(self.attacked && from == 0 && haste);
            out.push(Hits {
                attacks: (n + usize::from(haste) - from).saturating_sub(gone) as f64,
                power: one.power,
                toughness: one.toughness,
                burn: one.burn,
                free: one.free,
                there,
            });
        }
        out
    }

    /// What the first `some` of them take by the renewal `n`, `more` answers drawn: each stops the most it can, and one thing.
    fn taken(&self, hits: &[Hits], n: usize, more: usize) -> f64 {
        let mut left = [0.0f64; 40];
        let hits = &hits[..hits.len().min(40)];
        let it = &self.answers;
        for (l, h) in left.iter_mut().zip(hits) {
            *l = h.power * h.attacks;
        }
        let mut burn: f64 = hits.iter().map(|h| h.burn).sum();
        let mut struck = 0u64;
        let drawn = it.drawn_kills + it.drawn_counters;
        let kills = if drawn > 0 {
            (more * it.drawn_kills + drawn / 2) / drawn
        } else {
            0
        };
        for i in 0..it.counters + (more - kills) {
            // (one that is drawn is there for what comes after)
            let share = if i < it.counters { 1.0 } else { 0.5 };
            let aims = hits
                .iter()
                .enumerate()
                .filter(|(x, h)| !h.there && struck >> x & 1 == 0);
            let best = aims.max_by(|a, b| a.1.all().total_cmp(&b.1.all()));
            let Some((x, h)) = best.filter(|(_, h)| h.all() > 0.0) else {
                break;
            };
            struck |= 1 << x;
            left[x] *= 1.0 - share;
            burn -= share * h.burn;
        }
        for i in 0..it.kills.len() + kills {
            let (upto, late) = it.kills.get(i).copied().unwrap_or_else(|| {
                let drawn = (i - it.kills.len() + 1) as f64;
                (it.drawn_upto, drawn * (n + 1) as f64 / (kills + 1) as f64)
            });
            let aims = hits.iter().enumerate();
            let aims =
                aims.filter(|(x, h)| h.power > 0.0 && h.toughness <= upto && struck >> x & 1 == 0);
            // (it attacks until the answer is there)
            let lost = |x: usize, h: &Hits| (left[x] - h.power * late.min(h.attacks)).max(0.0);
            let best = aims.map(|(x, h)| (x, lost(x, h)));
            let best = best.max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((x, lost)) = best.filter(|(_, l)| *l > 0.0) else {
                break;
            };
            struck |= 1 << x;
            left[x] -= lost;
        }
        // (a blocker that dies alone stops one attack)
        let grounds = hits.iter().enumerate();
        let grounds = grounds.filter(|(x, h)| !h.free && h.power > 0.0 && struck >> x & 1 == 0);
        for (b, (x, h)) in it.blockers.iter().zip(grounds) {
            let stops = b.toughness > h.power || b.power >= h.toughness;
            left[x] = if stops {
                0.0
            } else {
                (left[x] - h.power).max(0.0)
            };
        }
        burn + left.iter().sum::<f64>()
    }

    /// The fewest threats that take the life by the renewal `n`; more than there are: none do.
    fn fewest(&self, hits: &[Hits], n: usize, more: usize) -> usize {
        let (mut low, mut high) = (0, hits.len() + 1);
        while low < high {
            let half = (low + high) / 2;
            if half <= hits.len() && self.taken(&hits[..half], n, more) < self.life {
                low = half + 1;
            } else {
                high = half;
            }
        }
        low
    }

    /// The chance that every need of one of the lines is met with `seen` cards of the `size` that are no land and no threat.
    fn pieced(&self, n: usize, mana: f64, seen: usize, size: usize) -> f64 {
        let ready = self.ways.iter();
        let ready = ready.filter(|w| w.mana + self.answers.tax <= mana && w.late <= n);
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
                all += sign * none(copies.min(size), size, seen.min(size));
            }
            out += if some.count_ones() % 2 == 1 {
                all
            } else {
                -all
            };
        }
        out.clamp(0.0, 1.0)
    }

    /// The chance to have won by its renewal `n`.
    fn won(&self, n: usize) -> f64 {
        let seen = self.seen(n);
        let it = &self.answers;
        let theirs = (it.hidden + n).min(it.size);
        let copies = it.drawn_kills + it.drawn_counters;
        let mut drawn = [0.0; DRAWN + 1];
        for e in 0..=copies.min(theirs) {
            drawn[e.min(DRAWN)] += odds(copies, it.size, theirs, e);
        }
        // (a line countered needs one more of the piece hardest to find)
        let counters = it.counters as i32;
        let open = none(it.drawn_counters, it.size.max(1), theirs);
        let again = self.ways.first().map_or(0.0, |w| {
            1.0 - none(
                copies_of(&self.pool, w.again).min(self.size),
                self.size.max(1),
                seen,
            )
        });
        let through = again.powi(counters) * (open + (1.0 - open) * again);
        let mut out = 0.0;
        for lands in 0..=self.land_copies.min(seen) {
            let p = odds(self.land_copies, self.size, seen, lands);
            if p < 1e-3 {
                continue;
            }
            let (size, left) = (self.size - self.land_copies, seen - lands);
            let most = self.threats.len() + self.threat_copies.min(left);
            let hits = self.hits(n, lands, most);
            let fewest: [usize; DRAWN + 1] = std::array::from_fn(|e| {
                if drawn[e] > 0.0 {
                    self.fewest(&hits, n, e)
                } else {
                    usize::MAX
                }
            });
            let mana = self.mana(n, n, lands);
            for threats in 0..=self.threat_copies.min(left) {
                let q = odds(self.threat_copies, size, left, threats);
                if q < 1e-3 {
                    continue;
                }
                let there = self.threats.len() + threats;
                let all = fewest.iter().zip(&drawn);
                let enough: f64 = all.filter(|(f, _)| **f <= there).map(|(_, p)| p).sum();
                let line = if self.ways.is_empty() || enough >= 1.0 {
                    0.0
                } else {
                    through * self.pieced(n, mana, left - threats, size - self.threat_copies)
                };
                out += p * q * (enough + (1.0 - enough) * line);
            }
        }
        out.min(1.0)
    }

    /// The chance to win on each renewal given nobody has.
    fn hazard(&self) -> [f64; MOST] {
        let mut out = [0.0; MOST];
        let mut before: f64 = 0.0;
        for (n, h) in out.iter_mut().enumerate() {
            if 1.0 - before < SMALL {
                *h = 1.0;
                break;
            }
            let now = self.won(n).max(before);
            *h = (now - before) / (1.0 - before);
            before = now;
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

/// The race with both sides' plans, each the best found for its side against the other's.
struct Match<'a> {
    tables: [&'a Table; 2],
    seats: [&'a Seat; 2],
    first: usize,
    begins: Begins,
    /// My side as the other sees it. None: it sees my hand.
    seen: Option<Seat>,
}

/// A side as the other sees it: its hand among its unseen cards.
pub fn unseen(seat: &Seat) -> Seat {
    let mut out = seat.clone();
    for card in out.hand.drain(..).chain(out.top.drain(..)) {
        out.pool[usize::from(card)] += 1;
    }
    out.hidden += seat.hand.len();
    out
}

impl Match<'_> {
    fn hazard(&self, q: usize, plans: [Plan; 2]) -> [f64; MOST] {
        let begins = (q == self.first).then_some(self.begins);
        let of = |x: usize| (self.tables[x], self.seats[x], plans[x]);
        let ((table, seat, plan), (their, it, other)) = (of(q), of(1 - q));
        Sheet::new([table, their], [seat, it], begins, [plan, other]).hazard()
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
    /// The other uses this side has, given its plan.
    fn others(&self, q: usize, plan: Plan) -> impl Iterator<Item = Plan> {
        let (table, seat, it) = (self.tables[q], self.seats[q], self.seats[1 - q]);
        let any = |of: &dyn Fn(&Card) -> bool| {
            seat.hand.iter().any(|c| of(&table.cards[usize::from(*c)]))
        };
        let taxes = |c: &Card| matches!(c.brake, Some(Brake::Counter { unless: Some(_) }));
        let targets = it.units.iter().any(|u| u.body.power > 0.0);
        [
            (!seat.locks.is_empty() && any(&|c| c.opens)).then_some(Plan {
                opens: !plan.opens,
                ..plan
            }),
            (targets && any(&turns)).then_some(Plan {
                shoots: !plan.shoots,
                ..plan
            }),
            any(&taxes).then_some(Plan {
                taxes: !plan.taxes,
                ..plan
            }),
            any(&|c| c.sees > 0 && c.body.is_none()).then_some(Plan {
                digs: !plan.digs,
                ..plan
            }),
            (targets && !seat.units.is_empty()).then_some(Plan {
                holds: !plan.holds,
                ..plan
            }),
        ]
        .into_iter()
        .flatten()
    }
    fn settle(&self) -> ([Plan; 2], [[f64; MOST]; 2], Arrival) {
        let Some(seen) = &self.seen else {
            return self.improve([FIRST; 2], &[0, 1, 0, 1]);
        };
        // (its plan first, against what it sees of me; then mine, against that plan)
        let theirs = Match {
            seats: [seen, self.seats[1]],
            seen: None,
            tables: self.tables,
            first: self.first,
            begins: self.begins,
        };
        let (plans, _, _) = theirs.improve([FIRST; 2], &[0, 1, 0, 1]);
        self.improve([FIRST, plans[1]], &[0, 0])
    }
    /// Each side in turn, one use at a time: a good answer to the other's plan, not a proof of the best.
    fn improve(
        &self,
        mut plans: [Plan; 2],
        turns: &[usize],
    ) -> ([Plan; 2], [[f64; MOST]; 2], Arrival) {
        let mut both = [self.hazard(0, plans), self.hazard(1, plans)];
        let mut found = self.told(&both);
        let ahead = |r: &Arrival, q: usize| {
            let lead = r.mine - r.theirs;
            if q == 0 { lead } else { -lead }
        };
        // (as likely to win either way: the way where the other side arrives later)
        let later = |both: &[[f64; MOST]; 2], q: usize| LATER * lasts(&both[1 - q]);
        for q in turns.iter().copied() {
            for bit in 0..5 {
                let Some(plan) = self.others(q, plans[q]).nth(bit) else {
                    break;
                };
                let mut tried = plans;
                tried[q] = plan;
                // (what only concerns its own way there leaves the other's as it is)
                let own = Plan {
                    opens: plan.opens,
                    digs: plan.digs,
                    ..plans[q]
                } == plan;
                let mut next = both;
                next[q] = self.hazard(q, tried);
                if !own {
                    next[1 - q] = self.hazard(1 - q, tried);
                }
                let result = self.told(&next);
                if ahead(&result, q) + later(&next, q) > ahead(&found, q) + later(&both, q) + 1e-9 {
                    (plans, both, found) = (tried, next, result);
                }
            }
        }
        (plans, both, found)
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
    };
    race.settle().2
}

/// The same with both hands named: each side plans on what it sees, and the plans then meet.
pub fn both_blind(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
) -> Option<f64> {
    let race = |seats| Match {
        tables,
        seats,
        first,
        begins,
        seen: None,
    };
    let hidden = [unseen(seats[0]), unseen(seats[1])];
    let mine = race([seats[0], &hidden[1]])
        .improve([FIRST; 2], &[0, 1, 0])
        .0[0];
    let theirs = race([&hidden[0], seats[1]])
        .improve([FIRST; 2], &[1, 0, 1])
        .0[1];
    let real = race(seats);
    let both = [0, 1].map(|q| real.hazard(q, [mine, theirs]));
    // (won less lost, and a trace of who lasts longer)
    let value = real.told(&both).value().map(|v| 2.0 * v - 1.0);
    value.map(|v| (1.0 - LATER) * v + LATER * (lasts(&both[1]) - lasts(&both[0])))
}

/// For the record: the hazards of both sides, mine first, and what each does with its cards.
pub fn told(
    tables: [&Table; 2],
    seats: [&Seat; 2],
    first: usize,
    begins: Begins,
    shown: bool,
) -> [(Vec<f64>, String); 2] {
    let race = Match {
        tables,
        seats,
        first,
        begins,
        seen: (!shown).then(|| unseen(seats[0])),
    };
    let (plans, both, _) = race.settle();
    [0, 1].map(|q| (both[q].to_vec(), format!("{:?}", plans[q])))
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
    !(known.land || taken || piece || known.sees > 0 || known.opens || known.sends.is_some())
        && threat(known).is_none()
}

#[cfg(test)]
mod tests {
    use super::super::duel::{Body, Cost, Line, Lock, Need, Source, Unit, Way as By};
    use super::*;
    use crate::deck::line_odds::comb;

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
            ways: vec![By {
                card: *card,
                cost: piece().cost,
                ..By::default()
            }],
            stays: true,
            binned: vec![],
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
            ..Card::default()
        };
        let table = Table {
            cards: vec![land, big],
            ..Table::default()
        };
        let empty = Table::default();
        let mut me = seat(3, &[20, 20]);
        let it = seat(0, &[]);
        let won = |me: &Seat| Sheet::new([&table, &empty], [me, &it], None, [FIRST; 2]).won(8);
        assert!(won(&me) > 0.0);
        me.locks.push(Lock {
            graveyard: true,
            lines: 0,
        });
        is(won(&me), 0.0);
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
            let sheet = Sheet::new([mine, &none], [&me, &it], None, [FIRST; 2]);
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
        let blocks = Plan {
            holds: true,
            ..FIRST
        };
        let when = |me: &Seat, it: &Seat| {
            let sheet = Sheet::new([&none, &none], [me, it], None, [FIRST, blocks]);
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

    /// My chance with this card added to my hand, less that with a blank one.
    fn worth(cards: [Card; 2], me: &Seat, it: &Seat, their: &Table) -> f64 {
        let table = Table {
            cards: cards.to_vec(),
            lines: vec![],
        };
        let with = |card: u8| {
            let mut me = me.clone();
            me.hand.push(card);
            let found = arrival([&table, their], [&me, it], 0, Begins::Turn, true);
            found.value().expect("a value")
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
        // at the player it is worth the turn it saves
        it.life = 15.0;
        me.life = 16.0;
        assert!(worth(cards(), &me, &it, &plain()) > 0.9);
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
        let read = |it: &Seat| Sheet::new([&mine, &their], [&me, it], None, [FIRST; 2]).won(0);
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
}
