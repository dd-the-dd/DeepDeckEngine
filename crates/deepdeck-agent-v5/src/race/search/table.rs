//! The positions as both players see them: no card of a hand or of a library has a name there, only their numbers are known.
//!
//! What can be done is read once for all the hands: every card is lent to both of them, the net is asked, and what is missing
//! after a move says which cards it needs. So a move is there for the hands that hold these cards, and for no other; and a card
//! nobody has shown never makes a position of its own. A card that comes where everybody sees it does, but only when something
//! there tells it from another (`cells::kinds`). Which hands there are, and their odds, is not known here (`hands`).

use super::super::cells::kinds;
use super::{Finished, Kind, Mark, Search, unfinished, unnamed_in_graveyard};
use crate::race::read::Reader;
use deepdeck_net::{Marking, Sym, Transition, marking_key, sym};
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

/// Copies of a card lent to a hand or a library: one to play, one to pay for it.
const LENT: f64 = 2.0;
/// The other ways to pay looked for, at most.
const WAYS: usize = 8;

/// Cards by their rank in the list of their owner, and how many.
pub type Cards = Vec<(u8, i8)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Top {
    #[default]
    Same,
    /// This card is put there, over those known.
    On(u8),
    /// The same, and nothing is known any more of what was there.
    Only(u8),
    Gone,
}

/// What a move asks of the cards of a side nobody sees, and what it does to them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Change {
    /// Held; in the library.
    pub needs: Cards,
    pub looks: Cards,
    /// Come (or gone when it is negative) to the hand and to the library.
    pub hand: Cards,
    pub library: Cards,
    pub top: Top,
}

/// Where a move leads. `or`: where it leads when what it asks is not there.
#[derive(Clone, Debug)]
pub struct To {
    pub at: u32,
    pub change: [Change; 2],
    pub or: Option<Box<To>>,
}
impl To {
    pub fn plain(&self) -> bool {
        self.change == <[Change; 2]>::default() && self.or.is_none()
    }
}

/// A move, and the needs of the same one paid another way: whoever can pay as one of these does.
#[derive(Clone, Debug)]
pub struct Move {
    pub name: Sym,
    pub to: To,
    pub unless: Vec<Cards>,
}

/// How a card leaves a hand without having been named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// To the graveyard, or out of the game: everybody sees which.
    Seen,
    /// Back into the library.
    Back,
}

/// What a position asks for.
#[derive(Debug)]
pub enum Step {
    /// Not read by this search.
    Stuck(Sym),
    On(To),
    /// `quiet`: where it leads when the other side knows that nothing can be done.
    Choice {
        side: usize,
        moves: Vec<Move>,
        quiet: Option<To>,
    },
    /// The next card of a library comes to the hand; or is looked at, those looked at being put in order when `true`.
    Draw(usize, u32),
    Look(usize, u32, bool),
    /// The next card of a library is seen by all: where it leads, by kind of card.
    Mill(usize, Vec<(u8, u32)>),
    /// Its player gives up a card of its hand: which one is seen when it leads somewhere by kind.
    Lose(usize, How, Vec<(u8, u32)>),
    /// A card of the hand is put on top of the library; the cards looked at are put in an order, or the library is shuffled.
    Put(usize, u32),
    Order(usize, u32, Option<u32>),
}

/// A position everybody sees.
pub struct Seen {
    pub at: Marking,
    pub round: u8,
    pub mark: Mark,
    /// By side, the cards of the hand and of the library that can still be told by name.
    pub cards: [[u8; 2]; 2],
    /// Won less lost, when it is over.
    pub over: Option<f64>,
    /// Nothing more is read after it: it is given an estimate.
    pub last: bool,
}

/// What a place says of a card.
#[derive(Clone, Copy)]
enum Says {
    Hand(usize, u8),
    Library(usize, u8),
    Top(usize, usize, u8),
    /// Where everybody sees it: the place of the first card of its kind.
    Pile(Sym),
}

struct Lent {
    m: Marking,
    hand: [Vec<f64>; 2],
    library: [Vec<f64>; 2],
    top: [Vec<u8>; 2],
    /// The cards known on top were lent a name.
    tops: bool,
}

/// The cards lent at a position, all of them, and what the net allows then.
type Allowed = (Lent, Vec<Arc<Transition>>);

enum Odd {
    /// A card known on top was put where everybody sees it: which one is for its player to say.
    Milled,
    Unread(Sym),
}

/// The position it starts from; by side and rank, the cards nobody has shown and those held; those known on top.
pub type Root = (u32, [[Vec<i64>; 2]; 2], [Vec<u8>; 2]);

