//! A move that is there again once it has resolved, or a few moves of which each gives back what another takes, played over and
//! over until they win: Acererak cast for nothing through a whole dungeon, as many times as the opponent has life. The turn's
//! search plays move by move and sees no further than a few of them; here the round trip is found, then played on in the net to
//! its end, each time with the same choices.
//!
//! What it finds is a line of the net fired from the position to the win, the opponent answering nothing. A line is shown;
//! none found proves nothing.

use crate::deck::win::Push;
use crate::search::step::PLENTY;
use deepdeck_net::marking::MarkingKey;
use deepdeck_net::pynum::pymax;
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::Arc;

/// The moves of a player with priority, against the answers to what a move of its own asks.
const PLAYED: [&str; 7] = [
    "cast", "land", "activate", "mana", "attack", "block", "pass",
];
/// Times the move is made to come back to where it was: more than the rooms of the longest dungeon.
const TRIP: usize = 12;
/// Positions looked at to pay for one move.
const PAYMENTS: usize = 256;

/// The work this may do.
#[derive(Clone, Copy, Debug)]
pub struct Effort {
    /// Positions gone on from to find a round trip.
    pub positions: usize,
    /// Moves of one line.
    pub moves: usize,
    /// Whether an ability is also activated while the triggers of the move before it wait.
    pub over: bool,
    /// Whether mana is made for its moves by sources that do not come back.
    pub paid: bool,
}
impl Default for Effort {
    fn default() -> Self {
        Self {
            positions: 400,
            moves: 1000,
            over: false,
            paid: false,
        }
    }
}

/// One move, after the mana made for it, then the answers to what it asks, in order: the transitions fired. (The urgent ones follow by themselves.)
pub type Played = Vec<Sym>;

/// Where the move itself is in what is played: after the mana made for it.
pub fn move_at(net: &Live, played: &Played) -> Option<usize> {
    let mut steps = played.iter();
    steps.position(|id| !net.transitions.need(*id).is("mana"))
}

/// Mana made by sources that do not come back is spent by a round trip as life is taken: it ends when they are tapped.
pub(crate) fn of_mana(place: Sym) -> bool {
    place.starts_with("mana:")
}

/// Whether this move has a mana cost.
fn costs_mana(t: &Transition) -> bool {
    t.generic.is_some() || t.inputs.iter().any(|(p, _)| of_mana(*p))
}

/// The ways to pay for `t` with what makes mana here: no source more than it takes, each position they leave once.
fn payments(net: &Live, m: &Marking, side: Sym, t: &Transition) -> Vec<(Played, Marking)> {
    let pool = format!("mana:{side}");
    let mut rich = m.clone();
    for place in net.places.keys().filter(|p| p.starts_with(&pool)) {
        rich.set(*place, PLENTY);
    }
    if !net.enabled(&rich, t) {
        return vec![]; // (something else than mana is missing)
    }
    let mut out = vec![];
    let mut seen: Set<MarkingKey> = Set::default();
    let mut open = VecDeque::from([(vec![], m.clone())]);
    while let Some((made, m)) = open.pop_front() {
        if net.enabled(&m, t) {
            out.push((made, m));
            continue;
        }
        if seen.len() >= PAYMENTS {
            continue;
        }
        for source in net.enabled_transitions(&m) {
            if source.side != Some(side) || !source.is("mana") {
                continue;
            }
            let Some(next) = net.try_fire(&m, &source) else {
                continue;
            };
            let next = net.settle(&next);
            if seen.insert(next.key()) {
                let made: Played = made.iter().copied().chain([source.id]).collect();
                open.push_back((made, next));
            }
        }
    }
    out
}

/// What a round trip leaves its player with, beyond all it gives back.
#[derive(Clone, Debug, Default)]
pub struct Gain {
    /// What it takes from the opponent.
    pub push: Push,
    /// Cards drawn or put elsewhere from my library, mana, life, and what else there is more of: permanents, counters.
    pub draws: f64,
    pub mana: f64,
    pub life: f64,
    pub more: Map<Sym, f64>,
}

