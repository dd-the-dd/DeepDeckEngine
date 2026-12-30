//! Port of `resources.py`: what a side can still do with its cards and its mana, read from the net's own tokens and moves.

use crate::deck::deck_lines::card_of_kind;
use crate::search::step::bits;
use deepdeck_net::pynum::{first_max, first_min, pymax, pymin};
use deepdeck_net::zones::{IN_PLAY_ZONES, STEPS, phase_place};
use deepdeck_net::{Expr, Family, Guard, Live, Map, Marking, Set, Sym, Transition, sym};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

/// The turns of a side read ahead, the one being played included.
pub const TURNS: i64 = 4;
/// The share of the win one card played is worth.
pub const CARD: f64 = 0.08;
/// What a card nothing pays for in time is worth, of one played at once, when only its last mana is missing.
pub const CLOSE: f64 = 0.25;
/// What one mana a turn is worth with nothing to spend it on yet, of a card.
pub const SOURCE: f64 = 0.05;
pub const LAND_SHARE: f64 = 0.4;
/// A deck of which no card is known.
pub const SPELL_COST: f64 = 2.5;
/// What casting any spell writes down, whatever the spell does (and the mana).
const BOOKED: [&str; 5] = ["mana", "storm", "gy", "exile", "trig"];
const MEMO: usize = 50_000;

/// A way a permanent makes mana.
#[derive(Clone, Debug)]
pub struct Source {
    pub move_: Arc<Transition>,
    pub made: f64,
    /// It is there again next turn; off: used up, or it does not untap.
    pub lasts: bool,
    /// What it makes besides, counted on the position.
    pub counted: Vec<(f64, Expr)>,
}

impl Source {
    pub fn at(&self, marking: &Marking) -> f64 {
        if self.counted.is_empty() {
            return self.made;
        }
        self.made
            + self
                .counted
                .iter()
                .fold(0.0, |sum, (sign, w)| sum + sign * w.value(marking))
    }
}

/// A way to cast a card from the hand: its mana, and everything else its move asks for.
#[derive(Clone, Debug)]
pub struct Way {
    pub mana: f64,
    pub generic: Option<Expr>,
    /// The other cards of the hand it takes.
    pub others: i64,
    /// What must be there: places it reads, or takes from the battlefield.
    pub asks: Vec<(Sym, f64)>,
    pub guards: Vec<Guard>,
    /// The cards it may take (none: any).
    pub pitched: Set<Sym>,
}

impl Way {
    pub fn plain(&self) -> bool {
        self.others == 0 && self.asks.is_empty() && self.guards.is_empty()
    }
    pub fn price(&self, marking: &Marking) -> f64 {
        self.mana + self.generic.map_or(0.0, |generic| generic.value(marking))
    }
    /// All that tells it from the others but the cards it takes.
    fn same(&self, other: &Way) -> bool {
        self.mana == other.mana
            && self.generic == other.generic
            && self.others == other.others
            && self.asks == other.asks
            && self.guards == other.guards
    }
}

/// Cards of one kind a side may still play, as the turns read go by.
#[derive(Clone, Debug)]
struct Held {
    copies: f64,
    cost: f64,
    /// The mana it makes each turn once in play.
    each: f64,
    /// The mana it makes once.
    once: f64,
    /// The other cards of the hand it takes.
    others: f64,
    /// The last turn it may be played.
    until: i64,
    /// 0: it does nothing but make mana that is used up.
    counts: f64,
}

impl Held {
    fn new(copies: f64, cost: f64, until: i64) -> Self {
        Self {
            copies,
            cost,
            each: 0.0,
            once: 0.0,
            others: 0.0,
            until,
            counts: 1.0,
        }
    }
}

/// A spell in hand that only makes mana, there until the end of the phase it is cast in.
#[derive(Clone, Debug)]
struct Burst {
    copies: f64,
    cost: f64,
    made: f64,
}

/// (the share of lands, that of the cards worth playing, their mean cost)
type ToCome = (f64, f64, f64);
/// All that `flow` reads, numbers by their bits; a pair of a list is told apart by the list's number.
type Key = (Sym, [bool; 2], Vec<u64>, Vec<(u8, Sym, u64)>, Vec<Sym>);

/// One side of the net.
#[derive(Default)]
struct Side {
    sources: Map<Sym, Vec<Source>>,
    costs: Map<Sym, Vec<Way>>,
    /// The spells that do nothing but make mana, and each way they make it.
    bursts: Map<Sym, Vec<Source>>,
    lands: Set<Sym>,
    /// What each land comes into play with (a Saga's first lore counter).
    enters: Map<Sym, Vec<(Sym, f64)>>,
    /// The permanents that leave play to put a land of the library there, and the lands they can take.
    finds: Map<Sym, Set<Sym>>,
    /// The permanents that only make mana, and leave play as they do.
    used_up: Set<Sym>,
    /// The places that say its unspent mana is not lost.
    keeps: Vec<Sym>,
    means: ToCome,
    /// The permanents a source counts or asks for: one more may raise what the others make.
    raises: Set<Sym>,
}