pub struct Table<'a> {
    root: Root,
    moves: Search<'a>,
    reader: &'a Reader,
    seen: Vec<Seen>,
    steps: Vec<Option<Rc<Step>>>,
    known: FxHashMap<u64, u32>,
    says: FxHashMap<Sym, Says>,
    /// By side and rank: its place in the hand and in the library.
    places: [Vec<[Sym; 2]>; 2],
    /// By side, the cards lent as those known on top: none that a move looks for by name, as far as there are.
    lays: [Vec<u8>; 2],
    /// By side and rank, the card that stands for its kind where everybody sees it.
    pub kinds: [Vec<u8>; 2],
    /// The cards on top of a library the net keeps in order.
    pub depth: usize,
    rounds: u8,
    /// Whose turn it is where it starts.
    first: usize,
    /// By side, the cards named at the start less the size of its library and its hand.
    beyond: [i64; 2],
    /// The other side knows my hand.
    shown: bool,
    pub seconds: f64,
}

fn known(q: Sym) -> Sym {
    sym!("known:{q}")
}

impl<'a> Table<'a> {
    pub fn new(mut moves: Search<'a>, reader: &'a Reader, shown: bool) -> Self {
        (moves.ranks, moves.shown, moves.table) = (false, shown, true);
        let players = moves.players;
        let kinds = [0, 1].map(|i| {
            let (names, back) = (reader.names(i), reader.returned(i));
            kinds(moves.net.net(), players[i], names, &back)
        });
        let mut says = FxHashMap::default();
        let mut depth = 0;
        for (i, q) in players.into_iter().enumerate() {
            let names = reader.names(i);
            for (k, c) in names.iter().enumerate() {
                let rank = k as u8;
                says.insert(sym!("hand:{q}:{c}"), Says::Hand(i, rank));
                says.insert(sym!("lib:{q}:{c}"), Says::Library(i, rank));
                for d in 1.. {
                    let place = sym!("top:{q}:{d}:{c}");
                    if !moves.net.has(place) {
                        break;
                    }
                    depth = depth.max(d);
                    says.insert(place, Says::Top(i, d, rank));
                }
                let stands = names[usize::from(kinds[i][k])];
                for zone in ["gy", "exile", "keeps"] {
                    let to = sym!("{zone}:{q}:{stands}");
                    says.insert(sym!("{zone}:{q}:{c}"), Says::Pile(to));
                }
            }
        }
        let places = [0, 1].map(|i| {
            let q = players[i];
            let of = |c: &Sym| [sym!("hand:{q}:{c}"), sym!("lib:{q}:{c}")];
            reader.names(i).iter().map(of).collect::<Vec<_>>()
        });
        let mut looked = [0, 1].map(|i| vec![false; reader.names(i).len()]);
        for t in moves.net.transitions.values().filter(|t| !t.is("draw")) {
            for (p, w) in &t.inputs {
                if let (Some(Says::Library(i, k)), Some(_)) = (says.get(p), w.constant()) {
                    looked[*i][usize::from(*k)] = true;
                }
            }
        }
        let lays = looked.map(|looked| {
            let mut all: Vec<u8> = (0..looked.len()).map(|k| k as u8).collect();
            all.sort_by_key(|k| looked[usize::from(*k)]);
            all
        });
        Self {
            root: Root::default(),
            places,
            lays,
            moves,
            reader,
            seen: vec![],
            steps: vec![],
            known: FxHashMap::default(),
            says,
            kinds,
            depth,
            rounds: 1,
            first: 0,
            beyond: [0; 2],
            shown,
            seconds: 0.0,
        }
    }

