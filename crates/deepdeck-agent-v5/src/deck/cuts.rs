//! What the cards of one side take away from the other: which card, how, when it can, and at what cost. Read from the moves of
//! the net and from what its permanents forbid there, never from a name. The two readings the net leaves to its caller, what a
//! counterspell may counter and what holds a creature back, are the race's own (`race::read`).
//!
//! Not read: a creature that only blocks, a permanent given a new name or type, what is taken from a library, a choice left to the
//! player who loses the card, the mana a sweep needs on an earlier turn, and what the net itself tells it has not read
//! (`Cuts::unread`).

use crate::deck::deck_lines::card_of_kind;
use crate::race::read::{done, leaves};
use crate::search::turn_tree::{Contresort, capacite, filtre, noeuds};
use deepdeck_net::kinds::Kind;
use deepdeck_net::zones::{IN_PLAY_ZONES, phase_place};
use deepdeck_net::{
    Expr, Family, Guard, Ir, Live, Map, Marking, Op, Set, Sym, Transition, ir, sym,
};
use std::sync::Arc;

/// How a card of the other side is taken away, or made worth less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum How {
    /// The spell, as it is cast, unless its player pays so much more.
    Counters { unless: Option<u8> },
    /// Its trigger or its ability, once it is on the stack.
    Silences,
    /// It leaves play, for this zone; `each`: with all those like it.
    Removes { to: Sym, each: bool },
    /// This much damage as things stand, and at the very most, on a creature of this toughness as it comes, and once grown.
    Burns {
        now: u8,
        most: u8,
        toughness: u8,
        grown: u8,
    },
    /// It leaves the hand.
    Discards,
    /// It leaves the graveyard.
    Digs,
    /// It never reaches the graveyard.
    Closes,
    /// This kind of move cannot be made with it; `offturn`: only while it is not its player's turn to play sorceries; `named`: when
    /// this is what was chosen for the permanent, one choice alone.
    Forbids {
        what: Sym,
        offturn: bool,
        named: Option<Sym>,
    },
    /// It costs so much more.
    Taxes(u8),
    /// It is tapped.
    Taps,
    /// Its attack does nothing, each turn.
    Holds,
    /// It costs its player so much each turn.
    Rents(u8),
    /// The damage it deals is given back, up to so much.
    Heals(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum When {
    /// It has to be there first.
    Before,
    /// At any time, in response as well.
    Response,
    /// Only once the other card is there, in its own turn.
    After,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Price {
    pub mana: u8,
    /// The cards of its player it uses up: 0 for a permanent that stays.
    pub cards: u8,
    pub life: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cut {
    pub by: Sym,
    pub takes: Sym,
    /// The permanent it takes is a token the card makes.
    pub token: Option<Sym>,
    pub how: How,
    pub when: When,
    pub price: Price,
}

/// What a card of the answering side is, as the race has read it.
pub struct Answer<'a> {
    pub name: Sym,
    pub rules: &'a Ir,
    /// It stays in play.
    pub stays: bool,
    pub counter: Option<&'a Contresort>,
    /// The cards of the other side it does nothing to, as the race has read it.
    pub misses: Vec<Sym>,
    /// By card of the other side: it holds that creature back, and what it makes it cost each turn.
    pub holds: Vec<Sym>,
    pub rent: u8,
}

/// What a card of the other side is.
pub struct Piece<'a> {
    pub name: Sym,
    pub rules: &'a Ir,
    /// Its toughness as it comes and once grown: a creature.
    pub toughness: Option<(f64, f64)>,
    /// It takes life by itself: a creature, a burn spell.
    pub hurts: bool,
}

pub struct Cuts {
    pub all: Vec<Cut>,
    /// By card, the parts of its rules the net has not read.
    pub unread: Map<Sym, Vec<Sym>>,
}

/// The moves that are the doing of a card; the others are combat, the steps and what follows by itself.
const WORKS: [&str; 7] = [
    "cast", "land", "activate", "attach", "trigger", "resolve", "exile",
];
/// What the net leaves to who reads the stack, and is read here.
const READ_HERE: [&str; 2] = ["edge:targets:stack", "target:ownSpell"];

fn small(n: f64) -> u8 {
    n.clamp(0.0, 200.0).round() as u8
}

/// The permanent of `side` a place says is in play.
pub(crate) fn there(net: &Live, side: Sym, place: Sym) -> Option<Sym> {
    if let Some((q, kind)) = net.pairs.get(&place) {
        return (*q == side).then_some(*kind);
    }
    let mut parts = place.as_str().splitn(3, ':');
    let (zone, q, kind) = (parts.next()?, parts.next()?, parts.next()?);
    (side == *q && IN_PLAY_ZONES.contains(&zone)).then(|| kind.into())
}
/// The card a place of this zone names.
fn card_in(place: Sym, zone: &str, side: Sym) -> Option<Sym> {
    let of = place
        .as_str()
        .strip_prefix(format!("{zone}:{side}:").as_str())?;
    Some(of.into())
}

struct Reading<'a> {
    net: &'a Live,
    q: Sym,
    o: Sym,
    answers: Map<Sym, Answer<'a>>,
    pieces: Map<Sym, Piece<'a>>,
    /// By token of the other side, the cards that make it.
    makers: Map<Sym, Set<Sym>>,
    /// The cards that can be used at any time.
    quick: Set<Sym>,
    /// By card, the cheapest way to play it from the hand.
    paid: Map<Sym, Price>,
    /// By what is announced, the price of the move that announced it and when it can be made.
    announced: Map<Sym, (Price, When)>,
    found: Map<(Sym, Sym, Option<Sym>, How), Cut>,
}

