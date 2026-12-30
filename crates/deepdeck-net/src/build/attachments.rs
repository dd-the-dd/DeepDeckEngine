//! Port of `petri_build_attachments.py`: Auras cast by what they enchant, the links of an attachment to its
//! permanent, what happens when either leaves, equip, and the abilities an Aura gives.

use super::core::{Builder, card_of};
use super::tools::{none_in, one, parts, tag, text_of, text_or, tok, type_line, variant, who};
use crate::cards::cast_profile::card_colors;
use crate::cards::graph::other;
use crate::cards::readers::{
    animates_target, is_type, mana_value, number, permanent_types, raises, sacrifices_linked,
};
use crate::kinds::{
    ANIMATED, Kind, LIFE_ON_DAMAGE, RESTRICTIONS, UNKNOWN_KINDS, animated_kinds, derive_kind,
    dressed_kind, in_play_places, is_model, land_aura_kind, lineage, owner_of, present, protects,
    register_kind,
};
use crate::net::{Family, Gear, Paid, renamed_arcs};
use crate::zones::{BATTLEFIELD_ZONES, BONUS_ZONES, IDLE_ZONES, IN_PLAY_ZONES, sorcery_window};
use crate::{
    Arcs, Guard, Ir, Map, Set, Sym, Transition, constant, expr::carried_const, ir, least, lin, sym,
};
use std::sync::Arc;

/// `_sacrifices_when_unattached`: an attachment whose own trigger on becoming unattached sacrifices the permanent.
pub fn sacrifices_when_unattached(definition: &Ir) -> bool {
    definition.get("rules").items().iter().any(|rule| {
        let event = rule.get("event");
        rule.kind() == "triggeredAbility"
            && event.kind() == "permanentUnattached"
            && event.get("object").kind() == "self"
            && rule.get("effects").items().iter().any(|e| {
                e.kind() == "sacrificePermanent"
                    && e.get("permanent").kind() == "triggeringPermanent"
            })
    })
}

/// `_enchants_land`: an Aura that may enchant any land ("enchant land").
pub fn enchants_land(definition: &Ir) -> bool {
    type_line(definition).contains("Aura")
        && enchant_filter(definition) == ir!({"kind": "cardTypeContains", "value": "Land"})
}

/// `_enchant_filter`: the `where` of an Aura's enchant keyword; Null without one.
pub fn enchant_filter(definition: &Ir) -> Ir {
    definition
        .get("rules")
        .items()
        .iter()
        .map(|rule| rule.get("ability"))
        .find(|a| a.kind() == "enchant")
        .map_or(Ir::Null, |a| a.get("where").clone())
}

/// `_enchants_own`: an Aura that may enchant only a permanent of its controller's.
pub fn enchants_own(definition: &Ir) -> bool {
    enchant_filter(definition).py_str().contains("controller")
        || definition
            .get("rules")
            .items()
            .iter()
            .map(|rule| rule.get("ability"))
            .any(|a| {
                a.kind() == "enchant"
                    && matches!(a.get("controller").kind(), "controllerOf" | "you")
            })
}

/// `_per_attachment`: the power and toughness a creature gains per permanent attached to it, from a static on
/// itself.
pub fn per_attachment(definition: &Ir) -> (f64, f64) {
    let mut out = (0.0, 0.0);
    for rule in definition
        .get("rules")
        .items()
        .iter()
        .filter(|rule| rule.kind() == "staticAbility")
    {
        for modifier in rule
            .get("modifiers")
            .items()
            .iter()
            .filter(|m| m.get("objects").kind() == "self")
        {
            out.0 += per_attached_count(modifier.get("power"));
            out.1 += per_attached_count(modifier.get("toughness"));
        }
    }
    out
}

pub fn per_attached_count(quantity: &Ir) -> f64 {
    match quantity.kind() {
        "countPermanents" if quantity.get("where").py_str().contains("attachedTo") => 1.0,
        "multiply" => {
            let (left, right) = (quantity.get("left"), quantity.get("right"));
            [(left, right), (right, left)]
                .into_iter()
                .find(|(factor, _)| factor.kind() == "integer")
                .map_or(0.0, |(factor, count)| {
                    number(factor.get("value")) * per_attached_count(count)
                })
        }
        _ => 0.0,
    }
}

/// `_attaches_what_it_brings`: "When this enters, create a token (or return a card), then attach this to it".
pub fn attaches_what_it_brings(rule: &Ir) -> bool {
    if rule.get("event").kind() != "enterBattlefield"
        || rule.get("event").get("object").kind() != "self"
    {
        return false;
    }
    let effects = rule.get("effects").items();
    let brought: Set<Sym> = effects
        .iter()
        .filter(|e| e.get("bind").truthy() && matches!(e.kind(), "createTokens" | "moveCards"))
        .map(|e| text_of(e.get("bind")))
        .collect();
    effects.iter().any(|e| {
        e.kind() == "attachPermanent"
            && e.get("attachment").kind() == "self"
            && e.get("to")
                .get("binding")
                .sym()
                .is_some_and(|b| brought.contains(&b))
    })
}

/// `enchants:side:Aura:q:kind` taken apart.
fn link_of(place: Sym) -> (Sym, Sym, Sym, Sym) {
    let mut it = place.as_str().splitn(5, ':').skip(1).map(Sym::new);
    let mut next = || it.next().unwrap_or_else(|| "".into());
    (next(), next(), next(), next())
}
/// `kind` and its bonus, where a bonus is not 0.
fn bonus_arcs(
    q: Sym,
    kind: Sym,
    (power, toughness): (f64, f64),
) -> impl Iterator<Item = (Sym, crate::Expr)> {
    [("boost", power), ("tough", toughness)]
        .into_iter()
        .filter(|(_, n)| *n != 0.0)
        .map(move |(zone, n)| (sym!("{zone}:{q}:{kind}"), carried_const(n)))
}

/// An Equipment coming off a creature in a zone: what is taken, what is put, and what the creature's kind has that goes along.
struct Off {
    zone: &'static str,
    taken: Arcs,
    put: Arcs,
    moved: Vec<(Sym, Sym)>,
}
/// Where an Equipment that moves is.
struct Held {
    name: Sym,
    place: Sym,
    /// The creature it leaves, taken by the move itself.
    off: Vec<Off>,
    /// What asks to take it off the creature it is on (`equipment_steps`).
    leaves: Option<Sym>,
}
/// The card's own kind a kind comes from, whoever controls it.
fn rooted(kind: Sym, info: &Kind) -> Sym {
    let line = lineage(kind, info);
    let root = line[line.len() - 1];
    root.as_str().strip_prefix("stolen:").map_or(root, Sym::new)
}

impl Builder {
    /// `net.place(id, "rule", side, conserved=False)`.
    pub fn passing_place(&mut self, id: Sym, side: Sym) -> Sym {
        self.net.place_as(id, "rule", Some(side), "", false)
    }
    /// The kinds in the order of `owners`, then of their names.
    fn kinds_for(&self, owners: &[Sym]) -> Vec<((Sym, Sym), Kind)> {
        let mut kinds = self
            .net
            .kinds
            .iter()
            .filter(|((q, _), _)| owners.contains(q))
            .map(|(key, info)| (*key, info.clone()))
            .collect::<Vec<_>>();
        kinds.sort_by_key(|((q, kind), _)| (owners.iter().position(|o| o == q), *kind));
        kinds
    }
    fn is_gear(&self, side: Sym, name: Sym) -> bool {
        self.net.equipment.contains_key(&(side, name))
    }