    /// Nothing read, up to this horizon.
    pub fn start(&mut self, rounds: u8) {
        (self.rounds, self.seen, self.steps) = (rounds, vec![], vec![]);
        self.known.clear();
        let root = self.moves.start().expect("not opened yet");
        self.first = self.moves.active(&root).map_or(0, |a| a.0);
        let mut at = Marking::new();
        let mut held = [0, 1].map(|i| vec![0; self.reader.names(i).len()]);
        let mut unseen = held.clone();
        let mut tops: [Vec<(usize, u8)>; 2] = Default::default();
        for (p, n) in root.iter().filter(|x| x.1 != 0.0) {
            match self.says.get(&p) {
                Some(Says::Hand(i, k)) => held[*i][usize::from(*k)] += n as i64,
                Some(Says::Library(i, k)) => unseen[*i][usize::from(*k)] += n as i64,
                Some(Says::Top(i, d, k)) => tops[*i].push((*d, *k)),
                Some(Says::Pile(to)) => at.add(*to, n),
                None => at.set(p, n),
            }
        }
        let mut cards = [[0u8; 2]; 2];
        let mut all: [[Vec<i64>; 2]; 2] = Default::default();
        for (i, q) in self.moves.players.into_iter().enumerate() {
            for (a, b) in unseen[i].iter_mut().zip(&held[i]) {
                *a += b;
            }
            let (hand, size) = (
                at.at(sym!("hand:{q}")) as i64,
                unseen[i].iter().sum::<i64>(),
            );
            let left = (size - hand).max(0);
            cards[i] = [hand as u8, left as u8];
            self.beyond[i] = left - at.at(sym!("lib:{q}")) as i64;
            all[i] = [unseen[i].clone(), held[i].clone()];
        }
        let tops = tops.map(|mut top| {
            top.sort_unstable();
            top.into_iter().map(|t| t.1).collect::<Vec<u8>>()
        });
        for (top, q) in tops.iter().zip(self.moves.players) {
            at.set(known(q), top.len() as f64);
        }
        let mark = Mark {
            dealt: [true; 2],
            ..Mark::default()
        };
        let root = self.put(at.compact(), 0, mark, cards);
        self.root = (root, all, tops);
    }
    /// Where it starts: the position, and by side the cards nobody has shown, those held for sure and those known on top, by rank.
    pub fn begins(&self) -> Root {
        self.root.clone()
    }

    fn put(&mut self, at: Marking, round: u8, mark: Mark, cards: [[u8; 2]; 2]) -> u32 {
        let _t = crate::race::probe::Until("net put", std::time::Instant::now());
        let mut hasher = FxHasher::default();
        (marking_key(&at), round, mark, cards).hash(&mut hasher);
        let next = self.seen.len() as u32;
        let id = *self.known.entry(hasher.finish()).or_insert(next);
        if id < next {
            return id;
        }
        let over = self.moves.result(&at);
        let step = self.moves.active(&at).map(|a| a.1);
        let ends = round >= self.rounds || round + 1 == self.rounds && step == Some("cleanup");
        let whole =
            |i: usize| f64::from(cards[i][0]) == at.at(sym!("hand:{}", self.moves.players[i]));
        let last = over.is_none()
            && ends
            && mark.cast[0].is_none()
            && whole(0)
            && whole(1)
            && Finished::of(&self.moves.net, &at).is_ok();
        self.steps.push(None);
        self.seen.push(Seen {
            at,
            round,
            mark,
            cards,
            over,
            last,
        });
        id
    }
    pub fn seen(&self, id: u32) -> &Seen {
        &self.seen[id as usize]
    }
    pub fn len(&self) -> usize {
        self.seen.len()
    }
    pub fn read(&self) -> usize {
        self.steps.iter().flatten().count()
    }
    /// All that the estimate reads of this position.
    pub fn reading(&self, m: &Marking) -> u64 {
        crate::race::probe::timed("reading", || self.reader.reading(m))
    }
    /// The estimate of this position, the cards of both sides named in `m` as far as they are.
    pub fn estimate(&self, m: &Marking, sure: bool, near: bool) -> Option<f64> {
        match sure {
            false if near => self.reader.probed(m, 8),
            true => self.reader.hidden_value(&Finished(m)),
            false => self.reader.quick_value(&Finished(m)),
        }
    }

    /// What it asks for, read once. Moves that only wait are gone through.
    pub fn step(&mut self, id: u32) -> Rc<Step> {
        if let Some(known) = &self.steps[id as usize] {
            return known.clone();
        }
        let began = std::time::Instant::now();
        let step = Rc::new(self.reads(id).unwrap_or_else(Step::Stuck));
        self.seconds += began.elapsed().as_secs_f64();
        self.steps[id as usize] = Some(step.clone());
        step
    }
    /// The position it is once all that asks nothing of anybody has happened.
    pub fn follow(&mut self, mut id: u32) -> u32 {
        for _ in 0..1_000 {
            let here = &self.seen[id as usize];
            if here.over.is_some() || here.last {
                break;
            }
            match &*self.step(id) {
                Step::On(to) if to.plain() && to.at != id => id = to.at,
                _ => break,
            }
        }
        id
    }