/// All that the `answers` of `q` take away from the `pieces` of `o`. `bare`: an empty table. `counters`: whether this answer
/// counters that spell.
pub fn read(
    net: &Live,
    [q, o]: [Sym; 2],
    answers: Vec<Answer>,
    pieces: Vec<Piece>,
    bare: &Marking,
    counters: &dyn Fn(&Answer, &Transition) -> bool,
) -> Cuts {
    let instant = sym!("window:instant:{q}");
    let mut makers: Map<Sym, Set<Sym>> = Map::default();
    let mut quick: Set<Sym> = Set::default();
    for t in net.transitions.values() {
        let Some(card) = t.card else { continue };
        if t.side == Some(q) && (t.is("cast") || t.is("activate")) {
            if t.reads.iter().any(|(p, _)| *p == instant) {
                quick.insert(card);
            }
        }
        if t.side == Some(o) && WORKS.contains(&t.kind.as_str()) {
            for kind in t.outputs.iter().filter_map(|(p, _)| there(net, o, *p)) {
                if t.inputs
                    .iter()
                    .any(|(p, _)| there(net, o, *p) == Some(kind))
                {
                    continue; // (moved, not made)
                }
                if card_of_kind(net, o, kind) != card {
                    makers.entry(kind).or_default().insert(card);
                }
            }
        }
    }
    let mut reading = Reading {
        net,
        q,
        o,
        answers: answers.into_iter().map(|a| (a.name, a)).collect(),
        pieces: pieces.into_iter().map(|p| (p.name, p)).collect(),
        makers,
        quick,
        paid: Map::default(),
        announced: Map::default(),
        found: Map::default(),
    };
    reading.prices(bare);
    reading.moves(bare);
    reading.stack(counters);
    reading.standing(bare);
    let unread = net
        .unread
        .iter()
        .filter(|(card, _)| reading.answers.contains_key(*card));
    let unread = unread.filter_map(|(card, parts)| {
        let parts = parts.iter().filter(|p| !p.contains('@'));
        let parts = parts.filter(|p| !READ_HERE.contains(&p.as_str()));
        let parts: Vec<Sym> = parts.copied().collect();
        (!parts.is_empty()).then_some((*card, parts))
    });
    Cuts {
        unread: unread.collect(),
        all: reading.kept(),
    }
}