/// The mana, cards and development of both sides of one net.
pub struct Resources {
    net: Rc<Live>,
    sides: Map<Sym, Side>,
    /// The places a cost or a source reads.
    read: Vec<Sym>,
    memo: RefCell<FxHashMap<Key, f64>>,
}

/// `w.constant() or default`
fn fixed(w: &Expr, default: f64) -> f64 {
    w.constant().filter(|n| *n != 0.0).unwrap_or(default)
}

/// Whether the cost of a move taps one permanent of this name, ready or arrived this turn.
fn tapped_once(t: &Transition, name: &str) -> bool {
    let tapped = t.told("tapped");
    tapped.is_list()
        && tapped
            .items()
            .iter()
            .filter(|n| n.sym().is_some_and(|n| n == *name))
            .count()
            == 1
}

/// The places of a weight's terms.
fn terms(w: Expr) -> impl Iterator<Item = Sym> {
    w.as_lin()
        .map_or(&[][..], |lin| &lin.terms[..])
        .iter()
        .map(|t| t.place)
}

fn asked(place: &str) -> bool {
    !place.starts_with("phase:") && !place.starts_with("window:")
}

/// The guards that are not about the order of the moves.
fn conditions(t: &Transition) -> impl Iterator<Item = &Guard> {
    t.guards.iter().filter(|g| g.family != Family::Order)
}

fn put(marking: &mut Marking, place: Sym, n: f64) {
    marking.set(place, marking.at(place) + n);
}

impl Resources {
    pub fn new(net: Rc<Live>) -> Self {
        let mut sides: Map<Sym, Side> = net.players.iter().map(|q| (*q, Side::default())).collect();
        let untapped: Set<Sym> = net
            .transitions
            .values()
            .filter(|t| t.is("pass"))
            .flat_map(|t| t.transfers.clone())
            .filter(|(a, b)| a.starts_with("tapped:") && b.starts_with("bf:"))
            .map(|(a, _)| a)
            .collect();
        for t in net.transitions.values() {
            let Some(q) = t.side else { continue };
            let Some(side) = sides.get_mut(&q) else {
                continue;
            };
            match t.kind.as_str() {
                "mana" => side.source(q, t, &untapped),
                "activate" => side.finder(q, t),
                "cast" | "land" => {
                    let hand = format!("hand:{q}:");
                    let card = t
                        .inputs
                        .iter()
                        .filter(|(_, w)| w.constant() == Some(1.0))
                        .find_map(|(p, _)| p.as_str().strip_prefix(hand.as_str()));
                    let Some(card) = card.map(Sym::from) else {
                        continue;
                    };
                    if t.is("land") {
                        side.lands.insert(card);
                        let (bf, tapped) = (format!("bf:{q}"), format!("tapped:{q}"));
                        side.enters.entry(card).or_insert_with(|| {
                            t.outputs
                                .iter()
                                .filter(|(p, _)| {
                                    !p.starts_with(&bf)
                                        && !p.starts_with(&tapped)
                                        && !p.starts_with("trig:")
                                })
                                .filter_map(|(p, w)| {
                                    Some((*p, w.constant().filter(|n| *n != 0.0)?))
                                })
                                .collect()
                        });
                        continue;
                    }
                    side.way(q, card, t);
                    side.burst(q, card, t);
                }
                _ => {}
            }
        }
        for (q, side) in &mut sides {
            side.bursts.retain(|_, ways| {
                ways.iter()
                    .all(|way| way.made != 0.0 || !way.counted.is_empty())
            });
            side.used_up = side.spent_for_mana(*q, &net);
            side.keeps = net.places_from(&format!("keep:{q}:"));
            side.means = side.mean();
            let (bf, tapped) = (format!("bf:{q}:"), format!("tapped:{q}:"));
            side.raises = side
                .sources
                .values()
                .flatten()
                .flat_map(|s| {
                    let counted = s.counted.iter().flat_map(|(_, w)| terms(*w));
                    counted
                        .chain(
                            s.move_
                                .guards
                                .iter()
                                .flat_map(|g| std::iter::once(g.place).chain(terms(g.rhs))),
                        )
                        .collect::<Vec<Sym>>()
                })
                .filter_map(|p| {
                    p.as_str()
                        .strip_prefix(&bf)
                        .or(p.as_str().strip_prefix(&tapped))
                        .map(Sym::from)
                })
                .collect();
        }
        let mut read: Set<Sym> = Set::default();
        for side in sides.values() {
            for way in side.costs.values().flatten() {
                read.extend(
                    way.generic
                        .into_iter()
                        .chain(way.guards.iter().map(|g| g.rhs))
                        .flat_map(terms),
                );
                read.extend(way.asks.iter().map(|(p, _)| *p));
                read.extend(way.guards.iter().map(|g| g.place));
            }
            for s in side.bursts.values().flatten() {
                read.extend(s.counted.iter().flat_map(|(_, w)| terms(*w)));
                read.extend(conditions(&s.move_).map(|g| g.place));
            }
            for s in side.sources.values().flatten() {
                read.extend(s.counted.iter().flat_map(|(_, w)| terms(*w)));
                read.extend(
                    conditions(&s.move_).flat_map(|g| std::iter::once(g.place).chain(terms(g.rhs))),
                );
            }
        }
        read.sort_unstable();
        Self {
            net,
            sides,
            read: read.into_iter().collect(),
            memo: RefCell::default(),
        }
    }

