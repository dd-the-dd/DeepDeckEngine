//! A position of the net as two `Seat`s, and the cards of both decks as `Card`s: what each does is read off the moves of the
//! net, never off its name. One way in for the opponent's cards: the `counts` given to `Reader::new`, its deck or what is
//! thought of it.
//!
//! Left out, and so worth nothing here: mana made once (rituals), abilities that take no life, the creatures a card makes besides
//! its strongest, a permanent that closes something while it is still held, planeswalkers, and any effect the net has not read.

use super::duel::{
    Begins, Body, Brake, Card, Cost, Duel, Line, Lock, Need, Orders, Race, Seat, Source, Table,
    Unit, Way,
};
use crate::deck::deck_lines::{DeckLines, card_of_kind};
use crate::deck::win::{WinTargets, share};
use crate::search::step::marking_key;
use crate::search::turn_tree::contresort;
use deepdeck_net::kinds::{power_of, toughness_left};
use deepdeck_net::zones::{IN_PLAY_ZONES, KNOWN_DEPTH_CAP, STEPS, WUBRG, phase_place};
use deepdeck_net::{Expr, Family, Guard, Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use rustc_hash::{FxHashMap, FxHasher};
use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

type Move = Arc<Transition>;
/// No mana pays this.
const NEVER: u8 = u8::MAX;

/// What a deck is to a reader: its cards with their rules, how many of each, its lines.
pub struct Deck {
    pub cards: Vec<Ir>,
    pub counts: Map<Sym, i64>,
    pub lines: Option<Rc<DeckLines>>,
}

/// What a place of the net says of a side.
#[derive(Clone, Copy, Debug)]
enum Says {
    Hand(usize, u8),
    Library(usize, u8),
    Graveyard(usize, u8),
    Exile(usize, u8),
    /// Known on top of the library, that deep.
    Top(usize, u8, u8),
    /// A permanent of this kind, tapped, that came this turn.
    Play(usize, u16, bool, bool),
}

/// A kind of permanent.
struct Permanent {
    card: Option<u8>,
    size: Option<(Expr, Expr)>,
    body: Body,
    /// The moves that make its mana each turn.
    makes: Vec<Made>,
    /// It closes the other side's graveyard while it is there.
    closes: bool,
}

struct Made {
    move_: Move,
    amount: Vec<Expr>,
    colours: u8,
    life: u8,
}

/// One way to cast a card.
struct Cast {
    cost: Cost,
    generic: Option<Expr>,
    /// What forbids it while it is there.
    guards: Vec<Guard>,
}

pub struct Side {
    q: Sym,
    names: Vec<Sym>,
    counts: Vec<u8>,
    table: Table,
    casts: Vec<Vec<Cast>>,
    kinds: Vec<Permanent>,
    /// By card, the kinds of the other side it takes out of play.
    removes: Vec<Set<Sym>>,
    kind_names: Vec<Sym>,
    /// The lands of the other side its permanents destroy.
    wasted: Set<Sym>,
}

/// One reading of a position.
pub struct Position {
    pub tables: [Table; 2],
    pub seats: [Seat; 2],
    pub first: usize,
    pub begins: Begins,
}

pub struct Reader {
    net: Rc<Live>,
    sides: [Rc<Side>; 2],
    says: FxHashMap<Sym, Says>,
    orders: Orders,
    pub turns: usize,
    /// The turns played at the most to read a position, its draws at their own probabilities; 0: `orders`, drawn at random.
    pub opens: usize,
    /// The width of the intervals read, added up.
    pub width: Cell<f64>,
    /// The opponent's cards known to me as the decision came.
    pub shown: Rc<RefCell<Map<Sym, i64>>>,
    /// By position: I am first, the other is, neither.
    memo: RefCell<FxHashMap<u64, [f64; 3]>>,
    pub read: Cell<usize>,
}

fn small(n: f64) -> u8 {
    n.clamp(0.0, 200.0).round() as u8
}

/// The numbers of the arcs into this place, at this marking.
fn sum(arcs: &[(Sym, Expr)], place: Sym, marking: &Marking) -> f64 {
    arcs.iter()
        .filter(|(p, _)| *p == place)
        .map(|(_, w)| w.value(marking))
        .sum()
}

impl Side {
    fn new(net: &Live, q: Sym, o: Sym, deck: &Deck) -> Self {
        let mut names: Vec<Sym> = deck
            .cards
            .iter()
            .map(|c| Sym::from(c.get("name").py_str()))
            .collect();
        let mut seen: Set<Sym> = Set::default();
        names.retain(|n| seen.insert(*n));
        names.truncate(usize::from(u8::MAX));
        let rank: Map<Sym, u8> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, i as u8))
            .collect();
        let empty = Marking::default();
        let moves: Vec<Move> = net
            .transitions
            .values()
            .filter(|t| t.side == Some(q))
            .cloned()
            .collect();
        let mut triggers: Map<Sym, Vec<&Move>> = Map::default();
        for t in moves.iter().filter(|t| t.is("trigger")) {
            for (p, _) in t.inputs.iter().filter(|(p, _)| p.starts_with("trig:")) {
                triggers.entry(*p).or_default().push(t);
            }
        }
        let kind_names: Vec<Sym> = {
            let mut found: Set<Sym> = net
                .kinds
                .keys()
                .filter(|(side, _)| *side == q)
                .map(|(_, kind)| *kind)
                .collect();
            for (place, _) in net.places.iter() {
                let mut parts = place.as_str().splitn(3, ':');
                if let (Some(zone), Some(side), Some(kind)) =
                    (parts.next(), parts.next(), parts.next())
                    && IN_PLAY_ZONES.contains(&zone)
                    && q == *side
                {
                    found.insert(kind.into());
                }
            }
            found.into_iter().collect()
        };
        let mut made: Map<Sym, Vec<Made>> = Map::default();
        for t in moves.iter().filter(|t| t.is("mana")) {
            let Some(kind) = t.inputs.iter().find_map(|(p, _)| {
                let kind = p.as_str().strip_prefix(format!("bf:{q}:").as_str())?;
                let tapped = sym!("tapped:{q}:{kind}");
                t.outputs
                    .iter()
                    .any(|(p, _)| *p == tapped)
                    .then(|| Sym::from(kind))
            }) else {
                continue;
            };
            let pool = sym!("mana:{q}");
            let colours = WUBRG
                .chars()
                .enumerate()
                .filter(|(_, c)| t.outputs.iter().any(|(p, _)| *p == sym!("mana:{q}:{c}")))
                .fold(0, |all, (i, _)| all | 1 << i);
            made.entry(kind).or_default().push(Made {
                move_: t.clone(),
                amount: t
                    .outputs
                    .iter()
                    .filter(|(p, _)| *p == pool)
                    .map(|(_, w)| *w)
                    .collect(),
                colours,
                life: small(sum(&t.outputs, sym!("lifeLost:{q}"), &empty)),
            });
        }
        let body_of = |kind: Sym| {
            let info = net.kinds.get(&(q, kind))?;
            let has = |word: &str| info.keywords.has(word);
            Some(Body {
                power: info.power,
                toughness: info.toughness,
                flies: has("flying"),
                reaches: has("reach"),
                haste: has("haste"),
                apart: false,
            })
        };
        let closing = sym!("gyExile:{o}");
        let mut kinds: Vec<Permanent> = kind_names
            .iter()
            .map(|kind| {
                let card = card_of_kind(net, q, *kind);
                let closes = net
                    .cards
                    .get(&sym!("{q}:{card}"))
                    .is_some_and(|info| info.presence.iter().any(|(p, _)| *p == closing));
                Permanent {
                    card: rank.get(&card).copied(),
                    size: net
                        .kinds
                        .get(&(q, *kind))
                        .map(|info| (power_of(q, *kind, info), toughness_left(q, *kind, info))),
                    body: body_of(*kind).unwrap_or_default(),
                    makes: made.shift_remove(kind).unwrap_or_default(),
                    closes,
                }
            })
            .collect();
        let mut table = Table::default();
        let mut casts = vec![];
        let mut removes = vec![];
        for (at, name) in names.iter().enumerate() {
            let rules = deck
                .cards
                .iter()
                .find(|c| c.get("name").py_str() == name.as_str())
                .cloned()
                .unwrap_or(Ir::Null);
            let held = sym!("hand:{q}:{name}");
            let own: Vec<&Move> = moves
                .iter()
                .filter(|t| {
                    matches!(t.kind.as_str(), "cast" | "land")
                        && t.card == Some(*name)
                        && t.inputs.iter().any(|(p, _)| *p == held)
                })
                .collect();
            let mut card = Card {
                land: own.iter().any(|t| t.is("land")),
                ..Card::default()
            };
            let mut ways: Vec<Cast> = vec![];
            let mut gone: Set<Sym> = Set::default();
            let mut upto: f64 = 0.0;
            let mut enters_tapped = !own.is_empty();
            for t in &own {
                // what it does, with what its triggers do as it comes
                let mut arcs: Vec<(Sym, Expr)> = t.outputs.clone();
                for (p, _) in &t.outputs {
                    // (another permanent's trigger is not this card's doing, and that permanent may not be there)
                    if let Some(trigger) = triggers.get(p).and_then(|all| {
                        all.iter()
                            .filter(|t| t.card == Some(*name))
                            .max_by_key(|t| (t.outputs.len(), std::cmp::Reverse(t.id)))
                    }) {
                        arcs.extend(trigger.outputs.iter().copied());
                    }
                }
                let at_most = |place: Sym| sum(&arcs, place, &empty);
                card.burn = card.burn.max(at_most(sym!("lifeLost:{o}")));
                card.gain = card.gain.max(at_most(sym!("lifeGained:{q}")));
                card.draws = card.draws.max(small(at_most(sym!("drawReq:{q}"))));
                if at_most(sym!("discardReq:{o}")) > 0.0
                    || arcs.iter().any(|(p, _)| *p == sym!("discarded:{o}"))
                {
                    card.brake = Some(Brake::Take);
                }
                if arcs
                    .iter()
                    .any(|(p, w)| *p == sym!("extraLand:{q}") && w.value(&empty) > 0.0)
                {
                    card.drops = 1;
                }
                let library = sym!("lib:{q}");
                let yard = sym!("gy:{q}");
                let from = sum(&t.inputs, library, &empty) - at_most(library);
                if from > 0.0 && at_most(yard) >= from {
                    card.mills = card.mills.max(small(from));
                }
                for (place, w) in &arcs {
                    let mut parts = place.as_str().splitn(3, ':');
                    let (Some(zone), Some(side), Some(kind)) =
                        (parts.next(), parts.next(), parts.next())
                    else {
                        continue;
                    };
                    let kind = Sym::from(kind);
                    if q == *side && IN_PLAY_ZONES.contains(&zone) {
                        let known = kind_names.iter().position(|k| *k == kind);
                        card.stays |= known.is_some_and(|k| kinds[k].card == Some(at as u8));
                        enters_tapped &= zone == "tapped";
                        if let Some(body) = body_of(kind)
                            .filter(|b| card.body.is_none_or(|known| b.power > known.power))
                        {
                            card.body = Some(body);
                        }
                    }
                    if o == *side && zone == "dmg" && net.kinds.contains_key(&(o, kind)) {
                        upto = upto.max(w.value(&empty));
                    }
                    if o == *side && zone == "toughEot" {
                        upto = upto.max(-w.value(&empty));
                    }
                }
                for (place, _) in &t.inputs {
                    let mut parts = place.as_str().splitn(3, ':');
                    if let (Some(zone), Some(side), Some(kind)) =
                        (parts.next(), parts.next(), parts.next())
                        && o == *side
                        && IN_PLAY_ZONES.contains(&zone)
                    {
                        gone.insert(kind.into());
                    }
                }
                if t.is("cast") {
                    let others = t
                        .inputs
                        .iter()
                        .filter(|(p, _)| *p == sym!("hand:{q}"))
                        .map(|(_, w)| w.value(&empty))
                        .sum::<f64>()
                        - 1.0;
                    let mut cost = Cost {
                        mana: small(sum(&t.inputs, sym!("mana:{q}"), &empty)),
                        others: small(others),
                        life: small(sum(&t.outputs, sym!("lifeLost:{q}"), &empty)),
                        ..Cost::default()
                    };
                    for (i, c) in WUBRG.chars().enumerate() {
                        cost.pips[i] = small(sum(&t.inputs, sym!("mana:{q}:{c}"), &empty));
                    }
                    let guards: Vec<Guard> = t
                        .guards
                        .iter()
                        .filter(|g| g.family == Family::Prohibition)
                        .copied()
                        .collect();
                    let generic = t.generic.map(|(_, w)| w);
                    if !ways
                        .iter()
                        .any(|w| w.cost == cost && w.generic == generic && w.guards == guards)
                    {
                        ways.push(Cast {
                            cost,
                            generic,
                            guards,
                        });
                    }
                }
            }
            if upto > 0.0 {
                card.brake = Some(Brake::Kill { upto });
            } else if gone.iter().any(|k| net.kinds.contains_key(&(o, *k))) {
                card.brake = Some(Brake::Kill {
                    upto: f64::INFINITY,
                });
            }
            if let Some(found) = contresort(&rules) {
                card.brake = Some(Brake::Counter {
                    unless: found.taxe.map(|n| small(n as f64)),
                });
            }
            card.slow = if card.land {
                enters_tapped
            } else {
                card.body.is_some_and(|b| !b.haste)
            };
            if card.land {
                card.stays = true;
            }
            table.cards.push(card);
            casts.push(ways);
            removes.push(gone);
        }
        // what a permanent does for mana: the life the other side loses
        for t in moves.iter().filter(|t| t.is("activate")) {
            let Some(at) = t.card.and_then(|c| rank.get(&c)) else {
                continue;
            };
            let life = sum(&t.outputs, sym!("lifeLost:{o}"), &empty);
            let mana = small(
                sum(&t.inputs, sym!("mana:{q}"), &empty)
                    + t.generic.map_or(0.0, |(_, w)| w.value(&empty)),
            );
            if life > 0.0 && mana > 0 {
                let cost = Cost {
                    mana,
                    ..Cost::default()
                };
                table.cards[usize::from(*at)].ability = Some((cost, life));
            }
        }
        // what a permanent does to the lands of the other side
        let mut wasted: Set<Sym> = Set::default();
        let lands = sym!("lands:{o}");
        for t in moves.iter().filter(|t| !t.is("cast") && !t.is("land")) {
            let Some(at) = t.card.and_then(|c| rank.get(&c)) else {
                continue;
            };
            let hit = t.inputs.iter().find_map(|(p, _)| {
                let kind = p.as_str().strip_prefix(format!("bf:{o}:").as_str())?;
                Some(Sym::from(kind))
            });
            let Some(hit) = hit else { continue };
            let known = &mut table.cards[usize::from(*at)];
            let held = t.inputs.iter().any(|(p, _)| p.starts_with("held:"));
            let own = [sym!("bf:{q}:{}", names[usize::from(*at)])];
            if !known.stays || !(held || t.inputs.iter().any(|(p, _)| own.contains(p))) {
                continue;
            }
            if sum(&t.inputs, lands, &empty) > sum(&t.outputs, lands, &empty) {
                known.wastes = true;
                wasted.insert(hit);
            } else if t
                .outputs
                .iter()
                .any(|(p, _)| *p == sym!("tapped:{o}:{hit}"))
            {
                // (what it costs is on the move that starts it)
                let of = moves
                    .iter()
                    .filter(|m| m.is("activate") && m.card == t.card)
                    .map(|m| {
                        small(
                            sum(&m.inputs, sym!("mana:{q}"), &empty)
                                + m.generic.map_or(0.0, |(_, w)| w.value(&empty)),
                        )
                    });
                known.ties = Some(Cost {
                    mana: of.max().unwrap_or(0),
                    ..Cost::default()
                });
            }
        }
        // a land that leaves play to put another there makes that one's mana, for the life it costs
        for (card, finds) in deck.lines.iter().flat_map(|l| &l.finders) {
            let Some(at) = rank.get(card) else { continue };
            let known = &mut table.cards[usize::from(*at)];
            if !known.land {
                continue;
            }
            let colours = kinds
                .iter()
                .filter(|k| {
                    k.card
                        .is_some_and(|c| finds.contains(&names[usize::from(c)]))
                })
                .flat_map(|k| &k.makes)
                .fold(0, |all, m| all | m.colours);
            known.makes = Some(Source {
                made: 1,
                colours,
                life: 0,
            });
        }
        if let Some(lines) = &deck.lines {
            let library = names
                .iter()
                .map(|n| deck.counts.get(n).copied().unwrap_or(0))
                .sum();
            table.lines = lines
                .lines
                .iter()
                .filter_map(|line| {
                    let needs: Vec<Need> = line
                        .needs
                        .iter()
                        .map(|need| {
                            let piece = need
                                .ways
                                .iter()
                                .find(|w| !w.finds)
                                .and_then(|w| rank.get(&w.card))
                                .copied();
                            Need {
                                ways: need
                                    .ways
                                    .iter()
                                    .filter_map(|w| {
                                        let card = *rank.get(&w.card)?;
                                        let cast = casts[usize::from(card)]
                                            .iter()
                                            .min_by_key(|c| c.cost.mana)
                                            .map_or(Cost::default(), |c| c.cost);
                                        Some(Way {
                                            card,
                                            cost: Cost {
                                                mana: small(w.mana as f64),
                                                pips: if w.mana > 0 { cast.pips } else { [0; 5] },
                                                ..Cost::default()
                                            },
                                            delay: small(w.delay as f64),
                                            finds: if w.finds { Some(piece?) } else { None },
                                            to_play: need.stays,
                                        })
                                    })
                                    .collect(),
                                stays: need.stays,
                                binned: need
                                    .binned
                                    .iter()
                                    .filter_map(|c| rank.get(c).copied())
                                    .collect(),
                            }
                        })
                        .collect();
                    // (one card that is only its own body is already played as a card)
                    if needs.len() < 2 && line.body.is_some()
                        || needs
                            .iter()
                            .any(|n| n.ways.is_empty() && n.binned.is_empty())
                    {
                        return None;
                    }
                    let targets = WinTargets::for_deck(library, false);
                    let life = targets.life;
                    let once = line.once.map_or(line.impact, |once| share(&once, &targets));
                    let each = line.per_turn.map_or(0.0, |each| share(&each, &targets));
                    let body = line
                        .body
                        .as_ref()
                        .and_then(|b| body_of(b.card))
                        .or((each > 0.0).then_some(Body {
                            power: each * life,
                            toughness: 1.0,
                            apart: true,
                            ..Body::default()
                        }));
                    Some(Line {
                        needs,
                        wins: once >= 1.0,
                        burn: once.min(1.0) * life,
                        body,
                    })
                })
                .take(64)
                .collect();
        }
        for kind in &mut kinds {
            kind.makes
                .sort_by_key(|m| (m.life, std::cmp::Reverse(m.colours.count_ones())));
        }
        Self {
            q,
            counts: names
                .iter()
                .map(|n| small(deck.counts.get(n).copied().unwrap_or(0) as f64))
                .collect(),
            names,
            table,
            casts,
            kinds,
            removes,
            kind_names,
            wasted,
        }
    }

    /// The mana a permanent makes each turn at this marking.
    fn source(&self, kind: usize, marking: &Marking) -> Option<Source> {
        let mut out: Option<Source> = None;
        for m in &self.kinds[kind].makes {
            let holds = m
                .move_
                .guards
                .iter()
                .filter(|g| g.family != Family::Order)
                .all(|g| g.holds(marking));
            let made = small(m.amount.iter().map(|w| w.value(marking)).sum());
            if !holds || made == 0 {
                continue;
            }
            let known = out.get_or_insert(Source {
                made,
                colours: 0,
                life: m.life,
            });
            if m.life == known.life {
                known.made = known.made.max(made);
                known.colours |= m.colours;
            }
        }
        out
    }
}