    /// `without`: by side, the cards that are lent to no hand, and to no library.
    fn lends(&self, id: u32, hands: [bool; 2], tops: bool, without: &[Vec<u8>; 2]) -> Lent {
        let here = &self.seen[id as usize];
        let mut m = here.at.clone();
        let mut out = Lent {
            m: Marking::new(),
            hand: Default::default(),
            library: Default::default(),
            top: Default::default(),
            tops,
        };
        for (i, q) in self.moves.players.into_iter().enumerate() {
            let names = self.reader.names(i);
            let size = here.at.at(sym!("lib:{q}"));
            let copies = if size < 1.0 {
                0.0
            } else {
                (size - 1.0).clamp(1.0, LENT)
            };
            let hand = if hands[i] && here.at.at(sym!("hand:{q}")) >= 1.0 {
                LENT
            } else {
                0.0
            };
            let lent = |n: f64, k: usize| {
                if without[i].contains(&(k as u8)) {
                    0.0
                } else {
                    n
                }
            };
            out.hand[i] = (0..names.len()).map(|k| lent(hand, k)).collect();
            out.library[i] = (0..names.len()).map(|k| lent(copies, k)).collect();
            for (k, places) in self.places[i].iter().enumerate() {
                for (place, n) in places.iter().zip([out.hand[i][k], out.library[i][k]]) {
                    if n > 0.0 {
                        m.set(*place, n);
                    }
                }
            }
            let there = here.at.at(known(q)) as usize;
            if tops {
                out.top[i] = (0..there).map(|d| self.lays[i][d % names.len()]).collect();
                for (d, k) in out.top[i].iter().enumerate() {
                    m.set(sym!("top:{q}:{}:{}", d + 1, names[usize::from(*k)]), 1.0);
                }
            } else {
                m.set(known(q), 0.0);
            }
        }
        out.m = m.compact();
        out
    }

    /// The position after a move made with the cards lent, those given back, and what it did to those nobody sees.
    fn gives(&mut self, id: u32, lent: &Lent, after: &Marking, mark: Mark) -> Result<To, Odd> {
        let _t = crate::race::probe::Until("net gives", std::time::Instant::now());
        let mut at = Marking::new();
        let mut hand = [0, 1].map(|i| vec![0.0; lent.hand[i].len()]);
        let mut library = hand.clone();
        let mut tops: [Vec<(usize, u8)>; 2] = Default::default();
        for (p, n) in after.iter().filter(|x| x.1.abs() > 1e-9) {
            match self.says.get(&p) {
                Some(Says::Hand(i, k)) => hand[*i][usize::from(*k)] = n,
                Some(Says::Library(i, k)) => library[*i][usize::from(*k)] = n,
                Some(Says::Top(i, d, k)) => tops[*i].push((*d, *k)),
                Some(Says::Pile(to)) => at.add(*to, n),
                None => at.set(p, n),
            }
        }
        let here = &self.seen[id as usize];
        let (round, mut cards) = (here.round, here.cards);
        let mut change: [Change; 2] = Default::default();
        for (i, q) in self.moves.players.into_iter().enumerate() {
            let known = known(q);
            let there = here.at.at(known);
            let now = std::mem::take(&mut tops[i]);
            let mut now = now;
            now.sort_unstable();
            let now: Vec<u8> = now.into_iter().map(|t| t.1).collect();
            let was = &lent.top[i];
            let of = &mut change[i];
            of.top = match () {
                () if lent.tops && now == *was => Top::Same,
                () if !lent.tops && now.is_empty() => {
                    at.set(known, there);
                    Top::Same
                }
                () if was.first().is_some_and(|k| {
                    library[i][usize::from(*k)] < lent.library[i][usize::from(*k)]
                        && now.len() < was.len()
                }) =>
                {
                    return Err(Odd::Milled);
                }
                () if now.is_empty() => Top::Gone,
                () if lent.tops && now.len() > 1 && was.starts_with(&now[1..]) => Top::On(now[0]),
                () if now.len() == 1 && there > 0.0 => Top::Only(now[0]),
                () if now.len() == 1 => Top::On(now[0]),
                () => return Err(Odd::Unread(known)),
            };
            if !lent.tops && matches!(of.top, Top::Only(_)) {
                of.top = Top::On(now[0]);
                at.set(known, (there + 1.0).min(self.depth as f64));
            }
            let moved = |now: &[f64], was: &[f64]| -> Cards {
                let all = now.iter().zip(was).enumerate();
                all.filter(|(_, (a, b))| a != b)
                    .map(|(k, (a, b))| (k as u8, (a - b) as i8))
                    .collect()
            };
            of.hand = moved(&hand[i], &lent.hand[i]);
            of.library = moved(&library[i], &lent.library[i]);
            let less = |of: &Cards| -> Cards {
                let less = of.iter().filter(|c| c.1 < 0);
                less.map(|c| (c.0, -c.1)).collect()
            };
            (of.needs, of.looks) = (less(&of.hand), less(&of.library));
            for (n, all) in cards[i].iter_mut().zip([&of.hand, &of.library]) {
                let more: i64 = all.iter().map(|c| i64::from(c.1)).sum();
                *n = (i64::from(*n) + more).max(0) as u8;
            }
        }
        let turn = (self.first + usize::from(round)) % 2;
        let turned = self.moves.active(after).is_some_and(|a| a.0 != turn);
        let mark = Mark {
            dealt: [true; 2],
            ..mark
        };
        Ok(To {
            at: self.put(at.compact(), round + u8::from(turned), mark, cards),
            change,
            or: None,
        })
    }
    /// The same position but for what `f` does to it, that moves no card nobody sees.
    fn then(&mut self, id: u32, cards: [[u8; 2]; 2], f: impl FnOnce(&mut Marking)) -> u32 {
        let here = &self.seen[id as usize];
        let (round, mark, mut at) = (here.round, here.mark, here.at.clone());
        f(&mut at);
        let at = self.moves.settles(at.compact());
        self.put(at, round, mark, cards)
    }