    /// The cards `q` has played, or will within the turns read, each by the time it counts.
    pub fn cards(&self, marking: &Marking, q: Sym) -> f64 {
        let side = &self.sides[&q];
        let mut at = Position::default();
        let mut library: Map<Sym, f64> = Map::default();
        let mut exiled: Map<Sym, f64> = Map::default();
        for (place, n) in marking.iter() {
            let Some((zone, rest)) = place.as_str().split_once(':').filter(|_| n > 0.0) else {
                continue;
            };
            if !matches!(zone, "lib" | "hand" | "playable" | "command")
                && !IN_PLAY_ZONES.contains(&zone)
            {
                continue;
            }
            let Some(name) = rest
                .split_once(':')
                .filter(|(of, name)| q == **of && !name.is_empty())
            else {
                continue;
            };
            let name = Sym::from(name.1);
            match zone {
                "lib" => {
                    library.insert(name, n);
                }
                "hand" => *at.hand.entry(name).or_insert(0.0) += n,
                "playable" => {
                    exiled.insert(name, n);
                }
                "command" => {
                    // (what its earlier casts from there add to its cost)
                    let casts = marking.at(sym!("commandCasts:{q}:{name}"));
                    at.command.push((name, n, 2.0 * casts));
                }
                _ => {
                    *at.play.entry(name).or_insert(0.0) += n;
                    if zone == "bf" || zone == "new" && side.lands.contains(&name) {
                        *at.ready.entry(name).or_insert(0.0) += n;
                    }
                }
            }
        }
        at.command.sort_by_key(|(card, ..)| *card);
        // (a card about to be drawn is one)
        at.total = marking.at(sym!("hand:{q}")) + marking.at(sym!("drawReq:{q}"));
        let step = STEPS
            .iter()
            .find(|s| marking.at(phase_place(&q, s)) >= 1.0)
            .copied();
        at.mine = step.is_some_and(|s| !matches!(s, "end" | "cleanup"));
        at.keeps = side.keeps.iter().any(|p| marking.at(*p) >= 1.0);
        // what floats is gone with its step: only a main phase plays cards with it, unless the net keeps it
        let main = matches!(step, Some("main1" | "main2"));
        at.pool = if main || at.keeps {
            marking.at(sym!("mana:{q}"))
        } else {
            0.0
        };
        at.drops = if at.mine {
            marking.at(sym!("landDrops:{q}"))
        } else {
            0.0
        };
        at.to_come = side.to_come(&library);
        // the cards that may be played from exile, by name ("": not known yet): how many, of which one more turn
        for (name, n) in exiled {
            at.brief.insert(
                name,
                (n, pymin(n, marking.at(sym!("playableNext:{q}:{name}")))),
            );
        }
        let [now, next] = ["now", "next"].map(|when| marking.at(sym!("exileReq:{q}:top:{when}")));
        let unnamed = marking.at(sym!("playable:{q}")) + (now + next);
        if unnamed > 0.0 {
            at.brief.insert(
                "".into(),
                (unnamed, marking.at(sym!("playableNext:{q}")) + next),
            );
        }
        // a permanent may let more lands be played each turn, and lands be played from the graveyard
        at.more = marking.at(sym!("extraLand:{q}"));
        if marking.at(sym!("perm:{q}:landsFromGraveyard")) >= 1.0 {
            at.buried = side
                .lands
                .iter()
                .map(|card| (*card, marking.at(sym!("gy:{q}:{card}"))))
                .filter(|(_, n)| *n >= 1.0)
                .collect();
            at.buried.sort_by_key(|(card, _)| *card);
        }
        let key = self.key(marking, q, side, &at, &library);
        if let Some(known) = self.memo.borrow().get(&key) {
            return *known;
        }
        let found = self.flow(marking, q, side, &at);
        let mut memo = self.memo.borrow_mut();
        if memo.len() >= MEMO {
            memo.clear();
        }
        memo.insert(key, found);
        found
    }

    /// `TreeAgent::turned`
    pub fn turned(&self) {
        crate::later::drops(self.memo.take());
    }