impl Reader {
    /// `decks`: mine, then the other's. `faced`: the other side as another net had it, for a net that has none of its cards.
    pub fn new(
        net: Rc<Live>,
        me: Sym,
        decks: [&Deck; 2],
        faced: Option<Rc<Side>>,
        turns: usize,
        draws: usize,
        opens: usize,
    ) -> Self {
        let other = net
            .players
            .iter()
            .copied()
            .find(|p| *p != me)
            .expect("two players");
        let mut sides = [
            Side::new(&net, me, other, decks[0]),
            Side::new(&net, other, me, decks[1]),
        ];
        // (a card's own mana once in play is that of its kind)
        let empty = Marking::default();
        for side in &mut sides {
            for at in 0..side.names.len() {
                if side.table.cards[at].makes.is_some() {
                    continue;
                }
                let kind = side.kind_names.iter().position(|k| *k == side.names[at]);
                side.table.cards[at].makes = kind.and_then(|k| {
                    side.source(k, &empty).or_else(|| {
                        // (it makes some only when something is there: one mana)
                        let all = &side.kinds[k].makes;
                        (!all.is_empty()).then(|| Source {
                            made: 1,
                            colours: all.iter().fold(0, |c, m| c | m.colours),
                            life: all.iter().map(|m| m.life).min().unwrap_or(0),
                        })
                    })
                });
            }
        }
        for s in 0..2 {
            let wasted = std::mem::take(&mut sides[1 - s].wasted);
            for (name, card) in sides[s].names.iter().zip(&mut sides[s].table.cards) {
                card.frail = card.land && wasted.contains(name);
            }
        }
        let [mine, theirs] = sides.map(Rc::new);
        let sides = [
            mine,
            faced
                .filter(|_| theirs.casts.iter().all(Vec::is_empty))
                .unwrap_or(theirs),
        ];
        let mut says = FxHashMap::default();
        for (s, side) in sides.iter().enumerate() {
            let q = side.q;
            for (i, name) in side.names.iter().enumerate() {
                let i = i as u8;
                says.insert(sym!("hand:{q}:{name}"), Says::Hand(s, i));
                says.insert(sym!("lib:{q}:{name}"), Says::Library(s, i));
                says.insert(sym!("gy:{q}:{name}"), Says::Graveyard(s, i));
                says.insert(sym!("exile:{q}:{name}"), Says::Exile(s, i));
                for depth in 1..=KNOWN_DEPTH_CAP as u8 {
                    says.insert(sym!("top:{q}:{depth}:{name}"), Says::Top(s, depth, i));
                }
            }
            for (k, kind) in side.kind_names.iter().enumerate() {
                for zone in IN_PLAY_ZONES {
                    let tapped = !matches!(zone, "bf" | "new" | "blocking");
                    says.insert(
                        sym!("{zone}:{q}:{kind}"),
                        Says::Play(s, k as u16, tapped, zone == "new"),
                    );
                }
            }
        }
        for (place, (q, kind)) in net.pairs.iter() {
            if let Some(s) = sides.iter().position(|side| side.q == *q)
                && let Some(k) = sides[s].kind_names.iter().position(|n| n == kind)
            {
                says.insert(*place, Says::Play(s, k as u16, true, false));
            }
        }
        let orders = Orders::new([&sides[0].counts, &sides[1].counts], draws, 5);
        Self {
            net,
            sides,
            says,
            orders,
            turns,
            opens,
            width: Cell::new(0.0),
            shown: Rc::default(),
            memo: RefCell::default(),
            read: Cell::new(0),
        }
    }

