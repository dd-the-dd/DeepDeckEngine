//! The loops of a deck found in its net: moves that together give back all they take, with a gain. Which cards may make one is
//! read on the arcs (every token a move takes for good is given back by another of them), a few cards at a time; each is then
//! played in the net, with its order, its targets and its conditions, and played again from where it ends, before it counts.
//!
//! What was not tried is told (`Sought`): no loop found proves nothing.

use crate::deck::balance::{Column, balanced};
use crate::deck::loops::{BATTLEFIELD, GRAVEYARD, HAND, Loop, Piece, combinations, product};
use crate::deck::win::Push;
use crate::search::comparator::observed_marking;
use crate::search::digs::{Found, dig, of_library};
use crate::search::repeats::{
    Effort, Eye, Gain, Played, again, answered, brings, life, lost, over_triggers, owed,
};
use deepdeck_net::build::builder::build_petri_net;
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::stop::Breath;
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Cards of one loop, and the copies of them it may begin with.
const CARDS: usize = 3;
const COPIES: usize = 4;
/// Moves of one round trip, and the positions gone on from to find it from one beginning.
const TRIP: usize = 8;
const POSITIONS: usize = 200;
/// What each colour of mana is while a loop is looked for: it may begin with mana, and has to give it back.
const FLOATING: f64 = 100.0;

/// What a move gives when the net counts it from the position.
const MANY: f64 = 1000.0;

/// The cards in hand, nothing told of them, that a loop may give up first: it has to draw them back.
const HELD: f64 = 2.0;

/// What was looked at, and what was not.
#[derive(Clone, Debug, Default)]
pub struct Sought {
    /// The sets of cards the arcs allow, those played in the net, and those left when the time ended.
    pub allowed: usize,
    pub played: usize,
    pub left: usize,
    /// Those of which a beginning had more positions than were gone on from.
    pub cut: usize,
    /// Each set played: what it may bring, its moves, and the time it took.
    pub sets: Vec<Ir>,
    pub moves: usize,
    pub seconds: f64,
    /// When the arcs were read.
    pub read: f64,
}

impl Sought {
    pub fn told(&self) -> Ir {
        ir!({
            "cardsTogether": CARDS as i64, "allowed": self.allowed as i64, "played": self.played as i64,
            "notTried": self.left as i64, "notToTheEnd": self.cut as i64, "netMoves": self.moves as i64,
            "seconds": self.seconds, "arcsRead": self.read
        })
    }
}

/// A loop played in the net: the cards it begins with, the moves of one time round, and what each one brings.
#[derive(Clone, Debug)]
pub struct NetLoop {
    pub pieces: Vec<Piece>,
    pub trip: Vec<Played>,
    pub gain: Gain,
    /// The mana that has to be there to begin.
    pub mana: f64,
    /// The cards of my hand it gives up before it draws, whichever they are.
    pub hand: f64,
    pub sick: Vec<Sym>,
    /// It draws the library until one of these cards wins, this often over every order of the library.
    pub finds: Vec<Sym>,
    pub chance: f64,
}

impl NetLoop {
    pub fn cards(&self) -> Vec<Sym> {
        let mut cards: Vec<Sym> = self.pieces.iter().map(|p| p.card).collect();
        cards.sort_unstable();
        cards.dedup();
        cards
    }

    /// Whether it wins, by itself or with a card it draws.
    pub fn wins(&self) -> bool {
        self.gain.push.any() || !self.finds.is_empty()
    }

    /// The same for the lines of the deck.
    pub fn line(&self) -> Loop {
        Loop {
            pieces: self.pieces.clone(),
            gain: self.gain.push,
            sick: self.sick.clone(),
            casts: 0.0,
            finishers: vec![],
        }
    }

