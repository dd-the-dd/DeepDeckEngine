//! A position of the net as two `Seat`s, and the cards of both decks as `Card`s: what each does is read off the moves of the
//! net, never off its name. One way in for the opponent's cards: the `counts` given to `Reader::new`, its deck or what is
//! thought of it.
//!
//! Left out, and so worth nothing here: mana made once (rituals), abilities that take no life, the creatures a card makes besides
//! its strongest, a permanent that closes something while it is still held, planeswalkers, and any effect the net has not read.

use super::bits::Bits;
use super::duel::{
    Begins, Body, Brake, Card, Cost, Duel, Grown, Growth, Line, Lock, Need, Race, Seat, Source,
    Sweep, Table, Throw, Unit, Way, When,
};
use super::opened::{Hazard, in_turn};
use super::position::{Hidden, Position as Asked};
use super::routes::{self, Arrival, arrival, arrival_by_hand};
use super::search::Finished;
use crate::deck::cuts::{self, Answer, Cuts, Piece};
use crate::deck::deck_lines::{DeckLines, card_of_kind};
use crate::deck::win::{WinTargets, share};
use crate::search::turn_tree::{Contresort, contresort, filtre, noeuds};
use deepdeck_net::cards::cast_profile::parse_cost;
use deepdeck_net::kinds::{power_of, toughness_left};
use deepdeck_net::zones::{IN_PLAY_ZONES, KNOWN_DEPTH_CAP, STEPS, WUBRG, phase_place};
use deepdeck_net::{Expr, Family, Guard, Ir, Live, Map, Marking, Set, Sym, Transition, ir, sym};
use rustc_hash::FxHashMap;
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
    /// The permanents of its player that have to be there.
    reads: Vec<Sym>,
    /// What forbids it while it is there.
    guards: Vec<Guard>,
    /// The cards that can be the other ones it takes, by rank under 64.
    fits: u64,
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
    /// The same for damage: the kinds it can be dealt to, and how much it is as things stand.
    shots: Vec<Option<(Set<Sym>, Expr)>>,
    /// The places that say which card types its graveyard holds.
    type_places: Vec<Sym>,
    /// By card, the same for its other face, and what that costs.
    faces: Vec<Option<(Set<Sym>, Cost)>>,
    kind_names: Vec<Sym>,
    /// The lands of the other side its permanents destroy.
    wasted: Set<Sym>,
    /// By card, where the counters its sweep is measured by are, how many it comes with, and the mana of one more.
    levels: Vec<Option<(Sym, u8, u8)>>,
}

/// The other side's next turn as the routes read it: an estimate, to order moves and to say why.
#[derive(Clone, Debug)]
pub struct Threat {
    /// Its chance to win on it, and with only what is on the board.
    pub next: f64,
    pub board: f64,
    /// On the one after, given it has not.
    pub soon: f64,
    /// My chance to arrive first.
    pub value: Option<f64>,
    /// How I use what I have, and the mana left to answer.
    pub plan: String,
    pub left: f64,
}

/// One reading of a position.
pub struct Position {
    pub tables: [Table; 2],
    pub seats: [Seat; 2],
    pub first: usize,
    pub begins: Begins,
}

impl Position {
    /// Won less lost where both hands are named, each side planning on what it sees, by the precise estimate (`sure`) or the quick
    /// one. None: nothing was read.
    pub fn value(&self, sure: bool, shared: &routes::Shared) -> Option<f64> {
        let (tables, seats) = (self.tables.each_ref(), self.seats.each_ref());
        routes::both_blind(tables, seats, self.first, self.begins, sure, shared)
    }
}

pub struct Reader {
    net: Rc<Live>,
    sides: [Side; 2],
    /// By side, the rules of its cards, and what its counterspells counter.
    rules: [Map<Sym, Ir>; 2],
    counters: [Map<Sym, Contresort>; 2],
    says: FxHashMap<Sym, Says>,
    shared: routes::Shared,
}

/// A filter of permanents, for a card in play: what only a combat or a counter says is taken as so.
fn fits(card: &Ir, w: &Ir) -> bool {
    match w.kind() {
        "isAttacking" | "compare" => true,
        "or" => w.get("operands").items().iter().any(|x| fits(card, x)),
        "and" => w.get("operands").items().iter().all(|x| fits(card, x)),
        "not" => !fits(card, w.get("operand")),
        _ => filtre(card, w),
    }
}
fn price(mana_cost: &Ir) -> u8 {
    small(parse_cost(mana_cost).get("total").num().unwrap_or(0.0))
}