    /// What `flow` reads, as Python writes it: with the turn not `q`'s, what is ready is left out though it is read.
    fn key(
        &self,
        marking: &Marking,
        q: Sym,
        side: &Side,
        at: &Position,
        library: &Map<Sym, f64>,
    ) -> Key {
        let (lands, spells, mean) = at.to_come;
        let mut numbers: Vec<u64> = [
            at.more,
            at.pool,
            at.drops,
            at.total,
            lands,
            spells,
            mean,
            marking.at(sym!("lands:{q}")),
        ]
        .map(bits)
        .to_vec();
        numbers.extend(self.read.iter().map(|p| bits(marking.at(*p))));
        let mut pairs: Vec<(u8, Sym, u64)> = Vec::new();
        let mut list = |rank: u8, items: &mut dyn Iterator<Item = (Sym, f64)>| {
            pairs.extend(items.map(|(name, n)| (rank, name, bits(n))));
        };
        list(0, &mut at.buried.iter().copied());
        list(1, &mut at.play.iter().map(|(c, n)| (*c, *n)));
        if at.mine {
            list(2, &mut at.ready.iter().map(|(c, n)| (*c, *n)));
        }
        list(3, &mut at.hand.iter().map(|(c, n)| (*c, *n)));
        list(4, &mut at.brief.iter().map(|(c, (n, _))| (*c, *n)));
        list(
            5,
            &mut at.brief.iter().map(|(c, (_, longer))| (*c, *longer)),
        );
        list(6, &mut at.command.iter().map(|(c, n, _)| (*c, *n)));
        list(7, &mut at.command.iter().map(|(c, _, tax)| (*c, *tax)));
        pairs.sort_unstable();
        let mut found: Vec<Sym> = at
            .play
            .keys()
            .chain(at.hand.keys())
            .chain(at.buried.iter().map(|(card, _)| card))
            .filter_map(|kind| side.finds.get(kind))
            .flatten()
            .copied()
            .filter(|c| library.contains_key(c))
            .collect();
        found.sort_unstable();
        found.dedup();
        (q, [at.mine, at.keeps], numbers, pairs, found)
    }

