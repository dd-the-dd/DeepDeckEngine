//! The first look at each move: what it starts, answered only by the cards that cut something of what it is about, then the
//! combat of the turn; the estimate says the rest. Every other card stays in the hand or the library it is in, at its odds.
//!
//! They use what I do not see once. Left out here, so left to the estimate: a second hidden answer, a second spell of mine
//! after the move, my own tricks in the combat, a land they destroy that is in no plan, what they do that cuts nothing, and
//! which card of its sort a card drawn, seen or milled is (`told_apart`).

use super::{Act, Finished, Kind, Mark, Proven, Search, due};
use crate::deck::cuts::{Cut, How, there};
use crate::deck::deck_lines::card_of_kind;
use crate::race::read::Reader;
use deepdeck_net::{Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// The steps of a turn up to the end of its combat.
const FIGHT: [&str; 7] = [
    "main1",
    "beginCombat",
    "declareAttackers",
    "declareBlockers",
    "firstStrikeDamage",
    "combatDamage",
    "endCombat",
];

pub(super) struct Brief {
    /// By side, then by card, what it takes away.
    cuts: [Map<Sym, Vec<Cut>>; 2],
    /// By side, the cards a plan needs.
    plans: [Set<Sym>; 2],
    /// Whose turn it was, and whether its combat was still to come.
    turn: Option<usize>,
    /// The estimates made, by what they read of a position; and the positions given each.
    known: FxHashMap<u64, Option<f64>>,
    ends: FxHashMap<u32, u64>,
    seconds: f64,
}

impl Brief {
    pub(super) fn new(reader: &Reader, turn: Option<usize>) -> Self {
        let cuts = [0, 1].map(|side| {
            let mut all: Map<Sym, Vec<Cut>> = Map::default();
            for cut in reader.cuts(side).all {
                all.entry(cut.by).or_default().push(cut);
            }
            all
        });
        Self {
            cuts,
            plans: [0, 1].map(|side| reader.planned(side)),
            turn,
            known: FxHashMap::default(),
            ends: FxHashMap::default(),
            seconds: 0.0,
        }
    }
    /// The cuts of a card, by its name or that of one of its faces.
    fn of(&self, side: usize, card: Sym) -> &[Cut] {
        let all = &self.cuts[side];
        let face = |name: &&Sym| name.as_str().split(" // ").any(|face| card == *face);
        let named = all.get(&card).or_else(|| all.get(all.keys().find(face)?));
        named.map_or(&[], Vec::as_slice)
    }
    /// Whether this move of `side` takes away something the other one is using: what is announced, or what it has in play.
    fn matters(
        &self,
        net: &Live,
        others: [Sym; 2],
        side: usize,
        t: &Transition,
        on: Option<&Transition>,
    ) -> bool {
        let Some(card) = t.card else { return false };
        let cuts = self.of(side, card);
        let spell = on.filter(|on| on.side == Some(others[1 - side]));
        let stops = |cut: &Cut, on: &Transition| {
            Some(cut.takes) == on.card
                && match cut.how {
                    How::Counters { .. } => on.is("cast"),
                    How::Silences => !on.is("cast"),
                    How::Heals(_) => true,
                    _ => false,
                }
        };
        if spell.is_some_and(|on| cuts.iter().any(|cut| stops(cut, on))) {
            return true;
        }
        if side == 0 {
            return false;
        }
        let o = others[0];
        let places = t
            .inputs
            .iter()
            .chain(&t.reads)
            .chain(&t.outputs)
            .map(|(p, _)| *p);
        let places = places.chain(t.transfers.iter().map(|(from, _)| *from));
        let touched = places.filter_map(|p| {
            let place = p.as_str().replacen("dmg:", "bf:", 1);
            let kind = there(net, o, place.as_str().into())?;
            Some((card_of_kind(net, o, kind), kind))
        });
        let mut touched = touched.filter(|(card, _)| {
            let land = net.cards.get(&sym!("{o}:{card}"));
            !land.is_some_and(|c| c.land) || self.plans[0].contains(card)
        });
        touched.any(|(card, kind)| {
            let same = |cut: &Cut| cut.takes == card || cut.token.is_some_and(|k| k == kind);
            cuts.iter().any(same)
        })
    }
}

impl Search<'_> {
    /// Whether the exchange and the combat are over there.
    pub(super) fn settled(&self, m: &Marking, mark: Mark) -> bool {
        let Some(brief) = &self.brief else {
            return false;
        };
        let fights = self
            .active(m)
            .is_some_and(|(i, step)| Some(i) == brief.turn && FIGHT.contains(&step));
        mark.top().is_none() && !fights && due(&self.net, m).is_none()
    }
    /// The estimate there, made once for all the positions it reads the same.
    pub(super) fn settles_at(&mut self, id: u32, done: &Finished) -> Option<f64> {
        let reader = self.reader;
        let brief = self.brief.as_mut()?;
        let read = reader.reading(done.marking());
        brief.ends.insert(id, read);
        *brief.known.entry(read).or_insert_with(|| {
            let began = Instant::now();
            let value = reader.hidden_value(done, true);
            brief.seconds += began.elapsed().as_secs_f64();
            value.map(|v| (v + 1.0) / 2.0)
        })
    }
    /// Of these branches, each the card of `q` it is about, one of each sort. A card put into a graveyard (`yard`) is told from
    /// another by its types and by what may bring it back; one drawn or seen by what it is there for, a piece of a plan by its name.
    pub(super) fn told_apart<T>(
        &self,
        q: Sym,
        yard: bool,
        found: Vec<(f64, T)>,
        card: impl Fn(&T) -> Sym,
    ) -> Vec<(f64, T)> {
        let Some(brief) = &self.brief else {
            return found;
        };
        let side = usize::from(q != self.players[0]);
        let back = self.reader.returned(side);
        // (the sort, the likeliest of it and its own chance)
        let mut sorts: Vec<((String, Option<Sym>), f64, (f64, T))> = vec![];
        for (p, one) in found {
            let card = card(&one);
            let sort = if yard {
                let back = back.contains(&card).then_some(card);
                (self.reader.types(side, card), back)
            } else {
                let piece = brief.plans[side].contains(&card).then_some(card);
                (self.reader.role(side, card).to_owned(), piece)
            };
            match sorts.iter_mut().find(|known| known.0 == sort) {
                Some((_, all, most)) => {
                    *all += p;
                    if p > most.0 {
                        *most = (p, one);
                    }
                }
                None => sorts.push((sort, p, (p, one))),
            }
        }
        sorts.into_iter().map(|(_, p, (_, one))| (p, one)).collect()
    }
    /// Whether they have used a hidden card since the first look began.
    pub(super) fn answered(&self, m: &Marking) -> bool {
        self.brief.is_some() && self.hidden(m, 1) < self.hidden(&self.origin, 1)
    }
    /// Of these plays, those the first look keeps.
    pub(super) fn looks_at(
        &self,
        side: usize,
        acts: Vec<Act>,
        on: Option<&Transition>,
    ) -> Vec<Act> {
        let Some(brief) = self.brief.as_ref().filter(|_| self.opened > 1) else {
            return acts;
        };
        let keeps = |act: &Act| {
            let t = self.net.transitions.need(act.name);
            brief.matters(&self.net, self.players, side, &t, on)
        };
        acts.into_iter().filter(keeps).collect()
    }
}