    /// What was read for a turn that is over is let go of.
    pub fn turned(&self) {
        crate::later::drops(self.memo.take());
    }

    pub fn position(&self, marking: &Marking) -> Position {
        let mut seats = [Seat::default(), Seat::default()];
        let shown = self.shown.borrow();
        let mut named = [0i64; 2];
        let mut out: [Vec<i64>; 2] =
            [0, 1].map(|s| self.sides[s].counts.iter().map(|n| i64::from(*n)).collect());
        let mut library: [Vec<u8>; 2] = [0, 1].map(|s| vec![0; self.sides[s].names.len()]);
        let mut closers: Vec<(usize, u16)> = vec![];
        let mut top: [Vec<(u8, u8)>; 2] = [vec![], vec![]];
        for (place, n) in marking.iter().filter(|(_, n)| *n >= 1.0) {
            let Some(says) = self.says.get(&place) else {
                continue;
            };
            let copies = small(n);
            match *says {
                Says::Hand(s, card) => {
                    // (a hand drawn for the playout is nobody's knowledge: only what was shown is held for sure)
                    let sure = if s == 0 {
                        i64::from(copies)
                    } else {
                        let name = &self.sides[1].names[usize::from(card)];
                        shown.get(name).copied().unwrap_or(0).min(i64::from(copies))
                    };
                    named[s] += sure;
                    out[s][usize::from(card)] -= sure;
                    seats[s].hand.extend((0..sure).map(|_| card));
                    library[s][usize::from(card)] += copies - sure as u8;
                }
                Says::Library(s, card) => library[s][usize::from(card)] += copies,
                Says::Graveyard(s, card) => {
                    out[s][usize::from(card)] -= i64::from(copies);
                    seats[s].graveyard.extend((0..copies).map(|_| card));
                }
                Says::Top(s, depth, card) => {
                    if f64::from(depth) <= marking.at(sym!("known:{}", self.sides[s].q)) {
                        top[s].push((depth, card));
                    }
                }
                Says::Exile(s, card) => out[s][usize::from(card)] -= i64::from(copies),
                Says::Play(s, k, tapped, new) => {
                    let side = &self.sides[s];
                    let kind = &side.kinds[usize::from(k)];
                    let active = self.active(marking).0 == s;
                    let since = usize::from(new && active);
                    let source = side.source(usize::from(k), marking).or_else(|| {
                        kind.card
                            .and_then(|c| side.table.cards[usize::from(c)].makes)
                            .filter(|_| kind.makes.is_empty())
                    });
                    for _ in 0..copies {
                        if let Some(card) = kind.card {
                            seats[s].play.push((card, since));
                            out[s][usize::from(card)] -= 1;
                        }
                        if let Some(source) = source {
                            seats[s].sources.push(source);
                            if !tapped && (!new || kind.size.is_none()) {
                                seats[s].ready.push(source);
                            }
                        }
                        if let Some((power, toughness)) = kind.size {
                            seats[s].units.push(Unit {
                                body: Body {
                                    power: power.value(marking).max(0.0),
                                    toughness: toughness.value(marking),
                                    ..kind.body
                                },
                                card: kind.card,
                                tapped,
                                since,
                            });
                        }
                        if kind.closes {
                            closers.push((s, k));
                        }
                    }
                }
            }
        }
        for (s, seat) in seats.iter_mut().enumerate() {
            let side = &self.sides[s];
            let q = side.q;
            let at = |place: &str| marking.at(sym!("{place}:{q}"));
            seat.life = at("startLife") + at("lifeGained") - at("lifeLost");
            seat.library = at("lib").max(0.0) as usize;
            seat.hidden = ((at("hand") + at("drawReq")) as i64 - named[s]).clamp(0, 60) as usize;
            let known: i64 = library[s].iter().map(|n| i64::from(*n)).sum();
            seat.pool = if known > 0 {
                std::mem::take(&mut library[s])
            } else {
                out[s].iter().map(|n| (*n).max(0) as u8).collect()
            };
            top[s].sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
            for (_, card) in &top[s] {
                let left = &mut seat.pool[usize::from(*card)];
                if *left > 0 {
                    *left -= 1;
                    seat.top.push(*card);
                }
            }
            // (what floats, in its own colours)
            let pool = small(at("mana"));
            let mut left = pool;
            for (i, c) in WUBRG.chars().enumerate() {
                let n = small(marking.at(sym!("mana:{q}:{c}"))).min(left);
                left -= n;
                if n > 0 {
                    seat.ready.push(Source {
                        made: n,
                        colours: 1 << i,
                        life: 0,
                    });
                }
            }
            if left > 0 {
                seat.ready.push(Source {
                    made: left,
                    colours: 0,
                    life: 0,
                });
            }
            if marking.at(sym!("gyExile:{q}")) >= 1.0 {
                seat.locks.push(Lock {
                    graveyard: true,
                    lines: 0,
                });
            }
        }
        let tables = [0, 1].map(|s| {
            let side = &self.sides[s];
            let mut table = side.table.clone();
            for (at, card) in table.cards.iter_mut().enumerate() {
                // (a land that makes mana only while something is there: as things stand)
                let kind = side.kind_names.iter().position(|k| *k == side.names[at]);
                if let Some(k) = kind.filter(|k| !side.kinds[*k].makes.is_empty()) {
                    card.makes = side.source(k, marking);
                }
                let price = |way: &Cast| {
                    let forbidden = !way.guards.iter().all(|g| g.holds(marking));
                    let mana = f64::from(way.cost.mana)
                        + way.generic.map_or(0.0, |w| w.value(marking).max(0.0));
                    Cost {
                        mana: if forbidden { NEVER } else { small(mana) },
                        ..way.cost
                    }
                };
                // (the cheapest in cards: another way to pay is read only when nothing else casts it)
                card.cost = side.casts[at]
                    .iter()
                    .map(price)
                    .min_by_key(|c| {
                        let counter = matches!(card.brake, Some(Brake::Counter { .. }));
                        let cards = if counter { 0 } else { c.others };
                        (c.mana == NEVER, cards, c.mana, c.life)
                    })
                    .unwrap_or(Cost {
                        mana: if card.land { 0 } else { NEVER },
                        ..Cost::default()
                    });
                card.opens = closers.iter().any(|(owner, kind)| {
                    *owner != s
                        && side.removes[at]
                            .contains(&self.sides[*owner].kind_names[usize::from(*kind)])
                });
            }
            for line in &mut table.lines {
                for way in line.needs.iter_mut().flat_map(|n| &mut n.ways) {
                    let now = table.cards[usize::from(way.card)].cost.mana;
                    let printed = side.casts[usize::from(way.card)]
                        .iter()
                        .map(|c| {
                            c.cost.mana.saturating_add(small(
                                c.generic.map_or(0.0, |w| w.value(&Marking::default())),
                            ))
                        })
                        .min()
                        .unwrap_or(0);
                    // (what taxes add, or a ban)
                    if way.cost.mana > 0 || now == NEVER {
                        way.cost.mana = way.cost.mana.saturating_add(now.saturating_sub(printed));
                    }
                }
            }
            table
        });
        let (first, begins) = self.active(marking);
        let over = ["end", "cleanup"].map(|step| phase_place(&self.sides[first].q, step));
        if over.iter().any(|p| marking.at(*p) >= 1.0) {
            seats[first].ready.clear(); // (its turn is done)
        }
        Position {
            tables,
            seats,
            first,
            begins,
        }
    }