    fn flow(&self, marking: &Marking, q: Sym, side: &Side, at: &Position) -> f64 {
        let Position {
            play,
            ready,
            hand,
            mine,
            keeps,
            ..
        } = at;
        let (mine, keeps) = (*mine, *keeps);
        let (share, spells, mean) = at.to_come;
        let on = |card: Sym| sym!("bf:{q}:{card}");
        // the board once untapped: a source's condition ("if you control ...") is read there
        let (tapped, new) = (format!("tapped:{q}:"), format!("new:{q}:"));
        let mut board = marking.clone();
        board
            .0
            .retain(|p, _| !p.starts_with(&tapped) && !p.starts_with(&new));
        let mut permanents = 0.0;
        for (kind, n) in play {
            board.set(on(*kind), *n);
            let card = card_of_kind(&self.net, q, *kind);
            let token = self
                .net
                .kinds
                .get(&(q, *kind))
                .is_some_and(|info| info.token);
            if !side.lands.contains(&card)
                && !token
                && side.costs.contains_key(&card)
                && !side.used_up.contains(kind)
            {
                permanents += n;
            }
        }
        let makes = |kind: Sym, board: &Marking, lasting: bool| side.made(q, kind, board, lasting);
        let every = |kinds: &Map<Sym, f64>| {
            kinds
                .iter()
                .fold(0.0, |sum, (kind, n)| sum + n * makes(*kind, &board, true))
        };
        let mut lasting = every(play);
        let mut stock = ready
            .iter()
            .filter(|(kind, _)| makes(**kind, &board, true) == 0.0)
            .fold(0.0, |sum, (kind, n)| sum + n * makes(*kind, &board, false));
        let mut now = at.pool + if mine || !keeps { every(ready) } else { 0.0 };
        if side.lands.is_empty() {
            lasting = pymax(lasting, marking.at(sym!("lands:{q}"))); // (a side whose cards are not known)
            now = if mine { pymax(now, lasting) } else { now };
        }
        let mut lands: Vec<(f64, i64)> = Vec::new(); // (what it adds each turn, the last turn it may be played)
        let mut held: Vec<Held> = Vec::new();
        let mut bursts: Vec<Burst> = Vec::new();
        // (a land in hand is played before it is returned to pay for a spell)
        let mut landed = board.clone();
        for (card, n) in hand.iter().filter(|(card, _)| side.lands.contains(*card)) {
            landed.set(on(*card), board.at(on(*card)) + n);
        }
        // (the board with the land there, and what it comes into play with)
        let with_it = |card: Sym| {
            let mut out = board.clone();
            put(&mut out, on(card), 1.0);
            side.enters
                .get(&card)
                .into_iter()
                .flatten()
                .for_each(|(place, k)| put(&mut out, *place, *k));
            out
        };
        let mine_now = i64::from(!mine);
        let mut cards: Vec<(Sym, f64, i64)> =
            hand.iter().map(|(card, n)| (*card, *n, TURNS)).collect();
        cards.sort_by_key(|c| c.0);
        let mut brief: Vec<(Sym, (f64, f64))> =
            at.brief.iter().map(|(card, n)| (*card, *n)).collect();
        brief.sort_by_key(|c| c.0);
        for (card, (n, longer)) in brief {
            // (what could only be played this turn is lost once it is over)
            cards.extend(
                [(card, longer, 1), (card, n - longer, 0)]
                    .into_iter()
                    .filter(|(_, k, last)| *k > 0.0 && *last >= mine_now),
            );
        }
        for (card, n, until) in cards {
            let times = (n as i64).max(0) as usize;
            if card.is_empty() {
                let mut lands_left = n * share;
                if n * spells > 0.0 {
                    held.push(Held::new(n * spells, mean, until));
                }
                while lands_left > 0.0 {
                    lands.push((pymin(1.0, lands_left), until));
                    lands_left -= 1.0;
                }
            } else if side.lands.contains(&card) {
                let with_it = with_it(card);
                let mut made = makes(card, &with_it, true);
                if side.raises.contains(&card) {
                    // (a Locus more, the last Urza land: the others make more too)
                    made += play.iter().fold(0.0, |sum, (kind, k)| {
                        sum + k * (makes(*kind, &with_it, true) - makes(*kind, &board, true))
                    });
                }
                lands.extend(std::iter::repeat_n((made, until), times));
            } else if side.costs.contains_key(&card) {
                let (mana, taken) = side.cost(card, &landed, hand);
                if let Some(ways) = side.bursts.get(&card).filter(|_| until == TURNS) {
                    let open = ways
                        .iter()
                        .filter(|s| conditions(&s.move_).all(|g| g.holds(marking)));
                    let made = open.map(|s| s.at(marking)).reduce(pymax).unwrap_or(0.0);
                    bursts.extend(std::iter::repeat_n(
                        Burst {
                            copies: 1.0,
                            cost: mana,
                            made,
                        },
                        times,
                    ));
                    continue;
                }
                let spell = Held {
                    each: makes(card, &board, true),
                    once: makes(card, &board, false),
                    others: taken as f64,
                    counts: if side.only_mana(card) { 0.0 } else { 1.0 },
                    ..Held::new(1.0, mana, until)
                };
                held.extend(std::iter::repeat_n(spell, times));
            }
        }
        for (card, n, tax) in &at.command {
            if !side.costs.contains_key(card) {
                continue;
            }
            let (mana, taken) = side.cost(*card, &landed, hand);
            let spell = Held {
                each: makes(*card, &board, true),
                once: makes(*card, &board, false),
                others: taken as f64,
                ..Held::new(1.0, mana + tax, TURNS)
            };
            held.extend(std::iter::repeat_n(spell, *n as usize));
        }
        for (card, n) in &at.buried {
            lands.extend(std::iter::repeat_n(
                (makes(*card, &with_it(*card), true), TURNS),
                *n as usize,
            ));
        }
        let hidden = pymax(0.0, at.total - hand.values().fold(0.0, |sum, n| sum + n));
        let mut maybe = hidden * share;
        if hidden != 0.0 {
            held.push(Held::new(hidden * spells, mean, TURNS));
        }
        let mut worth = permanents;
        for turn in mine_now..TURNS {
            let left = pymax(0.0, (TURNS - turn) as f64 - 0.5) / TURNS as f64; // (still in hand: never as good as played)
            if turn > 0 {
                // the turn's own draw; what floated is gone, unless the net keeps it
                held.push(Held::new(spells, mean, TURNS));
                maybe += share;
                now = lasting + if keeps { now } else { 0.0 };
            }
            for _ in 0..(if turn > 0 { 1.0 + at.more } else { at.drops }) as i64 {
                let best = first_max((0..lands.len()).filter(|i| lands[*i].1 >= turn), |i| {
                    (lands[*i].0, -lands[*i].1)
                });
                let mut made = best.map_or(0.0, |i| lands.remove(i).0);
                if made == 0.0 && maybe > 0.0 {
                    made = pymin(1.0, maybe);
                    maybe -= made;
                }
                lasting += made;
                now += made;
            }
            // what makes mana first, then the most cards it can pay (the ones held before the ones that may come)
            let mut order: Vec<usize> = (0..held.len()).collect();
            let rank = |c: &Held| {
                (
                    f64::from(u8::from(c.each == 0.0 && c.once == 0.0)),
                    c.others,
                    c.cost,
                    -c.copies,
                )
            };
            order.sort_by(|a, b| {
                rank(&held[*a])
                    .partial_cmp(&rank(&held[*b]))
                    .unwrap_or(Ordering::Equal)
            });
            for i in order {
                let spell = held[i].clone();
                if spell.copies <= 0.0 || spell.until < turn {
                    continue;
                }
                let Some(short) = bursts_for(&bursts, now + stock, spell.cost) else {
                    continue;
                };
                if spell.others != 0.0 && !taken(&mut held, i) {
                    continue;
                }
                let cast = if !short.is_empty() {
                    short.iter().fold(pymin(spell.copies, 1.0), |least, b| {
                        pymin(least, bursts[*b].copies)
                    })
                } else if spell.cost <= 0.0 {
                    spell.copies
                } else {
                    pymin(spell.copies, (now + stock) / spell.cost)
                };
                short.iter().for_each(|b| bursts[*b].copies -= cast); // (as often as the card is there)
                now += cast
                    * (short
                        .iter()
                        .fold(0.0, |sum, b| sum + (bursts[*b].made - bursts[*b].cost))
                        - spell.cost);
                if now < 0.0 {
                    stock = pymax(0.0, stock + now);
                    now = 0.0;
                }
                now += cast * spell.each;
                lasting += cast * spell.each;
                stock += cast * spell.once;
                held[i].copies -= cast;
                worth += cast * left * spell.counts;
            }
            for spell in held
                .iter()
                .filter(|s| s.copies > 0.0 && s.cost > 0.0 && s.until > turn)
            {
                worth += spell.counts * spell.copies * CLOSE / TURNS as f64
                    * pymin(1.0, (lasting + stock) / spell.cost);
            }
            worth += SOURCE / TURNS as f64 * lasting;
        }
        worth
    }
}