impl Gain {
    pub fn any(&self) -> bool {
        self.push.any()
            || self.draws > 0.0
            || self.mana > 0.0
            || self.life > 0.0
            || !self.more.is_empty()
    }

    /// Whether it is of each kind `other` is of.
    pub fn holds(&self, other: &Gain) -> bool {
        let axes = |g: &Gain| {
            [
                g.push.life,
                g.push.poison,
                g.push.mill,
                g.draws,
                g.mana,
                g.life,
            ]
        };
        let same = axes(self).into_iter().zip(axes(other));
        same.into_iter().all(|(a, b)| b <= 0.0 || a > 0.0)
            && other.more.keys().all(|place| self.more.contains_key(place))
    }

    pub fn told(&self) -> Ir {
        let more = self.more.iter().map(|(place, n)| (*place, Ir::from(*n)));
        ir!({
            "life": self.push.life, "poison": self.push.poison, "theirLibrary": self.push.mill, "draws": self.draws,
            "mana": self.mana, "myLife": self.life, "more": Ir::map(more.collect::<Vec<(Sym, Ir)>>())
        })
    }
}

/// What there is more of for `side` at `m` than at `was`.
pub(crate) fn brings(was: &Marking, m: &Marking, side: Sym, foe: Sym) -> Gain {
    let up = |place: Sym| pymax(m.at(place) - was.at(place), 0.0);
    let down = |place: Sym| pymax(was.at(place) - m.at(place), 0.0);
    let kept = ["perms", "boost", "tough", "ctr", "pctr"].map(|zone| format!("{zone}:{side}"));
    let grown = m.iter().map(|(p, _)| p);
    let grown = grown.filter(|p| kept.iter().any(|front| p.starts_with(front.as_str())));
    Gain {
        push: Push {
            life: pymax(life(was, foe) - life(m, foe), 0.0),
            poison: up(sym!("poison:{foe}")),
            mill: down(sym!("lib:{foe}")),
        },
        draws: down(sym!("lib:{side}")),
        mana: up(sym!("mana:{side}")),
        life: pymax(life(m, side) - life(was, side), 0.0),
        more: grown
            .map(|p| (p, up(p)))
            .filter(|(_, n)| *n > 0.0)
            .collect(),
    }
}

/// A line to the win: what is played, move after move. The first may be answers alone, to what waits already.
#[derive(Clone, Debug)]
pub struct Repeated {
    pub line: Vec<Played>,
    /// The moves of the round trip that is repeated.
    pub trip: usize,
}

struct Node {
    /// The position it comes from, and what was played there.
    from: Option<(usize, Played)>,
    depth: usize,
    m: Marking,
}

pub(crate) fn life(m: &Marking, q: Sym) -> f64 {
    m.at(sym!("startLife:{q}")) + m.at(sym!("lifeGained:{q}")) - m.at(sym!("lifeLost:{q}"))
}
/// What `side` had at `start` and no longer has: what a round trip has still to give back, one move for each at best. A permanent
/// that was tapped and is there untapped is given back.
pub(crate) fn owed(start: &Marking, m: &Marking, side: Sym) -> f64 {
    let (inside, last) = (format!(":{side}:"), format!(":{side}"));
    start
        .iter()
        .filter(|(p, _)| p.contains(&inside) || p.ends_with(&last))
        .map(|(p, n)| {
            let ready = p.strip_prefix("tapped:").map_or(0.0, |rest| {
                let ready = sym!("bf:{rest}");
                pymax(m.at(ready) - start.at(ready), 0.0)
            });
            pymax(n - m.at(p) - ready, 0.0)
        })
        .sum()
}
pub(crate) fn lost(m: &Marking, q: Sym) -> bool {
    m.at(sym!("Lost:{q}")) >= 1.0 || life(m, q) <= 0.0
}