    fn active(&self, marking: &Marking) -> (usize, Begins) {
        for (s, side) in self.sides.iter().enumerate() {
            let q = side.q;
            let Some(step) = STEPS
                .iter()
                .position(|step| marking.at(phase_place(&q, step)) >= 1.0)
            else {
                continue;
            };
            let drops = small(marking.at(sym!("landDrops:{q}")));
            let begins = match step {
                0..2 => Begins::Turn,
                2 if marking.at(sym!("drawReq:{q}")) >= 1.0 => Begins::Turn,
                2..6 => Begins::Main { drops },
                6..=10 => Begins::After { drops },
                _ => Begins::After { drops: 0 },
            };
            return (s, begins);
        }
        (0, Begins::Turn)
    }

    /// `orders`: draws at random; None: each at its own probability, `opens` turns played.
    pub fn race(
        &self,
        marking: &Marking,
        turns: usize,
        orders: Option<&Orders>,
        opens: usize,
        tell: bool,
    ) -> Race {
        let at = self.position(marking);
        self.read.set(self.read.get() + 1);
        let duel = Duel {
            tables: [&at.tables[0], &at.tables[1]],
            seats: [&at.seats[0], &at.seats[1]],
            first: at.first,
            begins: at.begins,
            turns,
        };
        match orders {
            Some(orders) => duel.sampled(orders, tell),
            None => duel.opened(opens, 0.0),
        }
    }