/// What `Resources::cards` reads of a position.
#[derive(Default)]
struct Position {
    play: Map<Sym, f64>,
    ready: Map<Sym, f64>,
    hand: Map<Sym, f64>,
    total: f64,
    mine: bool,
    pool: f64,
    drops: f64,
    keeps: bool,
    to_come: ToCome,
    brief: Map<Sym, (f64, f64)>,
    more: f64,
    buried: Vec<(Sym, f64)>,
    /// The commanders in the command zone: how many, and what each costs more there.
    command: Vec<(Sym, f64, f64)>,
}

/// Takes the cards the spell exiles, the ones that cost the most first; false when there are not enough.
fn taken(held: &mut [Held], spell: usize) -> bool {
    let mut rest: Vec<usize> = (0..held.len())
        .filter(|i| *i != spell && held[*i].copies > 0.0)
        .collect();
    rest.sort_by(|a, b| {
        (-held[*a].cost)
            .partial_cmp(&-held[*b].cost)
            .unwrap_or(Ordering::Equal)
    });
    let mut left = held[spell].others;
    if rest.iter().fold(0.0, |sum, i| sum + held[*i].copies) < left {
        return false;
    }
    for i in rest {
        let gone = pymin(left, held[i].copies);
        held[i].copies -= gone;
        left -= gone;
    }
    true
}

/// The spells that make the mana `cost` lacks, paid from `mana` one after the other: as few as may be, the one that makes the
/// least first when it is enough. None: they do not make it.
fn bursts_for(bursts: &[Burst], mut mana: f64, cost: f64) -> Option<Vec<usize>> {
    let mut used: Vec<usize> = Vec::new();
    let gain = |i: &usize| bursts[*i].made - bursts[*i].cost;
    while mana < cost {
        let open: Vec<usize> = (0..bursts.len())
            .filter(|i| {
                let b = &bursts[*i];
                b.copies > 0.0 && b.made > b.cost && b.cost <= mana && !used.contains(i)
            })
            .collect();
        let enough = open
            .iter()
            .copied()
            .filter(|i| mana + bursts[*i].made - bursts[*i].cost >= cost);
        let best = first_min(enough, gain).or_else(|| first_max(open.iter().copied(), gain))?;
        used.push(best);
        mana += gain(&best);
    }
    Some(used)
}

impl Side {
    /// One more way to cast `card`; those that differ only by the card they take are one.
    fn way(&mut self, q: Sym, card: Sym, t: &Arc<Transition>) {
        let (hand, any) = (format!("hand:{q}:"), sym!("hand:{q}"));
        let (bf, tapped) = (format!("bf:{q}:"), format!("tapped:{q}:"));
        let pool = sym!("mana:{q}");
        let mut taken: Vec<Sym> = t
            .inputs
            .iter()
            .filter_map(|(p, w)| {
                Some((
                    p.as_str().strip_prefix(hand.as_str())?,
                    w.constant().unwrap_or(0.0) as i64,
                ))
            })
            .flat_map(|(name, n)| std::iter::repeat_n(Sym::from(name), n.max(0) as usize))
            .collect();
        if let Some(i) = taken.iter().position(|c| *c == card) {
            taken.remove(i);
        }
        let constants = |place: Sym| {
            t.inputs
                .iter()
                .filter(move |(p, _)| *p == place)
                .fold(0.0, |sum, (_, w)| sum + w.constant().unwrap_or(0.0))
        };
        let returned = t.told("returns").truthy();
        let mut asks: Vec<(Sym, f64)> = t
            .reads
            .iter()
            .filter(|(p, _)| asked(p))
            .chain(
                t.inputs
                    .iter()
                    .filter(|(p, _)| returned && (p.starts_with(&bf) || p.starts_with(&tapped))),
            )
            .map(|(p, w)| (*p, fixed(w, 1.0)))
            .collect();
        asks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        asks.dedup();
        let way = Way {
            mana: constants(pool),
            generic: t.generic.map(|(_, w)| w),
            others: (taken.len() as i64).max(constants(any) as i64 - 1),
            asks,
            guards: conditions(t)
                .filter(|g| !g.place.starts_with("lifeLost:"))
                .copied()
                .collect(),
            pitched: taken.into_iter().collect(),
        };
        let known = self.costs.entry(card).or_default();
        match known.iter_mut().find(|w| w.same(&way)) {
            Some(same) => same.pitched.extend(way.pitched),
            None => known.push(way),
        }
    }