    fn reads(&mut self, id: u32) -> Result<Step, Sym> {
        const NONE: [Vec<u8>; 2] = [vec![], vec![]];
        let here = &self.seen[id as usize];
        let (at, mark, cards) = (here.at.clone(), here.mark, here.cards);
        let players = self.moves.players;
        if self.moves.puts
            && let Some(i) = self.moves.put_back_due(&at)
        {
            let q = players[i];
            let mut now = cards;
            now[i] = [cards[i][0] - 1, cards[i][1] + 1];
            let depth = self.depth as f64;
            let to = self.then(id, now, |m| {
                m.add(sym!("putBackReq:{q}:top"), -1.0);
                m.add(sym!("hand:{q}"), -1.0);
                m.add(sym!("lib:{q}"), 1.0);
                m.set(known(q), (m.at(known(q)) + 1.0).min(depth));
            });
            return Ok(Step::Put(i, to));
        }
        let lent =
            crate::race::probe::timed("net lends", || self.lends(id, [true; 2], true, &NONE));
        let enabled = crate::race::probe::timed("net enabled", || {
            self.moves.net.enabled_transitions(&lent.m)
        });
        let urgent = enabled
            .first()
            .is_some_and(|t| t.urgent && mark.top() != Some(t.id));
        if !urgent && (mark.top().is_none() || unfinished(&at, players)) {
            for i in 0..2 {
                if let Some(step) = self.unnamed(id, i)? {
                    return Ok(step);
                }
            }
            if !enabled.iter().any(|t| t.is("claim")) {
                if let Some((q, request)) = self.moves.look(&at) {
                    return self.looks(id, usize::from(q != players[0]), request, &lent);
                }
                for (i, q) in players.into_iter().enumerate() {
                    if at.at(sym!("drawReq:{q}")) >= 1.0 && at.at(sym!("lib:{q}")) >= 1.0 {
                        let to = self.draws(id, i, &enabled, &lent)?;
                        return Ok(Step::Draw(i, to));
                    }
                }
            }
        }
        self.chooses(id, &NONE, Some((lent, enabled)))
    }

    /// A card that left a hand, or a library, and that nobody has named.
    fn unnamed(&mut self, id: u32, i: usize) -> Result<Option<Step>, Sym> {
        let here = &self.seen[id as usize];
        let (at, cards) = (here.at.clone(), here.cards);
        let q = self.moves.players[i];
        let held = i64::from(cards[i][0]) - at.at(sym!("hand:{q}")) as i64;
        let left = i64::from(cards[i][1]) - self.beyond[i] - at.at(sym!("lib:{q}")) as i64;
        let buried = unnamed_in_graveyard(&at, q);
        let from_hand = held > 0;
        if held < 0 {
            return Err(sym!("hand:{q}"));
        }
        if !from_hand && buried <= 0 {
            return Ok(None);
        }
        let mut now = cards;
        let discards = self.moves.active(&at).is_some_and(|a| a.1 == "cleanup");
        let to_yard = !from_hand || discards || buried > left.max(0);
        if from_hand {
            now[i][0] -= 1;
            if !to_yard && left < 0 {
                now[i][1] += 1;
                let to = self.then(id, now, |_| {});
                return Ok(Some(Step::Lose(i, How::Back, vec![(0, to)])));
            }
            if !to_yard {
                let to = self.then(id, now, |_| {});
                return Ok(Some(Step::Lose(i, How::Seen, vec![(0, to)])));
            }
        } else {
            now[i][1] = cards[i][1].checked_sub(1).ok_or(sym!("lib:{q}"))?;
        }
        // (exiled instead: it never comes there, and nothing sees it come)
        let comes = at.at(sym!("gyExile:{q}")) < 1.0;
        let mut kinds = self.kinds[i].clone();
        kinds.sort_unstable();
        kinds.dedup();
        kinds.truncate(if comes { usize::MAX } else { 1 });
        let mut out = vec![];
        for kind in kinds {
            let card = self.reader.names(i)[usize::from(kind)];
            let net = self.moves.net.clone();
            let to = self.then(id, now, |m| {
                m.add(sym!("gy:{q}:{card}"), 1.0);
                if !from_hand && m.at(known(q)) >= 1.0 {
                    m.add(known(q), -1.0);
                }
                let arrivals = net.arrivals.get(&(q, card));
                for (place, w, zone) in arrivals.into_iter().flatten() {
                    if comes && !from_hand && !zone.is_some_and(|z| z == "battlefield") {
                        let more = w.value(m);
                        m.add(*place, more);
                    }
                }
            });
            out.push((kind, to));
        }
        Ok(Some(if from_hand {
            Step::Lose(i, How::Seen, out)
        } else {
            Step::Mill(i, out)
        }))
    }

