//! A round trip that draws: each time round it gives back all it takes but cards of the library, so that it is made again until
//! the card looked for has come, whatever the order of the library. The trip is found with nothing known of my hand, neither
//! what it gives up nor what it draws, and played in the net to the end of the library. The cards worth looking for are those
//! with which a repetition that wins is there (`repeats`), read once with the library nearly whole and once with it nearly
//! empty.
//!
//! What it does not see: a trip that needs one certain card of my hand, a win that needs two cards that are not there, and the
//! opponent's answers, which are asked for apart.

use super::repeats::{
    Effort, Eye, Played, Repeated, again, answered, life, lost, of_mana, owed, repeated_from, round,
};
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::{Live, Map, Marking, Set, Sym, Transition, sym};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Moves of one round trip at most.
const TRIP: usize = 8;

/// The round trip that draws, and what for.
#[derive(Clone, Debug)]
pub struct Dig {
    /// What leads to the first round trip, then the round trip.
    pub before: Vec<Played>,
    pub trip: Vec<Played>,
    /// The cards each one takes from the library, and how many of them there can be.
    pub drawn: usize,
    pub rounds: usize,
    /// The cards that win once drawn, each with the last round it may come in and the line that wins once that round is over.
    pub wanted: Map<Sym, (usize, Vec<Played>)>,
    /// How likely one of them comes in time, over every order of the library: 1, it does in all of them.
    pub chance: f64,
}

/// What the cards at hand and those of the library give.
#[derive(Clone, Debug)]
pub enum Found {
    /// It wins, with this card of my hand or with none.
    Now(Option<Sym>, Repeated),
    Dig(Dig),
}

struct Node {
    from: Option<(usize, Played)>,
    depth: usize,
    m: Marking,
}

/// The position with nothing told of `side`'s hand but the copy of one card.
pub fn veiled(m: Marking, side: Sym, kept: Option<Sym>) -> Marking {
    let front = format!("hand:{side}:");
    let held = kept.map(|card| sym!("{front}{card}"));
    m.iter()
        .filter(|(p, _)| !p.starts_with(&front) || Some(*p) == held)
        .collect()
}

/// The places of a library: a dig takes from them and gives nothing back.
pub(crate) fn of_library(place: Sym, side: Sym) -> bool {
    ["lib", "top", "known"].iter().any(|zone| {
        let rest = place.strip_prefix(zone).and_then(|p| p.strip_prefix(':'));
        let rest = rest.and_then(|p| p.strip_prefix(side.as_str()));
        rest.is_some_and(|p| p.is_empty() || p.starts_with(':'))
    })
}

/// The moves a round trip that may draw is made of.
pub fn dig_round(net: &Live, side: Sym) -> Set<Sym> {
    round(net, side, &|place| {
        of_library(place, side) || of_mana(place)
    })
}

/// `script` played from `m`, my hand but `kept` not looked at: the position it leads to. None when a move of it is not there.
pub fn played_through(
    net: &Live,
    m: &Marking,
    side: Sym,
    script: &[Played],
    round: &Set<Sym>,
    kept: Option<Sym>,
) -> Option<Marking> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let veil = &|m: Marking| veiled(m, side, kept);
    let there = veil(m.clone());
    again(net, &there, (side, foe), script, &Eye { round, veil }).map(|(_, m)| m)
}

/// Whether `script` played from `m` leaves the opponent with a lost game.
pub fn wins_through(
    net: &Live,
    m: &Marking,
    side: Sym,
    script: &[Played],
    round: &Set<Sym>,
    kept: Option<Sym>,
) -> bool {
    let foe = net.players.iter().copied().find(|q| *q != side);
    let end = played_through(net, m, side, script, round, kept);
    foe.zip(end).is_some_and(|(foe, end)| lost(&end, foe))
}

/// The line that repeats a round trip until the opponent has lost, with this card of my hand and the rest of it not looked at.
pub fn won_with(
    net: &Live,
    m: &Marking,
    side: Sym,
    card: Sym,
    effort: Effort,
    more: &dyn Fn() -> bool,
) -> Option<Repeated> {
    let round = &dig_round(net, side);
    let veil = &|m: Marking| veiled(m, side, Some(card));
    let there = veil(m.clone());
    repeated_from(net, &there, side, effort, &Eye { round, veil }, more)
}