    /// One more way to cast `card`, and the mana it makes; none when it does anything else.
    fn burst(&mut self, q: Sym, card: Sym, t: &Arc<Transition>) {
        let pool = sym!("mana:{q}");
        let made: Vec<Expr> = t
            .outputs
            .iter()
            .filter(|(p, _)| *p == pool)
            .map(|(_, w)| *w)
            .collect();
        let booked = |p: Sym| BOOKED.contains(&p.as_str().split(':').next().unwrap_or(""));
        let only = !made.is_empty() && t.outputs.iter().all(|(p, _)| booked(*p));
        let made = if only { made } else { vec![] };
        self.bursts.entry(card).or_default().push(Source {
            move_: t.clone(),
            made: made
                .iter()
                .fold(0.0, |sum, w| sum + w.constant().unwrap_or(0.0)),
            lasts: false,
            counted: made
                .iter()
                .filter(|w| w.constant().is_none())
                .map(|w| (1.0, *w))
                .collect(),
        });
    }

    fn spent_for_mana(&self, q: Sym, net: &Live) -> Set<Sym> {
        let prefix = format!("bf:{q}:");
        let mut once: Set<Sym> = self
            .sources
            .iter()
            .filter(|(k, sources)| {
                !sources.iter().any(|s| s.lasts) && !net.kinds.contains_key(&(q, **k))
            })
            .map(|(k, _)| *k)
            .collect();
        if once.is_empty() {
            return once;
        }
        for t in net.transitions.values().filter(|t| t.side == Some(q)) {
            for (p, _) in t.inputs.iter().chain(&t.reads) {
                let Some(kind) = p
                    .as_str()
                    .strip_prefix(prefix.as_str())
                    .map(Sym::from)
                    .filter(|k| once.contains(k))
                else {
                    continue;
                };
                let tapped = sym!("tapped:{q}:{kind}");
                if !t.is("mana") || t.outputs.iter().any(|(out, _)| *out == tapped) {
                    once.swap_remove(&kind);
                }
            }
        }
        once
    }

    /// A move that uses up a permanent and puts a card of the library in play: the permanent is worth the mana of what it
    /// finds, so a land that makes none itself is as good a land for the turn as another.
    fn finder(&mut self, q: Sym, t: &Transition) {
        let (bf, tapped, library) = (
            format!("bf:{q}:"),
            format!("tapped:{q}:"),
            format!("lib:{q}:"),
        );
        let took: Vec<&'static str> = t
            .inputs
            .iter()
            .filter(|(_, w)| w.constant().unwrap_or(0.0) >= 1.0)
            .map(|(p, _)| p.as_str())
            .collect();
        let came: Set<&str> = t
            .outputs
            .iter()
            .filter_map(|(p, _)| {
                p.as_str()
                    .strip_prefix(&bf)
                    .or(p.as_str().strip_prefix(&tapped))
            })
            .collect();
        let found: Vec<Sym> = took
            .iter()
            .filter_map(|p| p.strip_prefix(&library))
            .filter(|c| came.contains(c))
            .map(Sym::from)
            .collect();
        if found.is_empty()
            || took
                .iter()
                .any(|p| p.strip_prefix("mana:").is_some_and(|of| q == *of))
        {
            return;
        }
        for kind in took
            .iter()
            .filter_map(|p| p.strip_prefix(&bf))
            .filter(|kind| !came.contains(kind))
        {
            self.finds
                .entry(kind.into())
                .or_default()
                .extend(found.iter().copied());
        }
    }

    fn source(&mut self, q: Sym, t: &Arc<Transition>, untapped: &Set<Sym>) {
        let pool = sym!("mana:{q}");
        let arcs = |arcs: &[(Sym, Expr)]| {
            arcs.iter()
                .filter(|(p, _)| *p == pool)
                .map(|(_, w)| *w)
                .collect::<Vec<Expr>>()
        };
        let (out, into) = (arcs(&t.outputs), arcs(&t.inputs));
        let sum = |arcs: &[Expr]| {
            arcs.iter()
                .fold(0.0, |sum, w| sum + w.constant().unwrap_or(0.0))
        };
        let made =
            sum(&out) - sum(&into) - t.generic.and_then(|(_, w)| w.constant()).unwrap_or(0.0);
        let counted: Vec<(f64, Expr)> = out
            .iter()
            .map(|w| (1.0, *w))
            .chain(into.iter().map(|w| (-1.0, *w)))
            .filter(|(_, w)| w.constant().is_none())
            .collect();
        let prefix = format!("bf:{q}:");
        let kind = t
            .inputs
            .iter()
            .filter_map(|(p, w)| Some((p.as_str().strip_prefix(&prefix)?, w)))
            .find(|(kind, w)| w.constant() == Some(1.0) || tapped_once(t, kind))
            .map(|(kind, _)| kind);
        let Some(kind) = kind
            .map(Sym::from)
            .filter(|_| made > 0.0 || !counted.is_empty())
        else {
            return;
        };
        let tapped = sym!("tapped:{q}:{kind}");
        let lasts = untapped.contains(&tapped) && t.outputs.iter().any(|(p, _)| *p == tapped);
        let known = self.sources.entry(kind).or_default();
        if !known.iter().any(|s| {
            s.made == made && s.counted == counted && s.lasts == lasts && s.move_.guards == t.guards
        }) {
            known.push(Source {
                move_: t.clone(),
                made,
                lasts,
                counted,
            });
        }
    }