    /// The position after a draw: whatever the card is, everybody sees the same.
    fn draws(
        &mut self,
        id: u32,
        i: usize,
        enabled: &[Arc<Transition>],
        lent: &Lent,
    ) -> Result<u32, Sym> {
        let q = self.moves.players[i];
        let request = sym!("drawReq:{q}");
        let mine = || {
            enabled
                .iter()
                .filter(|t| t.is("draw") && t.side == Some(q) && t.takes(request))
        };
        let top = mine().find(|t| t.told("knownTop").truthy());
        let named = mine().find(|t| {
            t.card
                .is_some_and(|c| lent.m.at(sym!("lib:{q}:{c}")) >= 1.0)
        });
        let t = top.or(named).ok_or(request)?;
        let card = t.card.ok_or(request)?;
        let mut after = self.moves.settles(self.moves.net.fire(&lent.m, t));
        // (which one it is, is said by the hands)
        let (hand, library) = (sym!("hand:{q}:{card}"), sym!("lib:{q}:{card}"));
        after.set(hand, lent.m.at(hand));
        after.set(library, lent.m.at(library));
        let names = self.reader.names(i);
        let there = lent.m.at(known(q)) as usize;
        for d in 1..=self.depth {
            for c in names {
                after.set(sym!("top:{q}:{d}:{c}"), 0.0);
            }
        }
        for (d, k) in lent.top[i].iter().enumerate() {
            after.set(sym!("top:{q}:{}:{}", d + 1, names[usize::from(*k)]), 1.0);
        }
        after.set(known(q), there as f64);
        let mark = self.seen[id as usize].mark;
        let to = self.gives(id, lent, &after, mark).map_err(|_| request)?;
        let now = self.seen[to.at as usize].cards;
        let mut cards = now;
        cards[i] = [now[i][0] + 1, now[i][1].saturating_sub(1)];
        let seen = &self.seen[to.at as usize];
        let (mut at, round, mark) = (seen.at.clone(), seen.round, seen.mark);
        if there > 0 {
            at.add(known(q), -1.0);
        }
        match to.plain() {
            true => Ok(self.put(at.compact(), round, mark, cards)),
            false => Err(request),
        }
    }