/// The first round trip found that takes cards of the library and gives the rest back, and the positions after each time round.
fn drawing_trip(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    eye: &Eye,
    more: &dyn Fn() -> bool,
) -> Option<(Dig, Vec<Marking>)> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let (lib, hand) = (sym!("lib:{side}"), sym!("hand:{side}"));
    let start = (eye.veil)(marking.clone());
    let order = |depth: usize, m: &Marking| {
        // (the cards drawn are not owed)
        let left = owed(&start, m, side) - (start.at(lib) - m.at(lib)).max(0.0);
        (depth as f64 + left.max(0.0)).to_bits()
    };
    let mut nodes: Vec<Node> = answered(net, start.clone(), side, vec![], eye)
        .into_iter()
        .filter(|(played, _)| played.is_empty())
        .map(|(_, m)| Node {
            from: None,
            depth: 0,
            m,
        })
        .collect();
    let mut seen: Set<MarkingKey> = nodes.iter().map(|node| node.m.key()).collect();
    let mut open: BinaryHeap<_> = (0..nodes.len())
        .map(|at| Reverse((order(0, &nodes[at].m), at)))
        .collect();
    let line_to = |nodes: &[Node], mut at: usize, stop: usize| {
        let mut line: Vec<Played> = vec![];
        while at != stop
            && let Some((from, played)) = &nodes[at].from
        {
            line.push(played.clone());
            at = *from;
        }
        line.reverse();
        line
    };
    let mut read = 0;
    while read < effort.positions && more() {
        let Some(Reverse((_, at))) = open.pop() else {
            break;
        };
        read += 1;
        let (m, depth) = (nodes[at].m.clone(), nodes[at].depth);
        // a round trip that ends here: from a position before it, cards drawn and none of my hand less
        let mut before = nodes[at].from.as_ref().map(|(from, _)| *from);
        while let Some(first) = before {
            before = nodes[first].from.as_ref().map(|(from, _)| *from);
            let was = &nodes[first].m;
            let drawn = was.at(lib) - m.at(lib);
            if drawn < 1.0 || m.at(hand) < was.at(hand) || life(&m, foe) > life(was, foe) {
                continue;
            }
            let trip = line_to(&nodes, at, first);
            let mut ends = vec![m.clone()];
            while (ends.len() + 1) * trip.len() <= effort.moves {
                let now = ends.last().expect("one time round");
                if now.at(lib) < drawn {
                    break; // (nothing is drawn from an empty library)
                }
                let Some((_, next)) = again(net, now, (side, foe), &trip, eye) else {
                    break;
                };
                if lost(&next, foe) || now.at(lib) - next.at(lib) != drawn {
                    break;
                }
                ends.push(next);
            }
            if ends.len() < 2 {
                continue; // it is not there again
            }
            let dig = Dig {
                before: line_to(&nodes, first, usize::MAX),
                trip,
                drawn: drawn as usize,
                rounds: ends.len(),
                wanted: Map::default(),
                chance: 0.0,
            };
            return Some((dig, ends));
        }
        if depth >= TRIP {
            continue;
        }
        let plays: Vec<Arc<Transition>> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| t.side == Some(side) && (t.is("cast") || t.is("activate")))
            .filter(|t| eye.round.contains(&t.id))
            .collect();
        for t in plays {
            let Some(next) = net.try_fire(&m, &t) else {
                continue;
            };
            for (played, m) in answered(net, next, side, vec![t.id], eye) {
                if lost(&m, foe) || !seen.insert(m.key()) {
                    continue;
                }
                open.push(Reverse((order(depth + 1, &m), nodes.len())));
                nodes.push(Node {
                    from: Some((at, played)),
                    depth: depth + 1,
                    m,
                });
            }
        }
    }
    None
}

/// `m` with one copy of `card` in my hand, and none in the library that a draw could name.
fn holding(m: &Marking, side: Sym, card: Sym) -> Marking {
    let front = format!("lib:{side}:");
    let mut out = m.clone();
    let there = sym!("{front}{card}");
    let left = out.at(there);
    let other = m.iter().map(|(p, _)| p);
    let other = other.filter(|p| p.starts_with(&front) && *p != there).max();
    if let Some(other) = other.filter(|_| left > 0.0) {
        out.take(there);
        out.add(other, left);
    }
    out.set(sym!("hand:{side}:{card}"), 1.0);
    out
}

