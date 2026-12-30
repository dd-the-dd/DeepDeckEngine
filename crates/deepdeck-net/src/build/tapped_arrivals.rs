//! A creature whose own static says that it enters tapped (CR 614.1d, 614.12), and what an effect that untaps it the turn it
//! came gives: a creature that is untapped and still can't attack (CR 302.6).
//!
//! The net holds a creature that came this turn on a place of its own (`new:`) while it is untapped only. So the tapped ones
//! that came this turn are counted beside them, for these cards (`tappedNew:side:card`): the count follows them until they
//! leave, are untapped or their controller's turn begins.

use crate::build::core::{Builder, card_of};
use crate::build::flags::from_idle;
use crate::build::tools::{one, parts, some_in, tok};
use crate::cards::readers::is_type;
use crate::net::BIG_GUARD;
use crate::zones::phase_place;
use crate::{Arcs, Expr, Guard, Ir, Set, Sym, Transition, constant, least, lin, sym};

/// `tappedNew:side:card`: its tapped copies that came under this player's control since their turn began.
pub fn tapped_newcomers(side: Sym, card: Sym) -> Sym {
    sym!("tappedNew:{side}:{card}")
}
/// "It enters tapped", said of the source by a static of its own.
pub fn enters_tapped_itself(modifier: &Ir) -> bool {
    modifier.kind() == "permanentsEnterTapped" && modifier.get("objects").kind() == "self"
}

impl Builder {
    /// The creature kinds this card is while in play, and the card itself.
    fn bodies(&self, side: Sym, name: Sym) -> Set<Sym> {
        let mut bodies: Set<Sym> = self
            .net
            .kinds
            .iter()
            .filter(|((q, kind), info)| {
                *q == side && (card_of(info, *kind) == name || info.copy_of == Some(name))
            })
            .map(|((_, kind), _)| *kind)
            .collect();
        bodies.insert(name);
        bodies.sort();
        bodies
    }
    /// Each move that puts one of these permanents onto the battlefield puts it there tapped. Run once every move that does
    /// is made, before what others' permanents say of those that enter (`enters_tapped`).
    pub fn sources_enter_tapped(&mut self) {
        for (side, name) in self.tapped_themselves.clone() {
            let mut bodies = self.bodies(side, name);
            bodies.retain(|kind| {
                let info = self.net.kinds.get(&(side, *kind));
                !info.is_some_and(|info| info.blank) // (it has lost the ability)
            });
            let ready = |p: Sym| {
                let (zone, q, kind) = parts(p);
                matches!(zone, "bf" | "new") && side == *q && bodies.contains(&Sym::from(kind))
            };
            let perms = sym!("perms:{side}");
            for t in self.net.transitions.all() {
                if t.is("clear") || t.is("pass") {
                    continue;
                }
                let comes = |a: Sym, b: Sym| {
                    ready(b) && !matches!(parts(a).0, "bf" | "new" | "tapped" | "atk" | "done")
                };
                if t.transfers.iter().any(|(a, b)| comes(*a, *b)) {
                    self.said("entersTapped:itself:together");
                }
                if !t.outputs.iter().any(|(p, _)| *p == perms) {
                    continue; // (nothing enters: it only changes)
                }
                let mut outputs = t.outputs.clone();
                let mut tapped: Set<Sym> = Set::default();
                for (p, _) in &mut outputs {
                    let kind = Sym::from(parts(*p).2);
                    if ready(*p) && (!from_idle(&t.inputs, side, kind) || t.told("picks").truthy())
                    {
                        *p = sym!("tapped:{side}:{kind}");
                        tapped.insert(*p);
                    }
                }
                if tapped.is_empty() {
                    continue;
                }
                for place in tapped {
                    self.net.place(place, "card", Some(side));
                }
                self.at(t.id).outputs = outputs;
            }
        }
    }