    /// Cards are looked at on top of a library: the next one down is seen, then its player chooses.
    fn looks(&mut self, id: u32, i: usize, request: Sym, lent: &Lent) -> Result<Step, Sym> {
        let here = &self.seen[id as usize];
        let (at, cards, mark) = (here.at.clone(), here.cards, here.mark);
        let q = self.moves.players[i];
        let base = format!(
            "look:{}",
            request.as_str().strip_prefix("lookReq:").unwrap_or("")
        );
        let sort = request.as_str().split(':').nth(2).unwrap_or("");
        let (orders, puts) = (sort.starts_with("order"), sort == "surveil");
        let asked = at.at(request) as usize;
        let there = at.at(known(q)) as usize;
        let net = self.moves.net.clone();
        let get = |end: &str| {
            let t = net.transitions.get(sym!("{base}:{end}"));
            t.filter(|t| net.enabled(&lent.m, t))
        };
        let keep = get("keep").filter(|_| orders || puts && asked == 1);
        let keep = keep.ok_or(request)?;
        if there < asked.min(usize::from(cards[i][1])) {
            if there >= self.depth {
                return Err(request);
            }
            let mut now = at;
            now.add(known(q), 1.0);
            let round = self.seen[id as usize].round;
            return Ok(Step::Look(i, self.put(now, round, mark, cards), orders));
        }
        // (what is known on top is said by the hands)
        let on = |table: &mut Self, after: Marking, left: usize| -> Result<u32, Sym> {
            let mut after = after;
            for d in 1..=table.depth {
                for c in table.reader.names(i) {
                    after.set(sym!("top:{q}:{d}:{c}"), 0.0);
                }
            }
            after.set(known(q), 0.0);
            let bare = table.lends(id, [true; 2], false, &Default::default());
            let to = table
                .gives(id, &bare, &after.compact(), mark)
                .map_err(|_| request)?;
            if !to.plain() {
                return Err(request);
            }
            let seen = &table.seen[to.at as usize];
            let (mut at, round) = (seen.at.clone(), seen.round);
            at.set(known(q), left as f64);
            Ok(table.put(at.compact(), round, mark, cards))
        };
        let kept = self.moves.fires(&lent.m, &keep);
        let same = on(self, kept.clone(), there)?;
        if orders {
            let shuffled = if sort == "order" {
                None
            } else {
                Some(on(self, kept, 0)?)
            };
            return Ok(Step::Order(i, same, shuffled));
        }
        let to = |at| To {
            at,
            change: Default::default(),
            or: None,
        };
        let mut moves = vec![Move {
            name: sym!("keeps"),
            to: to(same),
            unless: vec![],
        }];
        if let Some(away) = get("away") {
            // (put into the graveyard with no name: it is told next, as for any card a library puts there)
            let mut after = net.fire(&lent.m, &away);
            for (k, c) in self.reader.names(i).iter().enumerate() {
                let yard = sym!("gy:{q}:{c}");
                after.set(yard, lent.m.at(yard));
                after.set(sym!("lib:{q}:{c}"), lent.library[i][k]);
            }
            after.set(sym!("gy:{q}"), at.at(sym!("gy:{q}")) + 1.0);
            after.set(sym!("lib:{q}"), at.at(sym!("lib:{q}")) - 1.0);
            moves.push(Move {
                name: sym!("away"),
                to: to(on(self, after, there)?),
                unless: vec![],
            });
        }
        Ok(Step::Choice {
            side: i,
            moves,
            quiet: None,
        })
    }

    /// Whoever chooses has all the moves of all the hands, each with what it needs.
    fn chooses(
        &mut self,
        id: u32,
        without: &[Vec<u8>; 2],
        first: Option<Allowed>,
    ) -> Result<Step, Sym> {
        let (kind, moves) = self.made(id, [true; 2], without, first)?;
        let side = match kind {
            Kind::Mine => 0,
            Kind::Theirs => 1,
            _ => {
                let mut all = moves.into_iter();
                let (Some(only), None) = (all.next(), all.next()) else {
                    return Err(sym!("chance"));
                };
                return Ok(Step::On(self.or(id, only, without)?.to));
            }
        };
        let hand = i64::from(self.seen[id as usize].cards[side][0]);
        let names = self.reader.names(side);
        let can = |m: &Move| {
            m.to.change[side]
                .needs
                .iter()
                .map(|c| i64::from(c.1))
                .sum::<i64>()
                <= hand
        };
        let mut out: Vec<Move> = vec![];
        let (mut found, mut lent) = (moves, without.clone());
        for _ in 0..WAYS {
            // (a play is paid one way: what else could pay for it is found with what paid taken away)
            let mut paid: Vec<u8> = vec![];
            for mut one in found.into_iter().filter(can) {
                let needs = one.to.change[side].needs.clone();
                let own = self
                    .moves
                    .net
                    .transitions
                    .get(one.name)
                    .and_then(|t| t.card);
                let more = needs.iter().map(|c| c.0).filter(|k| {
                    let name = names[usize::from(*k)];
                    own.is_some_and(|c| c != name) && !one.name.contains(name.as_str())
                });
                paid.extend(more);
                // (the same card cast from the graveyard is another move, and not another way to pay)
                let held =
                    |needs: &Cards| needs.iter().any(|c| own == Some(names[usize::from(c.0)]));
                let known = out.iter().filter(|m| m.name == one.name);
                let known = known.map(|m| m.to.change[side].needs.clone());
                let known: Vec<Cards> = known.filter(|of| held(of) == held(&needs)).collect();
                if known.contains(&needs) {
                    continue;
                }
                one.unless = known;
                out.push(one);
            }
            paid.retain(|k| !lent[side].contains(k));
            if paid.is_empty() {
                break;
            }
            lent[side].extend(paid);
            found = self.made(id, [true; 2], &lent, None)?.1;
        }
        if let Some(first) = out.first_mut() {
            let first = std::mem::replace(
                first,
                Move {
                    name: sym!(""),
                    to: To {
                        at: id,
                        change: Default::default(),
                        or: None,
                    },
                    unless: vec![],
                },
            );
            out[0] = self.or(id, first, without)?;
        }
        let quiet = if side == 0 && self.shown && out.len() > 1 {
            match self.made(id, [false, true], without, None)? {
                (Kind::Chance, mut only) if only.len() == 1 => Some(only.remove(0).to),
                _ => None,
            }
        } else {
            None
        };
        if out.is_empty() {
            return Err(sym!("no move"));
        }
        Ok(Step::Choice {
            side,
            moves: out,
            quiet,
        })
    }

