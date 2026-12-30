//! A permanent that enters tapped by its own text (CR 614.1d, 614.12), and what an effect that untaps a creature the turn it
//! came gives: one that is untapped and still can't attack (CR 302.6). A land has its own path (`enter_arcs`, `own_entries`).
//!
//! The net holds a creature that came this turn on a place of its own (`new:`) while it is untapped only. So the tapped ones
//! that came this turn are counted beside them, for these cards (`tappedNew:side:card`): the count follows them until they
//! leave, are untapped or their controller's turn begins.

use crate::build::core::{Builder, card_of};
use crate::build::flags::from_idle;
use crate::build::statics::Gates;
use crate::build::tools::{one, parts, some_in, tok, type_line};
use crate::cards::cast_profile::holds as holds_at;
use crate::cards::readers::{enters_itself, is_type, on_front};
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

/// The cards a move puts onto the battlefield tapped by their own text.
const COMES_TAPPED: &str = "comesTapped";

/// When a permanent enters tapped by its own text.
#[derive(Clone, Debug)]
enum TappedEntry {
    Always,
    /// If this holds as it enters.
    When(Ir),
    /// If one of these holds of the X of its cast.
    AtX(Vec<Ir>),
    /// By a choice, or with something else the condition governs too.
    Unread,
}
fn taps(effect: &Ir) -> bool {
    effect.kind() == "setEnteringState" && effect.get("tapped").truthy()
}
/// The same, or "enters tapped as a copy of ...", which is not read.
fn says_tapped(node: &Ir) -> bool {
    taps(node) || node.kind() == "copyEnteringPermanent" && node.get("tapped").truthy()
}
/// "This enters tapped", "... unless you control an artifact", "if X is 3 or more, it enters tapped": None for a permanent
/// whose own text never says it, and for a land.
fn tapped_entry(definition: &Ir) -> Option<TappedEntry> {
    let line = type_line(definition);
    if line
        .split(" // ")
        .next()
        .is_some_and(|front| front.contains("Land"))
    {
        return None;
    }
    let mut found: Option<TappedEntry> = None;
    for rule in definition.get("rules").items() {
        if !enters_itself(rule)
            || !on_front(rule)
            || !rule.walk().iter().any(|node| says_tapped(node))
        {
            continue;
        }
        let (done, condition) = (rule.get("replacement").items(), rule.get("condition"));
        let chosen = rule.get("decisions").items().iter().any(|decision| {
            let kind = decision.kind();
            kind.is_empty() || kind.starts_with("chooseWhether")
        });
        let entry = if done.iter().any(taps) {
            if chosen {
                TappedEntry::Unread
            } else if condition.is_null() {
                TappedEntry::Always
            } else if done.len() == 1 {
                TappedEntry::When(condition.clone())
            } else {
                TappedEntry::Unread
            }
        } else {
            let branches: Vec<&Ir> = done
                .iter()
                .filter(|effect| effect.walk().iter().any(|node| says_tapped(node)))
                .collect();
            let plain = |effect: &&Ir| {
                let then = effect.get("then").items();
                matches!(effect.kind(), "conditional" | "conditionalEffect")
                    && then.len() == 1
                    && taps(&then[0])
                    && !effect.get("else").truthy()
            };
            let asked: Vec<Ir> = branches
                .iter()
                .map(|branch| branch.get("condition").clone())
                .collect();
            if chosen || !condition.is_null() || !branches.iter().all(plain) {
                TappedEntry::Unread
            } else if asked.iter().all(|asked| holds_at(asked, 0).is_some()) {
                TappedEntry::AtX(asked)
            } else if let [asked] = &asked[..] {
                TappedEntry::When(asked.clone())
            } else {
                TappedEntry::Unread
            }
        };
        found = Some(match (found, entry) {
            (None, entry) => entry,
            (Some(TappedEntry::Always), _) | (_, TappedEntry::Always) => TappedEntry::Always,
            _ => TappedEntry::Unread,
        });
    }
    found
}
/// Does it enter with stun counters?
fn stunned(definition: &Ir) -> bool {
    let mut own = definition.get("rules").items().iter();
    own.any(|rule| {
        enters_itself(rule)
            && rule.walk().iter().any(|node| {
                node.kind() == "putEnteringCounters" && node.get("counter").text() == "stun"
            })
    })
}
/// A condition as it is read before its source is there: "another" leaves nothing out.
fn before_it_is_there(asked: &Ir) -> Ir {
    if asked.is_map() {
        let entries = asked.entries().iter();
        let kept = entries.filter(|(key, _)| *key != "excludeSource");
        Ir::map(kept.map(|(key, value)| (*key, before_it_is_there(value))))
    } else if asked.is_list() {
        Ir::list(asked.items().iter().map(before_it_is_there))
    } else {
        asked.clone()
    }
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
    /// The permanents that enter tapped by their own text, for each player who may control one: those of `definitions` and
    /// those a static of their own says it of (`tapped_themselves`, emptied).
    fn tapped_cards(&mut self) -> Vec<((Sym, Sym), TappedEntry)> {
        let mut found: Vec<((Sym, Sym), TappedEntry)> = vec![];
        let statics = std::mem::take(&mut self.tapped_themselves);
        for owner in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(owner) {
                let entry = if statics.contains(&(owner, name)) {
                    TappedEntry::Always
                } else if let Some(entry) = tapped_entry(&definition) {
                    entry
                } else {
                    continue;
                };
                if stunned(&definition) {
                    self.said("untap:stunCounters"); // (a stun counter goes instead of the untap, CR 122.1d)
                }
                for q in self.net.players.clone() {
                    let known = found.iter().any(|(key, _)| *key == (q, name));
                    if !known && (q == owner || self.bodies(q, name).len() > 1) {
                        found.push(((q, name), entry.clone()));
                    }
                }
            }
        }
        found
    }
    /// The guards that hold while this condition does as the permanent is about to enter, and while it does not. It is not
    /// there yet, so "another" says nothing of it (CR 614.12).
    fn entry_gates(&mut self, asked: &Ir, side: Sym, name: Sym) -> Option<Gates> {
        let asked = before_it_is_there(asked);
        if let Some((holds, fails)) = self.static_gate(side, &asked) {
            return Some((vec![holds], vec![fails]));
        }
        self.condition_read(&asked, side, name, 0)
    }

    /// Each move that puts one of these permanents onto the battlefield, whatever it comes from, puts it there tapped (CR
    /// 614.1d); with a condition of its own, it has a second one where it enters untapped. Run once every move that puts a
    /// permanent there is made, before what others' permanents say of those that enter (`enters_tapped`).
    pub fn sources_enter_tapped(&mut self) {
        for ((side, name), entry) in self.tapped_cards() {
            let gates = match &entry {
                TappedEntry::Unread => {
                    self.said("entersTapped:itself:unread");
                    continue;
                }
                TappedEntry::When(asked) => {
                    let gates = self.entry_gates(asked, side, name);
                    if gates.is_none() {
                        self.said("entersTapped:condition");
                        continue;
                    }
                    gates
                }
                TappedEntry::Always | TappedEntry::AtX(_) => None,
            };
            self.tapped_themselves.push((side, name)); // (`tapped_arrivals`)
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
                    if ready(*p) && !self.stays_there(&t, side, kind) {
                        *p = sym!("tapped:{side}:{kind}");
                        tapped.insert(*p);
                    }
                }
                if tapped.is_empty() {
                    continue;
                }
                if let TappedEntry::AtX(asked) = &entry {
                    // the X of its own cast; 0 for one that enters any other way (CR 107.3m)
                    let own = t.card == Some(name) && matches!(t.kind.as_str(), "cast" | "resolve");
                    let x = t.told("x").num().filter(|_| own);
                    if own && x.is_none() {
                        self.said("entersTapped:x");
                        continue;
                    }
                    let x = x.unwrap_or(0.0) as i64;
                    if !asked.iter().any(|asked| holds_at(asked, x) == Some(true)) {
                        continue;
                    }
                }
                for place in tapped {
                    self.untaps_as_usual(side, name, place);
                }
                if let Some((holds, fails)) = &gates {
                    let counted = |p: Sym| {
                        holds.iter().any(|g| {
                            g.place == p
                                || g.rhs.places().contains(&p)
                                || g.late.is_some() && p == perms
                        })
                    };
                    if t.inputs.iter().any(|(p, _)| counted(*p)) {
                        self.said("entersTapped:afterCosts"); // (what the same move takes away is still counted)
                    }
                    self.net.add(Transition {
                        id: sym!("{}:untapped", t.id),
                        guards: t.guards.iter().chain(fails).copied().collect(),
                        provenance: t.provenance.with("untapped", name),
                        ..(*t).clone()
                    });
                }
                let mut there = t.told(COMES_TAPPED).items().to_vec();
                there.push(name.into());
                let t = self.at(t.id);
                t.outputs = outputs;
                t.tell(COMES_TAPPED, Ir::list(there));
                t.guards.extend(gates.iter().flat_map(|(holds, _)| holds));
            }
        }
    }
    /// Is this creature or permanent the one the move took from the battlefield, changed or under another player's control,
    /// and no new object (CR 400.7)? One that leaves and comes back is named by its move (`picks`).
    fn stays_there(&self, t: &Transition, side: Sym, kind: Sym) -> bool {
        !t.told("picks").truthy()
            && (from_idle(&t.inputs, side, kind)
                || t.inputs.iter().any(|(p, _)| {
                    let (_, q, from) = parts(*p);
                    p.on_battlefield()
                        && self.same_object_moved((q.into(), from.into()), (side, kind))
                }))
    }
    /// The place of the tapped ones of a kind; one made here is untapped with those of its card, as its controller's untap
    /// step begins (CR 502.3).
    fn untaps_as_usual(&mut self, side: Sym, name: Sym, place: Sym) {
        if self.net.has(place) {
            return;
        }
        self.net.place(place, "card", Some(side));
        let ready = sym!("bf:{side}:{}", parts(place).2);
        let card = sym!("tapped:{side}:{name}");
        for t in self.net.transitions.all() {
            if t.is("pass") && t.transfers.iter().any(|(from, _)| *from == card) {
                self.at(t.id).transfers.push((place, ready));
            }
        }
    }

    /// Each move that taps, untaps, brings or takes away one of these creatures keeps count of the tapped ones that came this
    /// turn; one that untaps a creature does it to one of them, which stays unable to attack, or to another one. Run once
    /// every move that untaps a permanent is made.
    pub fn tapped_arrivals(&mut self) {
        for (side, name) in self.tapped_themselves.clone() {
            let players = self.net.players.iter();
            let mut cards = players.filter_map(|q| self.defined(*q, name)); // (its owner's, when it is another player's)
            if !cards.any(|card| is_type(card, "Creature".into())) {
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
                let older = t.inputs.iter().any(|(p, _)| is(*p, "bf"));
                let named = t.told(COMES_TAPPED).items().iter();
                let itself = named.filter_map(Ir::sym).any(|card| card == name);
                let enters = itself || !older && t.outputs.iter().any(|(p, _)| *p == perms);
                match (from, to) {
                    (Some(taken), Some(put)) if itself => {
                        // it left and came back, or another one came
                        let gone = least(taken, tok(count));
                        let t = self.at(t.id);
                        t.inputs.push((count, gone));
                        t.outputs.push((count, put));
                    }
                    (Some(_), Some(_)) if enters => {
                        self.said("entersTapped:itself:atOnce"); // (tapped by another permanent's text)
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
                        let kind = t.outputs.iter().find(|(p, _)| is(*p, "tapped"));
                        if (came && !older || itself) && !kind.is_some_and(|(p, _)| quick(*p)) {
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