/// The ways on from a position where something waits for an answer. None is one to stop at: the player may play again.
enum Asked {
    Nothing,
    Ways(Vec<Arc<Transition>>),
    /// The opponent chooses: a line that relies on it is none.
    Theirs,
}

/// How a position is looked at: the moves a round trip may be made of, and what is left of a position to go on from.
pub(crate) struct Eye<'a> {
    pub round: &'a Set<Sym>,
    pub veil: &'a dyn Fn(Marking) -> Marking,
}

/// The moves a round trip may be made of: each token such a move takes for good is given back by another of them, but for the
/// `spent` places. What takes a card, a land or a counter nothing of a turn gives back is in none, however far one looks.
pub(crate) fn round(net: &Live, side: Sym, spent: &dyn Fn(Sym) -> bool) -> Set<Sym> {
    let outside = |t: &Transition| {
        t.outputs.iter().any(|(p, _)| p.starts_with("phase:"))
            || ["land", "attack", "block", "pass"]
                .iter()
                .any(|kind| t.is(kind))
            || t.side != Some(side) && PLAYED.iter().any(|kind| t.is(kind))
    };
    let mut takers: Map<Sym, Vec<usize>> = Map::default();
    let mut givers: Map<Sym, usize> = Map::default();
    let mut moves: Vec<(Sym, Vec<Sym>, bool)> = vec![];
    for t in net.transitions.all() {
        if outside(&t) {
            continue;
        }
        let sum = |arcs: &[(Sym, deepdeck_net::Expr)], place: Sym| -> Option<f64> {
            let on = arcs.iter().filter(|(p, _)| *p == place);
            on.map(|(_, w)| w.constant()).sum()
        };
        // (a number that is not told is one it may give, and may not take)
        let kept = |place: Sym| match (sum(&t.inputs, place), sum(&t.outputs, place)) {
            (Some(taken), Some(given)) => given - taken,
            (_, None) => 1.0,
            (None, Some(given)) => given,
        };
        let mut given: Set<Sym> = t.outputs.iter().map(|(p, _)| *p).collect();
        given.retain(|p| kept(*p) > 0.0);
        given.extend(t.transfers.iter().map(|(_, to)| *to));
        let mut taken: Set<Sym> = t.inputs.iter().map(|(p, _)| *p).collect();
        taken.retain(|p| kept(*p) < 0.0);
        for place in &given {
            *givers.entry(*place).or_default() += 1;
        }
        for place in taken {
            takers.entry(place).or_default().push(moves.len());
        }
        moves.push((t.id, given.into_iter().collect(), true));
    }
    let mut dry: Vec<Sym> = takers.keys().copied().collect();
    dry.retain(|p| !givers.contains_key(p) && !spent(*p));
    while let Some(place) = dry.pop() {
        for at in takers.get(&place).into_iter().flatten() {
            let (_, given, stays) = &mut moves[*at];
            if !std::mem::take(stays) {
                continue;
            }
            for place in given {
                let left = givers.get_mut(place).expect("it is counted");
                *left -= 1;
                if *left == 0 && !spent(*place) {
                    dry.push(*place);
                }
            }
        }
    }
    let stay = moves.into_iter().filter(|(_, _, stays)| *stays);
    stay.map(|(id, _, _)| id).collect()
}

fn asked(net: &Live, m: &Marking, side: Sym, round: &Set<Sym>) -> Asked {
    let ways: Vec<Arc<Transition>> = net
        .enabled_transitions(m)
        .into_iter()
        .filter(|t| !PLAYED.iter().any(|kind| t.is(kind)))
        .collect();
    if ways.is_empty() {
        return Asked::Nothing;
    }
    // (what they have one answer to is no choice)
    let theirs: Vec<_> = ways.iter().filter(|t| t.side != Some(side)).collect();
    match theirs[..] {
        [] => {}
        [only] => return Asked::Ways(vec![only.clone()]),
        _ => return Asked::Theirs,
    }
    // each room is tried; of the other choices of one ability (a target, a card kept on top), each that a round trip may be made
    // of, and the first
    if ways.iter().all(|t| t.told("choice").truthy()) {
        return Asked::Ways(ways);
    }
    let first = ways[0].clone();
    let same = |t: &Transition| {
        t.kind == first.kind && t.card == first.card && t.told("ability") == first.told("ability")
    };
    let ways = ways.into_iter();
    let ways = ways.filter(|t| t.id == first.id || round.contains(&t.id) && same(t));
    Asked::Ways(ways.collect())
}

