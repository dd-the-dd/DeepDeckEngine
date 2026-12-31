//! Port of `petri_build_zones.py`: the cards that come back, the cards a move picks and puts onto the battlefield,
//! discards, draws, dredge, and the known order of a library's top cards.

use super::core::{Builder, TARGET_MANA, card_of, token_extra};
use super::effects::{loses_outright, pay_or_lose};
use super::tools::{
    Entry, less, none_in, one, part, parts, some_in, tag, text_of, text_or, tok, type_line,
    waits_for, who,
};
use crate::cards::cast_profile::walk;
use crate::cards::face_down::FACE_DOWN;
use crate::cards::graph::other;
use crate::cards::readers::{
    WAS_CAST, is_type, keywords, kicker_branch, mana_value, node_at, number, target_controllers,
    target_decision,
};
use crate::expr::Node;
use crate::kinds::{UNKNOWN_KINDS, owner_of};
use crate::net::{BIG_GUARD, Family, bind_arcs, mark_approximate};
use crate::zones::{BATTLEFIELD_ZONES, IDLE_ZONES, IN_PLAY_ZONES, mirrored_arcs, phase_place};
use crate::{Arcs, Expr, Guard, Ir, Map, Set, Sym, Transition, constant, ir, least, lin, sym};

/// `_granted_returns`: the "when this creature dies, return it to the battlefield" triggers a card's spell grants a
/// chosen target creature: (the effect's path, the target's decision id, whether it returns tapped).
pub fn granted_returns(definition: &Ir) -> Vec<(Sym, Sym, bool)> {
    let mut found = vec![];
    for (index, rule) in definition.get("rules").items().iter().enumerate() {
        if rule.kind() != "spellAbility" {
            continue;
        }
        for (position, effect) in rule.get("effects").items().iter().enumerate() {
            for node in walk(effect) {
                let (ability, target) = (node.get("ability"), node.get("object"));
                if node.kind() != "grantAbility"
                    || ability.kind() != "triggeredAbility"
                    || target.kind() != "chosenTarget"
                    || !node.get("duration").truthy()
                {
                    continue;
                }
                let event = ability.get("event");
                let effects: Vec<&Ir> = ability
                    .get("effects")
                    .items()
                    .iter()
                    .filter(|e| e.is_map())
                    .collect();
                let to = if let [only] = effects[..] {
                    only.get("to")
                } else {
                    &Ir::Null
                };
                if event.kind() == "permanentDied"
                    && event.get("object").kind() == "self"
                    && to.kind() == "battlefield"
                {
                    found.push((
                        sym!("rules[{index}].effects[{position}]"),
                        text_of(target.get("id")),
                        to.get("tapped").truthy(),
                    ));
                }
            }
        }
    }
    found
}

/// `_library_effects`: every effect of a list, nested ones too, and whether it sits under an `optionalEffects`.
pub fn library_effects(effects: &Ir, optional: bool) -> Vec<(Ir, bool)> {
    let mut out = vec![];
    for effect in effects.items().iter().filter(|e| e.is_map()) {
        out.push((effect.clone(), optional));
        out.extend(library_effects(
            effect.get("effects"),
            optional || effect.kind() == "optionalEffects",
        ));
    }
    out
}

/// `_named_search`: a spell that chooses a card name, then exiles up to N cards of that name from its target
/// opponent's zones: (N, the zones searched, whether they draw a card for each exiled from their hand).
pub fn named_search(definition: &Ir) -> Option<(i64, Set<Sym>, bool)> {
    let short = |zone: &Ir| match zone.kind() {
        "hand" => Some(Sym::new("hand")),
        "library" => Some("lib".into()),
        "graveyard" => Some("gy".into()),
        _ => None,
    };
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|r| r.kind() == "spellAbility")
    {
        let decisions: Map<Sym, &Ir> = rule
            .get("declaration")
            .get("decisions")
            .items()
            .iter()
            .filter(|d| d.is_map())
            .map(|d| (text_of(d.get("id")), d))
            .collect();
        let effects: Vec<&Ir> = rule
            .get("effects")
            .items()
            .iter()
            .filter(|e| e.is_map())
            .collect();
        let named: Set<Sym> = effects
            .iter()
            .filter(|e| e.kind() == "chooseCardName")
            .map(|e| text_of(e.get("id")))
            .collect();
        for choose in &effects {
            let sets = choose.get("from").get("sets").items(); // (a list for "hexproof from blue and black")
            if choose.kind() != "chooseCards"
                || sets.is_empty()
                || number(choose.get("minimum")) != 0.0
            {
                continue;
            }
            let zones: Vec<&Ir> = sets
                .iter()
                .filter(|part| part.is_map())
                .map(|part| part.get("zone"))
                .collect();
            let players: Set<Sym> = zones
                .iter()
                .map(|zone| text_of(zone.get("player").get("id")))
                .collect();
            let decision = if players.len() == 1 {
                decisions.get(&players[0])
            } else {
                None
            };
            if decision.is_none_or(|d| d.get("candidates").get("where").kind() != "isOpponentOf")
                || !sets.iter().all(|part| {
                    part.get("where").kind() == "chosenCardName"
                        && named.contains(&text_of(part.get("where").get("decisionId")))
                })
            {
                continue;
            }
            let moved: Vec<&&Ir> = effects
                .iter()
                .filter(|e| {
                    e.kind() == "moveCards" && e.get("cards").get("decisionId") == choose.get("id")
                })
                .collect();
            if !moved.iter().any(|e| e.get("to").kind() == "exile") {
                continue;
            }
            let bound: Set<Sym> = moved
                .iter()
                .filter(|e| e.get("bind").truthy())
                .map(|e| sym!("{}#from:hand", text_of(e.get("bind"))))
                .collect();
            let draws = effects.iter().any(|e| {
                e.kind() == "drawCards"
                    && players.contains(&text_of(e.get("player").get("id")))
                    && e.get("count")
                        .get("objects")
                        .get("binding")
                        .sym()
                        .is_some_and(|b| bound.contains(&b))
            });
            let maximum = choose.get("maximum");
            let most = number(if maximum.is_map() {
                maximum.get("value")
            } else {
                maximum
            });
            return Some((
                if most == 0.0 { 1 } else { most as i64 },
                zones.into_iter().filter_map(short).collect(),
                draws,
            ));
        }
    }
    None
}

/// `_is_type(definition, "Aura") or "Aura" in str(definition.get("typeLine") or "")`.
pub fn is_aura(definition: &Ir) -> bool {
    is_type(definition, "Aura".into()) || type_line(definition).contains("Aura")
}
/// Is it that step of either player's turn?
fn step_now(owner: Sym, step: Sym) -> Guard {
    Guard::ge(
        phase_place(&owner, &step),
        lin(
            1.0,
            [(-1.0, phase_place(&other(owner), &step), false)],
            -BIG_GUARD,
        ),
    )
}
/// A mill's own weight: what leaves the library is what reaches the graveyard. Python shares one weight object
/// between those arcs and compares identity; here a mill's weight is known by what it reads, or by its move.
///
/// A weight Python made anew in each arc is no mill to it any more: a chosen number bound in them, a storm spell's own
/// cards and its copies' in one weight.
fn mills(t: &Transition, card: &Ir, library: Sym, weight: Expr) -> bool {
    if t.renumbered()
        || keywords(card).contains(&Sym::from("storm"))
            && weight.places().iter().any(|p| p.starts_with("storm:"))
    {
        return false;
    }
    t.is("dredge")
        || t.is("look")
        || weight == tok(library)
        || matches!(weight.node(), Node::Least(_, b) if *b == tok(library))
}

impl Builder {
    /// `exile_returns`: a card exiled until its source leaves (CR 610.3): the source's leave trigger returns one
    /// card it holds, as a permanent entering under its owner's control.
    pub fn exile_returns(&mut self) {
        let mut held: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for place in self.net.places_from("held:") {
            held.entry((part(place, 1), part(place, 2)))
                .or_default()
                .push(place);
        }
        for t in self.net.transitions.all() {
            let (side, card) = (who(t.side), who(t.card));
            let Some(places) = held
                .get(&(side, card))
                .filter(|_| t.is("trigger") && t.side.is_some())
            else {
                continue;
            };
            let path = text_or(t.told("path"));
            let rule = node_at(
                self.card_def(side, card).get("rules"),
                path.as_str().split('.').next().unwrap_or_default().into(),
            );
            if !rule.get("effects").items().iter().any(|e| {
                e.kind() == "moveCards" && e.get("cards").kind() == "cardsExiledWithSource"
            }) {
                continue;
            }
            let returning = |id: Sym, name: Sym| {
                let mut made = (*t).clone();
                made.id = id;
                made.tell("returns", name);
                made
            };
            for place in places {
                let mut names = place.as_str().splitn(5, ':').skip(3);
                let (q, name) = (
                    Sym::new(names.next().unwrap_or_default()),
                    Sym::new(names.next().unwrap_or_default()),
                );
                if !self.defines(q, name) {
                    continue;
                }
                let definition = self.card_def(q, name);
                let back = [(*place, one()), (sym!("exile:{q}"), one())];
                let entering = self.enter_arcs(q, name, &definition, false);
                if !is_aura(&definition) {
                    let mut made = returning(sym!("{}^{name}", t.id), name);
                    made.inputs.extend(back);
                    made.outputs.extend(entering);
                    self.net.add(made);
                    continue;
                }
                let mut attachments = self
                    .attach_arcs
                    .get(&(q, name))
                    .cloned()
                    .unwrap_or_default();
                if attachments.is_empty() {
                    attachments = self
                        .sorted_kinds()
                        .into_iter()
                        .filter(|((s, kind), info)| {
                            self.net.has(sym!("bf:{s}:{kind}")) && !info.token
                        })
                        .map(|((s, kind), _)| {
                            let on = sym!("enchants:{q}:{name}:{s}:{kind}");
                            let outputs = if self.net.has(on) {
                                vec![(on, one())]
                            } else {
                                vec![]
                            };
                            (kind, vec![], vec![(sym!("bf:{s}:{kind}"), one())], outputs)
                        })
                        .collect();
                }
                if q == "opponent" && side != q {
                    // it enters under its owner's control: they choose what it enchants (CR 303.4f), an owed choice
                    // of theirs (`owes`) once my trigger returns it
                    let owed = self.rule_place(sym!("owed:{q}:attach:{name}"), q);
                    let mut made = returning(sym!("{}^{name}", t.id), name);
                    made.inputs.extend(back);
                    made.outputs.push((owed, one()));
                    self.net.add(made);
                    for (kind, inputs, reads, outputs) in attachments {
                        let on = inputs
                            .iter()
                            .chain(&reads)
                            .find(|(p, _)| p.starts_with("bf:"))
                            .map_or(q, |(p, _)| part(*p, 1));
                        self.net.add(Transition {
                            inputs: [(owed, one())].into_iter().chain(inputs).collect(),
                            reads,
                            outputs: entering.iter().copied().chain(outputs).collect(),
                            provenance: ir!({"card": name, "owes": owed, "enchants": kind}),
                            ..Transition::new(
                                sym!("attach:{q}:{name}@{on}:{kind}"),
                                "trigger",
                                Some(q),
                                Some(name),
                                sym!("{name} enchants {on}'s {kind}"),
                            )
                        });
                    }
                    continue;
                }
                for (kind, inputs, reads, outputs) in attachments {
                    let mut made = returning(sym!("{}^{name}@{kind}", t.id), name);
                    made.inputs.extend(back.into_iter().chain(inputs));
                    made.reads.extend(reads);
                    made.outputs.extend(entering.iter().copied().chain(outputs));
                    made.tell("enchants", kind);
                    self.net.add(made);
                }
            }
            // holding a card, the trigger returns one: its plain resolution only with none held
            let rest = lin(0.0, places[1..].iter().map(|p| (-1.0, *p, false)), -1e9);
            self.at(t.id).guards.push(Guard::le(places[0], rest));
        }
    }