impl Reading<'_> {
    /// (a permanent that is a token of itself leaves for nowhere, when the card is said to leave for somewhere)
    fn kept(&self) -> Vec<Cut> {
        let gone = |cut: &Cut| matches!(cut.how, How::Removes { to, .. } if to == "gone");
        let of = |cut: &Cut| (cut.by, cut.takes, cut.token);
        let all = self.found.values();
        let somewhere = all
            .clone()
            .filter(|c| matches!(c.how, How::Removes { .. }) && !gone(c));
        let somewhere: Set<(Sym, Sym, Option<Sym>)> = somewhere.map(of).collect();
        let kept = all.filter(|cut| !gone(cut) || !somewhere.contains(&of(cut)));
        kept.copied().collect()
    }
    /// Kept at its cheapest and its soonest.
    fn finds(&mut self, cut: Cut) {
        let known = self.found.entry((cut.by, cut.takes, cut.token, cut.how));
        let known = known.or_insert(cut);
        let order = |cut: &Cut| (cut.price.mana, cut.price.cards, cut.when);
        if order(&cut) < order(known) {
            *known = cut;
        }
    }
    /// The cards of the other side a permanent of this kind is: itself, or those that make this token.
    fn cards(&self, kind: Sym) -> Vec<(Sym, Option<Sym>)> {
        let card = card_of_kind(self.net, self.o, kind);
        if self.pieces.contains_key(&card) {
            return vec![(card, None)];
        }
        let plain: Sym = kind.as_str().split('+').next().unwrap_or("").into();
        let made = self.makers.get(&kind).or_else(|| self.makers.get(&plain));
        let made = made
            .into_iter()
            .flatten()
            .filter(|c| self.pieces.contains_key(*c));
        made.map(|c| (*c, Some(plain))).collect()
    }
    /// The card of a move: a card of the list, or one of which it is the other face.
    fn owner(&self, t: &Transition) -> Option<Sym> {
        let card = t.card?;
        if self.answers.contains_key(&card) {
            return Some(card);
        }
        let hand = format!("hand:{}:", self.q);
        let mut held = t
            .inputs
            .iter()
            .filter_map(|(p, _)| p.strip_prefix(hand.as_str()));
        let held = held.find_map(|c| self.answers.get_key_value(&Sym::from(c)).map(|(c, _)| *c));
        held.or_else(|| {
            let mut all = self.answers.keys();
            all.find(|name| name.as_str().split(" // ").any(|face| card == *face))
                .copied()
        })
    }
    /// What a move takes from its player: mana, cards of its hand, life.
    fn spends(&self, t: &Transition, bare: &Marking) -> Price {
        let of = |arcs: &[(Sym, Expr)], place: Sym| {
            let arcs = arcs.iter().filter(|(p, _)| *p == place);
            arcs.map(|(_, w)| w.value(bare)).sum::<f64>()
        };
        let q = self.q;
        let generic = t.generic.map_or(0.0, |(_, w)| w.value(bare));
        Price {
            mana: small(of(&t.inputs, sym!("mana:{q}")) + generic),
            cards: small(of(&t.inputs, sym!("hand:{q}"))),
            life: small(of(&t.outputs, sym!("lifeLost:{q}"))),
        }
    }
    fn prices(&mut self, bare: &Marking) {
        let moves = self.net.transitions.values();
        let moves: Vec<&Arc<Transition>> = moves.filter(|t| t.side == Some(self.q)).collect();
        // (one way that needs another card of its own in play counts only when there is no other)
        let helped = |t: &Transition| {
            let reads = t.reads.iter().map(|(p, _)| *p);
            let bans = t.guards.iter().filter(|g| g.op == Op::Ge).map(|g| g.place);
            let mut all = reads.chain(bans);
            all.any(|p| there(self.net, self.q, p).is_some())
        };
        let mut cheapest: Map<Sym, (bool, Price)> = Map::default();
        for t in moves.iter().filter(|t| t.is("cast") || t.is("land")) {
            let held = |by: &Sym| t.takes(sym!("hand:{}:{by}", self.q));
            let Some(by) = self.owner(t).filter(held) else {
                continue;
            };
            let price = (helped(t), self.spends(t, bare));
            let known = cheapest.entry(by).or_insert(price);
            *known = (*known).min(price);
        }
        self.paid = cheapest.into_iter().map(|(by, p)| (by, p.1)).collect();
        for t in moves {
            let held = t.outputs.iter().find(|(p, _)| p.starts_with("held:"));
            let (Some((held, _)), Some(by)) = (held, self.owner(t)) else {
                continue;
            };
            let price = self.price(t, by, bare);
            let known = self.announced.entry(*held).or_insert(price);
            *known = (*known).min(price);
        }
    }
    /// What this use of a card costs, and whether it can be made at any time.
    fn price(&self, t: &Transition, by: Sym, bare: &Marking) -> (Price, When) {
        let mut said = t.inputs.iter().filter_map(|(p, _)| self.announced.get(p));
        if let Some(said) = said.next() {
            return *said;
        }
        let when = match self.quick.contains(&t.card.unwrap_or(by)) {
            true if !t.is("trigger") => When::Response,
            _ => When::After,
        };
        let known = self.paid.get(&by).copied().unwrap_or_default();
        let price = match t.kind.as_str() {
            "cast" if t.card == Some(by) => known,
            "cast" | "activate" => {
                // (its own place of the table taken and not given back: it is used up)
                let own = |p: &Sym| there(self.net, self.q, *p) == Some(by);
                let gone =
                    t.inputs.iter().any(|(p, _)| own(p)) && !t.outputs.iter().any(|(p, _)| own(p));
                let price = self.spends(t, bare);
                Price {
                    cards: price.cards + u8::from(gone),
                    ..price
                }
            }
            // (what it does by itself, and stays)
            _ if self.answers[&by].stays => Price { cards: 0, ..known },
            _ => known,
        };
        (price, when)
    }

    /// What the moves of its cards do to the places of the other side.
    fn moves(&mut self, bare: &Marking) {
        let (net, q, o) = (self.net, self.q, self.o);
        let mut full = bare.clone();
        for zone in ["gyHas", "gyTypesFrom"] {
            for place in net.places_from(&format!("{zone}:{q}:")) {
                full.set(place, 1.0);
            }
        }
        // (by answer, what is dealt to each permanent, and those that die of it)
        let mut dealt: Map<(Sym, Sym), (f64, f64, Price, When)> = Map::default();
        let mut dies: Map<(Sym, Sym), (Price, When)> = Map::default();
        let mine: Vec<Arc<Transition>> = {
            let own = net.transitions.values().filter(|t| t.side == Some(q));
            own.filter(|t| WORKS.contains(&t.kind.as_str()))
                .cloned()
                .collect()
        };
        for t in &mine {
            let Some(by) = self.owner(t) else { continue };
            let (price, when) = self.price(t, by, bare);
            let cut = |takes: Sym, token: Option<Sym>, how: How| Cut {
                by,
                takes,
                token,
                how,
                when,
                price,
            };
            let gives = |p: &str| t.outputs.iter().any(|(place, _)| place.starts_with(p));
            for (place, w) in &t.outputs {
                let mut parts = place.as_str().splitn(3, ':');
                let (zone, side, kind) = (parts.next(), parts.next(), parts.next());
                let (Some(zone), Some(kind)) = (zone.filter(|_| side == Some(o.as_str())), kind)
                else {
                    continue;
                };
                let hurt = match zone {
                    "dmg" | "swept" => 1.0,
                    "toughEot" => -1.0,
                    _ => continue,
                };
                let (now, most) = (hurt * w.value(bare), hurt * w.value(&full));
                if now.max(most) > 0.0 {
                    let known = dealt
                        .entry((by, kind.into()))
                        .or_insert((now, most, price, when));
                    (known.0, known.1) = (known.0.max(now), known.1.max(most));
                }
            }
            let healed = t
                .outputs
                .iter()
                .filter(|(p, _)| *p == sym!("lifeGained:{q}"));
            let healed = healed.map(|(_, w)| w.value(bare)).sum::<f64>();
            if healed >= 1.0 {
                let hurting = self.pieces.values().filter(|p| p.hurts);
                let hurting: Vec<Sym> = hurting.map(|p| p.name).collect();
                for name in hurting {
                    self.finds(cut(name, None, How::Heals(small(healed))));
                }
            }
            let burns = |kind: Sym| {
                let place = sym!("dmg:{o}:{kind}");
                t.inputs.iter().any(|(p, _)| *p == place)
                    || t.guards.iter().any(|g| g.place == place)
            };
            let leaving = t.inputs.iter().map(|(p, _)| *p);
            let leaving = leaving.chain(t.transfers.iter().map(|(from, _)| *from));
            for from in leaving {
                if let Some(kind) = there(net, o, from) {
                    let to = |p: &Sym| {
                        there(net, o, *p)
                            .is_some_and(|k| card_of_kind(net, o, k) == card_of_kind(net, o, kind))
                    };
                    let swept = t
                        .transfers
                        .iter()
                        .find(|(f, _)| *f == from)
                        .map(|(_, to)| *to);
                    let stays = match swept {
                        Some(place) => there(net, o, place).is_some(),
                        None => t.outputs.iter().any(|(p, _)| to(p)),
                    };
                    let taps = |p: &Sym| p.starts_with("tapped:");
                    let how = if burns(kind) {
                        dies.entry((by, kind)).or_insert((price, when));
                        continue;
                    } else if stays {
                        if taps(&from) || !t.outputs.iter().any(|(p, _)| taps(p) && to(p)) {
                            continue;
                        }
                        How::Taps
                    } else {
                        let zone = |place: &str| place.split(':').next().unwrap_or("").to_owned();
                        let to = match swept {
                            Some(place) => zone(&place),
                            None => ["hand", "exile", "lib", "gy"]
                                .into_iter()
                                .find(|z| gives(&format!("{z}:{o}")))
                                .unwrap_or("gone")
                                .to_owned(),
                        };
                        How::Removes {
                            to: to.as_str().into(),
                            each: swept.is_some(),
                        }
                    };
                    for (takes, token) in self.cards(kind) {
                        self.finds(cut(takes, token, how));
                    }
                } else if from.starts_with(&format!("trig:{o}:")) && !t.is("trigger") {
                    let name = from.as_str().split(':').nth(2).unwrap_or("").into();
                    if self.pieces.contains_key(&name) {
                        self.finds(cut(name, None, How::Silences));
                    }
                } else if from.starts_with(&format!("hand:{o}")) {
                    let wheres = noeuds(self.answers[&by].rules.get("rules"), &["chooseCards"]);
                    let wheres: Vec<Ir> = wheres.iter().map(|c| c.get("where").clone()).collect();
                    let taken = self.pieces.values();
                    let taken = taken.filter(|p| wheres.iter().all(|w| filtre(p.rules, w)));
                    let taken: Vec<Sym> = taken.map(|p| p.name).collect();
                    for name in taken {
                        let cut = cut(name, None, How::Discards);
                        self.finds(Cut {
                            when: When::Before,
                            ..cut
                        });
                    }
                } else if from.starts_with(&format!("gy:{o}")) {
                    let named = card_in(from, "gy", o);
                    let all = self.pieces.keys().copied();
                    let all: Vec<Sym> = match named {
                        Some(name) => all.filter(|c| *c == name).collect(),
                        // (the whole of it, no card named)
                        None => {
                            let one = |(p, _): &(Sym, Expr)| card_in(*p, "gy", o).is_some();
                            all.filter(|_| !t.inputs.iter().any(one)).collect()
                        }
                    };
                    for name in all {
                        self.finds(cut(name, None, How::Digs));
                    }
                }
            }
        }
        for ((by, kind), (price, when)) in dies {
            let any = dealt
                .iter()
                .filter(|((a, _), _)| *a == by)
                .map(|(_, d)| (d.0, d.1));
            let any = any.fold((0.0, 0.0), |a: (f64, f64), b| (a.0.max(b.0), a.1.max(b.1)));
            dealt
                .entry((by, kind))
                .or_insert((any.0, any.1, price, when));
        }
        for ((by, kind), (now, most, price, when)) in dealt {
            if most <= 0.0 {
                continue; // (it takes damage away)
            }
            for (takes, token) in self.cards(kind) {
                let of = |k: &Kind| (k.toughness, k.toughness);
                let own = net.kinds.get(&(o, kind)).map(of);
                let size = match token {
                    None => self.pieces[&takes].toughness,
                    Some(_) => own,
                };
                let Some((toughness, grown)) = size else {
                    continue;
                };
                let how = How::Burns {
                    now: small(now),
                    most: small(most),
                    toughness: small(toughness),
                    grown: small(grown),
                };
                self.finds(Cut {
                    by,
                    takes,
                    token,
                    how,
                    when,
                    price,
                });
            }
        }
    }

    /// What its counterspells stop: spells, and the abilities and triggers they may aim at.
    fn stack(&mut self, counters: &dyn Fn(&Answer, &Transition) -> bool) {
        let mut found: Vec<Cut> = vec![];
        for answer in self.answers.values() {
            let Some(by) = answer.counter else { continue };
            let mut seen: Set<(Sym, bool)> = Set::default();
            for t in self
                .net
                .transitions
                .values()
                .filter(|t| t.side == Some(self.o))
            {
                let Some(piece) = t.card.and_then(|c| self.pieces.get(&c)) else {
                    continue;
                };
                let spell = t.is("cast");
                if !spell && !t.is("activate") && !t.is("trigger")
                    || !seen.insert((piece.name, spell))
                {
                    continue;
                }
                let how = match spell {
                    true if counters(answer, t) && !answer.misses.contains(&piece.name) => {
                        How::Counters {
                            unless: by.taxe.map(|n| small(n as f64)),
                        }
                    }
                    false if by.pile && capacite(&t.kind, &by.ou) => How::Silences,
                    _ => {
                        // (a card has several moves: another one may be of the kind it aims at)
                        seen.swap_remove(&(piece.name, spell));
                        continue;
                    }
                };
                found.push(Cut {
                    by: answer.name,
                    takes: piece.name,
                    token: None,
                    how,
                    when: When::Response,
                    price: self.paid.get(&answer.name).copied().unwrap_or_default(),
                });
            }
        }
        found.into_iter().for_each(|cut| self.finds(cut));
    }

    /// What a permanent does for as long as it stays: it is put on an empty table, and what the other side could do there is asked
    /// again.
    fn standing(&mut self, bare: &Marking) {
        let (net, q, o) = (self.net, self.q, self.o);
        // (what is only asked once, an Equipment to attach first, is no prohibition)
        let lasts = |g: &&Guard| {
            let zone = g.place.as_str().split(':').next().unwrap_or("");
            g.family == Family::Prohibition && !zone.ends_with("Req")
        };
        let kinds = ["cast", "land", "activate", "trigger", "attack", "mana"];
        let theirs = net.transitions.values().filter(|t| t.side == Some(o));
        let theirs: Vec<Arc<Transition>> = theirs
            .filter(|t| kinds.contains(&t.kind.as_str()))
            .filter(|t| t.card.is_some() || t.is("attack"))
            .cloned()
            .collect();
        let bans = theirs.iter().flat_map(|t| &t.guards);
        let bans = bans.filter(|g| lasts(g)).map(|g| g.place);
        let marks: Set<Sym> = bans.collect();
        // (its own turn to play sorceries, then any other moment)
        let at = |m: &Marking, own: bool| {
            let mut m = m.clone();
            m.set(sym!("window:instant:{o}"), 1.0);
            if own {
                m.set(sym!("window:sorcery:{o}"), 1.0);
            }
            m.set(phase_place(if own { &o } else { &q }, "main1"), 1.0);
            m
        };
        let before = [true, false].map(|own| at(bare, own));
        let yard = sym!("gy:{o}");
        let mut found: Vec<Cut> = vec![];
        for answer in self.answers.values().filter(|a| a.stays) {
            let name = answer.name;
            let price = self.paid.get(&name).copied().unwrap_or_default();
            let mut cut = |takes: Sym, how: How| {
                found.push(Cut {
                    by: name,
                    takes,
                    token: None,
                    how,
                    when: When::Before,
                    price: Price { cards: 0, ..price },
                })
            };
            for held in &answer.holds {
                cut(*held, How::Holds);
            }
            if answer.rent > 0 {
                let creatures = self.pieces.values().filter(|p| p.toughness.is_some());
                creatures.for_each(|p| cut(p.name, How::Rents(answer.rent)));
            }
            let own = net.transitions.values().find(|t| {
                (t.is("cast") || t.is("land"))
                    && t.side == Some(q)
                    && t.card == Some(name)
                    && done(net, t)
                        .iter()
                        .any(|(out, _)| out.iter().any(|(p, _)| there(net, q, *p) == Some(name)))
            });
            let Some(own) = own else { continue };
            let arcs = done(net, own).into_iter().flat_map(|(out, _)| out);
            let with = leaves(net, bare, &arcs.collect::<Vec<_>>());
            // (what it names or counts, one at a time)
            let mut tables = vec![(None, with.clone())];
            for place in &marks {
                let mut parts = place.as_str().split(':').skip(1);
                if parts.next() == Some(q.as_str()) && parts.next() == Some(name.as_str()) {
                    let mut with = with.clone();
                    with.set(*place, 1.0);
                    tables.push((parts.next().map(Sym::from), with));
                }
            }
            let tables = tables
                .into_iter()
                .map(|(named, m)| (named, [true, false].map(|own| at(&m, own))));
            let tables: Vec<(Option<Sym>, [Marking; 2])> = tables.collect();
            for (t, (named, after)) in theirs
                .iter()
                .flat_map(|t| tables.iter().map(move |w| (t, w)))
            {
                let card = t.card.or_else(|| {
                    let kind = t.inputs.iter().find_map(|(p, _)| there(net, o, *p))?;
                    Some(card_of_kind(net, o, kind))
                });
                let Some(card) = card.filter(|c| self.pieces.contains_key(c)) else {
                    continue;
                };
                let bans = t.guards.iter().filter(|g| lasts(g));
                let shut = [0, 1].map(|i| {
                    let mut bans = bans.clone();
                    let known = |g: &&Guard| named.is_some() && !g.holds(&tables[0].1[i]);
                    bans.any(|g| g.holds(&before[i]) && !g.holds(&after[i]) && !known(&g))
                });
                if shut[0] || shut[1] {
                    cut(
                        card,
                        How::Forbids {
                            what: t.kind,
                            offturn: !shut[0],
                            named: *named,
                        },
                    );
                }
                if let Some((_, w)) = t.generic {
                    let more = w.value(&after[0]) - w.value(&before[0]);
                    if more >= 1.0 {
                        cut(card, How::Taxes(small(more)));
                    }
                }
                let buried = |m: &Marking| {
                    let out = t.outputs.iter().filter(|(p, _)| *p == yard);
                    out.map(|(_, w)| w.value(m)).sum::<f64>()
                };
                if buried(&before[0]) > 0.0 && buried(&after[0]) <= 0.0 {
                    cut(card, How::Closes);
                }
            }
            // (once closed, for every card)
            if with.at(sym!("gyExile:{o}")) >= 1.0 {
                self.pieces.keys().for_each(|c| cut(*c, How::Closes));
            }
        }
        found.into_iter().for_each(|cut| self.finds(cut));
    }
}

