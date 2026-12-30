//! What a player chooses to pay with as a trigger resolves: "sacrifice it unless you sacrifice any number of creatures with
//! total power 12 or greater", "... two Mountains", "... discard a card", "... return a Forest you control to its owner's
//! hand".
//!
//! The objects are chosen together (CR 118.3): each choice only marks one, and nothing leaves until the choice is made, so a
//! total is counted on the board as it was. A choice that does not reach what is asked pays nothing: it is a refusal.

use crate::build::core::{Builder, card_of};
use crate::build::tools::{none_in, one, parts, tok, waits_for};
use crate::cards::readers::{mana_value, number};
use crate::kinds::{UNKNOWN_KINDS, power_of, toughness_of};
use crate::net::Family;
use crate::zones::SACRIFICE_ZONES;
use crate::{Arcs, Expr, Guard, Ir, Kind, Sym, Transition, constant, ir, lin, sym};

/// The number of the chosen objects that is summed ("with total power 12 or greater").
#[derive(Clone, Copy, Debug, PartialEq)]
enum Summed {
    Power,
    Toughness,
    ManaValue,
}

/// A payment of objects its player chooses.
#[derive(Clone, Debug)]
pub struct Toll {
    /// Where the choice is asked.
    place: Sym,
    side: Sym,
    card: Sym,
    index: i64,
    action: Sym,
    /// Cards of my hand or my graveyard; None for permanents.
    zone: Option<&'static str>,
    where_: Ir,
    /// "another": not the permanent that asks.
    others: bool,
    least: f64,
    /// None: any number.
    most: Option<f64>,
    total: Option<(Summed, f64)>,
    /// What refusing does.
    refused: Arcs,
    /// What paying does.
    then: Arcs,
}

/// Whether the net can ask this of a player who may pay it: `Builder::pays` reads each of these.
pub fn is_price(cost: &Ir) -> bool {
    let of_mine = |cost: &Ir| matches!(cost.kind(), "payMana" | "payPlayerCounters" | "payLife");
    match cost.kind() {
        "costSequence" => {
            let parts = cost.get("costs").items();
            let mana = parts.iter().filter(|c| c.kind() == "payMana").count();
            mana <= 1 && parts.iter().all(of_mine)
        }
        "sacrificePermanent" if cost.get("permanent").kind() == "self" => true,
        _ => of_mine(cost) || chosen(cost).is_some(),
    }
}

/// An object that may be chosen.
struct Way {
    /// Where it is.
    held: Sym,
    /// What is there and is another way.
    beside: Vec<Sym>,
    /// Another copy of the permanent that asks, which may not be chosen ("another").
    copy: bool,
    /// A copy of the permanent that asks, when giving that one up is what refusing does too.
    itself: bool,
    name: Sym,
    taken: Arcs,
    given: Arcs,
    /// What it adds to the total.
    worth: Expr,
}

/// The cost as a choice of objects: (the action, the zone, the least and the most of them, what they must sum to). None for
/// another cost, and for a constraint that is not read.
#[allow(clippy::type_complexity)]
fn chosen(
    cost: &Ir,
) -> Option<(
    Sym,
    Option<&'static str>,
    f64,
    Option<f64>,
    Option<(Summed, f64)>,
)> {
    if cost.get("permanent").kind() == "self" {
        return None;
    }
    let zone = match cost.get("zone").text() {
        "hand" => Some("hand"),
        "graveyard" => Some("gy"),
        _ => None,
    };
    let one = |action: &str, zone| Some((action.into(), zone, 1.0, Some(1.0), None));
    match cost.kind() {
        "sacrificePermanent" => one("sacrifice", None),
        "returnPermanentToOwnersHand" => one("returnToOwnersHand", None),
        "tap" => one("tap", None),
        "discardCard" => one("discard", Some("hand")),
        "exileCard" => one("exile", Some(zone?)),
        "tapPermanents" => {
            let count = number(cost.get("count").get("value"));
            Some(("tap".into(), None, count, Some(count), None))
        }
        "payChosenObjects" => {
            let total = match cost.get("setConstraints").items() {
                [] => None,
                [only] if only.kind() == "totalAtLeast" => {
                    let summed = match only.get("property").text() {
                        "power" => Summed::Power,
                        "toughness" => Summed::Toughness,
                        "manaValue" => Summed::ManaValue,
                        _ => return None,
                    };
                    let bound = only.get("value");
                    if bound.kind() != "integer" {
                        return None;
                    }
                    Some((summed, number(bound.get("value"))))
                }
                _ => return None,
            };
            let action = cost.get("action").text();
            let known = match action {
                "sacrifice" | "returnToOwnersHand" | "tap" => zone.is_none(),
                "discard" => zone == Some("hand"),
                "exile" => zone.is_some(),
                _ => false,
            };
            known.then(|| {
                (
                    action.into(),
                    zone,
                    number(cost.get("minimum")),
                    cost.find("maximum").filter(|m| !m.is_null()).map(number),
                    total,
                )
            })
        }
        _ => None,
    }
}