    /// `attach_variants`: an Aura that gives the creature it enchants power, toughness or keywords: one cast per
    /// creature kind it may enchant (mine for a bonus, the opponent's for a malus).
    pub fn attach_variants(&mut self, base: &Transition, side: Sym, name: Sym) -> Vec<Transition> {
        let aura = self.card_def(side, name);
        if enchants_land(&aura) {
            return self.land_attach_variants(base, side, name);
        }
        if raises(&aura) {
            return self.raise_variants(base, side, name);
        }
        if self.is_gear(side, name) || is_type(&aura, "Equipment".into()) {
            return vec![base.clone()]; // an Equipment enters attached to nothing (`equipment_moves`)
        }
        let attached = self
            .attached
            .get(&sym!("{side}:{name}"))
            .cloned()
            .unwrap_or(Ir::Null);
        let mut given: Vec<Sym> = attached
            .get("keywords")
            .items()
            .iter()
            .map(text_of)
            .collect();
        given.sort();
        let bonus = (
            number(attached.get("power")),
            number(attached.get("toughness")),
        );
        if bonus == (0.0, 0.0) && given.is_empty() && !attached.get("counted").truthy() {
            return self.link_variants(base, side, name);
        }
        let restricts = given.iter().any(|k| RESTRICTIONS.contains(&k.as_str()));
        let malus = bonus.0 < 0.0 || bonus.1 < 0.0 || restricts;
        // the side it is meant for first; an Aura whose enchant filter names no controller may also go on the other
        // side's creature (a bonus on a creature that cannot block anyway)
        let foe = other(side);
        let mut owners = vec![if malus { foe } else { side }];
        if !enchants_own(&aura) {
            owners.push(if malus { side } else { foe });
        }
        // "whenever enchanted creature deals damage, you gain that much life": its controller gains what the
        // creature deals on whichever side it is (`_foreign_lifegain`), a line of its own
        let foreign_gain = given.iter().any(|k| *k == LIFE_ON_DAMAGE);
        let hasty = given.iter().any(|k| *k == "haste");
        let mut out = vec![];
        for ((q, kind), info) in self.kinds_for(&owners) {
            if UNKNOWN_KINDS.contains(&kind.as_str()) {
                continue;
            }
            let more = per_attachment(&self.card_def(q, who(info.card)));
            let (power, toughness) = (bonus.0 + more.0, bonus.1 + more.1);
            // on the other side's creature the keywords are left out (a derived kind there would add its whole combat
            // to the net), unless the Aura restricts its blocks. Haste is left out too: it only lifts summoning
            // sickness, which the Aura's move onto a creature that entered this turn does (`new` to `bf`)
            let extra: Vec<Sym> = if q == owners[0] || restricts {
                given
                    .iter()
                    .filter(|k| !info.keywords.has(k) && **k != "haste")
                    .copied()
                    .collect()
            } else {
                vec![]
            };
            self.rule_place(sym!("enchants:{side}:{name}:{q}:{kind}"), side); // the reader fills it
            let (ready, new) = (sym!("bf:{q}:{kind}"), sym!("new:{q}:{kind}"));
            let mut holder = kind;
            let mut inputs: Arcs = vec![];
            let mut outputs: Arcs;
            let mut arrived = None;
            if extra.is_empty() {
                outputs = vec![
                    (sym!("boost:{q}:{kind}"), carried_const(power)),
                    (sym!("tough:{q}:{kind}"), carried_const(toughness)),
                ];
                if hasty {
                    arrived = Some((new, ready));
                }
            } else {
                holder = derive_kind(
                    &mut self.net,
                    q,
                    kind,
                    &extra,
                    info.power + power,
                    info.toughness + toughness,
                );
                inputs.push((ready, one()));
                outputs = vec![(sym!("bf:{q}:{holder}"), one())];
                arrived = Some((
                    new,
                    sym!("{}:{q}:{holder}", if hasty { "bf" } else { "new" }),
                ));
            }
            outputs.push((
                self.rule_place(sym!("enchants:{side}:{name}:{q}:{holder}"), side),
                one(),
            ));
            for (counted, target, s, n, per_power, per_toughness) in &self.count_bonuses_of {
                if *target == "attached" && *s == side && *n == name {
                    // its count bonus as it is now
                    outputs.extend([
                        (
                            sym!("boost:{q}:{holder}"),
                            lin(0.0, [(*per_power, *counted, false)], -1e9),
                        ),
                        (
                            sym!("tough:{q}:{holder}"),
                            lin(0.0, [(*per_toughness, *counted, false)], -1e9),
                        ),
                    ]);
                }
            }
            let reads = if inputs.is_empty() {
                vec![(ready, one())]
            } else {
                vec![]
            };
            self.attach_arcs.entry((side, name)).or_default().push((
                kind,
                inputs.clone(),
                reads,
                outputs.clone(),
            ));
            let mut on = variant(
                base,
                sym!("{}@{kind}", base.id),
                sym!("{} on {kind}", base.label),
            );
            on.tell("enchants", kind);
            if q != owners[0] && !foreign_gain {
                on.tell("unlikely", true);
            }
            let plain = on.clone();
            // a creature to enchant: untapped, or (with nothing to move) anywhere on the battlefield
            if inputs.is_empty() {
                on.guards.push(present(q, kind));
            }
            on.inputs.extend(inputs);
            on.outputs.extend(outputs.iter().copied());
            out.push(on);
            if let Some((moved, put)) = arrived {
                // on a creature that entered this turn (`new`) too: with haste from the Aura, it may attack
                let mut t = plain;
                t.id = sym!("{}~new", t.id);
                t.label = sym!("{} (entered this turn)", t.label);
                t.inputs.push((moved, one()));
                t.outputs.push((put, one()));
                t.outputs
                    .extend(outputs.into_iter().filter(|(p, _)| !p.starts_with("bf:")));
                out.push(t);
            }
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// `_raise_variants`: an Aura that puts the creature card it enchants onto the battlefield: the cast that takes
    /// that card leaves the Aura on it. With no card to enchant it cannot be cast (CR 303.4a).
    pub fn raise_variants(&mut self, base: &Transition, side: Sym, name: Sym) -> Vec<Transition> {
        let put = base
            .outputs
            .iter()
            .map(|(p, _)| parts(*p))
            .filter(|(zone, _, _)| matches!(*zone, "new" | "bf"))
            .map(|(_, q, kind)| (Sym::new(q), Sym::new(kind)))
            .find(|key| self.net.kinds.contains_key(key) && key.1 != name);
        let Some((q, kind)) = put else { return vec![] };
        self.linked_sacrifice(side, name, q, kind); // its place, before `sacrifices_asked`
        let bonus = self.aura_bonus(side, name, q, kind);
        let mut t = base.clone();
        t.outputs.push((
            self.rule_place(sym!("enchants:{side}:{name}:{q}:{kind}"), side),
            one(),
        ));
        t.outputs.extend(bonus_arcs(q, kind, bonus));
        t.tell("enchants", kind);
        vec![t]
    }

    /// `_link_variants`: an Aura that gives its creature nothing the net reads but watches it (`attached_deaths`):
    /// one cast per creature kind its enchant filter accepts, which links the Aura to that kind.
    pub fn link_variants(&mut self, base: &Transition, side: Sym, name: Sym) -> Vec<Transition> {
        let definition = self.card_def(side, name);
        let where_ = enchant_filter(&definition);
        if !self
            .attached_deaths
            .iter()
            .any(|(_, s, n)| (*s, *n) == (side, name))
            || !where_.py_str().contains("Creature")
        {
            return vec![base.clone()];
        }
        let owners = if enchants_own(&definition) {
            vec![side]
        } else {
            vec![side, other(side)]
        };
        let mut out = vec![];
        for ((q, kind), info) in self.kinds_for(&owners) {
            if UNKNOWN_KINDS.contains(&kind.as_str())
                || !self.kind_accepts(Some(&self.definition_of(q, kind, &info)), &info, &where_)
            {
                continue;
            }
            let link = self.rule_place(sym!("enchants:{side}:{name}:{q}:{kind}"), side);
            let mut t = base.clone();
            t.id = sym!("{}@{kind}", base.id);
            t.label = sym!("{} on {kind}", base.label);
            t.guards.push(present(q, kind));
            t.outputs.push((link, one()));
            t.tell("enchants", kind);
            if q != side {
                t.tell("unlikely", true);
            }
            out.push(t);
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// `land_attach_variants`: an Aura that enchants a land: one cast per land of its controller's, by name, and per
    /// state. The land it goes on becomes a land of its own, `land+Aura`.
    pub fn land_attach_variants(
        &mut self,
        base: &Transition,
        side: Sym,
        name: Sym,
    ) -> Vec<Transition> {
        let mut out = vec![];
        for (land, definition) in self.sorted_definitions(side) {
            if self.is_piece(side, land)
                || !is_type(&definition, "Land".into())
                || !self.net.has(sym!("bf:{side}:{land}"))
            {
                continue;
            }
            let enchanted = land_aura_kind(&land, &name);
            self.enchanted_lands.insert((side, enchanted), land);
            let link = self.rule_place(sym!("enchants:{side}:{name}:{side}:{enchanted}"), side);
            for zone in ["bf", "tapped"] {
                let taken = self
                    .net
                    .place(sym!("{zone}:{side}:{land}"), "card", Some(side));
                let put = self
                    .net
                    .place(sym!("{zone}:{side}:{enchanted}"), "card", Some(side));
                let tapped = zone == "tapped";
                let mut t = base.clone();
                t.id = sym!("{}@{land}{}", base.id, if tapped { ":tapped" } else { "" });
                t.label = sym!(
                    "{} on {land}{}",
                    base.label,
                    if tapped { " (tapped)" } else { "" }
                );
                t.inputs.push((taken, one()));
                t.outputs.extend([(put, one()), (link, one())]);
                t.tell("enchants", land);
                t.tell("enchantsTapped", tapped);
                out.push(t);
            }
        }
        if out.is_empty() {
            vec![base.clone()]
        } else {
            out
        }
    }

    /// The permanents of `side` that an ability of either player may make a creature (`animates_target`): each gets the kind
    /// it is then (`card+creature`), back to the permanent when that ends (`base`, `until`). One body per card: another
    /// ability that gives it another body, or for another time, is said.
    pub fn targets_animated(&mut self, side: Sym) {
        for q in self.net.players.clone() {
            for (name, source) in self.sorted_definitions(q) {
                for (index, rule) in source.get("rules").items().iter().enumerate() {
                    let Some(read) = animates_target(rule) else {
                        continue;
                    };
                    let mut kinds: Map<(Sym, Sym), Option<Sym>> = Map::default();
                    for (card, definition) in self.sorted_definitions(side) {
                        let elsewhere = self.borrowed[&side].contains(&card)
                            || self.faces[&side].contains_key(&card);
                        if !(if q == side { read.own } else { read.foe })
                            || elsewhere
                            || is_type(&definition, "Creature".into())
                            || permanent_types(&definition).is_empty()
                            || read.where_.truthy() && !self.matches(&definition, &read.where_)
                        {
                            continue;
                        }
                        let value = mana_value(&definition);
                        let (power, toughness) = read.body.unwrap_or((value, value));
                        if toughness <= 0.0 {
                            kinds.insert((side, card), None);
                            continue;
                        }
                        let until = read.until_next_turn.then_some(q);
                        let kind = match until {
                            Some(until) => sym!("{card}{ANIMATED} (until {until})"),
                            None => sym!("{card}{ANIMATED}"),
                        };
                        match self.net.kinds.get(&(side, kind)) {
                            None => {
                                let keywords = read.keywords.iter().copied();
                                register_kind(
                                    &mut self.net,
                                    side,
                                    kind,
                                    power,
                                    toughness,
                                    keywords,
                                    Some(card),
                                );
                                let token = self.is_piece(side, card)
                                    && self.returned(side, card).is_none()
                                    || definition.get("isToken").truthy();
                                let info = self.kind_mut(side, kind);
                                (info.base, info.animated, info.until) = (Some(card), true, until);
                                if token {
                                    (info.card_copy, info.token) = (false, true);
                                }
                            }
                            Some(known) if (known.power, known.toughness) != (power, toughness) => {
                                self.said("animate:otherBody");
                                continue;
                            }
                            _ => {}
                        }
                        kinds.insert((side, card), Some(kind));
                        let info = self.kind_mut(side, kind);
                        if !info.animators.contains(&(q, name)) {
                            info.animators.push((q, name));
                        }
                    }
                    let held = self.animating.entry((q, name, index as i64)).or_default();
                    held.extend(kinds);
                }
            }
        }
    }

    /// An activation that makes a chosen permanent a creature: one move per permanent it may choose, tapped or not (it stays
    /// so). One that entered since its controller's turn began is summoning sick (`fresh:`, CR 302.6). One with no toughness
    /// is put into its graveyard at once (CR 704.5f). The move without a target stays when it may have none.
    pub fn animations(&mut self) {
        if self.animating.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let (Some(side), Some(name), true) = (t.side, t.card, t.is("activate")) else {
                continue;
            };
            let Some(index) = t.told("ability").num().map(|n| n as i64) else {
                continue;
            };
            let Some(found) = self.animating.get(&(side, name, index)) else {
                continue;
            };
            let mut found: Vec<_> = found.iter().map(|(at, kind)| (*at, *kind)).collect();
            found.sort();
            for ((q, card), kind) in found {
                let whole = self.returned(q, card).unwrap_or(card);
                let piece = self.is_piece(q, card) && whole == card;
                for zone in ["bf", "tapped"] {
                    let there = self.net.place(sym!("{zone}:{q}:{card}"), "card", Some(q));
                    let suffix = if zone == "bf" { "" } else { "@tapped" };
                    let mut made = (*t).clone();
                    made.id = sym!("{}@{q}:{card}{suffix}", t.id);
                    made.label = sym!("{} -> {q} {card}", t.label);
                    made.inputs.push((there, one()));
                    match kind {
                        Some(kind) => made.outputs.extend([
                            (sym!("{zone}:{q}:{kind}"), one()),
                            (sym!("creatures:{q}"), one()),
                        ]),
                        None => {
                            made.inputs.push((sym!("perms:{q}"), one()));
                            if !piece {
                                made.outputs.extend([
                                    (sym!("gy:{q}"), one()),
                                    (sym!("gy:{q}:{whole}"), one()),
                                ]);
                            }
                        }
                    }
                    made.tell("target", card);
                    made.tell("targetSide", q);
                    made.tell("animates", kind);
                    if let Some(kind) = kind.filter(|_| zone == "bf") {
                        let fresh = self.net.place(sym!("fresh:{q}:{card}"), "zone", Some(q));
                        let mut sick = made.clone();
                        sick.id = sym!("{}@fresh", made.id);
                        sick.inputs.push((fresh, one()));
                        let ready = sym!("bf:{q}:{kind}");
                        for (place, _) in &mut sick.outputs {
                            if *place == ready {
                                *place = sym!("new:{q}:{kind}");
                            }
                        }
                        self.net.add(sick);
                        made.guards
                            .push(Guard::ge(there, lin(1.0, [(1.0, fresh, false)], 0.0)));
                    }
                    self.net.add(made);
                }
            }
            let definition = self.card_def(side, name);
            let rule = &definition.get("rules").items()[index as usize];
            let chosen = &rule.get("declaration").get("decisions").items()[0];
            if number(chosen.get("minimum")) > 0.0 {
                self.net.transitions.remove(t.id);
            }
        }
    }

    /// `animated_variants`: a permanent that becomes a creature (`card+creature`): its activation from a tapped
    /// permanent, a land played this turn, its mana abilities. Run once the activations, the land plays and the mana
    /// abilities are built.
    pub fn animated_variants(&mut self) {
        let animated: Map<(Sym, Sym), Vec<Sym>> = self
            .net
            .kinds
            .iter()
            .filter(|(_, info)| info.animated)
            .map(|((q, _), info)| (who(info.base), *q))
            .map(|(card, q)| ((card, q), animated_kinds(&self.net, q, card)))
            .collect();
        for (card, q) in animated.keys() {
            self.net.place(sym!("fresh:{q}:{card}"), "zone", Some(*q));
        }
        if animated.is_empty() {
            return;
        }
        for t in self.net.transitions.all() {
            let (q, card) = (who(t.side), who(t.card));
            let Some(kinds) = animated.get(&(card, q)) else {
                continue;
            };
            let kind = sym!("{card}{ANIMATED}"); // (what its own ability makes of it)
            let (ready, tapped, fresh) = (
                sym!("bf:{q}:{card}"),
                sym!("tapped:{q}:{card}"),
                sym!("fresh:{q}:{card}"),
            );
            let (made, down) = (sym!("bf:{q}:{kind}"), sym!("tapped:{q}:{kind}"));
            let gives = |place: Sym| t.outputs.iter().any(|(p, _)| *p == place);
            let turned =
                |arcs: &Arcs, from: Sym, to: Sym| renamed_arcs(arcs, &Map::from_iter([(from, to)]));
            if t.is("land") {
                self.at(t.id).outputs.push((fresh, one()));
            } else if let Some((_, entered)) = t
                .outputs
                .iter()
                .find(|(p, _)| *p == ready && t.is("cast") && !t.takes(ready) && !t.takes(tapped))
            {
                self.at(t.id).outputs.push((fresh, *entered));
            } else if (t.is("mana") || t.is("activate") && !gives(made) && !gives(down))
                && t.takes(ready)
            {
                for kind in kinds.iter().copied() {
                    let (made, down) = (sym!("bf:{q}:{kind}"), sym!("tapped:{q}:{kind}"));
                    let swap = Map::from_iter([(ready, made), (tapped, down)]);
                    let mut new = (*t).clone();
                    new.id = sym!("{}@{kind}", t.id);
                    new.inputs = renamed_arcs(&t.inputs, &swap);
                    new.outputs = renamed_arcs(&t.outputs, &swap);
                    if !gives(ready) && !gives(tapped) {
                        new.inputs.push((sym!("creatures:{q}"), one())); // (sacrificed, say)
                    }
                    new.tell("animated", kind);
                    self.net.add(new);
                }
            } else if t.is("activate") && gives(made) && t.takes(ready) {
                if gives(tapped) {
                    // its cost taps it: the permanent it tapped becomes the creature, tapped
                    let t = self.at(t.id);
                    t.outputs.retain(|(p, _)| *p != tapped);
                    t.outputs = turned(&t.outputs, made, down);
                    let at = t
                        .inputs
                        .iter()
                        .position(|(p, _)| *p == ready)
                        .expect("it takes it");
                    t.inputs.remove(at);
                    continue;
                }
                let mut from_tapped = (*t).clone();
                from_tapped.id = sym!("{}@tapped", t.id);
                from_tapped.inputs = turned(&t.inputs, ready, tapped);
                from_tapped.reads = turned(&t.reads, ready, tapped);
                from_tapped.outputs = turned(&t.outputs, made, down);
                from_tapped.tell("animatedFrom", "tapped");
                self.net.add(from_tapped);
                let mut from_fresh = (*t).clone();
                from_fresh.id = sym!("{}@fresh", t.id);
                from_fresh.inputs.push((fresh, one()));
                from_fresh.outputs = turned(&t.outputs, made, sym!("new:{q}:{kind}"));
                from_fresh.tell("animatedFrom", "fresh");
                self.net.add(from_fresh);
                // a ready one: one of the untapped ones that did not enter this turn
                self.at(t.id)
                    .guards
                    .push(Guard::ge(ready, lin(1.0, [(1.0, fresh, false)], 0.0)));
            }
        }
    }

    /// `aura_abilities`: an activated ability an Aura grants the creature (or land) it enchants: its moves, walked
    /// as a piece of the creature's controller, are made by each kind the Aura may enchant.
    pub fn aura_abilities(&mut self) {
        let mut enchanted_lands: Vec<((Sym, Sym), Sym)> = self
            .enchanted_lands
            .iter()
            .map(|(key, land)| (*key, *land))
            .collect();
        enchanted_lands.sort();
        for ((q, enchanted), land) in enchanted_lands {
            let to: Map<Sym, Sym> = ["bf", "tapped"]
                .iter()
                .map(|z| (sym!("{z}:{q}:{land}"), sym!("{z}:{q}:{enchanted}")))
                .collect();
            for t in self.net.transitions.all() {
                if !t.is("mana")
                    || t.side != Some(q)
                    || t.card != Some(land)
                    || t.told("grantedTo").truthy()
                {
                    continue;
                }
                let mut made = (*t).clone();
                made.id = sym!("{}@{enchanted}", t.id);
                made.inputs = renamed_arcs(&t.inputs, &to);
                made.outputs = renamed_arcs(&t.outputs, &to);
                made.reads = renamed_arcs(&t.reads, &to);
                made.tell("enchantedLand", enchanted);
                self.net.add(made);
            }
        }
        let mut lent: Vec<((Sym, Sym), Vec<(Sym, Sym)>)> = self
            .aura_lent
            .iter()
            .map(|(key, held)| (*key, held.clone()))
            .collect();
        lent.sort();
        for ((side, aura), lent) in lent {
            for (q, piece) in lent {
                let mut moves = self.net.transitions.all();
                moves.retain(|t| t.card == Some(piece) && t.side == Some(q));
                let gone: Set<Sym> = moves.iter().map(|t| t.id).collect();
                self.net.transitions.retain(|id| !gone.contains(&id));
                let link = |kind: Sym| sym!("enchants:{side}:{aura}:{q}:{kind}");
                let on = |keys: Vec<(Sym, Sym)>| -> Vec<Sym> {
                    let mut kinds: Vec<Sym> = keys
                        .into_iter()
                        .filter(|(s, kind)| *s == q && self.net.has(link(*kind)))
                        .map(|(_, kind)| kind)
                        .collect();
                    kinds.sort();
                    kinds
                };
                let lands = on(self.enchanted_lands.keys().copied().collect());
                let kinds: Vec<Sym> = on(self.net.kinds.keys().copied().collect())
                    .into_iter()
                    .chain(lands.iter().copied())
                    .collect();
                for t in moves {
                    for kind in kinds.iter().copied() {
                        let land = lands.contains(&kind);
                        let mine: Map<Sym, Sym> = BATTLEFIELD_ZONES
                            .iter()
                            .chain(&["boostEot", "toughEot"])
                            .map(|zone| (sym!("{zone}:{q}:{piece}"), sym!("{zone}:{q}:{kind}")))
                            .collect();
                        let mut made = (*t).clone();
                        made.id = sym!("{}@by:{kind}", t.id);
                        made.inputs = renamed_arcs(&t.inputs, &mine);
                        let creatures = sym!("creatures:{q}");
                        if !land
                            && t.inputs.iter().any(|(p, _)| mine.contains_key(p))
                            && !made.takes(creatures)
                        {
                            made.inputs.push((creatures, one())); // the creature itself is sacrificed
                        }
                        made.outputs = renamed_arcs(&t.outputs, &mine);
                        made.reads = renamed_arcs(&t.reads, &mine);
                        made.paid = t.paid_renamed(&mine);
                        made.reads.push((link(kind), one()));
                        made.tell("grantedTo", kind);
                        made.tell("grantedBy", aura);
                        for variant in if land {
                            vec![made]
                        } else {
                            self.self_keywords(&made, q, kind, piece)
                        } {
                            self.net.add(variant);
                        }
                    }
                }
            }
        }
    }

    /// `_self_keywords`: a granted ability's "this creature gains <keyword> until end of turn": the creature the move
    /// reads as its source moves to its derived kind, in the zone it is in.
    pub fn self_keywords(
        &mut self,
        t: &Transition,
        q: Sym,
        kind: Sym,
        piece: Sym,
    ) -> Vec<Transition> {
        let info = self.net.kinds.get(&(q, kind)).cloned();
        let keywords: Vec<Sym> = self
            .card_def(q, piece)
            .get("rules")
            .items()
            .iter()
            .flat_map(|rule| rule.get("effects").items())
            .filter(|e| {
                e.kind() == "grantKeyword"
                    && e.get("object").kind() == "self"
                    && e.get("keyword").truthy()
            })
            .map(|e| text_of(e.get("keyword")))
            .collect();
        let mut out = vec![t.clone()];
        let Some(info) = info else { return out };
        for keyword in keywords {
            if info.keywords.has(&keyword) {
                continue;
            }
            let mut next = vec![];
            for made in &out {
                for mut variant in self.grant_self(made, q, kind, &info, keyword, None) {
                    // the source as the move found it
                    let Some((here, _)) = variant.inputs.get(made.inputs.len()).copied() else {
                        continue;
                    };
                    if made.reads.iter().any(|(p, _)| *p == here) {
                        variant.reads.retain(|(p, _)| *p != here);
                        next.push(variant);
                    }
                }
            }
            if !next.is_empty() {
                out = next;
            }
        }
        out
    }

    /// `aura_links`: every Aura that may enchant a creature can be read on one (`enchants:side:Aura:q:kind`).
    pub fn aura_links(&mut self) {
        for side in self.net.players.clone() {
            for (name, definition) in self.sorted_definitions(side) {
                let where_ = enchant_filter(&definition);
                if !type_line(&definition).contains("Aura") || !where_.py_str().contains("Creature")
                {
                    continue;
                }
                for ((q, kind), info) in self.kinds_now() {
                    if !UNKNOWN_KINDS.contains(&kind.as_str())
                        && info.card.is_some()
                        && self.kind_accepts(
                            Some(&self.definition_of(q, kind, &info)),
                            &info,
                            &where_,
                        )
                    {
                        self.rule_place(sym!("enchants:{side}:{name}:{q}:{kind}"), side);
                    }
                }
            }
        }
    }

    /// `auras_fall`: an Aura attached to a creature that leaves the battlefield goes to its owner's graveyard (CR
    /// 704.5m), as a state-based check; a move that turns a creature into another kind takes one of its Auras along.
    /// Run after the combat net.
    pub fn auras_fall(&mut self) {
        let mut links: Map<(Sym, Sym), Vec<(Sym, Sym)>> = Map::default();
        for place in self
            .net
            .places
            .keys()
            .filter(|p| p.starts_with("enchants:"))
        {
            let (side, aura, q, kind) = link_of(*place);
            links.entry((q, kind)).or_default().push((side, aura));
        }
        if links.is_empty() {
            self.equipment_falls();
            return;
        }
        let card = |b: &Self, key: &(Sym, Sym)| b.net.kinds.get(key).and_then(|info| info.card);
        for t in self.net.transitions.all() {
            // a blocked attacker sits in its pair place (`pairs`): a move between pairs moves it too
            let seats = |arcs: &Arcs| -> Vec<(Sym, Sym)> {
                let there = arcs
                    .iter()
                    .filter(|(p, _)| p.matches(':').count() >= 2)
                    .map(|(p, _)| parts(*p))
                    .filter(|(zone, _, _)| BATTLEFIELD_ZONES.contains(zone))
                    .map(|(_, q, kind)| (q.into(), kind.into()));
                there
                    .chain(
                        arcs.iter()
                            .filter_map(|(p, _)| self.net.pairs.get(p).copied()),
                    )
                    .collect()
            };
            let (taken, put) = (seats(&t.inputs), seats(&t.outputs));
            // one creature of a kind changes kind per move: a second of it taken takes no Aura along
            for source in taken.iter().copied().collect::<Set<_>>() {
                let Some(worn) = links.get(&source) else {
                    continue;
                };
                // the same card as another kind: not a creature entering alongside
                let Some(target) = put
                    .iter()
                    .find(|k| !taken.contains(k) && card(self, k) == card(self, &source))
                else {
                    continue;
                };
                for (side, aura) in worn {
                    let old = sym!("enchants:{side}:{aura}:{}:{}", source.0, source.1);
                    let new = self.rule_place(
                        sym!("enchants:{side}:{aura}:{}:{}", target.0, target.1),
                        *side,
                    );
                    let t = self.at(t.id);
                    t.inputs.push((old, least(one(), tok(old))));
                    t.outputs.push((new, least(one(), tok(old))));
                }
            }
            // a move that turns every creature of a kind into another kind takes all their Auras along
            let mut moved: Map<(Sym, Sym), Sym> = Map::default();
            for (from, to) in &t.transfers {
                let ((zone, q, kind), (to_zone, to_q, to_kind)) = (parts(*from), parts(*to));
                if !BATTLEFIELD_ZONES.contains(&zone)
                    || to_zone != zone
                    || from.matches(':').count() < 2
                    || to.matches(':').count() < 2
                {
                    continue;
                }
                let key = (Sym::new(q), Sym::new(kind));
                if kind != to_kind
                    && links.contains_key(&key)
                    && q == to_q
                    && card(self, &key) == card(self, &(key.0, to_kind.into()))
                {
                    moved.entry(key).or_insert_with(|| to_kind.into());
                }
            }
            for ((q, kind), to_kind) in moved {
                for (side, aura) in &links[&(q, kind)] {
                    let new = self.rule_place(sym!("enchants:{side}:{aura}:{q}:{to_kind}"), *side);
                    self.at(t.id)
                        .transfers
                        .push((sym!("enchants:{side}:{aura}:{q}:{kind}"), new));
                }
            }
        }
        for place in self.net.places_from("enchants:") {
            let (side, aura, q, kind) = link_of(place);
            let linked = self.linked_sacrifice(side, aura, q, kind);
            let pairs = self
                .net
                .pairs
                .iter()
                .filter(|(_, owner)| **owner == (q, kind))
                .map(|(p, _)| *p);
            let left = lin(
                1.0,
                IN_PLAY_ZONES
                    .iter()
                    .map(|zone| sym!("{zone}:{q}:{kind}"))
                    .chain(pairs)
                    .map(|p| (1.0, p, false)),
                -1e9,
            );
            let there = least(one(), tok(sym!("bf:{side}:{aura}")));
            let yard = sym!("gy:{side}:{aura}");
            let buried = [(sym!("gy:{side}"), there)]
                .into_iter()
                .chain(self.net.has(yard).then_some((yard, there)));
            let falls = Transition {
                urgent: true,
                inputs: vec![
                    (place, one()),
                    (sym!("bf:{side}:{aura}"), there),
                    (sym!("perms:{side}"), there),
                ],
                outputs: buried.collect(),
                ..Transition::new(
                    sym!("falls:{side}:{aura}:{q}:{kind}"),
                    "fall",
                    Some(side),
                    Some(aura),
                    sym!("{aura} falls off {kind}"),
                )
            };
            self.net.add(Transition {
                guards: vec![Guard::ge(place, left)],
                ..falls.clone()
            });
            let Some(info) = self.net.kinds.get(&(q, kind)) else {
                continue;
            };
            let colors = card_colors(&self.card_def(side, aura));
            let model = is_model(info);
            if !model && !protects(&info.keywords, colors.iter().map(|c| c.as_str())) {
                continue;
            }
            // the creature it enchants has protection from its colour: it goes to the graveyard (CR 704.5m) and its
            // bonus with it
            let (power, toughness) = self.aura_bonus(side, aura, q, kind);
            let mut shed = falls;
            shed.id = sym!("{}:protection", shed.id);
            if model {
                shed.tell(crate::shields::NEEDS, crate::shields::letters(&colors));
            }
            shed.label = sym!("{} (protection from its colour)", shed.label);
            shed.outputs.extend(linked.into_iter().chain(bonus_arcs(
                q,
                kind,
                (-power, -toughness),
            )));
            self.net.add(shed);
        }
        self.equipment_falls();
    }

    /// The Equipment, in order.
    fn gears(&self) -> Vec<((Sym, Sym), Gear)> {
        let held = self.net.equipment.iter();
        let mut gears: Vec<_> = held.map(|(key, gear)| (*key, gear.clone())).collect();
        gears.sort_by_key(|(key, _)| *key);
        gears
    }
    /// The kinds of creatures an Equipment is on, on both sides.
    fn wearing(&self, (side, name): (Sym, Sym)) -> Vec<((Sym, Sym), Kind)> {
        let mut kinds = self.sorted_kinds();
        kinds.retain(|(_, info)| info.wears(side, name) > 0);
        kinds
    }
    /// How many copies of a card its player has.
    fn copies(&self, side: Sym, name: Sym) -> usize {
        let held = self.counts.get(&side).and_then(|held| held.get(&name));
        held.map_or(1, |n| (*n).max(1) as usize)
    }
    /// An Equipment comes off a creature of this kind, in each zone it may be in: what is taken, what is put, and what the
    /// kind has that goes with the creature.
    fn comes_off(&mut self, (side, name): (Sym, Sym), (q, kind): (Sym, Sym)) -> Vec<Off> {
        let info = self.net.kinds[&(q, kind)].clone();
        let sacrificed = sacrifices_when_unattached(&self.card_def(side, name));
        let Some(bare) = info.without(side, name) else {
            self.said("equipment:wearerNotRead");
            return vec![];
        };
        let mut moved: Vec<(Sym, Sym)> = vec![];
        if !sacrificed && self.copies(side, name) == 1 {
            let lasting = BONUS_ZONES.iter().copied();
            for zone in lasting.chain(["dmg", "dmgEach", "ctr", "mctr", "shield"]) {
                let (from, to) = (sym!("{zone}:{q}:{kind}"), sym!("{zone}:{q}:{bare}"));
                if self.net.has(from) && self.net.has(to) {
                    moved.push((from, to));
                }
            }
        }
        if !sacrificed && self.copies(side, name) > 1 {
            // another creature may be in this kind: whose damage and counters these are is not known
            self.said("equipment:marksOfOneOfSeveral");
        }
        let mut out = vec![];
        for zone in IN_PLAY_ZONES {
            let here = sym!("{zone}:{q}:{kind}");
            if !self.net.has(here) {
                continue;
            }
            let mut off = Off {
                zone,
                taken: vec![(here, one())],
                put: vec![],
                moved: moved.clone(),
            };
            if sacrificed {
                // its own trigger on becoming unattached sacrifices the creature it leaves (CR 603.2)
                let (card, owner) = (card_of(&info, kind), owner_of(q, kind));
                off.taken
                    .extend([(sym!("creatures:{q}"), one()), (sym!("perms:{q}"), one())]);
                if !info.token {
                    off.put = vec![
                        (sym!("gy:{owner}"), one()),
                        (sym!("gy:{owner}:{card}"), one()),
                    ];
                }
            } else {
                off.put = vec![(sym!("{zone}:{q}:{bare}"), one())];
            }
            out.push(off);
        }
        out
    }

    /// An Equipment that moves (`equipment_moves`) comes off the creature it was on, then is on the one it goes to: both at
    /// once, before anything else.
    fn equipment_steps(&mut self) {
        for ((side, name), _) in self.gears() {
            let front = format!("unequip:{side}:{name}:");
            let leaves = self.net.places_from(&front);
            for ((q, kind), info) in self.wearing((side, name)) {
                let asked = sym!("{front}{}", rooted(kind, &info));
                if !leaves.contains(&asked) {
                    continue;
                }
                for off in self.comes_off((side, name), (q, kind)) {
                    let mut t = Transition {
                        urgent: true,
                        inputs: vec![(asked, one())],
                        outputs: off.put,
                        transfers: off.moved,
                        ..Transition::new(
                            sym!("unattach:{side}:{name}:{q}:{kind}{}:moved", tag(off.zone)),
                            "fall",
                            Some(side),
                            Some(name),
                            sym!("{name} leaves {kind}"),
                        )
                    };
                    t.inputs.extend(off.taken);
                    self.net.add(t);
                }
            }
        }
    }

    /// An Equipment whose creature has left the battlefield is on nothing (CR 301.5c, 704.5n): once it is on more creatures of a
    /// card than there are that wear it, on either side (CR 301.5d: one that another player takes keeps it).
    fn equipment_left(&mut self) {
        for ((side, name), _) in self.gears() {
            let front = format!("carry:{side}:{name}:");
            let wearing = self.wearing((side, name));
            for carry in self.net.places_from(&front) {
                let root = &carry.as_str()[front.len()..];
                let mut there: Vec<(usize, Sym)> = wearing
                    .iter()
                    .filter(|((_, kind), info)| rooted(*kind, info) == *root)
                    .flat_map(|((q, kind), info)| {
                        let copies = info.wears(side, name);
                        let places = in_play_places(&self.net, *q, *kind).into_iter();
                        places.map(move |p| (copies, p))
                    })
                    .collect();
                there.sort_by_key(|(copies, _)| *copies); // (one that wears it once comes first)
                let Some(((_, first), rest)) = there.split_first() else {
                    continue;
                };
                let held = rest.iter().map(|(n, p)| (-(*n as f64), *p, false));
                let loose = self.passing_place(sym!("loose:{side}:{name}"), side);
                self.net.add(Transition {
                    urgent: true,
                    inputs: vec![(carry, one())],
                    guards: vec![Guard::le(
                        *first,
                        lin(-1.0, held.chain([(1.0, carry, false)]), -1e9),
                    )],
                    outputs: vec![(loose, one())],
                    ..Transition::new(
                        sym!("unattach:{side}:{name}:{root}:left"),
                        "fall",
                        Some(side),
                        Some(name),
                        sym!("{name} is on nothing: {root} has left"),
                    )
                });
            }
        }
    }

    /// An Equipment that leaves the battlefield leaves its creature without what it gave (CR 613), as a state-based check: once
    /// it is attached, or loose, more times than there are copies of it in play.
    fn equipment_gone(&mut self) {
        for ((side, name), _) in self.gears() {
            let front = format!("carry:{side}:{name}:");
            let carries = self.net.places_from(&front);
            if carries.is_empty() {
                continue; // it is never on a creature
            }
            let loose = self.passing_place(sym!("loose:{side}:{name}"), side);
            // where it may be in play: as itself, taken by a player, or as a creature
            let mut there: Vec<Sym> = vec![];
            for zone in IDLE_ZONES {
                there.push(sym!("{zone}:{side}:{name}"));
                there.push(sym!("{zone}:{side}:stolen:{name}"));
                there.push(sym!("{zone}:{}:stolen:{name}", other(side)));
            }
            for ((q, kind), info) in self.sorted_kinds() {
                if card_of(&info, kind) == name {
                    there.extend(in_play_places(&self.net, q, kind));
                }
            }
            there.sort_unstable();
            there.dedup();
            let links = carries.iter().copied().chain([loose]);
            let gone = Guard::le(
                there[0],
                lin(
                    -1.0,
                    links
                        .map(|p| (1.0, p, false))
                        .chain(there[1..].iter().map(|p| (-1.0, *p, false))),
                    -1e9,
                ),
            );
            if self.copies(side, name) > 1 {
                self.said("equipment:oneOfSeveralCopiesLeaves"); // which of them has left is not known
            }
            let left = |id: Sym, place: Sym| Transition {
                urgent: true,
                guards: vec![gone],
                inputs: vec![(place, one())],
                ..Transition::new(
                    id,
                    "fall",
                    Some(side),
                    Some(name),
                    sym!("{name} has left the battlefield"),
                )
            };
            self.net
                .add(left(sym!("unattach:{side}:{name}:gone"), loose));
            for ((q, kind), info) in self.wearing((side, name)) {
                let carry = sym!("{front}{}", rooted(kind, &info));
                if !carries.contains(&carry) {
                    continue;
                }
                for off in self.comes_off((side, name), (q, kind)) {
                    let id = sym!("unattach:{side}:{name}:{q}:{kind}{}:gone", tag(off.zone));
                    let mut t = left(id, carry);
                    t.inputs.extend(off.taken);
                    t.outputs = off.put;
                    t.transfers = off.moved;
                    self.net.add(t);
                }
            }
        }
    }

    /// Does a creature of this kind lose an Equipment of these colours? (One of a model kind may: `NEEDS` tells which.)
    fn sheds_equipment(info: &Kind, colors: &Set<Sym>) -> bool {
        is_model(info) || protects(&info.keywords, colors.iter().map(|c| c.as_str()))
    }

    /// `equipment_falls`: an Equipment on a creature that has protection from its quality becomes unattached and stays on the
    /// battlefield (CR 702.16c, 704.5n), as a state-based check: the creature is the kind of what is left.
    fn equipment_falls(&mut self) {
        self.equipment_steps();
        self.equipment_left();
        self.equipment_gone();
        for ((side, name), _) in self.gears() {
            let colors = card_colors(&self.card_def(side, name));
            for ((q, kind), info) in self.wearing((side, name)) {
                let carry = sym!("carry:{side}:{name}:{}", rooted(kind, &info));
                if !Self::sheds_equipment(&info, &colors) || !self.net.has(carry) {
                    continue;
                }
                self.said("protection:equipmentInABlock"); // (a blocked attacker keeps it until combat ends)
                let loose = self.passing_place(sym!("loose:{side}:{name}"), side);
                for off in self.comes_off((side, name), (q, kind)) {
                    let mut t = Transition {
                        urgent: true,
                        inputs: vec![(carry, one())],
                        outputs: vec![(loose, one())],
                        transfers: off.moved,
                        ..Transition::new(
                            sym!("unattach:{side}:{name}:{q}:{kind}{}", tag(off.zone)),
                            "fall",
                            Some(side),
                            Some(name),
                            sym!("{name} falls off {kind} (protection)"),
                        )
                    };
                    if is_model(&info) {
                        t.tell(crate::shields::NEEDS, crate::shields::letters(&colors));
                    }
                    t.inputs.extend(off.taken);
                    t.outputs.extend(off.put);
                    self.net.add(t);
                }
            }
        }
    }

    /// `_linked_sacrifice`: the creature an Aura that has left was on is sacrificed: asked at once (`sacReq:`).
    pub fn linked_sacrifice(&mut self, side: Sym, aura: Sym, q: Sym, kind: Sym) -> Arcs {
        if !self.net.kinds.contains_key(&(q, kind))
            || !sacrifices_linked(&self.card_def(side, aura))
        {
            return vec![];
        }
        vec![(self.rule_place(sym!("sacReq:{q}:{kind}"), q), one())]
    }

    /// `_aura_bonus`: the power and toughness an Aura gives the creature of a kind it enchants.
    pub fn aura_bonus(&self, side: Sym, aura: Sym, q: Sym, kind: Sym) -> (f64, f64) {
        let Some(attached) = self.attached.get(&sym!("{side}:{aura}")) else {
            return (0.0, 0.0);
        };
        let more = per_attachment(&self.card_def(
            q,
            who(self.net.kinds.get(&(q, kind)).and_then(|info| info.card)),
        ));
        (
            number(attached.get("power")) + more.0,
            number(attached.get("toughness")) + more.1,
        )
    }

    /// `auras_leave`: an Aura that leaves the battlefield takes its bonus with it (CR 613), as a state-based check.
    /// Run after `auras_fall`.
    pub fn auras_leave(&mut self) {
        let mut links: Map<(Sym, Sym), Vec<Sym>> = Map::default();
        for place in self.net.places_from("enchants:") {
            let (side, aura, _, _) = link_of(place);
            links.entry((side, aura)).or_default().push(place);
        }
        links.sort_keys();
        for ((side, aura), places) in links {
            let Some(attached) = self.attached.get(&sym!("{side}:{aura}")) else {
                continue;
            };
            let given: Set<Sym> = attached
                .get("keywords")
                .items()
                .iter()
                .map(text_of)
                .collect();
            // more links than copies of the Aura on the battlefield: one of them has left
            let gone = Guard::le(
                sym!("bf:{side}:{aura}"),
                lin(-1.0, places.iter().map(|p| (1.0, *p, false)), -1e9),
            );
            for place in places {
                let (_, _, q, holder) = link_of(place);
                let Some(info) = self.net.kinds.get(&(q, holder)).cloned() else {
                    continue;
                };
                let parent = info
                    .parents
                    .first()
                    .and_then(|p| Some((*p, self.net.kinds.get(&(q, *p))?)));
                let left = |zone: &str| Transition {
                    urgent: true,
                    guards: vec![gone],
                    inputs: vec![(place, one())],
                    ..Transition::new(
                        sym!("unattach:{side}:{aura}:{q}:{holder}{}", tag(zone)),
                        "fall",
                        Some(side),
                        Some(aura),
                        sym!("{aura} has left {holder}"),
                    )
                };
                if let Some((parent, body)) = parent {
                    let gained: Vec<Sym> = info
                        .keywords
                        .iter()
                        .filter(|k| !body.keywords.has(k))
                        .collect();
                    if !gained.is_empty() && gained.iter().all(|k| given.contains(k)) {
                        for zone in BATTLEFIELD_ZONES {
                            let mut t = left(zone);
                            t.inputs.push((sym!("{zone}:{q}:{holder}"), one()));
                            t.outputs.push((sym!("{zone}:{q}:{parent}"), one()));
                            self.net.add(t);
                        }
                        continue;
                    }
                }
                let (power, toughness) = self.aura_bonus(side, aura, q, holder);
                let mut t = left("bf");
                t.outputs = vec![
                    (sym!("boost:{q}:{holder}"), carried_const(-power)),
                    (sym!("tough:{q}:{holder}"), carried_const(-toughness)),
                ];
                t.outputs
                    .extend(self.linked_sacrifice(side, aura, q, holder));
                self.net.add(t);
            }
        }
    }

    /// `attach_to_entered`: an Equipment's "whenever a creature you control enters, (you may) attach this to it": a
    /// trigger per creature kind that may enter, which asks to attach the Equipment to that kind only.
    #[allow(clippy::too_many_arguments)]
    pub fn attach_to_entered(
        &mut self,
        t: &Transition,
        place: Sym,
        side: Sym,
        name: Sym,
        where_: &Ir,
        optional: bool,
    ) {
        self.per_kind.insert(place);
        for ((q, kind), info) in self.sorted_kinds() {
            let definition = self.definition_of(q, kind, &info);
            if q != side
                || UNKNOWN_KINDS.contains(&kind.as_str())
                || !info.parents.is_empty()
                || kind.starts_with("stolen:")
                || definition.is_null()
                || (where_.truthy() && !self.matches(&definition, where_))
            {
                continue;
            }
            let here = self.net.place_as(
                sym!("{place}@{kind}"),
                "event",
                Some(side),
                &format!("{kind} enters"),
                true,
            );
            let request = self.passing_place(sym!("equipReq:{side}:{name}>{kind}"), side);
            let base = Transition {
                inputs: vec![(here, one())],
                provenance: t.provenance.clone(),
                ..Transition::new(
                    sym!("{}@{kind}", t.id),
                    &t.kind,
                    Some(side),
                    Some(name),
                    sym!("{}: attach to {kind}", t.label),
                )
            };
            let mut attach = Transition {
                reads: t.reads.clone(),
                guards: t.guards.clone(),
                ..base.clone()
            };
            attach.inputs.extend(t.inputs.iter().skip(1));
            attach.outputs = t
                .outputs
                .iter()
                .filter(|(p, _)| !p.starts_with("equipReq:"))
                .copied()
                .chain([(request, one())])
                .collect();
            attach.tell("attachTo", kind);
            self.net.add(attach);
            if optional {
                let mut declined = base;
                declined.id = sym!("{}:declined", declined.id);
                declined.label = sym!("{} declined", t.label);
                declined.tell("declined", true);
                self.net.add(declined);
            }
        }
    }

    /// `_not_moved_this_turn`: my Equipment moves to a creature once a turn, unless my cards reward the move itself: a
    /// pruning of my own moves only.
    pub fn not_moved_this_turn(&mut self, side: Sym, name: Sym) -> Vec<Guard> {
        if side != "me" || !self.is_gear(side, name) || self.attach_payoff(side) {
            return vec![];
        }
        vec![none_in(
            self.passing_place(sym!("equipped:{side}:{name}"), side),
        )]
    }

    /// `_attach_payoff`: do the side's cards reward attaching or targeting?
    pub fn attach_payoff(&mut self, side: Sym) -> bool {
        fn rewards(node: &Ir) -> bool {
            if !node.is_map() {
                return matches!(node, Ir::List(_)) && node.items().iter().any(rewards);
            }
            let kind = text_or(node.get("kind")).to_lowercase();
            let event = if node.get("event").is_str() {
                node.get("event").text().to_lowercase()
            } else {
                String::new()
            };
            kind == "becametarget" && *node.get("kind") == *"becameTarget"
                || kind.ends_with("attached")
                || kind.ends_with("equipped")
                || event.contains("attach")
                || event.contains("equip")
                || node.entries().iter().any(|(_, v)| rewards(v))
        }
        if let Some(known) = self.payoff.get(&side) {
            return *known;
        }
        let found = self
            .definitions
            .get(&side)
            .is_some_and(|cards| cards.values().any(|d| rewards(d.get("rules"))));
        self.payoff.insert(side, found);
        found
    }

    pub fn attach_request(&mut self, side: Sym, name: Sym) -> Arcs {
        if !self.is_gear(side, name) {
            return vec![];
        }
        vec![(
            self.passing_place(sym!("equipReq:{side}:{name}"), side),
            one(),
        )]
    }

    /// `enters_attached`: an Equipment that enters attached to what its own trigger brings, in one move. Run once
    /// every move is built.
    pub fn enters_attached(&mut self) {
        let mut cards: Vec<(Sym, Sym, Ir)> = vec![];
        for q in self.net.players.clone() {
            cards.extend(
                self.sorted_definitions(q)
                    .into_iter()
                    .map(|(name, d)| (q, name, d)),
            );
        }
        for (side, name, definition) in cards {
            if !definition
                .get("rules")
                .items()
                .iter()
                .any(attaches_what_it_brings)
            {
                continue;
            }
            if !self.is_gear(side, name) {
                self.said("entersAttached"); // (what it gives is not read either)
                continue;
            }
            let loose = sym!("loose:{side}:{name}");
            let moved: Vec<Sym> = self
                .not_moved_this_turn(side, name)
                .iter()
                .map(|g| g.place)
                .collect(); // (entering is not equipping)
            for t in self.net.transitions.all() {
                if !t.outputs.iter().any(|(p, _)| *p == loose) || t.takes(loose) {
                    continue;
                }
                let there: Set<&str> = t
                    .inputs
                    .iter()
                    .filter(|(p, _)| p.matches(':').count() >= 2)
                    .map(|(p, _)| parts(*p))
                    .filter(|(zone, _, _)| BATTLEFIELD_ZONES.contains(zone))
                    .map(|(_, _, kind)| kind)
                    .collect();
                let moves: Vec<_> = t
                    .outputs
                    .iter()
                    .filter(|(_, w)| w.constant().unwrap_or(0.0) >= 1.0)
                    .map(|(p, _)| parts(*p))
                    .filter(|(zone, q, kind)| {
                        IDLE_ZONES.contains(zone)
                            && side == **q
                            && !there.contains(kind)
                            && name != **kind
                            && self.net.kinds.contains_key(&(side, Sym::new(kind)))
                    })
                    .filter_map(|(zone, _, kind)| {
                        self.net
                            .transitions
                            .get(sym!("attach:{side}:{name}:loose>{kind}{}", tag(zone)))
                    })
                    .collect();
                let [brought] = &moves[..] else {
                    self.said("entersAttached");
                    continue;
                };
                let mut outputs = t.outputs.clone();
                for (place, weight) in brought
                    .inputs
                    .iter()
                    .filter(|(p, _)| !p.starts_with("equipReq:"))
                {
                    let Some(at) = outputs
                        .iter()
                        .position(|(p, w)| p == place && w.constant().is_some())
                    else {
                        continue; // (its marked damage: it has none)
                    };
                    let left =
                        outputs[at].1.constant().unwrap_or(0.0) - weight.constant().unwrap_or(0.0);
                    if left > 0.0 {
                        outputs[at].1 = constant(left);
                    } else {
                        outputs.remove(at);
                    }
                }
                outputs.extend(
                    brought
                        .outputs
                        .iter()
                        .filter(|(p, w)| w.constant().is_some() && !moved.contains(p)),
                );
                self.at(t.id).outputs = outputs;
            }
        }
    }

    /// `equipment_moves`: an Equipment asked to attach moves from where it is to a creature of its controller's, or stays. The
    /// creature it goes to is then of the kind that wears it (`dressed_kind`), told apart from the others of its card.
    pub fn equipment_moves(&mut self) {
        for ((side, name), gear) in self.gears() {
            let request = sym!("equipReq:{side}:{name}");
            if !self.net.has(request) {
                continue;
            }
            let attach = |id: Sym, label: Sym, to: Sym| Transition {
                provenance: ir!({"card": name, "attach": to}),
                ..Transition::new(id, "attach", Some(side), Some(name), label)
            };
            let stays = sym!("{name} stays");
            self.net.add(Transition {
                inputs: vec![(request, one())],
                ..attach(sym!("attach:{side}:{name}:stays"), stays, "stays".into())
            });
            let copies = self.copies(side, name);
            let colors = card_colors(&self.card_def(side, name));
            // every creature it may go to, with what it is once it wears it: one that has a copy may get another
            let mut waiting: Vec<Sym> = self
                .sorted_kinds()
                .into_iter()
                .filter(|((q, k), _)| *q == side && !UNKNOWN_KINDS.contains(&k.as_str()))
                .map(|((_, k), _)| k)
                .collect();
            let mut seen: Set<Sym> = waiting.iter().copied().collect();
            let mut targets: Vec<(Sym, Sym)> = vec![];
            while let Some(kind) = waiting.pop() {
                if self.net.kinds[&(side, kind)].wears(side, name) >= copies {
                    continue;
                }
                let dressed = dressed_kind(&mut self.net, (side, kind), (side, name), &gear);
                if seen.insert(dressed) {
                    waiting.push(dressed);
                }
                // (one given protections may be equipped, unless one of them is from this Equipment: `AGAINST`)
                let info = &self.net.kinds[&(side, kind)];
                if is_model(info) || !Self::sheds_equipment(info, &colors) {
                    targets.push((kind, dressed));
                }
            }
            targets.sort_unstable();
            let info = |b: &Self, kind: Sym| b.net.kinds[&(side, kind)].clone();
            let mut requests: Vec<(Sym, Option<Sym>)> = vec![(request, None)];
            requests.extend(
                targets
                    .iter()
                    .map(|(k, _)| (sym!("{request}>{k}"), Some(*k)))
                    .filter(|(p, _)| self.net.has(*p)),
            );
            let once = self.not_moved_this_turn(side, name);
            let moved: Arcs = once.iter().map(|guard| (guard.place, one())).collect(); // it has moved this turn
            for (targeted, only) in &requests[1..] {
                // asked to attach to one kind: it moves there, or stays on the creature it is on
                let id = sym!("attach:{side}:{name}:stays>{}", who(*only));
                self.net.add(Transition {
                    inputs: vec![(*targeted, one())],
                    ..attach(id, stays, "stays".into())
                });
            }
            // where it is: on nothing, or on a creature of a card. Of several copies, which creature it leaves is told too
            let loose = self.passing_place(sym!("loose:{side}:{name}"), side);
            let mut from: Vec<Held> = vec![Held {
                name: "loose".into(),
                place: loose,
                off: vec![],
                leaves: None,
            }];
            let wearing = self.wearing((side, name));
            let mut roots: Vec<Sym> = targets
                .iter()
                .map(|(k, _)| rooted(*k, &info(self, *k)))
                .collect();
            roots.sort_unstable();
            roots.dedup();
            let carried =
                |b: &mut Self, root: Sym| b.passing_place(sym!("carry:{side}:{name}:{root}"), side);
            // of several copies, the one that moves comes off first, then goes on: two choices, not their product
            let apart = copies > 1 && !sacrifices_when_unattached(&self.card_def(side, name));
            let off_now = sym!("{request}<off");
            if apart {
                let asked = self.passing_place(off_now, side);
                for ((q, kind), worn) in &wearing {
                    let place = carried(self, rooted(*kind, worn));
                    for off in self.comes_off((side, name), (*q, *kind)) {
                        if !IDLE_ZONES.contains(&off.zone) {
                            continue;
                        }
                        let mut t = Transition {
                            guards: once.clone(),
                            inputs: vec![(request, one()), (place, one())],
                            outputs: vec![(asked, one()), (loose, one())],
                            transfers: off.moved,
                            provenance: ir!({"card": name, "leaves": *kind}),
                            ..Transition::new(
                                sym!("attach:{side}:{name}:{q}:{kind}{}>off", tag(off.zone)),
                                "attach",
                                Some(side),
                                Some(name),
                                sym!("{name} comes off {kind}"),
                            )
                        };
                        t.inputs.extend(off.taken);
                        t.outputs.extend(off.put);
                        self.net.add(t);
                    }
                }
                requests.push((asked, None));
            }
            if copies == 1 {
                for root in roots {
                    let leaves = self.passing_place(sym!("unequip:{side}:{name}:{root}"), side);
                    from.push(Held {
                        name: root,
                        place: carried(self, root),
                        off: vec![],
                        leaves: Some(leaves),
                    });
                }
            } else {
                for ((q, kind), worn) in wearing {
                    let root = rooted(kind, &worn);
                    let place = carried(self, root);
                    for off in self.comes_off((side, name), (q, kind)) {
                        if IDLE_ZONES.contains(&off.zone) {
                            from.push(Held {
                                name: sym!("{q}:{kind}{}", tag(off.zone)),
                                place,
                                off: vec![off],
                                leaves: None,
                            });
                        }
                    }
                }
            }
            let waits: Vec<Guard> = from
                .iter()
                .filter_map(|held| held.leaves)
                .map(none_in)
                .collect();
            for (kind, dressed) in targets {
                let target = info(self, kind);
                let carry = carried(self, rooted(kind, &target));
                for zone in IDLE_ZONES {
                    // with haste, one that came this turn is ready
                    let ready = if zone == "new" && gear.hasty {
                        "bf"
                    } else {
                        zone
                    };
                    let here = (sym!("{zone}:{side}:{kind}"), one());
                    let there = vec![(carry, one()), (sym!("{ready}:{side}:{dressed}"), one())];
                    // off the creature it was on first (`equipment_steps`), then on this one
                    let puts = sym!("puton:{side}:{name}:{kind}{}", tag(zone));
                    if !waits.is_empty() {
                        let puts = self.passing_place(puts, side);
                        self.net.add(Transition {
                            urgent: true,
                            inputs: vec![(puts, one()), here],
                            outputs: there.clone(),
                            guards: waits.clone(),
                            ..Transition::new(
                                sym!("{puts}:done"),
                                "fall",
                                Some(side),
                                Some(name),
                                sym!("{name} is on {kind}"),
                            )
                        });
                    }
                    for (ask, only) in &requests {
                        if only.is_some_and(|only| only != kind) {
                            continue;
                        }
                        for held in &from {
                            if apart && only.is_none() && !held.off.is_empty() {
                                continue; // it comes off by a move of its own
                            }
                            if held.leaves.is_some() && target.wears(side, name) > 0 {
                                continue; // it is on it
                            }
                            let entered = match only {
                                Some(_) => ":entered",
                                None if *ask == off_now => ":off",
                                None => "",
                            };
                            let id = sym!(
                                "attach:{side}:{name}:{}>{kind}{}{entered}",
                                held.name,
                                tag(zone)
                            );
                            let mut t = attach(id, sym!("{name} moves to {kind}"), kind);
                            t.inputs = vec![(*ask, one()), (held.place, one())];
                            t.guards = once.clone();
                            t.outputs = moved.clone();
                            if is_model(&target) {
                                t.tell(crate::shields::AGAINST, crate::shields::letters(&colors));
                            }
                            if let Some(leaves) = held.leaves {
                                t.reads = vec![here];
                                t.outputs.extend([(leaves, one()), (puts, one())]);
                            } else {
                                t.inputs.push(here);
                                t.outputs.extend(there.iter().copied());
                            }
                            for off in &held.off {
                                t.inputs.extend(off.taken.iter().copied());
                                t.outputs.extend(off.put.iter().copied());
                                t.transfers.extend(off.moved.iter().copied());
                            }
                            self.net.add(t);
                        }
                    }
                }
            }
        }
    }

    /// `equip` (CR 702.6a): at sorcery speed, pay its costs to attach the Equipment to a creature of its controller's:
    /// the costs here, the move after (`equipment_moves`).
    pub fn equip(&mut self, side: Sym, name: Sym, index: i64, ability: &Ir) {
        let costs: Vec<Ir> = [ability.get("cost")]
            .into_iter()
            .chain(ability.get("costs").items())
            .filter(|c| c.is_map())
            .cloned()
            .collect();
        let paid = ir!({"costs": Ir::list(costs.iter().cloned())});
        let (inputs, mut outputs, mut reads, generic, _) = self.costs(side, name, &paid);
        let costs_paid = Paid::of(&inputs, &outputs);
        outputs.extend(self.attach_request(side, name));
        reads.extend([
            (sorcery_window(&side), one()),
            (sym!("creatures:{side}"), one()),
        ]);
        let mut guards = self.not_moved_this_turn(side, name);
        guards.extend(self.life_costs(side, &paid));
        let mut out = vec![Transition {
            inputs,
            outputs,
            reads,
            guards,
            generic,
            paid: Some(Arc::new(costs_paid)),
            provenance: ir!({"card": name, "ability": index, "path": format!("rules[{index}].ability")}),
            ..Transition::new(
                sym!("equip:{side}:{name}"),
                "activate",
                Some(side),
                Some(name),
                sym!("{side} equips {name}"),
            )
        }];
        for cost in costs
            .iter()
            .filter(|c| c.kind() == "sacrificePermanent" && c.has("where"))
        {
            out = out
                .iter()
                .flat_map(|t| self.own_sacrifices(t, side, name, cost.get("where"), false, true))
                .collect();
        }
        for variant in out {
            self.net.add(variant);
        }
    }

    /// `attach_at_once`: an Equipment's attach is chosen as its equip or trigger resolves: while a request is open,
    /// only the moves that answer one and the urgent ones are enabled. Run last.
    pub fn attach_at_once(&mut self) {
        let requests = self.net.places_from("equipReq:");
        let answered: Set<Sym> = self
            .net
            .transitions
            .values()
            .flat_map(|t| &t.inputs)
            .map(|(p, _)| *p)
            .filter(|p| p.starts_with("equipReq:"))
            .collect();
        if requests.is_empty() || requests.iter().any(|p| !answered.contains(p)) {
            return; // a request nothing answers would hold the game: leave the net as it is
        }
        let guards: Vec<Guard> = requests
            .iter()
            .map(|p| none_in(*p).family(Family::Prohibition))
            .collect();
        for id in self.net.transitions.ids() {
            let t = self.at(id);
            if !t.urgent && !t.inputs.iter().any(|(p, _)| answered.contains(p)) {
                t.guards.extend(&guards);
            }
        }
    }
}