    /// `granted_returns`: a spell that gives a target creature "when this creature dies, return it to the
    /// battlefield" until end of turn: a flag on the creature's kind.
    pub fn granted_returns(&mut self) {
        for side in ["me", "opponent"].map(Sym::new) {
            for (name, definition) in self.sorted_definitions(side) {
                for (path, target_id, tapped) in granted_returns(&definition) {
                    let decision =
                        target_decision(&definition, path, &["object".into()]).unwrap_or(Ir::Null);
                    let where_ = decision.get("candidates").get("where");
                    let mandatory = decision.find("minimum").is_none_or(|m| number(m) >= 1.0);
                    let holders = target_controllers(&definition, path);
                    let sides: Set<Sym> = [(side, "own"), (other(side), "foe")]
                        .into_iter()
                        .filter(|(_, held)| holders.contains(&Sym::new(held)))
                        .map(|(q, _)| q)
                        .collect();
                    let branch = kicker_branch(&definition, path);
                    let flag = if tapped {
                        "diesReturnTapped"
                    } else {
                        "diesReturn"
                    };
                    let condition = node_at(definition.get("rules"), path)
                        .get("condition")
                        .clone();
                    for t in self.net.transitions.all() {
                        if !t.is("cast")
                            || t.side != Some(side)
                            || t.card != Some(name)
                            || branch.is_some_and(|branch| {
                                (branch == "then") != t.told("kicked").truthy()
                            })
                        {
                            continue;
                        }
                        let mode = t.told("mode");
                        if !mode.is_null()
                            && condition.kind() == "selectionContains"
                            && text_of(condition.get("value")) != text_of(mode)
                        {
                            continue;
                        }
                        if *t.told("targetId") == *target_id.as_str()
                            && let [q, kind] = t.told("targetKind").items()
                        {
                            let (q, kind) = (text_of(q), text_of(kind));
                            if !self
                                .net
                                .kinds
                                .get(&(q, kind))
                                .is_some_and(|info| info.token)
                            {
                                let place = self.rule_place(sym!("granted:{q}:{flag}:{kind}"), q);
                                self.at(t.id).outputs.push((place, one()));
                                self.dies_returns
                                    .entry((q, kind))
                                    .or_default()
                                    .push((place, tapped));
                            }
                            continue;
                        }
                        let mut variants = vec![];
                        for ((q, kind), info) in self.sorted_kinds() {
                            if !sides.contains(&q)
                                || UNKNOWN_KINDS.contains(&kind.as_str())
                                || info.token
                                || !info.card_copy // (it comes back face up: a card not known here)
                                || (where_.truthy()
                                    && !self.kind_accepts(
                                        Some(&self.definition_of(q, kind, &info)),
                                        &info,
                                        where_,
                                    ))
                            {
                                continue;
                            }
                            let place = self.rule_place(sym!("granted:{q}:{flag}:{kind}"), q);
                            let known = self.dies_returns.entry((q, kind)).or_default();
                            if !known.contains(&(place, tapped)) {
                                known.push((place, tapped));
                            }
                            for zone in BATTLEFIELD_ZONES {
                                let here = sym!("{zone}:{q}:{kind}");
                                if !self.net.has(here) {
                                    continue;
                                }
                                let mut made = (*t).clone();
                                made.id = sym!(
                                    "{}@{flag}:{kind}{}{}",
                                    t.id,
                                    tag(zone),
                                    if q == side { "" } else { ":theirs" }
                                );
                                made.label = sym!("{} -> {kind} (returns when it dies)", t.label);
                                made.reads.push((here, one()));
                                made.outputs.push((place, one()));
                                made.tell("target", kind);
                                made.tell("grantsReturn", kind);
                                variants.push(made);
                            }
                        }
                        if !variants.is_empty() && mandatory {
                            self.net.transitions.remove(t.id);
                        }
                        for variant in variants {
                            self.net.add(variant);
                        }
                    }
                }
            }
        }
    }

    /// `granted_return_deaths`: a creature whose kind holds a dies-return flag that dies: one variant of each move
    /// that kills it where it has the trigger: the flag spent and the card back onto the battlefield, a new object.
    pub fn granted_return_deaths(&mut self) {
        if self.dies_returns.is_empty() {
            return;
        }
        let mut added = vec![];
        for id in self.net.transitions.ids() {
            let mut t = (**self.net.transitions.listed(id).expect("listed")).clone();
            let leaving: Vec<(Sym, Sym, Sym)> = self
                .leaving(&t)
                .into_iter()
                .filter(|(side, kind, _)| {
                    self.dies_returns
                        .get(&(*side, *kind))
                        .is_some_and(|held| !held.is_empty())
                })
                .collect();
            if leaving.is_empty() {
                continue;
            }
            for (side, kind, zone) in leaving {
                let zones: Vec<Sym> = IN_PLAY_ZONES
                    .iter()
                    .map(|z| sym!("{z}:{side}:{kind}"))
                    .filter(|p| self.net.has(*p))
                    .collect();
                let flags = self.dies_returns[&(side, kind)].clone();
                for (place, tapped) in &flags {
                    let (place, tapped) = (*place, *tapped);
                    if zone != "gy" || self.leaving(&t).len() != 1 {
                        // all of the kind have the trigger (as many flags as creatures): this one has it
                        let every = lin(
                            1.0,
                            [(1.0, place, false)]
                                .into_iter()
                                .chain(zones.iter().map(|z| (-1.0, *z, false))),
                            0.0,
                        );
                        t.inputs.push((place, least(one(), every)));
                        continue;
                    }
                    let card = card_of(&self.net.kinds[&(side, kind)], kind);
                    let owner = if kind.starts_with("stolen:") {
                        other(side)
                    } else {
                        side
                    };
                    if !self.defines(owner, card) || !self.net.kinds.contains_key(&(owner, card)) {
                        continue;
                    }
                    // it goes to its owner's graveyard and leaves it: the count and the card's place
                    let mut made = t.clone();
                    for gone in [sym!("gy:{owner}"), sym!("gy:{owner}:{card}")] {
                        made.outputs = less(&made.outputs, Some((gone, one())));
                    }
                    let (new, ready) = (sym!("new:{owner}:{card}"), sym!("bf:{owner}:{card}"));
                    let entered = self.enter_arcs(owner, card, &self.card_def(owner, card), false);
                    made.outputs.extend(entered.into_iter().map(|(p, w)| {
                        (
                            if tapped && (p == new || p == ready) {
                                sym!("tapped:{owner}:{card}")
                            } else {
                                p
                            },
                            w,
                        )
                    }));
                    made.id = if flags.len() == 1 {
                        sym!("{id}~returns")
                    } else {
                        sym!("{id}~returns:{place}")
                    };
                    made.label = sym!("{} ({kind} returns to the battlefield)", t.label);
                    made.inputs.push((place, one()));
                    made.guards.push(some_in(place));
                    made.tell("picks", card);
                    made.tell("returns", kind);
                    added.push(made);
                    // as it was: only while one of the kind has no trigger
                    t.guards.push(Guard::le(
                        place,
                        lin(-1.0, zones.iter().map(|z| (1.0, *z, false)), -BIG_GUARD),
                    ));
                }
            }
            *self.at(id) = t;
        }
        let ids: Vec<Sym> = added.into_iter().map(|t| self.net.add(t)).collect();
        self.picked_enters(Some(&ids));
    }

    /// `named_searches`: "Choose a card name; search target opponent's graveyard, hand and library for up to N cards
    /// with that name and exile them": per card name of that player's list, one move per zone searched that holds a
    /// copy the net knows; finding none is always a choice.
    pub fn named_searches(&mut self) {
        for t in self.net.transitions.all() {
            if !t.is("cast") {
                continue;
            }
            let side = who(t.side);
            let Some((most, searched, draws)) = named_search(&self.card_of_move(&t)) else {
                continue;
            };
            let foe = other(side);
            // the walker's reading of the search: a fixed exile and draw, dropped
            let fixed = [
                sym!("exile:{foe}"),
                sym!("libOut:{foe}"),
                sym!("drawReq:{side}"),
                sym!("drawReq:{foe}"),
            ];
            let left = [
                sym!("gy:{foe}"),
                sym!("hand:{foe}"),
                sym!("lib:{foe}"),
                sym!("libSeen:{foe}"),
            ];
            let t = self.at(t.id);
            t.outputs.retain(|(p, _)| !fixed.contains(p));
            t.inputs.retain(|(p, _)| !left.contains(p));
            t.tell("named", Ir::Null);
            t.tell("shuffles", foe);
            let t = t.clone();
            let mut names: Vec<Sym> = self
                .counts
                .get(&foe)
                .into_iter()
                .flat_map(|held| held.keys().copied())
                .collect();
            names.sort();
            for name in names {
                let exiled = self
                    .net
                    .place(sym!("exile:{foe}:{name}"), "card", Some(foe));
                let zones: Vec<(&str, Sym)> = ["hand", "lib", "gy"]
                    .into_iter()
                    .map(|zone| (zone, sym!("{zone}:{foe}:{name}")))
                    .filter(|(zone, place)| {
                        searched.contains(&Sym::new(zone)) && self.net.has(*place)
                    })
                    .collect();
                for first in 0..zones.len() {
                    let mut made = t.clone();
                    let mut before: Vec<Sym> = vec![]; // the zones emptied first, greedily: N less theirs is left
                    for (zone, place) in &zones[first..] {
                        let rest = lin(most as f64, before.iter().map(|p| (-1.0, *p, false)), 0.0);
                        let taken = least(rest, tok(*place));
                        made.inputs
                            .extend([(*place, taken), (sym!("{zone}:{foe}"), taken)]);
                        made.outputs
                            .extend([(sym!("exile:{foe}"), taken), (exiled, taken)]);
                        if *zone == "hand" && draws {
                            made.outputs.push((sym!("drawReq:{foe}"), taken));
                        }
                        if *zone == "lib" {
                            made.outputs.push((sym!("libOut:{foe}"), taken)); // (no mill from the top: `mills`)
                        }
                        before.push(*place);
                    }
                    let (zone, place) = zones[first];
                    let (suffix, said) = if zone == "gy" {
                        (String::new(), String::new())
                    } else {
                        (format!("@{zone}"), format!(" ({zone})"))
                    };
                    made.id = sym!("{}#named:{name}{suffix}", t.id);
                    made.label = sym!("{}, naming {name}{said}", t.label);
                    made.guards.push(some_in(place));
                    made.tell("named", name);
                    let made = mark_approximate(
                        &mut self.net,
                        &made,
                        "NamedSearch",
                        "copies in the unknown hand and library are not searched",
                    );
                    self.net.add(made);
                }
            }
        }
    }

    /// `owed_pick_moves`: a card the other player picks among their own as a move of mine resolves: one move of
    /// theirs per card of their list it may take; none when they have no such card.
    pub fn owed_pick_moves(&mut self) {
        let mut asked: Vec<_> = self
            .owed_picks
            .iter()
            .map(|(owed, pick)| (*owed, pick.clone()))
            .collect();
        asked.sort_by_key(|(owed, _)| *owed);
        for (owed, (edge, source, target, card)) in asked {
            let owner = part(owed, 1);
            let index = owed
                .as_str()
                .rsplit_once(':')
                .map_or("", |(_, index)| index);
            let base = Transition {
                inputs: vec![(owed, one())],
                provenance: ir!({"card": card, "owes": owed}),
                ..Transition::new(
                    sym!("pick:{owner}:{card}:{index}"),
                    "trigger",
                    Some(owner),
                    Some(card),
                    sym!("{owner} picks for {card}"),
                )
            };
            let mut picked = self.expand_picked(&base, &[(edge.clone(), source, target)]);
            picked.retain(|t| t.id != base.id);
            let zone = format!(
                "{}:{owner}:",
                if source == "library" { "lib" } else { "gy" }
            );
            let named: Set<Sym> = picked
                .iter()
                .flat_map(|t| &t.inputs)
                .map(|(p, _)| *p)
                .filter(|p| p.starts_with(&zone))
                .collect();
            for t in picked {
                self.net.add(t);
            }
            if edge.get("optional").truthy() {
                self.net.add(Transition {
                    id: sym!("{}:declined", base.id),
                    label: sym!("{owner} takes no card for {card}"),
                    ..base.clone()
                });
            }
            let mut named: Vec<Sym> = named.into_iter().collect();
            named.sort();
            let none = named.split_first().map(|(first, others)| {
                Guard::le(
                    *first,
                    lin(0.0, others.iter().map(|p| (-1.0, *p, false)), -BIG_GUARD),
                )
            });
            self.net.add(Transition {
                urgent: true,
                inputs: vec![(owed, tok(owed))],
                guards: [some_in(owed)].into_iter().chain(none).collect(),
                ..Transition::new(
                    sym!("{}:none", base.id),
                    "clear",
                    Some(owner),
                    Some(card),
                    sym!("{owner} has no card to pick for {card}"),
                )
            });
        }
    }