impl Builder {
    /// The place where `cost`, a choice of objects, is asked of `side` by the ability `index` of `card`; `refused` is what is
    /// owed when it is not paid. None when the net does not read that cost.
    pub fn toll(
        &mut self,
        side: Sym,
        card: Sym,
        index: i64,
        cost: &Ir,
        refused: Arcs,
        then: Arcs,
    ) -> Option<Sym> {
        let (action, zone, least, most, total) = chosen(cost)?;
        let place = self.rule_place(sym!("toll:{side}:{card}:{index}"), side);
        if !self.tolls.iter().any(|toll| toll.place == place) {
            self.tolls.push(Toll {
                place,
                side,
                card,
                index,
                action,
                zone,
                where_: cost.get("where").clone(),
                others: cost.get("excludeSource").truthy(),
                least,
                most,
                total,
                refused,
                then,
            });
        }
        Some(place)
    }

    /// The moves of each payment asked (`toll`). Run once every kind exists.
    pub fn tolls_paid(&mut self) {
        let tolls = std::mem::take(&mut self.tolls);
        let mut waits = vec![];
        for toll in &tolls {
            waits.push(waits_for(toll.place));
            self.toll_paid(toll);
        }
        self.nobody_before(&waits);
    }

    fn toll_paid(&mut self, toll: &Toll) {
        let (place, side) = (toll.place, toll.side);
        let ways = self.toll_ways(toll);
        let count = self.rule_place(sym!("{place}:count"), side);
        let sum = self.rule_place(sym!("{place}:total"), side);
        // (the last way chosen, so that a choice has one order)
        let last = self.rule_place(sym!("{place}:last"), side);
        let marks: Vec<Sym> = (0..ways.len())
            .map(|n| self.rule_place(sym!("{place}:{n}"), side))
            .collect();
        let told = ir!({
            "card": toll.card, "ability": toll.index, "path": format!("rules[{}].effects", toll.index),
            "edict": true, "owes": place, "toll": true
        });
        let base = |id: Sym, label: Sym| Transition {
            inputs: vec![(place, one())],
            provenance: told.clone(),
            ..Transition::new(id, "sacrifice", Some(side), Some(toll.card), label)
        };
        for (n, way) in ways.iter().enumerate() {
            let mut choose = base(
                sym!("{place}:chooses:{}@{}", way.name, parts(way.held).0),
                sym!("{} trigger: {} is chosen", toll.card, way.name),
            );
            choose.outputs = vec![
                (place, one()),
                (marks[n], one()),
                (count, one()),
                (sum, way.worth),
                (last, lin(n as f64, [(-1.0, last, false)], 0.0)),
            ];
            let taken = way.beside.iter().chain([&marks[n]]);
            choose.guards = vec![Guard::ge(
                way.held,
                lin(1.0, taken.map(|p| (1.0, *p, false)), 0.0),
            )];
            if way.copy {
                // the one that asks stays: one copy more than those chosen is there
                let copies = || ways.iter().enumerate().filter(|(_, other)| other.copy);
                let there = copies()
                    .filter(|(_, other)| other.held != way.held)
                    .map(|(_, other)| (-1.0, other.held, false));
                let chosen = copies().map(|(at, _)| (1.0, marks[at], false));
                choose
                    .guards
                    .push(Guard::ge(way.held, lin(2.0, there.chain(chosen), 0.0)));
            }
            choose.guards.push(Guard::le(last, constant(n as f64)));
            if let Some(most) = toll.most {
                choose.guards.push(Guard::le(count, constant(most - 1.0)));
            }
            choose.tell("tollTakes", way.name);
            choose.tell("tollFrom", parts(way.held).0);
            choose.tell("tollHeld", way.held);
            choose.tell("tollMark", marks[n]);
            choose.tell("tollBeside", !way.beside.is_empty());
            choose.tell("tollItself", way.copy || way.itself);
            self.net.add(choose);
        }
        // paying is not begun with too few objects there
        let fewest = if toll.total.is_some_and(|(_, bound)| bound > 0.0) {
            toll.least.max(1.0)
        } else {
            toll.least
        };
        let begins = self.net.transitions.all();
        for t in begins
            .iter()
            .filter(|t| t.outputs.iter().any(|(p, _)| *p == place) && !t.takes(place))
        {
            match ways
                .iter()
                .find(|way| !way.beside.is_empty())
                .or(ways.first())
            {
                None if fewest > 0.0 => {
                    self.net.transitions.remove(t.id);
                }
                Some(way) => {
                    let rest = ways
                        .iter()
                        .filter(|other| way.beside.is_empty() && other.held != way.held)
                        .map(|other| (-1.0, other.held, false));
                    let enough = Guard::ge(way.held, lin(fewest, rest, 0.0));
                    self.at(t.id).guards.push(enough);
                }
                None => {}
            }
        }
        let mut paid = base(
            sym!("{place}:paid"),
            sym!("{} trigger: what is chosen is given up", toll.card),
        );
        paid.guards.push(Guard::ge(count, constant(toll.least)));
        if let Some((_, bound)) = toll.total {
            paid.guards.push(Guard::ge(sum, constant(bound)));
        }
        paid.resets = vec![count, sum, last];
        paid.outputs = toll.then.clone();
        // what is paid leaves before what it brings is chosen (CR 603.12)
        let left = (!toll.then.is_empty()).then(|| self.rule_place(sym!("{place}:left"), side));
        if let Some(left) = left {
            paid.outputs.push((left, tok(count)));
            let made = toll.then.iter().map(|(p, _)| (*p, left));
            self.paid_first.extend(made);
        }
        paid.tell("tollPaid", true);
        paid.tell("tollLeast", toll.least);
        if let Some(most) = toll.most {
            paid.tell("tollMost", most);
        }
        if let Some((_, bound)) = toll.total {
            paid.tell("tollTotal", bound);
        }
        self.net.add(paid);
        let mut refused = base(
            sym!("{place}:refused"),
            sym!("{} trigger: its cost is not paid", toll.card),
        );
        refused.outputs = toll.refused.clone();
        refused.resets = [count, sum, last]
            .into_iter()
            .chain(marks.clone())
            .collect();
        self.net.add(refused);
        for (way, mark) in ways.into_iter().zip(marks) {
            let mut goes = Transition {
                urgent: true,
                inputs: vec![(mark, one())],
                outputs: way.given,
                guards: vec![none_in(place).family(Family::Order)],
                provenance: ir!({"card": toll.card, "ability": toll.index, "request": mark}),
                ..Transition::new(
                    sym!("{mark}:goes"),
                    "trigger",
                    Some(side),
                    Some(toll.card),
                    sym!("{} trigger, giving up {}", toll.card, way.name),
                )
            };
            goes.inputs.extend(way.taken);
            goes.inputs.extend(left.map(|left| (left, one())));
            goes.tell("tolled", way.name);
            self.net.add(goes);
        }
    }