    /// The draws every position is read with.
    pub fn orders(&self) -> &Orders {
        &self.orders
    }
    pub fn orders_of(&self, draws: usize) -> Orders {
        Orders::new([&self.sides[0].counts, &self.sides[1].counts], draws, 5)
    }
    pub fn names(&self, side: usize) -> &[Sym] {
        &self.sides[side].names
    }

    /// The other side as this net has it; None: it has none of its cards.
    pub fn faced(&self) -> Option<Rc<Side>> {
        let side = &self.sides[1];
        side.casts
            .iter()
            .any(|ways| !ways.is_empty())
            .then(|| side.clone())
    }

    /// Whether I am first, the other is, or neither, by the draws this reader has.
    pub fn odds(&self, marking: &Marking) -> [f64; 3] {
        let mut hasher = FxHasher::default();
        marking_key(marking).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(known) = self.memo.borrow().get(&key) {
            return *known;
        }
        let orders = (self.opens == 0).then_some(&self.orders);
        let race = self.race(marking, self.turns, orders, self.opens, false);
        let (low, high) = race.interval(0);
        self.width.set(self.width.get() + high - low);
        // (what was looked at stands for the rest: a guess inside the interval, not its middle, which would pull each position
        // to 0 by how little of it was read)
        let seen = 1.0 - race.unseen;
        let odds = if seen > 0.0 {
            [race.chance(0), race.chance(1), race.open].map(|p| p / seen)
        } else {
            [0.0, 0.0, 1.0]
        };
        let mut memo = self.memo.borrow_mut();
        if memo.len() >= 200_000 {
            memo.clear();
        }
        memo.insert(key, odds);
        odds
    }