    /// `owed_picks_first`: no step ends and nobody has priority before the cards owed are picked (CR 608.2).
    pub fn owed_picks_first(&mut self) {
        let mut owed: Vec<Sym> = self.owed_picks.keys().copied().collect();
        owed.sort();
        self.nobody_before(&owed.into_iter().map(waits_for).collect::<Vec<_>>());
    }

    /// `searches_of_the_target`: a search the controller of the targeted permanent makes is left to that player.
    pub fn searches_of_the_target(&mut self) {
        if self.finders.is_empty() {
            return;
        }
        let finders = self.finders.clone();
        for id in self.net.transitions.ids() {
            let t = self.net.transitions.listed(id).expect("listed");
            if !t.outputs.iter().any(|(p, _)| finders.contains_key(p)) {
                continue;
            }
            let whose = if !t.told("target").truthy() {
                None
            } else if let Some(q) = t.told("targetKind").items().first() {
                Some(text_of(q))
            } else if id.contains(":mine") {
                Some(who(t.side))
            } else {
                Some(other(who(t.side)))
            };
            self.at(id)
                .outputs
                .retain(|(p, _)| finders.get(p).is_none_or(|q| Some(*q) == whose));
        }
    }

    /// `picked_enters`: a card a pick puts onto the battlefield has its enter triggers there, as when it is cast.
    /// `only`: these moves alone.
    pub fn picked_enters(&mut self, only: Option<&[Sym]>) {
        for id in only.map_or_else(|| self.net.transitions.ids(), <[Sym]>::to_vec) {
            self.picked_enter(id);
        }
    }

    /// `_picked_enter`: the enter triggers of the cards the move picks onto the battlefield; it is replaced by its
    /// variants.
    pub fn picked_enter(&mut self, id: Sym) {
        let t = self.net.transitions.need(id);
        let name = t.told("picks").clone();
        if !name.truthy() || t.told("entered").truthy() {
            return;
        }
        let side = who(t.side);
        let lands = |held: Sym| {
            t.outputs
                .iter()
                .map(|(p, _)| parts(*p))
                .find(|(zone, _, kind)| IDLE_ZONES.contains(zone) && held == **kind)
                .map(|(_, q, _)| Sym::new(q))
        };
        // the cards it puts there: one, or each of the X it picks (`name+name`)
        let mut entering: Vec<(Sym, Vec<Entry>, bool)> = vec![];
        let mut conditioned: Vec<Sym> = vec![];
        let mut quiet: Vec<Sym> = vec![];
        for card in self.picked_cards(side, text_of(&name)) {
            let (owner, stolen) = (lands(card), lands(sym!("stolen:{card}")));
            let its = |q: Sym| sym!("{q}:{card}");
            let mut entries = owner
                .and_then(|q| self.etb.get(&its(q)).cloned())
                .unwrap_or_default();
            if let Some(controller) = owner.or(stolen) {
                let kind = if owner.is_some() {
                    card
                } else {
                    sym!("stolen:{card}")
                };
                let (stops, always) = self.quiet_places(controller, kind, controller, false);
                if always {
                    continue; // its own static stops its enter triggers (`_quiet_places`)
                }
                for q in stops {
                    if !quiet.contains(&q) {
                        quiet.push(q);
                    }
                }
            }
            if let Some(stolen) = stolen.filter(|_| entries.is_empty()) {
                // another player's card entering under my control: its enter triggers are mine, so what they do to
                // "you" and "an opponent" is seen from my side (CR 603.3a)
                entries = self
                    .etb
                    .get(&its(other(stolen)))
                    .into_iter()
                    .flatten()
                    .map(mirrored_arcs)
                    .collect();
            }
            if !entries.is_empty() {
                entering.push((card, entries, stolen.is_some()));
            }
            let Some(owner) = owner else { continue };
            for (k, (entry, condition)) in self
                .etb_if
                .get(&its(owner))
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .enumerate()
            {
                if condition.0 != WAS_CAST {
                    // an enter trigger with a condition: it waits on the stack and does its effect if the condition
                    // holds as it resolves, else nothing (CR 603.4)
                    conditioned.push(self.pending_enter(
                        side,
                        card,
                        &format!("if{k}"),
                        &entry,
                        Some(condition),
                        false,
                    ));
                }
            }
            if t.takes(sym!("gy:{owner}:{card}")) {
                for (k, entry, may) in self
                    .graveyard_etb
                    .get(&its(owner))
                    .cloned()
                    .unwrap_or_default()
                {
                    conditioned.push(self.pending_enter(
                        side,
                        card,
                        &format!("gy{k}"),
                        &entry,
                        None,
                        may,
                    ));
                }
            }
        }
        if entering.is_empty() && conditioned.is_empty() {
            return;
        }
        self.net.transitions.remove(id);
        let mut t = (*t).clone();
        t.tell("entered", name);
        if !quiet.is_empty() {
            // while a suppression is there, the cards enter triggering nothing (`_quiet_places`)
            let (off, on) = self.quiet_guards(&quiet);
            let mut silent = t.clone();
            silent.id = sym!("{}~quiet", t.id);
            silent.guards.push(on);
            self.net.add(silent);
            t.guards.push(off);
        }
        t.outputs
            .extend(conditioned.into_iter().map(|place| (place, one())));
        let mut picks: Map<Sym, Vec<(Ir, Sym, Sym)>> = Map::default();
        for (card, entries, theirs) in entering {
            for (k, entry) in entries.into_iter().enumerate() {
                if !entry.2.is_empty() && !theirs {
                    // a trigger with a target: it waits on the stack as its own move (`trig:`), its targets read on
                    // its card's rules once the move has resolved (CR 603.3d)
                    let place = self.pending_enter(side, card, &k.to_string(), &entry, None, false);
                    t.outputs.push((place, one()));
                    continue;
                }
                t.inputs.extend(entry.0);
                t.outputs.extend(entry.1);
                if !entry.2.is_empty() {
                    picks.entry(card).or_default().extend(entry.2);
                }
            }
        }
        let card = t.card;
        let mut variants = vec![t];
        for (chooser, mine) in picks {
            // a target its trigger chooses is read on that card's own rules, not the spell's
            let reader = if self.defines(side, chooser) {
                Some(chooser)
            } else {
                card
            };
            variants = variants
                .into_iter()
                .flat_map(|v| self.expand_picks(&Transition { card: reader, ..v }, &mine))
                .map(|v| Transition { card, ..v })
                .collect();
        }
        for variant in variants {
            self.net.add(variant);
        }
    }

    /// `_picked_cards`: the cards a pick names, one per copy: `a`, or the X a move picks (`a+2xb`).
    pub fn picked_cards(&self, side: Sym, label: Sym) -> Vec<Sym> {
        let known =
            |card: &str| self.defines(side, card.into()) || self.defines(other(side), card.into());
        let mut cards = vec![];
        for part in label.as_str().split('+') {
            let many = part.split_once('x').filter(|(n, card)| {
                !n.is_empty()
                    && n.bytes().all(|b| b.is_ascii_digit())
                    && !known(part)
                    && known(card)
            });
            match many {
                Some((n, card)) => {
                    cards.extend(std::iter::repeat_n(Sym::new(card), n.parse().unwrap_or(0)))
                }
                None => cards.push(part.into()),
            }
        }
        cards
    }

    /// `_pending_enter`: an enter trigger of `card` put on the stack by a move: its place and, once, its resolution
    /// with a variant per target; under a `condition` (a place and its least count), nothing where it fails.
    pub fn pending_enter(
        &mut self,
        side: Sym,
        card: Sym,
        k: &str,
        entry: &Entry,
        condition: Option<(Sym, f64)>,
        optional: bool,
    ) -> Sym {
        let place = sym!("trig:{side}:{card}:enter{k}");
        if self.net.has(place) {
            return place;
        }
        self.net
            .place_as(place, "event", Some(side), "enters", true);
        let id = sym!("trigger:{side}:{card}:enter{k}");
        let base = Transition {
            inputs: [(place, one())]
                .into_iter()
                .chain(entry.0.iter().copied())
                .collect(),
            outputs: entry.1.clone(),
            guards: condition
                .iter()
                .map(|(held, n)| Guard::ge(*held, constant(*n)))
                .collect(),
            provenance: ir!({"card": card, "path": "enters"}),
            ..Transition::new(
                id,
                "trigger",
                Some(side),
                Some(card),
                sym!("{card} trigger (enters)"),
            )
        };
        for variant in self.expand_picks(&base, &entry.2) {
            self.net.add(variant);
        }
        let nothing = |id: Sym, label: Sym| Transition {
            inputs: vec![(place, one())],
            provenance: ir!({"card": card, "path": "enters", "declined": true}),
            ..Transition::new(id, "trigger", Some(side), Some(card), label)
        };
        if optional {
            self.net.add(nothing(
                sym!("{id}:declined"),
                sym!("{card} trigger declined"),
            ));
        }
        if let Some((held, n)) = condition {
            let mut unmet = nothing(
                sym!("{id}:unmet"),
                sym!("{card} trigger (enters, no effect)"),
            );
            unmet.guards.push(Guard::le(held, constant(n - 1.0)));
            self.net.add(unmet);
        }
        place
    }

    /// `graveyard_enter_returns`: resolve each `graveyard_entry` trigger: the card leaves its owner's graveyard and
    /// enters attached to the creature that entered, in whichever kind that creature now is.
    pub fn graveyard_enter_returns(&mut self) {
        for (side, name, index, place, _, optional) in self.graveyard_entries.clone() {
            let definition = self.card_def(side, name);
            let haste = self
                .attached
                .get(&sym!("{side}:{name}"))
                .is_some_and(|a| a.get("keywords").items().iter().any(|k| *k == *"haste"));
            let provenance = ir!({"card": name, "ability": index, "path": format!("rules[{index}].effects"), "zone": "graveyard"});
            for split in self.net.places_from(&format!("{place}@")) {
                let entered = Sym::new(&split.as_str()[place.len() + 1..]);
                let q = self
                    .net
                    .kinds
                    .keys()
                    .find(|(s, k)| *k == entered && self.net.has(sym!("bf:{s}:{k}")))
                    .map(|(s, _)| *s);
                let card = q.and_then(|q| self.net.kinds[&(q, entered)].card);
                let label = format!("{name} trigger ({entered} enters)");
                let id = format!("trigger:{side}:{name}:{index}@{entered}");
                let (ends, said) = if optional {
                    ("declined", "declined")
                } else {
                    ("gone", "not in the graveyard")
                };
                self.net.add(Transition {
                    inputs: vec![(split, one())],
                    guards: if optional {
                        vec![]
                    } else {
                        vec![none_in(sym!("gy:{side}:{name}"))]
                    },
                    provenance: provenance.with("declined", true),
                    ..Transition::new(
                        sym!("{id}:{ends}"),
                        "trigger",
                        Some(side),
                        Some(name),
                        sym!("{label}: {said}"),
                    )
                });
                let (Some(q), Some(card)) = (q, card) else {
                    continue;
                };
                let entering = self.enter_arcs(side, name, &definition, false);
                for (kind, inputs, reads, outputs) in self
                    .attach_arcs
                    .get(&(side, name))
                    .cloned()
                    .unwrap_or_default()
                {
                    let ready = sym!("bf:{q}:{kind}");
                    if self.net.kinds.get(&(q, kind)).and_then(|info| info.card) != Some(card)
                        || !inputs.iter().chain(&reads).any(|(p, _)| *p == ready)
                    {
                        continue;
                    }
                    for zone in ["bf", "new"] {
                        let (ins, reads, outs) =
                            Self::attached_in_zone(q, kind, zone, haste, &inputs, &reads, &outputs);
                        self.net.add(Transition {
                            inputs: [
                                (split, one()),
                                (sym!("gy:{side}:{name}"), one()),
                                (sym!("gy:{side}"), one()),
                            ]
                            .into_iter()
                            .chain(ins)
                            .collect(),
                            reads,
                            outputs: entering.iter().copied().chain(outs).collect(),
                            provenance: provenance.with("returns", name).with("enchants", kind),
                            ..Transition::new(
                                sym!("{id}^{kind}{}", tag(zone)),
                                "trigger",
                                Some(side),
                                Some(name),
                                sym!("{label}: returns attached to {kind}"),
                            )
                        });
                    }
                }
            }
        }
    }