impl Cuts {
    pub fn told(&self) -> Ir {
        let count = |n: u8| Ir::from(i64::from(n));
        let all = self.all.iter().map(|cut| {
            let (how, detail) = match cut.how {
                How::Counters { unless } => ("counters", unless.map_or(Ir::Null, count)),
                How::Silences => ("silences", Ir::Null),
                How::Removes { to, each } => {
                    ("removes", ir!({"to": to, "each": each}))
                }
                How::Burns { now, most, toughness, grown } => (
                    "burns",
                    ir!({"now": count(now), "most": count(most), "toughness": count(toughness), "grown": count(grown)}),
                ),
                How::Discards => ("discards", Ir::Null),
                How::Digs => ("digs", Ir::Null),
                How::Closes => ("closes", Ir::Null),
                How::Forbids { what, offturn, named } => (
                    "forbids",
                    ir!({"what": what, "offturn": offturn, "named": named.map_or(Ir::Null, Ir::from)}),
                ),
                How::Taxes(n) => ("taxes", count(n)),
                How::Taps => ("taps", Ir::Null),
                How::Holds => ("holds", Ir::Null),
                How::Rents(n) => ("rents", count(n)),
                How::Heals(n) => ("heals", count(n)),
            };
            let when = match cut.when {
                When::Before => "before",
                When::Response => "response",
                When::After => "after",
            };
            ir!({"by": cut.by, "takes": cut.takes, "token": cut.token.map_or(Ir::Null, Ir::from), "how": how,
                "detail": detail, "when": when, "mana": count(cut.price.mana), "cards": count(cut.price.cards), "life": count(cut.price.life)})
        });
        let unread = self
            .unread
            .iter()
            .map(|(card, parts)| ir!({"card": *card, "parts": Ir::tuple(parts.iter().copied())}));
        ir!({"cuts": Ir::tuple(all), "unread": Ir::tuple(unread)})
    }
}