    /// The objects `toll` may be paid with, by name and zone.
    fn toll_ways(&mut self, toll: &Toll) -> Vec<Way> {
        let side = toll.side;
        if let Some(zone) = toll.zone {
            return self.toll_cards(toll, zone);
        }
        let base = Transition::new(toll.place, "trigger", Some(side), Some(toll.card), "");
        let made = match toll.action.as_str() {
            "sacrifice" => {
                let mut made =
                    self.own_sacrifices(&base, side, toll.card, &toll.where_, false, false);
                made.extend(self.own_card_sacrifices(&base, side, toll.card, &toll.where_, false));
                // (a noncreature permanent is one permanent fewer too)
                for t in &mut made {
                    let perms = sym!("perms:{side}");
                    if !t.takes(perms) {
                        t.inputs.push((perms, one()));
                    }
                }
                made
            }
            "returnToOwnersHand" => self.returned_as_cost(&base, side, &toll.where_, None),
            _ => self.tapped_as_cost(&base, side, &toll.where_),
        };
        let mut ways = vec![];
        for t in made {
            let held =
                t.inputs.iter().map(|(p, _)| *p).find(|p| {
                    SACRIFICE_ZONES.contains(&parts(*p).0) && p.matches(':').count() >= 2
                });
            let Some(held) = held.filter(|p| self.net.has(*p)) else {
                continue;
            };
            let name: Sym = parts(held).2.into();
            let info = self.net.kinds.get(&(side, name)).cloned();
            let same = info.as_ref().map_or(name, |info| card_of(info, name)) == toll.card;
            ways.push(Way {
                held,
                beside: vec![],
                copy: toll.others && same,
                itself: toll.action == *"sacrifice" && same && toll.then.is_empty(),
                name,
                worth: self.toll_worth(toll, side, name, info.as_ref()),
                taken: t.inputs,
                given: t.outputs,
            });
        }
        ways
    }