/// Every position after `m` once all that waits is answered, with the answers.
pub(crate) fn answered(
    net: &Live,
    m: Marking,
    side: Sym,
    played: Played,
    eye: &Eye,
) -> Vec<(Played, Marking)> {
    let (mut open, mut out) = (vec![(played, net.settle(&m))], vec![]);
    while let Some((played, m)) = open.pop() {
        if played.len() > 40 {
            continue; // something that never ends
        }
        match asked(net, &m, side, eye.round) {
            _ if lost(&m, side) => {}
            Asked::Nothing => out.push((played, (eye.veil)(m))),
            Asked::Theirs => {}
            Asked::Ways(ways) => {
                for t in ways {
                    if let Some(next) = net.try_fire(&m, &t) {
                        let steps = played.iter().copied().chain([t.id]).collect();
                        open.push((steps, net.settle(&next)));
                    }
                }
            }
        }
    }
    out
}

/// The positions after a move whose triggers wait, one ability activated before the last of them has resolved.
pub(crate) fn over_triggers(
    net: &Live,
    m: &Marking,
    side: Sym,
    made: &Played,
    eye: &Eye,
) -> Vec<(Played, Marking)> {
    let waits = format!("trig:{side}:");
    let mut seen: Set<(bool, MarkingKey)> = Set::default();
    let mut open = vec![(made.clone(), net.settle(m), false)];
    let mut out = vec![];
    while let Some((played, m, over)) = open.pop() {
        if played.len() > 40 || lost(&m, side) || !seen.insert((over, m.key())) {
            continue;
        }
        let answers = match asked(net, &m, side, eye.round) {
            Asked::Nothing if over => {
                out.push((played, (eye.veil)(m)));
                continue;
            }
            Asked::Nothing | Asked::Theirs => continue,
            Asked::Ways(ways) => ways.into_iter().map(|t| (t, over)),
        };
        let mut quick = vec![];
        if !over && m.iter().any(|(p, n)| n >= 1.0 && p.starts_with(&waits)) {
            quick = net.enabled_transitions(&m);
            quick.retain(|t| t.side == Some(side) && t.is("activate") && eye.round.contains(&t.id));
        }
        for (t, over) in answers.chain(quick.into_iter().map(|t| (t, true))) {
            if let Some(next) = net.try_fire(&m, &t) {
                let steps = played.iter().copied().chain([t.id]).collect();
                open.push((steps, net.settle(&next), over));
            }
        }
    }
    out
}

/// `trip` played again from `m`: the same moves and rooms, any card drawn. None when one of them is not there.
/// It ends as soon as `foe` has lost.
pub(crate) fn again(
    net: &Live,
    m: &Marking,
    (side, foe): (Sym, Sym),
    trip: &[Played],
    eye: &Eye,
) -> Option<(Vec<Played>, Marking)> {
    let (mut m, mut line) = (m.clone(), vec![]);
    for played in trip {
        let mut done: Played = vec![];
        for id in played {
            let t = net.transitions.need(*id);
            let there = net.try_fire(&m, &t).map(|next| (t.id, next));
            let there = there.or_else(|| {
                // the same move of a permanent that was tapped the first time and is not any more, or the reverse
                let alike = |w: &&Arc<Transition>| {
                    w.side == t.side && w.kind == t.kind && w.card == t.card && w.label == t.label
                };
                let ways = net.enabled_transitions(&m);
                let same = ways.iter().filter(|_| done.is_empty()).find(alike)?;
                Some((same.id, net.try_fire(&m, same)?))
            });
            let (id, next) = there.or_else(|| {
                // another card on top than the first time
                let Asked::Ways(ways) = asked(net, &m, side, eye.round) else {
                    return None;
                };
                let same = ways
                    .iter()
                    .find(|w| w.kind == t.kind && !w.told("choice").truthy())?;
                Some((same.id, net.try_fire(&m, same)?))
            })?;
            done.push(id);
            m = net.settle(&next);
        }
        line.push(done);
        if lost(&m, foe) {
            break;
        }
        if lost(&m, side) || !matches!(asked(net, &m, side, eye.round), Asked::Nothing) {
            return None;
        }
        m = (eye.veil)(m);
    }
    Some((line, m))
}