    pub fn told(&self, net: &Live) -> Ir {
        let label = |played: &Played| Ir::Str(net.transitions.need(played[0]).label);
        ir!({
            "needs": Ir::list(self.pieces.iter().map(|p| ir!({"card": p.card, "zone": p.zone, "count": p.count})).collect::<Vec<Ir>>()),
            "moves": Ir::list(self.trip.iter().map(label).collect::<Vec<Ir>>()),
            "each": self.gain.told(), "mana": self.mana, "cardsInHand": self.hand,
            "finds": Ir::list(self.finds.iter().map(|c| Ir::Str(*c)).collect::<Vec<Ir>>()), "chance": self.chance
        })
    }
}

/// A move as its arcs say it: its cards, what it takes for good and what it gives.
struct Move {
    id: Sym,
    cards: Vec<usize>,
    takes: Vec<Sym>,
    gives: Vec<Sym>,
    /// What each place gets or loses, no less than it may get.
    change: Vec<(Sym, f64)>,
    mine: bool,
    /// The card it draws.
    draws: Option<Sym>,
    /// It only counts again what is there: what it gives is no gain.
    counts: bool,
}

/// The card of my deck a place is of.
fn card_of(
    place: Sym,
    names: &Map<Sym, usize>,
    known: &mut FxHashMap<Sym, Option<usize>>,
) -> Option<usize> {
    if let Some(found) = known.get(&place) {
        return *found;
    }
    let mut parts = place.splitn(3, ':');
    let (_, side, rest) = (parts.next(), parts.next(), parts.next());
    let found = rest.filter(|_| side == Some("me")).and_then(|rest| {
        let is = |name: &str| {
            let after = rest.strip_prefix(name);
            after.is_some_and(|after| after.is_empty() || after.starts_with([':', '+', '~', '@']))
        };
        let fits = names.iter().filter(|(name, _)| is(name.as_str()));
        fits.max_by_key(|(name, _)| name.as_str().len())
            .map(|(_, at)| *at)
    });
    known.insert(place, found);
    found
}

/// The moves a loop may be made of, each with its cards.
fn moves_of(net: &Live, names: &Map<Sym, usize>) -> Vec<Move> {
    let me = Sym::new("me");
    let mut known = FxHashMap::default();
    let mut out = vec![];
    for t in net.transitions.all() {
        let ends = t.outputs.iter().any(|(p, _)| p.starts_with("phase:"));
        // (a loop is played in one main phase: no land more, no combat)
        let once = ["land", "attack", "block", "assign", "hit", "pass"]
            .iter()
            .any(|kind| t.is(kind));
        let played = ["cast", "activate", "mana"].iter().any(|kind| t.is(kind));
        if ends || once || played && t.side != Some(me) {
            continue;
        }
        let sum = |arcs: &[(Sym, deepdeck_net::Expr)], place: Sym| -> Option<f64> {
            let on = arcs.iter().filter(|(p, _)| *p == place);
            on.map(|(_, w)| w.constant()).sum()
        };
        let kept = |place: Sym| match (sum(&t.inputs, place), sum(&t.outputs, place)) {
            (Some(taken), Some(given)) => given - taken,
            (_, None) => MANY,
            (None, Some(given)) => given,
        };
        let mut gives: Vec<Sym> = t.outputs.iter().map(|(p, _)| *p).collect();
        gives.retain(|p| kept(*p) > 0.0);
        gives.extend(t.transfers.iter().map(|(_, to)| *to));
        let mut takes: Vec<Sym> = t.inputs.iter().map(|(p, _)| *p).collect();
        takes.retain(|p| kept(*p) < 0.0 && !of_library(*p, me));
        let mut cards: Vec<usize> = t
            .inputs
            .iter()
            .filter_map(|(p, _)| card_of(*p, names, &mut known))
            .collect();
        if t.side == Some(me) {
            cards.extend(t.card.and_then(|card| names.get(&card)).copied());
        }
        for list in [&mut gives, &mut takes] {
            list.sort_unstable();
            list.dedup();
        }
        cards.sort_unstable();
        cards.dedup();
        // a draw is one whatever the card is, and nothing counts on which; a card looked for in the library is there once
        let asked = Sym::new("drawReq:me");
        let drawn = t.inputs.iter().any(|(p, _)| *p == asked);
        if drawn {
            cards.clear();
        } else if t.inputs.iter().any(|(p, _)| p.starts_with("lib:me:")) {
            continue;
        }
        if cards.len() <= CARDS {
            let ends = t.inputs.iter().chain(&t.outputs).map(|(p, _)| *p);
            let mut change: Map<Sym, f64> = ends.map(|p| (p, kept(p))).collect();
            // (a transfer gives all there is, and may find nothing to take)
            for (from, to) in &t.transfers {
                let left = change.entry(*from).or_default();
                *left = left.max(0.0);
                change.insert(*to, MANY);
            }
            if let Some((side, amount)) = &t.generic {
                *change.entry(sym!("mana:{side}")).or_default() -= amount.constant().unwrap_or(0.0);
            }
            change.retain(|_, by| *by != 0.0);
            change.sort_unstable_keys();
            out.push(Move {
                change: change.into_iter().collect(),
                id: t.id,
                cards,
                takes,
                gives,
                mine: played,
                draws: t.card.filter(|_| drawn),
                counts: t.is("count"),
            });
        }
    }
    out
}