    /// Each move that taps, untaps, brings or takes away one of these creatures keeps count of the tapped ones that came this
    /// turn; one that untaps a creature does it to one of them, which stays unable to attack, or to another one. Run once
    /// every move that untaps a permanent is made.
    pub fn tapped_arrivals(&mut self) {
        for (side, name) in self.tapped_themselves.clone() {
            if !self
                .defined(side, name)
                .is_some_and(|card| is_type(card, "Creature".into()))
            {
                continue; // (summoning sickness holds back a creature only)
            }
            let bodies = self.bodies(side, name);
            let hasty: Set<Sym> = bodies
                .iter()
                .copied()
                .filter(|kind| {
                    let info = self.net.kinds.get(&(side, *kind));
                    info.is_some_and(|info| info.keywords.has("haste"))
                })
                .collect();
            let count = self.rule_place(tapped_newcomers(side, name), side);
            let is = |p: Sym, asked: &str| {
                let (zone, q, kind) = parts(p);
                zone == asked && side == *q && bodies.contains(&Sym::from(kind))
            };
            let quick = |p: Sym| hasty.contains(&Sym::from(parts(p).2));
            let still_sick = |p: Sym| {
                if is(p, "bf") && !quick(p) {
                    sym!("new:{side}:{}", parts(p).2)
                } else {
                    p
                }
            };
            let sum = |arcs: &Arcs, zone: &str| -> Option<Expr> {
                let mut found = arcs.iter().filter(|(p, _)| is(*p, zone));
                found
                    .next()
                    .map(|(_, w)| *w)
                    .filter(|_| found.next().is_none())
            };
            let begins = phase_place(&side, "untap");
            let down: Vec<Sym> = bodies
                .iter()
                .map(|kind| sym!("tapped:{side}:{kind}"))
                .filter(|p| self.net.has(*p))
                .collect();
            let Some((first, others)) = down.split_first() else {
                continue;
            };
            for t in self.net.transitions.all() {
                if t.is("pass") {
                    if t.outputs.iter().any(|(p, _)| *p == begins) {
                        self.at(t.id).resets.push(count);
                    }
                    continue;
                }
                let touches = |zone: &str| {
                    let mut arcs = t.inputs.iter().chain(&t.outputs);
                    arcs.any(|(p, _)| is(*p, zone))
                };
                let moved = t.transfers.iter().any(|(a, b)| {
                    is(*a, "tapped") || is(*b, "tapped") // (all of them at once)
                });
                if moved || t.resets.iter().any(|p| is(*p, "tapped")) {
                    self.arrivals_together(&t, count, &is, &still_sick);
                    continue;
                }
                if !touches("tapped") {
                    continue;
                }
                let (from, to) = (sum(&t.inputs, "tapped"), sum(&t.outputs, "tapped"));
                let up = t.outputs.iter().any(|(p, _)| is(*p, "bf"));
                let several = t.inputs.iter().filter(|(p, _)| is(*p, "tapped")).count() > 1
                    || t.outputs.iter().filter(|(p, _)| is(*p, "tapped")).count() > 1;
                if several {
                    self.said("entersTapped:itself:several");
                    continue;
                }
                let perms = sym!("perms:{side}");
                let enters = t.outputs.iter().any(|(p, _)| *p == perms);
                match (from, to) {
                    (Some(_), Some(_)) if enters => {
                        self.said("entersTapped:itself:atOnce"); // (it left and came back, or another one came)
                    }
                    (Some(_), Some(_)) => {} // the same one, changed
                    (Some(taken), None) if up => {
                        if taken.constant() != Some(1.0) {
                            self.said("entersTapped:itself:several");
                            continue;
                        }
                        let mut sick = Transition {
                            id: sym!("{}~new", t.id),
                            label: sym!("{} (entered this turn)", t.label),
                            ..(*t).clone()
                        };
                        sick.inputs.push((count, one()));
                        for (p, _) in &mut sick.outputs {
                            *p = still_sick(*p);
                            self.net.place(*p, "card", Some(side));
                        }
                        self.net.add(sick);
                        // else one of those that were there
                        let there = others.iter().map(|p| (-1.0, *p, false));
                        let rest = [(1.0, count, false)].into_iter().chain(there);
                        self.at(t.id)
                            .guards
                            .push(Guard::ge(*first, lin(1.0, rest, -BIG_GUARD)));
                    }
                    (Some(taken), None) => {
                        // it leaves, or it is untapped as one that came this turn: its count goes first
                        let gone = least(taken, tok(count));
                        self.at(t.id).inputs.push((count, gone));
                    }
                    (None, Some(put)) => {
                        // it comes tapped, or one that came this turn is tapped
                        let mut arcs = t.inputs.iter();
                        let came = arcs.any(|(p, _)| is(*p, "new")) || enters;
                        let older = t.inputs.iter().any(|(p, _)| is(*p, "bf"));
                        let kind = t.outputs.iter().find(|(p, _)| is(*p, "tapped"));
                        if came && !older && !kind.is_some_and(|(p, _)| quick(*p)) {
                            self.at(t.id).outputs.push((count, put));
                        }
                    }
                    (None, None) => {}
                }
            }
        }
    }

    /// A move that takes every tapped one, or taps every one: all of them came this turn, or none did. With both, which of
    /// them did is said not to be known.
    fn arrivals_together(
        &mut self,
        t: &Transition,
        count: Sym,
        is: &impl Fn(Sym, &str) -> bool,
        still_sick: &impl Fn(Sym) -> Sym,
    ) {
        for (a, _) in t.transfers.iter().filter(|(_, b)| is(*b, "tapped")) {
            if is(*a, "new") {
                self.at(t.id).outputs.push((count, tok(*a)));
            }
        }
        let leaves = |(a, b): &&(Sym, Sym)| is(*a, "tapped") && !is(*b, "tapped");
        let goes: Vec<&(Sym, Sym)> = t.transfers.iter().filter(leaves).collect();
        if goes.is_empty() && !t.resets.iter().any(|p| is(*p, "tapped")) {
            return;
        }
        if goes.iter().any(|(_, b)| is(*b, "bf")) {
            let mut sick = Transition {
                id: sym!("{}~new", t.id),
                ..t.clone()
            };
            for (a, b) in &mut sick.transfers {
                if is(*a, "tapped") {
                    *b = still_sick(*b);
                    let owner = Sym::from(parts(*b).1);
                    self.net.place(*b, "card", Some(owner));
                }
            }
            sick.guards.push(some_in(count));
            sick.resets.push(count);
            self.net.add(sick);
            self.at(t.id).guards.push(Guard::le(count, constant(0.0)));
            self.said("untap:someArrived");
        } else {
            self.at(t.id).resets.push(count);
        }
    }
}