/// What a permanent does to the creatures of the other side by its rules: the net has no move for what only keeps one from
/// attacking. `bodies`: those creatures, by rank.
struct Grip {
    pins: Option<(Cost, u64)>,
    rent: u8,
    sweeps: Vec<Sweep>,
    /// The counter its sweep is measured by, how many it comes with, and the mana of one more.
    level: Option<(Sym, u8, u8)>,
}
fn grip(card: &Ir, bodies: &[(usize, &Ir)]) -> Grip {
    let mut out = Grip {
        pins: None,
        rent: 0,
        sweeps: vec![],
        level: None,
    };
    let rules = card.get("rules").items();
    let mask = |w: &Ir, also: &dyn Fn(&Ir) -> bool| {
        let of = bodies.iter().filter(|(_, c)| fits(c, w) && also(c));
        of.fold(0u64, |all, (i, _)| all | 1 << i)
    };
    let all = mask(&Ir::Null, &|_| true);
    for rule in rules {
        if rule.kind() == "staticAbility" {
            for given in noeuds(rule.get("modifiers"), &["grantTriggeredAbility"]) {
                let (of, ability) = (given.get("objects").get("where"), given.get("ability"));
                let dies = !noeuds(ability, &["destroyPermanent", "sacrificePermanent"]).is_empty();
                let turn = ability.get("event").kind() == "stepBegan";
                if of.kind() == "cardTypeContains" && mask(of, &|_| true) == all && dies && turn {
                    let paid = noeuds(ability, &["tryPayCost"]).into_iter();
                    let paid = paid.map(|p| price(p.get("cost").get("manaCost")));
                    out.rent = out.rent.saturating_add(paid.sum());
                }
            }
        }
        if rule.kind() != "activatedAbility" {
            continue;
        }
        let costs = rule.get("costs").items();
        let own = |c: &Ir, what: &str| c.get(what).kind() == "self";
        let taps = costs.iter().any(|c| c.kind() == "tap" && own(c, "object"));
        let goes = |c: &Ir| c.kind() == "sacrificePermanent" && own(c, "permanent");
        let known = |c: &Ir| c.kind() == "payMana" || c.kind() == "tap" && own(c, "object");
        if !costs.iter().all(|c| known(c) || goes(c)) {
            continue;
        }
        let mana: u8 = costs.iter().map(|c| price(c.get("manaCost"))).sum();
        let effects = rule.get("effects").items();
        let aimed = |e: &Ir, what: &str| e.get(what).kind() == "chosenTarget";
        let still = effects.iter().any(|e| match e.kind() {
            "preventDamage" => aimed(e, "recipient") && e.get("recipientAlsoSource").truthy(),
            "tapPermanent" => aimed(e, "permanent"),
            "returnToOwnersHand" => aimed(e, "object"),
            _ => false,
        });
        if still && taps && !costs.iter().any(goes) {
            let of = noeuds(rule.get("declaration"), &["chooseTargets"]);
            let of = of.first().map(|d| d.get("candidates").get("where"));
            let hits = of.map_or(0, |w| mask(w, &|_| true));
            if hits != 0 {
                let cost = Cost {
                    mana,
                    ..Cost::default()
                };
                out.pins = Some((cost, all & !hits));
            }
        }
        let each = effects
            .iter()
            .filter(|e| matches!(e.kind(), "destroyPermanent" | "exilePermanent"))
            .map(|e| e.get("permanent"))
            .find(|p| p.kind() == "eachPermanent");
        let Some(of) = each.map(|p| p.get("where")) else {
            continue;
        };
        let measured = noeuds(of, &["compare"]).into_iter().find(|c| {
            c.get("left").kind() == "manaValueOf"
                && c.get("right").kind() == "countCounters"
                && own(c.get("right"), "object")
        });
        let Some(measured) = measured else {
            let hits = mask(of, &|_| true);
            if hits != 0 && noeuds(of, &["compare"]).is_empty() {
                out.sweeps.push(Sweep {
                    mana,
                    hits,
                    ..Sweep::default()
                });
            }
            continue;
        };
        let counter = measured.get("right").get("counter").py_str();
        let puts = |r: &Ir, kind: &str| {
            let found = noeuds(r, &[kind]).into_iter();
            let found = found.filter(|p| p.get("counter").py_str() == counter);
            found.last().cloned()
        };
        let start = rules.iter().find_map(|r| puts(r, "putEnteringCounters"));
        let start = start.map_or(0, |p| {
            small(p.get("count").get("value").num().unwrap_or(0.0))
        });
        let more = rules
            .iter()
            .find(|r| r.kind() == "activatedAbility" && puts(r, "putCounters").is_some());
        let more = more.map(|r| {
            let costs = r.get("costs").items().iter();
            let xs = costs.map(|c| c.get("manaCost").py_str().matches("{X}").count());
            xs.sum::<usize>().max(1) as u8
        });
        for level in start..=start + if more.is_some() { 4 } else { 0 } {
            let hits = mask(of, &|c| price(c.get("manaCost")) == level);
            if hits != 0 {
                out.sweeps.push(Sweep {
                    mana,
                    before: more.unwrap_or(0) * (level - start),
                    level,
                    hits,
                });
            }
        }
        out.level = Some((Sym::from(counter), start, more.unwrap_or(0)));
    }
    out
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

/// What a move does once nothing answers it: its own arcs, or those of each move that resolves it. (what it gives, what it takes)
pub(crate) type Done = (Vec<(Sym, Expr)>, Vec<(Sym, Expr)>);
pub(crate) fn done(net: &Live, t: &Transition) -> Vec<Done> {
    let held = t.outputs.iter().find(|(p, _)| p.starts_with("held:"));
    let Some((held, _)) = held else {
        return vec![(t.outputs.to_vec(), t.inputs.to_vec())];
    };
    let ends = net.resolving(*held);
    let ends = ends.iter().map(|r| (r.outputs.to_vec(), r.inputs.to_vec()));
    ends.collect()
}

/// What a move that gives this leaves there, once all that follows by itself is done.
pub(crate) fn leaves(net: &Live, m: &Marking, arcs: &[(Sym, Expr)]) -> Marking {
    let mut out = m.clone();
    for (place, w) in arcs {
        if !place.starts_with("held:") && !place.starts_with("stack:") {
            out.add(*place, w.value(m));
        }
    }
    net.settle(&out)
}

/// The moves of the net tried on an empty table, to read what they leave there: what a card is once it is in play, and what
/// makes it grow, are the net's own answers.
struct Bench<'a> {
    net: &'a Live,
    q: Sym,
    kinds: &'a [Permanent],
    kind_names: &'a [Sym],
}