/// How likely one of these cards (its copies, the last place in the library it may be at) comes in time, among `size`.
fn in_time(cards: &[(usize, usize)], size: usize) -> f64 {
    let mut late: Vec<(usize, usize)> = cards
        .iter()
        .map(|(copies, place)| (size - (*place).min(size), *copies))
        .collect();
    late.sort_unstable();
    let (mut none, mut placed) = (1.0, 0);
    for (after, copies) in late {
        for _ in 0..copies {
            none *= after.saturating_sub(placed) as f64 / (size - placed) as f64;
            placed += 1;
        }
    }
    1.0 - none
}

/// What a round trip that draws leads to from `marking`: a win with a card of my hand, or the cards to look for. None when there
/// is no such trip, or nothing to look for. `search` and `more` are asked now and then whether there is time left, for the trip
/// and for what it leads to.
pub fn dig(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    search: &dyn Fn() -> bool,
    more: &dyn Fn() -> bool,
) -> Option<Found> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let round = &dig_round(net, side);
    let request = sym!("drawReq:{side}");
    let draws = |t: &Transition| t.outputs.iter().any(|(p, _)| *p == request);
    if !net
        .transitions
        .all()
        .iter()
        .any(|t| round.contains(&t.id) && draws(t))
    {
        return None;
    }
    let unseen = &|m: Marking| veiled(m, side, None);
    let (mut dig, ends) = drawing_trip(
        net,
        marking,
        side,
        effort,
        &Eye {
            round,
            veil: unseen,
        },
        search,
    )?;
    let wins = |m: &Marking, card: Sym| {
        let veil = &|m: Marking| veiled(m, side, Some(card));
        let there = veil(holding(m, side, card));
        repeated_from(net, &there, side, effort, &Eye { round, veil }, more)
    };
    // those that take life from them come first: the others are read in the time that is left
    let hurts = sym!("lifeLost:{foe}");
    let strikes: Set<Sym> = net
        .transitions
        .all()
        .iter()
        .filter(|t| t.outputs.iter().any(|(p, _)| *p == hurts))
        .filter_map(|t| t.card)
        .collect();
    let named = |zone: &str| -> Vec<(Sym, usize)> {
        let front = format!("{zone}:{side}:");
        let held = marking.iter().filter(|(_, n)| *n >= 1.0);
        let mut held: Vec<(Sym, usize)> = held
            .filter_map(|(p, n)| Some((Sym::new(p.strip_prefix(&front)?), n as usize)))
            .collect();
        held.sort_by_key(|(card, _)| (!strikes.contains(card), *card));
        held
    };
    for (card, _) in named("hand") {
        if let Some(found) = wins(marking, card) {
            let alone = wins_through(net, marking, side, &found.line, round, None);
            return Some(Found::Now(Some(card).filter(|_| !alone), found));
        }
    }
    // (cards no zone shows may be named in the library: it holds some of them, any as likely as another)
    let told: usize = named("lib").iter().map(|(_, copies)| copies).sum();
    let size = told.max(marking.at(sym!("lib:{side}")) as usize);
    let mut cards: Vec<(usize, usize)> = vec![];
    for (card, copies) in named("lib") {
        if !more() || dig.chance >= 1.0 {
            break;
        }
        let Some(line) = wins(&ends[0], card) else {
            continue;
        };
        // (the last rounds may leave the library too short for what follows: the same line first, then any other)
        let same = |at: &usize| {
            let there = holding(&ends[at - 1], side, card);
            wins_through(net, &there, side, &line.line, round, Some(card))
        };
        let same = (1..=ends.len()).rev().find(same).unwrap_or(1);
        let other = (same + 1..=ends.len()).rev().take(4);
        let last = other
            .into_iter()
            .find(|at| wins(&ends[at - 1], card).is_some())
            .unwrap_or(same);
        dig.wanted.insert(card, (last, line.line));
        cards.push((copies, last * dig.drawn));
        dig.chance = in_time(&cards, size);
    }
    (!dig.wanted.is_empty()).then_some(Found::Dig(dig))
}

#[cfg(test)]
mod tests {
    use super::in_time;

    #[test]
    fn the_order_of_the_library_does_not_matter_once_all_of_it_is_drawn() {
        assert_eq!(in_time(&[(1, 10)], 10), 1.0);
        assert_eq!(in_time(&[(2, 9)], 10), 1.0);
        assert!((in_time(&[(1, 8)], 10) - 0.8).abs() < 1e-12);
        assert!((in_time(&[(1, 2), (1, 4)], 10) - (1.0 - 42.0 / 90.0)).abs() < 1e-12);
    }
}