    /// What a permanent adds to the total asked.
    fn toll_worth(&self, toll: &Toll, side: Sym, name: Sym, info: Option<&Kind>) -> Expr {
        match (toll.total, info) {
            (Some((Summed::Power, _)), Some(info)) => power_of(side, name, info),
            (Some((Summed::Toughness, _)), Some(info)) => toughness_of(side, name, info),
            (Some((Summed::ManaValue, _)), _) => {
                let card = info.map_or(name, |info| card_of(info, name));
                constant(mana_value(&self.card_def(side, card)))
            }
            _ => constant(0.0),
        }
    }

    /// The cards of `zone` a payment may take: by name, and in a hand the ones that are not known.
    fn toll_cards(&mut self, toll: &Toll, zone: &'static str) -> Vec<Way> {
        let side = toll.side;
        let all = sym!("{zone}:{side}");
        let goes = |card: Option<Sym>| -> Arcs {
            if toll.action == *"exile" {
                return vec![(sym!("exile:{side}"), one())];
            }
            let mut out = vec![
                (sym!("gy:{side}"), one()),
                (sym!("discarded:{side}"), one()),
            ];
            out.extend(card.map(|card| (sym!("gy:{side}:{card}"), one())));
            out
        };
        if toll.action == *"exile" {
            self.net.place(sym!("exile:{side}"), "zone", Some(side));
        }
        let cards: Vec<(Sym, Ir)> = self
            .sorted_definitions(side)
            .iter()
            .filter(|(card, d)| {
                !self.is_piece(side, *card)
                    && (!toll.where_.truthy() || self.card_matches(d, &toll.where_))
            })
            .map(|(card, d)| (*card, d.clone()))
            .collect();
        let mut ways = vec![];
        for (card, definition) in cards {
            let held = self
                .net
                .place(sym!("{zone}:{side}:{card}"), "card", Some(side));
            if toll.action == *"discard" {
                self.net.place(sym!("gy:{side}:{card}"), "card", Some(side));
            }
            let worth = match toll.total {
                Some((Summed::ManaValue, _)) => mana_value(&definition),
                _ => 0.0,
            };
            ways.push(Way {
                held,
                beside: vec![],
                copy: false,
                itself: false,
                name: card,
                taken: vec![(held, one()), (all, one())],
                given: goes(Some(card)),
                worth: constant(worth),
            });
        }
        if zone == "hand" && !toll.where_.truthy() && toll.total.is_none() {
            // a card of a hand that is not seen: counted, not named
            let named: Vec<Sym> = self
                .sorted_definitions(side)
                .iter()
                .map(|(card, _)| sym!("hand:{side}:{card}"))
                .filter(|p| self.net.has(*p))
                .collect();
            ways.push(Way {
                held: all,
                beside: named,
                copy: false,
                itself: false,
                name: "a card".into(),
                taken: vec![(all, one())],
                given: goes(None),
                worth: constant(0.0),
            });
        }
        ways
    }

    /// `t` with one untapped permanent of `side`'s the filter accepts tapped (CR 118.3: no {T}, so one that has just come
    /// may be).
    fn tapped_as_cost(&self, t: &Transition, side: Sym, where_: &Ir) -> Vec<Transition> {
        let mut names: Vec<(Sym, &[&str])> = vec![];
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            if q == side
                && !UNKNOWN_KINDS.contains(&kind.as_str())
                && (!where_.truthy() || self.kind_accepts(Some(&definition), &info, where_))
            {
                names.push((kind, &["bf", "new"]));
            }
        }
        for (card, ..) in self.other_permanents(side, where_, None) {
            names.push((card, &["bf"]));
        }
        names
            .into_iter()
            .flat_map(|(name, zones)| zones.iter().map(move |zone| (name, *zone)))
            .filter(|(name, zone)| self.net.has(sym!("{zone}:{side}:{name}")))
            .map(|(name, zone)| Transition {
                inputs: vec![(sym!("{zone}:{side}:{name}"), one())],
                outputs: vec![(sym!("tapped:{side}:{name}"), one())],
                ..t.clone()
            })
            .collect()
    }
}