    /// `_attached_in_zone`: the arcs of an Aura's attachment, made on a ready creature, on a creature of `kind` in
    /// `zone`: one that just arrived stays so, unless the Aura grants haste, which readies it.
    pub fn attached_in_zone(
        q: Sym,
        kind: Sym,
        zone: &str,
        haste: bool,
        inputs: &Arcs,
        reads: &Arcs,
        outputs: &Arcs,
    ) -> (Arcs, Arcs, Arcs) {
        if zone == "bf" {
            return (inputs.clone(), reads.clone(), outputs.clone());
        }
        let (ready, new) = (sym!("bf:{q}:{kind}"), sym!("new:{q}:{kind}"));
        let mut ins: Arcs = inputs
            .iter()
            .map(|(p, w)| (if *p == ready { new } else { *p }, *w))
            .collect();
        let mut rds: Arcs = reads.iter().filter(|(p, _)| *p != ready).copied().collect();
        let mut outs = outputs.clone();
        if reads.iter().any(|(p, _)| *p == ready) {
            if haste {
                ins.push((new, one()));
                outs.push((ready, one()));
            } else {
                rds.push((new, one()));
            }
        } else if !haste {
            let there = format!("bf:{q}:");
            for (p, _) in outs.iter_mut().filter(|(p, _)| p.starts_with(&there)) {
                *p = sym!("new:{}", &p.as_str()[3..]);
            }
        }
        (ins, rds, outs)
    }

    /// `exile_instead`: a card that reaches a graveyard while that graveyard is replaced by exile goes on to exile. The
    /// cards that were there before stay (CR 614.1a): `keeps:side:card` counts them (`graveyard_stays`).
    pub fn exile_instead(&mut self) {
        let mut sides: Vec<Sym> = self.gy_exile.iter().copied().collect();
        sides.sort();
        for q in sides {
            for (card, _) in self.sorted_definitions(q) {
                let place = sym!("gy:{q}:{card}");
                if !self.net.has(place) {
                    continue;
                }
                let keeps = self
                    .net
                    .place_as(sym!("keeps:{q}:{card}"), "rule", Some(q), "", false);
                self.net.add(Transition {
                    inputs: vec![(place, one()), (sym!("gy:{q}"), one())],
                    guards: vec![
                        some_in(sym!("gyExile:{q}")),
                        Guard::ge(place, lin(1.0, [(1.0, keeps, false)], 0.0)),
                    ],
                    outputs: vec![(sym!("exile:{q}"), one())],
                    urgent: true,
                    provenance: ir!({"card": card, "path": "replaceGraveyardDestination"}),
                    ..Transition::new(
                        sym!("exileInstead:{q}:{card}"),
                        "replacement",
                        Some(q),
                        Some(card),
                        sym!("{card} is exiled instead"),
                    )
                });
            }
        }
    }

    /// `own_discards_named`: "discard a card" of the effect's controller's own choice: one move per card of theirs;
    /// the unnamed move stays, for a hand the net cannot name.
    pub fn own_discards_named(&mut self) {
        for t in self.net.transitions.all() {
            let Some(side) = t.side else { continue };
            if t.told("discards").truthy() || t.told("discardNamed").truthy() {
                continue;
            }
            let (hand, discarded) = (sym!("hand:{side}"), sym!("discarded:{side}"));
            let asks =
                t.outputs
                    .iter()
                    .find(|(p, _)| *p == discarded)
                    .is_some_and(|(_, w)| match w.node() {
                        Node::Least(a, b) => {
                            a.constant() == Some(1.0)
                                && b.as_lin()
                                    .is_some_and(|b| b.terms.len() == 1 && b.terms[0].place == hand)
                        }
                        _ => false,
                    });
            if !asks {
                continue;
            }
            for (card, _) in self.sorted_definitions(side) {
                let held = sym!("hand:{side}:{card}");
                if !self.net.has(held) {
                    continue;
                }
                let yard = self.net.place(sym!("gy:{side}:{card}"), "card", Some(side));
                let mut made = (*t).clone();
                made.id = sym!("{}-{card}", t.id);
                made.label = sym!("{}, discarding {card}", t.label);
                made.inputs.push((held, one()));
                made.outputs.push((yard, one()));
                made.tell("discards", card);
                self.net.add(made);
            }
        }
    }

    /// `target_controller_draws`: "the controller of the chosen target draws N": only the chosen permanent's
    /// controller draws.
    pub fn target_controller_draws(&mut self) {
        for t in self.net.transitions.all() {
            let Some(aimed) = t
                .told("targetKind")
                .items()
                .first()
                .filter(|_| t.side.is_some() && t.told("targetId").truthy())
            else {
                continue;
            };
            let draws = self
                .rules_of_move(&t)
                .iter()
                .flat_map(|r| r.get("effects").items())
                .any(|e| {
                    let player = e.get("player");
                    e.kind() == "drawCards"
                        && player.kind() == "controllerOf"
                        && player.get("object").kind() == "chosenTarget"
                        && player.get("object").get("id") == t.told("targetId")
                });
            if draws {
                let gone = sym!("drawReq:{}", other(text_of(aimed)));
                self.at(t.id).outputs.retain(|(p, _)| *p != gone);
            }
        }
    }

    /// `dredges`: dredge N (CR 702.52): a draw replaced by milling N cards and returning the card to hand.
    pub fn dredges(&mut self) {
        for side in self.net.players.clone() {
            let request = sym!("drawReq:{side}");
            if !self.net.has(request) {
                continue;
            }
            for (name, definition) in self.sorted_definitions(side) {
                let count = definition
                    .get("rules")
                    .items()
                    .iter()
                    .find(|rule| {
                        rule.kind() == "keywordAbility" && rule.get("ability").kind() == "dredge"
                    })
                    .map_or(0.0, |rule| {
                        number(rule.get("ability").get("count").get("value"))
                    });
                if count < 1.0 {
                    continue;
                }
                let milled = constant(count);
                let yard = self.net.place(sym!("gy:{side}:{name}"), "card", Some(side));
                self.net.add(Transition {
                    inputs: vec![
                        (request, one()),
                        (sym!("lib:{side}"), milled),
                        (yard, one()),
                        (sym!("gy:{side}"), one()),
                    ],
                    outputs: vec![
                        (sym!("libOut:{side}"), milled),
                        (sym!("gy:{side}"), milled),
                        (sym!("hand:{side}"), one()),
                        (sym!("hand:{side}:{name}"), one()),
                    ],
                    provenance: ir!({"card": name, "path": "dredge"}),
                    ..Transition::new(
                        sym!("dredge:{side}:{name}"),
                        "dredge",
                        Some(side),
                        Some(name),
                        sym!("{side} dredges {name} ({})", count as i64),
                    )
                });
            }
        }
    }

    /// `unseen_draws`: a draw of the opponent's from a library I have not seen may be any card of its list, each a
    /// draw of its own.
    pub fn unseen_draws(&mut self) {
        for side in self.net.players.clone() {
            let request = sym!("drawReq:{side}");
            if side == "me" || !self.net.has(request) {
                continue;
            }
            let (library, known) = (sym!("lib:{side}"), sym!("known:{side}"));
            let unseen = Guard::le(
                sym!("libSeen:{side}"),
                lin(-1.0, [(1.0, library, false)], -1e9),
            );
            let guards: Vec<Guard> = [unseen]
                .into_iter()
                .chain(self.net.has(known).then(|| waits_for(known)))
                .collect();
            for (name, definition) in self.sorted_definitions(side) {
                if is_type(&definition, "Token".into()) {
                    continue;
                }
                let held = self
                    .net
                    .place(sym!("hand:{side}:{name}"), "card", Some(side));
                let drawn = [
                    (sym!("hand:{side}"), one()),
                    (sym!("libOut:{side}"), one()),
                    (held, one()),
                ];
                self.net.add(Transition {
                    inputs: vec![(request, one()), (library, one())],
                    guards: guards.clone(),
                    outputs: drawn
                        .into_iter()
                        .chain(self.signal(sym!("cardDrawn:{side}"), None))
                        .collect(),
                    provenance: ir!({"card": name, "unseen": true}),
                    ..Transition::new(
                        sym!("draw:{side}:{name}@unseen"),
                        "draw",
                        Some(side),
                        Some(name),
                        sym!("{side} draws {name} (unseen)"),
                    )
                });
            }
        }
    }

    /// A move that puts the top `n` cards of a library onto the battlefield face down has a second one for a library that holds
    /// fewer, so that the first says how many there are (`enters_attached` asks for a number).
    pub fn arrivals_from_no_library(&mut self) {
        for t in self.net.transitions.all() {
            for side in self.net.players.clone() {
                let (library, hidden) = (sym!("lib:{side}"), sym!("new:{side}:{FACE_DOWN}"));
                let Some((_, there)) = t.outputs.iter().find(|(p, _)| *p == hidden).copied() else {
                    continue;
                };
                let asked = match there.node() {
                    Node::Least(asked, held) if *held == tok(library) => asked.constant(),
                    _ => None,
                };
                let Some(n) = asked else {
                    continue; // (a number the move reads)
                };
                let mut fewer = (*t).clone();
                fewer.id = sym!("{}:noLibrary", t.id);
                fewer.label = sym!("{} (too few cards in the library)", t.label);
                fewer.guards.push(Guard::le(library, constant(n - 1.0)));
                fewer.tell("noLibrary", true);
                self.net.add(fewer);
                let all = self.at(t.id);
                all.guards.push(Guard::ge(library, constant(n)));
                for (_, weight) in all.inputs.iter_mut().chain(&mut all.outputs) {
                    if *weight == there {
                        *weight = constant(n);
                    }
                }
            }
        }
    }