/// What a loop may bring, the ways to win first: how much of each a change is.
fn worth(place: Sym, by: f64) -> Option<(usize, f64)> {
    let mut parts = place.splitn(3, ':');
    let (zone, side) = (parts.next()?, parts.next()?);
    let (mine, whole) = (side == "me", parts.next().is_none());
    let axis = match zone {
        "lifeLost" | "poison" if !mine => 0,
        "lib" if !mine && whole => return Some((0, -by)),
        "lib" if whole => return Some((1, -by)),
        "mana" if mine && whole => 2,
        "perms" if mine => 3,
        "boost" | "tough" | "ctr" | "pctr" if mine && by > 0.0 => 4,
        "lifeGained" if mine => 5,
        _ => return None,
    };
    Some((axis, by))
}
const AXES: usize = 6;

/// The first thing the moves of these cards may bring, each card used, while they give back all they take (`C·x >= 0`). None:
/// no number of each does.
fn may_bring(set: &[usize], moves: &[&Move]) -> Option<usize> {
    let me = Sym::new("me");
    let mut seen: Set<(Vec<(Sym, u64)>, Vec<usize>)> = Set::default();
    let mut kept: Vec<(&Move, Vec<(Sym, f64)>)> = vec![];
    for held in moves {
        let key = held
            .change
            .iter()
            .map(|(p, by)| (*p, by.to_bits()))
            .collect();
        if seen.insert((key, held.cards.clone())) {
            let change = held.change.iter().filter(|(p, _)| !of_library(*p, me));
            kept.push((held, change.copied().collect()));
        }
    }
    (0..AXES).find(|axis| {
        let columns: Vec<Column> = kept
            .iter()
            .map(|(held, change)| {
                let used = set.iter().enumerate();
                let used = used.filter(|(_, card)| held.cards.contains(card));
                let changes = held.change.iter().filter(|_| !held.counts);
                let gains = changes.filter_map(|(p, by)| worth(*p, *by));
                let gain: f64 = gains.filter(|(on, _)| on == axis).map(|(_, by)| by).sum();
                let gain = Some((set.len(), gain)).filter(|(_, gain)| *gain != 0.0);
                Column {
                    change,
                    parts: used.map(|(at, _)| (at, 1.0)).chain(gain).collect(),
                }
            })
            .collect();
        balanced(&columns, set.len() + 1)
    })
}