/// The first look at every move there, as JSON: for each its value, how many estimates it took, and how many answers were told
/// apart at most.
pub fn glance(net: &Rc<Live>, reader: &Reader, at: &Marking, seconds: f64, positions: usize) -> Ir {
    let began = Instant::now();
    let mut search = Search::new(
        net.clone(),
        reader,
        &reader.asked(at),
        2,
        None,
        Proven::default(),
    );
    let turn = search.active(at).map(|(i, _)| i);
    search.brief = Some(Brief::new(reader, turn));
    let ready = began.elapsed().as_secs_f64();
    search.begin();
    // (when every move had a value for the first time)
    let first = Cell::new(None::<f64>);
    search.run(&|s| {
        let past = began.elapsed().as_secs_f64();
        let mut moves = s.nodes[0].branches.iter();
        if first.get().is_none() && moves.all(|b| s.nodes[b.1 as usize].seen.is_some()) {
            first.set(Some(past));
        }
        past >= seconds || s.positions() >= positions
    });
    let brief = search.brief.as_ref().expect("set above");
    let moves = search.nodes[0].branches.iter().map(|(_, to, name)| {
        let (mut seen, mut next) = (Set::<u32>::default(), vec![*to]);
        let (mut reads, mut answers, mut left) = (Set::<u64>::default(), 0, 0i64);
        while let Some(id) = next.pop() {
            if !seen.insert(id) {
                continue;
            }
            let node = &search.nodes[id as usize];
            reads.extend(brief.ends.get(&id));
            left += i64::from(node.kind == Kind::Open);
            if node.kind == Kind::Ranked {
                answers = answers.max(node.branches.len() - 1);
            }
            next.extend(node.branches.iter().map(|b| b.1));
        }
        let value = search.nodes[*to as usize].seen;
        ir!({"move": *name, "value": value.map_or(Ir::Null, |v| Ir::from((v + 1.0) / 2.0)), "positions": seen.len() as i64,
            "estimates": reads.len() as i64, "answers": answers as i64, "left": left})
    });
    let moves: Vec<Ir> = moves.collect();
    ir!({"moves": Ir::list(moves), "opened": search.opened as i64, "estimates": brief.known.len() as i64,
        "ready": ready, "first": first.get().map_or(Ir::Null, Ir::from), "leaves": brief.seconds, "seconds": began.elapsed().as_secs_f64(),
        "waiting": search.nodes.iter().filter(|n| n.kind == Kind::Open).count() as i64,
        "stuck": Ir::map(search.stuck.iter().map(|(p, n)| (*p, Ir::from(*n))).collect::<Vec<_>>())})
}