/// The position once what a move of mine asks is answered this way. None when one of the answers is not there.
pub fn plays_on(net: &Live, m: &Marking, side: Sym, answers: &Played) -> Option<Marking> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let round = &round(net, side, &of_mana);
    let veil = &|m: Marking| m;
    let given = std::slice::from_ref(answers);
    again(net, m, (side, foe), given, &Eye { round, veil }).map(|(_, m)| m)
}

/// The position these moves lead to from `m`, with nothing hidden of it.
pub(crate) fn played_as_is(
    net: &Live,
    m: &Marking,
    side: Sym,
    script: &[Played],
    round: &Set<Sym>,
) -> Option<Marking> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let veil = &|m: Marking| m;
    again(net, m, (side, foe), script, &Eye { round, veil }).map(|(_, m)| m)
}

/// Whether these moves, played from `m`, leave the opponent with a lost game.
pub fn wins_on(net: &Live, m: &Marking, side: Sym, script: &[Played]) -> bool {
    let Some(foe) = net.players.iter().copied().find(|q| *q != side) else {
        return false;
    };
    let round = &round(net, side, &of_mana);
    let veil = &|m: Marking| m;
    again(net, m, (side, foe), script, &Eye { round, veil }).is_some_and(|(_, m)| lost(&m, foe))
}

/// A round trip that wins nothing by itself and leaves something more each time: what leads to it, its moves, what each brings.
#[derive(Clone, Debug)]
pub struct Growing {
    pub before: Vec<Played>,
    pub trip: Vec<Played>,
    pub gain: Gain,
}

/// Up to `rounds` times round, `before` made first, while there is time: the position after each.
pub fn grown(
    net: &Live,
    m: &Marking,
    side: Sym,
    growing: &Growing,
    rounds: usize,
    more: &dyn Fn() -> bool,
) -> Vec<Marking> {
    let Some(foe) = net.players.iter().copied().find(|q| *q != side) else {
        return vec![];
    };
    let round = &round(net, side, &of_mana);
    let eye = &Eye {
        round,
        veil: &|m: Marking| m,
    };
    let Some((_, mut now)) = again(net, m, (side, foe), &growing.before, eye) else {
        return vec![];
    };
    let mut out = vec![];
    while out.len() < rounds && more() {
        let Some((_, next)) = again(net, &now, (side, foe), &growing.trip, eye) else {
            break;
        };
        if owed(&now, &next, side) > 0.0 || !brings(&now, &next, side, foe).any() {
            break;
        }
        now = next;
        out.push(now.clone());
    }
    out
}

/// A line that repeats one move of `side`, or a round trip of several, until the opponent has lost, the shortest of those found; `side` may play now, or
/// has to answer what waits. `more` is asked now and then whether there is time left.
pub fn repeated_win(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    more: &dyn Fn() -> bool,
) -> Option<Repeated> {
    repeated_or_growing(net, marking, side, effort, more).0
}