/// Of these moves, those whose tokens taken for good are all given back by another of them.
fn closed(moves: &[&Move]) -> Vec<usize> {
    let mut givers: FxHashMap<Sym, usize> = FxHashMap::default();
    for held in moves {
        held.gives
            .iter()
            .for_each(|p| *givers.entry(*p).or_default() += 1);
    }
    let mut stay = vec![true; moves.len()];
    loop {
        let mut changed = false;
        for (at, held) in moves.iter().enumerate() {
            let given = |p: &Sym| givers.get(p).is_some_and(|n| *n > 0);
            if stay[at] && !held.takes.iter().all(given) {
                stay[at] = false;
                changed = true;
                for p in &held.gives {
                    *givers.get_mut(p).expect("it is counted") -= 1;
                }
            }
        }
        if !changed {
            return (0..moves.len()).filter(|at| stay[*at]).collect();
        }
    }
}

/// The ways a card may be there as a loop begins.
fn beginnings(
    card: Sym,
    permanent: bool,
    legendary: bool,
    copies: i64,
    moves: &[&Move],
) -> Vec<Vec<&'static str>> {
    let taken = |zone: &str| {
        let place = sym!("{zone}:me:{card}");
        moves.iter().any(|held| held.takes.contains(&place))
    };
    let mut zones = vec![];
    if permanent {
        zones.push(BATTLEFIELD);
    }
    if taken("gy") {
        zones.push(GRAVEYARD);
    }
    if taken("hand") {
        zones.push(HAND);
    }
    let mut out: Vec<Vec<&'static str>> = zones.iter().map(|zone| vec![*zone]).collect();
    if copies >= 2 {
        for (at, first) in zones.iter().enumerate() {
            for second in &zones[at..] {
                if !(legendary && *first == BATTLEFIELD && *second == BATTLEFIELD) {
                    out.push(vec![*first, *second]);
                }
            }
        }
    }
    out
}

struct Node {
    from: Option<(usize, Played)>,
    depth: usize,
    m: Marking,
}

struct Trip {
    trip: Vec<Played>,
    gain: Gain,
    mana: f64,
    hand: f64,
    tapped: Set<Sym>,
}

fn mana(m: &Marking) -> f64 {
    m.at(Sym::new("mana:me"))
}