    /// For the record: what each side has left to do, how fast, how that speed may turn out, and who is first when.
    pub fn told(&self, marking: &Marking, turns: usize, draws: usize, opens: usize) -> Ir {
        let at = self.position(marking);
        let orders = (opens == 0).then(|| self.orders_of(draws));
        let race = self.race(marking, turns, orders.as_ref(), opens, true);
        let (low, high) = race.interval(0);
        let share = |x: f64| Ir::from((1000.0 * x).round() / 1000.0);
        let shares = |of: &[f64]| Ir::list(of.iter().map(|x| share(*x)).collect::<Vec<Ir>>());
        let given = race.given(at.first);
        let side = |s: usize| {
            let (seat, table) = (&at.seats[s], &at.tables[s]);
            let there =
                |c: &u8| seat.hand.contains(c) || seat.play.iter().any(|(card, _)| card == c);
            let missing = table.lines.iter().map(|line| {
                let left = line.needs.iter().filter(|need| {
                    !need.binned.iter().any(|c| seat.graveyard.contains(c))
                        && !need.ways.iter().any(|w| there(&w.card))
                });
                Ir::from(left.count() as i64)
            });
            let names = &self.sides[s].names;
            let hand = seat.hand.iter().map(|c| Ir::Str(names[usize::from(*c)]));
            let speed = race.speed[s].iter().map(|q| shares(q));
            let units = seat.units.iter();
            let units = units.map(|u| shares(&[u.body.power, u.body.toughness]));
            let mana: i64 = seat.sources.iter().map(|m| i64::from(m.made)).sum();
            ir!({
                "distance": at.seats[1 - s].life,
                "missing": Ir::list(missing.collect::<Vec<Ir>>()),
                "speed": Ir::list(speed.collect::<Vec<Ir>>()),
                "first": shares(&race.first[s]),
                "given": shares(&given[s]),
                "chance": share(race.chance(s)),
                "slows": share(race.slows[s]),
                "hidden": seat.hidden as i64,
                "hand": Ir::list(hand.collect::<Vec<Ir>>()),
                "mana": mana,
                "creatures": Ir::list(units.collect::<Vec<Ir>>()),
                "closed": !seat.locks.is_empty()
            })
        };
        ir!({
            "me": side(0), "opponent": side(1), "open": share(race.open), "first": at.first as i64,
            "turns": turns as i64, "draws": if opens == 0 { draws as i64 } else { 0 }, "error": share(race.error(0.05)),
            "played": race.plays as i64, "unseen": share(race.unseen), "interval": shares(&[low, high])
        })
    }

    /// The cards of a side as they are read at this position, for whoever checks the reading.
    pub fn cards(&self, marking: &Marking, side: usize) -> Ir {
        let at = self.position(marking);
        let cards = at.tables[side].cards.iter().enumerate();
        let cards = cards.map(|(i, c)| (self.sides[side].names[i], Ir::from(format!("{c:?}"))));
        let lines = at.tables[side].lines.iter();
        let lines = lines.map(|l| Ir::from(format!("{l:?}")));
        ir!({
            "cards": Ir::map(cards.collect::<Vec<_>>()),
            "lines": Ir::list(lines.collect::<Vec<Ir>>()),
            "seat": format!("{:?}", at.seats[side])
        })
    }
}