impl Bench<'_> {
    fn table(&self, deck: &Deck, names: &[Sym]) -> Marking {
        let mut m = Marking::default();
        for q in &self.net.players {
            m.set(sym!("startLife:{q}"), 20.0);
        }
        // (a library of one permanent card: what is put from it into the graveyard is known)
        let permanent = |n: &&Sym| {
            deck.cards.iter().any(|c| {
                c.get("name").py_str() == n.as_str() && {
                    let line = c.get("typeLine").text();
                    !line.contains("Instant") && !line.contains("Sorcery")
                }
            })
        };
        if let Some(name) = names.iter().find(permanent) {
            m.set(sym!("lib:{}", self.q), 40.0);
            m.set(sym!("lib:{}:{name}", self.q), 40.0);
        }
        m
    }
    fn with(&self, m: &Marking, arcs: &[(Sym, Expr)]) -> Marking {
        leaves(self.net, m, arcs)
    }
    /// The strongest body this card has in play there, what it has until end of turn left out.
    fn body(&self, m: &Marking, card: u8) -> Option<Body> {
        let mut best: Option<Body> = None;
        for (kind, name) in self.kinds.iter().zip(self.kind_names) {
            let Some((power, toughness)) = kind.size.filter(|_| kind.card == Some(card)) else {
                continue;
            };
            let q = self.q;
            if !IN_PLAY_ZONES
                .iter()
                .any(|z| m.at(sym!("{z}:{q}:{name}")) >= 1.0)
            {
                continue;
            }
            let brief = |what: &str| m.at(sym!("{what}:{q}:{name}"));
            let body = Body {
                power: (power.value(m) - brief("boostEot")).max(0.0),
                toughness: toughness.value(m) - brief("toughEot"),
                ..kind.body
            };
            if best.is_none_or(|b| body.power > b.power) {
                best = Some(body);
            }
        }
        best
    }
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
        // (a library to look into: how many cards a dig takes depends on it)
        let mut probe = Marking::default();
        probe.set(sym!("lib:{q}"), 40.0);
        let mut casts = vec![];
        let mut removes = vec![];
        let mut shots: Vec<Option<(Set<Sym>, Expr)>> = vec![];
        let mut faces = vec![];
        // (by card, what using it does: cast, or itself its own cost)
        let mut uses: Vec<Vec<Vec<(Sym, Expr)>>> = vec![];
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
            // (a face that is another card: cast from the same place of the hand)
            let mut face: Option<(Set<Sym>, Cost)> = None;
            for t in moves.iter().filter(|t| {
                t.is("cast") && t.card != Some(*name) && t.inputs.iter().any(|(p, _)| *p == held)
            }) {
                let all = done(net, t);
                let taken = all.iter().flat_map(|(_, ins)| ins).filter_map(|(p, _)| {
                    let kind = p.as_str().strip_prefix(format!("bf:{o}:").as_str())?;
                    Some(Sym::from(kind))
                });
                let taken: Vec<Sym> = taken.collect();
                if !taken.is_empty() {
                    let mut cost = Cost {
                        mana: small(
                            sum(&t.inputs, sym!("mana:{q}"), &empty)
                                + t.generic.map_or(0.0, |(_, w)| w.value(&empty)),
                        ),
                        ..Cost::default()
                    };
                    for (i, c) in WUBRG.chars().enumerate() {
                        cost.pips[i] = small(sum(&t.inputs, sym!("mana:{q}:{c}"), &empty));
                    }
                    let known = face.get_or_insert_with(|| (Set::default(), cost));
                    known.0.extend(taken);
                }
            }
            let yard = sym!("gy:{q}:{name}");
            let mut card = Card {
                returns: moves.iter().any(|t| {
                    t.is("cast")
                        && t.card == Some(*name)
                        && t.inputs.iter().any(|(p, _)| *p == yard)
                }),
                land: own.iter().any(|t| t.is("land")),
                ..Card::default()
            };
            let mut ways: Vec<Cast> = vec![];
            let mut gone: Set<Sym> = Set::default();
            let mut upto: f64 = 0.0;
            let mut shot: Option<(Set<Sym>, Expr)> = None;
            let mut used: Vec<Vec<(Sym, Expr)>> = vec![];
            let mut enters_tapped = !own.is_empty();
            let did = own
                .iter()
                .flat_map(|t| done(net, t).into_iter().map(move |d| (t, d)));
            for (t, (outputs, inputs)) in did {
                // what it does, with what its triggers do as it comes
                let mut arcs: Vec<(Sym, Expr)> = outputs.clone();
                for (p, _) in &outputs {
                    // (another permanent's trigger is not this card's doing, and that permanent may not be there)
                    if let Some(trigger) = triggers.get(p).and_then(|all| {
                        all.iter()
                            .filter(|t| t.card == Some(*name))
                            .max_by_key(|t| (t.outputs.len(), std::cmp::Reverse(t.id)))
                    }) {
                        arcs.extend(trigger.outputs.iter().copied());
                    }
                }
                if used.is_empty() {
                    used.push(outputs.clone());
                }
                let at_most = |place: Sym| sum(&arcs, place, &empty);
                card.bins |= at_most(sym!("gy:{q}:{name}")) > 0.0;
                card.burn = card.burn.max(at_most(sym!("lifeLost:{o}")));
                card.gain = card.gain.max(at_most(sym!("lifeGained:{q}")));
                card.draws = card.draws.max(small(at_most(sym!("drawReq:{q}"))));
                let looks = format!("lookReq:{q}:");
                let looks = arcs.iter().filter(|(p, _)| p.starts_with(&looks));
                let looks: f64 = looks.map(|(_, w)| w.value(&empty)).sum();
                // (so many looked at, some of them taken)
                let digs = |zone: &str| {
                    let from = format!("{zone}:{q}:");
                    let of = arcs.iter().filter(|(p, _)| p.starts_with(&from));
                    of.map(|(_, w)| w.value(&probe)).sum::<f64>()
                };
                card.draws = card.draws.max(small(digs("digReq")));
                let looks = looks + digs("digLeft");
                card.sees = card.sees.max(small(at_most(sym!("drawReq:{q}")) + looks));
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
                let from = sum(&inputs, library, &empty) - at_most(library);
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
                        let known = shot.get_or_insert_with(|| (Set::default(), *w));
                        known.0.insert(kind);
                        if w.value(&empty) > known.1.value(&empty) {
                            known.1 = *w;
                        }
                    }
                    if o == *side && zone == "toughEot" {
                        upto = upto.max(-w.value(&empty));
                    }
                }
                for (place, _) in &inputs {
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
                        lands: small(sum(&t.inputs, sym!("lands:{q}"), &empty)),
                        ..Cost::default()
                    };
                    for (i, c) in WUBRG.chars().enumerate() {
                        cost.pips[i] = small(sum(&t.inputs, sym!("mana:{q}:{c}"), &empty));
                    }
                    let helps = |p: &Sym| p.starts_with("cvk:");
                    let arcs = t.inputs.iter().filter(|(p, _)| helps(p));
                    cost.creatures = small(arcs.map(|(_, w)| w.value(&empty)).sum());
                    // (cards of the graveyard pay too, named after the creature they make when it counts them)
                    let delved = format!("delveReq:{q}");
                    let cards = t.outputs.iter().filter(|(p, _)| p.starts_with(&delved));
                    let cards: f64 = cards.map(|(_, w)| w.value(&empty)).sum();
                    cost.helpers = cost.creatures + small(cards);
                    let mine = |p: &Sym| {
                        IN_PLAY_ZONES
                            .iter()
                            .any(|z| p.starts_with(&format!("{z}:{q}:")))
                    };
                    let reads = t.reads.iter().map(|(p, _)| *p).filter(mine);
                    let reads: Vec<Sym> = reads.collect();
                    let guards: Vec<Guard> = t
                        .guards
                        .iter()
                        .filter(|g| g.family == Family::Prohibition)
                        .copied()
                        .collect();
                    let generic = t.generic.map(|(_, w)| w);
                    // (the cards it may take from the hand: those the move names, and those it says fit)
                    let from = format!("hand:{q}:");
                    let named = t.inputs.iter().filter_map(|(p, w)| {
                        let card = Sym::from(p.as_str().strip_prefix(from.as_str())?);
                        (card != *name || w.value(&empty) > 1.0).then_some(card)
                    });
                    let told = t.told("fits").items().iter().filter_map(Ir::sym);
                    let of = named.chain(told).filter_map(|c| rank.get(&c).copied());
                    let fits = of.filter(|c| *c < 64).fold(0u64, |all, c| all | 1 << c);
                    let same = ways.iter_mut().find(|w| {
                        w.cost == cost
                            && w.generic == generic
                            && w.guards == guards
                            && w.reads == reads
                    });
                    match same {
                        Some(way) => way.fits |= fits,
                        None => ways.push(Cast {
                            cost,
                            generic,
                            reads,
                            guards,
                            fits,
                        }),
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
            let body = |k: &Sym| net.kinds.contains_key(&(o, *k));
            card.sends = face
                .as_ref()
                .filter(|(of, _)| of.iter().any(body))
                .map(|(_, c)| *c);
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
            // what it does as its own cost: a land that finds one, an artifact that draws
            for t in moves.iter().filter(|t| {
                t.is("activate")
                    && t.card == Some(*name)
                    && t.inputs.iter().any(|(p, _)| *p == sym!("bf:{q}:{name}"))
                    && !t
                        .inputs
                        .iter()
                        .any(|(p, _)| p.starts_with(&format!("bf:{o}:")))
            }) {
                for (outputs, _) in done(net, t) {
                    if !outputs.iter().any(|(p, _)| *p == yard) {
                        continue;
                    }
                    card.bins = true;
                    let free =
                        t.generic.is_none() && sum(&t.inputs, sym!("mana:{q}"), &empty) <= 0.0;
                    let then = outputs.iter().filter_map(|(p, _)| triggers.get(p)?.first());
                    let then: f64 = then
                        .map(|t| sum(&t.outputs, sym!("drawReq:{q}"), &empty))
                        .sum();
                    let drawn = small(then + sum(&outputs, sym!("drawReq:{q}"), &empty));
                    if free && drawn > 0 {
                        card.draws = card.draws.max(drawn);
                        card.sees = card.sees.max(drawn);
                    }
                    if used.len() < 2 {
                        used.push(outputs);
                    }
                }
            }
            // (one of my other cards, brought there from the library or the hand)
            let fills = |t: &&Transition| {
                let of = |zone: &str| format!("{zone}:{q}:");
                let from = [of("lib"), of("hand")];
                let comes = |p: &Sym| {
                    from.iter().any(|z| {
                        p.strip_prefix(z.as_str())
                            .is_some_and(|c| c != name.as_str())
                    })
                };
                t.card == Some(*name)
                    && t.inputs.iter().any(|(p, _)| comes(p))
                    && t.outputs.iter().any(|(p, _)| p.starts_with(&of("gy")))
            };
            let entered = |t: &&Transition| {
                let place = t.inputs.iter().find(|(p, _)| p.starts_with("trig:"));
                place.is_some_and(|(place, _)| {
                    let mut from = moves
                        .iter()
                        .filter(|m| m.outputs.iter().any(|(p, _)| p == place));
                    from.all(|m| m.is("cast") || m.card != Some(*name))
                })
            };
            let mut filling = moves.iter().map(|t| &**t).filter(fills).peekable();
            card.spent = filling.peek().is_some()
                && filling.all(|t| entered(&t))
                && !moves.iter().any(|t| {
                    let asks = |p: &Sym| p.contains("Req:") && !p.starts_with("mana");
                    t.is("activate")
                        && t.card == Some(*name)
                        && t.outputs.iter().any(|(p, _)| asks(p))
                });
            table.cards.push(card);
            casts.push(ways);
            removes.push(gone);
            shots.push(shot);
            uses.push(used);
            faces.push(face);
        }
        let type_places: Vec<Sym> = net.places_from(&format!("gyHas:{q}:"));
        {
            let bench = Bench {
                net,
                q,
                kinds: &kinds,
                kind_names: &kind_names,
            };
            Self::grows(&bench, deck, &names, &type_places, &uses, &mut table);
        }
        // a card that turns over when one of these is on top of the library
        for t in moves
            .iter()
            .filter(|t| t.outputs.iter().any(|(p, _)| p.starts_with("turns:")))
        {
            let turned = t.outputs.iter().find(|(p, _)| p.starts_with("turns:"));
            let shown = t.reads.iter().chain(t.inputs.iter()).find_map(|(p, _)| {
                let card = p.as_str().strip_prefix(format!("lib:{q}:").as_str())?;
                rank.get(&Sym::from(card)).filter(|c| **c < 64)
            });
            let (Some((place, _)), Some(shown)) = (turned, shown) else {
                continue;
            };
            let Some(at) = place
                .as_str()
                .strip_prefix(format!("turns:{q}:").as_str())
                .map(Sym::from)
                .and_then(|c| rank.get(&c))
            else {
                continue;
            };
            let after = moves
                .iter()
                .filter(|m| m.inputs.iter().any(|(p, _)| p == place))
                .find_map(|m| m.told("turnsOver").sym());
            let Some(body) = after.and_then(body_of) else {
                continue;
            };
            let known = &mut table.cards[usize::from(*at)];
            let before = match known.grown {
                Some(Grown {
                    when: When::Top(mask),
                    ..
                }) => mask,
                _ => 0,
            };
            known.grown = Some(Grown {
                body,
                when: When::Top(before | 1 << shown),
            });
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
                                passing: need
                                    .ways
                                    .iter()
                                    .filter(|w| {
                                        !need.binned.is_empty() && !need.binned.contains(&w.card)
                                    })
                                    .filter_map(|w| rank.get(&w.card).copied())
                                    .filter(|c| table.cards[usize::from(*c)].spent)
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
        Self::throws(q, &moves, &names, &uses, &mut table);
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
            shots,
            type_places,
            faces,
            kind_names,
            wasted,
            levels: vec![],
        }
    }

    /// By card, which cards that a line wants in the graveyard it can put there, from the hand or from play.
    fn throws(
        q: Sym,
        moves: &[Move],
        names: &[Sym],
        uses: &[Vec<Vec<(Sym, Expr)>>],
        table: &mut Table,
    ) {
        let needs = table.lines.iter().flat_map(|l| &l.needs);
        let wanted: Set<u8> = needs.flat_map(|n| n.binned.iter().copied()).collect();
        let places = |card: u8| {
            let name = names[usize::from(card)];
            ["hand", "bf", "gy"].map(|zone| sym!("{zone}:{q}:{name}"))
        };
        let wanted: Vec<(u8, [Sym; 3])> = wanted.into_iter().map(|c| (c, places(c))).collect();
        if wanted.is_empty() {
            return;
        }
        let empty = Marking::default();
        let rank: Map<Sym, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let yard: Map<Sym, usize> = (0..names.len().min(64))
            .map(|c| (places(c as u8)[2], c))
            .collect();
        for t in moves {
            let Some(at) = t.card.and_then(|c| rank.get(&c)).copied() else {
                continue;
            };
            let gets = |p: Sym| t.inputs.iter().any(|(i, _)| *i == p);
            let found = wanted.iter().find_map(|(card, [hand, play, yard])| {
                let from_play = gets(*play);
                let moved = usize::from(*card) != at && (gets(*hand) || from_play);
                (moved && t.outputs.iter().any(|(p, _)| p == yard)).then_some((*card, from_play))
            });
            let Some((card, from_play)) = found else {
                continue;
            };
            // (once it is there itself, or as it comes from the hand)
            let there = (t.is("activate") || t.is("mana")) && gets(places(at as u8)[1]);
            let comes = uses[at]
                .first()
                .is_some_and(|did| did.iter().any(|(p, _)| p.starts_with("trig:") && gets(*p)));
            if !there && !comes {
                continue;
            }
            let with = t.inputs.iter().filter_map(|(p, _)| yard.get(p));
            let with = with.fold(0u64, |all, c| all | 1 << c);
            let mana = small(
                sum(&t.inputs, sym!("mana:{q}"), &empty)
                    + t.generic.map_or(0.0, |(_, w)| w.value(&empty)),
            );
            let known = &mut table.cards[at].throws;
            let same = known
                .iter_mut()
                .find(|k| (k.card, k.from_play) == (card, from_play));
            match same {
                // (it asks for nothing one way: that one)
                Some(k) if k.with == 0 || with == 0 => {
                    k.mana = if (k.with == 0) == (with == 0) {
                        k.mana.min(mana)
                    } else if with == 0 {
                        mana
                    } else {
                        k.mana
                    };
                    k.with = 0;
                }
                Some(k) => (k.mana, k.with) = (k.mana.min(mana), k.with | with),
                None => known.push(Throw {
                    card,
                    mana,
                    from_play,
                    with,
                }),
            }
        }
    }

    /// The body each creature has as it comes, how it grows and what for: tried on the net, card by card.
    fn grows(
        bench: &Bench,
        deck: &Deck,
        names: &[Sym],
        type_places: &[Sym],
        uses: &[Vec<Vec<(Sym, Expr)>>],
        table: &mut Table,
    ) {
        let q = bench.q;
        let start = bench.table(deck, names);
        let binned = |m: &Marking, name: &Sym| {
            let mut out = m.clone();
            out.add(sym!("gy:{q}:{name}"), 1.0);
            out.add(sym!("gy:{q}"), 1.0);
            bench.net.settle(&out)
        };
        let types = |m: &Marking| {
            let of = type_places.iter().take(16).enumerate();
            of.filter(|(_, p)| m.at(**p) >= 1.0)
                .fold(0u16, |all, (i, _)| all | 1 << i)
        };
        // (one card for each type still missing)
        let mut fills: Vec<Sym> = vec![];
        let mut seen = 0u16;
        for (at, name) in names.iter().enumerate() {
            table.cards[at].types = types(&binned(&Marking::default(), name));
            if table.cards[at].types & !seen != 0 {
                seen |= table.cards[at].types;
                fills.push(*name);
            }
        }
        for at in 0..names.len() {
            let Some(first) = uses[at].first() else {
                continue;
            };
            let there = bench.with(&start, first);
            // (its own cards put there as it comes; itself is not one of them)
            let yard = sym!("gy:{q}");
            let own = f64::from(u8::from(
                table.cards[at].bins && table.cards[at].body.is_none(),
            ));
            let mills = small(there.at(yard) - own);
            table.cards[at].mills = table.cards[at].mills.max(mills);
            let card = at as u8;
            let Some(body) = bench.body(&there, card).filter(|_| !table.cards[at].land) else {
                continue;
            };
            table.cards[at].body = Some(body);
            let mut full = there.clone();
            for name in &fills {
                full = binned(&full, name);
                let Some(after) = bench.body(&full, card) else {
                    break;
                };
                if after.power > body.power || after.flies && !body.flies {
                    table.cards[at].grown = Some(Grown {
                        body: after,
                        when: When::Types(types(&full).count_ones() as u8),
                    });
                    break;
                }
            }
            // (the net exiles what a closed graveyard gets only once it is there: it still grows by it, so what grows as
            // cards arrive there is told by those cards)
            let feeds_yard = |after: &Marking| after.at(yard) > there.at(yard);
            let more = |m: &Marking, arcs: &[(Sym, Expr)]| {
                let after = bench.with(m, arcs);
                let power = |m: &Marking| bench.body(m, card).map_or(0.0, |b| b.power);
                (power(&after) - power(m), after)
            };
            let mut growth: Option<Growth> = None;
            for (by, arcs) in uses.iter().enumerate().take(64) {
                // (what its own arrival does was read with it)
                let feeds = arcs.iter().filter(|_| by != at);
                let feeds = feeds.filter(|a| more(&there, a).0 > 0.0);
                let Some(arcs) = feeds.last() else { continue };
                let known = growth.get_or_insert_with(|| {
                    let (each, mut m) = more(&there, arcs);
                    for _ in 0..12 {
                        let (gain, next) = more(&m, arcs);
                        if gain <= 0.0 {
                            break;
                        }
                        m = next;
                    }
                    Growth {
                        by: 0,
                        each,
                        to: bench.body(&m, card).map_or(body.power, |b| b.power),
                        yard: feeds_yard(&more(&there, arcs).1),
                    }
                });
                known.by |= 1 << by;
            }
            table.cards[at].grows = growth;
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
    pub fn new(net: Rc<Live>, me: Sym, decks: [&Deck; 2]) -> Self {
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
        let rules = decks.map(|deck| {
            let named = |c: &Ir| (Sym::from(c.get("name").py_str()), c.clone());
            deck.cards.iter().map(named).collect::<Map<Sym, Ir>>()
        });
        let counters = rules.each_ref().map(|all| {
            let found = all.iter().filter_map(|(n, c)| Some((*n, contresort(c)?)));
            found.collect::<Map<Sym, Contresort>>()
        });
        // what an answer cannot take, by card of the other side
        for s in 0..2 {
            // ("counter target spell if it's blue")
            let only = sides[s].names.iter().map(|name| {
                let rules = rules[s].get(name).map(|c| c.get("rules"));
                let when = rules.map_or(vec![], |r| noeuds(r, &["conditional"]));
                let when = when.into_iter().filter(|c| {
                    c.get("condition").kind() == "objectMatchesFilter"
                        && !noeuds(c.get("then"), &["counterSpell", "counterStackObject"])
                            .is_empty()
                });
                let when = when.map(|c| c.get("condition").get("where").clone());
                when.collect::<Vec<Ir>>()
            });
            let only: Vec<Vec<Ir>> = only.collect();
            for at in 0..sides[s].names.len() {
                let (own, other) = (&sides[s], &sides[1 - s]);
                let counter = counters[s].get(&own.names[at]);
                let hits = |card: usize| {
                    let of = other.kinds.iter().zip(&other.kind_names);
                    let mut of = of.filter(|(k, _)| k.card == Some(card as u8));
                    let shot = own.shots[at].as_ref();
                    of.any(|(_, n)| {
                        own.removes[at].contains(n) || shot.is_some_and(|(all, _)| all.contains(n))
                    })
                };
                let bodies = other.table.cards.iter().enumerate().take(64);
                let misses = bodies.filter(|(i, card)| match own.table.cards[at].brake {
                    Some(Brake::Counter { .. }) => counter.is_some_and(|by| {
                        let rules = rules[1 - s].get(&other.names[*i]);
                        rules.is_some_and(|rules| {
                            // (what it may aim at, and what it does something to)
                            !filtre(rules, &by.ou) || !only[at].iter().all(|w| filtre(rules, w))
                        })
                    }),
                    Some(Brake::Kill { .. }) => card.body.is_some() && !hits(*i),
                    _ => false,
                });
                let misses = misses.fold(0u64, |all, (i, _)| all | 1 << i);
                sides[s].table.cards[at].misses = misses;
            }
        }
        // what holds the creatures of the other side
        for s in 0..2 {
            let other = &sides[1 - s];
            let bodies = other.table.cards.iter().enumerate().take(64);
            let bodies = bodies.filter(|(_, c)| c.body.is_some());
            let bodies: Vec<(usize, &Ir)> = bodies
                .filter_map(|(i, _)| Some((i, rules[1 - s].get(&other.names[i])?)))
                .collect();
            let grips = sides[s].names.iter().map(|n| rules[s].get(n));
            let grips: Vec<Option<Grip>> = grips.map(|c| Some(grip(c?, &bodies))).collect();
            let side = &mut sides[s];
            for (at, found) in grips.into_iter().enumerate() {
                let card = &mut side.table.cards[at];
                let found = found.filter(|_| card.stays);
                side.levels.push(found.as_ref().and_then(|f| {
                    let (counter, start, each) = f.level?;
                    let (q, name) = (side.q, side.names[at]);
                    Some((sym!("pctr:{q}:{name}:{counter}"), start, each))
                }));
                if let Some(found) = found {
                    card.pins = found.pins.filter(|_| card.ties.is_none());
                    (card.rent, card.sweeps) = (found.rent, found.sweeps);
                }
            }
        }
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
        Self {
            net,
            sides,
            rules,
            counters,
            says,
            shared: routes::Shared::default(),
        }
    }
    pub fn position(&self, marking: &Marking) -> Position {
        let mut seats = [Seat::default(), Seat::default()];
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
                    let sure = i64::from(copies);
                    named[s] += sure;
                    out[s][usize::from(card)] -= sure;
                    seats[s].hand.extend((0..sure).map(|_| card));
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
            // (an empty library holds nothing, whatever the list says)
            seat.pool = if known > 0 || seat.library == 0 {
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
            let held = side.type_places.iter().take(16).enumerate();
            let held = held.filter(|(_, p)| marking.at(**p) >= 1.0);
            seat.types = held.fold(0, |all, (i, _)| all | 1 << i);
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
                // (damage that depends on what is there: as things stand)
                if let (Some(Brake::Kill { .. }), Some((_, w))) = (card.brake, &side.shots[at]) {
                    card.brake = Some(Brake::Kill {
                        upto: w.value(marking),
                    });
                }
                // (what already grew on it)
                if let Some((place, start, each)) = side.levels[at] {
                    let now = small(marking.at(place)).max(start);
                    card.sweeps.retain(|s| s.level >= now);
                    for sweep in &mut card.sweeps {
                        sweep.before = each * (sweep.level - now);
                    }
                }
                let price = |way: &Cast| {
                    let forbidden = !way.guards.iter().all(|g| g.holds(marking))
                        || way.reads.iter().any(|p| marking.at(*p) < 1.0);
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
                        // (of the ways creatures and graveyard pay, the one that asks the fewest creatures)
                        (c.mana == NEVER, cards, c.mana, c.life, c.creatures)
                    })
                    .unwrap_or(Cost {
                        mana: if card.land { 0 } else { NEVER },
                        ..Cost::default()
                    });
                (card.fits, card.full) = (0, None);
                if card.cost.others > 0 {
                    let ways = side.casts[at].iter();
                    let taking = ways.clone().filter(|w| w.cost.others > 0);
                    card.fits = taking.fold(0, |all, w| all | w.fits);
                    let mana = ways.map(price).filter(|c| c.others == 0 && c.mana < NEVER);
                    card.full = mana.min_by_key(|c| c.mana);
                }
                let closes = |of: &Set<Sym>| {
                    closers.iter().any(|(owner, kind)| {
                        *owner != s
                            && of.contains(&self.sides[*owner].kind_names[usize::from(*kind)])
                    })
                };
                let face = side.faces[at].as_ref();
                card.face = face.filter(|(of, _)| closes(of)).map(|(_, cost)| *cost);
                card.opens = card.face.is_some()
                    || closers.iter().any(|(owner, kind)| {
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

    fn duel(at: &Position, turns: usize) -> Duel<'_> {
        Duel {
            tables: [&at.tables[0], &at.tables[1]],
            seats: [&at.seats[0], &at.seats[1]],
            first: at.first,
            begins: at.begins,
            turns,
        }
    }

    /// Each draw at its own probability, `opens` turns played.
    pub fn race(&self, marking: &Marking, turns: usize, opens: usize) -> Race {
        Self::duel(&self.position(marking), turns).opened(opens, 0.0)
    }

    /// The hazards of both sides, mine first, and whether I lead.
    pub fn hazards(&self, marking: &Marking, turns: usize, opens: usize) -> ([Hazard; 2], bool) {
        let at = self.position(marking);
        let duel = Self::duel(&at, turns);
        ([0, 1].map(|q| duel.alone(q, opens)), at.first == 0)
    }

    /// Who arrives first, from what the routes of each side still need: an estimate, what is not read kept apart.
    pub fn stands(&self, at: &Finished) -> Arrival {
        self.arrival(at.marking(), false)
    }
    /// `shown`: the other side sees my hand; off: it plans on the cards I may hold.
    pub fn arrival(&self, marking: &Marking, shown: bool) -> Arrival {
        let at = self.position(marking);
        let (tables, seats) = ([&at.tables[0], &at.tables[1]], [&at.seats[0], &at.seats[1]]);
        arrival(tables, seats, at.first, at.begins, shown)
    }
    /// What the other side may do in its next turn, and who arrives first then.
    pub fn threat(&self, marking: &Marking) -> Threat {
        let shown = false;
        let at = self.position(marking);
        let (tables, seats) = ([&at.tables[0], &at.tables[1]], [&at.seats[0], &at.seats[1]]);
        let found = arrival(tables, seats, at.first, at.begins, shown);
        let both = routes::told(tables, seats, at.first, at.begins, shown);
        // (its creatures and nothing else)
        let bare = Seat {
            hand: vec![],
            hidden: 0,
            pool: vec![0; seats[1].pool.len()],
            ..seats[1].clone()
        };
        let board = routes::told(tables, [seats[0], &bare], at.first, at.begins, shown);
        let made = |of: &Seat| of.ready.iter().map(|s| f64::from(s.made)).sum();
        Threat {
            next: both[1].hazards[0],
            board: board[1].hazards[0],
            soon: both[1].hazards[1],
            value: found.value(),
            plan: both[0].plan.clone(),
            left: made(&at.seats[0]),
        }
    }
    /// `Position::value`, there.
    pub fn hidden_value(&self, at: &Finished, sure: bool) -> Option<f64> {
        self.position(at.marking()).value(sure, &self.shared)
    }
    /// The same number for two positions between which the estimate makes no difference: it reads nothing else of them.
    pub fn reading(&self, marking: &Marking) -> u64 {
        let at = self.position(marking);
        super::bits::key(&|into| ((&at.tables, &at.seats), (at.first, at.begins)).bits(into))
    }
    /// For the record: the same with each side's hazards, and what reading it cost, the position apart.
    /// `hands`: their hidden hand read as each hand it can be as well, when there are no more of them than that.
    /// `apart`: so many ways to draw told apart, a side's threats and the other's answers.
    pub fn arrival_told(
        &self,
        marking: &Marking,
        shown: bool,
        apart: Option<(usize, usize)>,
        hands: usize,
    ) -> Ir {
        let began = std::time::Instant::now();
        let at = self.position(marking);
        let read = began.elapsed().as_secs_f64();
        let (tables, seats) = ([&at.tables[0], &at.tables[1]], [&at.seats[0], &at.seats[1]]);
        let began = std::time::Instant::now();
        let mut found = arrival(tables, seats, at.first, at.begins, shown);
        let mut took = began.elapsed().as_secs_f64();
        let share = |x: f64| Ir::from((1e4 * x).round() / 1e4);
        let mut both = routes::told(tables, seats, at.first, at.begins, shown);
        if let Some(apart) = apart {
            let began = std::time::Instant::now();
            (found, both) = routes::told_apart(tables, seats, at.first, at.begins, shown, apart);
            took = began.elapsed().as_secs_f64();
        }
        let side = |q: usize| {
            let plan = &both[q].plan;
            let chances = both[q].hazards.iter().map(|x| share(*x));
            // (the chance to have arrived by each renewal: what a chance to win near 0 or 1 hides)
            let by = both[q].by().into_iter().map(share);
            let unread = (0..tables[q].cards.len()).filter(|c| routes::silent(tables[q], *c));
            let unread = unread.map(|c| Ir::Str(self.sides[q].names[c]));
            ir!({"h": Ir::list(chances.collect::<Vec<Ir>>()), "plan": plan.as_str(),
                "arrives": Ir::list(by.collect::<Vec<Ir>>()),
                "silent": Ir::list(unread.collect::<Vec<Ir>>())})
        };
        let began = std::time::Instant::now();
        let by_hand = (hands > 0)
            .then(|| arrival_by_hand(tables, seats, at.first, at.begins, shown, hands))
            .flatten();
        let by_hand = by_hand.map_or(Ir::Null, |(found, n)| {
            ir!({"value": found.value().map_or(Ir::Null, share), "hands": n as i64,
                "micros": 1e6 * began.elapsed().as_secs_f64()})
        });
        ir!({"byHand": by_hand, "win": share(found.mine), "lose": share(found.theirs), "unread": share(found.unread),
            "value": found.value().map_or(Ir::Null, share), "mine": side(0), "theirs": side(1),
            "leads": at.first == 0, "readMicros": 1e6 * read, "leafMicros": 1e6 * took})
    }

    /// For the record: both hazards, and what they say together.
    pub fn hazards_told(&self, marking: &Marking, turns: usize, opens: usize) -> Ir {
        let (both, leads) = self.hazards(marking, turns, opens);
        let list = |of: &[f64]| {
            Ir::list(
                of.iter()
                    .map(|x| Ir::from((1e4 * x).round() / 1e4))
                    .collect::<Vec<_>>(),
            )
        };
        let one = |h: &Hazard| {
            ir!({"h": list(&h.chances), "first": list(&h.first), "reached": list(&h.reached), "unseen": h.unseen,
                "plays": h.plays as i64})
        };
        let [mine, theirs] = &both;
        let (me, it, neither) = if leads {
            in_turn(&mine.chances, &theirs.chances)
        } else {
            let (it, me, neither) = in_turn(&theirs.chances, &mine.chances);
            (me, it, neither)
        };
        ir!({"mine": one(mine), "theirs": one(theirs), "leads": leads, "win": me, "lose": it, "neither": neither})
    }

    pub fn counter(&self, side: usize, card: Sym) -> Option<&Contresort> {
        self.counters[side].get(&card)
    }
    /// Whether this counterspell of `side` can stop this spell of the other side.
    pub fn stops(&self, side: usize, by: &Contresort, spell: &Transition, m: &Marking) -> bool {
        let (Some(owner), Some(card)) = (spell.side, spell.card) else {
            return false;
        };
        let none = Ir::Null;
        let rules = self.rules[1 - side].get(&card).unwrap_or(&none);
        let safe = self.net.uncounterable.iter().any(|u| {
            u.side == owner
                && u.card.is_none_or(|own| own == card)
                && u.place.is_none_or(|p| m.at(p) >= 1.0)
                && (u.card.is_some() || filtre(rules, &u.where_))
        });
        spell.is("cast") && filtre(rules, &by.ou) && !safe
    }
    /// All that the cards of `side` take away from those of the other one.
    pub fn cuts(&self, side: usize) -> Cuts {
        let (own, other) = (&self.sides[side], &self.sides[1 - side]);
        let none = &Ir::Null;
        let cards = own.names.iter().zip(&own.table.cards);
        let answers = cards.map(|(name, card)| Answer {
            name: *name,
            rules: self.rules[side].get(name).unwrap_or(none),

            stays: card.stays || card.land || card.body.is_some(),
            counter: self.counters[side].get(name),
            misses: {
                let all = other.names.iter().enumerate().take(64);
                let missed = all.filter(|(i, _)| card.misses >> i & 1 == 1);
                missed.map(|(_, name)| *name).collect()
            },
            holds: card.pins.map_or(vec![], |(_, spared)| {
                let bodies = other.table.cards.iter().enumerate().take(64);
                let held = bodies.filter(|(i, c)| c.body.is_some() && spared >> i & 1 == 0);
                held.map(|(i, _)| other.names[i]).collect()
            }),
            rent: card.rent,
        });
        let grown = |i: usize| {
            let kinds = other.kinds.iter().filter(|k| k.card == Some(i as u8));
            kinds.map(|k| k.body.toughness).fold(0.0, f64::max)
        };
        let cards = other.names.iter().zip(&other.table.cards).enumerate();
        let pieces = cards.map(|(i, (name, card))| Piece {
            name: *name,
            rules: self.rules[1 - side].get(name).unwrap_or(none),
            hurts: card.body.is_some() || card.burn > 0.0,
            toughness: card.body.map(|b| {
                let most = card.grows.map_or(0.0, |g| g.to);
                let most = most.max(card.grown.map_or(0.0, |g| g.body.toughness));
                (b.toughness, b.toughness.max(most).max(grown(i)))
            }),
        });
        let mut bare = Marking::default();
        for q in &self.net.players {
            bare.set(sym!("startLife:{q}"), 20.0);
            bare.set(sym!("life:{q}"), 20.0);
        }
        let stops = |by: &Answer, spell: &Transition| {
            by.counter
                .is_some_and(|c| self.stops(side, c, spell, &bare))
        };
        let players = [own.q, other.q];
        cuts::read(
            &self.net,
            players,
            answers.collect(),
            pieces.collect(),
            &bare,
            &stops,
        )
    }
    pub fn player(&self, side: usize) -> Sym {
        self.sides[side].q
    }
    /// The position as the search takes it: their hand counted, mine shown to them.
    pub fn asked(&self, marking: &Marking) -> Asked {
        let hidden = self.position(marking).seats[1].hidden;
        Asked {
            seen: marking.clone(),
            theirs: Hidden::Counted {
                cards: hidden,
                among: self.unseen(marking),
            },
            mine: Hidden::Shown,
        }
    }
    /// The other side's cards nobody has seen, its hidden hand and its library together.
    pub fn unseen(&self, marking: &Marking) -> Vec<(Sym, u8)> {
        let pool = self.position(marking).seats[1].pool.clone();
        let names = self.sides[1].names.iter().copied();
        names.zip(pool).filter(|(_, n)| *n > 0).collect()
    }
    /// The cards of a side a line needs in its graveyard, or that are cast from there: the estimate tells each from the others.
    pub fn returned(&self, side: usize) -> Vec<Sym> {
        let of = &self.sides[side];
        let needs = of.table.lines.iter().flat_map(|line| &line.needs);
        let binned: Vec<u8> = needs.flat_map(|need| need.binned.clone()).collect();
        let cards = of.names.iter().zip(&of.table.cards).enumerate();
        let kept = cards.filter(|(k, (_, card))| card.returns || binned.contains(&(*k as u8)));
        kept.map(|(_, (name, _))| *name).collect()
    }
    /// The types of a card of this side, as its type line has them.
    pub fn types(&self, side: usize, card: Sym) -> String {
        let line = self.rules[side]
            .get(&card)
            .map(|c| c.get("typeLine").text());
        let line = line.unwrap_or_default();
        let types = line.split('—').next().unwrap_or("").split_whitespace();
        let types = types.filter(|t| !matches!(*t, "Legendary" | "Basic" | "Snow"));
        types.collect::<Vec<_>>().join(" ")
    }
    /// The cards a line of this side needs.
    pub fn planned(&self, side: usize) -> Set<Sym> {
        let of = &self.sides[side];
        let needs = of.table.lines.iter().flat_map(|line| &line.needs);
        let ways = needs.flat_map(|need| &need.ways);
        ways.map(|way| of.names[usize::from(way.card)]).collect()
    }
    /// What a card of this side is there for, first of all.
    pub fn role(&self, side: usize, card: Sym) -> &'static str {
        let of = &self.sides[side];
        let Some(at) = of.names.iter().position(|name| *name == card) else {
            return "other";
        };
        match &of.table.cards[at] {
            card if card.land => "land",
            card if card.body.is_some() => "creature",
            card if card.burn > 0.0 => "burn",
            card if card.brake.is_some() || !of.removes[at].is_empty() => "answer",
            _ => "other",
        }
    }
    pub fn names(&self, side: usize) -> &[Sym] {
        &self.sides[side].names
    }

    /// For the record: what each side has left to do, how fast, how that speed may turn out, and who is first when.
    pub fn told(&self, marking: &Marking, turns: usize, opens: usize) -> Ir {
        let at = self.position(marking);
        let race = Self::duel(&at, turns).opened(opens, 0.0);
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
            "turns": turns as i64,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What a land does to creatures, from the rules the net is built from.
    #[test]
    fn a_land_that_holds_creatures_is_read_from_its_rules() {
        let read = |rules: &str| Ir::parse(&format!("{{\"rules\":[{rules}]}}")).expect("rules");
        let beast = |cost: &str| {
            let text = format!("{{\"typeLine\":\"Creature\",\"manaCost\":\"{cost}\"}}");
            Ir::parse(&text).expect("a card")
        };
        let (one, two) = (beast("{R}"), beast("{1}{G}"));
        let bodies = [(3, &one), (5, &two)];
        let tap = r#"{"kind":"tap","object":{"kind":"self"}}"#;
        let creature = r#"{"kind":"cardTypeContains","value":"Creature"}"#;
        let keeps = read(&format!(
            r#"{{"kind":"activatedAbility","costs":[{tap}],
            "declaration":[{{"kind":"chooseTargets","candidates":{{"where":{creature}}}}}],
            "effects":[{{"kind":"preventDamage","recipient":{{"kind":"chosenTarget"}},"recipientAlsoSource":true}}]}}"#
        ));
        assert_eq!(grip(&keeps, &bodies).pins, Some((Cost::default(), 0)));
        let taxes = read(&format!(
            r#"{{"kind":"staticAbility","modifiers":[{{"kind":"grantTriggeredAbility",
            "objects":{{"where":{creature}}},"ability":{{"event":{{"kind":"stepBegan"}},
            "effects":[{{"kind":"tryPayCost","cost":{{"manaCost":"{{1}}"}}}},{{"kind":"destroyPermanent"}}]}}}}]}}"#
        ));
        assert_eq!(grip(&taxes, &bodies).rent, 1);
        let grows = read(&format!(
            r#"{{"kind":"replacementEffect","with":{{"kind":"putEnteringCounters","counter":"charge",
            "count":{{"kind":"integer","value":1}}}}}},
            {{"kind":"activatedAbility","costs":[{{"kind":"payMana","manaCost":"{{X}}{{X}}"}},{tap}],
            "effects":[{{"kind":"putCounters","counter":"charge"}}]}},
            {{"kind":"activatedAbility","costs":[{{"kind":"payMana","manaCost":"{{3}}"}},{tap},
            {{"kind":"sacrificePermanent","permanent":{{"kind":"self"}}}}],
            "effects":[{{"kind":"destroyPermanent","permanent":{{"kind":"eachPermanent","where":
            {{"kind":"compare","left":{{"kind":"manaValueOf"}},
            "right":{{"kind":"countCounters","counter":"charge","object":{{"kind":"self"}}}}}}}}}}]}}"#
        ));
        let found = grip(&grows, &bodies).sweeps;
        let found: Vec<(u8, u8, u64)> = found.iter().map(|s| (s.mana, s.before, s.hits)).collect();
        assert_eq!(found, [(3, 0, 1 << 3), (3, 2, 1 << 5)]);
    }
}