/// The first round trip from `start` with a gain that is there again from where it ends, and whether all there is was looked at.
fn round_trip(
    net: &Live,
    start: &Marking,
    foe: Sym,
    eye: &Eye,
    more: &dyn Fn() -> bool,
) -> (Option<Trip>, bool) {
    let me = Sym::new("me");
    let start = net.settle(start);
    let left = |m: &Marking, was: &Marking| {
        let library: f64 = was
            .iter()
            .filter(|(p, _)| of_library(*p, me))
            .map(|(p, n)| (n - m.at(p)).max(0.0))
            .sum();
        (owed(was, m, me) - library).max(0.0)
    };
    let mut nodes = vec![Node {
        from: None,
        depth: 0,
        m: start.clone(),
    }];
    let mut seen: Set<MarkingKey> = [start.key()].into_iter().collect();
    let mut open = BinaryHeap::from([Reverse((0_u64, 0_usize))]);
    let mut read = 0;
    while let Some(Reverse((_, at))) = open.pop() {
        if read >= POSITIONS || !more() {
            return (None, false);
        }
        read += 1;
        let (m, depth) = (nodes[at].m.clone(), nodes[at].depth);
        let mut before = nodes[at].from.as_ref().map(|(from, _)| *from);
        while let Some(first) = before {
            before = nodes[first].from.as_ref().map(|(from, _)| *from);
            let was = &nodes[first].m;
            let gain = brings(was, &m, me, foe);
            if left(&m, was) > 0.0 || !gain.any() || life(&m, me) < life(was, me) {
                continue;
            }
            let mut trip = vec![];
            let mut at = at;
            while at != first {
                let (from, played) = nodes[at].from.clone().expect("it comes from the first");
                trip.push(played);
                at = from;
            }
            trip.reverse();
            let Some((_, next)) = again(net, &m, (me, foe), &trip, eye) else {
                continue;
            };
            if !lost(&next, foe) && (left(&next, &m) > 0.0 || !brings(&m, &next, me, foe).any()) {
                continue; // it is not there again
            }
            // the least mana on the way says how much it begins with
            let mut now = was.clone();
            let (mut least, mut given_up, mut tapped) = (0.0_f64, 0.0_f64, Set::default());
            let hand = Sym::new("hand:me");
            for id in trip.iter().flatten() {
                let t = net.transitions.need(*id);
                if t.is("activate") || t.is("mana") {
                    tapped.extend(
                        t.outputs
                            .iter()
                            .filter(|(p, _)| p.starts_with("tapped:me:"))
                            .filter_map(|_| t.card),
                    );
                }
                let Some(next) = net.try_fire(&now, &t) else {
                    break;
                };
                now = net.settle(&next);
                least = least.max(mana(was) - mana(&now));
                given_up = given_up.max(was.at(hand) - now.at(hand));
            }
            return (
                Some(Trip {
                    trip,
                    gain,
                    mana: least,
                    hand: given_up,
                    tapped,
                }),
                true,
            );
        }
        if depth >= TRIP {
            continue;
        }
        let plays: Vec<Arc<Transition>> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| t.side == Some(me) && eye.round.contains(&t.id))
            .filter(|t| ["cast", "activate", "mana"].iter().any(|kind| t.is(kind)))
            .collect();
        for t in plays {
            let Some(next) = net.try_fire(&m, &t) else {
                continue;
            };
            let mut ends = answered(net, next.clone(), me, vec![t.id], eye);
            ends.extend(over_triggers(net, &next, me, &vec![t.id], eye));
            for (played, m) in ends {
                if !seen.insert(m.key()) {
                    continue;
                }
                let order = (depth as f64 + 1.0 + left(&m, &start)).to_bits();
                open.push(Reverse((order, nodes.len())));
                nodes.push(Node {
                    from: Some((at, played)),
                    depth: depth + 1,
                    m,
                });
            }
        }
    }
    (None, true)
}

fn typed(definition: &Ir, word: &str) -> bool {
    definition.get("typeLine").text().contains(word)
}