/// The same, and the round trips found on the way that win nothing by themselves, one for each kind of gain.
pub fn repeated_or_growing(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    more: &dyn Fn() -> bool,
) -> (Option<Repeated>, Vec<Growing>) {
    let mut growing = vec![];
    let veil = &|m: Marking| m;
    let mut looked = |round: &Set<Sym>, effort: Effort| {
        let eye = &Eye { round, veil };
        read_from(net, marking, side, effort, eye, more, &mut growing)
    };
    // what costs nothing comes first: there are many ways to pay on a wide board, and the time may end on them
    let free = &round(net, side, &|_| false);
    let mut found = looked(free, effort);
    if found.is_none() {
        let round = &round(net, side, &of_mana);
        let paid = Effort {
            paid: true,
            ..effort
        };
        // (then a creature a trigger untaps is tapped again before it does)
        found = looked(round, paid).or_else(|| looked(round, Effort { over: true, ..paid }));
    }
    (found, growing)
}

/// The same, each position looked at this way.
pub(super) fn repeated_from(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    eye: &Eye,
    more: &dyn Fn() -> bool,
) -> Option<Repeated> {
    read_from(net, marking, side, effort, eye, more, &mut vec![])
}

fn read_from(
    net: &Live,
    marking: &Marking,
    side: Sym,
    effort: Effort,
    eye: &Eye,
    more: &dyn Fn() -> bool,
    growing: &mut Vec<Growing>,
) -> Option<Repeated> {
    let foe = net.players.iter().copied().find(|q| *q != side)?;
    let round = eye.round;
    let costly = net.transitions.values();
    let costly = costly.filter(|t| t.side == Some(side) && (t.is("cast") || t.is("activate")));
    let costly = costly.filter(|t| effort.paid && round.contains(&t.id) && costs_mana(t));
    let costly: Vec<Arc<Transition>> = costly.cloned().collect();
    let mut nodes: Vec<Node> = answered(net, marking.clone(), side, vec![], eye)
        .into_iter()
        .map(|(played, m)| Node {
            from: Some((usize::MAX, played)).filter(|(_, p)| !p.is_empty()),
            depth: 0,
            m,
        })
        .collect();
    let line_to = |nodes: &[Node], mut at: usize, stop: usize| {
        let mut line: Vec<Played> = vec![];
        while at != stop {
            let Some((from, played)) = &nodes[at].from else {
                break;
            };
            line.push(played.clone());
            if *from == usize::MAX {
                break;
            }
            at = *from;
        }
        line.reverse();
        line
    };
    let mut best: Option<Repeated> = None;
    let mut found_at: Option<usize> = None;
    let mut keep = |found: Repeated| {
        if best
            .as_ref()
            .is_none_or(|b| found.line.len() < b.line.len())
        {
            best = Some(found);
        }
    };
    let mut moves: Option<Set<Sym>> = None; // those that come back, once known
    let mut seen: Set<MarkingKey> = nodes.iter().map(|node| node.m.key()).collect();
    // from position to position, the one a round trip of the fewest moves may go through first: the moves made, and what they
    // have still to give back; of those alike, the ones with the least life left to them (no number here is below 0)
    let order = |depth: usize, m: &Marking| {
        let left = pymax(life(m, foe), 0.0);
        (
            (depth as f64 + owed(marking, m, side)).to_bits(),
            left.to_bits(),
        )
    };
    let mut open: BinaryHeap<_> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| Reverse((order(0, &node.m), at)))
        .collect();
    let mut read = 0;
    while read < effort.positions && more() {
        let Some(Reverse((_, at))) = open.pop() else {
            break;
        };
        read += 1;
        let (m, depth) = (nodes[at].m.clone(), nodes[at].depth);
        if found_at.is_some_and(|found| depth > found) {
            continue; // only a round trip as long as the one found, or shorter, is still looked for
        }
        if depth < TRIP {
            let may = |t: &Transition| {
                let known = moves.as_ref().is_none_or(|known| known.contains(&t.id));
                known || round.contains(&t.id)
            };
            let mut plays: Vec<(Played, Marking, Arc<Transition>)> = vec![];
            for t in net.enabled_transitions(&m) {
                if t.side == Some(side) && (t.is("cast") || t.is("activate")) && may(&t) {
                    plays.push((vec![], m.clone(), t));
                }
            }
            for t in costly.iter().filter(|t| may(t) && !net.enabled(&m, t)) {
                let paid = payments(net, &m, side, t).into_iter();
                plays.extend(paid.map(|(mana, m)| (mana, m, t.clone())));
            }
            let mut back = moves.clone().unwrap_or_default();
            for (mana, m, t) in plays {
                let Some(next) = net.try_fire(&m, &t) else {
                    continue;
                };
                let made: Played = mana.into_iter().chain([t.id]).collect();
                let mut ends = answered(net, next.clone(), side, made.clone(), eye);
                if effort.over {
                    ends.extend(over_triggers(net, &next, side, &made, eye));
                }
                for (played, m) in ends {
                    let over = lost(&m, foe);
                    let there = net.enabled(&m, &t);
                    if !over && !there && !round.contains(&t.id) {
                        continue; // it is not there again
                    }
                    if !over && !seen.insert(m.key()) {
                        continue;
                    }
                    if there {
                        back.insert(t.id);
                    }
                    open.push(Reverse((order(depth + 1, &m), nodes.len())));
                    nodes.push(Node {
                        from: Some((at, played)),
                        depth: depth + 1,
                        m,
                    });
                    if over {
                        let line = line_to(&nodes, nodes.len() - 1, usize::MAX);
                        let trip = line.len();
                        keep(Repeated { line, trip });
                        found_at.get_or_insert(depth);
                    }
                }
            }
            if depth == 0 {
                moves.get_or_insert_default().extend(back);
            }
        }
        // a round trip that ends here: from a position before it, with less life left to them
        let mut before = nodes[at].from.as_ref().map(|(from, _)| *from);
        while let Some(start) = before.filter(|b| *b != usize::MAX) {
            before = nodes[start].from.as_ref().map(|(from, _)| *from);
            let taken = life(&nodes[start].m, foe) - life(&m, foe);
            if !same_rooms(&nodes[start].m, &m, side) {
                continue;
            }
            if taken <= 0.0 {
                let was = &nodes[start].m;
                let gain = brings(was, &m, side, foe);
                // (one that draws is looked for apart: `digs`)
                if gain.any()
                    && gain.draws <= 0.0
                    && life(&m, side) >= life(was, side)
                    && owed(was, &m, side) <= 0.0
                    && !growing.iter().any(|held| held.gain.holds(&gain))
                {
                    let trip = line_to(&nodes, at, start);
                    let there = again(net, &m, (side, foe), &trip, eye);
                    if there.is_some_and(|(_, next)| {
                        owed(&m, &next, side) <= 0.0 && brings(&m, &next, side, foe).any()
                    }) {
                        let before = line_to(&nodes, start, usize::MAX);
                        growing.push(Growing { before, trip, gain });
                    }
                }
                continue;
            }
            let trip = line_to(&nodes, at, start);
            let mut line = line_to(&nodes, at, usize::MAX);
            let mut now = m.clone();
            let trips = (pymax(life(&now, foe), 0.0) / taken).ceil() as usize;
            if line.len() + trips * trip.len() > effort.moves {
                continue;
            }
            for _ in 0..trips {
                // (its last moves may be too many: the line ends with the win)
                let Some((played, next)) = again(net, &now, (side, foe), &trip, eye) else {
                    break;
                };
                line.extend(played);
                now = next;
                if lost(&now, foe) {
                    break;
                }
            }
            if lost(&now, foe) {
                let trip = trip.len();
                keep(Repeated { line, trip });
                found_at.get_or_insert(depth);
            }
        }
    }
    best
}

/// Where a player is in its dungeons: the same in both positions.
fn same_rooms(a: &Marking, b: &Marking, side: Sym) -> bool {
    let rooms = |m: &Marking| -> Set<Sym> {
        let front = format!("room:{side}:");
        m.iter()
            .filter(|(p, v)| *v != 0.0 && p.starts_with(&front))
            .map(|(p, _)| p)
            .collect()
    };
    rooms(a) == rooms(b)
}