    /// What it will draw, by its cards, each name once: the rest only makes mana.
    fn mean(&self) -> ToCome {
        let known: Vec<Sym> = self
            .costs
            .keys()
            .copied()
            .filter(|card| !self.lands.contains(card))
            .collect();
        let spells: Vec<f64> = known
            .iter()
            .filter(|card| !self.only_mana(**card))
            .map(|card| self.printed(*card))
            .collect();
        if spells.is_empty() {
            return (LAND_SHARE, 1.0 - LAND_SHARE, SPELL_COST);
        }
        let lands = self.lands.len() as f64;
        let share = if lands == 0.0 {
            LAND_SHARE
        } else {
            pymin(0.6, pymax(0.2, lands / (lands + known.len() as f64)))
        };
        let paid = spells.iter().fold(0.0, |sum, n| sum + n);
        (
            share,
            (1.0 - share) * spells.len() as f64 / known.len() as f64,
            paid / spells.len() as f64,
        )
    }

    fn only_mana(&self, card: Sym) -> bool {
        self.bursts.contains_key(&card) || self.used_up.contains(&card)
    }

    /// (the mana a card asks for at a position, its taxes and reductions included; the other cards of the hand it takes), for
    /// the cheapest way that has all it needs.
    fn cost(&self, card: Sym, marking: &Marking, hand: &Map<Sym, f64>) -> (f64, i64) {
        let ways = self.costs.get(&card).map_or(&[][..], |ways| ways);
        let open = ways
            .iter()
            .filter(|way| {
                way.asks.iter().all(|(p, n)| !(marking.at(*p) < *n))
                    && way.guards.iter().all(|g| g.holds(marking))
                    && (way.others == 0
                        || way.pitched.is_empty()
                        || way.pitched.iter().fold(0.0, |sum, c| {
                            sum + (hand.get(c).copied().unwrap_or(0.0)
                                - f64::from(u8::from(*c == card)))
                        }) >= way.others as f64)
            })
            .map(|way| (way.price(marking), way.others));
        first_min(open, |way| *way).unwrap_or_else(|| {
            (
                if ways.is_empty() {
                    self.means.2
                } else {
                    self.printed(card)
                },
                0,
            )
        })
    }

    /// The most mana one permanent of `kind` makes at once, its conditions read at `marking`; for one that leaves play to find
    /// a land, what the best land still in the library makes (any it names, with a library not known).
    fn made(&self, q: Sym, kind: Sym, marking: &Marking, lasting: bool) -> f64 {
        let own = self
            .sources
            .get(&kind)
            .into_iter()
            .flatten()
            .filter(|s| {
                s.lasts == lasting
                    && conditions(&s.move_).all(|g| g.holds(marking))
                    && s.move_
                        .reads
                        .iter()
                        .filter(|(p, _)| asked(p))
                        .all(|(p, w)| marking.at(*p) >= w.value(marking))
            })
            .map(|s| s.at(marking))
            .reduce(pymax)
            .unwrap_or(0.0);
        let Some(finds) = self.finds.get(&kind).filter(|_| lasting) else {
            return own;
        };
        let here: Vec<Sym> = finds
            .iter()
            .copied()
            .filter(|c| marking.at(sym!("lib:{q}:{c}")) >= 1.0)
            .collect();
        let library = format!("lib:{q}:");
        if here.is_empty()
            && marking
                .iter()
                .any(|(p, n)| n > 0.0 && p.starts_with(&library))
        {
            return own;
        }
        let from = if here.is_empty() {
            finds.iter().copied().collect()
        } else {
            here
        };
        let best = from
            .into_iter()
            .filter(|c| !self.finds.contains_key(c))
            .fold(own, |best, c| pymax(best, self.made(q, c, marking, true)));
        pymax(best, 0.0)
    }

    /// The same as `mean` among the cards it will draw.
    fn to_come(&self, library: &Map<Sym, f64>) -> ToCome {
        if library.is_empty() {
            return self.means;
        }
        let (mut lands, mut spells, mut paid) = (0.0, 0.0, 0.0);
        for (card, n) in library {
            if self.lands.contains(card) {
                lands += n;
            } else if !self.only_mana(*card) {
                spells += n;
                paid += n * if self.costs.contains_key(card) {
                    self.printed(*card)
                } else {
                    self.means.2
                };
            }
        }
        let size = library.values().fold(0.0, |sum, n| sum + n);
        (
            lands / size,
            spells / size,
            if spells != 0.0 {
                paid / spells
            } else {
                self.means.2
            },
        )
    }

    /// The least mana a card costs with nothing else to pay, taxes and reductions left out.
    fn printed(&self, card: Sym) -> f64 {
        let (ways, nothing) = (&self.costs[&card], Marking::new());
        let price = |way: &Way| way.price(&nothing);
        let plain = ways.iter().filter(|w| w.plain()).map(price).reduce(pymin);
        plain
            .or_else(|| ways.iter().map(price).reduce(pymin))
            .unwrap_or(0.0)
    }
}