/// The position a loop begins from: my main phase, these cards of mine, the rest of the deck in the library.
fn begins(
    net: &Live,
    defs: &Map<Sym, Ir>,
    copies: &Map<Sym, i64>,
    there: &[(Sym, &'static str)],
    life: f64,
) -> Marking {
    let mut zones: Map<&str, Vec<Ir>> = Map::default();
    let mut left = copies.clone();
    for (at, (card, zone)) in there.iter().enumerate() {
        let held = ir!({"id": sym!("loop{at}"), "cardInstanceId": sym!("loop{at}"), "definition": defs[card].clone()});
        zones.entry(zone).or_default().push(held);
        left.shift_remove(card); // (it counts on drawing none of its own cards)
    }
    let mut of = |zone: &str| Ir::list(zones.shift_remove(zone).unwrap_or_default());
    let size: i64 = left.values().sum();
    let raw = ir!({
        "turnNumber": 5_i64, "activePlayer": 0_i64, "activePlayerId": "me", "step": "precombatMain",
        "players": Ir::list([
            ir!({"id": "me", "life": life, "hand": of(HAND), "battlefield": of(BATTLEFIELD),
                 "graveyard": of(GRAVEYARD), "libraryCount": size, "landsPlayedThisTurn": 1_i64}),
            ir!({"id": "opponent", "life": life, "handCount": 0_i64, "libraryCount": size}),
        ])
    });
    let mut m = observed_marking(net, &raw, "me", None);
    for (card, n) in left.iter() {
        m.set(sym!("lib:me:{card}"), *n as f64);
    }
    for color in "WUBRGC".chars() {
        m.set(sym!("mana:me:{color}"), FLOATING);
    }
    m.set(Sym::new("mana:me"), 6.0 * FLOATING);
    m.add(Sym::new("hand:me"), HELD);
    m
}

/// The loops of these cards, the smallest sets first: a set that holds one of a loop that wins is not looked at.
pub fn net_loops(
    main: &[Ir],
    copies: &Map<Sym, i64>,
    life: f64,
    clock: &dyn Fn() -> f64,
    most: f64,
) -> (Vec<NetLoop>, Sought, Live) {
    let begins_at = clock();
    let clock = || clock() - begins_at;
    let more: &dyn Fn() -> bool = &|| clock() < most;
    let mut defs: Map<Sym, Ir> = Map::default();
    for card in main {
        let name = Sym::from(card.get("name").py_str());
        defs.entry(name).or_insert_with(|| card.clone());
    }
    let count = |card: &Sym| copies.get(card).copied().unwrap_or(1);
    let mut sought = Sought::default();
    // (their deck plays no part: nobody answers)
    let blank = ir!({"name": "Blank Land", "typeLine": "Land", "manaCost": "", "rules": Ir::list(Vec::<Ir>::new())});
    let net = Live::new(Arc::new(build_petri_net(
        main,
        &[blank],
        false,
        0,
        None,
        &Breath::default(),
    )));
    let foe = Sym::new("opponent");
    let names: Map<Sym, usize> = defs
        .keys()
        .enumerate()
        .map(|(at, name)| (*name, at))
        .collect();
    let moves = moves_of(&net, &names);
    sought.moves = moves.len();
    // no loop is made of a card no loop of the whole deck is made of
    let whole: Vec<&Move> = moves.iter().collect();
    let kept: Vec<&Move> = closed(&whole).into_iter().map(|at| &moves[at]).collect();
    let mut by_cards: FxHashMap<&[usize], Vec<&Move>> = FxHashMap::default();
    for held in &kept {
        by_cards.entry(&held.cards).or_default().push(held);
    }
    let mut used: Vec<usize> = kept
        .iter()
        .flat_map(|held| held.cards.iter().copied())
        .collect();
    used.sort_unstable();
    used.dedup();
    let mut allowed: Vec<(usize, Vec<usize>, Vec<&Move>)> = vec![];
    for size in 1..=CARDS {
        for set in combinations(&used, size) {
            let inside = (0..=size).flat_map(|n| combinations(&set, n));
            let inside = inside
                .filter_map(|part| by_cards.get(&part[..]))
                .flatten()
                .copied();
            // (its own cards are not in the library it draws)
            let own = |card: &Sym| names.get(card).is_some_and(|at| set.contains(at));
            let inside: Vec<&Move> = inside
                .filter(|m| !m.draws.as_ref().is_some_and(own))
                .collect();
            let stay: Vec<&Move> = closed(&inside).into_iter().map(|at| inside[at]).collect();
            let all = set
                .iter()
                .all(|card| stay.iter().any(|held| held.cards.contains(card)));
            if all
                && stay.iter().any(|held| held.mine)
                && let Some(axis) = may_bring(&set, &stay)
            {
                allowed.push((axis, set, stay));
            }
        }
    }
    // (what may win is played first: the time may end before the rest)
    allowed.sort_by_key(|(axis, set, _)| (*axis, set.len()));
    sought.allowed = allowed.len();
    sought.read = clock();
    let by_name: Vec<Sym> = defs.keys().copied().collect();
    let mut found: Vec<(Vec<usize>, NetLoop)> = vec![];
    for (at, (axis, set, stay)) in allowed.iter().enumerate() {
        if !more() {
            sought.left = allowed.len() - at;
            break;
        }
        // (one that only gives a resource may win with a card more)
        let within = |held: &Vec<usize>| held.iter().all(|card| set.contains(card));
        if found
            .iter()
            .any(|(held, l)| within(held) && l.gain.push.any())
        {
            continue;
        }
        sought.played += 1;
        let since = clock();
        let round: Set<Sym> = stay.iter().map(|held| held.id).collect();
        // (nothing is known of what it draws: only the cards it begins with)
        let named: Set<Sym> = set
            .iter()
            .map(|card| sym!("hand:me:{}", by_name[*card]))
            .collect();
        let veil = &|m: Marking| -> Marking {
            m.iter()
                .filter(|(p, _)| !p.starts_with("hand:me:") || named.contains(p))
                .collect()
        };
        let eye = &Eye {
            round: &round,
            veil,
        };
        let options: Vec<Vec<Vec<&'static str>>> = set
            .iter()
            .map(|card| {
                let card = by_name[*card];
                let definition = &defs[&card];
                let permanent = !typed(definition, "Instant") && !typed(definition, "Sorcery");
                beginnings(
                    card,
                    permanent,
                    typed(definition, "Legendary"),
                    count(&card),
                    stay,
                )
            })
            .collect();
        let mut starts: Vec<Vec<(Sym, &'static str)>> = product(&options)
            .into_iter()
            .map(|zones| {
                let each = set.iter().zip(zones);
                each.flat_map(|(card, zones)| zones.into_iter().map(|zone| (by_name[*card], zone)))
                    .collect()
            })
            .collect();
        starts.retain(|there| there.len() <= COPIES);
        starts.sort_by_key(|there| {
            (
                there.len(),
                there
                    .iter()
                    .filter(|(_, zone)| *zone != BATTLEFIELD)
                    .count(),
            )
        });
        let mut cut = false;
        let mut begun: Option<usize> = None;
        let mut tried = 0_i64;
        for there in starts {
            tried += 1;
            if begun.is_some_and(|size| there.len() > size) {
                break;
            }
            if !more() {
                cut = true;
                break;
            }
            let start = begins(&net, &defs, copies, &there, life);
            let (trip, whole) = round_trip(&net, &start, foe, eye, more);
            cut |= !whole;
            let Some(trip) = trip else {
                continue;
            };
            // the same gain with a card less is another loop's
            let known = found.iter().filter(|(held, _)| held != set && within(held));
            if known.into_iter().any(|(_, l)| l.gain.holds(&trip.gain)) {
                continue;
            }
            let mut pieces: Map<(Sym, &'static str), i64> = Map::default();
            there
                .iter()
                .for_each(|held| *pieces.entry(*held).or_default() += 1);
            let creature = |card: &Sym| typed(&defs[card], "Creature");
            let mut made = NetLoop {
                pieces: pieces
                    .into_iter()
                    .map(|((card, zone), count)| Piece { card, zone, count })
                    .collect(),
                sick: trip.tapped.iter().copied().filter(creature).collect(),
                trip: trip.trip,
                gain: trip.gain,
                mana: trip.mana,
                hand: trip.hand,
                finds: vec![],
                chance: 0.0,
            };
            if made.gain.draws > 0.0 && !made.gain.push.any() {
                // what it draws may win: over every order of the library, no card drawn at random
                let mut bare = start.clone();
                for place in start
                    .iter()
                    .map(|(p, _)| p)
                    .filter(|p| p.starts_with("mana:me"))
                    .collect::<Vec<Sym>>()
                {
                    bare.set(place, 0.0);
                }
                if let Some(Found::Dig(dig)) =
                    dig(&net, &bare, Sym::new("me"), Effort::default(), more, more)
                {
                    made.finds = dig.wanted.keys().copied().collect();
                    made.chance = dig.chance;
                }
            }
            // (it may begin in other ways with as many cards: each has its own needs)
            begun = Some(there.len());
            found.push((set.clone(), made));
        }
        sought.cut += usize::from(cut);
        let names: Vec<Ir> = set.iter().map(|card| Ir::Str(by_name[*card])).collect();
        sought.sets.push(ir!({
            "cards": Ir::list(names), "for": *axis as i64, "moves": stay.len() as i64, "beginnings": tried,
            "seconds": clock() - since, "cut": cut
        }));
    }
    (found.into_iter().map(|(_, l)| l).collect(), sought, net)
}