    /// `draws_at_once`: a draw a step, spell or ability asks for happens as it is asked (CR 121.1, 608.2).
    pub fn draws_at_once(&mut self) {
        let mut waits: Vec<Guard> = self
            .net
            .players
            .iter()
            .map(|q| sym!("drawReq:{q}"))
            .filter(|p| self.net.has(*p))
            .map(waits_for)
            .collect();
        // the target of a fused spell's later half is chosen as it is cast (`_fused_half`)
        let mut chosen: Vec<Sym> = self.fuse_choices.iter().copied().collect();
        chosen.sort();
        waits.extend(chosen.into_iter().map(waits_for));
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if t.is("pass") {
                t.guards.extend(&waits);
            }
        }
    }

    /// `draws_atomic`: the cards one request asks a player to draw are drawn as one event (CR 121.2, 608.2c): once
    /// its first card is drawn, no other move is made until the request is done. Run last.
    pub fn draws_atomic(&mut self) {
        let mut locks: Vec<(Sym, Sym)> = vec![];
        for q in self.net.players.clone() {
            let request = sym!("drawReq:{q}");
            if !self.net.has(request) {
                continue;
            }
            let drawers: Vec<Sym> = self
                .net
                .transitions
                .values()
                .filter(|t| !t.urgent && t.takes(request))
                .map(|t| t.id)
                .collect();
            if drawers.is_empty() {
                continue;
            }
            let lock = self.rule_place(sym!("drawing:{q}"), q);
            for id in drawers {
                self.at(id).outputs.push((lock, one()));
            }
            locks.push((request, lock));
        }
        if locks.is_empty() {
            return;
        }
        // the request done (none asked) while the mark is on: request <= big * (1 - mark), at least 0
        let waits: Vec<Guard> = locks
            .iter()
            .map(|(request, lock)| {
                Guard::le(*request, lin(1e6, [(-1e6, *lock, false)], 0.0)).family(Family::Order)
            })
            .collect();
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if t.urgent || t.inputs.iter().any(|(p, _)| p.starts_with("drawReq:")) {
                continue;
            }
            t.guards.extend(&waits);
            t.resets.extend(locks.iter().map(|(_, lock)| *lock));
        }
    }

    /// A request of `q`'s waits for the draws asked of them.
    fn after_draws(&self, q: Sym) -> Option<Guard> {
        let request = sym!("drawReq:{q}");
        self.net.has(request).then(|| waits_for(request))
    }

    /// `discard_requests`: a discard a spell or ability asks of a target player happens as it resolves, after its
    /// draws, one card at a time; mine by name, the opponent's forced and unnamed.
    pub fn discard_requests(&mut self) {
        let mut requests = self.net.places_from("discardReq:");
        let mut others: Vec<Sym> = self.discard_unless.keys().copied().collect();
        others.sort();
        requests.extend(others);
        for place in requests.iter().copied() {
            let plain = place.starts_with("discardReq:");
            let way_out = self.discard_unless.get(&place).cloned();
            let after_zone = place.as_str().split_once(':').map_or("", |(_, rest)| rest);
            let q = way_out
                .as_ref()
                .map_or_else(|| after_zone.into(), |(q, _, _)| *q);
            let hand = sym!("hand:{q}");
            let after = self.after_draws(q);
            let base = if plain {
                format!("discard:{q}")
            } else {
                format!(
                    "discard:{q}@{}",
                    after_zone
                        .rsplit_once(':')
                        .map_or(after_zone, |(head, _)| head)
                )
            };
            let moved: Arcs = vec![(sym!("gy:{q}"), one()), (sym!("discarded:{q}"), one())];
            let prov = ir!({"request": place});
            let discards = |id: String, card: Option<Sym>, label: Sym| Transition {
                inputs: vec![(place, one()), (hand, one())],
                outputs: moved.clone(),
                guards: after.into_iter().collect(),
                provenance: prov.clone(),
                ..Transition::new(id, "discard", Some(q), card, label)
            };
            let empty = discards(
                format!("{base}:none"),
                None,
                sym!("{q} has no card left to discard"),
            );
            self.net.add(Transition {
                inputs: vec![(place, one())],
                outputs: vec![],
                guards: [none_in(hand)].into_iter().chain(after).collect(),
                urgent: true,
                ..empty
            });
            if q != "me" {
                self.net.add(Transition {
                    urgent: true,
                    ..discards(base, None, sym!("{q} discards a card"))
                });
                continue;
            }
            let names: Vec<(Sym, Ir)> = self
                .sorted_definitions(q)
                .into_iter()
                .filter(|(c, _)| self.net.has(sym!("hand:{q}:{c}")))
                .collect();
            let hidden = Guard::ge(
                hand,
                lin(
                    1.0,
                    names
                        .iter()
                        .map(|(c, _)| (1.0, sym!("hand:{q}:{c}"), false)),
                    0.0,
                ),
            );
            let unnamed = sym!("{q} discards a card the net does not name");
            // no named card in hand: no choice
            let forced = discards(format!("{base}:hidden"), None, unnamed);
            self.net.add(Transition {
                guards: [hidden]
                    .into_iter()
                    .chain(names.iter().map(|(c, _)| none_in(sym!("hand:{q}:{c}"))))
                    .chain(after)
                    .collect(),
                urgent: true,
                ..forced
            });
            if !names.is_empty() {
                let maybe = discards(format!("{base}:hidden?"), None, unnamed);
                self.net.add(Transition {
                    guards: [hidden].into_iter().chain(after).collect(),
                    ..maybe
                });
            }
            if plain {
                self.named_request_discards(
                    place,
                    q,
                    &names.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
                );
            }
            for (c, definition) in names {
                let yard = self.net.place(sym!("gy:{q}:{c}"), "card", Some(q));
                let mut t = discards(format!("{base}:{c}"), Some(c), sym!("{q} discards {c}"));
                t.inputs.push((sym!("hand:{q}:{c}"), one()));
                t.outputs.push((yard, one()));
                t.tell("discards", c);
                self.net.add(t.clone());
                if let Some((_, whole, where_)) = way_out
                    .as_ref()
                    .filter(|(_, _, where_)| self.card_matches(&definition, where_))
                {
                    // the way out: this one card for the whole count, before any other is discarded
                    let _ = where_;
                    t.id = sym!("{}~instead", t.id);
                    t.label = sym!("{} instead", t.label);
                    t.inputs[0].1 = *whole;
                    t.tell("instead", true);
                    self.net.add(t);
                }
            }
        }
        // the discards are made as the effect resolves: no player gets priority (CR 608.2) until the last one
        self.nobody_before(&requests.into_iter().map(waits_for).collect::<Vec<_>>());
    }

    /// The cards an effect discards at random (`randomDiscard:`), one at a time once it has given its own: each card of the
    /// hand by name, by chance (`chance`); the opponent's unnamed. No player gets priority before the last one.
    pub fn random_discards(&mut self) {
        let requests = self.net.places_from("randomDiscard:");
        for request in requests.iter().copied() {
            let (_, q, _) = parts(request);
            let q = Sym::new(q);
            let hand = sym!("hand:{q}");
            let after = self.after_draws(q);
            let base = format!("discard:{q}@random");
            let discards = |id: String, card: Option<Sym>, label: Sym| Transition {
                inputs: vec![(request, one()), (hand, one())],
                outputs: vec![(sym!("gy:{q}"), one()), (sym!("discarded:{q}"), one())],
                guards: after.into_iter().collect(),
                provenance: ir!({"request": request}),
                ..Transition::new(id, "discard", Some(q), card, label)
            };
            let empty = discards(
                format!("{base}:none"),
                None,
                sym!("{q} has no card left to discard"),
            );
            self.net.add(Transition {
                inputs: vec![(request, one())],
                outputs: vec![],
                guards: [none_in(hand)].into_iter().chain(after).collect(),
                urgent: true,
                ..empty
            });
            if q != "me" {
                self.net.add(Transition {
                    urgent: true,
                    ..discards(base, None, sym!("{q} discards a card at random"))
                });
                continue;
            }
            let names: Vec<Sym> = self
                .sorted_definitions(q)
                .into_iter()
                .map(|(c, _)| c)
                .filter(|c| self.net.has(sym!("{hand}:{c}")))
                .collect();
            let held = names.iter().map(|c| (1.0, sym!("{hand}:{c}"), false));
            let mut hidden = discards(
                format!("{base}:hidden"),
                None,
                sym!("{q} discards at random a card the net does not name"),
            );
            hidden.guards.push(Guard::ge(hand, lin(1.0, held, 0.0)));
            hidden.tell("chance", true);
            self.net.add(hidden);
            for c in names {
                let yard = self.net.place(sym!("gy:{q}:{c}"), "card", Some(q));
                let mut t = discards(
                    format!("{base}:{c}"),
                    Some(c),
                    sym!("{q} discards {c} at random"),
                );
                t.inputs.push((sym!("{hand}:{c}"), one()));
                t.outputs.push((yard, one()));
                t.tell("discards", c);
                t.tell("chance", true);
                self.net.add(t);
            }
        }
        self.nobody_before(&requests.into_iter().map(waits_for).collect::<Vec<_>>());
    }

    /// `put_back_requests`: cards a player puts back from their hand into their library, one at a time, the last one
    /// put being the top one.
    pub fn put_back_requests(&mut self) {
        let requests = self.net.places_from("putBackReq:");
        for place in requests.iter().copied() {
            let (_, q, where_) = parts(place);
            let (q, where_) = (Sym::new(q), Sym::new(where_));
            let (hand, library) = (sym!("hand:{q}"), sym!("lib:{q}"));
            let after = self.after_draws(q);
            let base = format!("putBack:{q}:{where_}");
            let prov = ir!({"request": place, "putsBack": where_});
            self.net.add(Transition {
                inputs: vec![(place, one())],
                guards: [none_in(hand)].into_iter().chain(after).collect(),
                urgent: true,
                provenance: prov.clone(),
                ..Transition::new(
                    sym!("{base}:none"),
                    "putBack",
                    Some(q),
                    None,
                    sym!("{q} has no card left to put back"),
                )
            });
            let names: Vec<Sym> = if q == "me" {
                self.sorted_definitions(q)
                    .into_iter()
                    .map(|(c, _)| c)
                    .filter(|c| {
                        self.net.has(sym!("{hand}:{c}")) && self.net.has(sym!("{library}:{c}"))
                    })
                    .collect()
            } else {
                vec![]
            };
            let blind = if where_ == "top" {
                prov.with("topHidden", q)
            } else {
                prov.clone()
            };
            let unnamed = Transition {
                urgent: true,
                inputs: vec![(place, one()), (hand, one())],
                outputs: vec![(library, one())],
                provenance: blind,
                guards: names
                    .iter()
                    .map(|c| none_in(sym!("{hand}:{c}")))
                    .chain(after)
                    .collect(),
                ..Transition::new(
                    sym!("{base}:hidden"),
                    "putBack",
                    Some(q),
                    None,
                    sym!("{q} puts back a card the net does not name"),
                )
            };
            self.net.add(unnamed.clone());
            if !names.is_empty() {
                let hidden = Guard::ge(
                    hand,
                    lin(
                        1.0,
                        names.iter().map(|c| (1.0, sym!("{hand}:{c}"), false)),
                        0.0,
                    ),
                );
                self.net.add(Transition {
                    id: sym!("{base}:hidden?"),
                    urgent: false,
                    guards: [hidden].into_iter().chain(after).collect(),
                    ..unnamed
                });
            }
            for c in names {
                let puts = prov.with("puts", c);
                self.net.add(Transition {
                    inputs: vec![(place, one()), (hand, one()), (sym!("{hand}:{c}"), one())],
                    outputs: vec![(sym!("{library}:{c}"), one()), (library, one())],
                    guards: after.into_iter().collect(),
                    provenance: if where_ == "top" {
                        puts.with("toTop", c)
                    } else {
                        puts
                    },
                    ..Transition::new(
                        sym!("{base}:{c}"),
                        "putBack",
                        Some(q),
                        Some(c),
                        sym!("{q} puts {c} on the {where_} of the library"),
                    )
                });
            }
        }
        // (part of the resolution: nobody has priority until the last one)
        self.nobody_before(&requests.into_iter().map(waits_for).collect::<Vec<_>>());
    }

    /// `look_requests`: surveil and scry (CR 701.25, 701.18), one card looked at after another.
    pub fn look_requests(&mut self) {
        let requests = self.net.places_from("lookReq:");
        let mut first: Map<Sym, Vec<Guard>> = Map::default();
        for place in requests.iter().copied() {
            let (q, which, when) = (part(place, 1), part(place, 2), part(place, 3));
            let (library, base) = (sym!("lib:{q}"), format!("look:{q}:{which}:{when}"));
            if when == "first" {
                first
                    .entry(sym!("drawReq:{q}"))
                    .or_default()
                    .push(waits_for(place));
            }
            let after = if when == "then" {
                self.after_draws(q)
            } else {
                None
            };
            let prov = ir!({"request": place});
            self.net.add(Transition {
                inputs: vec![(place, tok(place))],
                guards: [none_in(library), some_in(place)]
                    .into_iter()
                    .chain(after)
                    .collect(),
                urgent: true,
                provenance: prov.clone(),
                ..Transition::new(
                    sym!("{base}:none"),
                    "look",
                    Some(q),
                    None,
                    sym!("{q} has no card left to look at"),
                )
            });
            let looks = prov.with("looks", which);
            self.net.add(Transition {
                inputs: vec![(place, tok(place))],
                guards: [some_in(place), some_in(library)]
                    .into_iter()
                    .chain(after)
                    .collect(),
                provenance: looks.with("keeps", true),
                ..Transition::new(
                    sym!("{base}:keep"),
                    "look",
                    Some(q),
                    None,
                    sym!("{q} keeps the cards on top"),
                )
            });
            if which.starts_with("order") {
                continue; // put back in any order: `turn_tree` orders the cards it sees
            }
            let (yard, down) = (which == "surveil", which == "scry");
            let to = if yard {
                "into the graveyard"
            } else {
                "on the bottom"
            };
            self.net.add(Transition {
                inputs: [(place, one())]
                    .into_iter()
                    .chain(yard.then(|| (library, one())))
                    .collect(),
                outputs: if yard {
                    vec![(sym!("libOut:{q}"), one()), (sym!("gy:{q}"), one())]
                } else {
                    vec![]
                },
                guards: after
                    .into_iter()
                    .chain(down.then(|| some_in(library)))
                    .collect(),
                provenance: if down {
                    looks.with("toBottom", q)
                } else {
                    looks
                },
                ..Transition::new(
                    sym!("{base}:away"),
                    "look",
                    Some(q),
                    None,
                    sym!("{q} puts the top card {to}"),
                )
            });
        }
        if requests.is_empty() {
            return;
        }
        self.nobody_before(&requests.into_iter().map(waits_for).collect::<Vec<_>>());
        for id in if first.is_empty() {
            vec![]
        } else {
            self.net.transitions.ids()
        } {
            let t = self.at(id);
            let asked: Set<Sym> = t
                .inputs
                .iter()
                .map(|(p, _)| *p)
                .filter(|p| first.contains_key(p))
                .collect();
            t.guards
                .extend(asked.iter().flat_map(|request| &first[request]));
        }
    }

    /// `dig_requests`: "Look at the top N cards, put M of them into your hand, the rest on the bottom": each card
    /// taken is a draw of its own among those the filter accepts, without the triggers of a draw (CR 121.6).
    pub fn dig_requests(&mut self) {
        let mut digs: Vec<_> = self
            .digs
            .iter()
            .map(|(key, dig)| (*key, dig.clone()))
            .collect();
        digs.sort_by_key(|(key, _)| *key);
        let mut waits = vec![];
        for (key, dig) in digs {
            let whose = key.as_str().rsplit_once(':').map_or("", |(head, _)| head);
            let (side, name) = whose.split_once(':').unwrap_or((whose, ""));
            let (side, name) = (Sym::new(side), Sym::new(name));
            let (left, library) = (sym!("digLeft:{key}"), sym!("lib:{side}"));
            let asked: Vec<Sym> = (0..dig.takes.len())
                .map(|j| sym!("digReq:{key}:{j}"))
                .collect();
            waits.extend(asked.iter().chain([&left]).map(|p| waits_for(*p)));
            let out = (sym!("libOut:{side}"), one());
            for (j, take) in dig.takes.iter().enumerate() {
                let (request, base) = (asked[j], format!("dig:{key}:{j}"));
                let before: Vec<Guard> = asked[..j].iter().map(|p| waits_for(*p)).collect();
                let mut prov = ir!({"card": name, "digs": key, "take": j, "rest": dig.rest, "request": request});
                if dig.milled {
                    prov = prov.with("milled", true);
                }
                self.net.add(Transition {
                    urgent: true,
                    inputs: vec![(request, tok(request))],
                    provenance: prov.clone(),
                    guards: [some_in(request), none_in(library)]
                        .into_iter()
                        .chain(before.iter().copied())
                        .collect(),
                    ..Transition::new(
                        sym!("{base}:empty"),
                        "clear",
                        Some(side),
                        Some(name),
                        sym!("{side} has no card left to take"),
                    )
                });
                let nothing = Transition {
                    inputs: vec![(request, tok(request))],
                    guards: [some_in(request)]
                        .into_iter()
                        .chain(before.iter().copied())
                        .collect(),
                    provenance: prov.with("takes", Ir::Null),
                    ..Transition::new(
                        sym!("{base}:none"),
                        "draw",
                        Some(side),
                        None,
                        sym!("{side} takes no card ({name})"),
                    )
                };
                if take.to == "battlefield" || take.to == "turns" {
                    self.net.add(nothing.clone());
                }
                for (card, definition) in self.sorted_definitions(side) {
                    let there = sym!("{library}:{card}");
                    if !self.net.has(there)
                        || (take.where_.truthy() && !self.card_matches(&definition, &take.where_))
                    {
                        continue;
                    }
                    let mut t = Transition {
                        inputs: vec![
                            (request, one()),
                            (left, one()),
                            (library, one()),
                            (there, one()),
                        ],
                        outputs: vec![out],
                        guards: before.clone(),
                        provenance: prov.with("takes", card),
                        ..Transition::new(
                            sym!("{base}:{card}"),
                            "draw",
                            Some(side),
                            Some(card),
                            sym!("{side} takes {card} ({name})"),
                        )
                    };
                    match take.to.as_str() {
                        "turns" => {
                            // the card stays where it is: it only turns the source over (`turned_by_digs`)
                            t.label = sym!("{side} reveals {card} ({name})");
                            t.outputs =
                                vec![(self.rule_place(sym!("turns:{side}:{name}"), side), one())];
                            t.inputs.truncate(2);
                            t.reads.push((there, one()));
                            self.net.add(t);
                        }
                        "held" => {
                            let held =
                                self.rule_place(sym!("held:{side}:{name}:{side}:{card}"), side);
                            t.outputs
                                .extend([(sym!("exile:{side}"), one()), (held, one())]);
                            t.tell("holds", true);
                            self.net.add(t);
                        }
                        "hand" => {
                            t.outputs.extend([
                                (sym!("hand:{side}"), one()),
                                (sym!("hand:{side}:{card}"), one()),
                            ]);
                            self.net.add(t);
                        }
                        _ if !is_type(&definition, "Instant".into())
                            && !is_type(&definition, "Sorcery".into()) =>
                        {
                            t.outputs
                                .extend(self.enter_arcs(side, card, &definition, false));
                            t.tell("picks", card);
                            let id = self.net.add(t);
                            self.picked_enter(id);
                        }
                        _ => {}
                    }
                }
                if take.to == "hand" || take.to == "held" {
                    let named = self.net.places_from(&format!("{library}:"));
                    let to = if take.to == "hand" { "hand" } else { "exile" };
                    let unknown = Guard::ge(
                        library,
                        lin(1.0, named.into_iter().map(|p| (1.0, p, false)), 0.0),
                    );
                    self.net.add(Transition {
                        inputs: vec![(request, one()), (left, one()), (library, one())],
                        outputs: vec![out, (sym!("{to}:{side}"), one())],
                        guards: [unknown].into_iter().chain(before).collect(),
                        provenance: prov.with("takes", Ir::Null),
                        ..Transition::new(
                            sym!("{base}:unknown"),
                            "draw",
                            Some(side),
                            None,
                            sym!("{side} takes an unknown card ({name})"),
                        )
                    });
                    if take.optional || take.where_.truthy() {
                        self.net.add(nothing);
                    }
                }
            }
            let put = least(tok(left), tok(library));
            let buried = dig.rest == "graveyard";
            let mut prov = ir!({"card": name, "digs": key});
            if dig.rest == "bottom" {
                prov = prov.with("topHidden", side);
            }
            self.net.add(Transition {
                urgent: true,
                inputs: buried
                    .then_some((library, put))
                    .into_iter()
                    .chain([(left, tok(left))])
                    .collect(),
                outputs: if buried {
                    vec![(sym!("gy:{side}"), put), (sym!("libOut:{side}"), put)]
                } else {
                    vec![]
                },
                guards: [some_in(left)]
                    .into_iter()
                    .chain(asked.iter().map(|p| none_in(*p)))
                    .collect(),
                provenance: prov,
                ..Transition::new(
                    sym!("dig:{key}:rest"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("{side} puts the rest away ({name})"),
                )
            });
        }
        self.nobody_before(&waits);
    }

    /// `later_triggers`: a delayed trigger that stands on its own (CR 603.7): it waits, the pass into its step fires
    /// it, and its effects are then those of any trigger.
    pub fn later_triggers(&mut self) {
        let mut later: Vec<_> = self
            .later
            .iter()
            .map(|(place, held)| (*place, *held))
            .collect();
        later.sort_by_key(|(place, _)| *place);
        for (place, (side, name, index, path, step, own)) in later {
            let pending = self.net.place_as(
                sym!("trig:{side}:{name}:later:{path}"),
                "event",
                Some(side),
                &format!("{name}: {step}"),
                true,
            );
            let phases: Vec<Sym> = self
                .net
                .players
                .iter()
                .filter(|q| **q == side || !own)
                .map(|q| phase_place(q, &step))
                .collect();
            for id in self.net.transitions.ids() {
                let t = self.at(id);
                if t.is("pass") && t.outputs.iter().any(|(p, _)| phases.contains(p)) {
                    t.transfers.push((place, pending));
                }
            }
            self.only_path = Some(sym!("{path}.effects"));
            let (inputs, outputs, picks) = self.effect_arcs(side, name, index);
            self.only_path = None;
            let mut base = Transition {
                inputs: [(pending, one())].into_iter().chain(inputs).collect(),
                outputs,
                provenance: ir!({"card": name, "ability": index, "path": path, "later": step}),
                ..Transition::new(
                    sym!("trigger:{side}:{name}:later:{path}"),
                    "trigger",
                    Some(side),
                    Some(name),
                    sym!("{name}: its delayed trigger ({step})"),
                )
            };
            let node = node_at(self.card_def(side, name).get("rules"), path);
            let due = pay_or_lose(&node);
            let won = sym!("wins:{}", other(side));
            if loses_outright(&node) {
                let won = self.net.place(won, "victory", Some(other(side)));
                base.outputs.push((won, one()));
                base.tell("loses", true);
            }
            if !due.is_null() {
                let won = self.net.place(won, "victory", Some(other(side)));
                let mut unpaid = base.clone();
                unpaid.id = sym!("{}:unpaid", base.id);
                unpaid.label = sym!("{name}: {side} does not pay and loses the game");
                unpaid.outputs = vec![(won, one())];
                unpaid.tell("loses", true);
                unpaid.tell("declined", true);
                self.net.add(unpaid);
                let (arcs, generic) = self.mana_cost_arcs(side, &due, &[], false);
                base.inputs.extend(arcs);
                base.generic = generic;
            }
            for variant in self.expand_picks(&base, &picks) {
                self.net.add(variant);
            }
        }
    }

    /// `whole_zones_left`: a spell that moves a whole hand or graveyard was cast from there: it is on the stack by
    /// then (CR 601.2a), not among the cards moved.
    pub fn whole_zones_left(&mut self) {
        for t in self.net.transitions.all() {
            if !t.is("cast") {
                continue;
            }
            let whole = t
                .inputs
                .iter()
                .filter(|(p, w)| (p.starts_with("hand:") || p.starts_with("gy:")) && *w == tok(*p));
            for (place, all) in whole {
                let gone: f64 = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| p == place)
                    .map(|(_, w)| w.constant().unwrap_or(0.0))
                    .sum();
                if gone == 0.0 {
                    continue;
                }
                let left = lin(-gone, [(1.0, *place, false)], 0.0);
                for (_, w) in self.at(t.id).outputs.iter_mut().filter(|(_, w)| w == all) {
                    *w = left;
                }
            }
        }
    }

    /// `target_mana_values`: "you lose life equal to its mana value": that of the card each variant takes or aims at.
    pub fn target_mana_values(&mut self) {
        for t in self.net.transitions.all() {
            if !t
                .inputs
                .iter()
                .chain(&t.outputs)
                .any(|(_, w)| w.places().iter().any(|p| *p == *TARGET_MANA))
            {
                continue;
            }
            // (the card that entered, not one its own trigger finds)
            let aimed = t.told("entered").or(t.told("picks")).or(t.told("target"));
            let aimed = text_or(aimed);
            let card = aimed
                .strip_prefix("stolen:")
                .map(Sym::new)
                .unwrap_or_else(|| {
                    self.net
                        .kinds
                        .iter()
                        .filter(|((_, kind), _)| *kind == aimed)
                        .find_map(|(_, info)| info.card.filter(|c| !c.is_empty()))
                        .unwrap_or(aimed)
                });
            let value = self
                .definitions
                .values()
                .find_map(|d| d.get(&card))
                .map(mana_value);
            if value.is_none() {
                self.said("quantity:targetManaValue");
            }
            let stats = Map::from_iter([(Sym::new(TARGET_MANA), constant(value.unwrap_or(1.0)))]);
            let t = self.at(t.id);
            t.inputs = bind_arcs(&t.inputs, &stats);
            t.outputs = bind_arcs(&t.outputs, &stats);
        }
    }

    /// `_named_request_discards`: a move that asks one card of my hand and draws me no card names the card at once,
    /// one variant per card of my list held in hand, and one for an empty hand.
    pub fn named_request_discards(&mut self, place: Sym, q: Sym, names: &[Sym]) {
        if names.is_empty() {
            return;
        }
        let (hand, draws) = (sym!("hand:{q}"), sym!("drawReq:{q}"));
        let named = lin(
            1.0,
            names.iter().map(|c| (1.0, sym!("hand:{q}:{c}"), false)),
            0.0,
        );
        for t in self.net.transitions.all() {
            let asks: Vec<Expr> = t
                .outputs
                .iter()
                .filter(|(p, _)| *p == place)
                .map(|(_, w)| *w)
                .collect();
            if asks != [one()]
                || t.id.contains("~discard:")
                || t.outputs.iter().any(|(p, _)| *p == draws || *p == hand)
            {
                continue;
            }
            let mut marked = (*t).clone();
            marked.outputs.retain(|(p, _)| *p != place);
            marked.tell("discardNamed", q);
            let mut none = marked.clone();
            none.id = sym!("{}~discard:none", t.id);
            none.guards.push(none_in(hand));
            self.net.add(none);
            for c in names {
                let yard = self.net.place(sym!("gy:{q}:{c}"), "card", Some(q));
                let mut made = marked.clone();
                made.id = sym!("{}~discard:{c}", t.id);
                made.label = sym!("{}, {q} discarding {c}", t.label);
                made.inputs
                    .extend([(hand, one()), (sym!("hand:{q}:{c}"), one())]);
                made.outputs.extend([
                    (sym!("gy:{q}"), one()),
                    (sym!("discarded:{q}"), one()),
                    (yard, one()),
                ]);
                made.tell("discards", *c);
                self.net.add(made);
            }
            // the move itself: a hidden card in hand
            let t = self.at(t.id);
            t.guards.push(Guard::ge(hand, named));
            t.tell("discardNamed", q);
        }
    }

    /// `library_seen_leaves`: the cards a player has looked at and ordered on top of their library are the first to
    /// leave it. Run once every transition exists.
    pub fn library_seen_leaves(&mut self) {
        let players = self.net.players.clone();
        for id in self.net.transitions.ids() {
            for side in &players {
                let (library, seen) = (sym!("lib:{side}"), sym!("libSeen:{side}"));
                let t = self.net.transitions.listed(id).expect("listed");
                let Some((_, taken)) = t.inputs.iter().find(|(p, _)| *p == library).copied() else {
                    continue;
                };
                if !t.outputs.iter().any(|(p, _)| *p == library) && !t.takes(seen) {
                    self.at(id).inputs.push((seen, least(taken, tok(seen))));
                }
            }
        }
    }

    /// `milled_names`: a mill also moves the named card when the library left holds that name only. Run once every
    /// transition exists.
    pub fn milled_names(&mut self) {
        const BIG: f64 = 1e6;
        let named: Vec<(Sym, Vec<Sym>)> = self
            .net
            .players
            .iter()
            .map(|side| {
                let zone = format!("lib:{side}:");
                (
                    *side,
                    self.net
                        .places
                        .keys()
                        .filter_map(|p| p.strip_prefix(&zone).map(Sym::new))
                        .collect(),
                )
            })
            .collect();
        for t in self.net.transitions.all() {
            if t.is("draw") {
                continue;
            }
            for (side, names) in &named {
                let (library, yard) = (sym!("lib:{side}"), sym!("gy:{side}"));
                let Some((_, taken)) = t.inputs.iter().find(|(p, _)| *p == library).copied() else {
                    continue;
                };
                // a mill: what leaves the library (the same weight) reaches the graveyard
                if !mills(&t, &self.card_of_move(&t), library, taken)
                    || !t.outputs.contains(&(yard, taken))
                    || t.inputs
                        .iter()
                        .any(|(p, _)| p.starts_with("lib:") && holds_side(*p, *side))
                {
                    continue; // (or a move that names its card already)
                }
                for name in names {
                    // big while the library holds `name` only and no card on top is known (those are named by
                    // `known_library_order`), else 0
                    let there = sym!("{library}:{name}");
                    let only = lin(
                        BIG,
                        [
                            (BIG, there, false),
                            (-BIG, library, false),
                            (-BIG, sym!("known:{side}"), false),
                        ],
                        0.0,
                    );
                    let moved = least(taken, only);
                    let buried = self.net.place(sym!("{yard}:{name}"), "card", Some(*side));
                    let t = self.at(t.id);
                    t.inputs.push((there, moved));
                    t.outputs.push((buried, moved));
                }
            }
        }
    }

    /// `_library_reordered`: "shuffle" when the move's rule shuffles its controller's library for sure, "order" when
    /// it puts cards of it back in an order its controller chooses or may shuffle it. Not for cards put back one by one from
    /// a hand (`put_back_requests`): each says what lies on top then, and the cards known before are drawn first.
    pub fn library_reordered(&self, t: &Transition) -> Option<&'static str> {
        let mut out = None;
        let one_by_one = t.outputs.iter().any(|(p, _)| p.starts_with("putBackReq:"));
        for rule in self.rules_of_move(t) {
            for (effect, optional) in library_effects(rule.get("effects"), false) {
                let zone = effect.get("zone").or(effect.get("to"));
                let player = zone.get("player");
                if zone.kind() != "library"
                    || !matches!(player.kind(), "controllerOf" | "ownerOf" | "you")
                    || player.get("object").kind() == "chosenTarget"
                {
                    continue;
                }
                let shuffles = effect.kind() == "shuffleZone";
                if shuffles && !optional {
                    return Some("shuffle");
                }
                let moved = effect.kind() == "moveCards" && effect.get("order").truthy();
                if shuffles || moved && !one_by_one {
                    out = Some("order");
                }
            }
        }
        out
    }

    /// `known_library_order`: the cards a player knows on top of their library, in order (`top:side:depth:name`). A
    /// draw takes the known top card as itself; a mill moves the known ones up; a search forgets them. Run once
    /// every transition exists.
    pub fn known_library_order(&mut self) {
        let depth_of = self.known_depth;
        for side in self.net.players.clone() {
            let library = sym!("lib:{side}");
            let named = format!("{library}:");
            let names: Vec<Sym> = self
                .net
                .places_from(&named)
                .iter()
                .map(|p| Sym::new(&p.as_str()[named.len()..]))
                .collect();
            if names.is_empty() {
                continue;
            }
            let known = self.rule_place(sym!("known:{side}"), side);
            let stack: Vec<Vec<Sym>> = (1..=depth_of)
                .map(|depth| {
                    names
                        .iter()
                        .map(|name| self.rule_place(sym!("top:{side}:{depth}:{name}"), side))
                        .collect()
                })
                .collect();
            let gone = self.rule_place(sym!("topGone:{side}"), side);
            let seen = sym!("libSeen:{side}");
            // the known cards moved up by `k`: the top `k` leave, the rest rise
            let shift = |k: usize| -> Vec<(Sym, Sym)> {
                let leave = stack.iter().take(k).flatten().map(|place| (*place, gone));
                leave
                    .chain((0..depth_of.saturating_sub(k)).flat_map(|depth| {
                        stack[depth + k]
                            .iter()
                            .copied()
                            .zip(stack[depth].iter().copied())
                            .collect::<Vec<_>>()
                    }))
                    .collect()
            };
            let forget: Vec<Sym> = stack.iter().flatten().copied().chain([known]).collect();
            for old in self.net.transitions.all() {
                let id = old.id;
                let top = old
                    .told("toTop")
                    .sym()
                    .and_then(|top| names.iter().position(|name| *name == top));
                let gives_back = old.outputs.iter().any(|(p, _)| *p == library);
                if *old.told("toBottom") == *side.as_str() {
                    // the top card goes to the bottom: the known ones rise
                    let t = self.at(id);
                    t.inputs.extend([
                        (known, least(one(), tok(known))),
                        (seen, least(one(), tok(seen))),
                    ]);
                    t.transfers.extend(shift(1));
                    t.resets.push(gone);
                    continue;
                }
                if *old.told("topHidden") == *side.as_str() {
                    // a card nobody named here is on top: what lies under it is not drawn next
                    self.at(id).resets.extend(&forget);
                    continue;
                }
                if let Some(top) = top.filter(|_| gives_back) {
                    let t = self.at(id);
                    if t.told("shuffled").truthy() {
                        // found in the library, shuffled, then put on top: the one card known there
                        t.resets.extend(forget.iter().copied().chain([seen]));
                        t.outputs.extend([(stack[0][top], one()), (known, one())]);
                        continue;
                    }
                    // a card put on top of the library: the known cards one deeper, it the known top
                    t.transfers
                        .extend(stack[depth_of - 1].iter().map(|place| (*place, gone)));
                    for depth in (0..depth_of - 1).rev() {
                        t.transfers.extend(
                            stack[depth]
                                .iter()
                                .copied()
                                .zip(stack[depth + 1].iter().copied()),
                        );
                    }
                    t.resets.push(gone);
                    let room = lin(depth_of as f64, [(-1.0, known, false)], 0.0);
                    t.outputs
                        .extend([(stack[0][top], one()), (known, least(one(), room))]);
                    continue;
                }
                let reordered = if old.side == Some(side) {
                    self.library_reordered(&old)
                } else {
                    None
                };
                if let Some(how) = reordered {
                    // its controller puts the top cards back in an order of their choice, or shuffles: which card is
                    // on top is no longer known (`libSeen` stays for a reorder, the same cards still on top)
                    self.at(id).resets.extend(
                        forget
                            .iter()
                            .copied()
                            .chain((how == "shuffle").then_some(seen)),
                    );
                } else if *old.told("shuffles") == *side.as_str() {
                    // another player's spell shuffles this library (`named_searches`)
                    self.at(id)
                        .resets
                        .extend(forget.iter().copied().chain([seen]));
                    continue;
                }
                let Some((_, taken)) = old
                    .inputs
                    .iter()
                    .find(|(p, _)| *p == library)
                    .copied()
                    .filter(|_| !gives_back)
                else {
                    continue;
                };
                if old.is("draw")
                    && !["digs", "gives", "again"]
                        .iter()
                        .any(|key| old.provenance.has(key))
                {
                    let before = self.net.transitions.need(id);
                    self.at(id).guards.push(waits_for(known)); // the chance: nothing known on top
                    let Some(name) = old.inputs.iter().find_map(|(p, _)| p.strip_prefix(&named))
                    else {
                        continue;
                    };
                    let place = stack[0][names
                        .iter()
                        .position(|n| *n == *name)
                        .expect("a card of the library")];
                    let mut made = Transition {
                        inputs: before.inputs.clone(),
                        reads: before.reads.clone(),
                        guards: before.guards.clone(),
                        outputs: before.outputs.clone(),
                        transfers: before.transfers.clone(),
                        resets: before.resets.clone(),
                        urgent: before.urgent,
                        priority: before.priority,
                        provenance: before.provenance.with("knownTop", true),
                        ..Transition::new(
                            sym!("{id}@top"),
                            "draw",
                            before.side,
                            before.card,
                            sym!("{} (the known top card)", before.label),
                        )
                    };
                    made.inputs.extend([(place, one()), (known, one())]);
                    made.transfers.extend(shift(1));
                    made.resets.push(gone);
                    self.net.add(made);
                    continue;
                }
                let buried = sym!("gy:{side}");
                let milled = mills(&old, &self.card_of_move(&old), library, taken)
                    && (old.outputs.contains(&(buried, taken))
                        || old.outputs.contains(&(sym!("libOut:{side}"), taken)));
                let count = match taken.node() {
                    Node::Least(a, _) => *a,
                    _ => taken,
                };
                let fixed = count
                    .as_lin()
                    .filter(|count| count.terms.is_empty())
                    .map_or(0, |count| count.constant as i64);
                if milled && fixed >= 1 {
                    let k = (fixed as usize).min(depth_of);
                    if old.outputs.iter().any(|(p, _)| *p == buried) {
                        // the known cards among those milled reach the graveyard as themselves
                        for level in &stack[..k] {
                            for (place, card) in level.iter().zip(&names) {
                                let yard =
                                    self.net.place(sym!("gy:{side}:{card}"), "card", Some(side));
                                let t = self.at(id);
                                t.inputs.push((sym!("{library}:{card}"), tok(*place)));
                                t.outputs.push((yard, tok(*place)));
                            }
                        }
                    }
                    let t = self.at(id);
                    t.inputs
                        .push((known, least(constant(k as f64), tok(known))));
                    t.transfers.extend(shift(k));
                    t.resets.push(gone);
                } else if milled {
                    self.at(id).resets.extend(&forget);
                } else {
                    // a card picked from the library: it is shuffled after
                    self.at(id)
                        .resets
                        .extend(forget.iter().copied().chain([seen]));
                }
            }
        }
    }

    /// `until_returns`: a card exiled until its source leaves the battlefield (CR 610.3a) returns under its owner's
    /// control as soon as no copy of the source is there.
    pub fn until_returns(&mut self) {
        let mut links: Vec<Sym> = self.until_links.iter().copied().collect();
        links.sort();
        for place in links {
            let named: Vec<Sym> = place
                .as_str()
                .splitn(5, ':')
                .skip(1)
                .map(Sym::new)
                .collect();
            let [side, card, q, name] = named[..] else {
                continue;
            };
            let definition = self.card_def(q, name);
            if !self.defines(q, name) || is_aura(&definition) {
                self.said("untilSourceLeaves:notReturned");
                continue;
            }
            let exile = sym!("exile:{q}");
            let t = Transition {
                urgent: true,
                inputs: vec![(place, one()), (exile, least(one(), tok(exile)))],
                guards: vec![self.presence_guard(side, card, false)],
                outputs: self.enter_arcs(q, name, &definition, false),
                provenance: ir!({"card": name, "returns": name, "picks": name, "source": card}),
                ..Transition::new(
                    sym!("until:{side}:{card}:{q}:{name}"),
                    "return",
                    Some(q),
                    Some(name),
                    sym!("{name} returns ({card} has left)"),
                )
            };
            let id = self.net.add(t);
            self.picked_enter(id);
        }
    }

    /// `delayed_exile_moves`: "at the beginning of the next end step, exile the tokens": each one owed leaves the
    /// battlefield from wherever it is; one owed with none of its kind left is forgotten.
    pub fn delayed_exile_moves(&mut self) {
        let mut asked: Vec<(Sym, Sym, Sym)> = self.delayed_exiles.iter().copied().collect();
        asked.sort();
        for (owner, token, step) in asked {
            let owed = sym!("delayed:{owner}:{token}:{step}");
            let now = step_now(owner, step);
            let how = self.delayed_how.get(&(owner, token, step)).copied();
            let (holder, card) = match token.strip_prefix("stolen:") {
                Some(card) => (other(owner), Sym::new(card)),
                None => (
                    owner,
                    self.net
                        .kinds
                        .get(&(owner, token))
                        .map_or(token, |info| card_of(info, token)),
                ),
            };
            // a sacrificed token dies and leaves no card (CR 111.7, 701.21a)
            let no_card = self
                .net
                .kinds
                .get(&(owner, token))
                .is_some_and(|info| info.token);
            let zones = ["bf", "tapped", "new", "atk"];
            for zone in zones {
                let outputs = match how {
                    Some(how) if how == "sacrifice" && no_card => vec![],
                    None => vec![(sym!("exile:{owner}"), constant(0.0))], // a token ceases to exist there
                    Some(how) if how == "exile" => vec![(sym!("exile:{holder}"), one())],
                    Some(_) => vec![
                        (
                            self.net
                                .place(sym!("gy:{holder}:{card}"), "card", Some(holder)),
                            one(),
                        ),
                        (sym!("gy:{holder}"), one()),
                    ],
                };
                self.net.add(Transition {
                    urgent: true,
                    guards: vec![now],
                    outputs,
                    provenance: ir!({"card": token, "delayed": step}),
                    inputs: vec![
                        (owed, one()),
                        (sym!("{zone}:{owner}:{token}"), one()),
                        (sym!("creatures:{owner}"), one()),
                        (sym!("perms:{owner}"), one()),
                    ],
                    ..Transition::new(
                        sym!("{owed}:exile{}", tag(zone)),
                        "exile",
                        Some(owner),
                        Some(token),
                        sym!("{token} is exiled ({step})"),
                    )
                });
            }
            let left = lin(
                0.0,
                zones[1..]
                    .iter()
                    .map(|zone| (-1.0, sym!("{zone}:{owner}:{token}"), false)),
                -BIG_GUARD,
            );
            self.net.add(Transition {
                urgent: true,
                guards: vec![
                    now,
                    some_in(owed),
                    Guard::le(sym!("bf:{owner}:{token}"), left),
                ],
                inputs: vec![(owed, tok(owed))],
                ..Transition::new(
                    sym!("{owed}:gone"),
                    "clear",
                    Some(owner),
                    Some(token),
                    sym!("no {token} left to exile"),
                )
            });
        }
    }

    /// `delayed_return_moves`: "when this dies, return it to its owner's hand at the beginning of the next end step".
    pub fn delayed_return_moves(&mut self) {
        let mut asked: Vec<(Sym, Sym, Sym)> = self.delayed_returns.iter().copied().collect();
        asked.sort();
        for (side, name, step) in asked {
            let owed = sym!("returns:{side}:{name}:{step}");
            let grave = self.net.place(sym!("gy:{side}:{name}"), "card", Some(side));
            let held = self
                .net
                .place(sym!("hand:{side}:{name}"), "card", Some(side));
            let now = step_now(side, step);
            self.net.add(Transition {
                urgent: true,
                guards: vec![now],
                inputs: vec![(owed, one()), (grave, one()), (sym!("gy:{side}"), one())],
                outputs: vec![(held, one()), (sym!("hand:{side}"), one())],
                provenance: ir!({"card": name, "delayed": step}),
                ..Transition::new(
                    sym!("{owed}:return"),
                    "return",
                    Some(side),
                    Some(name),
                    sym!("{name} returns to its owner's hand ({step})"),
                )
            });
            self.net.add(Transition {
                urgent: true,
                guards: vec![now, some_in(owed), none_in(grave)],
                inputs: vec![(owed, tok(owed))],
                ..Transition::new(
                    sym!("{owed}:gone"),
                    "clear",
                    Some(side),
                    Some(name),
                    sym!("no {name} left to return"),
                )
            });
        }
    }

    /// `delayed_flicker_moves`: a permanent exiled by an effect that returns it at the beginning of the next end
    /// step (CR 603.7): the card enters as a new object under its owner's control, its enter triggers fired.
    pub fn delayed_flicker_moves(&mut self) {
        let mut asked: Vec<_> = self
            .delayed_flickers
            .iter()
            .map(|(owed, held)| (*owed, *held))
            .collect();
        asked.sort_by_key(|(owed, _)| *owed);
        for (owed, (owner, name, step, source, counters)) in asked {
            let mut outputs = self.enter_arcs(owner, name, &self.card_def(owner, name), false);
            if let Some(source) =
                source.filter(|source| self.net.kinds.contains_key(&(owner, *source)))
            {
                let grows = self.net.place_as(
                    sym!("trig:{owner}:{source}:returned"),
                    "event",
                    Some(owner),
                    "it returned under your control",
                    true,
                );
                let there = lin(0.0, rest_of_terms(self.on_battlefield(owner, source)), 0.0);
                outputs.push((grows, least(one(), there)));
                let id = sym!("trigger:{owner}:{source}:returned");
                if !self.net.transitions.contains(id) {
                    let effect = ir!({"kind": "putCounters", "counter": "+1/+1", "permanent": ir!({"kind": "self"}),
                                      "count": ir!({"kind": "integer", "value": counters})});
                    let mut grow = Transition {
                        urgent: true,
                        inputs: vec![(grows, one())],
                        provenance: ir!({"card": source, "path": "returned"}),
                        ..Transition::new(
                            id,
                            "trigger",
                            Some(owner),
                            Some(source),
                            sym!("{source} gets its counter"),
                        )
                    };
                    self.self_pumps(
                        &mut grow,
                        owner,
                        source,
                        &ir!({"effects": Ir::list([effect])}),
                    );
                    self.net.add(grow);
                }
            }
            let exile = sym!("exile:{owner}");
            let id = self.net.add(Transition {
                urgent: true,
                guards: vec![step_now(owner, step)],
                inputs: vec![(owed, one()), (exile, least(one(), tok(exile)))],
                outputs,
                provenance: ir!({"card": name, "returns": name, "picks": name, "delayed": step}),
                ..Transition::new(
                    sym!("{owed}:return"),
                    "return",
                    Some(owner),
                    Some(name),
                    sym!("{name} returns ({step})"),
                )
            });
            self.picked_enter(id);
        }
    }

    /// The counts a permanent is in (`artifacts`, `lands`), and their names for the other player.
    fn counts_of(&self, side: Sym, kind: Sym) -> Vec<(Sym, Sym)> {
        let card = self
            .net
            .kinds
            .get(&(side, kind))
            .map_or(kind, |info| card_of(info, kind));
        let definition = self.card_def(
            if kind.starts_with("stolen:") {
                other(side)
            } else {
                side
            },
            card,
        );
        [("Artifact", "artifacts"), ("Land", "lands")]
            .into_iter()
            .filter(|(card_type, _)| is_type(&definition, (*card_type).into()))
            .map(|(_, count)| (sym!("{count}:{side}"), sym!("{count}:{}", other(side))))
            .collect()
    }

    /// `artifacts_leave`: an artifact or a land that leaves the battlefield leaves its controller's artifact or land
    /// count too; one that changes control goes from one count to the other.
    pub fn artifacts_leave(&mut self) {
        for t in self.net.transitions.all() {
            let mut gone: Map<Sym, f64> = Map::default();
            let mut given: Arcs = vec![];
            for (side, kind, _) in self.leaving(&t) {
                for (count, _) in self.counts_of(side, kind) {
                    if self.net.has(count) {
                        *gone.entry(count).or_insert(0.0) += 1.0;
                    }
                }
            }
            for (place, w) in &t.inputs {
                let (zone, q, rest) = parts(*place);
                let seat = if BATTLEFIELD_ZONES.contains(&zone) {
                    Some((Sym::new(q), Sym::new(rest)))
                } else {
                    self.in_combat(*place)
                };
                let Some((q, kind)) = seat else { continue };
                if kind.is_empty()
                    || w.constant().unwrap_or(0.0) <= 0.0
                    || !self.changes_control(&t, q, kind)
                {
                    continue;
                }
                for (count, theirs) in self.counts_of(q, kind) {
                    if self.net.has(count) {
                        *gone.entry(count).or_insert(0.0) += 1.0;
                    }
                    if self.net.has(theirs) {
                        given.push((theirs, one()));
                    }
                }
            }
            if gone.is_empty() && given.is_empty() {
                continue;
            }
            let listed = self.at(t.id);
            listed.outputs.extend(given);
            for (count, leaving) in gone {
                let taken: Option<f64> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| *p == count)
                    .map(|(_, w)| w.constant())
                    .sum();
                let missing = taken.map_or(0.0, |taken| leaving - taken);
                if missing > 0.0 {
                    listed
                        .inputs
                        .push((count, least(constant(missing), tok(count))));
                }
            }
        }
    }

    /// `left_this_turn`: every move that takes a permanent of a player's off the battlefield counts it in that
    /// player's `leftThisTurn`.
    pub fn left_this_turn(&mut self) {
        for t in self.net.transitions.all() {
            let leaving = self.leaving(&t);
            if leaving.is_empty() {
                continue;
            }
            let mut out: Arcs = vec![];
            for (side, kind, zone) in &leaving {
                let info = self.net.kinds.get(&(*side, *kind));
                let card = info.map_or(*kind, |info| card_of(info, *kind));
                if *zone == "gy"
                    && (info.is_some() || is_type(&self.card_def(*side, card), "Creature".into()))
                {
                    let token = info.is_some_and(|info| info.token);
                    let died = if token {
                        one()
                    } else {
                        self.if_it_arrives(owner_of(*side, *kind), one())
                    };
                    out.push((sym!("creaturesDied:{side}"), died)); // "if a creature died this turn" (morbid)
                }
                if info.is_some() && self.net.has(sym!("creaturesLeft:{side}")) {
                    out.push((sym!("creaturesLeft:{side}"), one()));
                }
            }
            for side in leaving
                .iter()
                .map(|(side, _, _)| *side)
                .collect::<Set<Sym>>()
            {
                let perms = sym!("perms:{side}");
                let or_one = |w: Expr| w.constant().filter(|c| *c != 0.0).unwrap_or(1.0);
                let taken: Vec<Expr> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| *p == perms)
                    .map(|(_, w)| *w)
                    .collect();
                let given: f64 = t
                    .outputs
                    .iter()
                    .filter(|(p, w)| *p == perms && !token_extra(*w))
                    .map(|(_, w)| or_one(*w))
                    .sum();
                // one input of the count and none back: as many as it takes (a sweep's included)
                let gone = if taken.len() == 1 && given == 0.0 {
                    taken[0]
                } else {
                    constant((taken.iter().map(|w| or_one(*w)).sum::<f64>() - given).max(1.0))
                };
                out.push((sym!("leftThisTurn:{side}"), gone));
            }
            self.at(t.id).outputs.extend(out);
        }
    }
}

/// A place of `side`'s with a name after it: `zone:side:name`.
fn holds_side(place: Sym, side: Sym) -> bool {
    parts(place).1 == side.as_str() && place.matches(':').count() >= 2
}
/// The terms of a count, each worth a million.
fn rest_of_terms(count: Expr) -> impl Iterator<Item = (f64, Sym, bool)> {
    super::tools::terms_of(count).map(|(_, p, h)| (1e6, p, h))
}