    /// The same, and where it leads when a library does not have what is looked for there.
    fn or(&mut self, id: u32, mut only: Move, without: &[Vec<u8>; 2]) -> Result<Move, Sym> {
        let asks = |i: usize| {
            only.to.change[i]
                .looks
                .iter()
                .chain(&only.to.change[i].needs)
                .map(|c| c.0)
        };
        let both = [0, 1].map(|i| asks(i).collect::<Vec<u8>>());
        if both.iter().all(Vec::is_empty) {
            return Ok(only);
        }
        let mut less = without.clone();
        for (all, more) in less.iter_mut().zip(both) {
            if more.iter().any(|k| all.contains(k)) {
                return Ok(only);
            }
            all.extend(more);
        }
        let (_, others) = self.made(id, [true; 2], &less, None)?;
        if let Some(other) = others.into_iter().find(|m| m.name == only.name) {
            only.to.or = Some(Box::new(self.or(id, other, &less)?.to));
        }
        Ok(only)
    }

    fn made(
        &mut self,
        id: u32,
        hands: [bool; 2],
        without: &[Vec<u8>; 2],
        mut first: Option<Allowed>,
    ) -> Result<(Kind, Vec<Move>), Sym> {
        for tops in [true, false] {
            let (lent, enabled) = match first.take() {
                Some((lent, enabled)) => (lent, Some(enabled)),
                None => (self.lends(id, hands, tops, without), None),
            };
            self.moves.whole.borrow_mut().clear();
            let (kind, made) = crate::race::probe::timed("net next", || {
                self.moves
                    .next_from(&lent.m, self.seen[id as usize].mark, enabled)
            })?;
            let whole = std::mem::take(&mut *self.moves.whole.borrow_mut());
            let side = usize::from(kind == Kind::Theirs);
            let mut whole = whole.into_iter();
            let mut out = vec![];
            let mut milled = false;
            for (_, after, name, mark) in made {
                let mut to = match self.gives(id, &lent, &after, mark) {
                    Ok(to) => to,
                    Err(Odd::Milled) if tops => {
                        milled = true;
                        break;
                    }
                    Err(Odd::Milled) => return Err(name),
                    Err(Odd::Unread(place)) => return Err(place),
                };
                // (announced: what it needs once it resolves has to be there already)
                let mut left = whole.clone();
                if let Some(full) = left.next().filter(|w| w.0 == name) {
                    whole = left;
                    let known: Vec<u8> = lent.top[side].clone();
                    let names = self.reader.names(side);
                    let q = self.moves.players[side];
                    let gone = |zone: &str, was: &[f64]| -> Cards {
                        let all = names.iter().zip(was).enumerate();
                        let all =
                            all.map(|(k, (c, n))| (k as u8, n - full.1.at(sym!("{zone}:{q}:{c}"))));
                        all.filter(|c| c.1 > 0.0)
                            .map(|c| (c.0, c.1 as i8))
                            .collect()
                    };
                    let of = &mut to.change[side];
                    for card in gone("hand", &lent.hand[side]) {
                        if !of.needs.iter().any(|c| c.0 == card.0 && c.1 >= card.1) {
                            of.needs.retain(|c| c.0 != card.0);
                            of.needs.push(card);
                        }
                    }
                    of.needs.sort_unstable();
                    if of.looks.is_empty() {
                        of.looks = gone("lib", &lent.library[side]);
                        of.looks.retain(|c| !known.contains(&c.0));
                    }
                }
                out.push(Move {
                    name,
                    to,
                    unless: vec![],
                });
            }
            if !milled {
                return Ok((kind, out));
            }
        }
        Err(sym!("top"))
    }

    pub fn place(&self, i: usize, rank: usize) -> [Sym; 2] {
        self.places[i][rank]
    }
}
